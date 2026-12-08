/**
 * 本地双库 IP 归属地批量查询的后端 IPC 封装。
 *
 * 独立放在 `lib/backend/` 目录下以遵守前端传输层边界约束（禁止在其他目录直接引入 `@tauri-apps/*`），
 * 同时避免修改上游 `tauri.ts`，减少后续同步原作者代码时的冲突。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { isDesktopRuntime } from "@/lib/runtime";

import { invoke } from "./ipc";

/** Rust `geo_lookup_batch` 命令返回的批量查询结果与离线库加载状态。 */
export interface GeoLookupBatchResult {
  /** 原始 IP -> 格式化后的归属地文本（未命中时为空字符串） */
  readonly results: Record<string, string>;
  /** 是否已加载 `ip2region.xdb` */
  readonly hasXdb: boolean;
  /** 是否已加载 `.mmdb`（如 `GeoLite2-City.mmdb`） */
  readonly hasMmdb: boolean;
  /** 是否已加载 QQ 纯真数据库 `qqwry.dat` */
  readonly hasQqwry?: boolean;
  /** 推荐放置数据库文件的目录路径 */
  readonly geoipDir: string;
}

/**
 * 批量查询一组 IP 的归属地；非桌面运行时返回空结果以保证浏览器预览与单测可用。
 * @author Silence
 * @created 2026-12-07
 */
export async function geoLookupBatch(ips: readonly string[]): Promise<GeoLookupBatchResult> {
  if (!isDesktopRuntime()) {
    return { results: {}, hasXdb: false, hasMmdb: false, hasQqwry: false, geoipDir: "" };
  }
  return invoke<GeoLookupBatchResult>("geo_lookup_batch", { ips: [...ips] });
}

/** 单个本地 IP 数据库的查询结果明细。 */
export interface GeoSingleDbResult {
  readonly loaded: boolean;
  readonly result: string;
  readonly raw: string;
}

/** 本地三个 IP 数据库（ip2region / GeoLite2 mmdb / QQ 纯真）的独立查询结果。 */
export interface GeoLocalDetailResult {
  readonly ip: string;
  readonly ip2region: GeoSingleDbResult;
  readonly mmdb: GeoSingleDbResult;
  readonly qqwry: GeoSingleDbResult;
  readonly geoipDir: string;
}

/**
 * 通过在线接口查询单个公网 IP 的归属地（用于离线库未命中或手动刷新）。
 * @author Silence
 * @created 2026-12-07
 */
export async function geoLookupOnline(ip: string): Promise<string> {
  if (!isDesktopRuntime()) {
    return "";
  }
  return invoke<string>("geo_lookup_online", { ip });
}

/**
 * 同时查询本地 3 个 IP 数据库（ip2region.xdb / GeoLite2 mmdb / qqwry.dat）并返回各自结果明细。
 * @author Silence
 * @created 2026-12-08
 */
export async function geoLookupAllLocal(ip: string): Promise<GeoLocalDetailResult> {
  if (!isDesktopRuntime()) {
    const empty: GeoSingleDbResult = { loaded: false, result: "", raw: "" };
    return { ip, ip2region: empty, mmdb: empty, qqwry: empty, geoipDir: "" };
  }
  return invoke<GeoLocalDetailResult>("geo_lookup_all_local", { ip });
}

/**
 * 使用系统默认浏览器打开指定的外部 HTTP/HTTPS 链接（如 ip138 在线查询页）。
 * @author Silence
 * @created 2026-12-08
 */
export async function geoOpenExternalUrl(url: string): Promise<void> {
  if (!isDesktopRuntime()) {
    window.open(url, "_blank", "noopener,noreferrer");
    return;
  }
  await invoke<void>("geo_open_external_url", { url });
}

/**
 * 弹出系统原生「另存为」对话框让用户选择保存路径并导出 CSV/文本内容；取消保存返回 null。
 * @author Silence
 * @created 2026-12-08
 */
export async function geoExportTextFile(defaultName: string, content: string): Promise<string | null> {
  if (!isDesktopRuntime()) {
    const blob = new Blob([content], { type: "text/csv;charset=utf-8;" });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = defaultName;
    document.body.appendChild(a);
    a.click();
    document.body.removeChild(a);
    URL.revokeObjectURL(url);
    return defaultName;
  }
  return invoke<string | null>("geo_export_text_file", { defaultName, content });
}

/**
 * 读取全部手动维护的 IP 归属地备注映射。
 * @author Silence
 * @created 2026-12-07
 */
export async function geoRemarkList(): Promise<Record<string, string>> {
  if (!isDesktopRuntime()) {
    return {};
  }
  return invoke<Record<string, string>>("geo_remark_list");
}

/**
 * 保存或清除指定 IP 的手动归属地备注（空字符串表示删除备注）。
 * @author Silence
 * @created 2026-12-07
 */
export async function geoRemarkSet(ip: string, remark: string): Promise<Record<string, string>> {
  if (!isDesktopRuntime()) {
    return {};
  }
  return invoke<Record<string, string>>("geo_remark_set", { ip, remark });
}
