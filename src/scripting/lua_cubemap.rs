//! Интеграция кубических карт в Luau-скрипты

use super::lua_color::LuaColor;
use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_mipmap_filter::LuaMipmapFilter;
use crate::graphics::{
    CubemapFaceAxis, CubemapId, CubemapLayout, CubemapTexture, CubemapTextureParams,
};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use glam::Vec3;
use mlua::{
    Error as LuaError, FromLua, Lua, Result as LuaResult, Table as LuaTable, UserData, Value,
};
use std::sync::Arc;

/// Макрос, генерирующий код для проброса поля объекта кубической карты в Luau-скрипты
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
                .get_cubemap(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Cubemap not found")))?;
            Ok($get_expr)
        });
    };
}

/// Разобрать необязательную таблицу разметки граней кубической карты из Luau
fn parse_cubemap_layout(layout: &LuaTable) -> LuaResult<CubemapLayout> {
    let read_axis = |role: &str| -> LuaResult<CubemapFaceAxis> {
        let value = layout.get::<Option<String>>(role)?.ok_or_else(|| {
            LuaError::RuntimeError(format!("Cubemap layout must define \"{role}\" direction"))
        })?;
        CubemapFaceAxis::try_from_str(&value).ok_or_else(|| {
            LuaError::RuntimeError(format!(
                "Invalid cubemap layout direction for \"{role}\": \"{value}\" (expected \"+x\", \"-x\", \"+y\", \"-y\", \"+z\" or \"-z\")"
            ))
        })
    };

    CubemapLayout::try_new([
        read_axis("front")?,
        read_axis("back")?,
        read_axis("up")?,
        read_axis("down")?,
        read_axis("left")?,
        read_axis("right")?,
    ])
    .map_err(simple_error_to_lua_error)
}

/// Аргументы функции `Cubemap.set_skybox`: кубическая карта и необязательные настройки
///
type SkyboxArgs = (Option<LuaCubemap>, Option<LuaTable>);

/// Разобрать необязательную таблицу настроек скайбокса из Luau
///
/// Возвращает оттенок в линейном пространстве и интенсивность; отсутствующие поля
/// остаются `None`, чтобы рендерер подставил значения по умолчанию.
fn parse_skybox_options(options: Option<&LuaTable>) -> LuaResult<(Option<Vec3>, Option<f32>)> {
    let Some(options) = options else {
        return Ok((None, None));
    };

    let tint = options.get::<Option<LuaColor>>("tint")?.map(|tint_color| {
        let linear = tint_color.into_linear();
        Vec3::new(linear.red, linear.green, linear.blue)
    });
    let intensity = options
        .get::<Option<f32>>("intensity")?
        .map(|value| value.max(0.0));

    Ok((tint, intensity))
}

