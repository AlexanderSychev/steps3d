//! Интеграция опорной точки (pivot) в Luau-скрипты

use crate::graphics::NodeId;
use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use mlua::{Error as LuaError, Lua, Result as LuaResult, Table, UserData, UserDataMethods};
use crate::opengl::RenderPipeline;
use std::sync::Arc;
use super::lua_scene::{LuaSceneObject, register_transform_methods};

/// Обертка над опорной точкой для Luau-скриптов
#[derive(Debug, Clone)]
pub struct LuaPivot {
    /// Идентификатор источника света
    node_id: NodeId,
    /// Ссылка на состояние Luau-приложения
    state: SharedLuaApplicationState,
}
impl LuaPivot {
    /// Создать обертку
    pub fn new(node_id: NodeId, state: SharedLuaApplicationState) -> Self {
        Self { node_id, state }
    }
}
impl LuaSceneObject for LuaPivot {
    fn get_node_id(&self) -> NodeId {
        self.node_id
    }

    fn get_state(&self) -> &SharedLuaApplicationState {
        &self.state
    }
}
impl LuaStaticMethods for LuaPivot {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        _renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let subtable = lua.create_table()?;

        {
            let state = state.clone();
            subtable.set(
                "new",
                lua.create_function(move |_, ()| {
                    let mut app_state = state
                        .write()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

                    let node_id = app_state
                        .get_scene_mut()
                        .create_pivot();

                    Ok(Self::new(node_id, Arc::clone(&state)))
                })?,
            )?;
        }

        Ok(subtable)
    }
}
impl UserData for LuaPivot {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        register_transform_methods(methods);
    }
}
