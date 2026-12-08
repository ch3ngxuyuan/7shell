/**
 * 主机网络带宽上限与监控图表模式（条形图 / 波形图）本地持久化配置。
 *
 * 按主机维度记录用户设定的带宽（Mbps），换算为 bytes/s 供网络监控图表绘制临界线与超限告警。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { reactive, ref } from "vue";

import type { DiskUsage } from "@/types/monitor";

export type NetworkChartMode = "bar" | "wave";

/** CPU / 内存 / 硬盘使用率红色告警阈值（百分比 1..=100）。 */
export interface ResourceAlertThresholds {
  cpu: number;
  memory: number;
  disk: number;
}

const BANDWIDTH_STORAGE_KEY = "sevenshell:custom:host-bandwidth-mbps:v1";
const DEFAULT_BANDWIDTH_STORAGE_KEY = "sevenshell:custom:default-bandwidth-mbps:v1";
const CHART_MODE_STORAGE_KEY = "sevenshell:custom:network-chart-mode:v1";
const ALERT_THRESHOLDS_STORAGE_KEY = "sevenshell:custom:monitor-alert-thresholds:v1";
const DISKS_EXPANDED_STORAGE_KEY = "sevenshell:custom:monitor-disks-expanded:v1";
const HIDE_ENDPOINT_STORAGE_KEY = "sevenshell:custom:hide-session-endpoint:v1";
const HIGHLIGHT_BLACKLIST_RED_KEY = "sevenshell:custom:highlight-blacklisted-ip-red:v1";
const IP_LOOKUP_URL_STORAGE_KEY = "sevenshell:custom:ip-lookup-url-template:v1";
/** 默认在线 IP 归属地浏览器查询链接模板（`{ip}` 会被替换为目标 IP）。 */
export const DEFAULT_IP_LOOKUP_URL_TEMPLATE = "https://www.ip138.com/iplookup.php?ip={ip}";

/**
 * 读取在线 IP 归属地浏览器查询链接模板。
 * @author Silence
 * @created 2026-12-08
 */
function loadIpLookupUrlTemplate(): string {
  try {
    const raw = window.localStorage.getItem(IP_LOOKUP_URL_STORAGE_KEY)?.trim();
    return raw || DEFAULT_IP_LOOKUP_URL_TEMPLATE;
  } catch {
    return DEFAULT_IP_LOOKUP_URL_TEMPLATE;
  }
}

/**
 * 读取是否开启“已拉黑 IP 在各页面红色高亮显示”开关（默认开启）。
 * @author Silence
 * @created 2026-12-07
 */
function loadHighlightBlacklistedRed(): boolean {
  try {
    const raw = window.localStorage.getItem(HIGHLIGHT_BLACKLIST_RED_KEY);
    return raw === null ? true : raw === "1";
  } catch {
    return true;
  }
}

/**
 * 读取全局默认带宽（Mbps）。
 * @author Silence
 * @created 2026-12-07
 */
function loadDefaultBandwidth(): number | null {
  try {
    const raw = window.localStorage.getItem(DEFAULT_BANDWIDTH_STORAGE_KEY);
    if (!raw) return null;
    const num = Number(raw);
    return Number.isFinite(num) && num > 0 ? num : null;
  } catch {
    return null;
  }
}

/**
 * 读取是否隐藏左侧会话列表主机用户与 IP 开关。
 * @author Silence
 * @created 2026-12-07
 */
