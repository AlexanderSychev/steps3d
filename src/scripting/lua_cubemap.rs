//! Интеграция кубических карт в Luau-скрипты

use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_mipmap_filter::LuaMipmapFilter;
use crate::graphics::{CubemapId, CubemapTexture, CubemapTextureParams};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use mlua::{Error as LuaError, Lua, Result as LuaResult, Table as LuaTable, UserData};
use std::sync::Arc;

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

                    let mut app_state = state
                        .write()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                    let id = app_state.get_scene_mut().register_cubemap(cubemap);

                    Ok(LuaCubemap::new(
                        id,
                        Arc::clone(&state),
                        Arc::clone(&renderer),
                    ))
                }
            })?,
        )?;

        Ok(table)
    }
}
impl UserData for LuaCubemap {}
