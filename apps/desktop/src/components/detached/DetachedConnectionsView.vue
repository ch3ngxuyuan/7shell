<script setup lang="ts">
/**
 * 操作系统级外部独立「网络连接表」视图：
 * 定时轮询指定主机的 socket 连接列表，支持按 IP/归属地/端口/状态/排除 127.0.0.1 过滤、
 * 双库离线归属地查询、手动备注、Web 请求追踪与一键拉黑。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { Ban, Globe, Pencil, RefreshCw } from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";

import ConnectionFilterBar from "@/components/inspect/ConnectionFilterBar.vue";
import ConnectionWebLogModal from "@/components/inspect/ConnectionWebLogModal.vue";
import IpRemarkModal from "@/components/inspect/IpRemarkModal.vue";
import SortHeader from "@/components/ui/SortHeader.vue";
import { backend } from "@/lib/backend/api";
import { hostBlacklistBan } from "@/lib/backend/hostSecurity";
import { formatSize } from "@/lib/files/format";
import { UNKNOWN } from "@/lib/monitor/format";
import {
  type ConnectionSortKey,
  collectConnectionStates,
  createConnectionFilter,
  filterConnections,
  sortConnections,
} from "@/lib/monitor/inspectFilters";
import { useIpGeo } from "@/lib/monitor/ipGeo";
import { connectionsFor, listenerRows } from "@/lib/monitor/sockets";
import { type SortDirection, startsDescending } from "@/lib/sort";
import { TABLE, rowClass } from "@/lib/table";
import type { SocketRow } from "@/types/monitor";

const props = defineProps<{
  handle: string;
  protocol: string;
  address: string;
  port: number;
  processName: string;
  pid: number | null;
  snapshotKey?: string;
}>();

const { lookup: lookupIpGeo, locationOf, remarkOf, hasRemark, setRemark } = useIpGeo();

const loading = ref(false);
const errorText = ref<string | null>(null);
const allSockets = ref<SocketRow[]>([]);
const filter = ref(createConnectionFilter());
const connSort = ref<ConnectionSortKey | null>(null);
const connDescending = ref(false);
const remarkTargetIp = ref<string | null>(null);
const webLogTargetIp = ref<string | null>(null);
const banFeedback = ref<string | null>(null);

/**
 * 切换独立网络连接表的排序列与升降序。
 * @author Silence
 * @created 2026-12-07
 */
function orderConnectionsBy(key: ConnectionSortKey, first: SortDirection): void {
  const chosen = connSort.value === key;
  connSort.value = key;
  connDescending.value = chosen ? !connDescending.value : startsDescending(first);
}

let pollTimer: number | null = null;

/** 找到匹配的监听行（按协议+地址+端口匹配），提取该端口下的全部连接。 */
const matchedListener = computed(() => {
  const listeners = listenerRows(allSockets.value);
  return (
    listeners.find(
      (item) =>
        item.socket.protocol === props.protocol &&
        item.socket.address === props.address &&
        item.socket.port === props.port,
    ) ??
    listeners.find((item) => item.socket.port === props.port) ??
    null
  );
});

const allConnections = computed(() => {
  if (!matchedListener.value) return [];
  return connectionsFor(allSockets.value, matchedListener.value.socket);
});

const connectionStates = computed(() => collectConnectionStates(allConnections.value));

const connections = computed(() =>
  sortConnections(
    filterConnections(allConnections.value, filter.value, (ip) => locationOf(ip)),
    connSort.value,
    connDescending.value,
  ),
);

watch(
  allConnections,
  (list) => {
    if (list.length > 0) {
      void lookupIpGeo(list.map((item) => item.peerAddress));
    }
  },
  { immediate: true },
);

/**
 * 拉取一次远程主机的最新套接字列表。
 * @author Silence
 * @created 2026-12-07
 */
async function refresh(): Promise<void> {
  if (!props.handle) return;
  loading.value = true;
  errorText.value = null;
  try {
    allSockets.value = await backend.monitor.sockets(props.handle);
  } catch (err) {
    errorText.value = err instanceof Error ? err.message : String(err);
  } finally {
    loading.value = false;
  }
}

