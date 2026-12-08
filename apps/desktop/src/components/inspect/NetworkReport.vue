<script setup lang="ts">
/**
 * The host's network, as sockets rather than as interfaces.
 *
 * The page answers two questions, one under the other: which ports this host is waiting on, and —
 * for the one somebody picks — who is on it. Both come from one list the host produced, so the
 * count beside a port and the rows under it are the same reading rather than two that agree.
 *
 * Three things are deliberately shaped here:
 *
 * 1. **A row is the control.** Picking a port is what the table is for, so the whole row is
 *    clickable and focusable rather than a link buried in one cell — and it says it is selected,
 *    because the table underneath is about that row and nothing else on screen says which.
 * 2. **A count and its rows are computed from the same list.** "3 connections" and three rows are
 *    one fact; a count from the host and rows from somewhere else could disagree by the time
 *    somebody reads them.
 * 3. **Nothing is invented for a column the host did not answer.** A tool that reports no byte
 *    counters leaves both traffic columns as dashes, and `netstat` is that tool.
 */
import {
  Ban,
  ExternalLink,
  Globe,
  Maximize2,
  Minimize2,
  PanelBottom,
  Pencil,
  PictureInPicture2,
  ShieldCheck,
  X,
} from "@lucide/vue";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useI18n } from "vue-i18n";

import ConnectionFilterBar from "@/components/inspect/ConnectionFilterBar.vue";
import ConnectionWebLogModal from "@/components/inspect/ConnectionWebLogModal.vue";
import IpRemarkModal from "@/components/inspect/IpRemarkModal.vue";
import NetworkFilterBar from "@/components/inspect/NetworkFilterBar.vue";
import SortHeader from "@/components/ui/SortHeader.vue";
import { useContextMenu } from "@/composables/useContextMenu";
import { describeShellError } from "@/i18n/errors";
import { openDetachedWindow } from "@/lib/backend/detachedWindow";
import { hostBlacklistBan, hostBlacklistList, hostBlacklistUnban } from "@/lib/backend/hostSecurity";
import { formatSize } from "@/lib/files/format";
import { connectionMenu, listenerMenu } from "@/lib/menu/inspect";
import { MENU_TITLES } from "@/lib/menu/titles";
import { UNKNOWN } from "@/lib/monitor/format";
import { type SortDirection, startsDescending } from "@/lib/sort";
import { TABLE, rowClass } from "@/lib/table";
import {
  type ConnectionSortKey,
  collectConnectionStates,
  collectProtocols,
  createConnectionFilter,
  createListenerFilter,
  describeSocketState,
  filterConnections,
  filterListeners,
  sortConnections,
} from "@/lib/monitor/inspectFilters";
import { useHostBandwidth } from "@/lib/monitor/bandwidthConfig";
import { useIpGeo } from "@/lib/monitor/ipGeo";
import { useConnectionPanelLayout } from "@/lib/monitor/useConnectionPanelLayout";
import { type ListenerSort, connectionsFor, listenerRows, sortListeners } from "@/lib/monitor/sockets";
import { useMonitorStore } from "@/stores/monitor";
import type { SocketRow } from "@/types/monitor";

const props = defineProps<{
  /** Whether the sockets on screen are about this page's host. */
  live: boolean;
  /** Whether this page is the tab on screen. A hidden page reads nothing. */
  active: boolean;
}>();

const { t, locale } = useI18n();
const monitor = useMonitorStore();
const { openMenu } = useContextMenu();
const { lookup: lookupIpGeo, locationOf, remarkOf, hasRemark, setRemark, geoStatus } = useIpGeo();
const { highlightBlacklistedIpRed, hideSessionEndpoint } = useHostBandwidth();
// [custom] 连接表 IP 手动备注弹窗、Web 请求追踪弹窗、黑名单状态与拉黑/解封二次确认弹窗
const remarkTargetIp = ref<string | null>(null);
const webLogTargetIp = ref<string | null>(null);
const banFeedback = ref<string | null>(null);
const blacklistedIps = ref<Set<string>>(new Set());
const pendingIpAction = ref<{ ip: string; mode: "ban" | "unban" } | null>(null);

/**
 * 判断连接对端 IP 是否已在当前主机防火墙黑名单中。
 * @author Silence
 * @created 2026-12-07
 */
