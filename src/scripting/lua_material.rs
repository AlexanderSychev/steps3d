//! Интеграция материалов в Luau-скрипты

use super::lua_color::LuaColor;
use super::lua_engine::StaticMethods;
use super::lua_texture::LuaTexture;
use crate::graphics::{Material, MaterialId, Scene};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use mlua::{Error as LuaError, FromLua, Lua, Result as LuaResult, Table, UserData, Value};
use palette::Srgba;
use std::sync::{Arc, RwLock};

/// Обертка над материалом для Luau-скриптов
#[derive(Debug, Clone, CopyGetters)]
pub struct LuaMaterial {
    /// Идентификатор материала
    #[getset(get_copy = "pub with_prefix")]
    id: MaterialId,
    /// Ссылка на сцену
    #[getset(skip)]
    scene: Arc<RwLock<Scene>>,
}
impl LuaMaterial {
    /// Создать обертку
    pub fn new(id: MaterialId, scene: Arc<RwLock<Scene>>) -> Self {
        Self { id, scene }
    }
}
impl StaticMethods for LuaMaterial {
    fn create_static_methods(
        lua: &Lua,
        scene: Arc<RwLock<Scene>>,
        _renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let material_subtable = lua.create_table()?;
        material_subtable.set(
            "new",
            lua.create_function(
                move |_, (maybe_color, maybe_texture): (Option<LuaColor>, Option<LuaTexture>)| {
                    let mut scene_guard = scene
                        .write()
                        .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;

                    let base_color: Srgba<u8> = maybe_color
                        .map(|color| Srgba::<u8>::from(color))
                        .unwrap_or(Srgba::new(255, 255, 255, 255));
                    let diffuse_texture = maybe_texture.map(|texture| texture.get_id());

                    let material_id = scene_guard.register_material(Material {
                        base_color,
                        diffuse_texture,
                    });

                    Ok(LuaMaterial::new(material_id, Arc::clone(&scene)))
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
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let material = scene
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            Ok(LuaColor::from(material.base_color))
        });
        fields.add_field_method_set("base_color", |_, this, color: LuaColor| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            let material = scene
                .get_material_mut(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;

            material.base_color = color.into();

            Ok(())
        });

        fields.add_field_method_get("diffuse_texture", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let material = scene
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            if let Some(texture_id) = material.diffuse_texture {
                return if scene.has_texture(texture_id) {
                    Ok(Some(LuaTexture::new(texture_id, Arc::clone(&this.scene))))
                } else {
                    Err(LuaError::RuntimeError(String::from("Texture not found")))
                };
            } else {
                return Ok(None); // На стороне Luau это будет родной для него "nil"
            }
        });
        fields.add_field_method_set("diffuse_texture", |_, this, texture: Option<LuaTexture>| {
            let mut scene = this
                .scene
                .write()
                .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
            let material = scene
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
