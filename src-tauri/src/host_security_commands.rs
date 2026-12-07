//! 远程主机安全与运维扩展 Tauri 命令封装（防火墙 / IP 黑名单 / 在线用户 / 登录历史）。
//!
//! 独立文件以最小化对上游 `src-tauri/src/commands/` 的改动，降低同步冲突。
//!
//! @author Silence
//! @created 2026-12-07

use sevenshell_core::file_search_custom::{
    FileContentSearchRequest, FileContentSearchResult, WebLogLinesSnapshot,
};
use sevenshell_core::host_security_custom::{
    BlacklistSnapshot, FirewallStatus, LoginHistorySnapshot, OnlineUserRow,
};
use sevenshell_core::web_log_custom::ConnectionWebLogsSnapshot;
use sevenshell_error::ShellError;
use tauri::State;

use crate::state::ShellState;

/// 查询远程主机防火墙状态与开放规则。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_firewall_status(state: State<'_, ShellState>, handle: String) -> Result<FirewallStatus, ShellError> {
    state.core().host_firewall_status(&handle).await
}

/// 读取远程主机 IP 黑名单列表。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_blacklist_list(
    state: State<'_, ShellState>,
    handle: String,
) -> Result<BlacklistSnapshot, ShellError> {
    state.core().host_blacklist_list(&handle).await
}

/// 在远程主机防火墙中封禁指定 IP。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_blacklist_ban(
    state: State<'_, ShellState>,
    handle: String,
    ip: String,
) -> Result<BlacklistSnapshot, ShellError> {
    state.core().host_blacklist_ban(&handle, &ip).await
}

/// 批量封禁多个 IP 到远程主机防火墙黑名单。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_blacklist_ban_batch(
    state: State<'_, ShellState>,
    handle: String,
    ips: Vec<String>,
) -> Result<BlacklistSnapshot, ShellError> {
    state.core().host_blacklist_ban_batch(&handle, &ips).await
}

/// 开启或关闭远程主机防火墙服务。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_firewall_toggle(
    state: State<'_, ShellState>,
    handle: String,
    enable: bool,
) -> Result<FirewallStatus, ShellError> {
    state.core().host_firewall_toggle(&handle, enable).await
}

/// 重载远程主机防火墙规则。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_firewall_reload(
    state: State<'_, ShellState>,
    handle: String,
) -> Result<FirewallStatus, ShellError> {
    state.core().host_firewall_reload(&handle).await
}

/// 放行指定端口或端口段。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_firewall_open_port(
    state: State<'_, ShellState>,
    handle: String,
    port: String,
    protocol: String,
) -> Result<FirewallStatus, ShellError> {
    state.core().host_firewall_open_port(&handle, &port, &protocol).await
}

/// 关闭指定端口或端口段。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_firewall_close_port(
    state: State<'_, ShellState>,
    handle: String,
    port: String,
    protocol: String,
) -> Result<FirewallStatus, ShellError> {
    state.core().host_firewall_close_port(&handle, &port, &protocol).await
}

/// 从远程主机防火墙中解封指定 IP。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_blacklist_unban(
    state: State<'_, ShellState>,
    handle: String,
    ip: String,
) -> Result<BlacklistSnapshot, ShellError> {
    state.core().host_blacklist_unban(&handle, &ip).await
}

/// 获取远程主机当前在线登录用户列表。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_online_users(state: State<'_, ShellState>, handle: String) -> Result<Vec<OnlineUserRow>, ShellError> {
    state.core().host_online_users(&handle).await
}

/// 强制踢下线指定在线登录用户。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_kick_user(
    state: State<'_, ShellState>,
    handle: String,
    tty: String,
    pid: Option<u32>,
) -> Result<(), ShellError> {
    state.core().host_kick_user(&handle, &tty, pid).await
}

