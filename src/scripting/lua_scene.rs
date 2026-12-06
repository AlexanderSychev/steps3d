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
        let state = this
            .get_state()
            .read()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        let node = state
            .get_scene()
            .get_node(this.get_node_id())
            .ok_or_else(|| LuaError::RuntimeError("Node not found".to_string()))?;

        let position = node.local_transform.get_position();
        let result = lua.create_table()?;
        result.set("x", position.x)?;
        result.set("y", position.y)?;
        result.set("z", position.z)?;

        Ok(result)
    });

    methods.add_method("set_position", |_, this, (x, y, z): (f32, f32, f32)| {
        let mut state = this
            .get_state()
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        if let Some(node) = state.get_scene_mut().get_node_mut(this.get_node_id()) {
            node.local_transform
                .set_position(Vec3::new(x, y, z))
                .map_err(simple_error_to_lua_error)?;
        }
        Ok(())
    });

    methods.add_method("translate_local", |_, this, (x, y, z): (f32, f32, f32)| {
        let mut state = this
            .get_state()
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        if let Some(node) = state.get_scene_mut().get_node_mut(this.get_node_id()) {
            node.local_transform
                .translate_local(Vec3::new(x, y, z))
                .map_err(simple_error_to_lua_error)?;
        }
        Ok(())
    });

    methods.add_method("translate_global", |_, this, (x, y, z): (f32, f32, f32)| {
        let mut state = this
            .get_state()
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        if let Some(node) = state.get_scene_mut().get_node_mut(this.get_node_id()) {
            node.local_transform
                .translate_global(Vec3::new(x, y, z))
                .map_err(simple_error_to_lua_error)?;
        }
        Ok(())
    });

    methods.add_method("rotate", |_, this, (x, y, z): (f32, f32, f32)| {
        let mut state = this
            .get_state()
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        if let Some(node) = state.get_scene_mut().get_node_mut(this.get_node_id()) {
            node.local_transform
                .rotate(Vec3::new(x, y, z))
                .map_err(simple_error_to_lua_error)?;
        }
        Ok(())
    });

    methods.add_method("turn", |_, this, (x, y, z): (f32, f32, f32)| {
        let mut state = this
            .get_state()
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        if let Some(node) = state.get_scene_mut().get_node_mut(this.get_node_id()) {
            node.local_transform
                .turn(Vec3::new(x, y, z))
                .map_err(simple_error_to_lua_error)?;
        }
        Ok(())
    });

    methods.add_method("set_scale", |_, this, (x, y, z): (f32, f32, f32)| {
        let mut state = this
            .get_state()
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        if let Some(node) = state.get_scene_mut().get_node_mut(this.get_node_id()) {
            node.local_transform
                .set_scale(Vec3::new(x, y, z))
                .map_err(simple_error_to_lua_error)?;
        }
        Ok(())
    });

    methods.add_method("increase", |_, this, (x, y, z): (f32, f32, f32)| {
        let mut state = this
            .get_state()
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        if let Some(node) = state.get_scene_mut().get_node_mut(this.get_node_id()) {
            node.local_transform
                .increase(Vec3::new(x, y, z))
                .map_err(simple_error_to_lua_error)?;
        }
        Ok(())
    });

    methods.add_method("grow", |_, this, (x, y, z): (f32, f32, f32)| {
        let mut state = this
            .get_state()
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        if let Some(node) = state.get_scene_mut().get_node_mut(this.get_node_id()) {
            node.local_transform
                .grow(Vec3::new(x, y, z))
                .map_err(simple_error_to_lua_error)?;
        }
        Ok(())
    });

    // Установить или сбросить родительский узел: obj:set_parent(parent_or_nil)
    methods.add_method("set_parent", |lua, this, parent_val: Value| {
        let maybe_parent_id = extract_parent_node_id(parent_val, lua)?;

        let mut state = this
            .get_state()
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        state
            .get_scene_mut()
            .set_parent(this.get_node_id(), maybe_parent_id)
            .map_err(simple_error_to_lua_error)?;

        Ok(())
    });

    // Получить родительский узел (возвращает LuaPivot или nil)
    methods.add_method("get_parent", |_, this, ()| -> LuaResult<Option<LuaPivot>> {
        let state = this
            .get_state()
            .read()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        let node = state
            .get_scene()
            .get_node(this.get_node_id())
            .ok_or_else(|| LuaError::RuntimeError("Node not found".to_string()))?;

        Ok(node
            .get_parent()
            .map(|parent_id| LuaPivot::new(parent_id, Arc::clone(this.get_state()))))
    });

    // Удалить узел вместе со всеми его дочерними потомками: obj:destroy()
    methods.add_method("destroy", |_, this, ()| {
        let target_id = this.get_node_id();

        let mut state = this
            .get_state()
            .write()
            .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

        let removed_ids = state
            .get_scene_mut()
            .remove_node(target_id)
            .map_err(simple_error_to_lua_error)?;

        // Если среди удалённых узлов оказалась активная камера — сбрасываем её
        if let Some(active_cam) = state.get_active_camera()
            && removed_ids.contains(&active_cam)
        {
            state.set_active_camera(None);
        }

        Ok(())
    });
}
