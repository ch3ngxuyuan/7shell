/**
 * 终端实时输出流 IP 提取器：监听终端实时输出（如 `tail -f access.log`、`grep`、`cat` 等），
 * 自动剥离 ANSI 控制码、提取 IPv4/IPv6 地址，并解析常见 Web 访问日志中的请求方法、路径、状态码与 User-Agent。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { ref } from "vue";

import { useIpGeo } from "@/lib/monitor/ipGeo";
import { onTerminalOutput } from "@/lib/terminal/bus";

/** 从单行终端输出中提取到的单条 IP 观测信息。 */
export interface IpLineObservation {
  readonly ip: string;
  readonly isPrivate: boolean;
  readonly method: string;
  readonly path: string;
  readonly status: string;
  readonly userAgent: string;
  readonly sampleLine: string;
}

/** 聚合后的单个 IP 实时统计记录。 */
export interface ExtractedIpRecord {
  readonly ip: string;
  readonly isPrivate: boolean;
  count: number;
  firstSeenAt: string;
  lastSeenAt: string;
  lastSeenMs: number;
  lastMethod: string;
  lastPath: string;
  lastStatus: string;
  lastUserAgent: string;
  lastLine: string;
}

/** 单次最多保留的独立 IP 数量，防止长时间 tail 导致内存无限增长。 */
const MAX_TRACKED_IPS = 1500;

/** 批量刷新到响应式列表的节流间隔（毫秒）。 */
const FLUSH_INTERVAL_MS = 150;

// 匹配常见 ANSI CSI / OSC / 单字符 ESC 控制序列。
const ANSI_PATTERN =
  // eslint-disable-next-line no-control-regex
  /\x1B(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1B]*(?:\x07|\x1B\\)|[@-Z\\-_])/g;

// 匹配独立的 IPv4（排除紧跟字母、数字、点号或斜杠的版本号，例如 Chrome/158.0.0.0）
const IPV4_PATTERN = /(?<![0-9a-zA-Z./])((?:\d{1,3}\.){3}\d{1,3})(?![0-9a-zA-Z.])/g;

// 匹配包含至少两段冒号的常见 IPv6 地址（如 2409:8a55::1、::1、fe80::1）。
const IPV6_PATTERN =
  /(?<![0-9a-fA-F:])((?:[0-9a-fA-F]{1,4}:){2,7}[0-9a-fA-F]{0,4}|::1|::ffff:(?:\d{1,3}\.){3}\d{1,3})(?![0-9a-fA-F:])/gi;

// 匹配 Nginx / Apache / Caddy 日志中的 HTTP 请求行与状态码。
const HTTP_REQUEST_PATTERN =
  /"(GET|POST|PUT|DELETE|PATCH|HEAD|OPTIONS|CONNECT|TRACE)\s+([^\s"]+)\s+HTTP\/[0-9.]+"\s+(\d{3})/i;

/**
 * 清除终端输出中的 ANSI 颜色与光标控制序列，以及多余的回车符。
 * @author Silence
 * @created 2026-12-07
 */
export function stripAnsi(text: string): string {
  return text.replace(ANSI_PATTERN, "").replace(/\r/g, "");
}

/**
 * 校验字符串是否为合法的 IPv4 地址（每段 0-255，且无多余前导零伪装的版本号）。
 * @author Silence
 * @created 2026-12-07
 */
export function isValidIpv4(ip: string): boolean {
  const parts = ip.split(".");
  if (parts.length !== 4) return false;
  for (const part of parts) {
    if (!part || part.length > 3) return false;
    if (part.length > 1 && part.startsWith("0")) return false;
    const num = Number(part);
    if (!Number.isInteger(num) || num < 0 || num > 255) return false;
  }
  return true;
}

/**
 * 判断 IP 是否属于回环、内网、链路本地或未指定地址。
 * @author Silence
 * @created 2026-12-07
 */
export function isPrivateOrLoopbackIp(ip: string): boolean {
  const normalized = ip.toLowerCase();
  if (
    normalized === "::1" ||
    normalized === "0.0.0.0" ||
    normalized.startsWith("fe80:") ||
    normalized.startsWith("fc") ||
    normalized.startsWith("fd")
  ) {
    return true;
  }
  if (!isValidIpv4(normalized)) {
    return false;
  }
  const [a = 0, b = 0] = normalized.split(".").map(Number);
  if (a === 127 || a === 10 || a === 0 || a === 255) return true;
  if (a === 192 && b === 168) return true;
  if (a === 172 && b >= 16 && b <= 31) return true;
  if (a === 169 && b === 254) return true;
  if (a === 100 && b >= 64 && b <= 127) return true;
  return false;
}

