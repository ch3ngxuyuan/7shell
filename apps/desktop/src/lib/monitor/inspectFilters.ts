/**
 * 进程页与网络页（监听端口及对应连接）的客户端搜索过滤逻辑。
 *
 * 独立拆分为纯函数模块，便于单元测试，也避免在上游 `ProcessTable.vue` / `NetworkReport.vue`
 * 中堆积过滤代码，降低后续同步原作者代码时的合并冲突概率。
 *
 * @author Silence
 * @created 2026-12-07
 */

import type { ProcessRow } from "@/lib/monitor/processes";
import type { ListenerRow } from "@/lib/monitor/sockets";
import type { SocketRow } from "@/types/monitor";

/** 进程列表搜索条件：支持按用户名、进程名称、命令行组合过滤。 */
export interface ProcessFilter {
  /** 用户名关键字（模糊包含，不区分大小写） */
  user: string;
  /** 进程名称关键字（模糊包含，不区分大小写） */
  name: string;
  /** 命令行关键字（模糊包含，不区分大小写） */
  command: string;
}

/** 网络监听列表搜索条件：支持按名称、端口、协议组合过滤。 */
export interface ListenerFilter {
  /** 进程名称关键字（模糊包含，不区分大小写） */
  name: string;
  /** 监听端口关键字（字符串包含匹配，例如输入 80 可匹配 80/8080） */
  port: string;
  /** 协议精确筛选（空字符串表示全部，例如 tcp / tcp6 / udp / udp6） */
  protocol: string;
}

/** 对应进程的所有连接搜索条件：支持按对端 IP、归属地、对端端口、排除本机回环、状态组合过滤。 */
export interface ConnectionFilter {
  /** 对端 IP 关键字（模糊包含，不区分大小写） */
  ip: string;
  /** 归属地或手动备注关键字（模糊包含，不区分大小写） */
  location: string;
  /** 对端端口关键字（字符串包含匹配） */
  port: string;
  /** 是否排除 127.0.0.1（同时覆盖 IPv4 映射的 ::ffff:127.0.0.1 与 IPv6 回环 ::1） */
  excludeLocalhost: boolean;
  /** 连接状态精确筛选（空字符串表示全部，例如 ESTAB / TIME-WAIT） */
  state: string;
  /** 是否过滤重复的对端 IP（同一 IP 仅保留一条展示） */
  dedupeIp?: boolean;
}

/**
 * 创建空的进程过滤条件对象。
 * @author Silence
 * @created 2026-12-07
 */
export function createProcessFilter(): ProcessFilter {
  return { user: "", name: "", command: "" };
}

/**
 * 创建空的监听端口过滤条件对象。
 * @author Silence
 * @created 2026-12-07
 */
export function createListenerFilter(): ListenerFilter {
  return { name: "", port: "", protocol: "" };
}

/**
 * 创建空的连接过滤条件对象。
 * @author Silence
 * @created 2026-12-07
 */
export function createConnectionFilter(): ConnectionFilter {
  return { ip: "", location: "", port: "", excludeLocalhost: false, state: "", dedupeIp: false };
}

/**
 * 判断进程过滤条件是否已启用任一筛选项。
 * @author Silence
 * @created 2026-12-07
 */
export function hasProcessFilter(filter: Readonly<ProcessFilter>): boolean {
  return filter.user.trim() !== "" || filter.name.trim() !== "" || filter.command.trim() !== "";
}

/**
 * 判断监听端口过滤条件是否已启用任一筛选项。
 * @author Silence
 * @created 2026-12-07
 */
export function hasListenerFilter(filter: Readonly<ListenerFilter>): boolean {
  return filter.name.trim() !== "" || filter.port.trim() !== "" || filter.protocol.trim() !== "";
}

/**
 * 判断连接过滤条件是否已启用任一筛选项。
 * @author Silence
 * @created 2026-12-07
 */
export function hasConnectionFilter(filter: Readonly<ConnectionFilter>): boolean {
  return (
    filter.ip.trim() !== "" ||
    filter.location.trim() !== "" ||
    filter.port.trim() !== "" ||
    filter.excludeLocalhost ||
    Boolean(filter.dedupeIp) ||
    filter.state.trim() !== ""
  );
}

/**
 * 规范化用户输入的关键字：去首尾空格并转小写。
 * @author Silence
 * @created 2026-12-07
 */
function normalizeKeyword(value: string): string {
  return value.trim().toLowerCase();
}

/**
 * 判断地址是否为本机回环地址（127.0.0.1 / ::ffff:127.0.0.1 / ::1）。
 * 兼容 ss/netstat 在双栈套接字上返回的 IPv4-mapped IPv6 格式。
 * @author Silence
 * @created 2026-12-07
 */
export function isLocalhostAddress(address: string): boolean {
  const normalized = address
    .trim()
    .toLowerCase()
    .replace(/^\[|\]$/g, "");
  return normalized === "127.0.0.1" || normalized === "::ffff:127.0.0.1" || normalized === "::1";
}

