/**
 * 远程主机安全与运维扩展（防火墙 / IP 黑名单 / 在线用户 / 登录历史）的后端 IPC 封装。
 *
 * 独立放在 `lib/backend/` 目录下以遵守前端传输层边界约束，不修改上游 `tauri.ts`。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { isDesktopRuntime } from "@/lib/runtime";

import { invoke } from "./ipc";

/** 防火墙状态与开放规则概览。 */
export interface FirewallStatus {
  readonly backend: string;
  readonly active: boolean;
  readonly summary: string;
  readonly ports: readonly string[];
  readonly services: readonly string[];
  readonly rules: readonly string[];
  readonly rawOutput: string;
}

/** 单条 IP 黑名单记录。 */
export interface BlacklistEntry {
  readonly ip: string;
  readonly rule: string;
}

/** IP 黑名单快照。 */
export interface BlacklistSnapshot {
  readonly backend: string;
  readonly entries: readonly BlacklistEntry[];
}

/** 当前在线登录用户记录。 */
export interface OnlineUserRow {
  readonly user: string;
  readonly tty: string;
  readonly loginTime: string;
  readonly idle: string;
  readonly pid: number | null;
  readonly fromIp: string;
}

/** 单条用户登录历史记录。 */
export interface LoginHistoryRow {
  readonly user: string;
  readonly tty: string;
  readonly ip: string;
  readonly timeInfo: string;
  readonly kind: string;
}

/** 登录历史快照（成功 + 失败）。 */
export interface LoginHistorySnapshot {
  readonly logins: readonly LoginHistoryRow[];
  readonly failures: readonly LoginHistoryRow[];
}

/** 单条解析后的 Web 访问请求记录。 */
export interface WebRequestLogRow {
  readonly site: string;
  readonly time: string;
  readonly method: string;
  readonly path: string;
  readonly status: string;
  readonly bytes: string;
  readonly referer: string;
  readonly userAgent: string;
  readonly logFile: string;
  readonly rawLine: string;
}

/** 单个连接 IP 的近期 Web 请求查询结果快照。 */
export interface ConnectionWebLogsSnapshot {
  readonly ip: string;
  readonly pid: number | null;
  readonly scannedFiles: readonly string[];
  readonly entries: readonly WebRequestLogRow[];
}

/** 网站日志实时 tail / 历史搜索结果快照。 */
export interface WebLogLinesSnapshot {
  readonly file: string;
  readonly lines: readonly string[];
  readonly total: number;
}

/** 远程文件内容高级搜索入参。 */
export interface FileContentSearchRequest {
  readonly targetPath: string;
  readonly extensions?: string;
  readonly timeFrom?: string;
  readonly timeTo?: string;
  readonly pattern?: string;
  readonly fileNameOnly?: boolean;
  readonly isRegex?: boolean;
  readonly caseSensitive?: boolean;
  readonly beforeLines?: number;
  readonly afterLines?: number;
  readonly maxResults?: number;
  readonly outputPath?: string;
}

/** 单条文件内容搜索命中记录（含文件元数据）。 */
export interface FileSearchMatchItem {
  readonly file: string;
  readonly lineNumber: number;
  readonly content: string;
  readonly sizeBytes: number;
  readonly permissions: string;
  readonly owner: string;
  readonly modifiedAt: string;
  readonly createdAt: string;
}

/** 大文件截断只读预览快照。 */
export interface FileHeadPreview {
  readonly content: string;
  readonly totalBytes: number;
  readonly loadedBytes: number;
}

/** 远程文件内容搜索结果快照。 */
export interface FileContentSearchResult {
  readonly items: readonly FileSearchMatchItem[];
  readonly total: number;
  readonly savedTo: string | null;
  readonly rawOutput: string;
}

