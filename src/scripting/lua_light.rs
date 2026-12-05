//! Интеграция источников освещения в Luau-скрипты

use super::lua_color::LuaColor;
use super::lua_engine::StaticMethods;
use crate::graphics::{
    DEFAULT_LIGHT_COLOR, DEFAULT_LIGHT_INTENSITY, DEFAULT_LIGHT_RANGE, LightSource, NodeId, Scene,
};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use glam::Vec3;
use mlua::{
    Error as LuaError, FromLua, Lua, Result as LuaResult, Table, UserData, UserDataFields,
    UserDataMethods, Value,
};
use palette::Srgba;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use std::sync::{Arc, RwLock};

/// Обертка над источником света для Luau-скриптов
#[derive(Debug, Clone, CopyGetters)]
pub struct LuaLight {
    /// Идентификатор источника света
    #[getset(get_copy = "pub with_prefix")]
    node_id: NodeId,
    /// Ссылка на сцену
    #[getset(skip)]
    scene: Arc<RwLock<Scene>>,
}
impl LuaLight {
    /// Создать обертку
    pub fn new(node_id: NodeId, scene: Arc<RwLock<Scene>>) -> Self {
        Self { node_id, scene }
    }
}
impl StaticMethods for LuaLight {
    fn create_static_methods(
        lua: &Lua,
        scene: Arc<RwLock<Scene>>,
        _renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let light_subtable = lua.create_table()?;
        light_subtable.set(
            "new",
            lua.create_function(move |_, params: Table| {
                let maybe_type = params.get::<Option<String>>("type")?;
                let maybe_intensity = params.get::<Option<f32>>("intensity")?;

                let light_type = maybe_type.unwrap_or_else(|| "point".to_string());
                let intensity = maybe_intensity.unwrap_or(DEFAULT_LIGHT_INTENSITY);
                let range = params
                    .get::<Option<f32>>("range")?
                    .unwrap_or(DEFAULT_LIGHT_RANGE);
                let color = params
                    .get::<Option<LuaColor>>("color")?
                    .map(|c| Srgba::<u8>::from(c).color)
                    .unwrap_or(DEFAULT_LIGHT_COLOR);
                let inner_angle = params
                    .get::<Option<f32>>("inner_angle")?
                    .unwrap_or(FRAC_PI_4);
                let outer_angle = params
                    .get::<Option<f32>>("outer_angle")?
                    .unwrap_or(FRAC_PI_2);

                let mut scene_guard = scene
                    .write()
                    .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;
                let id = match light_type.as_str() {
                    "point" => scene_guard
                        .create_point_light(intensity, range, color)
                        .map_err(|err| LuaError::RuntimeError(err.to_string())),
                    "directional" => scene_guard
                        .create_directional_light(intensity, color)
                        .map_err(|err| LuaError::RuntimeError(err.to_string())),
                    "spot" => scene_guard
                        .create_spot_light(intensity, inner_angle, outer_angle, range, color)
                        .map_err(|err| LuaError::RuntimeError(err.to_string())),
                    _ => Err(LuaError::RuntimeError(format!(
                        "Unknown light type: {}",
                        light_type
                    ))),
                }?;

                Ok(LuaLight::new(id, Arc::clone(&scene)))
            })?,
        )?;
        Ok(light_subtable)
    }
}
impl UserData for LuaLight {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        // Свойство "type" (только чтение)
        fields.add_field_method_get("type", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;

            let light = scene
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;

            match light {
                LightSource::Point(_) => Ok("point"),
                LightSource::Directional(_) => Ok("directional"),
                LightSource::Spot(_) => Ok("spot"),
            }
        });

        // Свойство "intensity"
        fields.add_field_method_get("intensity", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = scene
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok(light.get_intensity())
        });
        fields.add_field_method_set("intensity", |_, this, value: f32| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            let light = scene
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            light
                .set_intensity(value)
                .map_err(|e| LuaError::RuntimeError(e.to_string()))
        });

        // Свойство "color"
        fields.add_field_method_get("color", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = scene
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok(LuaColor::from(Srgba::from(light.get_color())))
        });
        fields.add_field_method_set("color", |_, this, value: LuaColor| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            let light = scene
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            light.set_color(Srgba::<u8>::from(value).color);
            Ok(())
        });

        // Свойство "range"
        fields.add_field_method_get("range", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = scene
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok(light.get_range())
        });
        fields.add_field_method_set("range", |_, this, value: f32| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            let light = scene
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            light
                .set_range(value)
                .map_err(|e| LuaError::RuntimeError(e.to_string()))
        });

        // Свойство "inner_angle"
        fields.add_field_method_get("inner_angle", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = scene
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok(light.get_inner_angle())
        });
        fields.add_field_method_set("inner_angle", |_, this, value: f32| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            let light = scene
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            light
                .set_inner_angle(value)
                .map_err(|e| LuaError::RuntimeError(e.to_string()))
        });

        // Свойство "outer_angle"
        fields.add_field_method_get("outer_angle", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = scene
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok(light.get_outer_angle())
        });
        fields.add_field_method_set("outer_angle", |_, this, value: f32| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            let light = scene
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            light
                .set_outer_angle(value)
                .map_err(|e| LuaError::RuntimeError(e.to_string()))
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        methods.add_method("get_position", |lua, this, ()| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;

            let maybe_node = scene.get_node(this.node_id);
            let node =
                maybe_node.ok_or_else(|| LuaError::RuntimeError(String::from("Node not found")))?;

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
    }
}
impl FromLua for LuaLight {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(<LuaLight as Clone>::clone(&*ud.borrow::<Self>()?)),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaLight".to_string(),
                message: Some("expected LuaLight userdata".to_string()),
            }),
        }
    }
}
