//! Интеграция кубических карт в Luau-скрипты

use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_mipmap_filter::LuaMipmapFilter;
use crate::graphics::{CubemapId, CubemapTexture, CubemapTextureParams};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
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
                lua.create_function(move |_, maybe_cubemap: Option<LuaCubemap>| {
                    if let Some(cubemap) = maybe_cubemap {
                        let cubemap_id = cubemap.get_id();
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
                            .set_skybox_cubemap(Some(cubemap_id))
                            .map_err(simple_error_to_lua_error)
                    } else {
                        renderer
                            .set_skybox_cubemap(None)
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
