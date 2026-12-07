//! 远程主机安全与运维扩展模块：防火墙查看、IP 黑名单管理、在线登录用户管理（可踢下线）、用户登录历史记录。
//!
//! 独立拆分此文件以最小化对上游代码的侵入，便于后续同步原作者代码时减少合并冲突。
//! 所有远程命令均复用当前已建立的 SSH 通道执行，且对 IP、TTY、PID 等参数做严格白名单校验以杜绝命令注入。
//!
//! @author Silence
//! @created 2026-12-07

use std::collections::HashSet;
use std::net::IpAddr;
use std::time::Duration;

use serde::Serialize;
use sevenshell_error::ShellError;

use crate::Core;
use crate::monitor::groups;

/// 单次安全运维查询/操作的默认超时时间。
const SECURITY_CMD_TIMEOUT: Duration = Duration::from_secs(12);

/// 防火墙状态与规则概览。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FirewallStatus {
    /// 检测到的防火墙后端：firewalld / ufw / iptables / none
    pub backend: String,
    /// 防火墙当前是否处于运行/启用状态
    pub active: bool,
    /// 简要状态描述（如区域名称、默认策略等）
    pub summary: String,
    /// 已放行端口列表
    pub ports: Vec<String>,
    /// 已放行服务列表
    pub services: Vec<String>,
    /// 解析后的核心规则列表
    pub rules: Vec<String>,
    /// 原始命令输出，便于高级用户核对完整细节
    pub raw_output: String,
}

/// 单条 IP 黑名单记录。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BlacklistEntry {
    /// 被封禁的 IP 地址
    pub ip: String,
    /// 来源防火墙规则描述
    pub rule: String,
}

/// IP 黑名单快照。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BlacklistSnapshot {
    /// 当前使用的防火墙后端：firewalld / ufw / iptables / none
    pub backend: String,
    /// 当前已封禁的 IP 列表
    pub entries: Vec<BlacklistEntry>,
}

/// 当前在线登录用户记录。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct OnlineUserRow {
    /// 登录用户名
    pub user: String,
    /// 终端设备（如 pts/0、tty1）
    pub tty: String,
    /// 登录时间文本
    pub login_time: String,
    /// 空闲时长
    pub idle: String,
    /// 会话主进程 PID（若 `who -u` 返回）
    pub pid: Option<u32>,
    /// 来源 IP 或主机名
    pub from_ip: String,
}

/// 单条用户登录历史记录。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LoginHistoryRow {
    /// 用户名
    pub user: String,
    /// 终端设备（如 pts/0、ssh:notty）
    pub tty: String,
    /// 来源 IP
    pub ip: String,
    /// 登录时间与持续时长文本
    pub time_info: String,
    /// 记录类型：success / failed
    pub kind: String,
}

/// 登录历史快照（同时包含成功登录记录与失败登录记录）。
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LoginHistorySnapshot {
    /// 成功登录历史（`last`）
    pub logins: Vec<LoginHistoryRow>,
    /// 失败登录历史（`lastb`，无权限时可能为空）
    pub failures: Vec<LoginHistoryRow>,
}

impl Core {
    /// 查询远程主机防火墙状态与开放规则（自动适配 firewalld / ufw / iptables）。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_firewall_status(&self, handle: &str) -> Result<FirewallStatus, ShellError> {
        let session = self.registry.session_of(handle).await?;
        let command = "\
if command -v firewall-cmd >/dev/null 2>&1; then
  echo '@@backend'
  echo 'firewalld'
  echo '@@state'
  firewall-cmd --state 2>&1 || true
  echo '@@detail'
  firewall-cmd --list-all 2>&1 || true
elif command -v ufw >/dev/null 2>&1; then
  echo '@@backend'
  echo 'ufw'
  echo '@@detail'
  ufw status numbered 2>&1 || ufw status verbose 2>&1 || true
elif command -v iptables >/dev/null 2>&1; then
  echo '@@backend'
  echo 'iptables'
  echo '@@detail'
  iptables -L INPUT -n --line-numbers 2>&1 || true
  echo '@@raw_s'
  iptables -S INPUT 2>/dev/null || true
else
  echo '@@backend'
  echo 'none'
fi
";
        let outcome = session.exec(command, SECURITY_CMD_TIMEOUT).await?;
        Ok(parse_firewall_status(&outcome.stdout))
    }

    /// 读取远程主机当前防火墙中已封禁的 IP 黑名单列表。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_blacklist_list(&self, handle: &str) -> Result<BlacklistSnapshot, ShellError> {
        let session = self.registry.session_of(handle).await?;
        let command = "\
if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  echo '@@backend'
  echo 'firewalld'
  echo '@@rules'
  firewall-cmd --list-rich-rules 2>/dev/null || true
