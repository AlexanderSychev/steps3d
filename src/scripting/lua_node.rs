//! Интеграция узлов сцены в Luau-скрипты

use super::lua_engine::SharedLuaApplicationState;
use super::lua_scene::{LuaSceneObject, register_transform_methods};
use crate::graphics::NodeId;
use mlua::{UserData, UserDataMethods};

/// Luau-обёртка над узлом сцены
#[derive(Debug, Clone)]
pub struct LuaNode {
    /// Идентификатор узла
    node_id: NodeId,
    /// Ссылка на состояние Luau-приложения
    state: SharedLuaApplicationState,
}
impl LuaNode {
    /// Создать обертку
    pub fn new(node_id: NodeId, state: SharedLuaApplicationState) -> Self {
        Self { node_id, state }
    }
}
impl LuaSceneObject for LuaNode {
    fn get_node_id(&self) -> NodeId {
        self.node_id
    }

    fn get_state(&self) -> &SharedLuaApplicationState {
        &self.state
    }
}
impl UserData for LuaNode {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        register_transform_methods(methods);
    }
}
