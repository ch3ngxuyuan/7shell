/**
 * 操作系统级外部独立窗口 IPC 封装（可拖出 7Shell 软件外、拖到副屏，共享后端 SSH 会话）。
 *
 * 独立放在 `lib/backend/` 目录下以遵守前端传输层边界约束，不修改上游 `tauri.ts`。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { isDesktopRuntime } from "@/lib/runtime";

import { backend } from "./api";
import { invoke } from "./ipc";

/** 支持弹出为系统级外部独立窗口的视图类型。 */
export type DetachedViewKind =
  | "ip-extractor"
  | "connections"
  | "security"
  | "commands"
  | "terminal"
  | "web-logs"
  | "files";

/** 打开系统级外部独立窗口的入参。 */
export interface DetachedWindowRequest {
  /** 视图类型。 */
  readonly kind: DetachedViewKind;
  /** 窗口唯一标识后缀（会自动加上 `detached-` 前缀并清洗非法字符）。 */
  readonly key: string;
  /** 系统标题栏显示的标题。 */
  readonly title: string;
  /** 附加到前端 URL 的查询参数。 */
  readonly params?: Readonly<Record<string, string | number | boolean | null | undefined>>;
  /** 初始宽度（像素）。 */
  readonly width?: number;
  /** 初始高度（像素）。 */
  readonly height?: number;
}

/**
 * 生成符合 Tauri capability 白名单的窗口 label（`detached-*`）。
 * @author Silence
 * @created 2026-12-07
 */
function buildWindowLabel(kind: DetachedViewKind, key: string): string {
  const safeKey = key.replace(/[^a-zA-Z0-9_-]/g, "_").slice(0, 48) || "default";
  return `detached-${kind}-${safeKey}`;
}

/**
 * 打开（或聚焦已存在的）操作系统级外部独立窗口。
 * 返回 `true` 表示桌面端已成功弹出外部系统窗口；返回 `false` 表示非桌面环境（可降级为页内悬浮）。
 *
 * @author Silence
 * @created 2026-12-07
 */
export async function openDetachedWindow(request: DetachedWindowRequest): Promise<boolean> {
  if (!isDesktopRuntime()) {
    return false;
  }
  const search = new URLSearchParams();
  search.set("detached", request.kind);
  search.set("title", request.title);
  if (request.params) {
    for (const [k, v] of Object.entries(request.params)) {
      if (v !== null && v !== undefined && String(v) !== "") {
        search.set(k, String(v));
      }
    }
  }
  const label = buildWindowLabel(request.kind, request.key);
  await invoke<void>("window_open_detached", {
    label,
    title: request.title,
    query: search.toString(),
    width: request.width ?? 960,
    height: request.height ?? 640,
  });
  return true;
}

/**
 * 设置当前独立窗口的置顶状态。
 * @author Silence
 * @created 2026-12-07
 */
export async function setCurrentWindowAlwaysOnTop(alwaysOnTop: boolean): Promise<boolean> {
  if (!isDesktopRuntime()) {
    return false;
  }
  await backend.window.setAlwaysOnTop(alwaysOnTop);
  return backend.window.isAlwaysOnTop();
}