/**
 * 按用户名、进程名称、命令行过滤进程列表（多条件取交集）。
 * @author Silence
 * @created 2026-12-07
 */
export function filterProcesses(rows: readonly ProcessRow[], filter: Readonly<ProcessFilter>): ProcessRow[] {
  const userKeyword = normalizeKeyword(filter.user);
  const nameKeyword = normalizeKeyword(filter.name);
  const commandKeyword = normalizeKeyword(filter.command);

  if (userKeyword === "" && nameKeyword === "" && commandKeyword === "") {
    return [...rows];
  }

  return rows.filter((row) => {
    if (userKeyword !== "" && !row.sample.user.toLowerCase().includes(userKeyword)) {
      return false;
    }
    if (nameKeyword !== "" && !row.sample.name.toLowerCase().includes(nameKeyword)) {
      return false;
    }
    if (commandKeyword !== "" && !row.sample.command.toLowerCase().includes(commandKeyword)) {
      return false;
    }
    return true;
  });
}

/**
 * 按进程名称、监听端口、协议过滤监听列表（多条件取交集）。
 * @author Silence
 * @created 2026-12-07
 */
export function filterListeners(rows: readonly ListenerRow[], filter: Readonly<ListenerFilter>): ListenerRow[] {
  const nameKeyword = normalizeKeyword(filter.name);
  const portKeyword = normalizeKeyword(filter.port);
  const protocolKeyword = normalizeKeyword(filter.protocol);

  if (nameKeyword === "" && portKeyword === "" && protocolKeyword === "") {
    return [...rows];
  }

  return rows.filter((row) => {
    if (nameKeyword !== "" && !row.socket.process.toLowerCase().includes(nameKeyword)) {
      return false;
    }
    if (portKeyword !== "" && !String(row.socket.port).includes(portKeyword)) {
      return false;
    }
    if (protocolKeyword !== "" && row.socket.protocol.toLowerCase() !== protocolKeyword) {
      return false;
    }
    return true;
  });
}

/**
 * 按对端 IP、归属地、对端端口、排除 127.0.0.1、连接状态过滤连接列表（多条件取交集）。
 * @author Silence
 * @created 2026-12-07
 */
export function filterConnections(
  rows: readonly SocketRow[],
  filter: Readonly<ConnectionFilter>,
  locationOf?: (ip: string) => string,
): SocketRow[] {
  const ipKeyword = normalizeKeyword(filter.ip);
  const locationKeyword = normalizeKeyword(filter.location);
  const portKeyword = normalizeKeyword(filter.port);
  const stateKeyword = normalizeKeyword(filter.state);

  if (
    ipKeyword === "" &&
    locationKeyword === "" &&
    portKeyword === "" &&
    !filter.excludeLocalhost &&
    !filter.dedupeIp &&
    stateKeyword === ""
  ) {
    return [...rows];
  }

  const filtered = rows.filter((row) => {
    if (filter.excludeLocalhost && isLocalhostAddress(row.peerAddress)) {
      return false;
    }
    if (ipKeyword !== "" && !row.peerAddress.toLowerCase().includes(ipKeyword)) {
      return false;
    }
    if (locationKeyword !== "") {
      const loc = locationOf ? locationOf(row.peerAddress) : "";
      if (!loc.toLowerCase().includes(locationKeyword)) {
        return false;
      }
    }
    if (portKeyword !== "" && !String(row.peerPort).includes(portKeyword)) {
      return false;
    }
    if (stateKeyword !== "" && row.state.toLowerCase() !== stateKeyword) {
      return false;
    }
    return true;
  });

  if (!filter.dedupeIp) {
    return filtered;
  }
  const seenIps = new Set<string>();
  return filtered.filter((row) => {
    const key = row.peerAddress.trim().toLowerCase();
    if (!key) return true;
    if (seenIps.has(key)) return false;
    seenIps.add(key);
    return true;
  });
}

/**
 * 从监听列表中收集去重并排序后的协议选项列表。
 * @author Silence
 * @created 2026-12-07
 */
export function collectProtocols(rows: readonly ListenerRow[]): string[] {
  const set = new Set<string>();
  for (const row of rows) {
    if (row.socket.protocol) {
      set.add(row.socket.protocol);
    }
  }
  return [...set].sort();
}

/**
 * 从连接列表中收集去重并排序后的状态选项列表。
 * @author Silence
 * @created 2026-12-07
 */
export function collectConnectionStates(rows: readonly SocketRow[]): string[] {
  const set = new Set<string>();
  for (const row of rows) {
    if (row.state) {
      set.add(row.state);
    }
  }
  return [...set].sort();
}

