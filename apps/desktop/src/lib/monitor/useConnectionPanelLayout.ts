/**
 * 网络页下方 IP 连接板块的布局交互逻辑：
 * 1. 底部停靠模式（docked）：支持按住水平分隔条上下拖拽调整高度占比（20% ~ 85%），双击恢复 50%；
 * 2. 页内最大化模式（maximized）：连接板块铺满整个网络页；
 * 3. 独立浮动窗口模式（floating）：脱离分屏变为可拖动标题栏、可自由缩放大小的独立悬浮窗。
 *
 * 独立抽离此 composable 以最小化对上游 `NetworkReport.vue` 的侵入。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { computed, onBeforeUnmount, ref, type Ref } from "vue";

export type ConnectionPanelMode = "docked" | "maximized" | "floating";

const MIN_PERCENT = 20;
const MAX_PERCENT = 85;
const DEFAULT_PERCENT = 50;

/**
 * 管理连接板块的停靠高度拖拽、页内最大化与独立浮动窗口位置。
 * @author Silence
 * @created 2026-12-07
 */
export function useConnectionPanelLayout(containerRef: Ref<HTMLElement | null>) {
  const mode = ref<ConnectionPanelMode>("docked");
  const panelPercent = ref<number>(DEFAULT_PERCENT);
  const dragging = ref(false);

  // 独立浮动窗口初始位置与默认尺寸
  const floatLeft = ref(120);
  const floatTop = ref(90);
  const floatInitialized = ref(false);

  let cleanupDrag: (() => void) | null = null;

  /**
   * 清理全局指针监听，避免组件卸载或异常中断导致事件泄漏。
   * @author Silence
   * @created 2026-12-07
   */
  function stopActiveDrag(): void {
    if (cleanupDrag) {
      cleanupDrag();
      cleanupDrag = null;
    }
    dragging.value = false;
  }

  /**
   * 开始上下拖拽调整底部停靠连接板块的高度占比。
   * @author Silence
   * @created 2026-12-07
   */
  function startResizeDocked(event: MouseEvent): void {
    const container = containerRef.value;
    if (!container || mode.value !== "docked") {
      return;
    }
    event.preventDefault();
    stopActiveDrag();

    const rect = container.getBoundingClientRect();
    if (rect.height <= 0) {
      return;
    }
    dragging.value = true;

    const onMove = (moveEvent: MouseEvent) => {
      const bottomHeight = rect.bottom - moveEvent.clientY;
      const rawPercent = (bottomHeight / rect.height) * 100;
      panelPercent.value = Math.min(MAX_PERCENT, Math.max(MIN_PERCENT, Math.round(rawPercent)));
    };
    const onUp = () => stopActiveDrag();

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    cleanupDrag = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }

  /**
   * 双击分隔条时恢复默认 50% 高度占比。
   * @author Silence
   * @created 2026-12-07
   */
  function resetDockedHeight(): void {
    panelPercent.value = DEFAULT_PERCENT;
  }

  /**
   * 在独立浮动窗口模式下，按住标题栏拖动窗口位置。
   * @author Silence
   * @created 2026-12-07
   */
  function startDragFloating(event: MouseEvent): void {
    if (mode.value !== "floating") {
      return;
    }
    // 点击标题栏按钮时不触发拖拽
    if ((event.target as HTMLElement | null)?.closest("button")) {
      return;
    }
    event.preventDefault();
    stopActiveDrag();

    const startX = event.clientX;
    const startY = event.clientY;
    const originLeft = floatLeft.value;
    const originTop = floatTop.value;
    dragging.value = true;

    const onMove = (moveEvent: MouseEvent) => {
      const maxLeft = Math.max(24, window.innerWidth - 260);
      const maxTop = Math.max(24, window.innerHeight - 120);
      floatLeft.value = Math.min(maxLeft, Math.max(12, originLeft + (moveEvent.clientX - startX)));
      floatTop.value = Math.min(maxTop, Math.max(12, originTop + (moveEvent.clientY - startY)));
    };
    const onUp = () => stopActiveDrag();

    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
    cleanupDrag = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
  }

  /**
   * 切换页内最大化与底部停靠模式。
   * @author Silence
   * @created 2026-12-07
   */
  function toggleMaximize(): void {
    mode.value = mode.value === "maximized" ? "docked" : "maximized";
  }

  /**
   * 切换独立浮动窗口与底部停靠模式。
   * @author Silence
   * @created 2026-12-07
   */
  function toggleFloating(): void {
    if (mode.value === "floating") {
      mode.value = "docked";
      return;
    }
    if (!floatInitialized.value && typeof window !== "undefined") {
      const width = Math.min(920, Math.max(560, window.innerWidth - 140));
      const height = Math.min(580, Math.max(380, window.innerHeight - 140));
      floatLeft.value = Math.max(20, Math.round((window.innerWidth - width) / 2));
      floatTop.value = Math.max(20, Math.round((window.innerHeight - height) / 2));
      floatInitialized.value = true;
    }
    mode.value = "floating";
  }

  /** 底部停靠模式下的连接板块高度样式。 */
  const dockedStyle = computed(() => (mode.value === "docked" ? { height: `${panelPercent.value}%` } : undefined));

  /** 独立浮动窗口模式下的定位与初始尺寸样式。 */
  const floatingStyle = computed(() =>
    mode.value === "floating"
      ? {
          left: `${floatLeft.value}px`,
          top: `${floatTop.value}px`,
          width: "min(920px, calc(100vw - 48px))",
          height: "min(560px, calc(100vh - 64px))",
        }
      : undefined,
  );

  onBeforeUnmount(() => {
    stopActiveDrag();
  });

  return {
    mode,
    panelPercent,
    dragging,
    dockedStyle,
    floatingStyle,
    startResizeDocked,
    resetDockedHeight,
    startDragFloating,
    toggleMaximize,
    toggleFloating,
  };
}
