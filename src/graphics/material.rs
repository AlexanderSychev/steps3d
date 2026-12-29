use super::handles::{CubemapId, MaterialId, TextureId};
use super::pictures::{
    CubemapLayout, CubemapTexture, CubemapTextureParams, MipMappedTexture, TexturePurpose,
};
use super::scene::Scene;
use glam::Vec3;
use image::imageops::FilterType;
use palette::Srgba;
use serde::Deserialize;
use simple_error::{SimpleError, SimpleResult};
use std::path::Path;
use tokio::{fs::read_to_string, try_join};

const WHITE: Srgba<u8> = Srgba::new(255, 255, 255, 255);

/// Конфигурация кубической карты окружения: имена файлов для каждой грани.
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct CubemapConfig {
    /// Файл задней текстуры
    back: String,
    /// Файл нижней текстуры
    down: String,
    /// Файл передней текстуры
    front: String,
    /// Файл левой текстуры
    left: String,
    /// Файл правой текстуры
    right: String,
    /// Файл верхней текстуры
    up: String,
    /// Разметка граней кубической карты (по умолчанию — стандартная разметка движка)
    layout: Option<CubemapLayout>,
}

/// Конфигурация материала
#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(deny_unknown_fields)]
struct MaterialConfig {
    /// Флаг планарного зеркального отражения.
    mirror: Option<bool>,
    /// Множитель яркости планарного отражения; Lua ограничивает его диапазоном `0.0..=1.0`.
    mirror_multiplier: Option<f32>,
    /// Базовый цвет поверхности.
    base_color: Option<[u8; 4]>,
    /// Текстура albedo/diffuse.
    diffuse_texture: Option<String>,
    /// Карта фонового затенения (AO).
    ambient_map: Option<String>,
    /// Сила AO в диапазоне `0.0..=1.0`.
    ambient_strength: Option<f32>,
    /// Карта metallic-roughness glTF (metalness — B, roughness — G).
    metallic_roughness_map: Option<String>,
    /// Фактор металличности glTF в диапазоне `0.0..=1.0`.
    metallic_factor: Option<f32>,
    /// Фактор шероховатости glTF в диапазоне `0.0..=1.0`.
    roughness_factor: Option<f32>,
    /// Карта смещения вершин вдоль нормали (высота 0.5 соответствует нулевому смещению).
    displacement_map: Option<String>,
    /// Максимальная амплитуда смещения в локальных единицах модели.
    displacement_scale: Option<f32>,
    /// Карта нормалей в касательном пространстве.
    normal_map: Option<String>,
    /// Множитель рельефа карты нормалей.
    normal_scale: Option<f32>,
    /// Карта маски блика (красный канал, либо alpha для KHR_materials_specular).
    specular_map: Option<String>,
    /// Использовать alpha вместо красного канала карты блика.
    specular_map_alpha: Option<bool>,
    /// Кубическая карта окружения.
    cubemap: Option<CubemapConfig>,
    /// Сила отражения окружения в диапазоне `0.0..=1.0`.
    reflection_strength: Option<f32>,
    /// Цветовой множитель для отражения окружения.
    reflection_tint: Option<[u8; 4]>,
    /// Прозрачность планарного зеркала; обычный шейдер поверхности пока её не использует.
    opacity: Option<f32>,
    /// Цвет блика Блинна—Фонга.
    specular_color: Option<[u8; 4]>,
    /// Множитель RGB-компонент цвета блика KHR_materials_specular.
    specular_color_factor: Option<[f32; 3]>,
    /// Карта цвета блика (sRGB; RGB-каналы KHR_materials_specular).
    specular_color_map: Option<String>,
    /// Множитель яркости блика; неотрицательное значение.
    specular_strength: Option<f32>,
    /// Интенсивность собственного свечения материала в линейном пространстве.
    emissive_color: Option<[f32; 3]>,
    /// Карта собственного свечения (sRGB).
    emissive_map: Option<String>,
    /// Показатель степени блика: большее значение даёт более узкий и резкий блик.
    shininess: Option<f32>,
}