function isIpBlacklisted(ip: string): boolean {
  const normalized = ip.trim().replace(/^::ffff:/i, "");
  return normalized.length > 0 && blacklistedIps.value.has(normalized);
}

/**
 * 同步当前主机防火墙黑名单列表，用于在连接表中标记已拉黑图标。
 * @author Silence
 * @created 2026-12-07
 */
async function syncBlacklist(): Promise<void> {
  const handle = monitor.target?.handle;
  if (!handle) {
    blacklistedIps.value = new Set();
    return;
  }
  try {
    const snap = await hostBlacklistList(handle);
    blacklistedIps.value = new Set(snap.entries.map((e) => e.ip.trim().replace(/^::ffff:/i, "")));
  } catch {
    // 忽略无防火墙或权限不足时的查询异常
  }
}

watch(
  () => [props.active, monitor.target?.handle] as const,
  ([active, handle]) => {
    if (active && handle) {
      void syncBlacklist();
    }
  },
  { immediate: true },
);

/**
 * 保存或清除当前连接 IP 的手动归属地备注。
 * @author Silence
 * @created 2026-12-07
 */
async function saveIpRemark(ip: string, remark: string): Promise<void> {
  await setRemark(ip, remark);
  remarkTargetIp.value = null;
}

/**
 * 打开拉黑或解封指定 IP 的二次确认弹框。
 * @author Silence
 * @created 2026-12-07
 */
function requestIpBlacklistAction(ip: string, mode: "ban" | "unban"): void {
  if (!ip.trim()) return;
  pendingIpAction.value = { ip: ip.trim(), mode };
}

/**
 * 二次确认后执行防火墙拉黑或解封，并同步更新当前黑名单状态集合。
 * @author Silence
 * @created 2026-12-07
 */
async function confirmIpBlacklistAction(): Promise<void> {
  const handle = monitor.target?.handle;
  const action = pendingIpAction.value;
  pendingIpAction.value = null;
  if (!handle || !action) {
    return;
  }
  try {
    const snap =
      action.mode === "ban" ? await hostBlacklistBan(handle, action.ip) : await hostBlacklistUnban(handle, action.ip);
    blacklistedIps.value = new Set(snap.entries.map((e) => e.ip.trim().replace(/^::ffff:/i, "")));
    banFeedback.value =
      action.mode === "ban" ? `已将 ${action.ip} 加入防火墙黑名单` : `已从防火墙黑名单解封 ${action.ip}`;
  } catch (error) {
    banFeedback.value =
      (action.mode === "ban" ? "拉黑失败：" : "解封失败：") + (error instanceof Error ? error.message : String(error));
  }
  window.setTimeout(() => {
    banFeedback.value = null;
  }, 4000);
}

// 归属地列标题与离线库状态提示文案（轻量本地化，避免改动上游 inspect.json）
const geoLabels = computed(() =>
  String(locale.value).toLowerCase().startsWith("zh")
    ? {
        location: "归属地",
        missingHint: "未检测到离线 IP 库",
        missingTitle: (dir: string) =>
          `请将 ip2region.xdb 和/或 GeoLite2-City.mmdb 放入目录：${dir || "配置目录/geoip"}（放入后自动生效）`,
      }
    : {
        location: "Location",
        missingHint: "No offline GeoIP DB",
        missingTitle: (dir: string) =>
          `Place ip2region.xdb and/or GeoLite2-City.mmdb into: ${dir || "<config>/geoip"} (auto-reloaded)`,
      },
);

/** Which socket the table underneath is about. Held here: it is a view of this page, not state. */
const picked = ref<SocketRow | null>(null);
const sort = ref<ListenerSort>("port");
const descending = ref(false);
// [custom] 连接板块高度拖拽、页内最大化与独立浮动窗口控制
const reportRootRef = ref<HTMLElement | null>(null);
const {
  mode: panelMode,
  dockedStyle,
  floatingStyle,
  startResizeDocked,
  resetDockedHeight,
  startDragFloating,
  toggleMaximize,
  toggleFloating,
} = useConnectionPanelLayout(reportRootRef);

// 监听端口过滤条件与对应连接过滤条件
const listenerFilter = ref(createListenerFilter());
const connectionFilter = ref(createConnectionFilter());
// [custom] 网络连接列表排序状态（支持按对端 IP、接收流量排序）
const connSort = ref<ConnectionSortKey | null>(null);
const connDescending = ref(false);

