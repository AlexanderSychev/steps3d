//! Интеграция текстур в в Luau-скрипты

use super::lua_color::LuaColor;
use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_mipmap_filter::LuaMipmapFilter;
use super::lua_texture_purpose::LuaTexturePurpose;
use crate::graphics::TextureId;
use crate::graphics::{MipMappedTexture, Picture};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use mlua::{Error as LuaError, FromLua, Lua, Result as LuaResult, Table, UserData, Value};
use std::sync::Arc;

/// Макрос, генерирующий метод для чтения свойства текстуры
macro_rules! field_getter {
    ($fields:expr, $name:literal, |$instance_get:ident| $get_expr:expr) => {
        $fields.add_field_method_get($name, |_, this| {
            let scene = {
                let state = this
                    .state
                    .read()
                    .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
                Arc::clone(state.get_scene())
            };
            let scene_guard = scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let $instance_get = scene_guard
                .get_texture(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;
            Ok($get_expr)
        });
    };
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
    #[getset(skip)]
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

    async fn register_and_spawn(
        state: &SharedLuaApplicationState,
        renderer: &Arc<RenderPipeline>,
        texture: MipMappedTexture,
    ) -> LuaResult<Self> {
        let (id, scene) = {
            let app_state = state
                .read()
                .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
            let scene = Arc::clone(app_state.get_scene());
            let mut scene_guard = scene
                .write()
                .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;
            let id = scene_guard.register_texture(texture);
            drop(scene_guard);
            (id, scene)
        };

        renderer
            .sync_scene(&scene)
            .await
            .map_err(simple_error_to_lua_error)?;

        Ok(Self::new(id, Arc::clone(state), Arc::clone(renderer)))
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
                lua.create_async_function(move |_, (path, options): (String, Option<Table>)| {
                    let renderer = Arc::clone(&renderer);
                    let state_for_new = Arc::clone(&state);
                    async move {
                        let mut maybe_filter: Option<LuaMipmapFilter> = None;
                        let mut maybe_purpose: Option<LuaTexturePurpose> = None;
                        if let Some(options) = options {
                            maybe_filter = options.get::<Option<LuaMipmapFilter>>("filter")?;
                            maybe_purpose = options.get::<Option<LuaTexturePurpose>>("purpose")?;
                        }

                        // 1. Асинхронное чтение файла с диска (не занимает пул blocking)
                        let bytes = tokio::fs::read(&path).await.map_err(|e| {
                            mlua::Error::external(format!("Failed to read '{path}': {e}"))
                        })?;

                        // 2. Декодирование изображения и генерация MIP-уровней в фоновом пуле CPU
                        let mip_tex = tokio::task::spawn_blocking(move || {
                            MipMappedTexture::try_from_bytes(
                                &bytes,
                                maybe_filter.map(|value| value.into()),
                                maybe_purpose.map(|value| value.into()),
                            )
                        })
                        .await
                        .map_err(mlua::Error::external)?
                        .map_err(|e| mlua::Error::external(e.to_string()))?;

                        // TODO: Реализовать асинхронную загрузку текстуры в самом `MipMappedTexture`

                        // 3. Регистрация в сцене и постановка в очередь OpenGL
                        Self::register_and_spawn(&state_for_new, &renderer, mip_tex).await
                    }
                })?,
            )?;
        }

        // Создание "пустой" текстуры
        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            texture_subtable.set(
                "new",
                lua.create_async_function(
                    move |_, (width, height, options): (usize, usize, Option<Table>)| {
                        let renderer = Arc::clone(&renderer);
                        let state_for_new = Arc::clone(&state);
                        async move {
                            let mut maybe_fill: Option<LuaColor> = None;
                            let mut maybe_filter: Option<LuaMipmapFilter> = None;
                            let mut maybe_purpose: Option<LuaTexturePurpose> = None;
                            if let Some(options) = options {
                                maybe_fill = options.get::<Option<LuaColor>>("fill")?;
                                maybe_filter = options.get::<Option<LuaMipmapFilter>>("filter")?;
                                maybe_purpose =
                                    options.get::<Option<LuaTexturePurpose>>("purpose")?;
                            }

                            let mip_tex = tokio::task::spawn_blocking(move || {
                                let picture = Picture::try_new(
                                    width,
                                    height,
                                    maybe_fill.map(|color| color.into()),
                                )?;
                                MipMappedTexture::try_from_picture(
                                    picture,
                                    maybe_filter.map(|value| value.into()),
                                    maybe_purpose.map(|value| value.into()),
                                )
                            })
                            .await
                            .map_err(mlua::Error::external)?
                            .map_err(|e| mlua::Error::external(e.to_string()))?;

                            Self::register_and_spawn(&state_for_new, &renderer, mip_tex).await
                        }
                    },
                )?,
            )?;
        }

        Ok(texture_subtable)
    }
}
impl UserData for LuaTexture {
    fn add_fields<F: mlua::prelude::LuaUserDataFields<Self>>(fields: &mut F) {
        // Пробрасываем get-методы оригинальной текстуры как readonly-свойства

        // Ширина (базового MIP-уровня)
        field_getter!(fields, "width", |texture| texture.get_width());

        // Высота (базового MIP-уровня)
        field_getter!(fields, "height", |texture| texture.get_height());

        // Число пикселей (в базовом MIP-уровне)
        field_getter!(fields, "pixels_count", |texture| texture.get_pixels_count());

        // Число MIP-уровней
        field_getter!(fields, "mip_levels_count", |texture| texture
            .get_mip_levels_count());

        // Назначение текстуры
        field_getter!(fields, "purpose", |texture| LuaTexturePurpose::from(
            texture.get_purpose()
        ));
    }

