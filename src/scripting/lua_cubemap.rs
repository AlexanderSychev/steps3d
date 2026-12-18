//! Интеграция кубических карт в Luau-скрипты

use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use crate::graphics::CubemapId;
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use mlua::{Lua, Result as LuaResult, Table as LuaTable};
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

        Ok(table)
    }
}
