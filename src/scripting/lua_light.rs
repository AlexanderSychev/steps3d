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

/// Макрос, генерирующий метод для чтения свойства источника света
macro_rules! field_getter {
    ($fields:expr, $name:literal, |$instance_get:ident| $get_expr:expr) => {
        $fields.add_field_method_get($name, |_, this| {
            let scene = {
                let state = this
                    .state
                    .read()
                    .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
                Arc::clone(state.get_scene())
            };
            let scene_guard = scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let $instance_get = scene_guard
                .get_light(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            Ok($get_expr)
        });
    };
}

/// Макрос, генерирующий метод для записи свойства источника света
macro_rules! field_setter {
    ($fields:expr, $name:literal, |$instance:ident, $value:ident $(: $value_ty:ty)?| $set_expr:expr) => {
        $fields.add_field_method_set($name, |_, this, $value $(: $value_ty)?| {
            let scene = {
                let state = this
                    .state
                    .read()
                    .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
                Arc::clone(state.get_scene())
            };
            let mut scene_guard = scene
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let $instance = scene_guard
                .get_light_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Light not found")))?;
            $set_expr.map_err(simple_error_to_lua_error)
        });
    };
}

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

                let scene = {
                    let app_state = state_for_new
                        .read()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;
                    Arc::clone(app_state.get_scene())
                };

                let mut scene_guard = scene
                    .write()
                    .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;

                let id = match light_type.as_str() {
                    "point" => scene_guard
                        .create_point_light(intensity, range, color)
                        .map_err(simple_error_to_lua_error),
                    "directional" => scene_guard
                        .create_directional_light(intensity, color)
                        .map_err(simple_error_to_lua_error),
                    "spot" => scene_guard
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
        field_getter!(fields, "type", |light| match light {
            LightSource::Point(_) => "point",
            LightSource::Directional(_) => "directional",
            LightSource::Spot(_) => "spot",
        });

        // Свойство "intensity"
        field_getter!(fields, "intensity", |light| light.get_intensity());
        field_setter!(fields, "intensity", |light, value| light
            .set_intensity(value));

        // Свойство "color"
        field_getter!(fields, "color", |light| LuaColor::from(Srgba::from(
            light.get_color()
        )));
        field_setter!(fields, "color", |light, value: LuaColor| {
            light.set_color(Srgba::<u8>::from(value).color);
            Ok::<_, simple_error::SimpleError>(())
        });

        // Свойство "range"
        field_getter!(fields, "range", |light| light.get_range());
        field_setter!(fields, "range", |light, value| light.set_range(value));

        // Свойство "inner_angle"
        field_getter!(fields, "inner_angle", |light| light.get_inner_angle());
        field_setter!(fields, "inner_angle", |light, value| light
            .set_inner_angle(value));

        // Свойство "outer_angle"
        field_getter!(fields, "outer_angle", |light| light.get_outer_angle());
        field_setter!(fields, "outer_angle", |light, value| light
            .set_outer_angle(value));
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