elif command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -qi 'Status: active'; then
  echo '@@backend'
  echo 'ufw'
  echo '@@rules'
  ufw status 2>/dev/null || true
elif command -v iptables >/dev/null 2>&1; then
  echo '@@backend'
  echo 'iptables'
  echo '@@rules'
  iptables -S INPUT 2>/dev/null || true
  ip6tables -S INPUT 2>/dev/null || true
else
  echo '@@backend'
  echo 'none'
fi
";
        let outcome = session.exec(command, SECURITY_CMD_TIMEOUT).await?;
        Ok(parse_blacklist_snapshot(&outcome.stdout))
    }

    /// 在远程主机防火墙中封禁指定 IP，并返回最新黑名单快照。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_blacklist_ban(&self, handle: &str, ip: &str) -> Result<BlacklistSnapshot, ShellError> {
        let parsed = parse_valid_ip(ip)?;
        let ip_str = parsed.to_string();
        let family = if parsed.is_ipv6() { "ipv6" } else { "ipv4" };
        let ipt = if parsed.is_ipv6() { "ip6tables" } else { "iptables" };

        let command = format!(
            "\
if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  rule=\"rule family='{family}' source address='{ip_str}' drop\"
  firewall-cmd --permanent --add-rich-rule=\"$rule\" >/dev/null 2>&1 || true
  firewall-cmd --add-rich-rule=\"$rule\" >/dev/null 2>&1 || firewall-cmd --reload >/dev/null 2>&1
elif command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -qi 'Status: active'; then
  ufw insert 1 deny from {ip_str} to any >/dev/null 2>&1 || ufw deny from {ip_str} to any >/dev/null 2>&1
elif command -v {ipt} >/dev/null 2>&1; then
  {ipt} -C INPUT -s {ip_str} -j DROP 2>/dev/null || {ipt} -I INPUT -s {ip_str} -j DROP
else
  echo 'NO_FIREWALL' >&2
  exit 1
fi
"
        );
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(&command, SECURITY_CMD_TIMEOUT).await?;
        if outcome.exit_code != Some(0) && !outcome.stderr.trim().is_empty() {
            return Err(ShellError::app_unsupported(outcome.stderr.trim()));
        }
        self.host_blacklist_list(handle).await
    }

    /// 从远程主机防火墙中解封指定 IP，并返回最新黑名单快照。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_blacklist_unban(&self, handle: &str, ip: &str) -> Result<BlacklistSnapshot, ShellError> {
        let parsed = parse_valid_ip(ip)?;
        let ip_str = parsed.to_string();
        let family = if parsed.is_ipv6() { "ipv6" } else { "ipv4" };
        let ipt = if parsed.is_ipv6() { "ip6tables" } else { "iptables" };

        let command = format!(
            "\
if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  for act in drop reject; do
    rule=\"rule family='{family}' source address='{ip_str}' $act\"
    firewall-cmd --permanent --remove-rich-rule=\"$rule\" >/dev/null 2>&1 || true
    firewall-cmd --remove-rich-rule=\"$rule\" >/dev/null 2>&1 || true
  done
  firewall-cmd --reload >/dev/null 2>&1 || true
elif command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -qi 'Status: active'; then
  ufw delete deny from {ip_str} to any >/dev/null 2>&1 || ufw delete reject from {ip_str} to any >/dev/null 2>&1 || true
elif command -v {ipt} >/dev/null 2>&1; then
  while {ipt} -D INPUT -s {ip_str} -j DROP 2>/dev/null; do :; done
  while {ipt} -D INPUT -s {ip_str} -j REJECT 2>/dev/null; do :; done
fi
"
        );
        let session = self.registry.session_of(handle).await?;
        let _ = session.exec(&command, SECURITY_CMD_TIMEOUT).await?;
        self.host_blacklist_list(handle).await
    }

    /// 获取远程主机当前在线登录用户列表。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_online_users(&self, handle: &str) -> Result<Vec<OnlineUserRow>, ShellError> {
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec("who -u 2>/dev/null", SECURITY_CMD_TIMEOUT).await?;
        Ok(parse_online_users(&outcome.stdout))
    }

    /// 将指定 TTY（及可选 PID）的在线登录用户踢下线。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_kick_user(&self, handle: &str, tty: &str, pid: Option<u32>) -> Result<(), ShellError> {
        let safe_tty = validate_tty(tty)?;
        let pid_part = match pid {
            Some(p) if p > 1 => format!("; kill -9 {p} 2>/dev/null || true"),
            _ => String::new(),
        };
        let command = format!("pkill -KILL -t {safe_tty} 2>/dev/null || true{pid_part}");
        let session = self.registry.session_of(handle).await?;
        let _ = session.exec(&command, SECURITY_CMD_TIMEOUT).await?;
        Ok(())
    }

    /// 批量封禁多个 IP 到远程主机防火墙黑名单（一次 SSH 往返完成，仅 reload 一次）。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_blacklist_ban_batch(
        &self,
        handle: &str,
        ips: &[String],
    ) -> Result<BlacklistSnapshot, ShellError> {
        let mut unique = Vec::new();
        let mut seen = HashSet::new();
        for raw in ips {
            if let Ok(ip) = parse_valid_ip(raw) {
                let text = ip.to_string();
                if !ip.is_loopback() && seen.insert(text.clone()) {
                    unique.push((text, ip.is_ipv6()));
                }
            }
        }
        if unique.is_empty() {
            return Err(ShellError::app_unsupported("没有可封禁的有效 IP 地址"));
        }

        let mut fw_lines = Vec::new();
        let mut ufw_lines = Vec::new();
        let mut ipt_lines = Vec::new();
        for (ip_str, is_v6) in &unique {
            let family = if *is_v6 { "ipv6" } else { "ipv4" };
            let ipt = if *is_v6 { "ip6tables" } else { "iptables" };
            fw_lines.push(format!(
                "firewall-cmd --permanent --add-rich-rule=\"rule family='{family}' source address='{ip_str}' drop\" >/dev/null 2>&1 || true"
            ));
            ufw_lines.push(format!(
                "ufw insert 1 deny from {ip_str} to any >/dev/null 2>&1 || ufw deny from {ip_str} to any >/dev/null 2>&1 || true"
            ));
            ipt_lines.push(format!(
                "{ipt} -C INPUT -s {ip_str} -j DROP 2>/dev/null || {ipt} -I INPUT -s {ip_str} -j DROP 2>/dev/null || true"
            ));
        }

        let command = format!(
            "\
if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  {}
  firewall-cmd --reload >/dev/null 2>&1 || true
elif command -v ufw >/dev/null 2>&1 && ufw status 2>/dev/null | grep -qi 'Status: active'; then
  {}
elif command -v iptables >/dev/null 2>&1; then
  {}
else
  echo 'NO_FIREWALL' >&2
  exit 1
fi
",
            fw_lines.join("\n  "),
            ufw_lines.join("\n  "),
            ipt_lines.join("\n  "),
        );

        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(&command, Duration::from_secs(25)).await?;
        if outcome.exit_code != Some(0) && !outcome.stderr.trim().is_empty() {
            return Err(ShellError::app_unsupported(outcome.stderr.trim()));
        }
        self.host_blacklist_list(handle).await
    }

    /// 开启或关闭远程主机防火墙服务，并返回最新防火墙状态。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_firewall_toggle(&self, handle: &str, enable: bool) -> Result<FirewallStatus, ShellError> {
        let command = if enable {
            "\
if command -v firewall-cmd >/dev/null 2>&1; then
  systemctl enable --now firewalld 2>&1 || service firewalld start 2>&1
elif command -v ufw >/dev/null 2>&1; then
  ufw --force enable 2>&1
else
  echo '当前防火墙后端不支持一键启停' >&2
  exit 1
fi
"
        } else {
            "\
if command -v firewall-cmd >/dev/null 2>&1; then
  systemctl stop firewalld 2>&1 || service firewalld stop 2>&1
elif command -v ufw >/dev/null 2>&1; then
  ufw --force disable 2>&1
else
  echo '当前防火墙后端不支持一键启停' >&2
  exit 1
fi
"
        };
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(command, SECURITY_CMD_TIMEOUT).await?;
        if outcome.exit_code != Some(0) && !outcome.stderr.trim().is_empty() {
            return Err(ShellError::app_unsupported(outcome.stderr.trim()));
        }
        self.host_firewall_status(handle).await
    }

    /// 重载远程主机防火墙配置，并返回最新防火墙状态。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_firewall_reload(&self, handle: &str) -> Result<FirewallStatus, ShellError> {
        let command = "\
if command -v firewall-cmd >/dev/null 2>&1; then
  firewall-cmd --reload 2>&1