    fn add_methods<M: mlua::prelude::LuaUserDataMethods<Self>>(methods: &mut M) {
        methods.add_async_method(
            "set_pixel",
            |_, this, (x, y, color): (usize, usize, LuaColor)| {
                let state = Arc::clone(&this.state);
                let renderer = Arc::clone(&this.renderer);
                let id = this.id;

                async move {
                    let scene = {
                        let app_state = state.read().map_err(|_| {
                            LuaError::RuntimeError("State lock poisoned".to_string())
                        })?;
                        Arc::clone(app_state.get_scene())
                    };

                    let has_changes = {
                        let mut scene_guard = scene.write().map_err(|_| {
                            LuaError::RuntimeError("Scene lock poisoned".to_string())
                        })?;
                        let texture = scene_guard.get_texture_mut(id).ok_or_else(|| {
                            LuaError::RuntimeError(String::from("Texture not found"))
                        })?;
                        texture.set_pixel(x, y, color.into())
                    }; // <-- scene_guard сброшен до .await!

                    if has_changes {
                        renderer
                            .sync_scene(&scene)
                            .await
                            .map_err(simple_error_to_lua_error)?;
                    }

                    Ok(has_changes)
                }
            },
        );

        methods.add_async_method("bulk_set_pixel", |_, this, lua_pixels: Table| {
            let state = Arc::clone(&this.state);
            let texture_id = this.id;
            let renderer = Arc::clone(&this.renderer);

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

                let scene = {
                    let app_state = state
                        .read()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".into()))?;
                    Arc::clone(app_state.get_scene())
                };

                // 2. Короткая блокировка чтения: забираем копию 0-го MIP-уровня и текущую ревизию
                let (width, height, filter, base_revision, base_pixels) = {
                    let scene_guard = scene
                        .read()
                        .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".into()))?;
                    let texture = scene_guard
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

                // 4. Короткая блокировка записи: применяем новые MIP-уровни
                {
                    let mut scene_guard = scene
                        .write()
                        .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".into()))?;
                    let texture = scene_guard
                        .get_texture_mut(texture_id)
                        .ok_or_else(|| LuaError::RuntimeError("Texture not found".into()))?;

                    texture
                        .apply_computed_mips(base_revision, new_mips)
                        .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
                } // <-- RwLockWriteGuard сброшен до .await!

                // 5. Асинхронно отправляем обновлённые MIP-уровни в GPU
                renderer
                    .sync_scene(&scene)
                    .await
                    .map_err(simple_error_to_lua_error)?;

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
