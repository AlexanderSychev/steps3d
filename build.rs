use std::env;
use std::fs;
use std::path::{Path, PathBuf};

mod material {
    use glob::glob;
    use serde::Deserialize;
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::process::Command;

    const KTX2_SRGB_FORMAT: &str = "R8G8B8A8_SRGB";
    const KTX2_LINEAR_FORMAT: &str = "R8G8B8A8_UNORM";

    /// Манифест кубической карты (имена файлов относительно каталога карты)
    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct CubemapManifest {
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
    }
    impl CubemapManifest {
        fn from_file(filepath: &Path) -> Self {
            let content = fs::read_to_string(filepath).unwrap_or_else(|err| {
                panic!(
                    "Не удалось прочитать манифест {}: {err}",
                    filepath.display()
                )
            });
            serde_json::from_str(&content).unwrap_or_else(|err| {
                panic!(
                    "Не удалось разобрать манифест {}: {err}",
                    filepath.display()
                )
            })
        }
    }

    /// Манифест текстур материала (имена файлов относительно каталога материала)
    #[derive(Debug, Deserialize)]
    #[serde(deny_unknown_fields)]
    struct TexturesManifest {
        /// Текстура albedo/diffuse.
        diffuse_texture: Option<String>,
        /// Карта фонового затенения (AO).
        ambient_map: Option<String>,
        /// Карта metallic-roughness glTF (metalness — B, roughness — G).
        metallic_roughness_map: Option<String>,
        /// Карта нормалей в касательном пространстве.
        normal_map: Option<String>,
        /// Карта смещения вершин вдоль нормали (высота 0.5 соответствует нулевому смещению).
        displacement_map: Option<String>,
        /// Карта маски блика (красный канал, либо alpha для KHR_materials_specular).
        specular_map: Option<String>,
        /// Карта цвета блика (sRGB; RGB-каналы KHR_materials_specular).
        specular_color_map: Option<String>,
        /// Карта собственного свечения (sRGB).
        emissive_map: Option<String>,
        /// Кубическая карта окружения.
        cubemap: Option<CubemapManifest>,
    }
    impl TexturesManifest {
        fn from_file(filepath: &Path) -> Self {
            let content = fs::read_to_string(filepath).unwrap_or_else(|err| {
                panic!(
                    "Не удалось прочитать манифест {}: {err}",
                    filepath.display()
                )
            });
            serde_json::from_str(&content).unwrap_or_else(|err| {
                panic!(
                    "Не удалось разобрать манифест {}: {err}",
                    filepath.display()
                )
            })
        }
    }

