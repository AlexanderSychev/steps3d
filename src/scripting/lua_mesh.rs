//! Интеграция сеток с Luau-скриптами

use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_material::LuaMaterial;
use super::lua_scene::{LuaSceneObject, register_transform_methods};
use crate::graphics::{Mesh, MeshUsageHint};
use crate::graphics::{NodeId, SceneNodeContent};
use crate::opengl::RenderPipeline;
use glam::{Vec2, Vec3};
use mlua::{
    Error as LuaError, FromLua, Function, Lua, Result as LuaResult, Table, UserData,
    UserDataMethods, Value,
};
use std::cell::RefCell;
use std::sync::Arc;

/// Luau-обертка над перечислением `MeshUsageHint`
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LuaMeshUsageHint(MeshUsageHint);
impl From<MeshUsageHint> for LuaMeshUsageHint {
    fn from(hint: MeshUsageHint) -> Self {
        Self(hint)
    }
}
impl From<LuaMeshUsageHint> for MeshUsageHint {
    fn from(value: LuaMeshUsageHint) -> Self {
        value.0
    }
}
impl UserData for LuaMeshUsageHint {}
impl FromLua for LuaMeshUsageHint {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(*ud.borrow::<Self>()?),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaMeshUsageHint".to_string(),
                message: Some("expected LuaMeshUsageHint userdata".to_string()),
            }),
        }
    }
}

fn lua_vertex_index_to_mesh_index(index: usize) -> LuaResult<usize> {
    index.checked_sub(1).ok_or_else(|| {
        LuaError::RuntimeError(
            "Lua vertex indices are 1-based; index must be at least 1".to_string(),
        )
    })
}

fn mesh_vertex_index_to_lua_index(index: usize) -> LuaResult<usize> {
    index.checked_add(1).ok_or_else(|| {
        LuaError::RuntimeError("Mesh vertex index cannot be represented in Lua".to_string())
    })
}

/// Обертка над сеткой для Luau-скриптов
#[derive(Clone)]
pub struct LuaMesh {
    /// Идентификатор источника света
    node_id: NodeId,
    /// Ссылка на состояние Luau-приложения
    state: SharedLuaApplicationState,
    /// Ссылка на рендерер
    renderer: Arc<RenderPipeline>,
}
impl LuaMesh {
    /// Создать обертку
    pub fn new(
        node_id: NodeId,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> Self {
        Self {
            node_id,
            state,
            renderer,
        }
    }

    /// Общий хелпер: зарегистрировать меш в сцене, создать узел и синхронизировать с GPU
    async fn register_and_spawn(
        state: &SharedLuaApplicationState,
        renderer: &Arc<RenderPipeline>,
        mesh: Mesh,
        material: Option<LuaMaterial>,
    ) -> LuaResult<Self> {
        let (node_id, scene) = {
            let app_state = state
                .read()
                .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
            let scene = Arc::clone(app_state.get_scene());

            let mut scene_guard = scene
                .write()
                .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;
            let material_id = material.map(|item| item.get_id());
            let mesh_id = scene_guard.register_mesh(mesh);
            let node_id = scene_guard
                .create_mesh_node(mesh_id, material_id)
                .map_err(simple_error_to_lua_error)?;

            drop(scene_guard);
            (node_id, scene)
        };

        renderer
            .sync_scene(&scene)
            .await
            .map_err(simple_error_to_lua_error)?;

        Ok(Self::new(node_id, Arc::clone(state), Arc::clone(renderer)))
    }
}
impl LuaStaticMethods for LuaMesh {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let mesh_subtable = lua.create_table()?;

        let usage_hint_subtable = lua.create_table()?;
        usage_hint_subtable.set("Static", LuaMeshUsageHint::from(MeshUsageHint::Static))?;
        usage_hint_subtable.set("Dynamic", LuaMeshUsageHint::from(MeshUsageHint::Dynamic))?;
        mesh_subtable.set("MeshUsageHint", usage_hint_subtable)?;

