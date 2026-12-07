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

/** Rust `geo_lookup_batch` 命令返回的批量查询结果与双库加载状态。 */
export interface GeoLookupBatchResult {
  /** 原始 IP -> 格式化后的归属地文本（未命中时为空字符串） */
  readonly results: Record<string, string>;
  /** 是否已加载 `ip2region.xdb` */
  readonly hasXdb: boolean;
  /** 是否已加载 `.mmdb`（如 `GeoLite2-City.mmdb`） */
  readonly hasMmdb: boolean;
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
    return { results: {}, hasXdb: false, hasMmdb: false, geoipDir: "" };
  }
  return invoke<GeoLookupBatchResult>("geo_lookup_batch", { ips: [...ips] });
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