/**
 * [custom] 切换网络连接列表排序列与升降序。
 * @author Silence
 * @created 2026-12-07
 */
function orderConnectionsBy(key: ConnectionSortKey, first: SortDirection): void {
  const chosen = connSort.value === key;
  connSort.value = key;
  connDescending.value = chosen ? !connDescending.value : startsDescending(first);
}

/**
 * [custom] 将当前选中端口的连接表弹出为系统级外部独立窗口：保留筛选、排序与当前快照，并关闭原连接面板。
 * @author Silence
 * @created 2026-12-08
 */
async function popOutConnectionsToWindow(): Promise<void> {
  const target = picked.value;
  const handle = monitor.target?.handle;
  if (!target || !handle) return;
  const snapKey = `${handle}-${target.protocol}-${target.port}-${Date.now()}`;
  try {
    window.localStorage.setItem(
      `sevenshell:custom:detached-conn:${snapKey}`,
      JSON.stringify({
        filter: connectionFilter.value,
        connSort: connSort.value,
        connDescending: connDescending.value,
        sockets: monitor.sockets,
      }),
    );
  } catch {
    // 忽略存储空间受限异常
  }
  const hostSuffix = hideSessionEndpoint.value ? "" : ` · ${monitor.target?.host ?? ""}`;
  const opened = await openDetachedWindow({
    kind: "connections",
    key: `${handle}-${target.protocol}-${target.port}`,
    title: `${target.address || "*"}:${target.port} 连接${hostSuffix}`,
    params: {
      handle,
      protocol: target.protocol,
      address: target.address,
      port: target.port,
      process: target.process ?? "",
      pid: target.pid ?? "",
      snapshotKey: snapKey,
    },
    width: 960,
    height: 560,
  });
  if (opened) {
    picked.value = null;
  }
}

const allRows = computed(() =>
  sortListeners(props.live ? listenerRows(monitor.sockets) : [], sort.value, descending.value),
);
const protocols = computed(() => collectProtocols(allRows.value));
const rows = computed(() => filterListeners(allRows.value, listenerFilter.value));

const allConnections = computed(() => (picked.value ? connectionsFor(monitor.sockets, picked.value) : []));
const connectionStates = computed(() => collectConnectionStates(allConnections.value));
const connections = computed(() =>
  sortConnections(
    filterConnections(allConnections.value, connectionFilter.value, locationOf),
    connSort.value,
    connDescending.value,
  ),
);

const failure = computed(() => (monitor.socketFailure ? describeShellError(translate, monitor.socketFailure) : null));

function translate(key: string, params?: Record<string, string>): string {
  return params ? t(key, params) : t(key);
}

function bytes(value: number | null): string {
  return value === null ? UNKNOWN : formatSize(value);
}

function sameSocket(left: SocketRow | null, right: SocketRow): boolean {
  // [custom] 按 protocol + address + port 匹配，避免 nginx 等多 worker 进程轮询时 PID 波动导致连接板块误关
  return (
    left !== null && left.protocol === right.protocol && left.address === right.address && left.port === right.port
  );
}

/** Picking a row again puts the table underneath away, which is what clicking a selected tab means. */
function pick(row: SocketRow): void {
  picked.value = sameSocket(picked.value, row) ? null : row;
}

/**
 * The two tables' menus.
 *
 * A listener's first entry is exactly what clicking its row does, so the menu is also the way to that
 * answer for somebody who reached for the right button first. The connections below have a menu of
 * their own: they are readings rather than controls, and copying the peer out of one is the whole
 * reason to have it on screen.
 */
function openListenerMenu(event: MouseEvent, socket: SocketRow): void {
  openMenu(event, { key: MENU_TITLES.socket }, listenerMenu(socket, { showConnections: pick }));
}

function openConnectionMenu(event: MouseEvent, connection: SocketRow): void {
  openMenu(event, { key: MENU_TITLES.connection }, connectionMenu(connection));
}

/**
 * Orders by a column, or turns the order around when it is the column already in use.
 *
 * A column nobody has chosen yet starts at the end it is read from: an address reads from the
 * alphabet, a count from the top. That is the rule both tables in this application follow, and the
 * reason it is stated per column rather than fixed once is that "descending" and "ascending" mean
 * different things to a name and to a number.
 */
