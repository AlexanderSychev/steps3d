//! Вспомогательные типы для работы со сценой из Lua-скриптов.

use super::lua_engine::SharedLuaApplicationState;
use super::lua_errors::simple_error_to_lua_error;
use crate::graphics::NodeId;
use glam::Vec3;
use mlua::{Error as LuaError, UserDataMethods};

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
}
