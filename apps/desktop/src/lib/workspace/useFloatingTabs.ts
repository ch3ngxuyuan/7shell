/**
 * 工作区标签页独立浮动窗口管理模块。
 *
 * 允许任意标签页通过“拖出标签栏”或点击弹出按钮变为应用内独立浮动窗口：
 * - 共享同一个 Vue 组件实例与 SSH 会话，弹出/停靠回标签栏时不断线、不丢失内容；
 * - 支持多个浮动窗口并排显示、点击自动置顶、拖动标题栏移动、右下角自由缩放大小。
 *
 * 独立拆分为模块级状态，以最小化对上游 `TabStrip.vue` 与 `WorkspaceTabs.vue` 的侵入。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { reactive } from "vue";

/** 单个独立浮动窗口的位置与层级状态。 */
export interface FloatingTabState {
  left: number;
  top: number;
  zIndex: number;
}

const floatingMap = reactive<Record<string, FloatingTabState>>({});
let topZIndex = 35;

/**
 * 判断指定标签页当前是否处于独立浮动窗口模式。
 * @author Silence
 * @created 2026-12-07
 */
export function isTabFloating(tabId: string): boolean {
  return tabId in floatingMap;
}

/**
 * 将指定标签页弹出为独立浮动窗口，可选传入鼠标释放坐标作为初始位置。
 * @author Silence
 * @created 2026-12-07
 */
export function floatTab(tabId: string, point?: { x: number; y: number }): void {
  topZIndex += 1;
  const count = Object.keys(floatingMap).length;
  const vw = typeof window !== "undefined" ? window.innerWidth : 1280;
  const vh = typeof window !== "undefined" ? window.innerHeight : 800;
  const defaultLeft = Math.max(24, Math.min(vw - 420, 80 + (count % 5) * 36));
  const defaultTop = Math.max(48, Math.min(vh - 300, 72 + (count % 5) * 32));

  const left = point ? Math.max(16, Math.min(vw - 320, Math.round(point.x - 180))) : defaultLeft;
  const top = point ? Math.max(40, Math.min(vh - 180, Math.round(point.y - 16))) : defaultTop;

  floatingMap[tabId] = { left, top, zIndex: topZIndex };
}

/**
 * 将独立浮动窗口停靠回主标签栏。
 * @author Silence
 * @created 2026-12-07
 */
export function dockTab(tabId: string): void {
  delete floatingMap[tabId];
}

/**
 * 切换指定标签页的浮动 / 停靠状态。
 * @author Silence
 * @created 2026-12-07
 */
export function toggleFloatTab(tabId: string): void {
  if (isTabFloating(tabId)) {
    dockTab(tabId);
  } else {
    floatTab(tabId);
  }
}

/**
 * 将指定浮动窗口置于最顶层。
 * @author Silence
 * @created 2026-12-07
 */
export function focusFloatingTab(tabId: string): void {
  const entry = floatingMap[tabId];
  if (!entry) {
    return;
  }
  topZIndex += 1;
  entry.zIndex = topZIndex;
}

/**
 * 清理已关闭标签页残留的浮动状态。
 * @author Silence
 * @created 2026-12-07
 */
export function pruneFloatingTabs(aliveIds: ReadonlySet<string>): void {
  for (const id of Object.keys(floatingMap)) {
    if (!aliveIds.has(id)) {
      delete floatingMap[id];
    }
  }
}

/**
 * 返回指定浮动窗口的定位与层级样式。
 * @author Silence
 * @created 2026-12-07
 */
export function floatingTabStyle(tabId: string): Record<string, string> | undefined {
  const entry = floatingMap[tabId];
  if (!entry) {
    return undefined;
  }
  return {
    left: `${entry.left}px`,
    top: `${entry.top}px`,
    width: "min(960px, calc(100vw - 48px))",
    height: "min(620px, calc(100vh - 72px))",
    zIndex: String(entry.zIndex),
  };
}

/**
 * 按住浮动窗口标题栏拖动窗口位置。
 * @author Silence
 * @created 2026-12-07
 */
export function startDragFloatingTab(tabId: string, event: MouseEvent): void {
  const entry = floatingMap[tabId];
  if (!entry) {
    return;
  }
  if ((event.target as HTMLElement | null)?.closest("button")) {
    return;
  }
  event.preventDefault();
  focusFloatingTab(tabId);

  const startX = event.clientX;
  const startY = event.clientY;
  const originLeft = entry.left;
  const originTop = entry.top;

  const onMove = (moveEvent: MouseEvent) => {
    const maxLeft = Math.max(24, window.innerWidth - 260);
    const maxTop = Math.max(24, window.innerHeight - 120);
    entry.left = Math.min(maxLeft, Math.max(12, originLeft + (moveEvent.clientX - startX)));
    entry.top = Math.min(maxTop, Math.max(12, originTop + (moveEvent.clientY - startY)));
  };
  const onUp = () => {
    window.removeEventListener("mousemove", onMove);
    window.removeEventListener("mouseup", onUp);
  };

  window.addEventListener("mousemove", onMove);
  window.addEventListener("mouseup", onUp);
}
