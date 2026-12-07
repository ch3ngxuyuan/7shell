//! 系统级外部独立窗口创建命令：允许将终端、网络连接表、安全运维、常用命令、实时 IP 提取窗
//! 弹出为真正的操作系统级 WebviewWindow，可自由拖拽至软件外部或副屏，并共享后端 SSH 会话。
//!
//! 独立文件以最小化对上游代码的侵入，降低同步冲突。
//!
//! @author Silence
//! @created 2026-12-07

use std::path::PathBuf;

use sevenshell_error::ShellError;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

/// 打开或聚焦一个操作系统级外部独立窗口。
///
/// `label` 必须以 `detached-` 开头以便匹配 `capabilities/detached.json` 的权限白名单。
/// `query` 为前端路由查询串（例如 `detached=terminal&handle=xxx&title=web-01`）。
///
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn window_open_detached(
    app: AppHandle,
    label: String,
    title: String,
    query: String,
    width: Option<f64>,
    height: Option<f64>,
) -> Result<(), ShellError> {
    let safe_label = validate_window_label(&label)?;
    let safe_query = validate_window_query(&query)?;

    // 若同 label 窗口已打开，直接恢复并置前聚焦，避免重复弹出多个相同窗口。
    if let Some(existing) = app.get_webview_window(&safe_label) {
        let _ = existing.unminimize();
        let _ = existing.show();
        let _ = existing.set_focus();
        return Ok(());
    }

    let win_width = width.unwrap_or(920.0).clamp(480.0, 2400.0);
    let win_height = height.unwrap_or(620.0).clamp(320.0, 1600.0);
    let url_path = format!("index.html?{safe_query}");

    WebviewWindowBuilder::new(&app, &safe_label, WebviewUrl::App(PathBuf::from(url_path)))
        .title(if title.trim().is_empty() { "7Shell" } else { title.trim() })
        .inner_size(win_width, win_height)
        .min_inner_size(460.0, 300.0)
        .resizable(true)
        .decorations(true)
        .build()
        .map_err(|err| ShellError::app_unsupported(&format!("创建外部独立窗口失败: {err}")))?;

    Ok(())
}

/// 校验独立窗口 label：必须以 `detached-` 开头且仅包含安全字符。
/// @author Silence
/// @created 2026-12-07
fn validate_window_label(raw: &str) -> Result<String, ShellError> {
    let trimmed = raw.trim();
    if !trimmed.starts_with("detached-") || trimmed.len() > 80 {
        return Err(ShellError::app_unsupported("无效的独立窗口标识"));
    }
    if !trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err(ShellError::app_unsupported("独立窗口标识包含非法字符"));
    }
    Ok(trimmed.to_string())
}

/// 校验前端查询串，阻止路径穿越或协议注入。
/// @author Silence
/// @created 2026-12-07
fn validate_window_query(raw: &str) -> Result<String, ShellError> {
    let trimmed = raw.trim().trim_start_matches('?');
    if trimmed.is_empty() || trimmed.len() > 1500 || trimmed.contains("..") || trimmed.contains('\n') || trimmed.contains('\r') {
        return Err(ShellError::app_unsupported("无效的独立窗口参数"));
    }
    Ok(trimmed.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_detached_window_label_and_query() {
        assert_eq!(
            validate_window_label("detached-terminal-abc_1").unwrap(),
            "detached-terminal-abc_1"
        );
        assert!(validate_window_label("main").is_err());
        assert!(validate_window_label("detached-bad/label").is_err());
        assert_eq!(
            validate_window_query("?detached=ip-extractor&handle=h1").unwrap(),
            "detached=ip-extractor&handle=h1"
        );
        assert!(validate_window_query("../secret").is_err());
    }
}

