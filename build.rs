use std::env;
use std::fs;
use std::path::{Path, PathBuf};

fn create_luau_types_bundle(types_dir: PathBuf) {
    // Перезапускать build.rs при изменении папки или любого из исходных файлов
    println!("cargo:rerun-if-changed={}", types_dir.display());

    let files = [
        "auxillary.d.luau",
        "utils.d.luau",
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

fn gen_ktx2_for_one(source: PathBuf) {
    use std::process::Command;

    let mut target = source.clone();
    target.set_extension("ktx2");

    let output = Command::new("ktx")
        .args([
            "create",
            "--format",
            "R8G8B8A8_UNORM",
            "--assign-tf",
            "linear",
            "--generate-mipmap",
            "--mipmap-filter",
            "lanczos3",
            "--zstd",
            "9",
            source.to_str().unwrap(),
            target.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    println!("status: {}", output.status);
    println!("stdout: {}", String::from_utf8_lossy(&output.stdout));
    if !output.stderr.is_empty() {
        eprintln!("stderr: {}", String::from_utf8_lossy(&output.stderr));
    }
}

fn gen_ktx2(textures_dir: PathBuf) {
    use glob::glob;

    let jpg_pattern = textures_dir.join("**/*.jpg").into_string().unwrap();
    let jpg_files = glob(&jpg_pattern).unwrap();
    for file in jpg_files {
        let file = file.unwrap();
        println!("cargo:rerun-if-changed={}", file.display());
        gen_ktx2_for_one(file);
    }

    let png_pattern = textures_dir.join("**/*.png").into_string().unwrap();
    let png_files = glob(&png_pattern).unwrap();
    for file in png_files {
        let file = file.unwrap();
        println!("cargo:rerun-if-changed={}", file.display());
        gen_ktx2_for_one(file);
    }
}

fn main() {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap();

    let types_dir = Path::new(&manifest_dir).join("luau-types");
    create_luau_types_bundle(types_dir);

    let textures_dir = Path::new(&manifest_dir).join("resources/textures");
    gen_ktx2(textures_dir);
}
