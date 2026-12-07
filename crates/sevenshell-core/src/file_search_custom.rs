//! 远程主机运维增强模块：进程终止、网站日志实时/历史检索、目录与文件内容高级搜索（支持后缀/时间段/正则/前后上下文/自动导出）。
//!
//! 独立拆分此文件以最小化对上游代码的侵入，所有路径、正则与数字参数均做严格安全转义与边界校验。
//!
//! @author Silence
//! @created 2026-12-07

use std::collections::HashMap;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sevenshell_error::ShellError;

use crate::Core;

/// 常规日志读取与进程操作超时时间。
const OPS_CMD_TIMEOUT: Duration = Duration::from_secs(15);

/// 大目录文件搜索与历史日志全文件检索超时时间。
const SEARCH_CMD_TIMEOUT: Duration = Duration::from_secs(40);

/// 网站日志实时 tail / 历史搜索结果快照。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WebLogLinesSnapshot {
    /// 实际读取的日志文件路径
    pub file: String,
    /// 返回的日志文本行
    pub lines: Vec<String>,
    /// 匹配到的总行数（受 limit 截断前或当前返回条数）
    pub total: usize,
}

/// 远程文件内容搜索请求参数。
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContentSearchRequest {
    /// 搜索目标目录或单个文件路径
    pub target_path: String,
    /// 可选：逗号分隔的文件后缀过滤（如 `php,js,conf,log`）
    pub extensions: Option<String>,
    /// 可选：文件修改时间起始（如 `2026-12-01 00:00:00`）
    pub time_from: Option<String>,
    /// 可选：文件修改时间截止（如 `2026-12-07 23:59:59`）
    pub time_to: Option<String>,
    /// 可选：要搜索的关键词或正则表达式（留空时仅按条件列出符合的文件）
    pub pattern: Option<String>,
    /// 是否仅按文件名匹配（不搜索文件内容）
    pub file_name_only: Option<bool>,
    /// 是否按扩展正则表达式（`grep -E`）匹配
    pub is_regex: Option<bool>,
    /// 是否区分大小写
    pub case_sensitive: Option<bool>,
    /// 匹配位置前显示几行（0..=20）
    pub before_lines: Option<usize>,
    /// 匹配位置后显示几行（0..=20）
    pub after_lines: Option<usize>,
    /// 最大返回条数（1..=2000）
    pub max_results: Option<usize>,
    /// 可选：自动将搜索结果写入远程指定目录或文件路径
    pub output_path: Option<String>,
}

/// 单条文件内容搜索命中记录（含可选上下文行与文件元数据）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileSearchMatchItem {
    /// 命中的文件路径
    pub file: String,
    /// 命中行号（仅列文件模式时为 0）
    pub line_number: usize,
    /// 命中行及上下文文本块
    pub content: String,
    /// 文件大小（字节）
    pub size_bytes: u64,
    /// 文件权限（如 `-rw-r--r--`）
    pub permissions: String,
    /// 文件拥有者与所属组（如 `www:www`）
    pub owner: String,
    /// 修改时间（`YYYY-MM-DD HH:MM:SS`）
    pub modified_at: String,
    /// 创建时间（文件系统不支持 birth time 时回退为状态变更时间）
    pub created_at: String,
}

/// 文件内容搜索响应快照。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileContentSearchResult {
    /// 命中条目列表
    pub items: Vec<FileSearchMatchItem>,
    /// 命中总条数
    pub total: usize,
    /// 若指定了 `output_path`，返回远程实际写入的结果文件路径
    pub saved_to: Option<String>,
    /// 原始文本摘要（方便直接复制）
    pub raw_output: String,
}