/**
 * 查询远程主机防火墙状态与开放规则。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostFirewallStatus(handle: string): Promise<FirewallStatus> {
  if (!isDesktopRuntime()) {
    return { backend: "none", active: false, summary: "", ports: [], services: [], rules: [], rawOutput: "" };
  }
  return invoke<FirewallStatus>("host_firewall_status", { handle });
}

/**
 * 读取远程主机 IP 黑名单列表。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostBlacklistList(handle: string): Promise<BlacklistSnapshot> {
  if (!isDesktopRuntime()) {
    return { backend: "none", entries: [] };
  }
  return invoke<BlacklistSnapshot>("host_blacklist_list", { handle });
}

/**
 * 在远程主机防火墙中封禁指定 IP。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostBlacklistBan(handle: string, ip: string): Promise<BlacklistSnapshot> {
  if (!isDesktopRuntime()) {
    return { backend: "none", entries: [] };
  }
  return invoke<BlacklistSnapshot>("host_blacklist_ban", { handle, ip });
}

/**
 * 批量封禁多个 IP 到远程主机防火墙黑名单。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostBlacklistBanBatch(handle: string, ips: readonly string[]): Promise<BlacklistSnapshot> {
  if (!isDesktopRuntime()) {
    return { backend: "none", entries: [] };
  }
  return invoke<BlacklistSnapshot>("host_blacklist_ban_batch", { handle, ips: [...ips] });
}

/**
 * 开启或关闭远程主机防火墙服务。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostFirewallToggle(handle: string, enable: boolean): Promise<FirewallStatus> {
  if (!isDesktopRuntime()) {
    return { backend: "none", active: false, summary: "", ports: [], services: [], rules: [], rawOutput: "" };
  }
  return invoke<FirewallStatus>("host_firewall_toggle", { handle, enable });
}

/**
 * 重载远程主机防火墙配置。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostFirewallReload(handle: string): Promise<FirewallStatus> {
  if (!isDesktopRuntime()) {
    return { backend: "none", active: false, summary: "", ports: [], services: [], rules: [], rawOutput: "" };
  }
  return invoke<FirewallStatus>("host_firewall_reload", { handle });
}

/**
 * 在远程主机防火墙中放行指定端口或端口段。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostFirewallOpenPort(
  handle: string,
  port: string,
  protocol: "tcp" | "udp",
): Promise<FirewallStatus> {
  if (!isDesktopRuntime()) {
    return { backend: "none", active: false, summary: "", ports: [], services: [], rules: [], rawOutput: "" };
  }
  return invoke<FirewallStatus>("host_firewall_open_port", { handle, port, protocol });
}

/**
 * 在远程主机防火墙中关闭/移除指定端口或端口段。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostFirewallClosePort(
  handle: string,
  port: string,
  protocol: "tcp" | "udp",
): Promise<FirewallStatus> {
  if (!isDesktopRuntime()) {
    return { backend: "none", active: false, summary: "", ports: [], services: [], rules: [], rawOutput: "" };
  }
  return invoke<FirewallStatus>("host_firewall_close_port", { handle, port, protocol });
}

/**
 * 从远程主机防火墙中解封指定 IP。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostBlacklistUnban(handle: string, ip: string): Promise<BlacklistSnapshot> {
  if (!isDesktopRuntime()) {
    return { backend: "none", entries: [] };
  }
  return invoke<BlacklistSnapshot>("host_blacklist_unban", { handle, ip });
}

/**
 * 获取远程主机当前在线登录用户列表。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostOnlineUsers(handle: string): Promise<OnlineUserRow[]> {
  if (!isDesktopRuntime()) {
    return [];
  }
  return invoke<OnlineUserRow[]>("host_online_users", { handle });
}

/**
 * 强制踢下线指定在线登录用户。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostKickUser(handle: string, tty: string, pid: number | null): Promise<void> {
  if (!isDesktopRuntime()) {
    return;
  }
  await invoke<void>("host_kick_user", { handle, tty, pid });
}

/**
 * 读取远程主机用户登录历史记录（成功与失败）。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostLoginHistory(handle: string, limit = 80): Promise<LoginHistorySnapshot> {
  if (!isDesktopRuntime()) {
    return { logins: [], failures: [] };
  }
  return invoke<LoginHistorySnapshot>("host_login_history", { handle, limit });
}

/**
 * 查询远程主机指定连接 IP 关联的近期 Web 访问日志（站点 / 请求路径 / 状态码 / User-Agent）。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostConnectionWebLogs(
  handle: string,
  pid: number | null,
  ip: string,
  limit = 50,
  fullFile = false,
  selectedFiles?: readonly string[],
): Promise<ConnectionWebLogsSnapshot> {
  if (!isDesktopRuntime()) {
    return { ip, pid, scannedFiles: [], entries: [] };
  }
  return invoke<ConnectionWebLogsSnapshot>("host_connection_web_logs", {
    handle,
    pid,
    ip,
    limit,
    fullFile,
    selectedFiles: selectedFiles && selectedFiles.length > 0 ? [...selectedFiles] : null,
  });
}

/**
 * 终止远程主机上的指定进程（force=true 时使用 kill -9）。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostKillProcess(handle: string, pid: number, force = false): Promise<void> {
  if (!isDesktopRuntime()) return;
  await invoke<void>("host_kill_process", { handle, pid, force });
}

/**
 * 扫描远程主机常见 Web 日志目录，返回可读日志文件路径列表。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostWebLogList(handle: string): Promise<string[]> {
  if (!isDesktopRuntime()) return [];
  return invoke<string[]>("host_web_log_list", { handle });
}

/**
 * 实时读取网站日志末尾 N 行，支持包含/排除过滤与正则选项。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostWebLogTail(
  handle: string,
  file: string,
  options: {
    lines?: number;
    includePattern?: string;
    excludePattern?: string;
    isRegex?: boolean;
    excludeRegex?: boolean;
    caseSensitive?: boolean;
  } = {},
): Promise<WebLogLinesSnapshot> {
  if (!isDesktopRuntime()) return { file, lines: [], total: 0 };
  return invoke<WebLogLinesSnapshot>("host_web_log_tail", {
    handle,
    file,
    lines: options.lines ?? 200,
    includePattern: options.includePattern || null,
    excludePattern: options.excludePattern || null,
    isRegex: options.isRegex ?? false,
    excludeRegex: options.excludeRegex ?? options.isRegex ?? false,
    caseSensitive: options.caseSensitive ?? false,
  });
}

/**
 * 历史网站日志全文件搜索（支持关键词/正则与上下文行数）。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostWebLogSearch(
  handle: string,
  file: string,
  pattern: string,
  options: {
    isRegex?: boolean;
    caseSensitive?: boolean;
    beforeLines?: number;
    afterLines?: number;
    limit?: number;
  } = {},
): Promise<WebLogLinesSnapshot> {
  if (!isDesktopRuntime()) return { file, lines: [], total: 0 };
  return invoke<WebLogLinesSnapshot>("host_web_log_search", {
    handle,
    file,
    pattern,
    isRegex: options.isRegex ?? true,
    caseSensitive: options.caseSensitive ?? false,
    beforeLines: options.beforeLines ?? 0,
    afterLines: options.afterLines ?? 0,
    limit: options.limit ?? 300,
  });
}

/**
 * 远程目录与文件内容高级搜索（支持后缀/时间段/正则/上下文/自动导出）。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostFileContentSearch(
  handle: string,
  request: FileContentSearchRequest,
): Promise<FileContentSearchResult> {
  if (!isDesktopRuntime()) return { items: [], total: 0, savedTo: null, rawOutput: "" };
  return invoke<FileContentSearchResult>("host_file_content_search", { handle, request });
}

/**
 * 读取远程大文件的前 `maxBytes` 字节（默认 2MB）用于编辑器只读预览。
 * @author Silence
 * @created 2026-12-07
 */
export async function hostReadFileHead(
  handle: string,
  path: string,
  maxBytes = 2 * 1024 * 1024,
): Promise<FileHeadPreview> {
  if (!isDesktopRuntime()) return { content: "", totalBytes: 0, loadedBytes: 0 };
  return invoke<FileHeadPreview>("host_read_file_head", { handle, path, maxBytes });
}
