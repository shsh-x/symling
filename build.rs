use std::path::PathBuf;

fn detect_payload_path(manifest_dir: &str) -> Option<PathBuf> {
    if let Ok(explicit) = std::env::var("SYMLING_PAYLOAD_PATH") {
        let p = PathBuf::from(explicit);
        if p.is_file() {
            return Some(p);
        }
    }

    let root = PathBuf::from(manifest_dir);
    let candidates = [
        root.join("payload").join("symling-win64.zip"),
        root.join("target").join("release").join("symling-win64.zip"),
        root.join("target").join("release").join("symling.exe"),
    ];

    candidates.into_iter().find(|p| p.is_file())
}

fn main() {
    let config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_config("ui/app.slint", config)
        .expect("Failed to compile Slint UI");

    let out_dir = PathBuf::from(std::env::var("OUT_DIR").expect("OUT_DIR not set"));
    let setup_config = slint_build::CompilerConfiguration::new().with_style("fluent".into());
    slint_build::compile_with_output_path(
        "ui/setup_installer.slint",
        out_dir.join("setup_installer.rs"),
        setup_config,
    )
    .expect("Failed to compile setup installer Slint UI");

    println!("cargo:rustc-check-cfg=cfg(has_embedded_payload)");
    println!("cargo:rerun-if-env-changed=SYMLING_PAYLOAD_PATH");
    if let Ok(manifest_dir) = std::env::var("CARGO_MANIFEST_DIR") {
        if let Some(payload) = detect_payload_path(&manifest_dir) {
            println!("cargo:rerun-if-changed={}", payload.display());
            println!("cargo:rustc-cfg=has_embedded_payload");
            println!(
                "cargo:rustc-env=SYMLING_EMBEDDED_PAYLOAD={}",
                payload.display()
            );
        }
    }

    #[cfg(target_os = "windows")]
    {
        let icon_path = "ui/assets/symling.ico";
        println!("cargo:rerun-if-changed={icon_path}");
        if std::path::Path::new(icon_path).exists() {
            let mut res = winres::WindowsResource::new();
            res.set_icon(icon_path);
            res.compile().expect("Failed to embed Windows icon resource");
        }
    }
}