#[derive(Clone, CopyGetters)]
pub struct LuaCubemap {
    /// Дескриптор текстуры
    #[getset(get_copy = "pub with_prefix")]
    id: CubemapId,
    /// Ссылка на состояние Luau-приложения
    #[getset(skip)]
    state: SharedLuaApplicationState,
    /// Ссылка на рендерер
    #[getset(skip)]
    renderer: Arc<RenderPipeline>,
}
impl LuaCubemap {
    /// Создать обертку
    pub fn new(
        id: CubemapId,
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
impl LuaStaticMethods for LuaCubemap {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> LuaResult<LuaTable> {
        let table = lua.create_table()?;

        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            table.set(
                "new",
                lua.create_async_function(move |_, files: LuaTable| {
                    let state = Arc::clone(&state);
                    let renderer = Arc::clone(&renderer);
                    async move {
                        let params: CubemapTextureParams<String> = CubemapTextureParams {
                            front: files.get("front")?,
                            back: files.get("back")?,
                            up: files.get("up")?,
                            down: files.get("down")?,
                            left: files.get("left")?,
                            right: files.get("right")?,
                            layout: match files.get::<Option<LuaTable>>("layout")? {
                                Some(layout_table) => parse_cubemap_layout(&layout_table)?,
                                None => CubemapLayout::default(),
                            },
                        };
                        let maybe_filter = files.get::<Option<LuaMipmapFilter>>("filter")?;

                        let cubemap = CubemapTexture::try_from_files_async(
                            params,
                            maybe_filter.map(|filter| filter.into()),
                        )
                        .await
                        .map_err(simple_error_to_lua_error)?;

                        let (id, scene) = {
                            let app_state = state.read().map_err(|_| {
                                LuaError::RuntimeError("State lock poisoned".to_string())
                            })?;
                            let scene = Arc::clone(app_state.get_scene());

                            let mut scene_guard = scene.write().map_err(|_| {
                                LuaError::RuntimeError("Scene lock poisoned".to_string())
                            })?;
                            let id = scene_guard.register_cubemap(cubemap);
                            drop(scene_guard);
                            (id, scene)
                        };

                        renderer
                            .sync_scene(&scene)
                            .await
                            .map_err(simple_error_to_lua_error)?;

                        Ok(LuaCubemap::new(
                            id,
                            Arc::clone(&state),
                            Arc::clone(&renderer),
                        ))
                    }
                })?,
            )?;
        }

        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            table.set(
                "set_skybox",
                lua.create_function(move |_, (maybe_cubemap, maybe_options): SkyboxArgs| {
                    if let Some(cubemap) = maybe_cubemap {
                        let cubemap_id = cubemap.get_id();
                        let (tint, intensity) = parse_skybox_options(maybe_options.as_ref())?;

                        let has_cubemap = {
                            let state = state
                                .read()
                                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
                            let scene_guard = state
                                .get_scene()
                                .read()
                                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
                            scene_guard.has_cubemap(cubemap_id)
                        };
                        if !has_cubemap {
                            return Err(LuaError::RuntimeError(format!(
                                "Cubemap {:?} not found",
                                cubemap_id
                            )));
                        }
                        renderer
                            .set_skybox_cubemap(Some(cubemap_id), tint, intensity)
                            .map_err(simple_error_to_lua_error)
                    } else {
                        renderer
                            .set_skybox_cubemap(None, None, None)
                            .map_err(simple_error_to_lua_error)
                    }
                })?,
            )?;
        }

        Ok(table)
    }
}
impl UserData for LuaCubemap {
    fn add_fields<F: mlua::prelude::LuaUserDataFields<Self>>(fields: &mut F) {
        field_getter!(fields, "pixels_count", |instance| instance
            .get_pixels_count());
        field_getter!(fields, "mip_levels_count", |instance| instance
            .get_mip_levels_count());
        field_getter!(fields, "size", |instance| instance.get_size());
        field_getter!(fields, "filter", |instance| LuaMipmapFilter::from(
            instance.get_filter()
        ));
    }
}
impl FromLua for LuaCubemap {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(<LuaCubemap as Clone>::clone(&*ud.borrow::<Self>()?)),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaCubemap".to_string(),
                message: Some("expected LuaCubemap userdata".to_string()),
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::CubemapTextureFace;

    const TWILIGHT_LAYOUT: [(&str, &str); 6] = [
        ("front", "+x"),
        ("back", "-x"),
        ("up", "+y"),
        ("down", "-y"),
        ("left", "-z"),
        ("right", "+z"),
    ];

    fn layout_table(lua: &Lua, entries: &[(&str, &str)]) -> LuaTable {
        let table = lua.create_table().expect("create layout table");
        for (role, axis) in entries {
            table.set(*role, *axis).expect("set layout axis");
        }
        table
    }

    #[test]
    fn parses_twilight_layout_from_lua_table() {
        let lua = Lua::new();
        let table = layout_table(&lua, &TWILIGHT_LAYOUT);

        let layout = parse_cubemap_layout(&table).expect("layout should parse");

        assert_eq!(
            layout.get_direction(CubemapTextureFace::Front),
            CubemapFaceAxis::PositiveX
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Right),
            CubemapFaceAxis::PositiveZ
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Left),
            CubemapFaceAxis::NegativeZ
        );
    }

    #[test]
    fn rejects_layout_with_missing_role() {
        let lua = Lua::new();
        let table = layout_table(&lua, &TWILIGHT_LAYOUT[..5]);

        assert!(parse_cubemap_layout(&table).is_err());
    }

    #[test]
    fn rejects_layout_with_invalid_axis_name() {
        let lua = Lua::new();
        let mut entries = TWILIGHT_LAYOUT;
        entries[5] = ("right", "q");
        let table = layout_table(&lua, &entries);

        assert!(parse_cubemap_layout(&table).is_err());
    }

    #[test]
    fn rejects_layout_with_non_opposite_role_pairs() {
        let lua = Lua::new();
        let entries = [
            ("front", "+x"),
            ("back", "+y"),
            ("up", "+z"),
            ("down", "-y"),
            ("left", "-x"),
            ("right", "-z"),
        ];
        let table = layout_table(&lua, &entries);

        assert!(parse_cubemap_layout(&table).is_err());
    }
}
