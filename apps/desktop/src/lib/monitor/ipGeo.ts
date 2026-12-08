/**
 * 前端 IP 归属地批量查询与增量缓存模块。
 *
 * 针对网络页每 3 秒自动刷新的特点：
 * 1. 本机与常见内网地址在前端即可同步识别，零闪烁；
 * 2. 公网 IP 去重后仅对未缓存的新 IP 发起一次批量 IPC 请求，已命中的结果直接复用；
 * 3. 当用户尚未放置离线库时暴露 `geoStatus`（含存放目录路径），支持热放文件后自动生效。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { reactive, readonly } from "vue";

import { geoLookupBatch, geoLookupOnline, geoRemarkList, geoRemarkSet } from "@/lib/backend/ipGeo";
import { UNKNOWN } from "@/lib/monitor/format";
import { isLocalhostAddress } from "@/lib/monitor/inspectFilters";

/** 离线库加载状态，用于在界面上轻量提示当前生效的本地库与存放目录。 */
export interface GeoDatabaseStatus {
  /** 是否已向后端探测过一次状态 */
  loaded: boolean;
  /** 是否已加载 `ip2region.xdb` */
  hasXdb: boolean;
  /** 是否已加载 `.mmdb` */
  hasMmdb: boolean;
  /** 是否已加载 QQ 纯真数据库 `qqwry.dat` */
  hasQqwry: boolean;
  /** 推荐存放离线库的本地目录路径 */
  geoipDir: string;
}

/** 模块级共享缓存：原始 IP -> 归属地文本（空字符串表示已查询但未命中）。 */
const cache = reactive<Record<string, string>>({});
/** 模块级手动归属地备注缓存：规范化 IP -> 手动备注文本（优先级最高）。 */
const remarks = reactive<Record<string, string>>({});
/** 是否已从后端加载过手动备注字典。 */
let remarksLoaded = false;
/** 正在查询中的 IP 集合，用于渲染加载态并防止并发重复请求。 */
const inflight = reactive<Record<string, true>>({});
/** 离线库加载状态（模块级共享）。 */
const status = reactive<GeoDatabaseStatus>({
  loaded: false,
  hasXdb: false,
  hasMmdb: false,
  hasQqwry: false,
  geoipDir: "",
});

/**
 * 规范化 IP 字符串（去方括号、去作用域后缀、还原 IPv4 映射地址）。
 * @author Silence
 * @created 2026-12-07
 */
function normalizeIp(raw: string): string {
  const cleaned =
    raw
      .trim()
      .replace(/^\[|\]$/g, "")
      .split("%")[0] ?? "";
  return cleaned.toLowerCase().startsWith("::ffff:") ? cleaned.slice(7) : cleaned;
}

/**
 * 前端快速判断常见内网/私有地址，保证首帧零闪烁展示。
 * @author Silence
 * @created 2026-12-07
 */
export function localIpLabel(raw: string): string | null {
  const ip = normalizeIp(raw);
  if (!ip) {
    return null;
  }
  if (isLocalhostAddress(ip)) {
    return "本机";
  }
  if (
    ip.startsWith("10.") ||
    ip.startsWith("192.168.") ||
    ip.startsWith("169.254.") ||
    /^172\.(1[6-9]|2\d|3[01])\./.test(ip) ||
    /^100\.(6[4-9]|[7-9]\d|1[01]\d|12[0-7])\./.test(ip) ||
    ip.toLowerCase().startsWith("fe80:") ||
    /^f[cd][0-9a-f]{2}:/i.test(ip)
  ) {
    return "内网";
  }
  return null;
}

/**
 * 批量查询尚未缓存的公网 IP 归属地。
 * 若此前双库均未加载，则允许对未命中项重新探测一次，以支持热放数据库文件后自动生效。
 * @author Silence
 * @created 2026-12-07
 */