elif command -v ufw >/dev/null 2>&1; then
  ufw reload 2>&1
else
  echo '当前防火墙后端无需重载'
fi
";
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(command, SECURITY_CMD_TIMEOUT).await?;
        if outcome.exit_code != Some(0) && !outcome.stderr.trim().is_empty() {
            return Err(ShellError::app_unsupported(outcome.stderr.trim()));
        }
        self.host_firewall_status(handle).await
    }

    /// 在远程主机防火墙中放行指定端口或端口段（tcp/udp），并返回最新防火墙状态。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_firewall_open_port(
        &self,
        handle: &str,
        port: &str,
        protocol: &str,
    ) -> Result<FirewallStatus, ShellError> {
        let safe_port = validate_port_spec(port)?;
        let safe_proto = validate_protocol(protocol)?;
        let ipt_port = safe_port.replace('-', ":");
        let command = format!(
            "\
if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  firewall-cmd --permanent --add-port={safe_port}/{safe_proto} 2>&1 && firewall-cmd --reload 2>&1
elif command -v ufw >/dev/null 2>&1; then
  ufw allow {ipt_port}/{safe_proto} 2>&1
elif command -v iptables >/dev/null 2>&1; then
  iptables -C INPUT -p {safe_proto} --dport {ipt_port} -j ACCEPT 2>/dev/null || iptables -I INPUT -p {safe_proto} --dport {ipt_port} -j ACCEPT 2>&1
else
  echo '未检测到可用防火墙' >&2
  exit 1
fi
"
        );
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(&command, SECURITY_CMD_TIMEOUT).await?;
        if outcome.exit_code != Some(0) && !outcome.stderr.trim().is_empty() {
            return Err(ShellError::app_unsupported(outcome.stderr.trim()));
        }
        self.host_firewall_status(handle).await
    }

    /// 在远程主机防火墙中关闭/移除指定端口或端口段（tcp/udp），并返回最新防火墙状态。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_firewall_close_port(
        &self,
        handle: &str,
        port: &str,
        protocol: &str,
    ) -> Result<FirewallStatus, ShellError> {
        let safe_port = validate_port_spec(port)?;
        let safe_proto = validate_protocol(protocol)?;
        let ipt_port = safe_port.replace('-', ":");
        let command = format!(
            "\
if command -v firewall-cmd >/dev/null 2>&1 && firewall-cmd --state >/dev/null 2>&1; then
  firewall-cmd --permanent --remove-port={safe_port}/{safe_proto} 2>&1 && firewall-cmd --reload 2>&1
elif command -v ufw >/dev/null 2>&1; then
  ufw delete allow {ipt_port}/{safe_proto} 2>&1
elif command -v iptables >/dev/null 2>&1; then
  while iptables -D INPUT -p {safe_proto} --dport {ipt_port} -j ACCEPT 2>/dev/null; do :; done
else
  echo '未检测到可用防火墙' >&2
  exit 1
fi
"
        );
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(&command, SECURITY_CMD_TIMEOUT).await?;
        if outcome.exit_code != Some(0) && !outcome.stderr.trim().is_empty() {
            return Err(ShellError::app_unsupported(outcome.stderr.trim()));
        }
        self.host_firewall_status(handle).await
    }

    /// 获取远程主机用户登录历史记录（包含成功登录与失败登录，优先 ISO 完整时间戳并统一格式化为 `YYYY-MM-DD HH:MM:SS`）。
    /// @author Silence
    /// @created 2026-12-07
    pub async fn host_login_history(&self, handle: &str, limit: usize) -> Result<LoginHistorySnapshot, ShellError> {
        let count = limit.clamp(10, 200);
        let command = format!(
            "\
echo '@@last'
last --time-format iso -n {count} -i 2>/dev/null || last -F -n {count} -i 2>/dev/null || last -n {count} -i 2>/dev/null || true
echo '@@lastb'
lastb --time-format iso -n {count} -i 2>/dev/null || lastb -F -n {count} -i 2>/dev/null || lastb -n {count} -i 2>/dev/null || true
"
        );
        let session = self.registry.session_of(handle).await?;
        let outcome = session.exec(&command, SECURITY_CMD_TIMEOUT).await?;
        Ok(parse_login_history(&outcome.stdout))
    }
}

