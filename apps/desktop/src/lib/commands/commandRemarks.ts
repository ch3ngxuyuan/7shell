/**
 * 常用命令功能备注持久化与智能自动备注模块。
 *
 * 将命令备注独立存储在 `localStorage` 中（以 `snippet.id` 为键），
 * 不改动上游 Vault `Snippet` 数据结构，避免同步原作者代码时产生冲突或 Vault 迁移问题。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { reactive } from "vue";

import type { Snippet } from "@/types/snippet";

const STORAGE_KEY = "sevenshell.custom.commandRemarks.v1";

/** 内置常用命令模式 -> 中文功能备注映射表。 */
const AUTO_REMARK_RULES: readonly { pattern: RegExp; description: string }[] = [
  { pattern: /\b(ps\s+aux|ps\s+-ef).*%mem/i, description: "按内存占用降序查看进程" },
  { pattern: /\b(ps\s+aux|ps\s+-ef).*%cpu/i, description: "按 CPU 占用降序查看进程" },
  { pattern: /\b(ps\s+aux|ps\s+-ef|pgrep)\b/i, description: "查看或筛选运行中的系统进程" },
  { pattern: /\b(top|htop)\b/i, description: "实时监控 CPU、内存与进程负载" },
  { pattern: /\b(free\b|vmstat\b)/i, description: "查看系统内存与 Swap 使用情况" },
  { pattern: /\b(df\b.*&&.*du\b|du\b.*sort)/i, description: "检查磁盘空间并排查大目录占用" },
  { pattern: /\bdf\b/i, description: "查看各挂载点磁盘容量与使用率" },
  { pattern: /\bdu\b/i, description: "统计目录或文件的磁盘占用大小" },
  { pattern: /\b(ss|netstat)\b.*(awk|uniq|sort)/i, description: "统计网络连接状态或对端 IP 连接数" },
  { pattern: /\b(ss|netstat)\b/i, description: "查看主机监听端口与网络连接状态" },
  { pattern: /\b(journalctl)\b.*-p\s*err/i, description: "查看最近的系统错误级别日志" },
  { pattern: /\b(journalctl)\b/i, description: "检索 systemd 系统服务日志" },
  { pattern: /\b(lastb)\b/i, description: "排查 SSH 失败登录记录与暴力破解来源" },
  { pattern: /\b(last)\b/i, description: "查看系统用户历史登录记录" },
  { pattern: /\b(who|w)\b/i, description: "查看当前在线登录用户与会话" },
  { pattern: /\b(firewall-cmd|ufw|iptables)\b/i, description: "查看或管理主机防火墙规则" },
  { pattern: /\b(systemctl|service)\b.*restart/i, description: "重启指定系统服务" },
  { pattern: /\b(systemctl|service)\b.*status/i, description: "查看系统服务运行状态" },
  { pattern: /\b(systemctl|service)\b/i, description: "管理系统服务启停与状态" },
  { pattern: /\b(docker\s+ps|podman\s+ps)\b/i, description: "查看正在运行的容器列表" },
  { pattern: /\b(docker\s+logs|podman\s+logs)\b/i, description: "查看容器实时日志输出" },
  { pattern: /\b(docker|podman)\b/i, description: "执行容器管理与运维操作" },
  { pattern: /\b(kubectl|k8s)\b/i, description: "查询或操作 Kubernetes 集群资源" },
  { pattern: /\b(tail\s+-f|tail\b)/i, description: "实时追踪或查看日志文件末尾内容" },
  { pattern: /\b(grep|rg|awk|sed)\b/i, description: "检索过滤文本或日志内容" },
  { pattern: /\b(find\b)/i, description: "按条件搜索目录与文件" },
  { pattern: /\b(tar|zip|unzip|gzip)\b/i, description: "打包、压缩或解压文件归档" },
  { pattern: /\b(curl|wget|ping|traceroute|dig|nslookup)\b/i, description: "测试网络连通性、DNS 或 HTTP 接口" },
  { pattern: /\b(ip\s+a|ifconfig|ip\s+r|route)\b/i, description: "查看网卡地址或系统路由表" },
  { pattern: /\b(chmod|chown)\b/i, description: "修改文件/目录权限或所有者" },
  { pattern: /\b(uptime|uname|lscpu|lsblk)\b/i, description: "查看系统负载、内核或硬件信息" },
  { pattern: /\b(crontab)\b/i, description: "查看或编辑系统定时任务" },
  { pattern: /\b(nginx|httpd|apache2)\b/i, description: "检查或重载 Web 服务配置" },
  { pattern: /\b(mysql|psql|redis-cli|mongo)\b/i, description: "连接或操作数据库服务" },
  { pattern: /\b(git)\b/i, description: "执行 Git 版本控制命令" },
];

