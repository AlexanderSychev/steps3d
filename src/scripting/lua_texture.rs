//! Интеграция текстур в в Luau-скрипты

use super::lua_color::LuaColor;
use super::lua_engine::StaticMethods;
use crate::graphics::TextureId;
use crate::graphics::{MipMappedTexture, Scene};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use mlua::{Error as LuaError, FromLua, Lua, Result as LuaResult, Table, UserData, Value};
use std::sync::{Arc, RwLock};

/// Обертка над текстурой для Luau-скриптов
#[derive(Debug, Clone, CopyGetters)]
pub struct LuaTexture {
    /// Дескриптор текстуры
    #[getset(get_copy = "pub with_prefix")]
    id: TextureId,
    /// Ссылка на сцену
    #[getset(skip)]
    scene: Arc<RwLock<Scene>>,
}
impl LuaTexture {
    /// Создать обертку
    pub fn new(id: TextureId, scene: Arc<RwLock<Scene>>) -> Self {
        Self { id, scene }
    }
}
impl StaticMethods for LuaTexture {
    fn create_static_methods(
        lua: &Lua,
        scene: Arc<RwLock<Scene>>,
        renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let texture_subtable = lua.create_table()?;
        texture_subtable.set(
            "new_from_file",
            lua.create_async_function(move |_, path: String| {
                let scene = Arc::clone(&scene);
                let renderer = Arc::clone(&renderer);
                async move {
                    let mip_tex = tokio::task::spawn_blocking(move || {
                        MipMappedTexture::try_from_file(&path, None)
                    })
                    .await
                    .map_err(mlua::Error::external)?
                    .map_err(|e| mlua::Error::external(e.to_string()))?;

                    let tex_id = {
                        let mut scene_guard = scene
                            .write()
                            .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
                        let id = scene_guard.register_texture(mip_tex);
                        renderer
                            .sync_scene(&scene_guard)
                            .map_err(|e| mlua::Error::external(e.to_string()))?;
                        id
                    };
                    Ok(LuaTexture::new(tex_id, Arc::clone(&scene)))
                }
            })?,
        )?;
        Ok(texture_subtable)
    }
}
impl UserData for LuaTexture {
    fn add_fields<F: mlua::prelude::LuaUserDataFields<Self>>(fields: &mut F) {
        // Пробрасываем get-методы оригинальной текстуры как readonly-свойства

        // Ширина (базового MIP-уровня)
        fields.add_field_method_get("width", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let maybe_texture = scene.get_texture(this.id);
            let texture = maybe_texture
                .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

            Ok(texture.get_width())
        });

        // Высота (базового MIP-уровня)
        fields.add_field_method_get("height", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let maybe_texture = scene.get_texture(this.id);
            let texture = maybe_texture
                .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

            Ok(texture.get_height())
        });

        // Число пикселей (в базовом MIP-уровне)
        fields.add_field_method_get("pixels_count", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let maybe_texture = scene.get_texture(this.id);
            let texture = maybe_texture
                .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

            Ok(texture.get_pixels_count())
        });

        // Число MIP-уровней
        fields.add_field_method_get("mip_levels_count", |_, this| {
            let scene = this
                .scene
                .read()
                .map_err(|e| LuaError::RuntimeError(e.to_string()))?;
            let maybe_texture = scene.get_texture(this.id);
            let texture = maybe_texture
                .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

            Ok(texture.get_mip_levels_count())
        });
    }

    fn add_methods<M: mlua::prelude::LuaUserDataMethods<Self>>(methods: &mut M) {
        methods.add_method(
            "set_pixel",
            |_, this, (x, y, color): (usize, usize, LuaColor)| {
                let mut scene = this
                    .scene
                    .write()
                    .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
                let maybe_texture = scene.get_texture_mut(this.id);
                let texture = maybe_texture
                    .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

                texture.set_pixel(x, y, color.into());

                Ok(())
            },
        );

        // TODO разобраться, как передавать типизированные LUA таблицы
        // methods.add_method("bulk_set_pixel", |_, this, pixels: Vec<(usize, usize, LuaColor)>| {
        //     let mut scene = this
        //         .scene
        //         .write()
        //         .map_err(|_| mlua::Error::external("Scene lock poisoned"))?;
        //     let maybe_texture = scene.get_texture_mut(this.id);
        //     let texture = maybe_texture
        //         .ok_or_else(|| LuaError::RuntimeError(String::from("Texture not found")))?;

        //     Ok(())
        // })
    }
}
impl FromLua for LuaTexture {
    fn from_lua(value: Value, _lua: &Lua) -> LuaResult<Self> {
        match value {
            Value::UserData(ud) => Ok(<LuaTexture as Clone>::clone(&*ud.borrow::<Self>()?)),
            other => Err(mlua::Error::FromLuaConversionError {
                from: other.type_name(),
                to: "LuaTexture".to_string(),
                message: Some("expected LuaTexture userdata".to_string()),
            }),
        }
    }
}
