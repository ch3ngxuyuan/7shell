<script setup lang="ts">
/**
 * 终端实时 IP 提取与归属地窗口（支持主窗口悬浮、底部停靠、系统级外部独立窗口三种形态）：
 * - 实时提取终端输出流与「查看网站日志」板块中的 IPv4/IPv6，统计频次、最近访问接口/状态码/UA；
 * - 弹出到软件外部独立窗口时自动保留历史记录，并通过跨窗口 BroadcastChannel 保持实时同步；
 * - 支持行右键菜单（复制 IP、复制 IP+归属地、备注、拉黑/解封），拉黑与解封均提供二次确认弹框。
 *
 * @author Silence
 * @created 2026-12-07
 */
import {
  Ban,
  Copy,
  ExternalLink,
  PanelBottom,
  Pause,
  Pencil,
  PictureInPicture2,
  Play,
  Radar,
  Search,
  ShieldCheck,
  Trash2,
  X,
} from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";

import IpRemarkModal from "@/components/inspect/IpRemarkModal.vue";
import { openDetachedWindow } from "@/lib/backend/detachedWindow";
import {
  hostBlacklistBan,
  hostBlacklistBanBatch,
  hostBlacklistList,
  hostBlacklistUnban,
} from "@/lib/backend/hostSecurity";
import { useHostBandwidth } from "@/lib/monitor/bandwidthConfig";
import { useIpGeo } from "@/lib/monitor/ipGeo";
import { TABLE, rowClass } from "@/lib/table";
import {
  type ExtractedIpRecord,
  restoreExtractorSnapshot,
  saveExtractorSnapshot,
  useTerminalIpExtractor,
} from "@/lib/terminal/terminalIpExtractor";
import { useTerminalsStore } from "@/stores/terminals";

const props = withDefaults(
  defineProps<{
    /** 是否以嵌入式全屏模式运行在系统级外部独立窗口中。 */
    embedded?: boolean;
    /** 外部独立窗口传入的初始监听终端 handle。 */
    initialHandle?: string | null;
  }>(),
  { embedded: false, initialHandle: null },
);

const terminals = useTerminalsStore();
const {
  visible,
  paused,
  excludePrivate,
  listenAllTerminals,
  targetHandle,
  totalMatchedLines,
  records,
  open,
  close,
  clear,
} = useTerminalIpExtractor();
const { locationOf, remarkOf, hasRemark, setRemark } = useIpGeo();
const { highlightBlacklistedIpRed } = useHostBandwidth();

const keyword = ref("");
const sortBy = ref<"count" | "recent">("recent");
const remarkTargetIp = ref<string | null>(null);
const feedbackText = ref<string | null>(null);
const blacklistedIps = ref<Set<string>>(new Set());
const selectedIps = ref<string[]>([]);
const batchRemarkOpen = ref(false);
const batchRemarkInput = ref("");
const pendingIpAction = ref<
  { kind: "single"; ip: string; mode: "ban" | "unban" } | { kind: "batch"; ips: string[]; mode: "ban" | "unban" } | null
>(null);

// 右键菜单状态
const rowMenu = ref<{ x: number; y: number; row: ExtractedIpRecord } | null>(null);

// --- 窗口形态：悬浮 vs 停靠底部 ---
const dockedBottom = ref(false);
const dockedHeight = ref(280);
const posX = ref(Math.max(24, window.innerWidth - 760));
const posY = ref(Math.max(48, window.innerHeight - 460));
let dragState: { startX: number; startY: number; originX: number; originY: number } | null = null;
let resizeDockState: { startY: number; originH: number } | null = null;

/** 当前活跃终端标签。 */
const activeTerminalTab = computed(() => {
  const tab = terminals.activeTab;
  if (tab && tab.kind === "terminal" && tab.handle) {
    return tab;
  }
  return (
    terminals.terminalTabs.find((item) => item.handle === targetHandle.value) ??
    terminals.terminalTabs.find((item) => item.handle !== null) ??
    null
  );
});

/** 当前监听中的终端标题。 */
const targetTitle = computed(() => {
  if (listenAllTerminals.value) {
    return "全部终端输出";
  }
  const matched = terminals.terminalTabs.find((item) => item.handle === targetHandle.value);
  return matched ? matched.session.name : props.initialHandle ? "共享终端" : "当前终端";
});