/**
 * 保存 IP 手动归属地备注。
 * @author Silence
 * @created 2026-12-07
 */
async function saveIpRemark(ip: string, remark: string): Promise<void> {
  await setRemark(ip, remark);
  remarkTargetIp.value = null;
}

/**
 * 一键拉黑指定 IP。
 * @author Silence
 * @created 2026-12-07
 */
async function quickBanIp(ip: string): Promise<void> {
  try {
    await hostBlacklistBan(props.handle, ip);
    banFeedback.value = `已将 ${ip} 加入黑名单`;
  } catch (err) {
    banFeedback.value = `拉黑失败：${err instanceof Error ? err.message : String(err)}`;
  }
  window.setTimeout(() => {
    banFeedback.value = null;
  }, 4000);
}

/**
 * 格式化流量字节数。
 * @author Silence
 * @created 2026-12-07
 */
function bytes(value: number | null): string {
  return value === null ? UNKNOWN : formatSize(value);
}

onMounted(() => {
  // [custom] 恢复弹出前原连接面板的筛选、排序与快照数据，避免弹出瞬间空白或丢失条件
  if (props.snapshotKey) {
    const storageKey = `sevenshell:custom:detached-conn:${props.snapshotKey}`;
    try {
      const raw = window.localStorage.getItem(storageKey);
      if (raw) {
        const parsed = JSON.parse(raw) as {
          filter?: ReturnType<typeof createConnectionFilter>;
          connSort?: ConnectionSortKey | null;
          connDescending?: boolean;
          sockets?: SocketRow[];
        };
        if (parsed.filter) filter.value = { ...createConnectionFilter(), ...parsed.filter };
        if (parsed.connSort !== undefined) connSort.value = parsed.connSort;
        if (typeof parsed.connDescending === "boolean") connDescending.value = parsed.connDescending;
        if (Array.isArray(parsed.sockets)) allSockets.value = parsed.sockets;
        window.localStorage.removeItem(storageKey);
      }
    } catch {
      // 忽略损坏快照
    }
  }
  void refresh();
  pollTimer = window.setInterval(() => {
    void refresh();
  }, 3000);
});