async function lookup(ips: readonly string[]): Promise<void> {
  const allowRetryEmpty = !status.hasXdb && !status.hasMmdb && !status.hasQqwry;
  const toFetch: string[] = [];
  const seen = new Set<string>();

  for (const raw of ips) {
    const trimmed = raw.trim();
    if (!trimmed || seen.has(trimmed)) {
      continue;
    }
    seen.add(trimmed);

    // 本机/内网直接写入缓存，不浪费 IPC 开销
    const local = localIpLabel(trimmed);
    if (local !== null) {
      cache[trimmed] = local;
      continue;
    }

    if (inflight[trimmed]) {
      continue;
    }

    const existing = cache[trimmed];
    if (existing !== undefined && (existing !== "" || !allowRetryEmpty)) {
      continue;
    }

    toFetch.push(trimmed);
  }

  // 首次查询时顺带加载一次手动备注字典，确保内网/本机 IP 也能立即优先展示手动备注
  if (!remarksLoaded) {
    remarksLoaded = true;
    try {
      const loaded = await geoRemarkList();
      replaceRemarks(loaded);
    } catch {
      remarksLoaded = false;
    }
  }

  // 即使当前连接全是本机/内网，也至少探测一次双库状态以便界面展示准确提示
  if (toFetch.length === 0 && status.loaded) {
    return;
  }

  for (const ip of toFetch) {
    inflight[ip] = true;
  }

  try {
    const response = await geoLookupBatch(toFetch);
    status.loaded = true;
    status.hasXdb = response.hasXdb;
    status.hasMmdb = response.hasMmdb;
    status.hasQqwry = Boolean(response.hasQqwry);
    status.geoipDir = response.geoipDir;

    for (const ip of toFetch) {
      cache[ip] = response.results[ip] ?? "";
    }
  } catch {
    // 归属地属于增强信息，失败时静默降级，不影响网络页核心连接展示
  } finally {
    for (const ip of toFetch) {
      delete inflight[ip];
    }
  }
}

/**
 * 通过在线接口实时查询单个 IP 的归属地并写入共享缓存（用于本地离线库未命中或右键手动查归属地）。
 * @author Silence
 * @created 2026-12-07
 */
async function lookupOnline(raw: string): Promise<string> {
  const trimmed = raw.trim();
  if (!trimmed) {
    throw new Error("无效的 IP 地址");
  }
  const local = localIpLabel(trimmed);
  if (local !== null) {
    cache[trimmed] = local;
    return local;
  }
  inflight[trimmed] = true;
  try {
    const result = (await geoLookupOnline(trimmed)).trim();
    if (!result) {
      throw new Error("在线接口未返回归属地");
    }
    cache[trimmed] = result;
    const normalized = normalizeIp(trimmed);
    if (normalized) {
      cache[normalized] = result;
    }
    return result;
  } finally {
    delete inflight[trimmed];
  }
}

/**
 * 全量替换内存中的手动备注映射。
 * @author Silence
 * @created 2026-12-07
 */
function replaceRemarks(next: Record<string, string>): void {
  for (const key of Object.keys(remarks)) {
    delete remarks[key];
  }
  for (const [key, value] of Object.entries(next)) {
    remarks[key] = value;
  }
}

/**
 * 将 IPv4 字符串转为无符号 32 位整数，用于区间与 CIDR 网段匹配。
 * @author Silence
 * @created 2026-12-07
 */
function ipv4ToUint32(ip: string): number | null {
  const parts = ip.split(".");
  if (parts.length !== 4) return null;
  let acc = 0;
  for (const part of parts) {
    if (!/^\d{1,3}$/.test(part)) return null;
    const num = Number(part);
    if (num < 0 || num > 255) return null;
    acc = acc * 256 + num;
  }
  return acc >>> 0;
}

/**
 * 判断单个 IP 是否命中备注规则（单 IP / IPv4 范围 `a-b` / IPv4 CIDR `a/mask`）。
 * 返回匹配的精确度得分（越大越优先：单 IP = 2^32，区间/CIDR 按覆盖地址数倒序），未命中返回 null。
 * @author Silence
 * @created 2026-12-07
 */
