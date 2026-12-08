<script setup lang="ts">
/**
 * Pages and terminal screens stay mounted across tab switches. The terminal workspace keeps its
 * hosts outside its layout tree, so splitting or moving a pane cannot discard the screen's history.
 */
import { CircleAlert, PanelBottom, RotateCw, X } from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { useI18n } from "vue-i18n";

import BatchPanel from "@/components/batch/BatchPanel.vue";
import CustomCommandsPage from "@/components/commands/CustomCommandsPage.vue";
import ContainerPane from "@/components/container/ContainerPane.vue";
import FileBrowser from "@/components/files/FileBrowser.vue";
import FileSearchPage from "@/components/inspect/FileSearchPage.vue";
import HostPage from "@/components/inspect/HostPage.vue";
import HostSecurityPage from "@/components/inspect/HostSecurityPage.vue";
import NetworkReport from "@/components/inspect/NetworkReport.vue";
import ProcessTable from "@/components/inspect/ProcessTable.vue";
import SystemReport from "@/components/inspect/SystemReport.vue";
import WebLogViewerPage from "@/components/inspect/WebLogViewerPage.vue";
import KubernetesPane from "@/components/k8s/KubernetesPane.vue";
import SettingsPage from "@/components/settings/SettingsPage.vue";
import VmwarePane from "@/components/vmware/VmwarePane.vue";
import TabStrip from "@/components/workspace/TabStrip.vue";
import TerminalIpExtractorWindow from "@/components/terminal/TerminalIpExtractorWindow.vue";
import TerminalWorkspace from "@/components/workspace/TerminalWorkspace.vue";
import { describeShellError } from "@/i18n/errors";
import { useHostBandwidth } from "@/lib/monitor/bandwidthConfig";
import { restoreExtractorSnapshot, useTerminalIpExtractor } from "@/lib/terminal/terminalIpExtractor";
import { cn } from "@/lib/utils";
import { type ReattachPayload, onReattachRequest } from "@/lib/workspace/detachedDockChannel";
import {
  dockTab,
  floatTab,
  floatingTabStyle,
  focusFloatingTab,
  isTabFloating,
  pruneFloatingTabs,
  startDragFloatingTab,
} from "@/lib/workspace/useFloatingTabs";
import { usePreferencesStore } from "@/stores/preferences";
import { type FilesTab, type TerminalTab, type WorkspaceTab, useTerminalsStore } from "@/stores/terminals";
import type { TerminalPanelPlacement } from "@/types/app";

const { t } = useI18n();
const preferences = usePreferencesStore();
const terminals = useTerminalsStore();
// [custom] 常用命令固定到底部停靠面板状态与拖拽高度
const { commandsDockedBottom, setCommandsDockedBottom, hideSessionEndpoint } = useHostBandwidth();
const ipExtractor = useTerminalIpExtractor();
const dockedCommandsHeight = ref(280);
let commandsResizeState: { startY: number; originH: number } | null = null;
let stopReattachListener: (() => void) | null = null;

/**
 * [custom] 接收外部独立窗口发送的“返回主窗口（标签 / 悬浮 / 底部停靠）”指令并无缝还原视图。
 * @author Silence
 * @created 2026-12-08
 */
async function handleExternalReattach(payload: ReattachPayload): Promise<void> {
  const resolveSession = () => {
    if (payload.handle) {
      const byHandle = terminals.terminalTabs.find((t) => t.handle === payload.handle);
      if (byHandle) return byHandle.session;
    }
    if (payload.sessionId) {
      const byId = terminals.terminalTabs.find((t) => t.session.id === payload.sessionId);
      if (byId) return byId.session;
    }
    return terminals.terminalTabs[0]?.session ?? null;
  };

  if (payload.kind === "ip-extractor") {
    restoreExtractorSnapshot();
    ipExtractor.dockedBottom.value = payload.target === "bottom";
    ipExtractor.open(payload.handle || null);
    return;
  }

  if (payload.kind === "commands") {
    if (payload.target === "bottom") {
      setCommandsDockedBottom(true);
      return;
    }
    const targetSession = resolveSession();
    if (targetSession) {
      terminals.openInspect("commands", targetSession);
      if (payload.target === "float" && terminals.activeTabId) {
        floatTab(terminals.activeTabId);
      }
    }
    return;
  }

  if (payload.kind === "files" && payload.handle) {
    const tabId = await terminals.reattachFilesFromExternal(
      payload.handle,
      payload.sessionId ?? "",
      payload.path ?? "",
      payload.target === "bottom" ? "bottom" : "tab",
    );
    if (payload.target === "float" && tabId) {
      floatTab(tabId);
    }
    return;
  }

  if (payload.kind === "terminal" && payload.handle) {
    const tabId = terminals.reattachTerminalFromExternal(payload.handle);
    if (payload.target === "float" && tabId) {
      floatTab(tabId);
    }
    return;
  }

  if (payload.kind === "security") {
    const targetSession = resolveSession();
    if (targetSession) {
      terminals.openInspect("security", targetSession);
      if (payload.target === "float" && terminals.activeTabId) {
        floatTab(terminals.activeTabId);
      }
    }
    return;
  }

  if (payload.kind === "connections" || payload.kind === "web-logs") {
    const targetSession = resolveSession();
    if (targetSession) {
      terminals.openInspect("network", targetSession);
    }
  }
}