/** 当前可用于执行黑名单查询/拉黑/解封的终端 handle。 */
const banHandle = computed(() => props.initialHandle || targetHandle.value || activeTerminalTab.value?.handle || null);

/**
 * 判断指定 IP 是否已在当前主机防火墙黑名单中。
 * @author Silence
 * @created 2026-12-07
 */
function isIpBlacklisted(ip: string): boolean {
  const normalized = ip.trim().replace(/^::ffff:/i, "");
  return normalized.length > 0 && blacklistedIps.value.has(normalized);
}

/**
 * 同步当前主机防火墙黑名单列表，以便准确显示已拉黑图标与解封菜单。
 * @author Silence
 * @created 2026-12-07
 */
async function syncBlacklist(): Promise<void> {
  const handle = banHandle.value;
  if (!handle) return;
  try {
    const snap = await hostBlacklistList(handle);
    blacklistedIps.value = new Set(snap.entries.map((e) => e.ip.trim().replace(/^::ffff:/i, "")));
  } catch {
    // 忽略无防火墙或权限不足异常
  }
}

watch(
  () => terminals.activeTab,
  (tab) => {
    if (!props.embedded && visible.value && !listenAllTerminals.value && tab && tab.kind === "terminal" && tab.handle) {
      targetHandle.value = tab.handle;
    }
  },
);

watch(
  () => [visible.value || props.embedded, banHandle.value] as const,
  ([active, handle]) => {
    if (active && handle) {
      void syncBlacklist();
    }
  },
  { immediate: true },
);

/** 经过排除内网、关键词搜索与排序后的展示列表。 */
const displayedRecords = computed<readonly ExtractedIpRecord[]>(() => {
  const q = keyword.value.trim().toLowerCase();
  const filtered = records.value.filter((item) => {
    if (excludePrivate.value && item.isPrivate) {
      return false;
    }
    if (!q) return true;
    const loc = locationOf(item.ip).toLowerCase();
    return (
      item.ip.toLowerCase().includes(q) ||
      loc.includes(q) ||
      item.lastPath.toLowerCase().includes(q) ||
      item.lastUserAgent.toLowerCase().includes(q)
    );
  });

  return [...filtered].sort((a, b) => {
    if (sortBy.value === "count") {
      return b.count - a.count || b.lastSeenMs - a.lastSeenMs;
    }
    return b.lastSeenMs - a.lastSeenMs || b.count - a.count;
  });
});

/** 当前筛选结果是否全部被勾选。 */
const allDisplayedSelected = computed(
  () => displayedRecords.value.length > 0 && displayedRecords.value.every((r) => selectedIps.value.includes(r.ip)),
);

/** 已勾选 IP 中可拉黑（非内网且未拉黑）的子集。 */
const selectedBannableIps = computed(() =>
  selectedIps.value.filter((ip) => {
    const rec = records.value.find((r) => r.ip === ip);
    return rec && !rec.isPrivate && !isIpBlacklisted(ip);
  }),
);

/** 已勾选 IP 中已拉黑可解封的子集。 */
const selectedUnbannableIps = computed(() => selectedIps.value.filter((ip) => isIpBlacklisted(ip)));

/**
 * 切换全选 / 取消全选当前列表中的 IP。
 * @author Silence
 * @created 2026-12-07
 */
function toggleSelectAllIps(): void {
  if (allDisplayedSelected.value) {
    const visibleSet = new Set(displayedRecords.value.map((r) => r.ip));
    selectedIps.value = selectedIps.value.filter((ip) => !visibleSet.has(ip));
  } else {
    const merged = new Set(selectedIps.value);
    for (const r of displayedRecords.value) {
      merged.add(r.ip);
    }
    selectedIps.value = Array.from(merged);
  }
}

/**
 * 切换单个 IP 的批量勾选状态。
 * @author Silence
 * @created 2026-12-07
 */
function toggleSelectIp(ip: string): void {
  if (selectedIps.value.includes(ip)) {
    selectedIps.value = selectedIps.value.filter((item) => item !== ip);
  } else {
    selectedIps.value = [...selectedIps.value, ip];
  }
}

/**
 * 确认批量备注已勾选的所有 IP。
 * @author Silence
 * @created 2026-12-07
 */
async function confirmBatchRemark(): Promise<void> {
  const remark = batchRemarkInput.value.trim();
  const targets = [...selectedIps.value];
  batchRemarkOpen.value = false;
  if (!remark || targets.length === 0) return;
  for (const ip of targets) {
    await setRemark(ip, remark);
  }
  batchRemarkInput.value = "";
  selectedIps.value = [];
  flashFeedback(`已为 ${targets.length} 个 IP 批量设置备注：${remark}`);
}

