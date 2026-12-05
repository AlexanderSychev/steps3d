//! Интеграция источников освещения в Luau-скрипты

use super::lua_color::LuaColor;
use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_scene::{LuaSceneObject, register_transform_methods};
use crate::graphics::{
    DEFAULT_LIGHT_COLOR, DEFAULT_LIGHT_INTENSITY, DEFAULT_LIGHT_RANGE, LightSource, NodeId,
};
use crate::opengl::RenderPipeline;
use mlua::{
    Error as LuaError, FromLua, Lua, Result as LuaResult, Table, UserData, UserDataFields,
    UserDataMethods, Value,
};
use palette::Srgba;
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};
use std::sync::Arc;

/// Обертка над источником света для Luau-скриптов
#[derive(Debug, Clone)]
pub struct LuaLight {
    /// Идентификатор источника света
    node_id: NodeId,
    /// Ссылка на состояние Luau-приложения
    state: SharedLuaApplicationState,
}
impl LuaLight {
    /// Создать обертку
    pub fn new(node_id: NodeId, state: SharedLuaApplicationState) -> Self {
        Self { node_id, state }
    }
}
impl LuaSceneObject for LuaLight {
    fn get_node_id(&self) -> NodeId {
        self.node_id
    }

    fn get_state(&self) -> &SharedLuaApplicationState {
        &self.state
    }
}
impl LuaStaticMethods for LuaLight {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        _renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let state_for_new = Arc::clone(&state);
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

                let mut app_state = state_for_new
                    .write()
                    .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

                let id = match light_type.as_str() {
                    "point" => app_state
                        .get_scene_mut()
                        .create_point_light(intensity, range, color)
                        .map_err(simple_error_to_lua_error),
                    "directional" => app_state
                        .get_scene_mut()
                        .create_directional_light(intensity, color)
                        .map_err(simple_error_to_lua_error),
                    "spot" => app_state
                        .get_scene_mut()
                        .create_spot_light(intensity, inner_angle, outer_angle, range, color)
                        .map_err(simple_error_to_lua_error),
                    _ => Err(LuaError::RuntimeError(format!(
                        "Unknown light type: {}",
                        light_type
                    ))),
                }?;

                Ok(LuaLight::new(id, Arc::clone(&state)))
            })?,
        )?;
        Ok(light_subtable)
    }
}
impl UserData for LuaLight {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        // Свойство "type" (только чтение)
        fields.add_field_method_get("type", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;

            let light = state
                .get_scene()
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
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = state
                .get_scene()
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok(light.get_intensity())
        });
        fields.add_field_method_set("intensity", |_, this, value: f32| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = state
                .get_scene_mut()
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            light
                .set_intensity(value)
                .map_err(simple_error_to_lua_error)
        });

        // Свойство "color"
        fields.add_field_method_get("color", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = state
                .get_scene()
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok(LuaColor::from(Srgba::from(light.get_color())))
        });
        fields.add_field_method_set("color", |_, this, value: LuaColor| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = state
                .get_scene_mut()
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            light.set_color(Srgba::<u8>::from(value).color);
            Ok(())
        });

        // Свойство "range"
        fields.add_field_method_get("range", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = state
                .get_scene()
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok(light.get_range())
        });
        fields.add_field_method_set("range", |_, this, value: f32| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = state
                .get_scene_mut()
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            light.set_range(value).map_err(simple_error_to_lua_error)
        });

        // Свойство "inner_angle"
        fields.add_field_method_get("inner_angle", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = state
                .get_scene()
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok(light.get_inner_angle())
        });
        fields.add_field_method_set("inner_angle", |_, this, value: f32| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = state
                .get_scene_mut()
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            light
                .set_inner_angle(value)
                .map_err(simple_error_to_lua_error)
        });

        // Свойство "outer_angle"
        fields.add_field_method_get("outer_angle", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = state
                .get_scene()
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok(light.get_outer_angle())
        });
        fields.add_field_method_set("outer_angle", |_, this, value: f32| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let light = state
                .get_scene_mut()
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            light
                .set_outer_angle(value)
                .map_err(simple_error_to_lua_error)
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        register_transform_methods(methods);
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