impl Core {
    /// 终止远程主机上的指定进程（`force = true` 使用 `SIGKILL / -9`，否则使用 `SIGTERM`）。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_kill_process(&self, handle: &str, pid: u32, force: bool) -> Result<(), ShellError> {
        if pid <= 1 {
            return Err(ShellError::app_unsupported("禁止终止系统关键进程 (PID <= 1)"));
        }
        let signal = if force { "-9" } else { "-TERM" };
        let command = format!("kill {signal} {pid} 2>&1");
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(&command, OPS_CMD_TIMEOUT).await?;
        if outcome.exit_code != Some(0) {
            let msg = if !outcome.stderr.trim().is_empty() {
                outcome.stderr.trim().to_string()
            } else if !outcome.stdout.trim().is_empty() {
                outcome.stdout.trim().to_string()
            } else {
                format!("终止进程 {pid} 失败（可能权限不足或进程已退出）")
            };
            return Err(ShellError::app_unsupported(&msg));
        }
        Ok(())
    }

    /// 扫描远程主机常见 Web 日志目录，返回所有可读的日志文件路径列表。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_web_log_list(&self, handle: &str) -> Result<Vec<String>, ShellError> {
        let command = "\
FILES=''
add_f() {
  f=\"$1\"
  [ -f \"$f\" ] && [ -r \"$f\" ] || return 0
  case \"$f\" in *.gz|*.bz2|*.xz|*.zip|*.tar) return 0 ;; esac
  case \"\n$FILES\n\" in *\"\n$f\n\"*) return 0 ;; esac
  FILES=\"${FILES}${FILES:+\n}$f\"
}
for dir in /www/wwwlogs /var/log/nginx /var/log/httpd /var/log/apache2 /var/log/caddy /usr/local/openresty/nginx/logs; do
  [ -d \"$dir\" ] || continue
  for f in $(ls -1t \"$dir\"/*.log 2>/dev/null | head -n 40); do
    add_f \"$f\"
  done
done
for f in $(ls -1t /opt/1panel/apps/openresty/openresty/www/sites/*/log/*.log 2>/dev/null | head -n 30); do
  add_f \"$f\"
done
printf '%b\n' \"$FILES\" | sed '/^$/d' | head -n 80
";
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(command, OPS_CMD_TIMEOUT).await?;
        let mut files = Vec::new();
        for line in outcome.stdout.lines() {
            let t = line.trim();
            if t.starts_with('/') && !files.iter().any(|x| x == t) {
                files.push(t.to_string());
            }
        }
        Ok(files)
    }

    /// 实时读取网站日志末尾 N 行，支持包含过滤（关键词/正则）、排除过滤（独立支持正则排除）与大小写选项。
    /// @author Silence
    /// @created 2026-12-07
    #[allow(clippy::too_many_arguments)]
    pub async fn host_web_log_tail(
        &self,
        handle: &str,
        file: &str,
        lines: Option<usize>,
        include_pattern: Option<String>,
        exclude_pattern: Option<String>,
        is_regex: Option<bool>,
        exclude_regex: Option<bool>,
        case_sensitive: Option<bool>,
    ) -> Result<WebLogLinesSnapshot, ShellError> {
        let safe_file = validate_safe_path(file)?;
        let line_count = lines.unwrap_or(200).clamp(10, 2000);
        let inc_flag = if is_regex.unwrap_or(false) { "-E" } else { "-F" };
        let exc_flag = if exclude_regex.unwrap_or(is_regex.unwrap_or(false)) {
            "-E"
        } else {
            "-F"
        };
        let case_flag = if case_sensitive.unwrap_or(false) { "" } else { "-i" };

        // 实时模式先取末尾较大窗口（最多 4000 行）再过滤，确保过滤后仍能返回足够行数。
        let fetch_window = (line_count * 4).clamp(400, 5000);
        let mut pipeline = format!("tail -n {fetch_window} -- {} 2>/dev/null", shell_single_quote(&safe_file));

        if let Some(inc) = include_pattern.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            pipeline.push_str(&format!(" | grep {inc_flag} {case_flag} -- {}", shell_single_quote(inc)));
        }
        if let Some(exc) = exclude_pattern.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            pipeline.push_str(&format!(" | grep -v {exc_flag} {case_flag} -- {}", shell_single_quote(exc)));
        }
        pipeline.push_str(&format!(" | tail -n {line_count}"));

        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(&pipeline, OPS_CMD_TIMEOUT).await?;
        let rows: Vec<String> = outcome
            .stdout
            .lines()
            .map(|l| l.trim_end_matches('\r').to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let total = rows.len();
        Ok(WebLogLinesSnapshot {
            file: safe_file,
            lines: rows,
            total,
        })
    }

    /// 历史网站日志全文件检索：支持关键词/正则表达式、大小写与匹配上下文前后行数。
    /// @author Silence
    /// @created 2026-12-07
    #[allow(clippy::too_many_arguments)]
    pub async fn host_web_log_search(
        &self,
        handle: &str,
        file: &str,
        pattern: &str,
        is_regex: Option<bool>,
        case_sensitive: Option<bool>,
        before_lines: Option<usize>,
        after_lines: Option<usize>,
        limit: Option<usize>,
    ) -> Result<WebLogLinesSnapshot, ShellError> {
        let safe_file = validate_safe_path(file)?;
        let trimmed_pat = pattern.trim();
        if trimmed_pat.is_empty() {
            return Err(ShellError::app_unsupported("请输入搜索关键词或正则表达式"));
        }
        let regex_flag = if is_regex.unwrap_or(true) { "-E" } else { "-F" };
        let case_flag = if case_sensitive.unwrap_or(false) { "" } else { "-i" };
        let b = before_lines.unwrap_or(0).min(15);
        let a = after_lines.unwrap_or(0).min(15);
        let cap = limit.unwrap_or(300).clamp(1, 3000);

        let ctx_flags = format!(
            "{}{}",
            if b > 0 { format!(" -B {b}") } else { String::new() },
            if a > 0 { format!(" -A {a}") } else { String::new() }
        );
        let command = format!(
            "grep -n {regex_flag} {case_flag}{ctx_flags} -- {} {} 2>/dev/null | tail -n {cap}",
            shell_single_quote(trimmed_pat),
            shell_single_quote(&safe_file)
        );
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(&command, SEARCH_CMD_TIMEOUT).await?;
        let rows: Vec<String> = outcome
            .stdout
            .lines()
            .map(|l| l.trim_end_matches('\r').to_string())
            .filter(|l| !l.is_empty())
            .collect();
        let total = rows.len();
        Ok(WebLogLinesSnapshot {
            file: safe_file,
            lines: rows,
            total,
        })
    }

    /// 远程目录与文件内容高级搜索：支持目录/单文件、多后缀、时间段、正则/字面量、前后上下文行与自动导出到远程文件/目录。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_file_content_search(
        &self,
        handle: &str,
        req: FileContentSearchRequest,
    ) -> Result<FileContentSearchResult, ShellError> {
        let safe_target = validate_safe_path(&req.target_path)?;
        let max_results = req.max_results.unwrap_or(200).clamp(1, 2000);
        let before = req.before_lines.unwrap_or(0).min(20);
        let after = req.after_lines.unwrap_or(0).min(20);
        let is_regex = req.is_regex.unwrap_or(false);
        let case_sensitive = req.case_sensitive.unwrap_or(false);
        let file_name_only = req.file_name_only.unwrap_or(false);
        let pattern = req.pattern.as_deref().map(str::trim).unwrap_or("");

        // 构建 find 过滤条件（后缀 + 修改时间段）
        let mut find_preds = String::from("-type f");
        if let Some(exts_raw) = req.extensions.as_deref() {
            let exts: Vec<String> = exts_raw
                .split([',', ';', ' '])
                .map(|s| s.trim().trim_start_matches('.'))
                .filter(|s| !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'))
                .map(ToOwned::to_owned)
                .collect();
            if !exts.is_empty() {
                let expr = exts
                    .iter()
                    .map(|e| format!("-iname '*.{e}'"))
                    .collect::<Vec<_>>()
                    .join(" -o ");
                find_preds.push_str(&format!(" \\( {expr} \\)"));
            }
        }
        if let Some(tf) = req.time_from.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let safe_tf = validate_time_expr(tf)?;
            find_preds.push_str(&format!(" -newermt {}", shell_single_quote(&safe_tf)));
        }
        if let Some(tt) = req.time_to.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let safe_tt = validate_time_expr(tt)?;
            find_preds.push_str(&format!(" ! -newermt {}", shell_single_quote(&safe_tt)));
        }

        let target_q = shell_single_quote(&safe_target);
        let files_only_mode = pattern.is_empty() || file_name_only;
        let grep_block = if pattern.is_empty() {
            // 未填写关键词时，仅列出符合目录/后缀/时间段条件的文件列表
            format!("find {target_q} {find_preds} 2>/dev/null | head -n {max_results}")
        } else if file_name_only {
            // 仅按文件名匹配：支持普通模糊关键词或扩展正则，不扫描文件内容
            let regex_flag = if is_regex { "-E" } else { "-F" };
            let case_flag = if case_sensitive { "" } else { "-i" };
            let pat_q = shell_single_quote(pattern);
            format!(
                "find {target_q} {find_preds} 2>/dev/null | awk -F/ '{{print $NF \"\\t\" $0}}' | grep {regex_flag} {case_flag} -- {pat_q} 2>/dev/null | cut -f2- | head -n {max_results}"
            )
        } else {
            let regex_flag = if is_regex { "-E" } else { "-F" };
            let case_flag = if case_sensitive { "" } else { "-i" };
            let ctx_flags = format!(
                "{}{}",
                if before > 0 { format!(" -B {before}") } else { String::new() },
                if after > 0 { format!(" -A {after}") } else { String::new() }
            );
            let pat_q = shell_single_quote(pattern);
            let line_cap = (max_results * (1 + before + after).max(1)).min(12000);
            format!(
                "find {target_q} {find_preds} -print0 2>/dev/null | xargs -0 -r grep -H -n -I {regex_flag} {case_flag}{ctx_flags} -- {pat_q} 2>/dev/null | head -n {line_cap}"
            )
        };

        // 如果用户指定了远程自动输出目录或文件，同时将完整结果写入该路径
        let save_snippet = if let Some(out_raw) = req.output_path.as_deref().map(str::trim).filter(|s| !s.is_empty()) {
            let safe_out = validate_safe_path(out_raw)?;
            let out_q = shell_single_quote(&safe_out);
            format!(
                "\
OUT_TARGET={out_q}
if [ -d \"$OUT_TARGET\" ] || [ \"${{OUT_TARGET%/}}\" != \"$OUT_TARGET\" ]; then
  mkdir -p \"$OUT_TARGET\" 2>/dev/null || true
  FINAL_OUT=\"${{OUT_TARGET%/}}/search_$(date +%Y%m%d_%H%M%S).txt\"
else
  mkdir -p \"$(dirname \"$OUT_TARGET\")\" 2>/dev/null || true
  FINAL_OUT=\"$OUT_TARGET\"
fi
printf '%s\\n' \"$RESULT\" > \"$FINAL_OUT\" 2>/dev/null && echo \"===SAVED===$FINAL_OUT\"
"
            )
        } else {
            String::new()
        };

        let command = format!(
            "\
RESULT=$({grep_block})
{save_snippet}
echo '===RESULT==='
printf '%s\\n' \"$RESULT\"
echo '===META==='
printf '%s\\n' \"$RESULT\" | sed -n 's/^\\(\\/[^:\\r]*\\).*$/\\1/p' | sort -u | head -n 400 | while IFS= read -r mf; do
  [ -e \"$mf\" ] || continue
  stat -c '%n\t%s\t%A\t%U:%G\t%y\t%w\t%z' -- \"$mf\" 2>/dev/null || true
done
"
        );

        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(&command, SEARCH_CMD_TIMEOUT).await?;
        Ok(parse_file_search_output(&outcome.stdout, files_only_mode, max_results))
    }
}

/// 校验远程文件路径（必须以 `/` 开头、不含路径穿越与控制字符）。
/// @author Silence
/// @created 2026-12-07
pub fn validate_safe_path(raw: &str) -> Result<String, ShellError> {
    let trimmed = raw.trim();
    if !trimmed.starts_with('/') || trimmed.len() > 512 || trimmed.contains("..") {
        return Err(ShellError::app_unsupported(&format!("无效的远程路径: {raw}")));
    }
    if trimmed.chars().any(|c| c.is_control()) {
        return Err(ShellError::app_unsupported("路径包含非法控制字符"));
    }
    Ok(trimmed.to_string())
}

/// 校验 `find -newermt` 接受的时间字符串（仅允许数字、横杠、冒号、空格与斜杠）。
/// @author Silence
/// @created 2026-12-07
fn validate_time_expr(raw: &str) -> Result<String, ShellError> {
    let trimmed = raw.trim();
    if trimmed.len() > 32
        || !trimmed
            .chars()
            .all(|c| c.is_ascii_digit() || matches!(c, '-' | ':' | ' ' | '/' | 'T'))
    {
        return Err(ShellError::app_unsupported(&format!("无效的时间格式: {raw}")));
    }
    Ok(trimmed.to_string())
}

/// 安全单引号转义，用于 POSIX shell 参数拼接。
/// @author Silence
/// @created 2026-12-07
fn shell_single_quote(input: &str) -> String {
    format!("'{}'", input.replace('\'', "'\\''"))
}

/// 格式化 `stat` 输出的时间文本为 `YYYY-MM-DD HH:MM:SS`。
/// @author Silence
/// @created 2026-12-07
fn format_stat_time(raw: &str) -> String {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "-" || trimmed == "?" {
        return String::new();
    }
    trimmed.chars().take(19).collect()
}

/// 解析文件搜索远程输出为结构化匹配列表（含文件大小/权限/拥有者/创建修改时间）与可选导出路径。
/// @author Silence
/// @created 2026-12-07
pub fn parse_file_search_output(stdout: &str, files_only: bool, max_results: usize) -> FileContentSearchResult {
    let mut saved_to: Option<String> = None;
    let mut section = "";
    let mut body_lines = Vec::new();
    let mut meta_map: HashMap<String, (u64, String, String, String, String)> = HashMap::new();

    for line in stdout.lines() {
        let trimmed = line.trim_end_matches('\r');
        if let Some(path) = trimmed.strip_prefix("===SAVED===") {
            let p = path.trim();
            if !p.is_empty() {
                saved_to = Some(p.to_string());
            }
            continue;
        }
        if trimmed == "===RESULT===" {
            section = "result";
            continue;
        }
        if trimmed == "===META===" {
            section = "meta";
            continue;
        }
        if section == "result" {
            body_lines.push(trimmed.to_string());
        } else if section == "meta" {
            let cols: Vec<&str> = trimmed.split('\t').collect();
            if cols.len() >= 6 {
                let file_key = cols[0].trim().to_string();
                let size_bytes = cols[1].trim().parse::<u64>().unwrap_or(0);
                let perms = cols[2].trim().to_string();
                let owner = cols[3].trim().to_string();
                let mtime = format_stat_time(cols[4]);
                let birth = format_stat_time(cols[5]);
                let ctime = if !birth.is_empty() {
                    birth
                } else {
                    cols.get(6).map(|s| format_stat_time(s)).unwrap_or_default()
                };
                meta_map.insert(file_key, (size_bytes, perms, owner, mtime, ctime));
            }
        }
    }

    let raw_output = body_lines.join("\n").trim().to_string();
    let mut items = Vec::new();
    let make_item = |file: String, line_number: usize, content: String| -> FileSearchMatchItem {
        let (size_bytes, permissions, owner, modified_at, created_at) = meta_map
            .get(&file)
            .cloned()
            .unwrap_or((0, String::new(), String::new(), String::new(), String::new()));
        FileSearchMatchItem {
            file,
            line_number,
            content,
            size_bytes,
            permissions,
            owner,
            modified_at,
            created_at,
        }
    };

    if files_only {
        for line in &body_lines {
            let t = line.trim();
            if !t.is_empty() {
                items.push(make_item(t.to_string(), 0, t.to_string()));
            }
        }
    } else {
        // grep 带上下文时块之间以 `--` 分隔；不带上下文时每行一条
        let mut current_block: Vec<&str> = Vec::new();
        let flush_block = |block: &mut Vec<&str>, out: &mut Vec<FileSearchMatchItem>| {
            if block.is_empty() {
                return;
            }
            let mut file = String::new();
            let mut line_no = 0usize;
            for l in block.iter() {
                if let Some((f, rest)) = l.split_once(':') {
                    if let Some((num_s, _)) = rest.split_once(':') {
                        if let Ok(n) = num_s.parse::<usize>() {
                            file = f.to_string();
                            line_no = n;
                            break;
                        }
                    }
                }
            }
            if file.is_empty() {
                if let Some((f, _)) = block[0].split_once('-') {
                    file = f.to_string();
                }
            }
            out.push(make_item(file, line_no, block.join("\n")));
            block.clear();
        };

        let has_separator = body_lines.iter().any(|l| l == "--");
        if has_separator {
            for line in &body_lines {
                if line == "--" {
                    flush_block(&mut current_block, &mut items);
                } else if !line.is_empty() {
                    current_block.push(line.as_str());
                }
            }
            flush_block(&mut current_block, &mut items);
        } else {
            for line in &body_lines {
                if line.is_empty() {
                    continue;
                }
                let mut single = vec![line.as_str()];
                flush_block(&mut single, &mut items);
            }
        }
    }

    if items.len() > max_results {
        items.truncate(max_results);
    }
    let total = items.len();
    FileContentSearchResult {
        items,
        total,
        saved_to,
        raw_output,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validates_paths_and_times() {
        assert_eq!(validate_safe_path("/www/wwwroot/app").unwrap(), "/www/wwwroot/app");
        assert!(validate_safe_path("../etc/passwd").is_err());
        assert_eq!(validate_time_expr("2026-12-01 08:00:00").unwrap(), "2026-12-01 08:00:00");
        assert!(validate_time_expr("2026; rm -rf /").is_err());
    }

    #[test]
    fn parses_grep_output_with_saved_path() {
        let stdout = "===SAVED===/tmp/search_20261207.txt\n===RESULT===\n/etc/nginx/nginx.conf:12:    server_name example.com;\n/etc/nginx/nginx.conf:28:    listen 443 ssl;\n";
        let res = parse_file_search_output(stdout, false, 100);
        assert_eq!(res.saved_to.as_deref(), Some("/tmp/search_20261207.txt"));
        assert_eq!(res.items.len(), 2);
        assert_eq!(res.items[0].file, "/etc/nginx/nginx.conf");
        assert_eq!(res.items[0].line_number, 12);
    }
}