/**
 * 展示短暂的操作反馈条。
 * @author Silence
 * @created 2026-12-07
 */
function flashFeedback(msg: string): void {
  feedbackText.value = msg;
  window.setTimeout(() => {
    if (feedbackText.value === msg) {
      feedbackText.value = null;
    }
  }, 3500);
}

/**
 * 开始拖拽悬浮窗标题栏移动位置。
 * @author Silence
 * @created 2026-12-07
 */
function startDrag(event: MouseEvent): void {
  if (props.embedded || dockedBottom.value) return;
  if ((event.target as HTMLElement | null)?.closest("button, input, select")) {
    return;
  }
  event.preventDefault();
  dragState = {
    startX: event.clientX,
    startY: event.clientY,
    originX: posX.value,
    originY: posY.value,
  };
  window.addEventListener("mousemove", onDragMove);
  window.addEventListener("mouseup", onDragEnd);
}

function onDragMove(event: MouseEvent): void {
  if (!dragState) return;
  const nextX = dragState.originX + (event.clientX - dragState.startX);
  const nextY = dragState.originY + (event.clientY - dragState.startY);
  posX.value = Math.min(Math.max(8, nextX), Math.max(8, window.innerWidth - 280));
  posY.value = Math.min(Math.max(8, nextY), Math.max(8, window.innerHeight - 120));
}

function onDragEnd(): void {
  dragState = null;
  window.removeEventListener("mousemove", onDragMove);
  window.removeEventListener("mouseup", onDragEnd);
}

/**
 * 底部停靠模式下拖拽顶边手柄调整面板高度。
 * @author Silence
 * @created 2026-12-07
 */
function startDockResize(event: MouseEvent): void {
  event.preventDefault();
  resizeDockState = { startY: event.clientY, originH: dockedHeight.value };
  window.addEventListener("mousemove", onDockResizeMove);
  window.addEventListener("mouseup", onDockResizeEnd);
}

function onDockResizeMove(event: MouseEvent): void {
  if (!resizeDockState) return;
  const delta = resizeDockState.startY - event.clientY;
  dockedHeight.value = Math.min(
    Math.max(180, resizeDockState.originH + delta),
    Math.max(240, window.innerHeight - 100),
  );
}

function onDockResizeEnd(): void {
  resizeDockState = null;
  window.removeEventListener("mousemove", onDockResizeMove);
  window.removeEventListener("mouseup", onDockResizeEnd);
}

/**
 * 打开单行右键菜单（复制 IP / 复制 IP+归属地 / 备注 / 拉黑或解封）。
 * @author Silence
 * @created 2026-12-07
 */
function openRowMenu(event: MouseEvent, row: ExtractedIpRecord): void {
  event.preventDefault();
  const menuW = 190;
  const menuH = 160;
  const x = Math.min(event.clientX, Math.max(8, window.innerWidth - menuW - 8));
  const y = Math.min(event.clientY, Math.max(8, window.innerHeight - menuH - 8));
  rowMenu.value = { x, y, row };
}

function closeRowMenu(): void {
  rowMenu.value = null;
}

/**
 * 复制文本到剪贴板并给出提示。
 * @author Silence
 * @created 2026-12-07
 */
async function copyText(text: string, label: string): Promise<void> {
  closeRowMenu();
  try {
    await navigator.clipboard.writeText(text);
    flashFeedback(`已复制${label}：${text}`);
  } catch {
    flashFeedback("复制到剪贴板失败");
  }
}

/**
 * 保存 IP / 网段手动备注。
 * @author Silence
 * @created 2026-12-07
 */
async function saveIpRemark(ip: string, remark: string): Promise<void> {
  await setRemark(ip, remark);
  remarkTargetIp.value = null;
}

/**
 * 打开单条 IP 拉黑或解封的二次确认弹框。
 * @author Silence
 * @created 2026-12-07
 */
function requestIpAction(ip: string, mode: "ban" | "unban"): void {
  closeRowMenu();
  pendingIpAction.value = { kind: "single", ip, mode };
}

/**
 * 打开批量拉黑或批量解封的二次确认弹框。
 * @author Silence
 * @created 2026-12-07
 */