function matchRemarkRuleScore(ip: string, ruleKey: string): number | null {
  if (ip === ruleKey) {
    return 4_294_967_297;
  }
  const ipNum = ipv4ToUint32(ip);
  if (ipNum === null) {
    return null;
  }
  const dashIdx = ruleKey.indexOf("-");
  if (dashIdx > 0) {
    const start = ipv4ToUint32(ruleKey.slice(0, dashIdx).trim());
    const end = ipv4ToUint32(ruleKey.slice(dashIdx + 1).trim());
    if (start !== null && end !== null && start <= end && ipNum >= start && ipNum <= end) {
      return 4_294_967_296 - (end - start);
    }
    return null;
  }
  const slashIdx = ruleKey.indexOf("/");
  if (slashIdx > 0) {
    const base = ipv4ToUint32(ruleKey.slice(0, slashIdx).trim());
    const prefix = Number(ruleKey.slice(slashIdx + 1).trim());
    if (base !== null && Number.isInteger(prefix) && prefix >= 0 && prefix <= 32) {
      const mask = prefix === 0 ? 0 : (0xffffffff << (32 - prefix)) >>> 0;
      if ((ipNum & mask) === (base & mask)) {
        const size = prefix === 0 ? 4_294_967_296 : Math.pow(2, 32 - prefix);
        return 4_294_967_296 - size;
      }
    }
  }
  return null;
}

/**
 * 读取指定 IP 命中的手动备注文本（按 精确单 IP > 最窄 IP 范围 / 最长前缀 CIDR 匹配）。
 * @author Silence
 * @created 2026-12-07
 */
function remarkOf(raw: string): string {
  const key = normalizeIp(raw);
  if (!key) return "";
  if (remarks[key]) {
    return remarks[key]!;
  }
  let bestScore = -1;
  let bestRemark = "";
  for (const [ruleKey, text] of Object.entries(remarks)) {
    if (!text) continue;
    const score = matchRemarkRuleScore(key, ruleKey);
    if (score !== null && score > bestScore) {
      bestScore = score;
      bestRemark = text;
    }
  }
  return bestRemark;
}

/**
 * 判断指定 IP 是否设置了手动归属地备注（含单 IP 与网段备注）。
 * @author Silence
 * @created 2026-12-07
 */
function hasRemark(raw: string): boolean {
  return remarkOf(raw) !== "";
}

/**
 * 新增、修改或清除指定 IP 或 IP 段的手动备注，并即时刷新界面。
 * 支持单 IP、`180.142.71.196-180.142.71.255` 范围及 `180.142.71.1/16` CIDR 格式。
 * @author Silence
 * @created 2026-12-07
 */
async function setRemark(rawTarget: string, remark: string): Promise<void> {
  const target = rawTarget.trim();
  if (!target) {
    return;
  }
  const key = target.includes("-") || target.includes("/") ? target : normalizeIp(target);
  if (!key) {
    return;
  }
  const updated = await geoRemarkSet(key, remark);
  remarksLoaded = true;
  replaceRemarks(updated);
}

/**
 * 读取单个 IP 的展示用归属地文本（若命中单 IP 或 IP 段备注，在归属地后追加 `[备注]` 显示）。
 * @author Silence
 * @created 2026-12-07
 */
function locationOf(raw: string): string {
  const trimmed = raw.trim();
  if (!trimmed) {
    return UNKNOWN;
  }
  const base = cache[trimmed] || localIpLabel(trimmed) || "";
  const manual = remarkOf(trimmed);
  if (manual) {
    return base ? `${base} [${manual}]` : `[${manual}]`;
  }
  if (base) {
    return base;
  }
  if (inflight[trimmed]) {
    return "…";
  }
  return UNKNOWN;
}

/**
 * 重置模块缓存（仅供单元测试使用）。
 * @author Silence
 * @created 2026-12-07
 */
export function resetIpGeoCacheForTest(): void {
  for (const key of Object.keys(cache)) {
    delete cache[key];
  }
  for (const key of Object.keys(remarks)) {
    delete remarks[key];
  }
  for (const key of Object.keys(inflight)) {
    delete inflight[key];
  }
  remarksLoaded = false;
  status.loaded = false;
  status.hasXdb = false;
  status.hasMmdb = false;
  status.hasQqwry = false;
  status.geoipDir = "";
}

/**
 * 获取 IP 归属地批量查询、在线接口查询与手动备注组合式工具。
 * @author Silence
 * @created 2026-12-07
 */
export function useIpGeo() {
  return {
    lookup,
    lookupOnline,
    locationOf,
    remarkOf,
    hasRemark,
    setRemark,
    allRemarks: readonly(remarks),
    geoStatus: readonly(status),
  };
}
