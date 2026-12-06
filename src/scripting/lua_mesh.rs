//! Интеграция сеток с Luau-скриптами

use crate::graphics::{NodeId, SceneNodeContent};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_material::LuaMaterial;
use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_scene::{LuaSceneObject, register_transform_methods};
use mlua::{UserData, UserDataMethods, Result as LuaResult, Table, Lua};
use std::sync::Arc;
use crate::opengl::RenderPipeline;
use crate::graphics::Mesh;

/// Обертка над сеткой для Luau-скриптов
#[derive(Debug, Clone)]
pub struct LuaMesh {
    /// Идентификатор источника света
    node_id: NodeId,
    /// Ссылка на состояние Luau-приложения
    state: SharedLuaApplicationState,
}
impl LuaMesh {
    /// Создать обертку
    pub fn new(node_id: NodeId, state: SharedLuaApplicationState) -> Self {
        Self { node_id, state }
    }
}
impl LuaStaticMethods for LuaMesh {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let mesh_subtable = lua.create_table()?;

        // Конструктор куба
        let state_for_new_cube = Arc::clone(&state);
        let renderer_for_new_cube = Arc::clone(&renderer);
        mesh_subtable.set(
            "new_cube",
            lua.create_function(move |_, material: Option<LuaMaterial>| {
                let mut state = state_for_new_cube
                    .write()
                    .map_err(|_| mlua::Error::RuntimeError("State lock poisoned".to_string()))?;

                let material_id = material.map(|item| item.get_id());
                let mesh =
                    Mesh::try_new_cube(None).map_err(|e| mlua::Error::external(e.to_string()))?;
                let mesh_id = state.get_scene_mut().register_mesh(mesh);
                let node_id = state
                    .get_scene_mut()
                    .create_mesh_node(mesh_id, material_id)
                    .map_err(|e| mlua::Error::external(e.to_string()))?;

                renderer_for_new_cube
                    .sync_scene(state.get_scene())
                    .map_err(|e| mlua::Error::external(e.to_string()))?;

                Ok(LuaMesh::new(node_id, Arc::clone(&state_for_new_cube)))
            })?,
        )?;

        Ok(mesh_subtable)
    }
}
impl LuaSceneObject for LuaMesh {
    fn get_node_id(&self) -> NodeId {
        self.node_id
    }

    fn get_state(&self) -> &SharedLuaApplicationState {
        &self.state
    }
}
impl UserData for LuaMesh {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        register_transform_methods(methods);

        methods.add_method("fork", |_, this, material: Option<LuaMaterial>| {
            let mut state = this.state
                .write()
                .map_err(|_| mlua::Error::RuntimeError("State lock poisoned".to_string()))?;

            let node = state
                .get_scene()
                .get_node(this.node_id)
                .ok_or_else(|| mlua::Error::RuntimeError("Node not found".to_string()))?;
            if let SceneNodeContent::Mesh(mesh_id, old_material) = node.get_content() {
                let material_id = material.map(|item| item.get_id()).or(old_material);
                let node_id = state
                    .get_scene_mut()
                    .create_mesh_node(mesh_id, material_id)
                    .map_err(simple_error_to_lua_error)?;
                Ok(LuaMesh::new(node_id, Arc::clone(&this.state)))
            } else {
                Err(mlua::Error::RuntimeError("Node is not a mesh".to_string()))
            }
        })
    }
}
