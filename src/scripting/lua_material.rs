//! Интеграция материалов в Luau-скрипты

use super::lua_color::LuaColor;
use super::lua_cubemap::LuaCubemap;
use super::lua_engine::{LuaStaticMethods, SharedLuaApplicationState};
use super::lua_errors::simple_error_to_lua_error;
use super::lua_mipmap_filter::LuaMipmapFilter;
use super::lua_texture::LuaTexture;
use crate::graphics::{Material, MaterialId, load_material_from_file};
use crate::opengl::RenderPipeline;
use getset::CopyGetters;
use mlua::{Error as LuaError, FromLua, Lua, Result as LuaResult, Table, UserData, Value};
use palette::Srgba;
use std::sync::Arc;

/// Макрос, генерирующий метод для чтения свойства материала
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
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            Ok($get_expr)
        });
    };
}

/// Макрос, генерирующий метод для записи свойства материала
fn vec3_from_table(value: &Table) -> LuaResult<glam::Vec3> {
    let vector = glam::Vec3::new(value.get("x")?, value.get("y")?, value.get("z")?);
    if !vector.is_finite() {
        return Err(LuaError::RuntimeError(
            "Vector components must be finite".into(),
        ));
    }
    Ok(vector)
}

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
                .get_material_mut(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            $set_expr.map_err(simple_error_to_lua_error)
        });
    };
}