/// 严格校验并规范化 IP 地址字符串，防止命令注入。
/// @author Silence
/// @created 2026-12-07
fn parse_valid_ip(raw: &str) -> Result<IpAddr, ShellError> {
    let cleaned = raw.trim().trim_start_matches('[').trim_end_matches(']');
    cleaned
        .parse::<IpAddr>()
        .map_err(|_| ShellError::app_unsupported(&format!("无效的 IP 地址: {raw}")))
}

/// 严格校验 TTY 设备名（仅允许字母、数字、`/`、`_`、`-`），防止命令注入。
/// @author Silence
/// @created 2026-12-07
fn validate_tty(raw: &str) -> Result<&str, ShellError> {
    let trimmed = raw.trim();
    if trimmed.is_empty()
        || trimmed.len() > 32
        || !trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '/' || ch == '_' || ch == '-')
    {
        return Err(ShellError::app_unsupported(&format!("无效的终端标识: {raw}")));
    }
    Ok(trimmed)
}

/// 严格校验端口或端口段（如 `80`、`8000-8010`），防止命令注入。
/// @author Silence
/// @created 2026-12-07
fn validate_port_spec(raw: &str) -> Result<String, ShellError> {
    let trimmed = raw.trim().replace(':', "-");
    let parts: Vec<&str> = trimmed.split('-').collect();
    if parts.is_empty() || parts.len() > 2 {
        return Err(ShellError::app_unsupported(&format!("无效的端口格式: {raw}")));
    }
    let mut nums = Vec::with_capacity(parts.len());
    for part in parts {
        let port: u16 = part
            .parse()
            .map_err(|_| ShellError::app_unsupported(&format!("无效的端口号: {raw}")))?;
        if port == 0 {
            return Err(ShellError::app_unsupported("端口号必须大于 0"));
        }
        nums.push(port);
    }
    if nums.len() == 2 && nums[0] > nums[1] {
        return Err(ShellError::app_unsupported(&format!("端口范围起始值不能大于结束值: {raw}")));
    }
    Ok(if nums.len() == 2 {
        format!("{}-{}", nums[0], nums[1])
    } else {
        nums[0].to_string()
    })
}