function orderBy(key: ListenerSort, first: SortDirection): void {
  const chosen = sort.value === key;
  sort.value = key;
  descending.value = chosen ? !descending.value : startsDescending(first);
}

const columns: readonly { key: ListenerSort; labelKey: string; first: SortDirection }[] = [
  { key: "address", labelKey: "inspect.network.address", first: "ascending" },
  { key: "port", labelKey: "inspect.network.port", first: "ascending" },
];

// The list is read while this page is the tab on screen, and not otherwise: it is the page that
// wants it, so it is the page that pays for it.
watch(
  () => props.active,
  (active) => (active ? monitor.startSockets() : monitor.stopSockets()),
  { immediate: true },
);

onBeforeUnmount(() => {
  if (props.active) {
    monitor.stopSockets();
  }
});

// A port that is no longer there cannot be the one the table underneath is about. Dropping the
// selection is better than drawing an empty table under a port that has gone.
// 连接列表变化时按增量缓存批量查询对端 IP 归属地
watch(
  connections,
  (current) => {
    if (current.length > 0) {
      void lookupIpGeo(current.map((item) => item.peerAddress));
    }
  },
  { immediate: true },
);

// [custom] 仅在切换主机时重置选中的连接板块，避免轮询抖动或进程重载时自动关闭用户正在查看的连接列表
watch(
  () => monitor.target?.sessionId ?? null,
  (next, prev) => {
    if (prev !== null && next !== prev) {
      picked.value = null;
    }
  },
);
</script>

