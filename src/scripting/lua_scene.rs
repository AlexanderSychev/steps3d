//! Вспомогательные типы для работы со сценой из Lua-скриптов.

use super::lua_camera::LuaCamera;
use super::lua_engine::SharedLuaApplicationState;
use super::lua_errors::simple_error_to_lua_error;
use super::lua_light::LuaLight;
use super::lua_mesh::LuaMesh;
use super::lua_pivot::LuaPivot;
use crate::graphics::NodeId;
use glam::Vec3;
use mlua::{Error as LuaError, Lua, Result as LuaResult, UserDataMethods, Value};
use std::sync::Arc;

/// Макрос для регистрации методов трансформации (x, y, z) на узле сцены
macro_rules! transform_setter {
    ($methods:expr, $name:literal, $method:ident) => {
        $methods.add_method($name, |_, this, (x, y, z): (f32, f32, f32)| {
            let scene = {
                let state = this
                    .get_state()
                    .read()
                    .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                Arc::clone(state.get_scene())
            };
            let mut scene_guard = scene
                .write()
                .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;

            if let Some(node) = scene_guard.get_node_mut(this.get_node_id()) {
                node.local_transform
                    .$method(Vec3::new(x, y, z))
                    .map_err(simple_error_to_lua_error)?;
            }
            Ok(())
        });
    };
}

/// Извлечь NodeId из любого объекта сцены Luau (Mesh, Camera, Light, Pivot) или Nil
fn extract_parent_node_id(value: Value, _lua: &Lua) -> LuaResult<Option<NodeId>> {
    match value {
        Value::Nil => Ok(None),
        Value::UserData(ud) => {
            if let Ok(obj) = ud.borrow::<LuaPivot>() {
                return Ok(Some(obj.get_node_id()));
            }
            if let Ok(obj) = ud.borrow::<LuaMesh>() {
                return Ok(Some(obj.get_node_id()));
            }
            if let Ok(obj) = ud.borrow::<LuaCamera>() {
                return Ok(Some(obj.get_node_id()));
            }
            if let Ok(obj) = ud.borrow::<LuaLight>() {
                return Ok(Some(obj.get_node_id()));
            }
            Err(LuaError::FromLuaConversionError {
                from: "userdata",
                to: "SceneNode".to_string(),
                message: Some("expected Pivot, Mesh, Camera, Light or nil".to_string()),
            })
        }
        other => Err(LuaError::FromLuaConversionError {
            from: other.type_name(),
            to: "SceneNode".to_string(),
            message: Some("expected Pivot, Mesh, Camera, Light or nil".to_string()),
        }),
    }
}

/// Общий трейт для любых Luau-обёрток, привязанных к узлу сцены
pub trait LuaSceneObject {
    /// Получить идентификатор узла сцены
    fn get_node_id(&self) -> NodeId;
    /// Получить состояние приложения
    fn get_state(&self) -> &SharedLuaApplicationState;
}

/// Зарегистрировать все стандартные методы трансформации узла для типа T
pub fn register_transform_methods<T, M>(methods: &mut M)
where
    T: LuaSceneObject + 'static,
    M: UserDataMethods<T>,
{
    methods.add_method("get_position", |lua, this, ()| {
        let scene = {
            let state = this
                .get_state()
                .read()
                .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
            Arc::clone(state.get_scene())
        };
        let scene_guard = scene
            .read()
            .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;

        let node = scene_guard
            .get_node(this.get_node_id())
            .ok_or_else(|| LuaError::RuntimeError("Node not found".to_string()))?;

        let position = node.local_transform.get_position();
        let result = lua.create_table()?;
        result.set("x", position.x)?;
        result.set("y", position.y)?;
        result.set("z", position.z)?;

        Ok(result)
    });

    transform_setter!(methods, "set_position", set_position);
    transform_setter!(methods, "translate_local", translate_local);
    transform_setter!(methods, "translate_global", translate_global);
    transform_setter!(methods, "rotate", rotate);
    transform_setter!(methods, "turn", turn);
    transform_setter!(methods, "set_scale", set_scale);
    transform_setter!(methods, "increase", increase);
    transform_setter!(methods, "grow", grow);

    // Установить или сбросить родительский узел: obj:set_parent(parent_or_nil)
    methods.add_method("set_parent", |lua, this, parent_val: Value| {
        let maybe_parent_id = extract_parent_node_id(parent_val, lua)?;

        let scene = {
            let state = this
                .get_state()
                .read()
                .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
            Arc::clone(state.get_scene())
        };
        let mut scene_guard = scene
            .write()
            .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;

        scene_guard
            .set_parent(this.get_node_id(), maybe_parent_id)
            .map_err(simple_error_to_lua_error)?;

        Ok(())
    });

    // Получить родительский узел (возвращает LuaPivot или nil)
    methods.add_method("get_parent", |_, this, ()| -> LuaResult<Option<LuaPivot>> {
        let scene = {
            let state = this
                .get_state()
                .read()
                .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
            Arc::clone(state.get_scene())
        };
        let scene_guard = scene
            .read()
            .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;

        let node = scene_guard
            .get_node(this.get_node_id())
            .ok_or_else(|| LuaError::RuntimeError("Node not found".to_string()))?;

        Ok(node
            .get_parent()
            .map(|parent_id| LuaPivot::new(parent_id, Arc::clone(this.get_state()))))
    });

    // Удалить узел вместе со всеми его дочерними потомками: obj:destroy()
    methods.add_method("destroy", |_, this, ()| {
        let target_id = this.get_node_id();

        let scene = {
            let state = this
                .get_state()
                .read()
                .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
            Arc::clone(state.get_scene())
        };

        let removed_ids = {
            let mut scene_guard = scene
                .write()
                .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;
            scene_guard
                .remove_node(target_id)
                .map_err(simple_error_to_lua_error)?
        };

        // Если среди удалённых узлов оказалась активная камера — сбрасываем её
        {
            let mut state = this
                .get_state()
                .write()
                .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
            if let Some(active_cam) = state.get_active_camera()
                && removed_ids.contains(&active_cam)
            {
                state.set_active_camera(None);
            }
        }

        Ok(())
    });
}
