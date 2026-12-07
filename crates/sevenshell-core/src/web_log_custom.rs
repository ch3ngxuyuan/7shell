//! 网络连接关联 Web 访问日志查询模块：自动定位 Web 进程或常见日志目录中的 access.log，
//! 按目标 IP 提取近期访问的站点、请求方法、接口路径、状态码、Referer 与 User-Agent。
//!
//! 独立文件以最小化对上游代码的侵入，便于同步上游更新时降低冲突。
//!
//! @author Silence
//! @created 2026-12-07

use std::collections::HashSet;
use std::net::IpAddr;
use std::time::Duration;

use serde::Serialize;
use sevenshell_error::ShellError;

use crate::Core;

/// 单次 Web 日志检索的默认超时时间（快速模式）。
const WEB_LOG_CMD_TIMEOUT: Duration = Duration::from_secs(12);

/// 全文件扫描模式的超时时间。
const WEB_LOG_FULL_FILE_TIMEOUT: Duration = Duration::from_secs(35);

/// 默认返回的近期请求条数上限。
const DEFAULT_WEB_LOG_LIMIT: usize = 50;

/// 允许的最大返回条数上限（支持用户自定义大条数查询）。
const MAX_WEB_LOG_LIMIT: usize = 5000;

/// 单条解析后的 Web 访问请求记录。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct WebRequestLogRow {
    /// 推断或日志中记录的站点域名 / 虚拟主机名
    pub site: String,
    /// 请求时间（统一格式化为 `YYYY-MM-DD HH:MM:SS`）
    pub time: String,
    /// HTTP 请求方法（GET / POST / PUT / DELETE 等）
    pub method: String,
    /// 请求接口路径与查询参数
    pub path: String,
    /// HTTP 状态码
    pub status: String,
    /// 响应体字节数
    pub bytes: String,
    /// Referer 来源页面
    pub referer: String,
    /// 客户端 User-Agent
    pub user_agent: String,
    /// 来源日志文件路径
    pub log_file: String,
    /// 原始日志文本行
    pub raw_line: String,
}

/// 单个连接 IP 的近期 Web 请求查询结果快照。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionWebLogsSnapshot {
    /// 实际用于检索的标准化 IP 地址（已剥离 `::ffff:` 映射前缀）
    pub ip: String,
    /// 关联的监听进程 PID（若提供）
    pub pid: Option<u32>,
    /// 实际扫描到的 Web 访问日志文件路径列表
    pub scanned_files: Vec<String>,
    /// 按时间倒序排列的近期 Web 请求列表
    pub entries: Vec<WebRequestLogRow>,
}