/// 严格校验传输层协议（仅允许 `tcp` 或 `udp`）。
/// @author Silence
/// @created 2026-12-07
fn validate_protocol(raw: &str) -> Result<&'static str, ShellError> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "tcp" => Ok("tcp"),
        "udp" => Ok("udp"),
        _ => Err(ShellError::app_unsupported(&format!("仅支持 tcp 或 udp 协议: {raw}"))),
    }
}

/// 解析防火墙检测命令的输出，统一生成结构化 `FirewallStatus`。
/// @author Silence
/// @created 2026-12-07
fn parse_firewall_status(stdout: &str) -> FirewallStatus {
    let map = groups(stdout);
    let backend = map
        .get("backend")
        .and_then(|lines| lines.first())
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| "none".to_owned());
    let detail_lines: Vec<&str> = map.get("detail").cloned().unwrap_or_default();
    let raw_output = detail_lines.join("\n");

    match backend.as_str() {
        "firewalld" => {
            let state_text = map
                .get("state")
                .and_then(|lines| lines.first())
                .map(|s| s.trim())
                .unwrap_or_default();
            let active = state_text.eq_ignore_ascii_case("running");
            let mut zone = String::new();
            let mut ports = Vec::new();
            let mut services = Vec::new();
            let mut rules = Vec::new();

            for line in &detail_lines {
                let trimmed = line.trim();
                if zone.is_empty() && trimmed.contains("(active)") {
                    zone = trimmed.to_owned();
                } else if let Some(rest) = trimmed.strip_prefix("ports:") {
                    ports.extend(rest.split_whitespace().map(str::to_owned));
                } else if let Some(rest) = trimmed.strip_prefix("services:") {
                    services.extend(rest.split_whitespace().map(str::to_owned));
                } else if trimmed.starts_with("rule ") {
                    rules.push(trimmed.to_owned());
                }
            }

            let summary = if active {
                if zone.is_empty() {
                    "running".to_owned()
                } else {
                    format!("running · {zone}")
                }
            } else if state_text.is_empty() {
                "not running".to_owned()
            } else {
                state_text.to_owned()
            };

            FirewallStatus {
                backend,
                active,
                summary,
                ports,
                services,
                rules,
                raw_output,
            }
        }
        "ufw" => {
            let status_line = detail_lines
                .iter()
                .find(|line| line.to_ascii_lowercase().starts_with("status:"))
                .copied()
                .unwrap_or_default();
            let active = status_line.to_ascii_lowercase().contains("active")
                && !status_line.to_ascii_lowercase().contains("inactive");
            let mut ports = Vec::new();
            let mut rules = Vec::new();

            for line in &detail_lines {
                let trimmed = line.trim();
                if trimmed.starts_with('[') || trimmed.contains("ALLOW") || trimmed.contains("DENY") {
                    rules.push(trimmed.to_owned());
                    if trimmed.contains("ALLOW")
                        && let Some(port_token) = trimmed
                            .split_whitespace()
                            .find(|tok| tok.contains("/tcp") || tok.contains("/udp") || tok.chars().all(|c| c.is_ascii_digit()))
                    {
                        ports.push(port_token.to_owned());
                    }
                }
            }

            FirewallStatus {
                backend,
                active,
                summary: if status_line.is_empty() {
                    if active { "active".to_owned() } else { "inactive".to_owned() }
                } else {
                    status_line.trim().to_owned()
                },
                ports,
                services: Vec::new(),
                rules,
                raw_output,
            }
        }
        "iptables" => {
            let s_lines: Vec<&str> = map.get("raw_s").cloned().unwrap_or_default();
            let rules: Vec<String> = detail_lines
                .iter()
                .map(|l| l.trim())
                .filter(|l| !l.is_empty() && !l.starts_with("Chain ") && !l.starts_with("num "))
                .map(str::to_owned)
                .collect();
            let mut ports = Vec::new();
            for line in &s_lines {
                if line.contains("-j ACCEPT")
                    && let Some((_, tail)) = line.split_once("--dport ")
                    && let Some(port) = tail.split_whitespace().next()
                {
                    ports.push(port.to_owned());
                }
            }
            let summary = detail_lines
                .first()
                .map(|l| l.trim().to_owned())
                .unwrap_or_else(|| "iptables".to_owned());

            FirewallStatus {
                backend,
                active: !rules.is_empty(),
                summary,
                ports,
                services: Vec::new(),
                rules,
                raw_output,
            }
        }
        _ => FirewallStatus {
            backend: "none".to_owned(),
            active: false,
            summary: "未检测到 firewalld / ufw / iptables".to_owned(),
            ports: Vec::new(),
            services: Vec::new(),
            rules: Vec::new(),
            raw_output,
        },
    }
}