    fn get_ktx2_for(source: &Path, output_format: &str, assign_tf: &str) {
        let mut target = source.to_path_buf();
        target.set_extension("ktx2");

        let output = Command::new("ktx")
            .args([
                "create",
                "--format",
                output_format,
                "--assign-tf",
                assign_tf,
                "--generate-mipmap",
                "--mipmap-filter",
                "lanczos3",
                "--zstd",
                "9",
                source.to_str().unwrap(),
                target.to_str().unwrap(),
            ])
            .output()
            .unwrap_or_else(|err| {
                panic!(
                    "Не удалось запустить ktx create для {}: {err}",
                    source.display()
                )
            });

        if !output.status.success() {
            panic!(
                "ktx create завершился с ошибкой для {} (статус {}):\n{}{}",
                source.display(),
                output.status,
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr),
            );
        }
        let stderr = String::from_utf8_lossy(&output.stderr);
        if !stderr.trim().is_empty() {
            eprintln!("ktx create: {}", stderr.trim());
        }
    }

    fn gen_ktx2_for_source(
        dirname: &Path,
        relative: Option<&str>,
        output_format: &str,
        assign_tf: &str,
    ) {
        let Some(relative) = relative else {
            return;
        };
        let source = dirname.join(relative);
        println!("cargo:rerun-if-changed={}", source.display());
        get_ktx2_for(&source, output_format, assign_tf);
    }

    fn gen_ktx2_for_texture_manifest(file: &Path) {
        let manifest = TexturesManifest::from_file(file);
        let dirname = file.parent().unwrap_or(Path::new("."));

        // Цветовые карты (TexturePurpose::Color / SpecularColor) хранятся в sRGB.
        gen_ktx2_for_source(
            dirname,
            manifest.diffuse_texture.as_deref(),
            KTX2_SRGB_FORMAT,
            "srgb",
        );
        gen_ktx2_for_source(
            dirname,
            manifest.specular_color_map.as_deref(),
            KTX2_SRGB_FORMAT,
            "srgb",
        );
        gen_ktx2_for_source(
            dirname,
            manifest.emissive_map.as_deref(),
            KTX2_SRGB_FORMAT,
            "srgb",
        );

        // Карты данных (Ambient, Displacement, Normal, Specular, MetallicRoughness) — линейные.
        for relative in [
            manifest.ambient_map.as_deref(),
            manifest.displacement_map.as_deref(),
            manifest.normal_map.as_deref(),
            manifest.specular_map.as_deref(),
            manifest.metallic_roughness_map.as_deref(),
        ] {
            gen_ktx2_for_source(dirname, relative, KTX2_LINEAR_FORMAT, "linear");
        }

        if let Some(cubemap) = manifest.cubemap {
            get_ktx2_for_cubemap(dirname, &cubemap);
        }
    }

    fn get_ktx2_for_cubemap(dirname: &Path, cubemap: &CubemapManifest) {
        // Кубические карты окружения — цветовые (OpenGL загружает их как GL_SRGB8_ALPHA8).
        for relative in [
            cubemap.back.as_str(),
            cubemap.down.as_str(),
            cubemap.front.as_str(),
            cubemap.left.as_str(),
            cubemap.right.as_str(),
            cubemap.up.as_str(),
        ] {
            gen_ktx2_for_source(dirname, Some(relative), KTX2_SRGB_FORMAT, "srgb");
        }
    }

    fn get_ktx2_for_cubemap_manifest(file: &Path) {
        let cubemap = CubemapManifest::from_file(file);
        let dirname = file.parent().unwrap_or(Path::new("."));
        get_ktx2_for_cubemap(dirname, &cubemap);
    }

    pub fn build_ktx2_containers(textures_dir: PathBuf) {
        let texture_manifest_pattern = textures_dir.join("**/textures.manifest.json");
        let texture_manifest_files =
            glob(&texture_manifest_pattern.into_string().unwrap()).unwrap();
        for file in texture_manifest_files {
            let file = file.unwrap();
            println!("cargo:rerun-if-changed={}", file.display());
            gen_ktx2_for_texture_manifest(&file);
        }

        let cubemap_manifest_pattern = textures_dir.join("**/cubemap.manifest.json");
        let cubemap_manifest_files =
            glob(&cubemap_manifest_pattern.into_string().unwrap()).unwrap();
        for file in cubemap_manifest_files {
            let file = file.unwrap();
            println!("cargo:rerun-if-changed={}", file.display());
            get_ktx2_for_cubemap_manifest(&file);
        }
    }
}

fn create_luau_types_bundle(types_dir: PathBuf) {
    // Перезапускать build.rs при изменении папки или любого из исходных файлов
    println!("cargo:rerun-if-changed={}", types_dir.display());

    let files = [
        "auxillary.d.luau",
        "utils.d.luau",
        "physics.d.luau",
        "pivot.d.luau",
        "material.d.luau",
        "input.d.luau",
        "light.d.luau",
        "mesh.d.luau",
        "camera.d.luau",
        "cranberry.d.luau",
    ];

    let mut bundle = String::from(
        "-- Файл сгенерирован автоматически через build.rs. Не редактируйте вручную.\n\n",
    );

    for file_name in files {
        let file_path = types_dir.join(file_name);
        println!("cargo:rerun-if-changed={}", file_path.display());

        let content = fs::read_to_string(&file_path)
            .unwrap_or_else(|e| panic!("Не удалось прочитать {}: {e}", file_path.display()));

        bundle.push_str(&format!("-- === {file_name} ===\n"));
        bundle.push_str(content.trim());
        bundle.push_str("\n\n");
    }

    let out_path = types_dir.join(".bundle.d.luau");

    // Пишем на диск только если содержимое изменилось, чтобы не дергать file watcher в VS Code
    if fs::read_to_string(&out_path).ok().as_deref() != Some(&bundle) {
        fs::write(&out_path, bundle)
            .unwrap_or_else(|e| panic!("Не удалось записать {}: {e}", out_path.display()));
    }
}

fn main() {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap();

    let types_dir = Path::new(&manifest_dir).join("luau-types");
    create_luau_types_bundle(types_dir);

    let textures_dir = Path::new(&manifest_dir).join("resources/textures");
    material::build_ktx2_containers(textures_dir);
}
