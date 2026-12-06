//! Интеграция сеток с Luau-скриптами

use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_material::LuaMaterial;
use super::lua_scene::{LuaSceneObject, register_transform_methods};
use crate::graphics::Mesh;
use crate::graphics::{NodeId, SceneNodeContent};
use crate::opengl::RenderPipeline;
use glam::{Vec2, Vec3};
use mlua::{Error as LuaError, Lua, Result as LuaResult, Table, UserData, UserDataMethods};
use std::sync::Arc;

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

    /// Общий хелпер: зарегистрировать меш в сцене, создать узел и синхронизировать с GPU
    fn register_and_spawn(
        state: &SharedLuaApplicationState,
        renderer: &RenderPipeline,
        mesh: Mesh,
        material: Option<LuaMaterial>,
    ) -> LuaResult<Self> {
        let mut app_state = state
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        let material_id = material.map(|item| item.get_id());
        let mesh_id = app_state.get_scene_mut().register_mesh(mesh);
        let node_id = app_state
            .get_scene_mut()
            .create_mesh_node(mesh_id, material_id)
            .map_err(simple_error_to_lua_error)?;

        renderer
            .sync_scene(app_state.get_scene())
            .map_err(simple_error_to_lua_error)?;

        Ok(Self::new(node_id, Arc::clone(state)))
    }
}
impl LuaStaticMethods for LuaMesh {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let mesh_subtable = lua.create_table()?;

        // 1. Прямоугольник: cranberry.Mesh.new_quad(material?, width?, height?)
        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            mesh_subtable.set(
                "new_quad",
                lua.create_function(
                    move |_,
                          (material, width, height): (
                        Option<LuaMaterial>,
                        Option<f32>,
                        Option<f32>,
                    )| {
                        let size = match (width, height) {
                            (Some(w), Some(h)) => Some(Vec2::new(w, h)),
                            (Some(w), None) => Some(Vec2::new(w, w)),
                            _ => None,
                        };
                        let mesh = Mesh::try_new_quad(size).map_err(simple_error_to_lua_error)?;
                        LuaMesh::register_and_spawn(&state, &renderer, mesh, material)
                    },
                )?,
            )?;
        }

        // 2. Куб / параллелепипед: cranberry.Mesh.new_cube(material?, width?, height?, depth?)
        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            mesh_subtable.set(
                "new_cube",
                lua.create_function(
                    move |_,
                          (material, width, height, depth): (
                        Option<LuaMaterial>,
                        Option<f32>,
                        Option<f32>,
                        Option<f32>,
                    )| {
                        let size = match (width, height, depth) {
                            (Some(w), Some(h), Some(d)) => Some(Vec3::new(w, h, d)),
                            (Some(w), None, None) => Some(Vec3::splat(w)),
                            _ => None,
                        };
                        let mesh = Mesh::try_new_cube(size).map_err(simple_error_to_lua_error)?;
                        LuaMesh::register_and_spawn(&state, &renderer, mesh, material)
                    },
                )?,
            )?;
        }

        // 3. Сфера: cranberry.Mesh.new_sphere(radius, rings, sectors, material?)
        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            mesh_subtable.set(
                "new_sphere",
                lua.create_function(
                    move |_,
                          (radius, rings, sectors, material): (
                        f32,
                        u32,
                        u32,
                        Option<LuaMaterial>,
                    )| {
                        let mesh = Mesh::try_new_sphere(radius, rings, sectors)
                            .map_err(simple_error_to_lua_error)?;
                        LuaMesh::register_and_spawn(&state, &renderer, mesh, material)
                    },
                )?,
            )?;
        }

        // 4. Тор: cranberry.Mesh.new_torus(major_radius, minor_radius, rings, sides, material?)
        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            mesh_subtable.set(
                "new_torus",
                lua.create_function(
                    move |_,
                          (major_radius, minor_radius, rings, sides, material): (
                        f32,
                        f32,
                        u32,
                        u32,
                        Option<LuaMaterial>,
                    )| {
                        let mesh = Mesh::try_new_torus(major_radius, minor_radius, rings, sides)
                            .map_err(simple_error_to_lua_error)?;
                        LuaMesh::register_and_spawn(&state, &renderer, mesh, material)
                    },
                )?,
            )?;
        }

        // 5. Конус: cranberry.Mesh.new_cone(radius, height, sectors, material?)
        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            mesh_subtable.set(
                "new_cone",
                lua.create_function(
                    move |_,
                          (radius, height, sectors, material): (
                        f32,
                        f32,
                        u32,
                        Option<LuaMaterial>,
                    )| {
                        let mesh = Mesh::try_new_cone(radius, height, sectors)
                            .map_err(simple_error_to_lua_error)?;
                        LuaMesh::register_and_spawn(&state, &renderer, mesh, material)
                    },
                )?,
            )?;
        }

        // 6. Цилиндр: cranberry.Mesh.new_cylinder(radius, height, sectors, material?)
        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            mesh_subtable.set(
                "new_cylinder",
                lua.create_function(
                    move |_,
                          (radius, height, sectors, material): (
                        f32,
                        f32,
                        u32,
                        Option<LuaMaterial>,
                    )| {
                        let mesh = Mesh::try_new_cylinder(radius, height, sectors)
                            .map_err(simple_error_to_lua_error)?;
                        LuaMesh::register_and_spawn(&state, &renderer, mesh, material)
                    },
                )?,
            )?;
        }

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
            let mut state = this
                .state
                .write()
                .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

            let node = state
                .get_scene()
                .get_node(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError("Node not found".to_string()))?;
            if let SceneNodeContent::Mesh(mesh_id, old_material) = node.get_content() {
                let material_id = material.map(|item| item.get_id()).or(old_material);
                let node_id = state
                    .get_scene_mut()
                    .create_mesh_node(mesh_id, material_id)
                    .map_err(simple_error_to_lua_error)?;
                Ok(LuaMesh::new(node_id, Arc::clone(&this.state)))
            } else {
                Err(LuaError::RuntimeError("Node is not a mesh".to_string()))
            }
        })
    }
}
