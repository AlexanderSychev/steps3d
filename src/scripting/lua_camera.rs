//! Интеграция камеры в Luau-скрипты

use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_scene::{LuaSceneObject, register_transform_methods};
use crate::graphics::{ClippingPlanes, FieldOfView, NodeId, Viewport};
use crate::opengl::RenderPipeline;
use mlua::{
    Error as LuaError, FromLua, Lua, Result as LuaResult, Table, UserData, UserDataFields,
    UserDataMethods, Value,
};
use std::sync::Arc;

/// Обертка над камерой для Luau-скриптов
#[derive(Debug, Clone)]
pub struct LuaCamera {
    /// Идентификатор камеры
    node_id: NodeId,
    /// Ссылка на состояние Luau-приложения
    state: SharedLuaApplicationState,
}
impl LuaSceneObject for LuaCamera {
    fn get_node_id(&self) -> NodeId {
        self.node_id
    }

    fn get_state(&self) -> &SharedLuaApplicationState {
        &self.state
    }
}
impl LuaCamera {
    /// Создать обертку
    pub fn new(node_id: NodeId, state: SharedLuaApplicationState) -> Self {
        Self { node_id, state }
    }
}
impl LuaStaticMethods for LuaCamera {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        _renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let camera_subtable = lua.create_table()?;
        let state_for_new = Arc::clone(&state);
        camera_subtable.set(
            "new",
            lua.create_function(move |_, params: Option<Table>| {
                let mut field_of_view = 60.0_f32.to_radians();
                let mut maybe_near: Option<f32> = None;
                let mut maybe_far: Option<f32> = None;
                let mut set_active: Option<bool> = None;

                if let Some(t) = params {
                    if let Some(v) = t.get::<Option<f32>>("field_of_view")? {
                        field_of_view = v;
                    }
                    maybe_near = t.get::<Option<f32>>("near")?;
                    maybe_far = t.get::<Option<f32>>("far")?;
                    set_active = t.get::<Option<bool>>("active")?;
                }

                let mut app_state = state_for_new
                    .write()
                    .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

                let viewport = Viewport::try_new(
                    app_state.get_viewport_width(),
                    app_state.get_viewport_height(),
                    None,
                    None,
                )
                .map_err(simple_error_to_lua_error)?;

                let fov = FieldOfView::try_new_from_y_angle(field_of_view, viewport)
                    .map_err(simple_error_to_lua_error)?;

                let clipping = match (maybe_near, maybe_far) {
                    (Some(n), Some(f)) => {
                        Some(ClippingPlanes::try_new(n, f).map_err(simple_error_to_lua_error)?)
                    }
                    _ => None,
                };

                let node_id = app_state.get_scene_mut().create_camera(fov, clipping);

                // Если это первая камера или явно передан active = true — делаем её активной
                if set_active.unwrap_or(app_state.get_active_camera().is_none()) {
                    app_state.set_active_camera(Some(node_id));
                }

                Ok(LuaCamera::new(node_id, Arc::clone(&state_for_new)))
            })?,
        )?;
        Ok(camera_subtable)
    }
}
impl UserData for LuaCamera {
    fn add_fields<F: UserDataFields<Self>>(fields: &mut F) {
        fields.add_field_method_get("field_of_view", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let camera = state
                .get_scene()
                .get_camera(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Camera not found")))?;
            Ok(camera.get_field_of_view().get_y_angle())
        });
        fields.add_field_method_set("field_of_view", |_, this, value: f32| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let camera = state
                .get_scene_mut()
                .get_camera_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Camera not found")))?;
            camera
                .get_field_of_view_mut()
                .set_y_angle(value)
                .map_err(simple_error_to_lua_error)
        });

        fields.add_field_method_get("near", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let camera = state
                .get_scene()
                .get_camera(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Camera not found")))?;
            Ok(camera.get_clipping().get_near())
        });
        fields.add_field_method_set("near", |_, this, value: f32| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let camera = state
                .get_scene_mut()
                .get_camera_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Camera not found")))?;
            camera
                .get_clipping_mut()
                .set_near(value)
                .map_err(simple_error_to_lua_error)
        });

        fields.add_field_method_get("far", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let camera = state
                .get_scene()
                .get_camera(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Camera not found")))?;
            Ok(camera.get_clipping().get_far())
        });
        fields.add_field_method_set("far", |_, this, value: f32| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let camera = state
                .get_scene_mut()
                .get_camera_mut(this.node_id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Camera not found")))?;
            camera
                .get_clipping_mut()
                .set_far(value)
                .map_err(simple_error_to_lua_error)
        });
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        register_transform_methods(methods);

        methods.add_method("activate", |_, this, ()| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            state.set_active_camera(Some(this.node_id));
            Ok(())
        });
    }
}
impl FromLua for LuaCamera {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(<LuaCamera as Clone>::clone(&*ud.borrow::<Self>()?)),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaCamera".to_string(),
                message: Some("expected LuaCamera userdata".to_string()),
            }),
        }
    }
}