function requestBatchIpAction(mode: "ban" | "unban"): void {
  const targets = mode === "ban" ? selectedBannableIps.value : selectedUnbannableIps.value;
  if (targets.length === 0) return;
  pendingIpAction.value = { kind: "batch", ips: [...targets], mode };
}

/**
 * 在二次确认弹框确认后执行单条或批量拉黑/解封，并更新本地黑名单集合。
 * @author Silence
 * @created 2026-12-07
 */
async function confirmIpAction(): Promise<void> {
  const handle = banHandle.value;
  const action = pendingIpAction.value;
  pendingIpAction.value = null;
  if (!action) return;
  if (!handle) {
    flashFeedback("未检测到活跃终端，无法执行防火墙操作");
    return;
  }
  try {
    if (action.kind === "single") {
      const snap =
        action.mode === "ban" ? await hostBlacklistBan(handle, action.ip) : await hostBlacklistUnban(handle, action.ip);
      blacklistedIps.value = new Set(snap.entries.map((e) => e.ip.trim().replace(/^::ffff:/i, "")));
      flashFeedback(
        action.mode === "ban" ? `已将 ${action.ip} 加入当前主机防火墙黑名单` : `已从防火墙黑名单解封 ${action.ip}`,
      );
    } else if (action.mode === "ban") {
      const snap = await hostBlacklistBanBatch(handle, action.ips);
      blacklistedIps.value = new Set(snap.entries.map((e) => e.ip.trim().replace(/^::ffff:/i, "")));
      selectedIps.value = [];
      flashFeedback(`已批量将 ${action.ips.length} 个 IP 加入防火墙黑名单`);
    } else {
      let snap = null;
      for (const ip of action.ips) {
        snap = await hostBlacklistUnban(handle, ip);
      }
      if (snap) {
        blacklistedIps.value = new Set(snap.entries.map((e) => e.ip.trim().replace(/^::ffff:/i, "")));
      }
      selectedIps.value = [];
      flashFeedback(`已批量解封 ${action.ips.length} 个 IP`);
    }
  } catch (err) {
    flashFeedback(
      `${action.mode === "ban" ? "拉黑" : "解封"}失败：${err instanceof Error ? err.message : String(err)}`,
    );
  }
}

/**
 * 根据 HTTP 状态码返回颜色样式类。
 * @author Silence
 * @created 2026-12-07
 */
function statusClass(status: string): string {
  if (status.startsWith("2")) return "text-emerald-500";
  if (status.startsWith("3")) return "text-sky-500";
  if (status.startsWith("4")) return "text-amber-500";
  if (status.startsWith("5")) return "text-destructive";
  return "text-muted-foreground";
}

/**
 * 弹出为真正的操作系统级外部独立窗口：弹出前保存完整历史记录快照供独立窗口继承。
 * @author Silence
 * @created 2026-12-07
 */
async function popOutToOsWindow(): Promise<void> {
  const handle = targetHandle.value ?? activeTerminalTab.value?.handle ?? "";
  saveExtractorSnapshot();
  const opened = await openDetachedWindow({
    kind: "ip-extractor",
    key: handle || "all",
    title: `终端实时 IP 提取 · ${targetTitle.value}`,
    params: { handle },
    width: 860,
    height: 520,
  });
  if (opened) {
    close();
  }
}