fn finite_or(value: Option<f32>, default: f32) -> f32 {
    value.filter(|value| value.is_finite()).unwrap_or(default)
}

fn finite_clamped(value: Option<f32>, default: f32, min: f32, max: f32) -> f32 {
    finite_or(value, default).clamp(min, max)
}

async fn load_optional_texture(
    dir: &Path,
    filename: Option<String>,
    maybe_filter: Option<FilterType>,
    purpose: TexturePurpose,
) -> SimpleResult<Option<MipMappedTexture>> {
    match filename {
        Some(filename) => Ok(Some(
            MipMappedTexture::try_from_file_async(dir.join(filename), maybe_filter, Some(purpose))
                .await?,
        )),
        None => Ok(None),
    }
}

/// Загрузить материал по его схеме из JSON-файла.
///
/// Пути к обычным текстурам и граням cubemap задаются относительно JSON-файла.
/// Ресурсы сцены регистрируются только после успешной загрузки всех файлов.
pub async fn load_material_from_file<P: AsRef<Path>>(
    scene: &mut Scene,
    filepath: P,
    maybe_filter: Option<FilterType>,
) -> SimpleResult<MaterialId> {
    let filepath = filepath.as_ref();
    let dir = filepath.parent().unwrap_or_else(|| Path::new("."));

    let content = read_to_string(filepath).await.map_err(SimpleError::from)?;
    let config: MaterialConfig = serde_json::from_str(&content).map_err(SimpleError::from)?;

    // Загружаем все текстуры и cubemap параллельно в пуле блокирующих потоков Tokio.
    // Если любой файл вернёт ошибку, try_join! прервёт ожидание и ничего не зарегистрирует в scene.
    let cubemap_fut = async {
        match config.cubemap {
            Some(cubemap_config) => Ok(Some(
                CubemapTexture::try_from_files_async(
                    CubemapTextureParams {
                        front: dir.join(cubemap_config.front),
                        back: dir.join(cubemap_config.back),
                        up: dir.join(cubemap_config.up),
                        down: dir.join(cubemap_config.down),
                        left: dir.join(cubemap_config.left),
                        right: dir.join(cubemap_config.right),
                        layout: cubemap_config.layout.unwrap_or_default(),
                    },
                    maybe_filter,
                )
                .await?,
            )),
            None => Ok(None),
        }
    };

    let (
        diffuse_texture,
        ambient_map,
        metallic_roughness_map,
        displacement_map,
        normal_map,
        specular_map,
        specular_color_map,
        emissive_map,
        cubemap,
    ) = try_join!(
        load_optional_texture(
            dir,
            config.diffuse_texture,
            maybe_filter,
            TexturePurpose::Color
        ),
        load_optional_texture(
            dir,
            config.ambient_map,
            maybe_filter,
            TexturePurpose::Ambient
        ),
        load_optional_texture(
            dir,
            config.metallic_roughness_map,
            maybe_filter,
            TexturePurpose::MetallicRoughness,
        ),
        load_optional_texture(
            dir,
            config.displacement_map,
            maybe_filter,
            TexturePurpose::Displacement,
        ),
        load_optional_texture(dir, config.normal_map, maybe_filter, TexturePurpose::Normal),
        load_optional_texture(
            dir,
            config.specular_map,
            maybe_filter,
            TexturePurpose::Specular
        ),
        load_optional_texture(
            dir,
            config.specular_color_map,
            maybe_filter,
            TexturePurpose::SpecularColor,
        ),
        load_optional_texture(
            dir,
            config.emissive_map,
            maybe_filter,
            TexturePurpose::Color
        ),
        cubemap_fut,
    )?;

    let has_specular_color_map = specular_color_map.is_some();
    let material = Material {
        mirror: config.mirror.unwrap_or(false),
        mirror_multiplier: finite_clamped(config.mirror_multiplier, 1.0, 0.0, 1.0),
        base_color: config
            .base_color
            .map(|c| Srgba::new(c[0], c[1], c[2], c[3]))
            .unwrap_or(WHITE),
        diffuse_texture: diffuse_texture.map(|texture| scene.register_texture(texture)),
        ambient_map: ambient_map.map(|texture| scene.register_texture(texture)),
        ambient_strength: finite_clamped(config.ambient_strength, 1.0, 0.0, 1.0),
        metallic_roughness_map: metallic_roughness_map
            .map(|texture| scene.register_texture(texture)),
        metallic_factor: finite_clamped(config.metallic_factor, 0.0, 0.0, 1.0),
        roughness_factor: finite_clamped(config.roughness_factor, 1.0, 0.0, 1.0),
        displacement_map: displacement_map.map(|texture| scene.register_texture(texture)),
        displacement_scale: finite_clamped(config.displacement_scale, 0.05, 0.0, f32::MAX),
        normal_map: normal_map.map(|texture| scene.register_texture(texture)),
        normal_scale: finite_or(config.normal_scale, 1.0),
        specular_map: specular_map.map(|texture| scene.register_texture(texture)),
        specular_map_alpha: config.specular_map_alpha.unwrap_or(false),
        cubemap: cubemap.map(|cubemap| scene.register_cubemap(cubemap)),
        reflection_strength: finite_clamped(config.reflection_strength, 0.0, 0.0, 1.0),
        reflection_tint: config
            .reflection_tint
            .map(|c| Srgba::new(c[0], c[1], c[2], c[3]))
            .unwrap_or(WHITE),
        opacity: finite_clamped(config.opacity, 1.0, 0.0, 1.0),
        specular_color: config
            .specular_color
            .map(|c| Srgba::new(c[0], c[1], c[2], c[3]))
            .unwrap_or(WHITE),
        specular_color_factor: config
            .specular_color_factor
            .unwrap_or([1.0, 1.0, 1.0])
            .map(|value| finite_clamped(Some(value), 1.0, 0.0, 1.0))
            .into(),
        specular_color_map: specular_color_map.map(|texture| scene.register_texture(texture)),
        has_specular_color_map,
        specular_strength: finite_clamped(config.specular_strength, 0.5, 0.0, f32::MAX),
        emissive_color: config
            .emissive_color
            .map(|color| {
                Vec3::from(color.map(|value| finite_clamped(Some(value), 0.0, 0.0, f32::MAX)))
            })
            .unwrap_or(Vec3::ZERO),
        emissive_map: emissive_map.map(|texture| scene.register_texture(texture)),
        shininess: finite_clamped(config.shininess, 32.0, 2.0, 256.0),
    };

    Ok(scene.register_material(material))
}

