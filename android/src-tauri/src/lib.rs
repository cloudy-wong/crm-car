//! CRM-Car Android 在线客户端外壳。
//!
//! 复用 `web/dist` 的 React/TS 客户端，登录页可填写任一自托管 `crm-server`
//! 地址（http/https）。Android 端不运行本地 SQLCipher 或内嵌同步服务；
//! 导出文件写入应用可写目录（优先公共下载目录，失败回退应用数据目录）。

use base64::Engine;
use std::path::{Path, PathBuf};
use tauri::Manager;

/// 与桌面端相同的文件名清洗规则。
pub fn safe_export_name(raw: &str) -> String {
    let base = raw
        .rsplit(['/', '\\'])
        .next()
        .unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .collect::<String>();
    let trimmed = base.trim().trim_matches('.').trim();
    let name = if trimmed.is_empty() {
        "export.bin"
    } else {
        trimmed
    };
    if name.chars().count() > 180 {
        let ext = Path::new(name).extension().and_then(|v| v.to_str());
        let stem: String = name.chars().take(160).collect();
        match ext {
            Some(ext) if !ext.is_empty() && ext.len() <= 16 => format!("{stem}.{ext}"),
            _ => stem,
        }
    } else {
        name.to_string()
    }
}

fn write_export_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("创建导出目录失败（{}）：{e}", parent.display()))?;
        }
    }
    let file_name = path
        .file_name()
        .and_then(|v| v.to_str())
        .unwrap_or("export.bin");
    let tmp = path.with_file_name(format!(".{file_name}.tmp"));
    let result = (|| -> std::io::Result<()> {
        std::fs::write(&tmp, bytes)?;
        std::fs::rename(&tmp, path)?;
        Ok(())
    })();
    if let Err(e) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("写入导出文件失败（{}）：{e}", path.display()));
    }
    Ok(())
}

fn export_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    if let Some(dir) = std::env::var("CRM_EXPORT_DIR")
        .ok()
        .filter(|v| !v.trim().is_empty())
    {
        return Ok(PathBuf::from(dir));
    }
    // Android 上公共下载目录可能不可写；失败时回退应用数据目录。
    let paths = app.path();
    paths
        .download_dir()
        .map(|dir| dir.join("CRM-Car"))
        .or_else(|_| paths.app_data_dir().map(|dir| dir.join("exports")))
        .map_err(|e| format!("无法解析导出目录：{e}"))
}

#[tauri::command]
async fn save_export_file(
    app: tauri::AppHandle,
    file_name: String,
    data_base64: String,
) -> Result<Option<String>, String> {
    let name = safe_export_name(&file_name);
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(data_base64.as_bytes())
        .map_err(|_| "导出数据不是合法 base64".to_string())?;
    let dir = export_dir(&app)?;
    let path = dir.join(&name);
    if let Err(readonly) = write_export_file(&path, &bytes) {
        // 公共下载目录在 scoped storage 下可能拒绝写入；回退到应用数据目录。
        let fallback_dir = app
            .path()
            .app_data_dir()
            .map(|dir| dir.join("exports"))
            .map_err(|e| format!("无法解析应用导出目录：{e}"))?;
        let fallback = fallback_dir.join(&name);
        write_export_file(&fallback, &bytes).map_err(|e| format!("{readonly}；回退失败：{e}"))?;
        return Ok(Some(fallback.to_string_lossy().to_string()));
    }
    Ok(Some(path.to_string_lossy().to_string()))
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![save_export_file])
        .run(tauri::generate_context!())
        .expect("error while running CRM-Car Android client");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_android_safe_export_name() {
        assert_eq!(safe_export_name("a/b/c.csv"), "c.csv");
        assert_eq!(safe_export_name("   "), "export.bin");
        assert!(safe_export_name(&"x".repeat(300)).chars().count() <= 180);
    }

    #[test]
    fn test_android_export_writes_atomically() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("out.xlsx");
        write_export_file(&path, b"PK").unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), b"PK");
        assert!(!path.with_file_name(".out.xlsx.tmp").exists());
    }
}