<template>
  <div ref="reportRootRef" class="flex min-h-0 flex-1 flex-col gap-2">
    <p v-if="failure" class="shrink-0 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2">
      <span class="text-xs">{{ failure.message }}</span>
      <span class="mt-0.5 block font-mono text-[10px] text-muted-foreground">{{ failure.code }}</span>
    </p>

    <NetworkFilterBar
      v-if="!(picked && panelMode === 'maximized')"
      v-model="listenerFilter"
      :protocols="protocols"
      :total="allRows.length"
      :matched="rows.length"
    />

    <div v-if="!(picked && panelMode === 'maximized')" class="min-h-0 flex-1 overflow-auto">
      <table :class="TABLE.page.table" :aria-label="t('inspect.network.listeners')">
        <thead :class="TABLE.page.head">
          <tr :class="TABLE.page.headRow">
            <th class="w-20 text-right" :class="TABLE.page.headCell">PID</th>
            <th class="w-36 text-left" :class="TABLE.page.headCell">{{ t("inspect.process.name") }}</th>
            <th class="w-14 text-left" :class="TABLE.page.headCell">{{ t("inspect.network.protocol") }}</th>
            <th
              v-for="column in columns"
              :key="column.key"
              class="text-left"
              :class="TABLE.page.headCell"
              :aria-sort="sort === column.key ? (descending ? 'descending' : 'ascending') : 'none'"
            >
              <SortHeader
                :label="t(column.labelKey)"
                :sorted="sort === column.key"
                :descending="descending"
                :hint="t('inspect.network.sortBy', { column: t(column.labelKey) })"
                @sort="orderBy(column.key, column.first)"
              />
            </th>
            <th class="w-16 text-right" :class="TABLE.page.headCell">{{ t("inspect.network.peers") }}</th>
            <th
              class="w-20 text-right"
              :class="TABLE.page.headCell"
              :aria-sort="sort === 'connections' ? (descending ? 'descending' : 'ascending') : 'none'"
            >
              <SortHeader
                :label="t('inspect.network.count')"
                :sorted="sort === 'connections'"
                :descending="descending"
                :hint="t('inspect.network.sortBy', { column: t('inspect.network.count') })"
                @sort="orderBy('connections', 'descending')"
              />
            </th>
            <th class="w-24 text-right" :class="TABLE.page.headCell">{{ t("inspect.network.sent") }}</th>
            <th class="w-24 text-right" :class="TABLE.page.headCell">{{ t("inspect.network.received") }}</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="row in rows"
            :key="`${row.socket.protocol}:${row.socket.address}:${row.socket.port}:${row.socket.pid}`"
            :class="rowClass('page', { clickable: true, selected: sameSocket(picked, row.socket) })"
            tabindex="0"
            :aria-selected="sameSocket(picked, row.socket)"
            @click="pick(row.socket)"
            @contextmenu="openListenerMenu($event, row.socket)"
            @keydown.enter.prevent="pick(row.socket)"
            @keydown.space.prevent="pick(row.socket)"
          >
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ row.socket.pid || UNKNOWN }}</td>
            <td class="truncate font-mono" :class="TABLE.page.cell" :title="row.socket.process">
              {{ row.socket.process || UNKNOWN }}
            </td>
            <td class="font-mono text-muted-foreground" :class="TABLE.page.cell">{{ row.socket.protocol }}</td>
            <td class="truncate font-mono" :class="TABLE.page.cell">{{ row.socket.address }}</td>
            <td class="font-mono" :class="TABLE.page.cell">{{ row.socket.port }}</td>
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ row.summary.peers }}</td>
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ row.summary.connections }}</td>
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ bytes(row.summary.sentBytes) }}</td>
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ bytes(row.summary.receivedBytes) }}</td>
          </tr>
          <tr v-if="rows.length === 0">
            <td colspan="9" :class="TABLE.page.emptyCell">
              {{ props.live ? t("inspect.network.empty") : UNKNOWN }}
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <!-- [custom] 底部停靠模式下的水平拖拽分隔条：按住上下拖高/拖低连接板块，双击恢复 50% -->
    <div
      v-if="picked && panelMode === 'docked'"
      role="separator"
      aria-orientation="horizontal"
      title="上下拖拽调整连接面板高度（双击恢复默认）"
      class="group flex h-2 shrink-0 cursor-row-resize items-center justify-center"
      @mousedown="startResizeDocked"
      @dblclick="resetDockedHeight"
    >
      <span class="h-0.5 w-12 rounded-full bg-border transition-colors group-hover:bg-primary/70" />
    </div>

    <!--
      The connections of the port above, in the shape the page uses for the sockets themselves:
      a strip naming what the table is about, then the table. The strip is what closes it, because
      a table that appeared under a row without saying which row would be a table nobody trusts.
    -->
    <section
      v-if="picked"
      :class="
        panelMode === 'floating'
          ? 'fixed z-40 flex min-h-60 min-w-96 resize flex-col overflow-hidden rounded-lg border border-border bg-background p-2.5 shadow-2xl'
          : panelMode === 'maximized'
            ? 'flex min-h-0 flex-1 flex-col'
            : 'flex min-h-0 shrink-0 flex-col border-t border-border pt-1'
      "
      :style="panelMode === 'floating' ? floatingStyle : dockedStyle"
    >
      <!--
        The strip naming what the table below is about: a chip, the process holding it, and the way
        out. Chrome rather than the reading — the address and the process are on the row above, which
        is where they are taken from.
      -->
      <div
        class="flex shrink-0 items-center gap-2 pb-1 cursor-default select-none"
        :class="panelMode === 'floating' ? 'cursor-move' : ''"
        @mousedown="startDragFloating"
      >
        <span class="rounded-t-md border border-b-0 border-border bg-card/40 px-2 py-1 font-mono text-[11px]">
          {{ picked.address }}:{{ picked.port }}
        </span>
        <span class="min-w-0 flex-1 truncate text-[11px] text-muted-foreground">
          {{ picked.process || UNKNOWN }} · {{ t("inspect.network.connections") }}
        </span>
        <span
          v-if="geoStatus.loaded && !geoStatus.hasXdb && !geoStatus.hasMmdb && !geoStatus.hasQqwry"
          class="shrink-0 text-[10px] text-muted-foreground/80"
          :title="geoLabels.missingTitle(geoStatus.geoipDir)"
        >
          {{ geoLabels.missingHint }}
        </span>
        <button
          type="button"
          class="grid size-5 shrink-0 place-items-center rounded-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          title="弹出到软件外部独立窗口（可拖至副屏）"
          @click="popOutConnectionsToWindow()"
        >
          <ExternalLink :size="11" />
        </button>
        <button
          type="button"
          class="grid size-5 shrink-0 place-items-center rounded-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          :title="panelMode === 'floating' ? '停靠回底部面板' : '弹出为独立浮动窗口'"
          @click="toggleFloating"
        >
          <PanelBottom v-if="panelMode === 'floating'" :size="11" />
          <PictureInPicture2 v-else :size="11" />
        </button>
        <button
          type="button"
          class="grid size-5 shrink-0 place-items-center rounded-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          :title="panelMode === 'maximized' ? '还原分屏' : '最大化连接面板'"
          @click="toggleMaximize"
        >
          <Minimize2 v-if="panelMode === 'maximized'" :size="11" />
          <Maximize2 v-else :size="11" />
        </button>
        <button
          type="button"
          class="grid size-5 shrink-0 place-items-center rounded-sm text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          :title="t('inspect.network.close')"
          :aria-label="t('inspect.network.close')"
          @click="picked = null"
        >
          <X :size="11" />
        </button>
      </div>

      <ConnectionFilterBar
        v-model="connectionFilter"
        :states="connectionStates"
        :total="allConnections.length"
        :matched="connections.length"
      />

      <p
        v-if="banFeedback"
        class="mb-1 shrink-0 rounded-md border border-primary/30 bg-primary/10 px-2.5 py-1 text-[11px]"
      >
        {{ banFeedback }}
      </p>

      <div class="min-h-0 flex-1 overflow-auto">
        <table :class="TABLE.page.table" :aria-label="t('inspect.network.connections')">
          <thead :class="TABLE.page.head">
            <tr :class="TABLE.page.headRow">
              <th
                class="w-40 text-left"
                :class="TABLE.page.headCell"
                :aria-sort="connSort === 'peer' ? (connDescending ? 'descending' : 'ascending') : 'none'"
              >
                <SortHeader
                  :label="t('inspect.network.peer')"
                  :sorted="connSort === 'peer'"
                  :descending="connDescending"
                  :hint="t('inspect.network.sortBy', { column: t('inspect.network.peer') })"
                  @sort="orderConnectionsBy('peer', 'ascending')"
                />
              </th>
              <th class="text-left" :class="TABLE.page.headCell">{{ geoLabels.location }}</th>
              <th class="w-24 text-right" :class="TABLE.page.headCell">{{ t("inspect.network.port") }}</th>
              <th class="w-28 text-left" :class="TABLE.page.headCell">{{ t("inspect.network.state") }}</th>
              <th class="w-24 text-right" :class="TABLE.page.headCell">{{ t("inspect.network.sent") }}</th>
              <th
                class="w-24 text-right"
                :class="TABLE.page.headCell"
                :aria-sort="connSort === 'received' ? (connDescending ? 'descending' : 'ascending') : 'none'"
              >
                <SortHeader
                  :label="t('inspect.network.received')"
                  :sorted="connSort === 'received'"
                  :descending="connDescending"
                  :hint="t('inspect.network.sortBy', { column: t('inspect.network.received') })"
                  @sort="orderConnectionsBy('received', 'descending')"
                />
              </th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="connection in connections"
              :key="`${connection.peerAddress}:${connection.peerPort}`"
              :class="rowClass('page')"
              @contextmenu="openConnectionMenu($event, connection)"
            >
              <td
                class="truncate font-mono"
                :class="[
                  TABLE.page.cell,
                  highlightBlacklistedIpRed && isIpBlacklisted(connection.peerAddress)
                    ? 'font-semibold text-destructive'
                    : '',
                ]"
              >
                {{ connection.peerAddress }}
              </td>
              <td
                class="truncate"
                :class="TABLE.page.cell"
                :title="`${locationOf(connection.peerAddress)}（点击备注归属地）`"
              >
                <span class="inline-flex max-w-full items-center gap-1">
                  <button
                    type="button"
                    class="min-w-0 cursor-pointer truncate text-left hover:underline"
                    :class="hasRemark(connection.peerAddress) ? 'font-medium text-primary' : 'text-muted-foreground'"
                    @click.stop="remarkTargetIp = connection.peerAddress"
                  >
                    {{ locationOf(connection.peerAddress) }}
                  </button>
                  <button
                    type="button"
                    class="shrink-0 cursor-pointer text-muted-foreground/60 hover:text-foreground"
                    title="备注归属地 / IP 段"
                    @click.stop="remarkTargetIp = connection.peerAddress"
                  >
                    <Pencil :size="10" />
                  </button>
                  <button
                    v-if="
                      connection.peerAddress &&
                      connection.peerAddress !== '127.0.0.1' &&
                      connection.peerAddress !== '::1'
                    "
                    type="button"
                    class="shrink-0 cursor-pointer text-sky-500/75 hover:text-sky-500"
                    title="查看该 IP 近期 Web 访问站点、接口与 UA"
                    @click.stop="webLogTargetIp = connection.peerAddress"
                  >
                    <Globe :size="10" />
                  </button>
                  <button
                    v-if="
                      connection.peerAddress &&
                      connection.peerAddress !== '127.0.0.1' &&
                      connection.peerAddress !== '::1' &&
                      isIpBlacklisted(connection.peerAddress)
                    "
                    type="button"
                    class="shrink-0 cursor-pointer text-emerald-500 hover:text-amber-500"
                    title="该 IP 已拉黑（点击可解封）"
                    @click.stop="requestIpBlacklistAction(connection.peerAddress, 'unban')"
                  >
                    <ShieldCheck :size="11" />
                  </button>
                  <button
                    v-else-if="
                      connection.peerAddress &&
                      connection.peerAddress !== '127.0.0.1' &&
                      connection.peerAddress !== '::1'
                    "
                    type="button"
                    class="shrink-0 cursor-pointer text-destructive/70 hover:text-destructive"
                    title="拉黑该 IP"
                    @click.stop="requestIpBlacklistAction(connection.peerAddress, 'ban')"
                  >
                    <Ban :size="10" />
                  </button>
                </span>
              </td>
              <td class="text-right font-mono" :class="TABLE.page.cell">{{ connection.peerPort }}</td>
              <td
                class="truncate font-mono text-muted-foreground"
                :class="TABLE.page.cell"
                :title="describeSocketState(connection.state).detail"
              >
                {{ connection.state || UNKNOWN }}
                <span v-if="describeSocketState(connection.state).short" class="ml-1 font-sans text-[10px] opacity-75">
                  {{ describeSocketState(connection.state).short }}
                </span>
              </td>
              <td class="text-right font-mono" :class="TABLE.page.cell">{{ bytes(connection.sentBytes) }}</td>
              <td class="text-right font-mono" :class="TABLE.page.cell">{{ bytes(connection.receivedBytes) }}</td>
            </tr>
            <tr v-if="connections.length === 0">
              <td colspan="6" :class="TABLE.page.emptyCell">{{ t("inspect.network.connectionsEmpty") }}</td>
            </tr>
          </tbody>
        </table>
      </div>
    </section>

    <!-- [custom] IP 归属地手动备注弹窗 -->
    <IpRemarkModal
      :ip="remarkTargetIp"
      :current-remark="remarkTargetIp ? remarkOf(remarkTargetIp) : ''"
      :current-location="remarkTargetIp ? locationOf(remarkTargetIp) : ''"
      @close="remarkTargetIp = null"
      @save="saveIpRemark"
    />

    <!-- [custom] 连接 IP 近期 Web 访问日志追踪弹窗 -->
    <ConnectionWebLogModal
      :handle="monitor.target?.handle ?? null"
      :ip="webLogTargetIp"
      :pid="picked?.pid ?? null"
      :process-name="picked?.process ?? ''"
      :location="webLogTargetIp ? locationOf(webLogTargetIp) : ''"
      @close="webLogTargetIp = null"
    />

    <!-- [custom] 连接 IP 拉黑 / 解封二次确认弹框 -->
    <Teleport to="body">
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
            <span>{{ pendingIpAction.mode === "ban" ? "确认拉黑该 IP" : "确认解封该 IP" }}</span>
          </div>
          <p class="mb-2 text-xs leading-relaxed text-foreground">
            {{ pendingIpAction.mode === "ban" ? "确定将远程 IP" : "确定从防火墙黑名单解封 IP" }}
            <code class="mx-1 rounded bg-muted px-1.5 py-0.5 font-mono font-semibold">{{ pendingIpAction.ip }}</code>
            （{{ locationOf(pendingIpAction.ip) }}）{{
              pendingIpAction.mode === "ban" ? "加入防火墙黑名单吗？" : "吗？"
            }}
          </p>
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
              @click="confirmIpBlacklistAction"
            >
              {{ pendingIpAction.mode === "ban" ? "确认拉黑" : "确认解封" }}
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>
