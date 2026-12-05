//! Интеграция узлов сцены в Luau-скрипты

use crate::graphics::NodeId;
use crate::graphics::Scene;
use glam::Vec3;
use mlua::{Error, UserData, UserDataMethods};
use std::sync::{Arc, RwLock};

/// Обёртка над узлом сцены для использования в Lua-скриптах
#[derive(Debug, Clone)]
pub struct LuaNode {
    /// Идентификатор узла
    node_id: NodeId,
    /// Ссылка на сцену
    scene: Arc<RwLock<Scene>>,
}
impl LuaNode {
    /// Создать обертку
    pub fn new(node_id: NodeId, scene: Arc<RwLock<Scene>>) -> Self {
        Self { node_id, scene }
    }
}
impl UserData for LuaNode {
    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("get_position", |lua, this, ()| {
            let scene = this
                .scene
                .read()
                .map_err(|e| Error::RuntimeError(e.to_string()))?;

            let maybe_node = scene.get_node(this.node_id);
            let node =
                maybe_node.ok_or_else(|| Error::RuntimeError(String::from("Node not found")))?;

            let position = node.local_transform.get_position();
            let result = lua.create_table()?;
            result.set("x", position.x)?;
            result.set("y", position.y)?;
            result.set("z", position.z)?;

            Ok(())
        });

        methods.add_method("set_position", |_, this, (x, y, z): (f32, f32, f32)| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            if let Some(node) = scene.get_node_mut(this.node_id) {
                node.local_transform
                    .set_position(Vec3::new(x, y, z))
                    .map_err(|e| mlua::Error::external(e.to_string()))?;
            }
            Ok(())
        });

        methods.add_method("translate_local", |_, this, (x, y, z): (f32, f32, f32)| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            if let Some(node) = scene.get_node_mut(this.node_id) {
                node.local_transform
                    .translate_local(Vec3::new(x, y, z))
                    .map_err(|e| mlua::Error::external(e.to_string()))?;
            }
            Ok(())
        });

        methods.add_method("translate_global", |_, this, (x, y, z): (f32, f32, f32)| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            if let Some(node) = scene.get_node_mut(this.node_id) {
                node.local_transform
                    .translate_global(Vec3::new(x, y, z))
                    .map_err(|e| mlua::Error::external(e.to_string()))?;
            }
            Ok(())
        });

        methods.add_method("rotate", |_, this, (x, y, z): (f32, f32, f32)| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            if let Some(node) = scene.get_node_mut(this.node_id) {
                node.local_transform
                    .rotate(Vec3::new(x, y, z))
                    .map_err(|e| mlua::Error::external(e.to_string()))?;
            }
            Ok(())
        });

        methods.add_method("turn", |_, this, (x, y, z): (f32, f32, f32)| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            if let Some(node) = scene.get_node_mut(this.node_id) {
                node.local_transform
                    .turn(Vec3::new(x, y, z))
                    .map_err(|e| mlua::Error::external(e.to_string()))?;
            }
            Ok(())
        });

        methods.add_method("set_scale", |_, this, (x, y, z): (f32, f32, f32)| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            if let Some(node) = scene.get_node_mut(this.node_id) {
                node.local_transform
                    .set_scale(Vec3::new(x, y, z))
                    .map_err(|e| mlua::Error::external(e.to_string()))?;
            }
            Ok(())
        });

        methods.add_method("increase", |_, this, (x, y, z): (f32, f32, f32)| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            if let Some(node) = scene.get_node_mut(this.node_id) {
                node.local_transform
                    .increase(Vec3::new(x, y, z))
                    .map_err(|e| mlua::Error::external(e.to_string()))?;
            }
            Ok(())
        });

        methods.add_method("grow", |_, this, (x, y, z): (f32, f32, f32)| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            if let Some(node) = scene.get_node_mut(this.node_id) {
                node.local_transform
                    .grow(Vec3::new(x, y, z))
                    .map_err(|e| mlua::Error::external(e.to_string()))?;
            }
            Ok(())
        });
    }
}