/// 解析各防火墙后端的黑名单规则并提取去重后的封禁 IP 列表。
/// @author Silence
/// @created 2026-12-07
fn parse_blacklist_snapshot(stdout: &str) -> BlacklistSnapshot {
    let map = groups(stdout);
    let backend = map
        .get("backend")
        .and_then(|lines| lines.first())
        .map(|s| s.trim().to_owned())
        .unwrap_or_else(|| "none".to_owned());
    let rule_lines: Vec<&str> = map.get("rules").cloned().unwrap_or_default();

    let mut seen = HashSet::new();
    let mut entries = Vec::new();

    for line in rule_lines {
        let trimmed = line.trim();
        let ip = match backend.as_str() {
            "firewalld" => extract_firewalld_blocked_ip(trimmed),
            "ufw" => extract_ufw_blocked_ip(trimmed),
            "iptables" => extract_iptables_blocked_ip(trimmed),
            _ => None,
        };
        if let Some(ip) = ip
            && seen.insert(ip.clone())
        {
            entries.push(BlacklistEntry {
                ip,
                rule: trimmed.to_owned(),
            });
        }
    }

    BlacklistSnapshot { backend, entries }
}

/// 从 `firewall-cmd --list-rich-rules` 单行中提取 drop/reject 的源 IP。
/// @author Silence
/// @created 2026-12-07
fn extract_firewalld_blocked_ip(line: &str) -> Option<String> {
    if !line.contains("drop") && !line.contains("reject") {
        return None;
    }
    let (_, tail) = line.split_once("source address=\"")?;
    let (addr, _) = tail.split_once('"')?;
    let bare = addr.split('/').next().unwrap_or(addr);
    bare.parse::<IpAddr>().ok().map(|ip| ip.to_string())
}

/// 从 `ufw status` 单行中提取 DENY/REJECT 的源 IP。
/// @author Silence
/// @created 2026-12-07
fn extract_ufw_blocked_ip(line: &str) -> Option<String> {
    if !line.contains("DENY") && !line.contains("REJECT") {
        return None;
    }
    for token in line.split_whitespace().rev() {
        let bare = token.split('/').next().unwrap_or(token);
        if let Ok(ip) = bare.parse::<IpAddr>() {
            return Some(ip.to_string());
        }
    }
    None
}

/// 从 `iptables -S INPUT` 单行中提取 DROP/REJECT 的源 IP。
/// @author Silence
/// @created 2026-12-07
fn extract_iptables_blocked_ip(line: &str) -> Option<String> {
    if !line.contains("-j DROP") && !line.contains("-j REJECT") {
        return None;
    }
    let (_, tail) = line.split_once("-s ")?;
    let token = tail.split_whitespace().next()?;
    let bare = token.split('/').next().unwrap_or(token);
    bare.parse::<IpAddr>().ok().map(|ip| ip.to_string())
}

/// 解析 `who -u` 输出为在线登录用户列表。
/// @author Silence
/// @created 2026-12-07
fn parse_online_users(stdout: &str) -> Vec<OnlineUserRow> {
    let mut rows = Vec::new();
    for line in stdout.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let fields: Vec<&str> = trimmed.split_whitespace().collect();
        if fields.len() < 4 {
            continue;
        }
        let user = fields[0].to_owned();
        let tty = fields[1].to_owned();
        // 提取括号中的来源 IP（如 `(192.168.1.5)`）
        let from_ip = trimmed
            .rsplit_once('(')
            .and_then(|(_, rest)| rest.strip_suffix(')'))
            .map(str::trim)
            .unwrap_or_default()
            .to_owned();

        // 常见 `who -u` 格式: root pts/0 2026-12-07 01:10 . 12345 (1.2.3.4)
        // 或英文日期格式: root pts/0 Dec 7 01:10 . 12345 (1.2.3.4)
        let pid_index = fields
            .iter()
            .enumerate()
            .skip(3)
            .find(|(_, tok)| tok.chars().all(|c| c.is_ascii_digit()))
            .map(|(idx, _)| idx);

        let (login_time, idle, pid) = if let Some(pidx) = pid_index {
            let idle_str = if pidx > 3 { fields[pidx - 1].to_owned() } else { String::new() };
            let time_end = pidx.saturating_sub(1).max(3);
            let time_str = fields[2..time_end].join(" ");
            let pid_val = fields[pidx].parse::<u32>().ok();
            (time_str, idle_str, pid_val)
        } else {
            (fields[2..fields.len().min(4)].join(" "), String::new(), None)
        };

        rows.push(OnlineUserRow {
            user,
            tty,
            login_time,
            idle,
            pid,
            from_ip,
        });
    }
    rows
}

