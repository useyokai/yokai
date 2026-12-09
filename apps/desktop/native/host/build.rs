fn main() {
    const COMMANDS: &[&str] = &["view_snapshot", "connect", "submit", "cancel", "reconcile", "save_draft", "create_instance", "check_setup"];
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS));
    tauri_build::try_build(attributes).expect("desktop configuration or ACL generation failed");
}
