//! Интеграция текстур в в Luau-скрипты

use super::lua_color::LuaColor;
use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use crate::graphics::TextureId;
use crate::graphics::{MipMappedTexture, Picture};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use image::imageops::FilterType;
use mlua::{Error as LuaError, FromLua, Lua, Result as LuaResult, Table, UserData, Value};
use std::sync::Arc;

/// Обертка над фильтром мипмаппинга для Luau-скриптов
#[derive(Debug, Clone, Copy)]
pub struct LuaMipmapFilter(FilterType);
impl From<FilterType> for LuaMipmapFilter {
    fn from(filter: FilterType) -> Self {
        Self(filter)
    }
}
impl From<LuaMipmapFilter> for FilterType {
    fn from(value: LuaMipmapFilter) -> Self {
        value.0
    }
}
impl UserData for LuaMipmapFilter {}
impl FromLua for LuaMipmapFilter {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(*ud.borrow::<Self>()?),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaMipmapFilter".to_string(),
                message: Some("expected LuaMipmapFilter userdata".to_string()),
            }),
        }
    }
}

/// Обертка над текстурой для Luau-скриптов
#[derive(Clone, CopyGetters)]
pub struct LuaTexture {
    /// Дескриптор текстуры
    #[getset(get_copy = "pub with_prefix")]
    id: TextureId,
    /// Ссылка на состояние Luau-приложения
    #[getset(skip)]
    state: SharedLuaApplicationState,
    /// Ссылка на рендерер
    renderer: Arc<RenderPipeline>,
}
impl LuaTexture {
    /// Создать обертку
    pub fn new(
        id: TextureId,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> Self {
        Self {
            id,
            state,
            renderer,
        }
    }
}
impl LuaStaticMethods for LuaTexture {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let texture_subtable = lua.create_table()?;

        // Загрузка текстуры из файла
        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            texture_subtable.set(
                "new_from_file",
                lua.create_async_function(
                    move |_, (path, maybe_filter): (String, Option<LuaMipmapFilter>)| {
                        let renderer = Arc::clone(&renderer);
                        let state_for_new = Arc::clone(&state);
                        async move {
                            // 1. Асинхронное чтение файла с диска (не занимает пул blocking)
                            let bytes = tokio::fs::read(&path).await.map_err(|e| {
                                mlua::Error::external(format!("Failed to read '{path}': {e}"))
                            })?;

                            // 2. Декодирование изображения и генерация MIP-уровней в фоновом пуле CPU
                            let mip_tex = tokio::task::spawn_blocking(move || {
                                MipMappedTexture::try_from_bytes(
                                    &bytes,
                                    maybe_filter.map(|value| value.into()),
                                )
                            })
                            .await
                            .map_err(mlua::Error::external)?
                            .map_err(|e| mlua::Error::external(e.to_string()))?;

                            // 3. Регистрация в сцене и постановка в очередь OpenGL (короткая блокировка)
                            let (tex_id, upload_handle) = {
                                let mut app_state = state_for_new.write().map_err(|_| {
                                    LuaError::RuntimeError("State lock poisoned".to_string())
                                })?;
                                let id = app_state.get_scene_mut().register_texture(mip_tex);
                                let handle = renderer
                                    .sync_texture(app_state.get_scene(), id)
                                    .map_err(|e| mlua::Error::external(e.to_string()))?;
                                (id, handle)
                            }; // <-- RwLockWriteGuard гарантированно сброшен до .await!

                            // 4. Асинхронно ждём фактической загрузки текстуры в видеопамять
                            if let Some(handle) = upload_handle {
                                handle
                                    .await
                                    .map_err(|e| mlua::Error::external(e.to_string()))?
                                    .map_err(|e| mlua::Error::external(e.to_string()))?;
                            }

                            Ok(LuaTexture::new(
                                tex_id,
                                Arc::clone(&state_for_new),
                                Arc::clone(&renderer),
                            ))
                        }
                    },
                )?,
            )?;
        }

        // Создание "пустой" текстуры
        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            texture_subtable.set(
                "new",
                lua.create_async_function(
                    move |_,
                          (width, height, maybe_fill, maybe_filter): (
                        usize,
                        usize,
                        Option<LuaColor>,
                        Option<LuaMipmapFilter>,
                    )| {
                        let renderer = Arc::clone(&renderer);
                        let state_for_new = Arc::clone(&state);
                        async move {
                            let mip_tex = tokio::task::spawn_blocking(move || {
                                let picture = Picture::try_new(
                                    width,
                                    height,
                                    maybe_fill.map(|color| color.into()),
                                )?;
                                MipMappedTexture::try_from_picture(
                                    picture,
                                    maybe_filter.map(|value| value.into()),
                                )
                            })
                            .await
                            .map_err(mlua::Error::external)?
                            .map_err(|e| mlua::Error::external(e.to_string()))?;

                            let tex_id: TextureId = {
                                let mut app_state = state_for_new.write().map_err(|_| {
                                    LuaError::RuntimeError("State lock poisoned".to_string())
                                })?;
                                let id = app_state.get_scene_mut().register_texture(mip_tex);
                                renderer
                                    .sync_scene(app_state.get_scene())
                                    .map_err(|e| mlua::Error::external(e.to_string()))?;
                                id
                            };
                            Ok(LuaTexture::new(
                                tex_id,
                                Arc::clone(&state_for_new),
                                Arc::clone(&renderer),
                            ))
                        }
                    },
                )?,
            )?;
        }

        let filter_type_subtable = lua.create_table()?;
        filter_type_subtable.set("Nearest", LuaMipmapFilter::from(FilterType::Nearest))?;
        filter_type_subtable.set("Triangle", LuaMipmapFilter::from(FilterType::Triangle))?;
        filter_type_subtable.set("CatmullRom", LuaMipmapFilter::from(FilterType::CatmullRom))?;
        filter_type_subtable.set("Gaussian", LuaMipmapFilter::from(FilterType::Gaussian))?;
        filter_type_subtable.set("Lanczos3", LuaMipmapFilter::from(FilterType::Lanczos3))?;
        texture_subtable.set("MipmapFilter", filter_type_subtable)?;

        Ok(texture_subtable)
    }
}
impl UserData for LuaTexture {
    fn add_fields<F: mlua::prelude::LuaUserDataFields<Self>>(fields: &mut F) {
        // Пробрасываем get-методы оригинальной текстуры как readonly-свойства

        // Ширина (базового MIP-уровня)
        fields.add_field_method_get("width", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let maybe_texture = state.get_scene().get_texture(this.id);
            let texture = maybe_texture
                .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

            Ok(texture.get_width())
        });