onMounted(() => {
  window.addEventListener("click", closeRowMenu);
  if (props.embedded) {
    restoreExtractorSnapshot();
    open(props.initialHandle ?? null);
    if (!props.initialHandle) {
      listenAllTerminals.value = true;
    }
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("click", closeRowMenu);
  onDragEnd();
  onDockResizeEnd();
});
</script>

<template>
  <Teleport to="body" :disabled="embedded || dockedBottom">
    <section
      v-if="visible || embedded"
      :class="
        embedded
          ? 'flex min-h-0 flex-1 flex-col overflow-hidden bg-background'
          : dockedBottom
            ? 'order-3 flex shrink-0 flex-col overflow-hidden border-t border-border bg-card'
            : 'fixed z-40 flex h-[420px] w-[720px] min-h-60 min-w-[440px] max-w-[96vw] resize flex-col overflow-hidden rounded-lg border border-border bg-card shadow-2xl'
      "
      :style="
        embedded ? undefined : dockedBottom ? { height: `${dockedHeight}px` } : { left: `${posX}px`, top: `${posY}px` }
      "
    >
      <!-- 底部停靠模式顶部拖拽调高手柄 -->
      <div
        v-if="!embedded && dockedBottom"
        class="h-1.5 shrink-0 cursor-ns-resize bg-transparent transition-colors hover:bg-primary/40"
        title="上下拖拽调整底部面板高度"
        @mousedown="startDockResize"
      />

      <header
        class="flex shrink-0 items-center gap-2 border-b border-border bg-muted/40 px-3 py-1.5 text-xs select-none"
        :class="embedded || dockedBottom ? '' : 'cursor-move'"
        @mousedown="startDrag"
      >
        <Radar :size="14" class="shrink-0 text-primary" />
        <span class="font-semibold">终端实时 IP 提取</span>
        <span
          class="inline-flex items-center gap-1 rounded px-1.5 py-0.5 text-[10px]"
          :class="paused ? 'bg-amber-500/15 text-amber-500' : 'bg-emerald-500/15 text-emerald-500'"
        >
          <span class="size-1.5 rounded-full" :class="paused ? 'bg-amber-500' : 'animate-pulse bg-emerald-500'" />
          {{ paused ? "已暂停" : "实时监控中" }}
        </span>
        <span class="min-w-0 flex-1 truncate text-[11px] text-muted-foreground" :title="targetTitle">
          · {{ targetTitle }}
        </span>
        <button
          type="button"
          class="grid size-6 cursor-pointer place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
          :title="paused ? '继续采集' : '暂停采集'"
          @click="paused = !paused"
        >
          <Play v-if="paused" :size="12" />
          <Pause v-else :size="12" />
        </button>
        <button
          type="button"
          class="grid size-6 cursor-pointer place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
          title="清空列表"
          @click="clear()"
        >
          <Trash2 :size="12" />
        </button>
        <button
          v-if="!embedded"
          type="button"
          class="grid size-6 cursor-pointer place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
          :title="dockedBottom ? '还原为浮动窗口' : '停靠到窗口底部'"
          @click="dockedBottom = !dockedBottom"
        >
          <PictureInPicture2 v-if="dockedBottom" :size="12" />
          <PanelBottom v-else :size="12" />
        </button>
        <button
          v-if="!embedded"
          type="button"
          class="grid size-6 cursor-pointer place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
          title="弹出到软件外部独立窗口（保留历史记录并实时同步）"
          @click="popOutToOsWindow()"
        >
          <ExternalLink :size="12" />
        </button>
        <button
          v-if="!embedded"
          type="button"
          class="grid size-6 cursor-pointer place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
          title="关闭"
          @click="close()"
        >
          <X :size="13" />
        </button>
      </header>

      <div class="flex shrink-0 flex-wrap items-center gap-2 border-b border-border/70 px-3 py-1.5 text-[11px]">
        <label class="relative flex min-w-36 flex-1 items-center">
          <Search :size="11" class="pointer-events-none absolute left-2 text-muted-foreground" />
          <input
            v-model="keyword"
            type="text"
            placeholder="过滤 IP / 归属地 / 接口 / UA..."
            class="h-6 w-full rounded border border-input bg-background pr-2 pl-6 text-[11px] outline-none focus:border-primary"
          />
        </label>
        <select
          v-model="sortBy"
          class="h-6 rounded border border-input bg-background px-1.5 text-[11px] outline-none focus:border-primary"
        >
          <option value="recent">按最近出现</option>
          <option value="count">按出现次数</option>
        </select>
        <label class="inline-flex cursor-pointer items-center gap-1 text-muted-foreground select-none">
          <input v-model="excludePrivate" type="checkbox" class="size-3 accent-primary" />
          排除内网/127
        </label>
        <label class="inline-flex cursor-pointer items-center gap-1 text-muted-foreground select-none">
          <input v-model="listenAllTerminals" type="checkbox" class="size-3 accent-primary" />
          监听全部终端
        </label>
        <span class="text-[10px] text-muted-foreground tabular-nums">
          {{ displayedRecords.length }} IP · {{ totalMatchedLines }} 行
        </span>
      </div>

      <p v-if="feedbackText" class="shrink-0 bg-primary/10 px-3 py-1 text-[11px] text-primary">
        {{ feedbackText }}
      </p>

      <!-- 多选批量操作栏（批量备注 / 批量拉黑 / 批量解封） -->
      <div
        v-if="selectedIps.length > 0"
        class="flex shrink-0 flex-wrap items-center gap-2 border-b border-primary/30 bg-primary/10 px-3 py-1 text-[11px]"
      >
        <span class="font-medium text-primary">已勾选 {{ selectedIps.length }} 个 IP</span>
        <button
          type="button"
          class="inline-flex cursor-pointer items-center gap-1 rounded border border-primary/40 bg-background px-2 py-0.5 text-[11px] text-primary hover:bg-primary/10"
          @click="
            batchRemarkInput = '';
            batchRemarkOpen = true;
          "
        >
          <Pencil :size="10" />
          批量备注
        </button>
        <button
          v-if="selectedBannableIps.length > 0"
          type="button"
          class="inline-flex cursor-pointer items-center gap-1 rounded bg-destructive px-2 py-0.5 text-[11px] text-destructive-foreground hover:bg-destructive/90"
          @click="requestBatchIpAction('ban')"
        >
          <Ban :size="10" />
          批量拉黑（{{ selectedBannableIps.length }}）
        </button>
        <button
          v-if="selectedUnbannableIps.length > 0"
          type="button"
          class="inline-flex cursor-pointer items-center gap-1 rounded border border-amber-500/40 bg-amber-500/15 px-2 py-0.5 text-[11px] text-amber-500 hover:bg-amber-500/25"
          @click="requestBatchIpAction('unban')"
        >
          <ShieldCheck :size="10" />
          批量解封（{{ selectedUnbannableIps.length }}）
        </button>
        <button
          type="button"
          class="ml-auto cursor-pointer rounded border border-border bg-background px-2 py-0.5 text-[11px] text-muted-foreground hover:bg-accent"
          @click="selectedIps = []"
        >
          取消选择
        </button>
      </div>

      <div class="min-h-0 flex-1 overflow-auto">
        <table :class="TABLE.page.table" aria-label="终端实时提取的 IP 列表">
          <thead :class="TABLE.page.head">
            <tr :class="TABLE.page.headRow">
              <th class="w-8 text-center" :class="TABLE.page.headCell">
                <input
                  type="checkbox"
                  class="size-3 cursor-pointer accent-primary"
                  :checked="allDisplayedSelected"
                  :disabled="displayedRecords.length === 0"
                  title="全选 / 取消全选当前列表"
                  @change="toggleSelectAllIps()"
                />
              </th>
              <th class="w-32 text-left" :class="TABLE.page.headCell">IP</th>
              <th class="w-52 text-left" :class="TABLE.page.headCell">归属地</th>
              <th class="w-14 text-right" :class="TABLE.page.headCell">次数</th>
              <th class="w-20 text-left" :class="TABLE.page.headCell">最近</th>
              <th class="text-left" :class="TABLE.page.headCell">最近请求 / 日志（右键可复制/拉黑/解封）</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="row in displayedRecords"
              :key="row.ip"
              :class="rowClass('page')"
              @contextmenu="openRowMenu($event, row)"
            >
              <td class="text-center" :class="TABLE.page.cell">
                <input
                  type="checkbox"
                  class="size-3 cursor-pointer accent-primary"
                  :checked="selectedIps.includes(row.ip)"
                  @change="toggleSelectIp(row.ip)"
                />
              </td>
              <td
                class="truncate font-mono text-xs"
                :class="[
                  TABLE.page.cell,
                  highlightBlacklistedIpRed && isIpBlacklisted(row.ip) ? 'font-semibold text-destructive' : '',
                ]"
                :title="row.ip"
              >
                {{ row.ip }}
              </td>
              <td class="truncate text-xs" :class="TABLE.page.cell" :title="`${locationOf(row.ip)}（点击备注归属地）`">
                <span class="inline-flex max-w-full items-center gap-1">
                  <button
                    type="button"
                    class="min-w-0 cursor-pointer truncate text-left hover:underline"
                    :class="hasRemark(row.ip) ? 'font-medium text-primary' : 'text-muted-foreground'"
                    @click="remarkTargetIp = row.ip"
                  >
                    {{ locationOf(row.ip) }}
                  </button>
                  <button
                    type="button"
                    class="shrink-0 cursor-pointer text-muted-foreground/60 hover:text-foreground"
                    title="备注归属地 / IP 段"
                    @click="remarkTargetIp = row.ip"
                  >
                    <Pencil :size="10" />
                  </button>
                  <button
                    v-if="!row.isPrivate && isIpBlacklisted(row.ip)"
                    type="button"
                    class="shrink-0 cursor-pointer text-emerald-500 hover:text-amber-500"
                    title="已拉黑（点击可解封）"
                    @click="requestIpAction(row.ip, 'unban')"
                  >
                    <ShieldCheck :size="11" />
                  </button>
                  <button
                    v-else-if="!row.isPrivate"
                    type="button"
                    class="shrink-0 cursor-pointer text-destructive/70 hover:text-destructive"
                    title="拉黑该 IP"
                    @click="requestIpAction(row.ip, 'ban')"
                  >
                    <Ban :size="10" />
                  </button>
                </span>
              </td>
              <td class="text-right font-mono text-xs font-semibold tabular-nums" :class="TABLE.page.cell">
                {{ row.count }}
              </td>
              <td
                class="truncate font-mono text-[11px] text-muted-foreground"
                :class="TABLE.page.cell"
                :title="row.lastSeenAt"
              >
                {{ row.lastSeenAt.slice(11) }}
              </td>
              <td
                class="max-w-0 truncate font-mono text-[11px] text-muted-foreground"
                :class="TABLE.page.cell"
                :title="
                  row.lastUserAgent
                    ? `${row.lastMethod} ${row.lastPath} (${row.lastStatus})\nUA: ${row.lastUserAgent}`
                    : row.lastLine
                "
              >
                <template v-if="row.lastPath">
                  <span class="mr-1 font-semibold text-foreground">{{ row.lastMethod }}</span>
                  <span v-if="row.lastStatus" class="mr-1 font-semibold" :class="statusClass(row.lastStatus)">
                    {{ row.lastStatus }}
                  </span>
                  <span>{{ row.lastPath }}</span>
                </template>
                <template v-else>{{ row.lastLine }}</template>
              </td>
            </tr>
            <tr v-if="displayedRecords.length === 0">
              <td colspan="6" :class="TABLE.page.emptyCell">
                等待终端或网站日志输出含 IP 的内容（如在终端执行
                <code class="font-mono">tail -f /var/log/nginx/access.log</code>）
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <!-- 行右键菜单 -->
    <div
      v-if="rowMenu"
      class="fixed z-50 w-48 rounded-md border border-border bg-popover p-1 text-xs shadow-xl"
      :style="{ left: `${rowMenu.x}px`, top: `${rowMenu.y}px` }"
      @click.stop
    >
      <button
        type="button"
        class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-accent"
        @click="copyText(rowMenu.row.ip, ' IP')"
      >
        <Copy :size="12" class="text-muted-foreground" />
        <span>复制 IP</span>
      </button>
      <button
        type="button"
        class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-accent"
        @click="copyText(`${rowMenu.row.ip} ${locationOf(rowMenu.row.ip)}`, ' IP + 归属地')"
      >
        <Copy :size="12" class="text-muted-foreground" />
        <span>复制 IP + 归属地</span>
      </button>
      <button
        type="button"
        class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-accent"
        @click="
          remarkTargetIp = rowMenu.row.ip;
          closeRowMenu();
        "
      >
        <Pencil :size="12" class="text-muted-foreground" />
        <span>备注归属地 / IP 段</span>
      </button>
      <div v-if="!rowMenu.row.isPrivate" class="my-1 h-px bg-border" />
      <button
        v-if="!rowMenu.row.isPrivate && isIpBlacklisted(rowMenu.row.ip)"
        type="button"
        class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left text-amber-500 hover:bg-amber-500/10"
        @click="requestIpAction(rowMenu.row.ip, 'unban')"
      >
        <ShieldCheck :size="12" />
        <span>解封该 IP</span>
      </button>
      <button
        v-else-if="!rowMenu.row.isPrivate"
        type="button"
        class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left text-destructive hover:bg-destructive/10"
        @click="requestIpAction(rowMenu.row.ip, 'ban')"
      >
        <Ban :size="12" />
        <span>拉黑该 IP</span>
      </button>
    </div>

    <IpRemarkModal
      :ip="remarkTargetIp"
      :current-remark="remarkTargetIp ? remarkOf(remarkTargetIp) : ''"
      :current-location="remarkTargetIp ? locationOf(remarkTargetIp) : ''"
      @close="remarkTargetIp = null"
      @save="saveIpRemark"
    />

    <!-- 批量备注弹窗 -->
    <div
      v-if="batchRemarkOpen"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-[1px]"
      @click.self="batchRemarkOpen = false"
    >
      <div class="w-full max-w-md rounded-lg border border-border bg-card p-4 shadow-2xl">
        <div class="mb-2 flex items-center gap-2 text-sm font-semibold">
          <Pencil :size="14" class="text-primary" />
          <span>批量备注已选的 {{ selectedIps.length }} 个 IP</span>
        </div>
        <p class="mb-2 text-[11px] text-muted-foreground">输入的备注将统一保存并追加显示在这些 IP 的归属地之后：</p>
        <input
          v-model="batchRemarkInput"
          type="text"
          placeholder="例如：恶意扫描源 / 合作方节点"
          class="mb-4 h-8 w-full rounded-md border border-input bg-background px-2.5 text-xs outline-none focus:border-primary"
          @keydown.enter.prevent="confirmBatchRemark()"
        />
        <div class="flex justify-end gap-2">
          <button
            type="button"
            class="cursor-pointer rounded-md border border-border bg-background px-3 py-1.5 text-xs text-muted-foreground hover:bg-accent"
            @click="batchRemarkOpen = false"
          >
            取消
          </button>
          <button
            type="button"
            class="cursor-pointer rounded-md bg-primary px-3 py-1.5 text-xs font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
            :disabled="!batchRemarkInput.trim()"
            @click="confirmBatchRemark()"
          >
            确认批量备注
          </button>
        </div>
      </div>
    </div>

    <!-- 单条 / 批量拉黑与解封二次确认弹框 -->
    <div
      v-if="pendingIpAction"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-[1px]"
      @click.self="pendingIpAction = null"
    >
      <div class="w-full max-w-md rounded-lg border border-border bg-card p-4 shadow-2xl">
        <div
          class="mb-2 flex items-center gap-2 text-sm font-semibold"
          :class="pendingIpAction.mode === 'ban' ? 'text-destructive' : 'text-amber-500'"
        >
          <Ban v-if="pendingIpAction.mode === 'ban'" :size="15" />
          <ShieldCheck v-else :size="15" />
          <span>
            {{
              pendingIpAction.kind === "single"
                ? pendingIpAction.mode === "ban"
                  ? "确认拉黑该 IP"
                  : "确认解封该 IP"
                : pendingIpAction.mode === "ban"
                  ? `确认批量拉黑 ${pendingIpAction.ips.length} 个 IP`
                  : `确认批量解封 ${pendingIpAction.ips.length} 个 IP`
            }}
          </span>
        </div>
        <p v-if="pendingIpAction.kind === 'single'" class="mb-2 text-xs leading-relaxed text-foreground">
          {{ pendingIpAction.mode === "ban" ? "确定将 IP" : "确定从防火墙黑名单中解封 IP" }}
          <code class="mx-1 rounded bg-muted px-1.5 py-0.5 font-mono font-semibold">{{ pendingIpAction.ip }}</code>
          （{{ locationOf(pendingIpAction.ip) }}）{{ pendingIpAction.mode === "ban" ? "加入防火墙黑名单吗？" : "吗？" }}
        </p>
        <div v-else class="mb-2 max-h-32 overflow-auto rounded bg-muted/40 p-2 font-mono text-[11px]">
          <div v-for="ip in pendingIpAction.ips" :key="ip" class="truncate">
            {{ ip }} <span class="font-sans text-muted-foreground">({{ locationOf(ip) }})</span>
          </div>
        </div>
        <p
          v-if="pendingIpAction.mode === 'ban'"
          class="mb-4 rounded border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-amber-500"
        >
          注意：请确认不要误封自己当前的 SSH 登录出口 IP。
        </p>
        <div class="flex justify-end gap-2">
          <button
            type="button"
            class="cursor-pointer rounded-md border border-border bg-background px-3 py-1.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
            @click="pendingIpAction = null"
          >
            取消
          </button>
          <button
            type="button"
            class="cursor-pointer rounded-md px-3 py-1.5 text-xs font-medium"
            :class="
              pendingIpAction.mode === 'ban'
                ? 'bg-destructive text-destructive-foreground hover:bg-destructive/90'
                : 'bg-primary text-primary-foreground hover:bg-primary/90'
            "
            @click="confirmIpAction"
          >
            {{
              pendingIpAction.kind === "single"
                ? pendingIpAction.mode === "ban"
                  ? "确认拉黑"
                  : "确认解封"
                : pendingIpAction.mode === "ban"
                  ? "确认批量拉黑"
                  : "确认批量解封"
            }}
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