const remarkMap = reactive<Record<string, string>>(loadStoredRemarks());

/**
 * 从 localStorage 读取已持久化的命令备注映射。
 * @author Silence
 * @created 2026-12-07
 */
function loadStoredRemarks(): Record<string, string> {
  try {
    const raw = window.localStorage.getItem(STORAGE_KEY);
    if (!raw) {
      return {};
    }
    const parsed = JSON.parse(raw) as unknown;
    if (parsed && typeof parsed === "object" && !Array.isArray(parsed)) {
      return parsed as Record<string, string>;
    }
  } catch {
    // 忽略存储不可用或解析异常
  }
  return {};
}

/**
 * 将当前备注映射持久化到 localStorage。
 * @author Silence
 * @created 2026-12-07
 */
function persistRemarks(): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, JSON.stringify(remarkMap));
  } catch {
    // 忽略存储配额等异常
  }
}

/**
 * 根据命令名称与命令内容自动推断简洁的中文功能备注。
 * @author Silence
 * @created 2026-12-07
 */
export function autoDescribeCommand(name: string, command: string): string {
  const cmd = command.trim();
  for (const rule of AUTO_REMARK_RULES) {
    if (rule.pattern.test(cmd)) {
      return rule.description;
    }
  }
  const cleanName = name.trim();
  if (cleanName) {
    return `快捷执行：${cleanName}`;
  }
  const head = cmd.split(/\s+/)[0] ?? "";
  return head ? `执行 ${head} 命令` : "";
}

/**
 * 获取常用命令备注管理组合式工具。
 * @author Silence
 * @created 2026-12-07
 */
export function useCommandRemarks() {
  /**
   * 读取单条命令的功能备注。
   * @author Silence
   * @created 2026-12-07
   */
  function remarkOf(snippet: Pick<Snippet, "id" | "name" | "command">): string {
    return remarkMap[snippet.id] ?? "";
  }

  /**
   * 手动设置或更新单条命令的功能备注（传入空字符串时移除备注）。
   * @author Silence
   * @created 2026-12-07
   */
  function setRemark(id: string, remark: string): void {
    const trimmed = remark.trim();
    if (!trimmed) {
      delete remarkMap[id];
    } else {
      remarkMap[id] = trimmed;
    }
    persistRemarks();
  }

  /**
   * 为所有尚无备注的现有命令批量自动生成功能备注，返回新增备注数量。
   * @author Silence
   * @created 2026-12-07
   */
  function autoFillMissing(snippets: readonly Snippet[]): number {
    let filled = 0;
    for (const snippet of snippets) {
      if (!remarkMap[snippet.id]?.trim()) {
        const desc = autoDescribeCommand(snippet.name, snippet.command);
        if (desc) {
          remarkMap[snippet.id] = desc;
          filled += 1;
        }
      }
    }
    if (filled > 0) {
      persistRemarks();
    }
    return filled;
  }

  return {
    remarkOf,
    setRemark,
    autoFillMissing,
  };
}