onMounted(() => {
  stopReattachListener = onReattachRequest((payload) => {
    void handleExternalReattach(payload);
  });
});

/**
 * [custom] 拖拽底部固定常用命令面板顶部手柄调整高度。
 * @author Silence
 * @created 2026-12-08
 */
function startResizeDockedCommands(event: MouseEvent): void {
  event.preventDefault();
  commandsResizeState = { startY: event.clientY, originH: dockedCommandsHeight.value };
  window.addEventListener("mousemove", onResizeDockedCommandsMove);
  window.addEventListener("mouseup", onResizeDockedCommandsEnd);
}

function onResizeDockedCommandsMove(event: MouseEvent): void {
  if (!commandsResizeState) return;
  const delta = commandsResizeState.startY - event.clientY;
  dockedCommandsHeight.value = Math.min(
    Math.max(180, commandsResizeState.originH + delta),
    Math.max(260, window.innerHeight - 140),
  );
}

function onResizeDockedCommandsEnd(): void {
  commandsResizeState = null;
  window.removeEventListener("mousemove", onResizeDockedCommandsMove);
  window.removeEventListener("mouseup", onResizeDockedCommandsEnd);
}

onBeforeUnmount(() => {
  onResizeDockedCommandsEnd();
  stopReattachListener?.();
  stopReattachListener = null;
});
const pages = computed(() => terminals.tabs.filter((tab) => tab.kind !== "terminal"));
const vertical = computed(() => preferences.tabPlacement === "left" || preferences.tabPlacement === "right");
const stripInWorkspace = computed(() => preferences.tabPlacement !== "titleBar");
const atEnd = computed(() => preferences.tabPlacement === "bottom" || preferences.tabPlacement === "right");

function filesTabOwner(tab: FilesTab): TerminalTab | null {
  return (
    terminals.terminalTabs.find(
      (candidate) => candidate.session.id === tab.session.id && terminals.effectivePlacement(candidate) === "tab",
    ) ?? null
  );
}

function filesTabPlacement(tab: FilesTab): TerminalPanelPlacement | undefined {
  return filesTabOwner(tab) === null ? undefined : "tab";
}

function chooseFilesTabPlacement(tab: FilesTab, placement: TerminalPanelPlacement): void {
  const owner = filesTabOwner(tab);
  if (owner) {
    void terminals.changeTabPanelPlacement(owner, placement, { remember: true, openDock: placement !== "tab" });
  }
}

function translate(key: string, params?: Record<string, string>): string {
  return params ? t(key, params) : t(key);
}

// [custom] 同步清理已关闭标签页的浮动窗口记录
watch(
  () => terminals.tabs.map((tab) => tab.id),
  (ids) => pruneFloatingTabs(new Set(ids)),
);

/** 当前处于独立浮动状态的终端标签（若存在）。 */
const floatingTerminalTab = computed(() => terminals.terminalTabs.find((tab) => isTabFloating(tab.id)) ?? null);

/**
 * 获取浮动窗口标题栏显示的标签页标题。
 * @author Silence
 * @created 2026-12-07
 */
