/**
 * 系统级外部独立窗口返回主窗口（回到标签页 / 主窗口内悬浮 / 底部停靠）的跨窗口通信通道。
 *
 * 通过浏览器原生 `BroadcastChannel` 将独立窗口的回归指令投递给主窗口，
 * 实现无断连、保留当前目录/历史内容/筛选条件的无缝切回。
 *
 * @author Silence
 * @created 2026-12-08
 */
import type { DetachedViewKind } from "@/lib/backend/detachedWindow";

/** 独立窗口返回主窗口时的目标承载形态。 */
export type ReattachTarget = "tab" | "float" | "bottom";

/** 独立窗口向主窗口发送的回归请求载荷。 */
export interface ReattachPayload {
  readonly kind: DetachedViewKind;
  readonly target: ReattachTarget;
  readonly handle?: string;
  readonly sessionId?: string;
  readonly protocol?: string;
  readonly path?: string;
  readonly address?: string;
  readonly port?: number;
  readonly processName?: string;
  readonly pid?: number | null;
  readonly ip?: string;
  readonly location?: string;
}

const REATTACH_CHANNEL_NAME = "sevenshell:custom:detached-reattach:v1";

/**
 * 从外部独立窗口发送“返回主窗口”指令（回到标签、主窗悬浮或底部停靠）。
 * @author Silence
 * @created 2026-12-08
 */
export function sendReattachToMain(payload: ReattachPayload): void {
  if (typeof BroadcastChannel === "undefined") {
    return;
  }
  const channel = new BroadcastChannel(REATTACH_CHANNEL_NAME);
  channel.postMessage(payload);
  // 延迟关闭频道以确保消息已完成投递
  window.setTimeout(() => channel.close(), 120);
}

/**
 * 在主窗口监听来自外部独立窗口的回归请求。
 * @author Silence
 * @created 2026-12-08
 */
export function onReattachRequest(handler: (payload: ReattachPayload) => void): () => void {
  if (typeof BroadcastChannel === "undefined") {
    return () => {};
  }
  const channel = new BroadcastChannel(REATTACH_CHANNEL_NAME);
  channel.onmessage = (event: MessageEvent) => {
    const data = event.data as ReattachPayload | null;
    if (!data || typeof data !== "object" || typeof data.kind !== "string" || typeof data.target !== "string") {
      return;
    }
    handler(data);
  };
  return () => {
    channel.close();
  };
}