/// 解析 `last` / `lastb` 输出为登录历史快照。
/// @author Silence
/// @created 2026-12-07
fn parse_login_history(stdout: &str) -> LoginHistorySnapshot {
    let map = groups(stdout);
    let logins = map
        .get("last")
        .map(|lines| parse_last_lines(lines, "success"))
        .unwrap_or_default();
    let failures = map
        .get("lastb")
        .map(|lines| parse_last_lines(lines, "failed"))
        .unwrap_or_default();

    LoginHistorySnapshot { logins, failures }
}

/// 解析 `last -i` 或 `lastb -i` 的多行输出。
/// @author Silence
/// @created 2026-12-07
fn parse_last_lines(lines: &[&str], kind: &str) -> Vec<LoginHistoryRow> {
    let mut rows = Vec::new();
    for line in lines {
        let trimmed = line.trim();
        if trimmed.is_empty()
            || trimmed.starts_with("wtmp begins")
            || trimmed.starts_with("btmp begins")
            || trimmed.starts_with("reboot ")
            || trimmed.starts_with("shutdown ")
        {
            continue;
        }
        let fields: Vec<&str> = trimmed.split_whitespace().collect();
        if fields.len() < 4 {
            continue;
        }
        let user = fields[0].to_owned();
        let tty = fields[1].to_owned();
        // `last -i` 第 3 列通常是来源 IP（如 192.168.1.5 或 0.0.0.0）
        let (ip, time_start) = if fields[2].parse::<IpAddr>().is_ok() || fields[2] == "0.0.0.0" {
            (fields[2].to_owned(), 3)
        } else {
            (String::new(), 2)
        };
        let time_info = format_last_time_info(&fields[time_start..]);
        rows.push(LoginHistoryRow {
            user,
            tty,
            ip,
            time_info,
            kind: kind.to_owned(),
        });
    }
    rows
}

/// 将 `last --time-format iso` 或 `last -F` 输出的时间片段统一规范化为 `YYYY-MM-DD HH:MM:SS` 格式。
/// @author Silence
/// @created 2026-12-07
fn format_last_time_info(tokens: &[&str]) -> String {
    if tokens.is_empty() {
        return String::new();
    }

    // 情况 1：ISO 时间戳（例如 `2026-12-07T01:10:25+08:00` 或 `2026-12-07T01:10:25+0800`）
    if let Some(start) = normalize_iso_timestamp(tokens[0]) {
        let mut out = start;
        if tokens.len() >= 3 && tokens[1] == "-" {
            if let Some(end) = normalize_iso_timestamp(tokens[2]) {
                out.push_str(" ~ ");
                out.push_str(&end);
                if tokens.len() > 3 {
                    out.push(' ');
                    out.push_str(&tokens[3..].join(" "));
                }
                return out;
            }
        }
        if tokens.len() > 1 {
            out.push(' ');
            out.push_str(&tokens[1..].join(" "));
        }
        return out;
    }

    // 情况 2：`last -F` 完整英文格式（例如 `Mon Dec 7 01:10:25 2026`）
    if tokens.len() >= 5
        && let Some(start) = parse_english_full_timestamp(&tokens[0..5])
    {
        let mut out = start;
        let rest = &tokens[5..];
        if rest.len() >= 6 && rest[0] == "-" && let Some(end) = parse_english_full_timestamp(&rest[1..6]) {
            out.push_str(" ~ ");
            out.push_str(&end);
            if rest.len() > 6 {
                out.push(' ');
                out.push_str(&rest[6..].join(" "));
            }
            return out;
        }
        if !rest.is_empty() {
            out.push(' ');
            out.push_str(&rest.join(" "));
        }
        return out;
    }

    tokens.join(" ")
}

/// 将 ISO-8601 时间字符串（如 `2026-01-01T01:00:00+08:00`）转为 `2026-01-01 01:00:00`。
/// @author Silence
/// @created 2026-12-07
fn normalize_iso_timestamp(token: &str) -> Option<String> {
    if token.len() < 19 || token.as_bytes().get(10) != Some(&b'T') {
        return None;
    }
    let date = &token[0..10];
    let time = &token[11..19];
    if date.as_bytes().get(4) == Some(&b'-')
        && date.as_bytes().get(7) == Some(&b'-')
        && time.as_bytes().get(2) == Some(&b':')
        && time.as_bytes().get(5) == Some(&b':')
    {
        return Some(format!("{date} {time}"));
    }
    None
}