/**
 * 从单行日志中提取双引号包裹的 User-Agent（标准 Combined 格式第 3 段双引号）。
 * @author Silence
 * @created 2026-12-07
 */
function extractUserAgentFromLine(line: string): string {
  const quoted: string[] = [];
  let inQuote = false;
  let escaped = false;
  let buf = "";
  for (let i = 0; i < line.length; i += 1) {
    const ch = line[i]!;
    if (escaped) {
      buf += ch;
      escaped = false;
      continue;
    }
    if (ch === "\\" && inQuote) {
      escaped = true;
      continue;
    }
    if (ch === '"') {
      if (inQuote) {
        quoted.push(buf);
        buf = "";
        inQuote = false;
      } else {
        inQuote = true;
      }
    } else if (inQuote) {
      buf += ch;
    }
  }
  const ua = quoted[2] ?? "";
  return ua === "-" ? "" : ua;
}

/**
 * 解析单行终端输出，提取其中的所有合法 IP 及可选的 Web 请求信息（方法、路径、状态码、UA）。
 * @author Silence
 * @created 2026-12-07
 */
export function extractIpObservations(rawLine: string): IpLineObservation[] {
  const line = stripAnsi(rawLine).trim();
  if (!line) return [];

  const httpMatch = HTTP_REQUEST_PATTERN.exec(line);
  // 若为标准 HTTP 访问日志行，扫描 IP 时跳过双引号内的请求路径/Referer/User-Agent，彻底杜绝 UA 版本号误提取
  const ipScanText = httpMatch ? line.replace(/"(?:\\.|[^"\\])*"/g, " ") : line;

  const seen = new Set<string>();
  const ips: string[] = [];

  IPV4_PATTERN.lastIndex = 0;
  let match: RegExpExecArray | null;
  while ((match = IPV4_PATTERN.exec(ipScanText)) !== null) {
    const candidate = match[1]!;
    if (isValidIpv4(candidate) && !seen.has(candidate)) {
      seen.add(candidate);
      ips.push(candidate);
    }
  }

  IPV6_PATTERN.lastIndex = 0;
  while ((match = IPV6_PATTERN.exec(ipScanText)) !== null) {
    const rawCandidate = match[1]!.toLowerCase();
    const mapped = rawCandidate.startsWith("::ffff:") ? rawCandidate.slice(7) : rawCandidate;
    if (mapped.includes(".")) {
      if (isValidIpv4(mapped) && !seen.has(mapped)) {
        seen.add(mapped);
        ips.push(mapped);
      }
      continue;
    }
    // RFC 4291：合法 IPv6 要么包含 "::" 压缩段，要么恰好由 7 个冒号（8 组）组成，杜绝时间戳误判
    const hasCompression = mapped.includes("::");
    const colonCount = (mapped.match(/:/g) ?? []).length;
    if (!hasCompression && colonCount !== 7) {
      continue;
    }
    if (hasCompression && mapped.indexOf("::") !== mapped.lastIndexOf("::")) {
      continue;
    }
    if (!seen.has(mapped)) {
      seen.add(mapped);
      ips.push(mapped);
    }
  }

  if (ips.length === 0) return [];

  const method = httpMatch?.[1]?.toUpperCase() ?? "";
  const path = httpMatch?.[2] ?? "";
  const status = httpMatch?.[3] ?? "";
  const userAgent = httpMatch ? extractUserAgentFromLine(line) : "";

  return ips.map((ip) => ({
    ip,
    isPrivate: isPrivateOrLoopbackIp(ip),
    method,
    path,
    status,
    userAgent,
    sampleLine: line.length > 320 ? `${line.slice(0, 320)}...` : line,
  }));
}

/**
 * 格式化当前本地时间为 `YYYY-MM-DD HH:MM:SS`。
 * @author Silence
 * @created 2026-12-07
 */