/// Обертка над материалом для Luau-скриптов
#[derive(Clone, CopyGetters)]
pub struct LuaMaterial {
    /// Идентификатор материала
    #[getset(get_copy = "pub with_prefix")]
    id: MaterialId,
    /// Ссылка на состояние Luau-приложения
    #[getset(skip)]
    state: SharedLuaApplicationState,
    /// Ссылка на рендерер
    #[getset(skip)]
    renderer: Arc<RenderPipeline>,
}
impl LuaMaterial {
    /// Создать обертку
    pub fn new(
        id: MaterialId,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> Self {
        Self {
            id,
            state,
            renderer,
        }
    }
}
impl LuaStaticMethods for LuaMaterial {
    fn create_static_methods(
        lua: &Lua,
        state: SharedLuaApplicationState,
        renderer: Arc<RenderPipeline>,
    ) -> LuaResult<Table> {
        let material_subtable = lua.create_table()?;

        {
            let state_for_new = Arc::clone(&state);
            let renderer_for_new = Arc::clone(&renderer);
            material_subtable.set(
                "new",
                lua.create_function(move |_, maybe_params: Option<Table>| {
                    let material = if let Some(params) = maybe_params {
                        // Базовый цвет
                        let maybe_base_color = params.get::<Option<LuaColor>>("base_color")?;

                        // Обычная текстура
                        let maybe_diffuse_texture =
                            params.get::<Option<LuaTexture>>("diffuse_texture")?;

                        // Технические текстуры
                        let maybe_ambient_map = params.get::<Option<LuaTexture>>("ambient_map")?;
                        let maybe_ambient_strength =
                            params.get::<Option<f32>>("ambient_strength")?;
                        let maybe_metallic_roughness_map =
                            params.get::<Option<LuaTexture>>("metallic_roughness_map")?;
                        let maybe_metallic_factor = params.get::<Option<f32>>("metallic_factor")?;
                        let maybe_roughness_factor =
                            params.get::<Option<f32>>("roughness_factor")?;
                        let maybe_emissive_map =
                            params.get::<Option<LuaTexture>>("emissive_map")?;
                        let maybe_specular_color_map =
                            params.get::<Option<LuaTexture>>("specular_color_map")?;
                        let maybe_emissive_color = params.get::<Option<Table>>("emissive_color")?;
                        let emissive_color = maybe_emissive_color
                            .as_ref()
                            .map(vec3_from_table)
                            .transpose()?
                            .unwrap_or(glam::Vec3::ZERO);
                        let maybe_normal_scale = params.get::<Option<f32>>("normal_scale")?;
                        let maybe_displacement_map =
                            params.get::<Option<LuaTexture>>("displacement_map")?;
                        let maybe_displacement_scale =
                            params.get::<Option<f32>>("displacement_scale")?;
                        let maybe_normal_map = params.get::<Option<LuaTexture>>("normal_map")?;
                        let maybe_specular_map =
                            params.get::<Option<LuaTexture>>("specular_map")?;

                        // Кубическаея карта с опциями
                        let maybe_cubemap = params.get::<Option<LuaCubemap>>("cubemap")?;
                        let maybe_reflection_strength =
                            params.get::<Option<f32>>("reflection_strength")?;
                        let maybe_reflection_tint =
                            params.get::<Option<LuaColor>>("reflection_tint")?;

                        // Настройки отражающей поверхности
                        let maybe_mirror = params.get::<Option<bool>>("mirror")?;
                        let maybe_mirror_multiplier =
                            params.get::<Option<f32>>("mirror_multiplier")?;
                        let maybe_opacity = params.get::<Option<f32>>("opacity")?;

                        // Настройки освещения поверхности
                        let maybe_specular_color =
                            params.get::<Option<LuaColor>>("specular_color")?;
                        let maybe_specular_strength =
                            params.get::<Option<f32>>("specular_strength")?;
                        let maybe_shininess = params.get::<Option<f32>>("shininess")?;

                        Material {
                            mirror: maybe_mirror.unwrap_or(false),
                            mirror_multiplier: maybe_mirror_multiplier
                                .map(|value| value.clamp(0.0, 1.0))
                                .unwrap_or(1.0),
                            base_color: maybe_base_color
                                .map(|color| Srgba::<u8>::from(color))
                                .unwrap_or(Srgba::new(255, 255, 255, 255)),
                            diffuse_texture: maybe_diffuse_texture.map(|texture| texture.get_id()),
                            ambient_map: maybe_ambient_map.map(|texture| texture.get_id()),
                            ambient_strength: maybe_ambient_strength
                                .map(|value| value.clamp(0.0, 1.0))
                                .unwrap_or(1.0),
                            metallic_roughness_map: maybe_metallic_roughness_map
                                .map(|texture| texture.get_id()),
                            metallic_factor: maybe_metallic_factor
                                .map(|value| value.clamp(0.0, 1.0))
                                .unwrap_or(0.0),
                            roughness_factor: maybe_roughness_factor
                                .map(|value| value.clamp(0.0, 1.0))
                                .unwrap_or(1.0),
                            normal_scale: maybe_normal_scale
                                .filter(|value| value.is_finite())
                                .unwrap_or(1.0),
                            emissive_map: maybe_emissive_map.map(|texture| texture.get_id()),
                            emissive_color,
                            specular_map_alpha: false,
                            displacement_map: maybe_displacement_map
                                .map(|texture| texture.get_id()),
                            displacement_scale: maybe_displacement_scale
                                .filter(|value| value.is_finite())
                                .map(|value| value.max(0.0))
                                .unwrap_or(0.05),
                            normal_map: maybe_normal_map.map(|texture| texture.get_id()),
                            specular_map: maybe_specular_map.map(|texture| texture.get_id()),
                            specular_color_map: maybe_specular_color_map
                                .as_ref()
                                .map(|texture| texture.get_id()),
                            has_specular_color_map: maybe_specular_color_map.as_ref().is_some(),
                            specular_color_factor: glam::Vec3::ONE,
                            cubemap: maybe_cubemap.map(|cubemap| cubemap.get_id()),
                            reflection_strength: maybe_reflection_strength
                                .map(|value| value.clamp(0.0, 1.0))
                                .unwrap_or(0.0),
                            reflection_tint: maybe_reflection_tint
                                .map(|color| Srgba::<u8>::from(color))
                                .unwrap_or(Srgba::new(255, 255, 255, 255)),
                            opacity: maybe_opacity
                                .map(|value| value.clamp(0.0, 1.0))
                                .unwrap_or(1.0),
                            specular_color: maybe_specular_color
                                .map(|color| Srgba::<u8>::from(color))
                                .unwrap_or(Srgba::new(255, 255, 255, 255)),
                            specular_strength: maybe_specular_strength
                                .map(|value| value.max(0.0))
                                .unwrap_or(0.5),
                            shininess: maybe_shininess
                                .map(|value| value.clamp(2.0, 256.0))
                                .unwrap_or(32.0),
                        }
                    } else {
                        Material::default()
                    };

                    let scene = {
                        let app_state = state_for_new.read().map_err(|_| {
                            LuaError::RuntimeError("State lock poisoned".to_string())
                        })?;
                        Arc::clone(app_state.get_scene())
                    };
                    let mut scene_guard = scene
                        .write()
                        .map_err(|_| LuaError::RuntimeError("Scene lock poisoned".to_string()))?;

                    let material_id = scene_guard.register_material(material);

                    Ok(LuaMaterial::new(
                        material_id,
                        Arc::clone(&state_for_new),
                        Arc::clone(&renderer_for_new),
                    ))
                })?,
            )?;
        }

        {
            let state_for_new_from_file = Arc::clone(&state);
            let renderer_for_new_from_file = Arc::clone(&renderer);
            material_subtable.set(
                "new_from_file",
                lua.create_async_function(
                    move |_, (filepath, maybe_filter): (String, Option<LuaMipmapFilter>)| {
                        let state_for_new_from_file = Arc::clone(&state_for_new_from_file);
                        let renderer_for_new_from_file = Arc::clone(&renderer_for_new_from_file);
                        async move {
                            let scene = {
                                let app_state = state_for_new_from_file.read().map_err(|_| {
                                    LuaError::RuntimeError("State lock poisoned".to_string())
                                })?;
                                Arc::clone(app_state.get_scene())
                            };
                            let mut scene_guard = scene.write().map_err(|_| {
                                LuaError::RuntimeError("Scene lock poisoned".to_string())
                            })?;

                            let material_id = load_material_from_file(
                                &mut scene_guard,
                                filepath,
                                maybe_filter.map(|item| item.into()),
                            )
                            .await
                            .map_err(simple_error_to_lua_error)?;
                            Ok(LuaMaterial::new(
                                material_id,
                                Arc::clone(&state_for_new_from_file),
                                Arc::clone(&renderer_for_new_from_file),
                            ))
                        }
                    },
                )?,
            )?;
        }

        Ok(material_subtable)
    }
}
impl UserData for LuaMaterial {
    fn add_fields<F: mlua::prelude::LuaUserDataFields<Self>>(fields: &mut F) {
        // Пробрасываем свойства оригинального материала

        // "mirror"
        field_getter!(fields, "mirror", |material| material.mirror);
        field_setter!(fields, "mirror", |material, mirror| {
            material.mirror = mirror;
            Ok(())
        });

        // "mirror_multiplier"
        field_getter!(fields, "mirror_multiplier", |material| material
            .mirror_multiplier);
        field_setter!(
            fields,
            "mirror_multiplier",
            |material, mirror_multiplier: f32| {
                material.mirror_multiplier = mirror_multiplier.clamp(0.0, 1.0);
                Ok(())
            }
        );

        // "base_color"
        field_getter!(fields, "base_color", |material| LuaColor::from(
            material.base_color
        ));
        field_setter!(fields, "base_color", |material, color: LuaColor| {
            material.base_color = color.into();
            Ok(())
        });

        // "diffuse_texture"
        fields.add_field_method_get("diffuse_texture", |_, this| {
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
            let material = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            if let Some(texture_id) = material.diffuse_texture {
                return if scene_guard.has_texture(texture_id) {
                    Ok(Some(LuaTexture::new(
                        texture_id,
                        Arc::clone(&this.state),
                        Arc::clone(&this.renderer),
                    )))
                } else {
                    Err(LuaError::RuntimeError(String::from("Texture not found")))
                };
            } else {
                return Ok(None); // На стороне Luau это будет родной для него "nil"
            }
        });
        field_setter!(
            fields,
            "diffuse_texture",
            |material, texture: Option<LuaTexture>| {
                material.diffuse_texture = texture.map(|t| t.get_id());
                Ok(())
            }
        );

        // "ambient_map"
        fields.add_field_method_get("ambient_map", |_, this| {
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
            let material = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            if let Some(texture_id) = material.ambient_map {
                if !scene_guard.has_texture(texture_id) {
                    return Err(LuaError::RuntimeError(String::from("Texture not found")));
                }
                Ok(Some(LuaTexture::new(
                    texture_id,
                    Arc::clone(&this.state),
                    Arc::clone(&this.renderer),
                )))
            } else {
                Ok(None)
            }
        });
        field_setter!(
            fields,
            "ambient_map",
            |material, texture: Option<LuaTexture>| {
                material.ambient_map = texture.map(|value| value.get_id());
                Ok(())
            }
        );

        // "displacement_map"
        fields.add_field_method_get("displacement_map", |_, this| {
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
            let material = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            if let Some(texture_id) = material.displacement_map {
                if !scene_guard.has_texture(texture_id) {
                    return Err(LuaError::RuntimeError(String::from("Texture not found")));
                }
                Ok(Some(LuaTexture::new(
                    texture_id,
                    Arc::clone(&this.state),
                    Arc::clone(&this.renderer),
                )))
            } else {
                Ok(None)
            }
        });
        field_setter!(
            fields,
            "displacement_map",
            |material, texture: Option<LuaTexture>| {
                material.displacement_map = texture.map(|value| value.get_id());
                Ok(())
            }
        );
        field_getter!(fields, "displacement_scale", |material| material
            .displacement_scale);
        field_setter!(fields, "displacement_scale", |material, value: f32| {
            if !value.is_finite() {
                return Err(LuaError::RuntimeError(
                    "displacement_scale must be finite".to_string(),
                ));
            }
            material.displacement_scale = value.max(0.0);
            Ok(())
        });

        // metallic_roughness_map
        fields.add_field_method_get("metallic_roughness_map", |_, this| {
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
            let material = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError("Material not found".into()))?;
            if let Some(texture_id) = material.metallic_roughness_map {
                if !scene_guard.has_texture(texture_id) {
                    return Err(LuaError::RuntimeError("Texture not found".into()));
                }
                Ok(Some(LuaTexture::new(
                    texture_id,
                    Arc::clone(&this.state),
                    Arc::clone(&this.renderer),
                )))
            } else {
                Ok(None)
            }
        });
        field_setter!(fields, "metallic_roughness_map", |material,
                                                         texture: Option<
            LuaTexture,
        >| {
            material.metallic_roughness_map = texture.map(|texture| texture.get_id());
            Ok(())
        });