onBeforeUnmount(() => {
  if (pollTimer !== null) {
    window.clearInterval(pollTimer);
    pollTimer = null;
  }
});
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-2 p-3">
    <div class="flex shrink-0 items-center justify-between gap-2 text-xs">
      <div class="flex min-w-0 items-center gap-2">
        <span class="rounded bg-primary/15 px-1.5 py-0.5 font-mono text-primary">
          {{ address || "*" }}:{{ port }}
        </span>
        <span class="font-mono text-muted-foreground">{{ protocol }}</span>
        <span v-if="processName" class="truncate text-muted-foreground">{{ processName }}</span>
      </div>
      <button
        type="button"
        class="inline-flex h-7 items-center gap-1 rounded border border-border bg-background px-2.5 text-xs hover:bg-accent"
        :disabled="loading"
        @click="refresh()"
      >
        <RefreshCw :size="12" :class="{ 'animate-spin': loading }" />
        刷新
      </button>
    </div>

    <ConnectionFilterBar
      v-model="filter"
      :states="connectionStates"
      :total="allConnections.length"
      :matched="connections.length"
    />

    <p v-if="errorText" class="shrink-0 rounded bg-destructive/10 px-2.5 py-1 text-xs text-destructive">
      {{ errorText }}
    </p>
    <p v-if="banFeedback" class="shrink-0 rounded bg-primary/10 px-2.5 py-1 text-xs text-primary">
      {{ banFeedback }}
    </p>

    <div class="min-h-0 flex-1 overflow-auto">
      <table :class="TABLE.page.table" aria-label="外部独立网络连接列表">
        <thead :class="TABLE.page.head">
          <tr :class="TABLE.page.headRow">
            <th
              class="w-40 text-left"
              :class="TABLE.page.headCell"
              :aria-sort="connSort === 'peer' ? (connDescending ? 'descending' : 'ascending') : 'none'"
            >
              <SortHeader
                label="IP"
                :sorted="connSort === 'peer'"
                :descending="connDescending"
                hint="按 IP 排序"
                @sort="orderConnectionsBy('peer', 'ascending')"
              />
            </th>
            <th class="text-left" :class="TABLE.page.headCell">归属地</th>
            <th class="w-24 text-right" :class="TABLE.page.headCell">端口</th>
            <th class="w-28 text-left" :class="TABLE.page.headCell">状态</th>
            <th class="w-24 text-right" :class="TABLE.page.headCell">发送</th>
            <th
              class="w-24 text-right"
              :class="TABLE.page.headCell"
              :aria-sort="connSort === 'received' ? (connDescending ? 'descending' : 'ascending') : 'none'"
            >
              <SortHeader
                label="接收"
                :sorted="connSort === 'received'"
                :descending="connDescending"
                hint="按接收流量排序"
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
          >
            <td class="truncate font-mono" :class="TABLE.page.cell">{{ connection.peerAddress }}</td>
            <td
              class="truncate"
              :class="TABLE.page.cell"
              :title="`${locationOf(connection.peerAddress)}（点击备注归属地）`"
            >
              <span class="inline-flex max-w-full items-center gap-1">
                <button
                  type="button"
                  class="min-w-0 truncate text-left hover:underline"
                  :class="hasRemark(connection.peerAddress) ? 'font-medium text-primary' : 'text-muted-foreground'"
                  @click="remarkTargetIp = connection.peerAddress"
                >
                  {{ locationOf(connection.peerAddress) }}
                </button>
                <button
                  type="button"
                  class="shrink-0 text-muted-foreground/60 hover:text-foreground"
                  title="备注归属地"
                  @click="remarkTargetIp = connection.peerAddress"
                >
                  <Pencil :size="10" />
                </button>
                <button
                  v-if="
                    connection.peerAddress && connection.peerAddress !== '127.0.0.1' && connection.peerAddress !== '::1'
                  "
                  type="button"
                  class="shrink-0 text-sky-500/75 hover:text-sky-500"
                  title="查看近期 Web 访问站点、接口与 UA"
                  @click="webLogTargetIp = connection.peerAddress"
                >
                  <Globe :size="10" />
                </button>
                <button
                  v-if="
                    connection.peerAddress && connection.peerAddress !== '127.0.0.1' && connection.peerAddress !== '::1'
                  "
                  type="button"
                  class="shrink-0 text-destructive/70 hover:text-destructive"
                  title="拉黑该 IP"
                  @click="quickBanIp(connection.peerAddress)"
                >
                  <Ban :size="10" />
                </button>
              </span>
            </td>
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ connection.peerPort }}</td>
            <td class="truncate font-mono text-muted-foreground" :class="TABLE.page.cell">
              {{ connection.state || UNKNOWN }}
            </td>
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ bytes(connection.sentBytes) }}</td>
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ bytes(connection.receivedBytes) }}</td>
          </tr>
          <tr v-if="connections.length === 0">
            <td colspan="6" :class="TABLE.page.emptyCell">当前端口暂无活跃连接</td>
          </tr>
        </tbody>
      </table>
    </div>

    <IpRemarkModal
      :ip="remarkTargetIp"
      :current-remark="remarkTargetIp ? remarkOf(remarkTargetIp) : ''"
      :current-location="remarkTargetIp ? locationOf(remarkTargetIp) : ''"
      @close="remarkTargetIp = null"
      @save="saveIpRemark"
    />

    <ConnectionWebLogModal
      :handle="handle"
      :ip="webLogTargetIp"
      :pid="matchedListener?.socket.pid ?? pid"
      :process-name="matchedListener?.socket.process ?? processName"
      :location="webLogTargetIp ? locationOf(webLogTargetIp) : ''"
      @close="webLogTargetIp = null"
    />
  </div>
</template>
