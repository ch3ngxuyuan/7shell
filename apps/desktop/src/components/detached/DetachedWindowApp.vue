<script setup lang="ts">
/**
 * 操作系统级外部独立窗口统一外壳：
 * 当 URL 带有 `?detached=<kind>` 时由 `main.ts` 直接挂载，不加载完整主窗口侧边栏与解锁屏，
 * 自动同步用户明暗主题，提供顶部置顶开关，并按类型渲染对应独立功能视图。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { ArrowLeftToLine, PanelBottom, PictureInPicture2, Pin, PinOff } from "@lucide/vue";
import { computed, onMounted, ref } from "vue";

import CustomCommandsPage from "@/components/commands/CustomCommandsPage.vue";
import DetachedConnectionsView from "@/components/detached/DetachedConnectionsView.vue";
import DetachedTerminalView from "@/components/detached/DetachedTerminalView.vue";
import FileBrowser from "@/components/files/FileBrowser.vue";
import ConnectionWebLogModal from "@/components/inspect/ConnectionWebLogModal.vue";
import HostSecurityPage from "@/components/inspect/HostSecurityPage.vue";
import TerminalIpExtractorWindow from "@/components/terminal/TerminalIpExtractorWindow.vue";
import { backend } from "@/lib/backend/api";
import { type DetachedViewKind, setCurrentWindowAlwaysOnTop } from "@/lib/backend/detachedWindow";
import { useHostBandwidth } from "@/lib/monitor/bandwidthConfig";
import { startTerminalBus } from "@/lib/terminal/bus";
import { saveExtractorSnapshot } from "@/lib/terminal/terminalIpExtractor";
import { type ReattachTarget, sendReattachToMain } from "@/lib/workspace/detachedDockChannel";
import { useFilesStore } from "@/stores/files";
import { usePreferencesStore } from "@/stores/preferences";
import type { Protocol } from "@/types/generated/protocols";

const preferences = usePreferencesStore();
const files = useFilesStore();
const { hideSessionEndpoint } = useHostBandwidth();
const params = new URLSearchParams(window.location.search);

const kind = (params.get("detached") || "ip-extractor") as DetachedViewKind;
const rawWindowTitle = params.get("title") || "7Shell 独立窗口";
/** 开启「隐藏用户与主机地址」时，自动隐藏独立窗口标题中可能携带的 IPv4/IPv6 地址。 */
const windowTitle = computed(() => {
  if (!hideSessionEndpoint.value) return rawWindowTitle;
  return rawWindowTitle
    .replace(/\s*\((?:\d{1,3}\.){3}\d{1,3}\)/g, "")
    .replace(/(?:\d{1,3}\.){3}\d{1,3}/g, "***")
    .replace(/\s*·\s*\*\*\*\s*$/g, "")
    .trim();
});
const handle = params.get("handle") || "";
const protocol = params.get("protocol") || "tcp";
const address = params.get("address") || "*";
const port = Number(params.get("port") || "0");
const processName = params.get("process") || "";
const pidRaw = params.get("pid");
const pid = pidRaw && !Number.isNaN(Number(pidRaw)) ? Number(pidRaw) : null;
const queryIp = params.get("ip") || "";
const queryLocation = params.get("location") || "";
const fileProtocol = (params.get("protocol") || "ssh") as Protocol;
const fileSessionId = params.get("sessionId") || "";
const fileInitialPath = params.get("path") || "";
const snapshotKey = params.get("snapshotKey") || "";

const alwaysOnTop = ref(false);
const ready = ref(false);
/** 标记当前正在移交回主窗口，避免 beforeunload 误关闭底层 SFTP 句柄。 */
let reattaching = false;

/**
 * 切换当前外部独立窗口的置顶状态。
 * @author Silence
 * @created 2026-12-07
 */
async function toggleAlwaysOnTop(): Promise<void> {
  alwaysOnTop.value = await setCurrentWindowAlwaysOnTop(!alwaysOnTop.value);
}

/**
 * 将当前独立窗口内容移交回主窗口（支持返回标签页、主窗口内悬浮或底部停靠）并关闭本独立窗口。
 * @author Silence
 * @created 2026-12-08
 */
async function returnToMain(target: ReattachTarget): Promise<void> {
  reattaching = true;
  if (kind === "ip-extractor") {
    saveExtractorSnapshot();
  }
  const currentFilePath =
    kind === "files" && handle ? (files.browser(handle)?.path ?? fileInitialPath) : fileInitialPath;
  sendReattachToMain({
    kind,
    target,
    handle,
    sessionId: fileSessionId,
    protocol: kind === "files" ? fileProtocol : protocol,
    path: currentFilePath,
    address,
    port,
    processName,
    pid,
    ip: queryIp,
    location: queryLocation,
  });
  window.setTimeout(() => {
    void backend.window.close().catch(() => window.close());
  }, 60);
}