        // 1. Прямоугольник: cranberry.Mesh.new_quad(material?, width?, height?)
        {
            let state = Arc::clone(&state);
            let renderer = Arc::clone(&renderer);
            mesh_subtable.set(
                "new_quad",
                lua.create_async_function(
                    move |_,
                          (material, width, height, maybe_usage_hint): (
                        Option<LuaMaterial>,
                        Option<f32>,
                        Option<f32>,
                        Option<LuaMeshUsageHint>,
                    )| {
                        let size = match (width, height) {
                            (Some(w), Some(h)) => Some(Vec2::new(w, h)),
                            (Some(w), None) => Some(Vec2::new(w, w)),
                            _ => None,
                        };
                        let state = Arc::clone(&state);
                        let renderer = Arc::clone(&renderer);
                        async move {
                            let mesh = Mesh::try_new_quad(
                                size,
                                maybe_usage_hint.map(|value| value.into()),
                            )
                            .map_err(simple_error_to_lua_error)?;
                            LuaMesh::register_and_spawn(&state, &renderer, mesh, material).await
                        }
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
                lua.create_async_function(
                    move |_,
                          (material, width, height, depth, maybe_usage_hint): (
                        Option<LuaMaterial>,
                        Option<f32>,
                        Option<f32>,
                        Option<f32>,
                        Option<LuaMeshUsageHint>,
                    )| {
                        let size = match (width, height, depth) {
                            (Some(w), Some(h), Some(d)) => Some(Vec3::new(w, h, d)),
                            (Some(w), None, None) => Some(Vec3::splat(w)),
                            _ => None,
                        };
                        let state = Arc::clone(&state);
                        let renderer = Arc::clone(&renderer);
                        async move {
                            let mesh = Mesh::try_new_cube(
                                size,
                                maybe_usage_hint.map(|value| value.into()),
                            )
                            .map_err(simple_error_to_lua_error)?;
                            LuaMesh::register_and_spawn(&state, &renderer, mesh, material).await
                        }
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
                lua.create_async_function(
                    move |_,
                          (radius, rings, sectors, material, maybe_usage_hint): (
                        f32,
                        u32,
                        u32,
                        Option<LuaMaterial>,
                        Option<LuaMeshUsageHint>,
                    )| {
                        let state = Arc::clone(&state);
                        let renderer = Arc::clone(&renderer);
                        async move {
                            let mesh = Mesh::try_new_sphere(
                                radius,
                                rings,
                                sectors,
                                maybe_usage_hint.map(|value| value.into()),
                            )
                            .map_err(simple_error_to_lua_error)?;
                            LuaMesh::register_and_spawn(&state, &renderer, mesh, material).await
                        }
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
                lua.create_async_function(
                    move |_,
                          (
                        major_radius,
                        minor_radius,
                        rings,
                        sides,
                        material,
                        maybe_usage_hint,
                    ): (
                        f32,
                        f32,
                        u32,
                        u32,
                        Option<LuaMaterial>,
                        Option<LuaMeshUsageHint>,
                    )| {
                        let state = Arc::clone(&state);
                        let renderer = Arc::clone(&renderer);
                        async move {
                            let mesh = Mesh::try_new_torus(
                                major_radius,
                                minor_radius,
                                rings,
                                sides,
                                maybe_usage_hint.map(|value| value.into()),
                            )
                            .map_err(simple_error_to_lua_error)?;
                            LuaMesh::register_and_spawn(&state, &renderer, mesh, material).await
                        }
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
                lua.create_async_function(
                    move |_,
                          (radius, height, sectors, material, maybe_usage_hint): (
                        f32,
                        f32,
                        u32,
                        Option<LuaMaterial>,
                        Option<LuaMeshUsageHint>,
                    )| {
                        let state = Arc::clone(&state);
                        let renderer = Arc::clone(&renderer);
                        async move {
                            let mesh = Mesh::try_new_cone(
                                radius,
                                height,
                                sectors,
                                maybe_usage_hint.map(|value| value.into()),
                            )
                            .map_err(simple_error_to_lua_error)?;
                            LuaMesh::register_and_spawn(&state, &renderer, mesh, material).await
                        }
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
                lua.create_async_function(
                    move |_,
                          (radius, height, sectors, material, maybe_usage_hint): (
                        f32,
                        f32,
                        u32,
                        Option<LuaMaterial>,
                        Option<LuaMeshUsageHint>,
                    )| {
                        let state = Arc::clone(&state);
                        let renderer = Arc::clone(&renderer);
                        async move {
                            let mesh = Mesh::try_new_cylinder(
                                radius,
                                height,
                                sectors,
                                maybe_usage_hint.map(|value| value.into()),
                            )
                            .map_err(simple_error_to_lua_error)?;
                            LuaMesh::register_and_spawn(&state, &renderer, mesh, material).await
                        }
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

        methods.add_async_method("update", |lua, this, callback: Function| {
            let state = Arc::clone(&this.state);
            let renderer = Arc::clone(&this.renderer);
            let node_id = this.node_id;

            async move {
                // 1. Получаем ссылку на SharedScene и сразу отпускаем app_state
                let scene = {
                    let app_state = state
                        .read()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                    Arc::clone(app_state.get_scene())
                };

                // 2. Синхронно редактируем вершины под write-локом сцены
                {
                    let mut scene_guard = scene
                        .write()
                        .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;

                    let mesh_id = {
                        let node = scene_guard
                            .get_node(node_id)
                            .ok_or_else(|| LuaError::RuntimeError("Node not found".to_string()))?;
                        match node.get_content() {
                            SceneNodeContent::Mesh(mesh_id, _) => mesh_id,
                            _ => {
                                return Err(LuaError::RuntimeError(
                                    "Node is not a mesh".to_string(),
                                ));
                            }
                        }
                    };

                    // Внутри get_mesh_mut сработает Arc::make_mut (Copy-on-Write) и обновится revision
                    let mesh = scene_guard
                        .get_mesh_mut(mesh_id)
                        .ok_or_else(|| LuaError::RuntimeError("Mesh not found".to_string()))?;

                    let guard = RefCell::new(mesh.edit_mesh());
                    lua.scope(|scope| {
                        let guard_for_count = &guard;
                        let get_vertices_count =
                            scope.create_function(move |_, _guard: Table| {
                                let guard = guard_for_count.try_borrow().map_err(|_| {
                                    LuaError::RuntimeError(
                                        "Mesh update guard is already borrowed".to_string(),
                                    )
                                })?;
                                Ok(guard.get_vertices_count())
                            })?;

                        let guard_for_triangles = &guard;
                        let get_triangles = scope.create_function(move |lua, _guard: Table| {
                            let guard = guard_for_triangles.try_borrow().map_err(|_| {
                                LuaError::RuntimeError(
                                    "Mesh update guard is already borrowed".to_string(),
                                )
                            })?;
                            let lua_triangles = lua.create_table()?;
                            for (a, b, c) in guard.get_triangles() {
                                let triangle = lua.create_table()?;
                                triangle.push(mesh_vertex_index_to_lua_index(a)?)?;
                                triangle.push(mesh_vertex_index_to_lua_index(b)?)?;
                                triangle.push(mesh_vertex_index_to_lua_index(c)?)?;
                                lua_triangles.push(triangle)?;
                            }
                            Ok(lua_triangles)
                        })?;

                        let guard_for_position = &guard;
                        let set_position = scope.create_function(
                            move |_, (_guard, index, x, y, z): (Table, usize, f32, f32, f32)| {
                                let mut guard =
                                    guard_for_position.try_borrow_mut().map_err(|_| {
                                        LuaError::RuntimeError(
                                            "Mesh update guard is already borrowed".to_string(),
                                        )
                                    })?;
                                guard
                                    .set_position(
                                        lua_vertex_index_to_mesh_index(index)?,
                                        Vec3::new(x, y, z),
                                    )
                                    .map_err(simple_error_to_lua_error)
                            },
                        )?;

                        let guard_for_move_position = &guard;
                        let move_position = scope.create_function(
                            move |_, (_guard, index, x, y, z): (Table, usize, f32, f32, f32)| {
                                let mut guard =
                                    guard_for_move_position.try_borrow_mut().map_err(|_| {
                                        LuaError::RuntimeError(
                                            "Mesh update guard is already borrowed".to_string(),
                                        )
                                    })?;
                                guard
                                    .move_position(
                                        lua_vertex_index_to_mesh_index(index)?,
                                        Vec3::new(x, y, z),
                                    )
                                    .map_err(simple_error_to_lua_error)
                            },
                        )?;

                        let guard_for_texture_coords = &guard;
                        let set_texture_coords = scope.create_function(
                            move |_, (_guard, index, u, v): (Table, usize, f32, f32)| {
                                let mut guard =
                                    guard_for_texture_coords.try_borrow_mut().map_err(|_| {
                                        LuaError::RuntimeError(
                                            "Mesh update guard is already borrowed".to_string(),
                                        )
                                    })?;
                                guard
                                    .set_texture_coords(
                                        lua_vertex_index_to_mesh_index(index)?,
                                        Vec2::new(u, v),
                                    )
                                    .map_err(simple_error_to_lua_error)
                            },
                        )?;

                        let guard_for_move_texture_coords = &guard;
                        let move_texture_coords = scope.create_function(
                            move |_, (_guard, index, u, v): (Table, usize, f32, f32)| {
                                let mut guard = guard_for_move_texture_coords
                                    .try_borrow_mut()
                                    .map_err(|_| {
                                        LuaError::RuntimeError(
                                            "Mesh update guard is already borrowed".to_string(),
                                        )
                                    })?;
                                guard
                                    .move_texture_coords(
                                        lua_vertex_index_to_mesh_index(index)?,
                                        Vec2::new(u, v),
                                    )
                                    .map_err(simple_error_to_lua_error)
                            },
                        )?;

                        let lua_bridge = lua.create_table()?;
                        lua_bridge.set("get_vertices_count", get_vertices_count)?;
                        lua_bridge.set("get_triangles", get_triangles)?;
                        lua_bridge.set("set_position", set_position)?;
                        lua_bridge.set("move_position", move_position)?;
                        lua_bridge.set("set_texture_coords", set_texture_coords)?;
                        lua_bridge.set("move_texture_coords", move_texture_coords)?;

                        callback.call::<()>(lua_bridge)
                    })?;
                } // <-- guard и scene_guard полностью сброшены до .await!

                // 3. Асинхронно отправляем обновлённые вершины в VBO OpenGL
                renderer
                    .sync_scene(&scene)
                    .await
                    .map_err(simple_error_to_lua_error)
            }
        });

        methods.add_method("fork", |_, this, material: Option<LuaMaterial>| {
            let scene = {
                let state = this
                    .state
                    .read()
                    .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                Arc::clone(state.get_scene())
            };
            let mut scene_guard = scene
                .write()
                .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;
            let node = scene_guard
                .get_node(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError("Node not found".to_string()))?;
            if let SceneNodeContent::Mesh(mesh_id, old_material) = node.get_content() {
                let material_id = material.map(|item| item.get_id()).or(old_material);
                let node_id = scene_guard
                    .create_mesh_node(mesh_id, material_id)
                    .map_err(simple_error_to_lua_error)?;
                Ok(LuaMesh::new(
                    node_id,
                    Arc::clone(&this.state),
                    Arc::clone(&this.renderer),
                ))
            } else {
                Err(LuaError::RuntimeError("Node is not a mesh".to_string()))
            }
        })
    }
}