/// Материал поверхности: базовый цвет, карты, освещение и отражение окружения.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Material {
    /// Флаг планарного зеркального отражения.
    pub mirror: bool,
    /// Множитель яркости планарного отражения; Lua ограничивает его диапазоном `0.0..=1.0`.
    pub mirror_multiplier: f32,
    /// Базовый цвет поверхности.
    pub base_color: Srgba<u8>,
    /// Текстура albedo/diffuse.
    pub diffuse_texture: Option<TextureId>,
    /// Карта фонового затенения (AO).
    pub ambient_map: Option<TextureId>,
    /// Сила AO в диапазоне `0.0..=1.0`.
    pub ambient_strength: f32,
    /// Карта metallic-roughness glTF (metalness — B, roughness — G).
    pub metallic_roughness_map: Option<TextureId>,
    /// Фактор металличности glTF в диапазоне `0.0..=1.0`.
    pub metallic_factor: f32,
    /// Фактор шероховатости glTF в диапазоне `0.0..=1.0`.
    pub roughness_factor: f32,
    /// Карта смещения вершин вдоль нормали (высота 0.5 соответствует нулевому смещению).
    pub displacement_map: Option<TextureId>,
    /// Максимальная амплитуда смещения в локальных единицах модели.
    pub displacement_scale: f32,
    /// Карта нормалей в касательном пространстве.
    pub normal_map: Option<TextureId>,
    /// Множитель рельефа карты нормалей.
    pub normal_scale: f32,
    /// Карта маски блика (красный канал, либо alpha для KHR_materials_specular).
    pub specular_map: Option<TextureId>,
    /// Использовать alpha вместо красного канала карты блика.
    pub specular_map_alpha: bool,
    /// Кубическая карта окружения.
    pub cubemap: Option<CubemapId>,
    /// Сила отражения окружения в диапазоне `0.0..=1.0`.
    pub reflection_strength: f32,
    /// Цветовой множитель для отражения окружения.
    pub reflection_tint: Srgba<u8>,
    /// Прозрачность планарного зеркала; обычный шейдер поверхности пока её не использует.
    pub opacity: f32,
    /// Цвет блика Блинна—Фонга.
    pub specular_color: Srgba<u8>,
    /// Множитель RGB-компонент цвета блика KHR_materials_specular.
    pub specular_color_factor: Vec3,
    /// Карта цвета блика (sRGB; RGB-каналы KHR_materials_specular).
    pub specular_color_map: Option<TextureId>,
    /// Отметка о наличии карты цвета блика (нужна при отсутствии карты-текстуры).
    pub has_specular_color_map: bool,
    /// Множитель яркости блика; неотрицательное значение.
    pub specular_strength: f32,
    /// Интенсивность собственного свечения материала в линейном пространстве.
    pub emissive_color: Vec3,
    /// Карта собственного свечения (sRGB).
    pub emissive_map: Option<TextureId>,
    /// Показатель степени блика: большее значение даёт более узкий и резкий блик.
    pub shininess: f32,
}
impl Material {
    /// Является ли материал полупрозрачным (требует отрисовки в специальном шаге)
    pub fn is_transparent(&self) -> bool {
        !self.mirror && (self.opacity < 0.999 || self.base_color.alpha < 255)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graphics::{CubemapFaceAxis, CubemapTextureFace};
    use image::{Rgba, RgbaImage};
    use std::fs;
    use std::path::PathBuf;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TemporaryDirectory(PathBuf);

    impl TemporaryDirectory {
        fn new() -> Self {
            let unique = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .expect("system clock should be after UNIX epoch")
                .as_nanos();
            let path = std::env::temp_dir()
                .join(format!("steps3d-material-{}-{unique}", std::process::id()));
            fs::create_dir_all(&path).expect("create temporary directory");
            Self(path)
        }

        fn image(&self, name: &str) -> PathBuf {
            let path = self.0.join(name);
            RgbaImage::from_pixel(2, 2, Rgba([128, 64, 32, 255]))
                .save(&path)
                .expect("save test image");
            path
        }
    }

    impl Drop for TemporaryDirectory {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[tokio::test]
    async fn loads_all_material_properties_and_texture_purposes() {
        let directory = TemporaryDirectory::new();
        for name in [
            "diffuse.png",
            "ambient.png",
            "metallic-roughness.png",
            "displacement.png",
            "normal.png",
            "specular.png",
            "specular-color.png",
            "emissive.png",
            "front.png",
            "back.png",
            "up.png",
            "down.png",
            "left.png",
            "right.png",
        ] {
            directory.image(name);
        }
        let config_path = directory.0.join("material.json");
        fs::write(
            &config_path,
            r#"{
                "mirror": true,
                "mirror_multiplier": 0.75,
                "base_color": [10, 20, 30, 40],
                "diffuse_texture": "diffuse.png",
                "ambient_map": "ambient.png",
                "ambient_strength": 0.6,
                "metallic_roughness_map": "metallic-roughness.png",
                "metallic_factor": 0.4,
                "roughness_factor": 0.3,
                "displacement_map": "displacement.png",
                "displacement_scale": 0.2,
                "normal_map": "normal.png",
                "normal_scale": 0.8,
                "specular_map": "specular.png",
                "specular_map_alpha": true,
                "cubemap": {
                    "front": "front.png", "back": "back.png",
                    "up": "up.png", "down": "down.png",
                    "left": "left.png", "right": "right.png",
                    "layout": {
                        "front": "+x", "back": "-x",
                        "up": "+y", "down": "-y",
                        "left": "-z", "right": "+z"
                    }
                },
                "reflection_strength": 0.5,
                "reflection_tint": [50, 60, 70, 80],
                "opacity": 0.9,
                "specular_color": [90, 100, 110, 120],
                "specular_color_factor": [0.2, 0.3, 0.4],
                "specular_color_map": "specular-color.png",
                "specular_strength": 0.7,
                "emissive_color": [0.1, 0.2, 0.3],
                "emissive_map": "emissive.png",
                "shininess": 64
            }"#,
        )
        .expect("write material config");

        let mut scene = Scene::default();
        let id = load_material_from_file(&mut scene, &config_path, Some(FilterType::Nearest))
            .await
            .expect("load material");
        let material = *scene.get_material(id).expect("registered material");

        assert!(material.mirror);
        assert_eq!(material.mirror_multiplier, 0.75);
        assert_eq!(material.base_color, Srgba::new(10, 20, 30, 40));
        assert_eq!(material.ambient_strength, 0.6);
        assert_eq!(material.metallic_factor, 0.4);
        assert_eq!(material.roughness_factor, 0.3);
        assert_eq!(material.displacement_scale, 0.2);
        assert_eq!(material.normal_scale, 0.8);
        assert!(material.specular_map_alpha);
        assert_eq!(material.reflection_strength, 0.5);
        assert_eq!(material.reflection_tint, Srgba::new(50, 60, 70, 80));
        assert_eq!(material.opacity, 0.9);
        assert_eq!(material.specular_color, Srgba::new(90, 100, 110, 120));
        assert_eq!(material.specular_color_factor, Vec3::new(0.2, 0.3, 0.4));
        assert!(material.has_specular_color_map);
        assert_eq!(material.specular_strength, 0.7);
        assert_eq!(material.emissive_color, Vec3::new(0.1, 0.2, 0.3));
        assert_eq!(material.shininess, 64.0);

        let texture_purposes = [
            (material.diffuse_texture, TexturePurpose::Color),
            (material.ambient_map, TexturePurpose::Ambient),
            (
                material.metallic_roughness_map,
                TexturePurpose::MetallicRoughness,
            ),
            (material.displacement_map, TexturePurpose::Displacement),
            (material.normal_map, TexturePurpose::Normal),
            (material.specular_map, TexturePurpose::Specular),
            (material.specular_color_map, TexturePurpose::SpecularColor),
            (material.emissive_map, TexturePurpose::Color),
        ];
        for (texture_id, expected_purpose) in texture_purposes {
            let texture_id = texture_id.expect("configured texture");
            let texture = scene.get_texture(texture_id).expect("registered texture");
            assert_eq!(texture.get_purpose(), expected_purpose);
        }
        assert_eq!(scene.count_textures(), 8);
        assert_eq!(scene.count_cubemaps(), 1);
        let cubemap_id = material.cubemap.expect("configured cubemap");
        assert!(scene.has_cubemap(cubemap_id));
        let layout = scene
            .get_cubemap(cubemap_id)
            .expect("registered cubemap")
            .get_layout();
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Front),
            CubemapFaceAxis::PositiveX
        );
        assert_eq!(
            layout.get_direction(CubemapTextureFace::Right),
            CubemapFaceAxis::PositiveZ
        );
    }

    #[tokio::test]
    async fn omitted_properties_use_material_defaults_and_numeric_ranges_are_sanitized() {
        let directory = TemporaryDirectory::new();
        let config_path = directory.0.join("material.json");
        fs::write(
            &config_path,
            r#"{
                "mirror_multiplier": 2.0,
                "ambient_strength": -1.0,
                "metallic_factor": 2.0,
                "roughness_factor": -1.0,
                "displacement_scale": -2.0,
                "reflection_strength": 3.0,
                "opacity": -1.0,
                "specular_strength": -2.0,
                "shininess": 1000.0,
                "specular_color_factor": [2.0, -1.0, 0.5],
                "emissive_color": [-1.0, 0.25, 0.5]
            }"#,
        )
        .expect("write material config");

        let mut scene = Scene::default();
        let id = load_material_from_file(&mut scene, &config_path, None)
            .await
            .expect("load material");
        let material = scene.get_material(id).expect("registered material");

        assert_eq!(material.mirror_multiplier, 1.0);
        assert_eq!(material.ambient_strength, 0.0);
        assert_eq!(material.metallic_factor, 1.0);
        assert_eq!(material.roughness_factor, 0.0);
        assert_eq!(material.displacement_scale, 0.0);
        assert_eq!(material.reflection_strength, 1.0);
        assert_eq!(material.opacity, 0.0);
        assert_eq!(material.specular_strength, 0.0);
        assert_eq!(material.shininess, 256.0);
        assert_eq!(material.specular_color_factor, Vec3::new(1.0, 0.0, 0.5));
        assert_eq!(material.emissive_color, Vec3::new(0.0, 0.25, 0.5));

        let id = load_material_from_file(&mut scene, &config_path, None)
            .await
            .expect("load another material");
        // Fields omitted by the JSON remain at their runtime defaults.
        let material = scene.get_material(id).expect("registered material");
        assert_eq!(material.normal_scale, Material::default().normal_scale);
        assert_eq!(material.base_color, Material::default().base_color);
        assert_eq!(material.diffuse_texture, None);
        assert_eq!(material.cubemap, None);
    }

    #[tokio::test]
    async fn failed_texture_load_does_not_leave_partial_scene_resources() {
        let directory = TemporaryDirectory::new();
        directory.image("diffuse.png");
        let config_path = directory.0.join("material.json");
        fs::write(
            &config_path,
            r#"{"diffuse_texture":"diffuse.png","normal_map":"missing.png"}"#,
        )
        .expect("write material config");

        let mut scene = Scene::default();
        assert!(
            load_material_from_file(&mut scene, &config_path, None)
                .await
                .is_err()
        );
        assert_eq!(scene.count_textures(), 0);
    }

    #[tokio::test]
    async fn unknown_config_fields_are_rejected_instead_of_silently_ignored() {
        let directory = TemporaryDirectory::new();
        let config_path = directory.0.join("material.json");
        fs::write(&config_path, r#"{"base_colour":[255,255,255,255]}"#)
            .expect("write material config");

        let mut scene = Scene::default();
        assert!(
            load_material_from_file(&mut scene, &config_path, None)
                .await
                .is_err()
        );
        assert_eq!(scene.count_textures(), 0);
    }
}

impl Default for Material {
    fn default() -> Self {
        Self {
            mirror: false,
            mirror_multiplier: 1.0,
            base_color: WHITE,
            diffuse_texture: None,
            ambient_map: None,
            ambient_strength: 1.0,
            metallic_roughness_map: None,
            metallic_factor: 0.0,
            roughness_factor: 1.0,
            displacement_map: None,
            displacement_scale: 0.05,
            normal_map: None,
            normal_scale: 1.0,
            specular_map: None,
            specular_map_alpha: false,
            cubemap: None,
            reflection_strength: 0.0,
            reflection_tint: WHITE,
            opacity: 1.0,
            specular_color: WHITE,
            specular_color_factor: Vec3::ONE,
            specular_color_map: None,
            has_specular_color_map: false,
            specular_strength: 0.5,
            emissive_color: Vec3::ZERO,
            emissive_map: None,
            shininess: 32.0,
        }
    }
}
