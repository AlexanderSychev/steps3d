//! Интеграция материалов в Luau-скрипты

use super::lua_color::LuaColor;
use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_texture::LuaTexture;
use crate::graphics::{Material, MaterialId};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use mlua::{Error as LuaError, FromLua, Lua, Result as LuaResult, Table, UserData, Value};
use palette::Srgba;
use std::sync::Arc;

/// Обертка над материалом для Luau-скриптов
#[derive(Debug, Clone, CopyGetters)]
pub struct LuaMaterial {
    /// Идентификатор материала
    #[getset(get_copy = "pub with_prefix")]
    id: MaterialId,
    /// Ссылка на состояние Luau-приложения
    #[getset(skip)]
    state: SharedLuaApplicationState,
}
impl LuaMaterial {
    /// Создать обертку
    pub fn new(id: MaterialId, state: SharedLuaApplicationState) -> Self {
        Self { id, state }
    }
}
impl LuaStaticMethods for LuaMaterial {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        _renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let material_subtable = lua.create_table()?;
        let state_for_new = Arc::clone(&state);
        material_subtable.set(
            "new",
            lua.create_function(
                move |_, (maybe_color, maybe_texture): (Option<LuaColor>, Option<LuaTexture>)| {
                    let base_color: Srgba<u8> = maybe_color
                        .map(|color| Srgba::<u8>::from(color))
                        .unwrap_or(Srgba::new(255, 255, 255, 255));
                    let diffuse_texture = maybe_texture.map(|texture| texture.get_id());

                    let mut app_state = state_for_new
                        .write()
                        .map_err(|_| LuaError::RuntimeError("State lock poisoned".to_string()))?;

                    let material_id = app_state.get_scene_mut().register_material(Material {
                        mirror: false,
                        base_color,
                        diffuse_texture,
                    });

                    Ok(LuaMaterial::new(material_id, Arc::clone(&state)))
                },
            )?,
        )?;
        Ok(material_subtable)
    }
}
impl UserData for LuaMaterial {
    fn add_fields<F: mlua::prelude::LuaUserDataFields<Self>>(fields: &mut F) {
        // Пробрасываем свойства оригинального материала

        fields.add_field_method_get("base_color", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let material = state
                .get_scene()
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            Ok(LuaColor::from(material.base_color))
        });
        fields.add_field_method_set("base_color", |_, this, color: LuaColor| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let material = state
                .get_scene_mut()
                .get_material_mut(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;

            material.base_color = color.into();

            Ok(())
        });

        fields.add_field_method_get("diffuse_texture", |_, this| {
            let state = this
                .state
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let material = state
                .get_scene()
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            if let Some(texture_id) = material.diffuse_texture {
                return if state.get_scene().has_texture(texture_id) {
                    Ok(Some(LuaTexture::new(texture_id, Arc::clone(&this.state))))
                } else {
                    Err(LuaError::RuntimeError(String::from("Texture not found")))
                };
            } else {
                return Ok(None); // На стороне Luau это будет родной для него "nil"
            }
        });
        fields.add_field_method_set("diffuse_texture", |_, this, texture: Option<LuaTexture>| {
            let mut state = this
                .state
                .write()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let material = state
                .get_scene_mut()
                .get_material_mut(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            material.diffuse_texture = texture.map(|t| t.get_id());

            Ok(())
        });
    }
}
impl FromLua for LuaMaterial {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(<LuaMaterial as Clone>::clone(&*ud.borrow::<Self>()?)),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaMaterial".to_string(),
                message: Some("expected LuaMaterial userdata".to_string()),
            }),
        }
    }
}