function floatingTitle(tab: WorkspaceTab): string {
  if (tab.kind === "inspect") {
    const hostTag = hideSessionEndpoint.value
      ? tab.session.name || "主机"
      : tab.session.name && tab.session.name !== tab.session.host
        ? `${tab.session.name} (${tab.session.host})`
        : tab.session.host;
    if (tab.view === "security") return `安全运维 · ${hostTag}`;
    if (tab.view === "commands") return `常用命令 · ${hostTag}`;
    if (tab.view === "weblogs") return `网站日志 · ${hostTag}`;
    if (tab.view === "filesearch") return `文件搜索 · ${hostTag}`;
    if (tab.view === "system") return `${t("inspect.system.title")} · ${hostTag}`;
    if (tab.view === "processes") return `${t("inspect.processes.title")} · ${hostTag}`;
    return `${t("inspect.network.title")} · ${hostTag}`;
  }
  if (tab.kind === "settings") return t("settings.title");
  if (tab.kind === "batch") return t("batch.title");
  if (tab.kind === "terminal" || tab.kind === "files") return tab.session.name;
  return tab.kind;
}
</script>

<template>
  <section :class="cn('flex min-h-0 min-w-0 flex-1', vertical ? 'flex-row' : 'flex-col')">
    <TabStrip v-if="stripInWorkspace" />
    <div
      v-show="terminals.activeTab?.kind === 'terminal' || floatingTerminalTab !== null"
      :class="
        floatingTerminalTab
          ? 'fixed flex min-h-64 min-w-96 resize flex-col overflow-hidden rounded-lg border border-border bg-background shadow-2xl'
          : cn('flex min-h-0 min-w-0 flex-1 flex-col', atEnd ? 'order-1' : 'order-2')
      "
      :style="floatingTerminalTab ? floatingTabStyle(floatingTerminalTab.id) : undefined"
      @mousedown="floatingTerminalTab && focusFloatingTab(floatingTerminalTab.id)"
    >
      <div
        v-if="floatingTerminalTab"
        class="flex shrink-0 cursor-move items-center gap-2 border-b border-border bg-card/70 px-3 py-1.5 text-xs select-none"
        @mousedown="startDragFloatingTab(floatingTerminalTab.id, $event)"
      >
        <span class="min-w-0 flex-1 truncate font-medium">{{ floatingTitle(floatingTerminalTab) }}</span>
        <button
          type="button"
          class="grid size-5 place-items-center rounded-sm text-muted-foreground hover:bg-accent hover:text-foreground"
          title="停靠回标签栏"
          @click="dockTab(floatingTerminalTab.id)"
        >
          <PanelBottom :size="12" />
        </button>
        <button
          type="button"
          class="grid size-5 place-items-center rounded-sm text-muted-foreground hover:bg-accent hover:text-foreground"
          title="关闭"
          @click="terminals.closeTab(floatingTerminalTab.id)"
        >
          <X :size="12" />
        </button>
      </div>
      <TerminalWorkspace class="min-h-0 flex-1" />
    </div>

    <div
      v-for="tab in pages"
      v-show="tab.id === terminals.activeTabId || isTabFloating(tab.id)"
      :key="tab.id"
      data-tab-pane
      :data-tab-id="tab.id"
      :data-active="tab.id === terminals.activeTabId || isTabFloating(tab.id)"
      :class="
        isTabFloating(tab.id)
          ? 'fixed flex min-h-64 min-w-96 resize flex-col overflow-hidden rounded-lg border border-border bg-background shadow-2xl'
          : cn('flex min-h-0 min-w-0 flex-1 flex-col', atEnd ? 'order-1' : 'order-2')
      "
      :style="floatingTabStyle(tab.id)"
      @mousedown="isTabFloating(tab.id) && focusFloatingTab(tab.id)"
    >
      <div
        v-if="isTabFloating(tab.id)"
        class="flex shrink-0 cursor-move items-center gap-2 border-b border-border bg-card/70 px-3 py-1.5 text-xs select-none"
        @mousedown="startDragFloatingTab(tab.id, $event)"
      >
        <span class="min-w-0 flex-1 truncate font-medium">{{ floatingTitle(tab) }}</span>
        <button
          type="button"
          class="grid size-5 place-items-center rounded-sm text-muted-foreground hover:bg-accent hover:text-foreground"
          title="停靠回标签栏"
          @click="dockTab(tab.id)"
        >
          <PanelBottom :size="12" />
        </button>
        <button
          type="button"
          class="grid size-5 place-items-center rounded-sm text-muted-foreground hover:bg-accent hover:text-foreground"
          title="关闭"
          @click="terminals.closeTab(tab.id)"
        >
          <X :size="12" />
        </button>
      </div>
      <template v-if="tab.kind === 'files'">
        <FileBrowser
          v-if="tab.handle"
          :handle="tab.handle"
          :protocol="tab.session.protocol"
          :packed-transfers="tab.packed"
          :panel-placement="filesTabPlacement(tab)"
          class="min-h-0 flex-1"
          @choose-panel-placement="chooseFilesTabPlacement(tab, $event)"
        />
        <div v-else class="flex min-h-0 flex-1 flex-col items-center justify-center gap-2 p-6 text-center">
          <CircleAlert :size="18" class="text-destructive" />
          <p class="text-xs text-muted-foreground">{{ t("files.tab.failedTitle") }}</p>
        </div>
        <footer
          v-if="tab.status === 'failed'"
          class="shrink-0 border-t border-destructive/40 bg-destructive/10 px-4 py-2"
        >
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="min-w-0">
              <p v-if="tab.failure" class="text-xs">{{ describeShellError(translate, tab.failure).message }}</p>
              <p v-if="tab.failure" class="font-mono text-[11px] text-muted-foreground">
                {{ describeShellError(translate, tab.failure).code }}
              </p>
            </div>
            <button
              v-if="tab.handle === null"
              type="button"
              class="flex items-center gap-1.5 rounded-md border border-border px-2 py-1 text-xs hover:bg-accent"
              @click="terminals.reconnect(tab.id)"
            >
              <RotateCw :size="12" />
              {{ t("files.tab.retry") }}
            </button>
          </div>
        </footer>
      </template>

      <HostPage v-else-if="tab.kind === 'inspect'" :session="tab.session" :active="tab.id === terminals.activeTabId">
        <template #default="{ live }">
          <SystemReport v-if="tab.view === 'system'" :live="live" />
          <ProcessTable v-else-if="tab.view === 'processes'" :active="tab.id === terminals.activeTabId" />
          <!-- [custom] 安全运维、常用命令、网站日志与文件内容搜索板块 -->
          <HostSecurityPage
            v-else-if="tab.view === 'security'"
            :live="live"
            :active="tab.id === terminals.activeTabId"
          />
          <CustomCommandsPage v-else-if="tab.view === 'commands'" />
          <WebLogViewerPage
            v-else-if="tab.view === 'weblogs'"
            :live="live"
            :active="tab.id === terminals.activeTabId"
          />
          <FileSearchPage
            v-else-if="tab.view === 'filesearch'"
            :live="live"
            :active="tab.id === terminals.activeTabId"
            :session="tab.session"
          />
          <NetworkReport v-else :live="live" :active="tab.id === terminals.activeTabId" />
        </template>
      </HostPage>
      <SettingsPage v-else-if="tab.kind === 'settings'" />
      <BatchPanel v-else-if="tab.kind === 'batch'" />
      <ContainerPane v-else-if="tab.kind === 'container'" :tab="tab" :active="tab.id === terminals.activeTabId" />
      <KubernetesPane v-else-if="tab.kind === 'kubernetes'" :tab="tab" :active="tab.id === terminals.activeTabId" />
      <VmwarePane v-else-if="tab.kind === 'vmware'" :tab="tab" :active="tab.id === terminals.activeTabId" />
    </div>

    <!-- [custom] 常用命令底部固定停靠面板 -->
    <section
      v-if="commandsDockedBottom"
      class="order-3 flex shrink-0 flex-col overflow-hidden border-t border-border bg-card"
      :style="{ height: `${dockedCommandsHeight}px` }"
    >
      <div
        class="h-1.5 shrink-0 cursor-ns-resize bg-transparent transition-colors hover:bg-primary/40"
        title="上下拖拽调整底部常用命令面板高度"
        @mousedown="startResizeDockedCommands"
      />
      <header
        class="flex shrink-0 items-center justify-between border-b border-border bg-muted/40 px-3 py-1 text-xs select-none"
      >
        <span class="font-medium">常用命令（已固定到底部）</span>
        <button
          type="button"
          class="grid size-5 cursor-pointer place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
          title="关闭底部固定常用命令"
          @click="setCommandsDockedBottom(false)"
        >
          <X :size="12" />
        </button>
      </header>
      <div class="flex min-h-0 flex-1 flex-col overflow-hidden p-2">
        <CustomCommandsPage docked />
      </div>
    </section>

    <!-- [custom] 终端实时日志 IP 提取与归属地悬浮窗 -->
    <TerminalIpExtractorWindow />
  </section>
</template>