onMounted(async () => {
  await preferences.load().catch(() => {});
  if (kind === "ip-extractor" || kind === "terminal") {
    await startTerminalBus();
  }
  if (kind === "files" && handle) {
    await files.adoptHandle(handle, fileSessionId, fileInitialPath);
    window.addEventListener("beforeunload", () => {
      if (!reattaching) {
        void backend.files.close(handle).catch(() => {});
      }
    });
  }
  ready.value = true;
});
</script>

<template>
  <main class="flex h-screen w-screen flex-col overflow-hidden bg-background text-foreground">
    <header
      class="flex h-8 shrink-0 items-center justify-between gap-2 border-b border-border bg-card/70 px-3 text-xs select-none"
    >
      <div class="flex min-w-0 items-center gap-2">
        <span class="truncate font-semibold">{{ windowTitle }}</span>
        <span v-if="kind === 'terminal'" class="rounded bg-muted px-1.5 py-0.5 text-[10px] text-muted-foreground">
          共享 SSH 会话（关闭此窗口不会断开连接）
        </span>
      </div>
      <div class="flex shrink-0 items-center gap-1.5">
        <!-- [custom] 返回主窗口（回到标签 / 主窗口内悬浮 / 底部停靠） -->
        <button
          v-if="kind !== 'ip-extractor'"
          type="button"
          class="inline-flex h-6 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 text-[11px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          title="返回到主窗口标签页"
          @click="returnToMain('tab')"
        >
          <ArrowLeftToLine :size="11" />
          返回标签
        </button>
        <button
          v-if="
            kind === 'ip-extractor' ||
            kind === 'terminal' ||
            kind === 'security' ||
            kind === 'commands' ||
            kind === 'files'
          "
          type="button"
          class="inline-flex h-6 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 text-[11px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          title="返回到主窗口内悬浮显示"
          @click="returnToMain('float')"
        >
          <PictureInPicture2 :size="11" />
          主窗悬浮
        </button>
        <button
          v-if="kind === 'ip-extractor' || kind === 'commands' || kind === 'files'"
          type="button"
          class="inline-flex h-6 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 text-[11px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          title="停靠回主窗口底部"
          @click="returnToMain('bottom')"
        >
          <PanelBottom :size="11" />
          底部停靠
        </button>
        <button
          type="button"
          class="inline-flex h-6 cursor-pointer items-center gap-1 rounded border px-2 text-[11px] transition-colors"
          :class="
            alwaysOnTop
              ? 'border-primary/50 bg-primary/15 text-primary'
              : 'border-border bg-background text-muted-foreground hover:bg-accent hover:text-foreground'
          "
          :title="alwaysOnTop ? '取消窗口置顶' : '将此窗口置顶显示'"
          @click="toggleAlwaysOnTop"
        >
          <PinOff v-if="alwaysOnTop" :size="11" />
          <Pin v-else :size="11" />
          {{ alwaysOnTop ? "已置顶" : "置顶" }}
        </button>
      </div>
    </header>

    <div v-if="ready" class="flex min-h-0 flex-1 flex-col overflow-hidden">
      <TerminalIpExtractorWindow v-if="kind === 'ip-extractor'" embedded :initial-handle="handle || null" />
      <DetachedConnectionsView
        v-else-if="kind === 'connections' && handle"
        :handle="handle"
        :protocol="protocol"
        :address="address"
        :port="port"
        :process-name="processName"
        :pid="pid"
        :snapshot-key="snapshotKey"
      />
      <HostSecurityPage
        v-else-if="kind === 'security'"
        :live="Boolean(handle)"
        :active="true"
        :override-handle="handle || null"
      />
      <CustomCommandsPage v-else-if="kind === 'commands'" :override-handle="handle || null" />
      <DetachedTerminalView v-else-if="kind === 'terminal' && handle" :handle="handle" :snapshot-key="snapshotKey" />
      <ConnectionWebLogModal
        v-else-if="kind === 'web-logs' && handle && queryIp"
        embedded
        :handle="handle"
        :ip="queryIp"
        :pid="pid"
        :process-name="processName"
        :location="queryLocation"
        :snapshot-key="snapshotKey"
      />
      <FileBrowser
        v-else-if="kind === 'files' && handle"
        :handle="handle"
        :protocol="fileProtocol"
        class="min-h-0 flex-1"
      />
      <div v-else class="grid flex-1 place-items-center p-6 text-xs text-muted-foreground">
        未提供有效的会话句柄，请从主窗口重新弹出。
      </div>
    </div>
  </main>
</template>