/// 读取远程主机用户登录历史（成功与失败记录）。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_login_history(
    state: State<'_, ShellState>,
    handle: String,
    limit: usize,
) -> Result<LoginHistorySnapshot, ShellError> {
    state.core().host_login_history(&handle, limit).await
}

/// 查询指定连接 IP 关联的近期 Web 访问日志（站点 / 接口路径 / 状态码 / User-Agent）。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_connection_web_logs(
    state: State<'_, ShellState>,
    handle: String,
    pid: Option<u32>,
    ip: String,
    limit: Option<usize>,
    full_file: Option<bool>,
    selected_files: Option<Vec<String>>,
) -> Result<ConnectionWebLogsSnapshot, ShellError> {
    state
        .core()
        .host_connection_web_logs(&handle, pid, &ip, limit, full_file, selected_files)
        .await
}

/// 终止远程主机上的指定进程（支持温和 SIGTERM 或强制 SIGKILL）。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_kill_process(
    state: State<'_, ShellState>,
    handle: String,
    pid: u32,
    force: bool,
) -> Result<(), ShellError> {
    state.core().host_kill_process(&handle, pid, force).await
}

/// 扫描远程主机常见 Web 日志目录，返回可用日志路径列表。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_web_log_list(state: State<'_, ShellState>, handle: String) -> Result<Vec<String>, ShellError> {
    state.core().host_web_log_list(&handle).await
}

/// 实时读取网站日志末尾 N 行（支持关键词/正则包含与排除过滤）。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn host_web_log_tail(
    state: State<'_, ShellState>,
    handle: String,
    file: String,
    lines: Option<usize>,
    include_pattern: Option<String>,
    exclude_pattern: Option<String>,
    is_regex: Option<bool>,
    exclude_regex: Option<bool>,
    case_sensitive: Option<bool>,
) -> Result<WebLogLinesSnapshot, ShellError> {
    state
        .core()
        .host_web_log_tail(
            &handle,
            &file,
            lines,
            include_pattern,
            exclude_pattern,
            is_regex,
            exclude_regex,
            case_sensitive,
        )
        .await
}

/// 历史网站日志全文件搜索（支持关键词/正则与上下文行数）。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn host_web_log_search(
    state: State<'_, ShellState>,
    handle: String,
    file: String,
    pattern: String,
    is_regex: Option<bool>,
    case_sensitive: Option<bool>,
    before_lines: Option<usize>,
    after_lines: Option<usize>,
    limit: Option<usize>,
) -> Result<WebLogLinesSnapshot, ShellError> {
    state
        .core()
        .host_web_log_search(&handle, &file, &pattern, is_regex, case_sensitive, before_lines, after_lines, limit)
        .await
}

/// 大文件截断只读预览返回结构。
#[derive(Debug, Clone, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileHeadPreview {
    /// 已读取的前 N 字节文本内容
    pub content: String,
    /// 文件真实总字节数
    pub total_bytes: u64,
    /// 本次实际加载的字节数
    pub loaded_bytes: usize,
}

/// 读取远程大文件的前 `max_bytes` 字节（默认/上限 2MB）供编辑器只读预览。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_read_file_head(
    state: State<'_, ShellState>,
    handle: String,
    path: String,
    max_bytes: Option<usize>,
) -> Result<FileHeadPreview, ShellError> {
    let limit = max_bytes.unwrap_or(2 * 1024 * 1024);
    let (content, total_bytes) = state.core().read_text_file_head(&handle, &path, limit).await?;
    let loaded_bytes = content.len();
    Ok(FileHeadPreview {
        content,
        total_bytes,
        loaded_bytes,
    })
}

/// 远程目录与文件内容高级搜索（后缀/时间段/正则/上下文/自动导出）。
/// @author Silence
/// @created 2026-12-07
#[tauri::command]
pub async fn host_file_content_search(
    state: State<'_, ShellState>,
    handle: String,
    request: FileContentSearchRequest,
) -> Result<FileContentSearchResult, ShellError> {
    state.core().host_file_content_search(&handle, request).await
}