/** TCP/UDP 套接字状态的中文含义与详细解释映射表。 */
const SOCKET_STATE_DESC: Record<string, { short: string; detail: string }> = {
  ESTAB: { short: "已建立", detail: "双方已完成三次握手，正在正常传输数据" },
  ESTABLISHED: { short: "已建立", detail: "双方已完成三次握手，正在正常传输数据" },
  LISTEN: { short: "监听中", detail: "服务正在监听端口，等待客户端发起连接" },
  "TIME-WAIT": { short: "等待关闭", detail: "主动关闭方等待 2MSL 以确保对方收到最终 ACK，正常现象" },
  TIME_WAIT: { short: "等待关闭", detail: "主动关闭方等待 2MSL 以确保对方收到最终 ACK，正常现象" },
  "CLOSE-WAIT": { short: "等待应用关闭", detail: "对方已关闭连接，等待本机程序调用 close()，过多通常意味着连接泄漏" },
  CLOSE_WAIT: { short: "等待应用关闭", detail: "对方已关闭连接，等待本机程序调用 close()，过多通常意味着连接泄漏" },
  "SYN-RECV": { short: "半连接", detail: "收到 SYN 并回复 SYN+ACK，等待对方确认；大量出现可能为 SYN Flood" },
  SYN_RECV: { short: "半连接", detail: "收到 SYN 并回复 SYN+ACK，等待对方确认；大量出现可能为 SYN Flood" },
  "SYN-SENT": { short: "连接中", detail: "已发出 SYN 连接请求，等待对端响应" },
  SYN_SENT: { short: "连接中", detail: "已发出 SYN 连接请求，等待对端响应" },
  "FIN-WAIT-1": { short: "断开中(1)", detail: "本机主动发送 FIN，等待对端 ACK" },
  "FIN-WAIT-2": { short: "断开中(2)", detail: "本机已收到 FIN 的 ACK，等待对端发送 FIN" },
  "LAST-ACK": { short: "最后确认", detail: "被动关闭方已发 FIN，等待对端最后一次 ACK" },
  CLOSING: { short: "同时关闭", detail: "双方几乎同时发起关闭连接" },
  UNCONN: { short: "无连接", detail: "UDP 等无连接协议套接字" },
  CLOSED: { short: "已关闭", detail: "连接已完全关闭" },
};

/**
 * 返回连接状态的中文简述与详细悬停说明。
 * @author Silence
 * @created 2026-12-07
 */
export function describeSocketState(state: string): { short: string; detail: string } {
  const key = state.trim().toUpperCase();
  return SOCKET_STATE_DESC[key] ?? { short: "", detail: state || "未知状态" };
}

/** 网络连接列表支持的排序字段。 */
export type ConnectionSortKey = "peer" | "received" | "sent" | "port";

/**
 * 将 IPv4 字符串解析为 32 位无符号整数以便自然排序，非 IPv4 返回 null。
 * @author Silence
 * @created 2026-12-07
 */
function parseIpv4Number(raw: string): number | null {
  const cleaned = raw.trim().replace(/^::ffff:/i, "");
  const parts = cleaned.split(".");
  if (parts.length !== 4) return null;
  let acc = 0;
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) return null;
    const n = Number(part);
    if (n < 0 || n > 255) return null;
    acc = acc * 256 + n;
  }
  return acc >>> 0;
}

/**
 * 比较两个对端 IP 地址（IPv4 按数值升序，IPv6 排在 IPv4 后按字典序）。
 * @author Silence
 * @created 2026-12-07
 */
function comparePeerIp(a: string, b: string): number {
  const na = parseIpv4Number(a);
  const nb = parseIpv4Number(b);
  if (na !== null && nb !== null) return na - nb;
  if (na !== null) return -1;
  if (nb !== null) return 1;
  return a.localeCompare(b);
}

/**
 * 按指定列对网络连接列表排序（支持按对端 IP、接收字节、发送字节、端口排序；null 流量值始终排末尾）。
 * @author Silence
 * @created 2026-12-07
 */
export function sortConnections(
  rows: readonly SocketRow[],
  key: ConnectionSortKey | null,
  descending: boolean,
): SocketRow[] {
  if (!key) {
    return [...rows];
  }
  const factor = descending ? -1 : 1;
  return [...rows].sort((a, b) => {
    if (key === "peer") {
      return comparePeerIp(a.peerAddress, b.peerAddress) * factor || a.peerPort - b.peerPort;
    }
    if (key === "port") {
      return (a.peerPort - b.peerPort) * factor || comparePeerIp(a.peerAddress, b.peerAddress);
    }
    const va = key === "received" ? a.receivedBytes : a.sentBytes;
    const vb = key === "received" ? b.receivedBytes : b.sentBytes;
    if (va === null && vb === null) {
      return comparePeerIp(a.peerAddress, b.peerAddress);
    }
    if (va === null) return 1;
    if (vb === null) return -1;
    return (va - vb) * factor || comparePeerIp(a.peerAddress, b.peerAddress);
  });
}
