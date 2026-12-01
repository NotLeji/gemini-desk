fn main() {
    let manifest = tauri_build::AppManifest::new().commands(&["bridge_emit"]);
    let attrs = tauri_build::Attributes::new().app_manifest(manifest);
    if let Err(err) = tauri_build::try_build(attrs) {
        panic!("failed to run tauri-build: {err}");
    }
}
