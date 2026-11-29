fn main() {
    println!("cargo:rerun-if-changed=permissions");
    println!("cargo:rerun-if-changed=capabilities");
    tauri_build::try_build(
        tauri_build::Attributes::new().app_manifest(tauri_build::AppManifest::new()),
    )
    .expect("failed to run tauri-build");
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some()
        && let Ok(out_dir) = std::env::var("OUT_DIR")
    {
        let gnu_res = std::path::Path::new(&out_dir).join("libresource.a");
        let msvc_res = std::path::Path::new(&out_dir).join("resource.lib");
        if gnu_res.exists() {
            println!("cargo:rustc-link-arg-tests={}", gnu_res.display());
        } else if msvc_res.exists() {
            println!("cargo:rustc-link-arg-tests={}", msvc_res.display());
        }
    }
}