        // specular_color_map
        fields.add_field_method_get("specular_color_map", |_, this| {
            let scene = {
                let state = this
                    .state
                    .read()
                    .map_err(|error| LuaError::RuntimeError(error.to_string()))?;
                Arc::clone(state.get_scene())
            };
            let scene_guard = scene
                .read()
                .map_err(|error| LuaError::RuntimeError(error.to_string()))?;
            let material = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError("Material not found".into()))?;
            if let Some(texture_id) = material.specular_color_map {
                if !scene_guard.has_texture(texture_id) {
                    return Err(LuaError::RuntimeError("Texture not found".into()));
                }
                Ok(Some(LuaTexture::new(
                    texture_id,
                    Arc::clone(&this.state),
                    Arc::clone(&this.renderer),
                )))
            } else {
                Ok(None)
            }
        });
        field_setter!(fields, "specular_color_map", |material,
                                                     texture: Option<
            LuaTexture,
        >| {
            material.specular_color_map = texture.map(|texture| texture.get_id());
            material.has_specular_color_map = material.specular_color_map.is_some();
            Ok(())
        });

        // emissive_map
        fields.add_field_method_get("emissive_map", |_, this| {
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
            let material = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError("Material not found".into()))?;
            if let Some(texture_id) = material.emissive_map {
                if !scene_guard.has_texture(texture_id) {
                    return Err(LuaError::RuntimeError("Texture not found".into()));
                }
                Ok(Some(LuaTexture::new(
                    texture_id,
                    Arc::clone(&this.state),
                    Arc::clone(&this.renderer),
                )))
            } else {
                Ok(None)
            }
        });
        field_setter!(
            fields,
            "emissive_map",
            |material, texture: Option<LuaTexture>| {
                material.emissive_map = texture.map(|texture| texture.get_id());
                Ok(())
            }
        );

        // emissive_color is a linear Vector3D table.
        fields.add_field_method_get("emissive_color", |lua, this| {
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
            let color = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError("Material not found".into()))?
                .emissive_color;
            lua.create_table_from([("x", color.x), ("y", color.y), ("z", color.z)])
        });
        fields.add_field_method_set("emissive_color", |_, this, value: Table| {
            let color = vec3_from_table(&value)?;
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
            let material = scene_guard
                .get_material_mut(this.id)
                .ok_or_else(|| LuaError::RuntimeError("Material not found".into()))?;
            material.emissive_color = color;
            Ok(())
        });

        // Материальные карты и параметры PBR, также импортируемые из glTF
        field_getter!(fields, "ambient_strength", |material| material
            .ambient_strength);
        field_setter!(fields, "ambient_strength", |material, value: f32| {
            material.ambient_strength = value.clamp(0.0, 1.0);
            Ok(())
        });
        field_getter!(fields, "metallic_factor", |material| material
            .metallic_factor);
        field_setter!(fields, "metallic_factor", |material, value: f32| {
            material.metallic_factor = value.clamp(0.0, 1.0);
            Ok(())
        });
        field_getter!(fields, "roughness_factor", |material| material
            .roughness_factor);
        field_setter!(fields, "roughness_factor", |material, value: f32| {
            material.roughness_factor = value.clamp(0.0, 1.0);
            Ok(())
        });
        fields.add_field_method_get("specular_color_factor", |lua, this| {
            let scene = {
                let state = this
                    .state
                    .read()
                    .map_err(|error| LuaError::RuntimeError(error.to_string()))?;
                Arc::clone(state.get_scene())
            };
            let scene_guard = scene
                .read()
                .map_err(|error| LuaError::RuntimeError(error.to_string()))?;
            let color = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError("Material not found".into()))?
                .specular_color_factor;
            lua.create_table_from([("x", color.x), ("y", color.y), ("z", color.z)])
        });
        fields.add_field_method_set("specular_color_factor", |_, this, value: Table| {
            let color = vec3_from_table(&value)?;
            let scene = {
                let state = this
                    .state
                    .read()
                    .map_err(|error| LuaError::RuntimeError(error.to_string()))?;
                Arc::clone(state.get_scene())
            };
            let mut scene_guard = scene
                .write()
                .map_err(|error| LuaError::RuntimeError(error.to_string()))?;
            let material = scene_guard
                .get_material_mut(this.id)
                .ok_or_else(|| LuaError::RuntimeError("Material not found".into()))?;
            material.specular_color_factor = color;
            Ok(())
        });

        field_getter!(fields, "has_specular_color_map", |material| material
            .has_specular_color_map);
        field_setter!(fields, "has_specular_color_map", |material, value: bool| {
            material.has_specular_color_map = value;
            Ok(())
        });
        field_getter!(fields, "normal_scale", |material| material.normal_scale);
        field_setter!(fields, "normal_scale", |material, value: f32| {
            if !value.is_finite() {
                return Err(LuaError::RuntimeError(
                    "normal_scale must be finite".to_string(),
                ));
            }
            material.normal_scale = value;
            Ok(())
        });
        fields.add_field_method_get("emissive_color", |lua, this| {
            let scene = {
                let state = this
                    .state
                    .read()
                    .map_err(|error| LuaError::RuntimeError(error.to_string()))?;
                Arc::clone(state.get_scene())
            };
            let scene_guard = scene
                .read()
                .map_err(|error| LuaError::RuntimeError(error.to_string()))?;
            let color = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError("Material not found".into()))?
                .emissive_color;
            lua.create_table_from([("x", color.x), ("y", color.y), ("z", color.z)])
        });

        // "normal_map"
        fields.add_field_method_get("normal_map", |_, this| {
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
            let material = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            if let Some(texture_id) = material.normal_map {
                if !scene_guard.has_texture(texture_id) {
                    return Err(LuaError::RuntimeError(String::from("Texture not found")));
                }
                Ok(Some(LuaTexture::new(
                    texture_id,
                    Arc::clone(&this.state),
                    Arc::clone(&this.renderer),
                )))
            } else {
                Ok(None)
            }
        });
        field_setter!(
            fields,
            "normal_map",
            |material, texture: Option<LuaTexture>| {
                material.normal_map = texture.map(|value| value.get_id());
                Ok(())
            }
        );

        // "specular_map"
        fields.add_field_method_get("specular_map", |_, this| {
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
            let material = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            if let Some(texture_id) = material.specular_map {
                if !scene_guard.has_texture(texture_id) {
                    return Err(LuaError::RuntimeError(String::from("Texture not found")));
                }
                Ok(Some(LuaTexture::new(
                    texture_id,
                    Arc::clone(&this.state),
                    Arc::clone(&this.renderer),
                )))
            } else {
                Ok(None)
            }
        });
        field_setter!(
            fields,
            "specular_map",
            |material, texture: Option<LuaTexture>| {
                material.specular_map = texture.map(|value| value.get_id());
                Ok(())
            }
        );

        // "cubemap"
        fields.add_field_method_get("cubemap", |_, this| {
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
            let material = scene_guard
                .get_material(this.id)
                .ok_or_else(|| LuaError::RuntimeError(String::from("Material not found")))?;
            if let Some(cubemap_id) = material.cubemap {
                return if scene_guard.has_cubemap(cubemap_id) {
                    Ok(Some(LuaCubemap::new(
                        cubemap_id,
                        Arc::clone(&this.state),
                        Arc::clone(&this.renderer),
                    )))
                } else {
                    Err(LuaError::RuntimeError(String::from("Cubemap not found")))
                };
            } else {
                return Ok(None); // На стороне Luau это будет родной для него "nil"
            }
        });
        field_setter!(
            fields,
            "cubemap",
            |material, cubemap: Option<LuaCubemap>| {
                material.cubemap = cubemap.map(|t| t.get_id());
                Ok(())
            }
        );

        // "reflection_strength"
        field_getter!(fields, "reflection_strength", |material| material
            .reflection_strength);
        field_setter!(
            fields,
            "reflection_strength",
            |material, reflection_strength: f32| {
                material.reflection_strength = reflection_strength.clamp(0.0, 1.0);
                Ok(())
            }
        );

        // "reflection_tint"
        field_getter!(fields, "reflection_tint", |material| LuaColor::from(
            material.reflection_tint
        ));
        field_setter!(fields, "reflection_tint", |material, color: LuaColor| {
            material.reflection_tint = color.into();
            Ok(())
        });

        // "opacity"
        field_getter!(fields, "opacity", |material| material.opacity);
        field_setter!(fields, "opacity", |material, opacity: f32| {
            material.opacity = opacity.clamp(0.0, 1.0);
            Ok(())
        });

        // "specular_color"
        field_getter!(fields, "specular_color", |material| LuaColor::from(
            material.specular_color
        ));
        field_setter!(fields, "specular_color", |material, color: LuaColor| {
            material.specular_color = color.into();
            Ok(())
        });

        // "specular_strength"
        field_getter!(fields, "specular_strength", |material| material
            .specular_strength);
        field_setter!(
            fields,
            "specular_strength",
            |material, specular_strength: f32| {
                material.specular_strength = specular_strength.max(0.0);
                Ok(())
            }
        );

        // "shininess"
        field_getter!(fields, "shininess", |material| material.shininess);
        field_setter!(fields, "shininess", |material, shininess: f32| {
            material.shininess = shininess.clamp(2.0, 256.0);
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