/// 解析 `Mon Dec 7 01:10:25 2026` 为 `2026-12-07 01:10:25`。
/// @author Silence
/// @created 2026-12-07
fn parse_english_full_timestamp(tokens: &[&str]) -> Option<String> {
    if tokens.len() < 5 {
        return None;
    }
    let month = match tokens[1] {
        "Jan" => 1,
        "Feb" => 2,
        "Mar" => 3,
        "Apr" => 4,
        "May" => 5,
        "Jun" => 6,
        "Jul" => 7,
        "Aug" => 8,
        "Sep" => 9,
        "Oct" => 10,
        "Nov" => 11,
        "Dec" => 12,
        _ => return None,
    };
    let day: u32 = tokens[2].parse().ok()?;
    let time = tokens[3];
    let year: u32 = tokens[4].parse().ok()?;
    if time.len() != 8 || time.as_bytes().get(2) != Some(&b':') || time.as_bytes().get(5) != Some(&b':') {
        return None;
    }
    Some(format!("{year:04}-{month:02}-{day:02} {time}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_firewalld_status_and_blacklist() {
        let raw_fw = "\
@@backend
firewalld
@@state
running
@@detail
public (active)
  services: ssh dhcpv6-client
  ports: 80/tcp 443/tcp
  rich rules:
\trule family=\"ipv4\" source address=\"203.0.113.5\" drop
";
        let status = parse_firewall_status(raw_fw);
        assert_eq!(status.backend, "firewalld");
        assert!(status.active);
        assert_eq!(status.ports, vec!["80/tcp", "443/tcp"]);
        assert_eq!(status.services, vec!["ssh", "dhcpv6-client"]);
        assert_eq!(status.rules.len(), 1);

        let raw_bl = "\
@@backend
firewalld
@@rules
rule family=\"ipv4\" source address=\"203.0.113.5\" drop
rule family=\"ipv4\" source address=\"198.51.100.8/32\" reject
";
        let bl = parse_blacklist_snapshot(raw_bl);
        assert_eq!(bl.entries.len(), 2);
        assert_eq!(bl.entries[0].ip, "203.0.113.5");
        assert_eq!(bl.entries[1].ip, "198.51.100.8");
    }

    #[test]
    fn parses_online_users_and_login_history() {
        let who = "root     pts/0        2026-12-07 01:10   .         12345 (192.168.1.5)\n";
        let users = parse_online_users(who);
        assert_eq!(users.len(), 1);
        assert_eq!(users[0].user, "root");
        assert_eq!(users[0].tty, "pts/0");
        assert_eq!(users[0].pid, Some(12345));
        assert_eq!(users[0].from_ip, "192.168.1.5");

        let history_raw = "\
@@last
root     pts/0        203.0.113.10     Mon Dec  7 01:10   still logged in
wtmp begins Sun Dec  1 00:00:00 2026
@@lastb
admin    ssh:notty    198.51.100.99    Mon Dec  7 01:05 - 01:05  (00:00)
";
        let history = parse_login_history(history_raw);
        assert_eq!(history.logins.len(), 1);
        assert_eq!(history.logins[0].ip, "203.0.113.10");
        assert_eq!(history.failures.len(), 1);
        assert_eq!(history.failures[0].user, "admin");
        assert_eq!(history.failures[0].ip, "198.51.100.99");
    }

    #[test]
    fn validates_ip_and_tty_strictly() {
        assert!(parse_valid_ip("1.2.3.4").is_ok());
        assert!(parse_valid_ip("1.2.3.4; rm -rf /").is_err());
        assert!(validate_tty("pts/0").is_ok());
        assert!(validate_tty("pts/0; whoami").is_err());
        assert_eq!(validate_port_spec("8080").unwrap(), "8080");
        assert_eq!(validate_port_spec("8000:8010").unwrap(), "8000-8010");
        assert!(validate_port_spec("80; id").is_err());
        assert_eq!(validate_protocol("TCP").unwrap(), "tcp");
        assert!(validate_protocol("icmp").is_err());
    }

    #[test]
    fn formats_last_timestamps_to_standard_datetime() {
        let iso = format_last_time_info(&["2026-01-01T01:00:00+08:00", "still", "logged", "in"]);
        assert_eq!(iso, "2026-01-01 01:00:00 still logged in");

        let full = format_last_time_info(&[
            "Thu", "Jan", "1", "01:00:00", "2026", "-", "Thu", "Jan", "1", "02:30:00", "2026", "(01:30)",
        ]);
        assert_eq!(full, "2026-01-01 01:00:00 ~ 2026-01-01 02:30:00 (01:30)");
    }
}