function formatLocalTime(now: Date): string {
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${now.getFullYear()}-${pad(now.getMonth() + 1)}-${pad(now.getDate())} ${pad(now.getHours())}:${pad(now.getMinutes())}:${pad(now.getSeconds())}`;
}

// --- 全局单例状态：允许在 MonitorPanel 打开，在 WorkspaceTabs 悬浮展示，切换标签不丢失 ---

const visible = ref(false);
const paused = ref(false);
const dockedBottom = ref(false);
const excludePrivate = ref(true);
const listenAllTerminals = ref(false);
const targetHandle = ref<string | null>(null);
const totalMatchedLines = ref(0);
const records = ref<ExtractedIpRecord[]>([]);

const SNAPSHOT_STORAGE_KEY = "sevenshell:custom:ip-extractor-snapshot:v1";
const SYNC_CHANNEL_NAME = "sevenshell:custom:ip-extractor-sync:v1";
const isDetachedRuntime =
  typeof window !== "undefined" && new URLSearchParams(window.location.search).get("detached") === "ip-extractor";

let detachedPeerActiveUntil = 0;
let syncChannel: BroadcastChannel | null = null;
let heartbeatTimer: number | null = null;

/** 判断当前是否有外部独立 IP 提取窗口处于活跃状态。 */
function hasActiveDetachedPeer(): boolean {
  return Date.now() < detachedPeerActiveUntil;
}

/**
 * 将当前已提取的 IP 记录快照持久化到 localStorage，供弹出独立窗口时无缝继承全部历史记录。
 * @author Silence
 * @created 2026-12-07
 */
export function saveExtractorSnapshot(): void {
  try {
    const payload = {
      records: Array.from(recordMap.values()),
      totalMatchedLines: totalMatchedLines.value,
      targetHandle: targetHandle.value,
      listenAllTerminals: listenAllTerminals.value,
    };
    window.localStorage.setItem(SNAPSHOT_STORAGE_KEY, JSON.stringify(payload));
  } catch {
    // 忽略存储空间受限异常
  }
}

/**
 * 从 localStorage 恢复弹出独立窗口前的全部历史提取记录，并触发归属地批量查询。
 * @author Silence
 * @created 2026-12-07
 */
export function restoreExtractorSnapshot(): void {
  try {
    const raw = window.localStorage.getItem(SNAPSHOT_STORAGE_KEY);
    if (!raw) return;
    const parsed = JSON.parse(raw) as {
      records?: ExtractedIpRecord[];
      totalMatchedLines?: number;
      targetHandle?: string | null;
      listenAllTerminals?: boolean;
    };
    if (Array.isArray(parsed.records)) {
      recordMap.clear();
      for (const rec of parsed.records) {
        if (rec && typeof rec.ip === "string") {
          recordMap.set(rec.ip, { ...rec });
          pendingGeoIps.add(rec.ip);
        }
      }
      records.value = Array.from(recordMap.values());
    }
    if (typeof parsed.totalMatchedLines === "number") {
      totalMatchedLines.value = parsed.totalMatchedLines;
    }
    if (typeof parsed.listenAllTerminals === "boolean") {
      listenAllTerminals.value = parsed.listenAllTerminals;
    }
    if (parsed.targetHandle && !targetHandle.value) {
      targetHandle.value = parsed.targetHandle;
    }
    dirty = true;
    scheduleFlush();
  } catch {
    // 忽略损坏的快照
  }
}

/**
 * 初始化跨窗口 BroadcastChannel，使主窗口提取到的实时日志与独立外部窗口保持毫秒级同步。
 * @author Silence
 * @created 2026-12-07
 */
function ensureSyncChannel(): void {
  if (syncChannel || typeof BroadcastChannel === "undefined") {
    return;
  }
  syncChannel = new BroadcastChannel(SYNC_CHANNEL_NAME);
  syncChannel.onmessage = (event: MessageEvent) => {
    const msg = event.data as
      | { kind: "hello" | "heartbeat" }
      | { kind: "bye" }
      | { kind: "clear" }
      | { kind: "ingest"; lines: string[] }
      | { kind: "snapshot"; records: ExtractedIpRecord[]; totalMatchedLines: number }
      | null;
    if (!msg || typeof msg !== "object") return;

    if (msg.kind === "hello" || msg.kind === "heartbeat") {
      if (!isDetachedRuntime) {
        detachedPeerActiveUntil = Date.now() + 8000;
        if (msg.kind === "hello") {
          syncChannel?.postMessage({
            kind: "snapshot",
            records: Array.from(recordMap.values()),
            totalMatchedLines: totalMatchedLines.value,
          });
        }
      }
      return;
    }
    if (msg.kind === "bye") {
      if (!isDetachedRuntime) {
        detachedPeerActiveUntil = 0;
      }
      return;
    }
    if (msg.kind === "clear") {
      recordMap.clear();
      lineRemainders.clear();
      pendingGeoIps.clear();
      records.value = [];
      totalMatchedLines.value = 0;
      dirty = false;
      return;
    }
    if (msg.kind === "snapshot" && isDetachedRuntime) {
      recordMap.clear();
      for (const rec of msg.records) {
        recordMap.set(rec.ip, { ...rec });
        pendingGeoIps.add(rec.ip);
      }
      records.value = Array.from(recordMap.values());
      totalMatchedLines.value = msg.totalMatchedLines;
      dirty = true;
      scheduleFlush();
      return;
    }
    if (msg.kind === "ingest" && isDetachedRuntime && !paused.value) {
      for (const line of msg.lines) {
        if (line.trim()) {
          ingestLine(line);
        }
      }
    }
  };

  if (isDetachedRuntime) {
    syncChannel.postMessage({ kind: "hello" });
    heartbeatTimer = window.setInterval(() => {
      syncChannel?.postMessage({ kind: "heartbeat" });
    }, 3000);
    window.addEventListener("beforeunload", () => {
      if (heartbeatTimer !== null) {
        window.clearInterval(heartbeatTimer);
        heartbeatTimer = null;
      }
      syncChannel?.postMessage({ kind: "bye" });
    });
  }
}

const recordMap = new Map<string, ExtractedIpRecord>();
const decoders = new Map<string, TextDecoder>();
const lineRemainders = new Map<string, string>();
const pendingGeoIps = new Set<string>();
// [custom] 高频日志行有界异步分片队列，防止海量实时输出时同步正则扫描阻塞 UI 线程
const pendingLinesQueue: string[] = [];
const MAX_QUEUED_LINES = 4000;
const PROCESS_BATCH_LINES = 250;
let queueDrainTimer: number | null = null;
let dirty = false;
let flushTimer: number | null = null;
let unsubscribeBus: (() => void) | null = null;

/**
 * 分片消费待解析的日志行队列，单次最多处理 250 行以避免海量日志输出卡顿。
 * @author Silence
 * @created 2026-12-07
 */
function scheduleQueueDrain(): void {
  if (queueDrainTimer !== null) return;
  queueDrainTimer = window.setTimeout(() => {
    queueDrainTimer = null;
    const batch = pendingLinesQueue.splice(0, PROCESS_BATCH_LINES);
    const forwarded: string[] = [];
    for (const line of batch) {
      ingestLine(line);
      forwarded.push(line);
    }
    if (forwarded.length > 0 && !isDetachedRuntime && hasActiveDetachedPeer()) {
      syncChannel?.postMessage({ kind: "ingest", lines: forwarded });
    }
    if (pendingLinesQueue.length > 0) {
      scheduleQueueDrain();
    }
  }, 16);
}

/**
 * 定时批量刷新提取结果到 Vue 响应式数组，并批量触发本地双库 IP 归属地查询。
 * @author Silence
 * @created 2026-12-07
 */
function scheduleFlush(): void {
  if (flushTimer !== null) return;
  flushTimer = window.setTimeout(() => {
    flushTimer = null;
    if (dirty) {
      dirty = false;
      records.value = Array.from(recordMap.values());
    }
    if (pendingGeoIps.size > 0) {
      const batch = Array.from(pendingGeoIps);
      pendingGeoIps.clear();
      const { lookup } = useIpGeo();
      void lookup(batch);
    }
  }, FLUSH_INTERVAL_MS);
}

/**
 * 消费单行完整终端文本，将提取到的 IP 写入聚合表。
 * @author Silence
 * @created 2026-12-07
 */
function ingestLine(line: string): void {
  const observations = extractIpObservations(line);
  if (observations.length === 0) return;

  totalMatchedLines.value += 1;
  const now = new Date();
  const nowStr = formatLocalTime(now);
  const nowMs = now.getTime();

  for (const obs of observations) {
    const existing = recordMap.get(obs.ip);
    if (existing) {
      existing.count += 1;
      existing.lastSeenAt = nowStr;
      existing.lastSeenMs = nowMs;
      if (obs.method) existing.lastMethod = obs.method;
      if (obs.path) existing.lastPath = obs.path;
      if (obs.status) existing.lastStatus = obs.status;
      if (obs.userAgent) existing.lastUserAgent = obs.userAgent;
      existing.lastLine = obs.sampleLine;
    } else {
      if (recordMap.size >= MAX_TRACKED_IPS) {
        // 淘汰最旧的一条记录
        const oldestKey = recordMap.keys().next().value;
        if (oldestKey) {
          recordMap.delete(oldestKey);
        }
      }
      recordMap.set(obs.ip, {
        ip: obs.ip,
        isPrivate: obs.isPrivate,
        count: 1,
        firstSeenAt: nowStr,
        lastSeenAt: nowStr,
        lastSeenMs: nowMs,
        lastMethod: obs.method,
        lastPath: obs.path,
        lastStatus: obs.status,
        lastUserAgent: obs.userAgent,
        lastLine: obs.sampleLine,
      });
      pendingGeoIps.add(obs.ip);
    }
  }
  dirty = true;
  scheduleFlush();
}

/**
 * 接收来自终端总线的原始字节流，按 handle 解码并切分行后送入提取器。
 * @author Silence
 * @created 2026-12-07
 */
function handleTerminalChunk(handle: string, bytes: Uint8Array): void {
  // 独立窗口优先通过主窗口 BroadcastChannel 接收（避免重复计数）；若主窗口未活跃则兜底直收
  const shouldCollectInMain = !isDetachedRuntime && ((visible.value && !paused.value) || hasActiveDetachedPeer());
  if (!shouldCollectInMain) return;
  if (!listenAllTerminals.value && targetHandle.value && handle !== targetHandle.value) {
    return;
  }

  let decoder = decoders.get(handle);
  if (!decoder) {
    decoder = new TextDecoder("utf-8");
    decoders.set(handle, decoder);
  }
  const chunkText = decoder.decode(bytes, { stream: true });
  const combined = (lineRemainders.get(handle) ?? "") + chunkText;
  const lines = combined.split("\n");
  const remainder = lines.pop() ?? "";
  // 防止超长无换行输出撑爆行缓冲
  lineRemainders.set(handle, remainder.length > 4096 ? remainder.slice(-1024) : remainder);

  for (const line of lines) {
    if (line.trim()) {
      pendingLinesQueue.push(line);
    }
  }
  // 极端洪峰时优先保留最新日志行，防止队列无限堆积
  if (pendingLinesQueue.length > MAX_QUEUED_LINES) {
    pendingLinesQueue.splice(0, pendingLinesQueue.length - MAX_QUEUED_LINES);
  }
  if (pendingLinesQueue.length > 0) {
    scheduleQueueDrain();
  }
}

/**
 * 确保已经挂载到终端输出总线与跨窗口同步通道（仅挂载一次）。
 * @author Silence
 * @created 2026-12-07
 */
function ensureSubscribed(): void {
  ensureSyncChannel();
  if (!unsubscribeBus) {
    unsubscribeBus = onTerminalOutput(handleTerminalChunk);
  }
}

/**
 * 将外部来源（例如「查看网站日志」板块实时拉取的日志行）直接送入 IP 提取器，
 * 实现网站日志面板与终端实时 IP 提取悬浮窗及独立外部窗口的无缝联动。
 * @author Silence
 * @created 2026-12-07
 */
export function ingestExternalLogLines(lines: readonly string[]): void {
  ensureSubscribed();
  const active = (visible.value && !paused.value) || (!isDetachedRuntime && hasActiveDetachedPeer());
  if (!active || lines.length === 0) {
    return;
  }
  const nonEmpty: string[] = [];
  for (const line of lines) {
    if (line.trim()) {
      ingestLine(line);
      nonEmpty.push(line);
    }
  }
  if (!isDetachedRuntime && nonEmpty.length > 0 && hasActiveDetachedPeer()) {
    syncChannel?.postMessage({ kind: "ingest", lines: nonEmpty });
  }
}

/**
 * 打开或切换终端实时 IP 提取悬浮窗，并可指定要监听的终端 handle。
 * @author Silence
 * @created 2026-12-07
 */
export function openTerminalIpExtractor(handle: string | null): void {
  ensureSubscribed();
  if (handle) {
    targetHandle.value = handle;
  }
  visible.value = true;
  paused.value = false;
}

/**
 * 关闭终端实时 IP 提取悬浮窗。
 * @author Silence
 * @created 2026-12-07
 */
export function closeTerminalIpExtractor(): void {
  visible.value = false;
}

/**
 * 清空当前已提取的 IP 统计记录与行缓冲。
 * @author Silence
 * @created 2026-12-07
 */
export function clearTerminalIpExtractor(): void {
  recordMap.clear();
  lineRemainders.clear();
  pendingGeoIps.clear();
  pendingLinesQueue.length = 0;
  records.value = [];
  totalMatchedLines.value = 0;
  dirty = false;
  syncChannel?.postMessage({ kind: "clear" });
}

/**
 * 获取终端实时 IP 提取器的响应式状态与操作方法。
 * @author Silence
 * @created 2026-12-07
 */
export function useTerminalIpExtractor() {
  ensureSubscribed();
  return {
    visible,
    paused,
    dockedBottom,
    excludePrivate,
    listenAllTerminals,
    targetHandle,
    totalMatchedLines,
    records,
    open: openTerminalIpExtractor,
    close: closeTerminalIpExtractor,
    clear: clearTerminalIpExtractor,
  };
}