        // Высота (базового MIP-уровня)
        fields.add_field_method_get("height", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let maybe_texture = state.get_scene().get_texture(this.id);
            let texture = maybe_texture
                .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

            Ok(texture.get_height())
        });

        // Число пикселей (в базовом MIP-уровне)
        fields.add_field_method_get("pixels_count", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let maybe_texture = state.get_scene().get_texture(this.id);
            let texture = maybe_texture
                .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

            Ok(texture.get_pixels_count())
        });

        // Число MIP-уровней
        fields.add_field_method_get("mip_levels_count", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let maybe_texture = state.get_scene().get_texture(this.id);
            let texture = maybe_texture
                .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

            Ok(texture.get_mip_levels_count())
        });
    }

    fn add_methods<M: mlua::prelude::LuaUserDataMethods<Self>>(methods: &mut M) {
        methods.add_method(
            "set_pixel",
            |_, this, (x, y, color): (usize, usize, LuaColor)| {
                let mut state = this
                    .state
                    .write()
                    .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
                let maybe_texture = state.get_scene_mut().get_texture_mut(this.id);
                let texture = maybe_texture
                    .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

                let has_changes = texture.set_pixel(x, y, color.into());

                Ok(has_changes)
            },
        );

        methods.add_async_method("bulk_set_pixel", |_, this, lua_pixels: Table| {
            let state = Arc::clone(&this.state);
            let texture_id = this.id;
            let renderer = Arc::clone(&this.renderer); // См. примечание ниже

            async move {
                // 1. Парсим таблицу Lua (должно происходить до перехода в spawn_blocking)
                use palette::Srgba;
                let mut updates: Vec<(usize, usize, Srgba<u8>)> = Vec::new();
                for maybe_row in lua_pixels.sequence_values::<Table>() {
                    let row = maybe_row?;
                    let x = row.get::<usize>("x")?;
                    let y = row.get::<usize>("y")?;
                    let color = row.get::<LuaColor>("color")?;
                    updates.push((x, y, color.into()));
                }

                if updates.is_empty() {
                    return Ok(false);
                }

                // 2. Короткая блокировка чтения: забираем копию 0-го MIP-уровня и текущую ревизию
                let (width, height, filter, base_revision, base_pixels) = {
                    let guard = state
                        .read()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".into()))?;
                    let texture = guard
                        .get_scene()
                        .get_texture(texture_id)
                        .ok_or_else(|| LuaError::RuntimeError("Texture not found".into()))?;
                    texture.clone_base_for_update()
                }; // <-- RwLockReadGuard сброшен

                // 3. Тяжёлый расчёт пикселей и Lanczos3 MIP-уровней в пуле потоков Tokio/Rayon
                let maybe_new_mips = tokio::task::spawn_blocking(move || {
                    MipMappedTexture::compute_updated_mips(
                        width,
                        height,
                        filter,
                        base_pixels,
                        &updates,
                    )
                })
                .await
                .map_err(LuaError::external)?;

                let Some(new_mips) = maybe_new_mips else {
                    return Ok(false); // Пиксели не изменились
                };

                // 4. Короткая блокировка записи: применяем новые MIP-уровни и ставим в очередь GPU
                let upload_handle = {
                    let mut guard = state
                        .write()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".into()))?;
                    let texture = guard
                        .get_scene_mut()
                        .get_texture_mut(texture_id)
                        .ok_or_else(|| LuaError::RuntimeError("Texture not found".into()))?;

                    texture
                        .apply_computed_mips(base_revision, new_mips)
                        .map_err(|e| LuaError::RuntimeError(e.to_string()))?;

                    renderer
                        .sync_texture(guard.get_scene(), texture_id)
                        .map_err(|e| LuaError::RuntimeError(e.to_string()))?
                }; // <-- RwLockWriteGuard сброшен

                // 5. Асинхронно ждём отправки обновлённой текстуры в OpenGL
                if let Some(handle) = upload_handle {
                    handle
                        .await
                        .map_err(|e| LuaError::RuntimeError(e.to_string()))?
                        .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
                }

                Ok(true)
            }
        });
    }
}
impl FromLua for LuaTexture {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(<LuaTexture as Clone>::clone(&*ud.borrow::<Self>()?)),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaTexture".to_string(),
                message: Some("expected LuaTexture userdata".to_string()),
            }),
        }
    }
}