impl Core {
    /// 查询远程主机上指定 IP（可选关联监听进程 PID）的近期 Web 访问日志（站点、接口路径、状态码、UA 等）。
    /// 支持自定义返回条数、全文件扫描以及指定勾选的日志文件子集。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_connection_web_logs(
        &self,
        handle: &str,
        pid: Option<u32>,
        ip: &str,
        limit: Option<usize>,
        full_file: Option<bool>,
        selected_files: Option<Vec<String>>,
    ) -> Result<ConnectionWebLogsSnapshot, ShellError> {
        let normalized_ip = normalize_query_ip(ip)?;
        let capped_limit = limit.unwrap_or(DEFAULT_WEB_LOG_LIMIT).clamp(1, MAX_WEB_LOG_LIMIT);
        let pid_arg = pid.filter(|&p| p > 1).unwrap_or(0);
        let scan_full = full_file.unwrap_or(false);

        // 校验并拼接用户主动勾选的日志文件列表（若未传入或为空，则默认扫描全部自动发现的日志）。
        let mut safe_selected = Vec::new();
        if let Some(files) = selected_files {
            for f in files {
                if let Some(valid) = sanitize_log_file_path(&f) {
                    safe_selected.push(valid);
                }
            }
        }
        let selected_block = safe_selected.join("\n");
        let grep_cmd = if scan_full {
            "grep -F -- \"$IP\" \"$f\" 2>/dev/null | tail -n \"$LIMIT\""
        } else {
            "tail -n 3000 \"$f\" 2>/dev/null | grep -F -- \"$IP\" 2>/dev/null | tail -n \"$LIMIT\""
        };

        // 在远程主机上先从 /proc/<pid>/fd 收集进程打开的日志文件，再补充常见 Web 目录中最近修改的日志，
        // 始终输出完整的自动发现文件列表供前端多选；实际检索时若传入 selected_files 则仅检索勾选的文件。
        let command = format!(
            "\
IP='{normalized_ip}'
PID='{pid_arg}'
LIMIT='{capped_limit}'
FILES=''
SELECTED='{selected_block}'

add_file() {{
  f=\"$1\"
  [ -f \"$f\" ] && [ -r \"$f\" ] && [ -s \"$f\" ] || return 0
  case \"$f\" in
    *error*|*.gz|*.bz2|*.xz|*.zip|*.tar|*\\(deleted\\)*) return 0 ;;
  esac
  case \"
$FILES
\" in
    *\"
$f
\"*) return 0 ;;
  esac
  if [ -z \"$FILES\" ]; then
    FILES=\"$f\"
  else
    FILES=\"$FILES
$f\"
  fi
}}

if [ \"$PID\" -gt 1 ] 2>/dev/null && [ -d \"/proc/$PID/fd\" ]; then
  for fd in /proc/\"$PID\"/fd/*; do
    target=$(readlink \"$fd\" 2>/dev/null) || continue
    case \"$target\" in
      *.log|*access*) add_file \"$target\" ;;
    esac
  done
fi

for dir in /www/wwwlogs /var/log/nginx /var/log/httpd /var/log/apache2 /var/log/caddy /usr/local/openresty/nginx/logs; do
  [ -d \"$dir\" ] || continue
  for f in $(ls -1t \"$dir\"/*.log 2>/dev/null | head -n 20); do
    add_file \"$f\"
  done
done

for f in $(ls -1t /opt/1panel/apps/openresty/openresty/www/sites/*/log/access.log 2>/dev/null | head -n 15); do
  add_file \"$f\"
done

echo '===FILES==='
printf '%s\n' \"$FILES\" | head -n 30
echo '===LOGS==='

TARGETS=\"$FILES\"
if [ -n \"$SELECTED\" ]; then
  TARGETS=\"$SELECTED\"
fi

count=0
OLD_IFS=\"$IFS\"
IFS='
'
for f in $(printf '%s\n' \"$TARGETS\" | head -n 30); do
  [ -n \"$f\" ] && [ -f \"$f\" ] && [ -r \"$f\" ] || continue
  matches=$({grep_cmd})
  [ -n \"$matches\" ] || continue
  for line in $matches; do
    printf '%s\t%s\n' \"$f\" \"$line\"
    count=$((count + 1))
    if [ \"$count\" -ge \"$LIMIT\" ]; then
      break 2
    fi
  done
done
IFS=\"$OLD_IFS\"
"
        );

        let timeout = if scan_full {
            WEB_LOG_FULL_FILE_TIMEOUT
        } else {
            WEB_LOG_CMD_TIMEOUT
        };
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(&command, timeout).await?;
        Ok(parse_web_logs_output(&normalized_ip, pid, &outcome.stdout, capped_limit))
    }
}

/// 校验用户勾选的远程日志文件路径，防止单引号逃逸或命令注入。
/// @author Silence
/// @created 2026-12-07
fn sanitize_log_file_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('/') || trimmed.len() > 512 || trimmed.contains("..") {
        return None;
    }
    if trimmed
        .chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '/' | '.' | '-' | '_' | '@' | ':'))
    {
        Some(trimmed.to_string())
    } else {
        None
    }
}

/// 校验并标准化用于日志检索的 IP 地址（自动剥离 IPv4-mapped IPv6 的 `::ffff:` 前缀）。
/// @author Silence
/// @created 2026-12-07
pub fn normalize_query_ip(raw: &str) -> Result<String, ShellError> {
    let trimmed = raw.trim().trim_matches(|c| c == '[' || c == ']');
    let stripped = trimmed
        .strip_prefix("::ffff:")
        .or_else(|| trimmed.strip_prefix("::FFFF:"))
        .unwrap_or(trimmed);
    let parsed: IpAddr = stripped
        .parse()
        .map_err(|_| ShellError::app_unsupported(&format!("无效的 IP 地址: {raw}")))?;
    Ok(parsed.to_string())
}

/// 解析远程日志检索命令的标准输出，生成扫描文件列表与倒序的 Web 请求记录。
/// @author Silence
/// @created 2026-12-07
pub fn parse_web_logs_output(ip: &str, pid: Option<u32>, stdout: &str, limit: usize) -> ConnectionWebLogsSnapshot {
    let mut scanned_files = Vec::new();
    let mut seen_files = HashSet::new();
    let mut entries = Vec::new();
    let mut section = "";

    for line in stdout.lines() {
        let trimmed = line.trim_end_matches('\r');
        if trimmed == "===FILES===" {
            section = "files";
            continue;
        }
        if trimmed == "===LOGS===" {
            section = "logs";
            continue;
        }
        if trimmed.is_empty() {
            continue;
        }
        if section == "files" {
            if seen_files.insert(trimmed.to_string()) {
                scanned_files.push(trimmed.to_string());
            }
        } else if section == "logs" {
            if let Some((file_path, raw_log)) = trimmed.split_once('\t') {
                if !raw_log.trim().is_empty() {
                    entries.push(parse_access_log_line(file_path, raw_log));
                }
            }
        }
    }

    // 原始日志由 tail 正序输出，反转后使最新请求显示在最顶部。
    entries.reverse();
    if entries.len() > limit {
        entries.truncate(limit);
    }

    ConnectionWebLogsSnapshot {
        ip: ip.to_string(),
        pid,
        scanned_files,
        entries,
    }
}

/// 解析单条 Nginx / Apache Combined / 宝塔 / OpenResty / JSON 格式访问日志行。
/// @author Silence
/// @created 2026-12-07
pub fn parse_access_log_line(log_file: &str, raw_line: &str) -> WebRequestLogRow {
    let trimmed = raw_line.trim();
    let mut site = infer_site_from_path(log_file);

    // 优先兼容 JSON 格式的访问日志（如 Nginx JSON / Caddy JSON）
    if trimmed.starts_with('{') && trimmed.ends_with('}') {
        if let Some(parsed) = parse_json_access_log(&site, log_file, trimmed) {
            return parsed;
        }
    }

    // 若日志行首带有虚拟主机域名（如 `example.com 1.2.3.4 - - [...]`），优先提取该域名。
    if let Some(first_token) = trimmed.split_whitespace().next() {
        let cleaned = first_token.trim_matches('"').trim_end_matches(':');
        if cleaned.parse::<IpAddr>().is_err()
            && cleaned.contains('.')
            && !cleaned.starts_with('[')
        {
            site = cleaned.to_string();
        }
    }

    // 提取 `[07/Dec/2026:02:30:15 +0800]` 格式的时间并转为 `YYYY-MM-DD HH:MM:SS`。
    let time = extract_bracket_time(trimmed)
        .map(|raw| format_clf_time(&raw))
        .unwrap_or_default();

    // 提取所有双引号片段，并精准定位真正的 HTTP 请求行（含 METHOD + PATH + HTTP/x.x），
    // 避免日志行首存在带引号字段时错位。
    let quoted = extract_quoted_segments(trimmed);
    let mut method = String::new();
    let mut path = String::new();
    let mut req_idx: Option<usize> = None;

    for (idx, seg) in quoted.iter().enumerate() {
        let mut parts = seg.split_whitespace();
        if let (Some(m), Some(p)) = (parts.next(), parts.next()) {
            let upper = m.to_ascii_uppercase();
            let is_http_method = matches!(
                upper.as_str(),
                "GET" | "POST" | "PUT" | "DELETE" | "PATCH" | "HEAD" | "OPTIONS" | "CONNECT" | "TRACE"
            );
            if is_http_method && (p.starts_with('/') || p.starts_with("http")) {
                method = upper;
                path = p.to_string();
                req_idx = Some(idx);
                break;
            }
        }
    }
    if req_idx.is_none() {
        if let Some(first) = quoted.first() {
            let mut parts = first.split_whitespace();
            if let Some(m) = parts.next() {
                method = m.to_string();
            }
            if let Some(p) = parts.next() {
                path = p.to_string();
            }
            req_idx = Some(0);
        }
    }

    // 提取请求行双引号之后的 HTTP 状态码与字节数。
    let (status, bytes) = extract_status_and_bytes(trimmed);

    let base_idx = req_idx.unwrap_or(0);
    let referer = quoted
        .get(base_idx + 1)
        .map(|s| if s == "-" { String::new() } else { s.clone() })
        .unwrap_or_default();
    let user_agent = quoted
        .get(base_idx + 2)
        .map(|s| if s == "-" { String::new() } else { s.clone() })
        .unwrap_or_default();

    WebRequestLogRow {
        site,
        time,
        method,
        path,
        status,
        bytes,
        referer,
        user_agent,
        log_file: log_file.to_string(),
        raw_line: trimmed.to_string(),
    }
}

/// 轻量解析 JSON 格式访问日志（无需引入额外解析逻辑，提取常见字段）。
/// @author Silence
/// @created 2026-12-07
fn parse_json_access_log(default_site: &str, log_file: &str, raw: &str) -> Option<WebRequestLogRow> {
    let pick = |keys: &[&str]| -> String {
        for key in keys {
            let needle = format!("\"{key}\"");
            if let Some(pos) = raw.find(&needle) {
                let after = raw[pos + needle.len()..].trim_start();
                if let Some(rest) = after.strip_prefix(':') {
                    let val_start = rest.trim_start();
                    if let Some(stripped) = val_start.strip_prefix('"') {
                        if let Some(end) = stripped.find('"') {
                            return stripped[..end].to_string();
                        }
                    } else {
                        let token: String = val_start
                            .chars()
                            .take_while(|c| !matches!(c, ',' | '}' | ' '))
                            .collect();
                        if !token.is_empty() && token != "null" {
                            return token;
                        }
                    }
                }
            }
        }
        String::new()
    };

    let mut method = pick(&["request_method", "method"]);
    let mut path = pick(&["request_uri", "uri", "path"]);
    if method.is_empty() || path.is_empty() {
        let req = pick(&["request"]);
        let mut parts = req.split_whitespace();
        if method.is_empty() {
            if let Some(m) = parts.next() {
                method = m.to_string();
            }
        } else {
            let _ = parts.next();
        }
        if path.is_empty() {
            if let Some(p) = parts.next() {
                path = p.to_string();
            }
        }
    }
    let status = pick(&["status", "http_status"]);
    let user_agent = pick(&["http_user_agent", "user_agent", "ua"]);
    if method.is_empty() && path.is_empty() && status.is_empty() && user_agent.is_empty() {
        return None;
    }
    let host = pick(&["host", "server_name", "http_host"]);
    let time_raw = pick(&["time_iso8601", "time_local", "ts", "time"]);
    let time = if time_raw.contains('/') && time_raw.contains(':') {
        format_clf_time(&time_raw)
    } else {
        time_raw.replace('T', " ").chars().take(19).collect()
    };
    Some(WebRequestLogRow {
        site: if host.is_empty() { default_site.to_string() } else { host },
        time,
        method,
        path,
        status,
        bytes: pick(&["body_bytes_sent", "bytes_sent", "size"]),
        referer: pick(&["http_referer", "referer"]),
        user_agent,
        log_file: log_file.to_string(),
        raw_line: raw.to_string(),
    })
}

/// 根据日志文件路径推断站点名称（例如 `/www/wwwlogs/api.example.com.log` -> `api.example.com`）。
/// @author Silence
/// @created 2026-12-07
fn infer_site_from_path(log_file: &str) -> String {
    // 兼容 1Panel 路径 `/.../sites/<domain>/log/access.log`
    let segments: Vec<&str> = log_file.split('/').filter(|s| !s.is_empty()).collect();
    if segments.len() >= 3 && segments[segments.len() - 2] == "log" {
        let parent = segments[segments.len() - 3];
        if parent.contains('.') {
            return parent.to_string();
        }
    }

    let file_name = segments.last().copied().unwrap_or(log_file);
    let stripped = file_name
        .strip_suffix(".access.log")
        .or_else(|| file_name.strip_suffix("-access.log"))
        .or_else(|| file_name.strip_suffix("_access.log"))
        .or_else(|| file_name.strip_suffix(".log"))
        .unwrap_or(file_name);
    if stripped.is_empty() || stripped == "access" {
        file_name.to_string()
    } else {
        stripped.to_string()
    }
}

/// 提取日志中首个 `[...]` 时间戳内容。
/// @author Silence
/// @created 2026-12-07
fn extract_bracket_time(line: &str) -> Option<String> {
    let start = line.find('[')?;
    let rest = &line[start + 1..];
    let end = rest.find(']')?;
    Some(rest[..end].trim().to_string())
}

/// 将 Common Log Format 时间（如 `07/Dec/2026:02:30:15 +0800`）转换为 `2026-12-07 02:30:15`。
/// @author Silence
/// @created 2026-12-07
fn format_clf_time(raw: &str) -> String {
    let main = raw.split_whitespace().next().unwrap_or(raw);
    let Some((date_part, time_part)) = main.split_once(':') else {
        return raw.to_string();
    };
    let mut parts = date_part.split('/');
    let (Some(day), Some(mon), Some(year)) = (parts.next(), parts.next(), parts.next()) else {
        return raw.to_string();
    };
    let month_num = match mon {
        "Jan" => "01",
        "Feb" => "02",
        "Mar" => "03",
        "Apr" => "04",
        "May" => "05",
        "Jun" => "06",
        "Jul" => "07",
        "Aug" => "08",
        "Sep" => "09",
        "Oct" => "10",
        "Nov" => "11",
        "Dec" => "12",
        _ => return raw.to_string(),
    };
    let day_padded = if day.len() == 1 {
        format!("0{day}")
    } else {
        day.to_string()
    };
    format!("{year}-{month_num}-{day_padded} {time_part}")
}

/// 提取日志行中的所有双引号字符串片段（处理 `\"` 转义）。
/// @author Silence
/// @created 2026-12-07
fn extract_quoted_segments(line: &str) -> Vec<String> {
    let mut results = Vec::new();
    let mut in_quote = false;
    let mut escaped = false;
    let mut current = String::new();

    for ch in line.chars() {
        if escaped {
            current.push(ch);
            escaped = false;
            continue;
        }
        if ch == '\\' && in_quote {
            escaped = true;
            continue;
        }
        if ch == '"' {
            if in_quote {
                results.push(std::mem::take(&mut current));
                in_quote = false;
            } else {
                in_quote = true;
            }
        } else if in_quote {
            current.push(ch);
        }
    }
    results
}

/// 提取首个请求双引号闭合之后的 HTTP 状态码与字节数。
/// @author Silence
/// @created 2026-12-07
fn extract_status_and_bytes(line: &str) -> (String, String) {
    let Some(first_quote) = line.find('"') else {
        return (String::new(), String::new());
    };
    let after_first = &line[first_quote + 1..];
    let Some(second_quote) = after_first.find('"') else {
        return (String::new(), String::new());
    };
    let tail = after_first[second_quote + 1..].trim_start();
    let mut parts = tail.split_whitespace();
    let status = parts
        .next()
        .filter(|s| s.len() == 3 && s.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or("")
        .to_string();
    let bytes = parts
        .next()
        .filter(|s| s.chars().all(|c| c.is_ascii_digit()))
        .unwrap_or("")
        .to_string();
    (status, bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_ipv4_and_mapped_ipv6() {
        assert_eq!(normalize_query_ip("::ffff:119.130.58.103").unwrap(), "119.130.58.103");
        assert_eq!(normalize_query_ip("[2409:8a55::1]").unwrap(), "2409:8a55::1");
        assert!(normalize_query_ip("1.2.3.4; rm -rf /").is_err());
    }

    #[test]
    fn parses_nginx_combined_log_line() {
        let line = r#"119.130.58.103 - - [07/Dec/2026:02:30:15 +0800] "POST /api/v1/order?id=99 HTTP/2.0" 200 4096 "https://shop.example.com/cart" "Mozilla/5.0 (Windows NT 10.0; Win64; x64) Chrome/131.0""#;
        let row = parse_access_log_line("/www/wwwlogs/shop.example.com.log", line);
        assert_eq!(row.site, "shop.example.com");
        assert_eq!(row.time, "2026-12-07 02:30:15");
        assert_eq!(row.method, "POST");
        assert_eq!(row.path, "/api/v1/order?id=99");
        assert_eq!(row.status, "200");
        assert_eq!(row.bytes, "4096");
        assert_eq!(row.referer, "https://shop.example.com/cart");
        assert!(row.user_agent.contains("Chrome/131.0"));
    }

    #[test]
    fn parses_vhost_prefixed_log_and_1panel_site() {
        let line = r#"api.demo.cn 124.65.110.230 - - [07/Dec/2026:01:05:00 +0800] "GET /health HTTP/1.1" 200 12 "-" "curl/8.4.0""#;
        let row = parse_access_log_line("/var/log/nginx/access.log", line);
        assert_eq!(row.site, "api.demo.cn");
        assert_eq!(row.method, "GET");
        assert_eq!(row.path, "/health");
        assert_eq!(row.user_agent, "curl/8.4.0");
        assert_eq!(
            infer_site_from_path("/opt/1panel/apps/openresty/openresty/www/sites/blog.test.com/log/access.log"),
            "blog.test.com"
        );
    }
}

