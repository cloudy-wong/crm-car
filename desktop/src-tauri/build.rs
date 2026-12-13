fn main() {
    // 应用自定义命令需要生成 ACL 权限（Tauri 2），否则前端 invoke 会报
    // "save_export_file not allowed. Plugin not found"。
    let attributes = tauri_build::Attributes::new()
        .app_manifest(tauri_build::AppManifest::new().commands(&["save_export_file"]));
    tauri_build::try_build(attributes).expect("tauri-build failed");
}