function loadHideSessionEndpoint(): boolean {
  try {
    return window.localStorage.getItem(HIDE_ENDPOINT_STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

/**
 * 读取 CPU / 内存 / 硬盘告警阈值配置（默认 80 / 85 / 90）。
 * @author Silence
 * @created 2026-12-07
 */
function loadAlertThresholds(): ResourceAlertThresholds {
  const defaults: ResourceAlertThresholds = { cpu: 80, memory: 85, disk: 90 };
  try {
    const raw = window.localStorage.getItem(ALERT_THRESHOLDS_STORAGE_KEY);
    if (!raw) return defaults;
    const parsed = JSON.parse(raw) as Partial<ResourceAlertThresholds>;
    const clamp = (v: unknown, fallback: number) =>
      typeof v === "number" && Number.isFinite(v) && v >= 1 && v <= 100 ? Math.round(v) : fallback;
    return {
      cpu: clamp(parsed.cpu, defaults.cpu),
      memory: clamp(parsed.memory, defaults.memory),
      disk: clamp(parsed.disk, defaults.disk),
    };
  } catch {
    return defaults;
  }
}

/**
 * 读取右侧文件系统表格展开状态（默认收起，避免与上方硬盘进度条重复占屏）。
 * @author Silence
 * @created 2026-12-07
 */
function loadDisksExpanded(): boolean {
  try {
    return window.localStorage.getItem(DISKS_EXPANDED_STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

/**
 * 读取所有主机的带宽配置（单位：Mbps）。
 * @author Silence
 * @created 2026-12-07
 */
function loadBandwidthMap(): Record<string, number> {
  try {
    const raw = window.localStorage.getItem(BANDWIDTH_STORAGE_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw) as unknown;
    if (!parsed || typeof parsed !== "object") return {};
    const clean: Record<string, number> = {};
    for (const [key, val] of Object.entries(parsed as Record<string, unknown>)) {
      if (typeof val === "number" && Number.isFinite(val) && val > 0) {
        clean[key] = val;
      }
    }
    return clean;
  } catch {
    return {};
  }
}

/**
 * 读取网络监控图表展示模式（bar 条形图 / wave 波形图）。
 * @author Silence
 * @created 2026-12-07
 */
function loadChartMode(): NetworkChartMode {
  try {
    return window.localStorage.getItem(CHART_MODE_STORAGE_KEY) === "wave" ? "wave" : "bar";
  } catch {
    return "bar";
  }
}

const bandwidthMap = reactive<Record<string, number>>(loadBandwidthMap());
const defaultBandwidthMbps = ref<number | null>(loadDefaultBandwidth());
const chartMode = ref<NetworkChartMode>(loadChartMode());
const alertThresholds = reactive<ResourceAlertThresholds>(loadAlertThresholds());
const disksExpanded = ref<boolean>(loadDisksExpanded());
const COMMANDS_DOCKED_STORAGE_KEY = "sevenshell:custom:commands-docked-bottom:v1";

/**
 * 读取常用命令面板是否固定停靠在主窗口底部。
 * @author Silence
 * @created 2026-12-08
 */
function loadCommandsDockedBottom(): boolean {
  try {
    return window.localStorage.getItem(COMMANDS_DOCKED_STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

const hideSessionEndpoint = ref<boolean>(loadHideSessionEndpoint());
const highlightBlacklistedIpRed = ref<boolean>(loadHighlightBlacklistedRed());
const ipLookupUrlTemplate = ref<string>(loadIpLookupUrlTemplate());
/** 常用命令面板是否固定停靠在主窗口底部。 */
const commandsDockedBottom = ref<boolean>(loadCommandsDockedBottom());
/** 一次性信号：从监控面板「设置」按钮跳转时直接定位到「其他设置」分区。 */
const pendingOpenOtherSettings = ref(false);

/**
 * 根据当前配置的在线 IP 查询 URL 模板构造完整浏览器访问链接。
 * @author Silence
 * @created 2026-12-08
 */
export function buildIpLookupUrl(ip: string): string {
  const encoded = encodeURIComponent(ip.trim());
  const tpl = ipLookupUrlTemplate.value.trim() || DEFAULT_IP_LOOKUP_URL_TEMPLATE;
  if (tpl.includes("{ip}")) {
    return tpl.replaceAll("{ip}", encoded);
  }
  return `${tpl}${encoded}`;
}

/**
 * 标记下次打开设置页时直接跳转到「其他设置」分区。
 * @author Silence
 * @created 2026-12-07
 */
export function requestOpenOtherSettings(): void {
  pendingOpenOtherSettings.value = true;
}

/**
 * 将带宽 Mbps 换算为字节每秒（1 Mbps = 125,000 bytes/s）。
 * @author Silence
 * @created 2026-12-07
 */
export function mbpsToBytesPerSec(mbps: number): number {
  return mbps * 125_000;
}

/**
 * 从 Linux 块设备路径中提取底层物理盘标识（如 `/dev/sda1` -> `/dev/sda`、`/dev/nvme0n1p2` -> `/dev/nvme0n1`）。
 * @author Silence
 * @created 2026-12-07
 */
function physicalDiskKey(filesystem: string): string {
  const fs = filesystem.trim();
  // NVMe / MMC 设备：/dev/nvme0n1p1 -> /dev/nvme0n1, /dev/mmcblk0p2 -> /dev/mmcblk0
  const nvmeMatch = /^(\/dev\/(?:nvme\d+n\d+|mmcblk\d+))p\d+$/.exec(fs);
  if (nvmeMatch?.[1]) {
    return nvmeMatch[1];
  }
  // 传统块设备：/dev/sda1, /dev/vdb2, /dev/xvda1 -> /dev/sda, /dev/vdb, /dev/xvda
  const sdMatch = /^(\/dev\/(?:sd|vd|xvd|hd)[a-z]+)\d+$/.exec(fs);
  if (sdMatch?.[1]) {
    return sdMatch[1];
  }
  // LVM / Device-Mapper：归并同一卷组（如 /dev/mapper/centos-root 与 /dev/mapper/centos-home）
  const mapperMatch = /^(\/dev\/mapper\/[^-]+)-/.exec(fs);
  if (mapperMatch?.[1]) {
    return mapperMatch[1];
  }
  return fs;
}

/**
 * 判断挂载点是否为引导分区、临时分区或容器虚拟层（不作为主硬盘进度条展示）。
 * @author Silence
 * @created 2026-12-07
 */
function isAuxiliaryMount(mountPoint: string): boolean {
  const m = mountPoint.trim();
  return (
    m === "/boot" ||
    m.startsWith("/boot/") ||
    m === "/dev" ||
    m.startsWith("/dev/") ||
    m === "/run" ||
    m.startsWith("/run/") ||
    m === "/sys" ||
    m.startsWith("/sys/") ||
    m === "/proc" ||
    m.startsWith("/proc/") ||
    m.startsWith("/snap/") ||
    m.startsWith("/var/lib/docker/") ||
    m.startsWith("/var/lib/containerd/")
  );
}

/**
 * 筛选出系统的主要硬盘列表（每块物理硬盘仅保留 1 个主分区，忽略 boot/tmpfs/overlay 等辅助分区）。
 * 1 块硬盘只显示 1 条，2 块硬盘显示 2 条；若容器环境无 `/dev/` 设备则兜底显示 `/` 根分区。
 * @author Silence
 * @created 2026-12-07
 */
export function selectPrimaryDisks(disks: readonly DiskUsage[]): DiskUsage[] {
  if (disks.length === 0) return [];

  const byPhysicalDisk = new Map<string, DiskUsage>();
  for (const disk of disks) {
    const fs = disk.filesystem.trim();
    if (!fs.startsWith("/dev/") || isAuxiliaryMount(disk.mountPoint)) {
      continue;
    }
    const key = physicalDiskKey(fs);
    const existing = byPhysicalDisk.get(key);
    if (!existing) {
      byPhysicalDisk.set(key, disk);
      continue;
    }
    // 同一物理硬盘优先保留根分区 `/`，其次保留总容量更大的主分区
    const existingIsRoot = existing.mountPoint === "/";
    const candidateIsRoot = disk.mountPoint === "/";
    if (candidateIsRoot && !existingIsRoot) {
      byPhysicalDisk.set(key, disk);
    } else if (!existingIsRoot && disk.sizeBytes > existing.sizeBytes) {
      byPhysicalDisk.set(key, disk);
    }
  }

  const picked = Array.from(byPhysicalDisk.values());
  if (picked.length > 0) {
    // 根分区 `/` 排最前，其余按总容量降序
    return picked.sort((a, b) => {
      if (a.mountPoint === "/" && b.mountPoint !== "/") return -1;
      if (b.mountPoint === "/" && a.mountPoint !== "/") return 1;
      return b.sizeBytes - a.sizeBytes;
    });
  }

  // 容器或特殊环境兜底：至少保留 `/` 根分区
  const rootDisk = disks.find((d) => d.mountPoint === "/");
  return rootDisk ? [rootDisk] : [];
}

/**
 * 获取主机带宽配置与图表模式响应式控制器。
 * @author Silence
 * @created 2026-12-07
 */
export function useHostBandwidth() {
  /**
   * 获取指定主机的带宽上限（Mbps）。fallbackDefault=true 时若未单独设置则回退使用全局默认带宽。
   * @author Silence
   * @created 2026-12-07
   */
  function getBandwidthMbps(hostKey: string | null | undefined, fallbackDefault = true): number | null {
    if (hostKey) {
      const val = bandwidthMap[hostKey];
      if (typeof val === "number" && val > 0) {
        return val;
      }
    }
    return fallbackDefault ? defaultBandwidthMbps.value : null;
  }

  /**
   * 设置或清除全局默认带宽上限（Mbps）。
   * @author Silence
   * @created 2026-12-07
   */
  function setDefaultBandwidthMbps(mbps: number | null): void {
    if (mbps !== null && Number.isFinite(mbps) && mbps > 0) {
      defaultBandwidthMbps.value = Math.round(mbps * 100) / 100;
      try {
        window.localStorage.setItem(DEFAULT_BANDWIDTH_STORAGE_KEY, String(defaultBandwidthMbps.value));
      } catch {
        // 忽略存储异常
      }
    } else {
      defaultBandwidthMbps.value = null;
      try {
        window.localStorage.removeItem(DEFAULT_BANDWIDTH_STORAGE_KEY);
      } catch {
        // 忽略存储异常
      }
    }
  }

  /**
   * 设置是否隐藏会话列表中的主机用户和 IP 地址。
   * @author Silence
   * @created 2026-12-07
   */
  function setHideSessionEndpoint(hide: boolean): void {
    hideSessionEndpoint.value = hide;
    try {
      window.localStorage.setItem(HIDE_ENDPOINT_STORAGE_KEY, hide ? "1" : "0");
    } catch {
      // 忽略存储异常
    }
  }

  /**
   * 设置是否将已拉黑的 IP 在各个页面统一高亮显示为红色。
   * @author Silence
   * @created 2026-12-07
   */
  function setHighlightBlacklistedIpRed(enabled: boolean): void {
    highlightBlacklistedIpRed.value = enabled;
    try {
      window.localStorage.setItem(HIGHLIGHT_BLACKLIST_RED_KEY, enabled ? "1" : "0");
    } catch {
      // 忽略存储异常
    }
  }

  /**
   * 设置或清除指定主机的带宽上限（Mbps）。
   * @author Silence
   * @created 2026-12-07
   */
  function setBandwidthMbps(hostKey: string, mbps: number | null): void {
    if (!hostKey) return;
    if (mbps !== null && Number.isFinite(mbps) && mbps > 0) {
      bandwidthMap[hostKey] = Math.round(mbps * 100) / 100;
    } else {
      delete bandwidthMap[hostKey];
    }
    try {
      window.localStorage.setItem(BANDWIDTH_STORAGE_KEY, JSON.stringify(bandwidthMap));
    } catch {
      // 忽略存储空间受限异常
    }
  }

  /**
   * 切换网络监控图表展示模式（bar / wave）。
   * @author Silence
   * @created 2026-12-07
   */
  function toggleChartMode(): void {
    chartMode.value = chartMode.value === "bar" ? "wave" : "bar";
    try {
      window.localStorage.setItem(CHART_MODE_STORAGE_KEY, chartMode.value);
    } catch {
      // 忽略存储异常
    }
  }

  /**
   * 更新 CPU / 内存 / 硬盘红色告警百分比阈值并持久化。
   * @author Silence
   * @created 2026-12-07
   */
  function setAlertThresholds(next: Partial<ResourceAlertThresholds>): void {
    const clamp = (v: number | undefined, current: number) =>
      typeof v === "number" && Number.isFinite(v) && v >= 1 && v <= 100 ? Math.round(v) : current;
    alertThresholds.cpu = clamp(next.cpu, alertThresholds.cpu);
    alertThresholds.memory = clamp(next.memory, alertThresholds.memory);
    alertThresholds.disk = clamp(next.disk, alertThresholds.disk);
    try {
      window.localStorage.setItem(ALERT_THRESHOLDS_STORAGE_KEY, JSON.stringify(alertThresholds));
    } catch {
      // 忽略存储异常
    }
  }

  /**
   * 切换右侧文件系统表格的展开/收起状态。
   * @author Silence
   * @created 2026-12-07
   */
  function toggleDisksExpanded(): void {
    disksExpanded.value = !disksExpanded.value;
    try {
      window.localStorage.setItem(DISKS_EXPANDED_STORAGE_KEY, disksExpanded.value ? "1" : "0");
    } catch {
      // 忽略存储异常
    }
  }

  /**
   * 设置或恢复在线 IP 浏览器查询链接模板（为空时自动恢复默认 ip138 模板）。
   * @author Silence
   * @created 2026-12-08
   */
  function setIpLookupUrlTemplate(template: string): void {
    const next = template.trim() || DEFAULT_IP_LOOKUP_URL_TEMPLATE;
    ipLookupUrlTemplate.value = next;
    try {
      window.localStorage.setItem(IP_LOOKUP_URL_STORAGE_KEY, next);
    } catch {
      // 忽略存储异常
    }
  }

  /**
   * 切换或设置常用命令面板底部固定状态并持久化。
   * @author Silence
   * @created 2026-12-08
   */
  function setCommandsDockedBottom(docked: boolean): void {
    commandsDockedBottom.value = docked;
    try {
      window.localStorage.setItem(COMMANDS_DOCKED_STORAGE_KEY, docked ? "1" : "0");
    } catch {
      // 忽略存储异常
    }
  }

  return {
    chartMode,
    alertThresholds,
    disksExpanded,
    hideSessionEndpoint,
    highlightBlacklistedIpRed,
    ipLookupUrlTemplate,
    commandsDockedBottom,
    defaultBandwidthMbps,
    pendingOpenOtherSettings,
    getBandwidthMbps,
    setBandwidthMbps,
    setDefaultBandwidthMbps,
    toggleChartMode,
    setAlertThresholds,
    toggleDisksExpanded,
    setHideSessionEndpoint,
    setHighlightBlacklistedIpRed,
    setIpLookupUrlTemplate,
    setCommandsDockedBottom,
  };
}
