use std::env;
use std::fs;
use std::path::Path;

fn main() {
    let manifest_dir = env::var("CARGO_MANIFEST_DIR").unwrap();
    let types_dir = Path::new(&manifest_dir).join("luau-types");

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
