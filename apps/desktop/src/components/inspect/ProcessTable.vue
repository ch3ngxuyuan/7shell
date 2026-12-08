<script setup lang="ts">
/**
 * Every process the host would tell us about: what it is, what it is using, and — for the ones
 * somebody opens — how it was started and with what.
 *
 * Two things here are quietly different from the panel beside it, and both are deliberate:
 *
 * 1. **The CPU column is an interval.** The panel shows the host's own column, which is an average
 *    over each process's whole life; this page shows what the process used since the last read,
 *    because a table that refreshes and never changes is a table nobody believes. Both readings are
 *    true, and each says which it is.
 * 2. **The table is ordered here, not by the host.** The host cuts its answer before sending it — a
 *    full table with command lines is not something to ask for every few seconds — and what arrives
 *    is ordered by the host's own measure. Sorting that is a redraw rather than another command on
 *    somebody's server.
 *
 * Opening a process adds a tab under the table rather than replacing what is there: comparing two
 * processes is the reason to open this page at all, and a panel that replaced its own contents
 * would make that two visits.
 */
import { LoaderCircle, RefreshCw, Skull, X } from "@lucide/vue";
import { computed, onBeforeUnmount, ref, watch } from "vue";
import { useI18n } from "vue-i18n";

import ProcessFilterBar from "@/components/inspect/ProcessFilterBar.vue";
import ColumnResizeHandle from "@/components/ui/ColumnResizeHandle.vue";
import SortHeader from "@/components/ui/SortHeader.vue";
import { useColumnWidths } from "@/composables/useColumnWidths";
import { useContextMenu } from "@/composables/useContextMenu";
import { describeShellError } from "@/i18n/errors";
// [custom] 远程终止进程命令
import { hostKillProcess } from "@/lib/backend/hostSecurity";
import { NO_CHROME, type ColumnWidth } from "@/lib/columns";
import { formatSize } from "@/lib/files/format";
import { environmentMenu, processDetailMenu, processRowMenu } from "@/lib/menu/inspect";
import { MENU_TITLES } from "@/lib/menu/titles";
import { UNKNOWN } from "@/lib/monitor/format";
import { createProcessFilter, filterProcesses } from "@/lib/monitor/inspectFilters";
import type { ProcessSortKey } from "@/lib/monitor/processes";
import { type SortDirection, startsDescending } from "@/lib/sort";
import { TABLE, rowClass } from "@/lib/table";
import { cn } from "@/lib/utils";
import { useMonitorStore } from "@/stores/monitor";
import type { EnvironmentEntry, ProcessSample } from "@/types/monitor";

const props = defineProps<{ active: boolean }>();

/**
 * The table's columns, and what each of them may be.
 *
 * Every column carries a width and an edge, the command line included: what a drag means does not
 * depend on which column it is. The command line is the one this page is read for — a process is
 * identified by what it was started with, not by its number — so it is given the widest default of
 * the seven, and a panel with room to spare hands it the same share as the rest.
 *
 * The table is drawn with a fixed layout, which is what makes a width a width: under the automatic
 * layout the widths are suggestions the widest cell overrules, and a suggestion is not something an
 * edge can be dragged to. That is also why the two long columns below no longer carry `max-w-0` —
 * that was the automatic layout's way of asking for truncation, and a fixed layout truncates where
 * it is told to by the cell's own width.
 */
const PROCESS_COLUMNS: readonly ColumnWidth[] = [
  { key: "pid", defaultPx: 80, minPx: 64 },
  { key: "user", defaultPx: 80, minPx: 56 },
  { key: "memory", defaultPx: 96, minPx: 72 },
  { key: "cpu", defaultPx: 80, minPx: 56 },
  { key: "name", defaultPx: 160, minPx: 96 },
  { key: "command", defaultPx: 260, minPx: 200 },
  { key: "executable", defaultPx: 224, minPx: 120 },
];

/** The line the columns are drawn on: the table's own width, spent on nothing but them. */
const TABLE_LINE = NO_CHROME;

const { t } = useI18n();
const monitor = useMonitorStore();
const { openMenu } = useContextMenu();

/** The table itself, whose width is the room the columns have. */
const columnsLine = ref<HTMLTableElement | null>(null);
const {
  vars: columnVars,
  minWidth: columnsMinWidth,
  edge: columnEdge,
  move: moveColumn,
  reset: resetColumn,
} = useColumnWidths({ table: "processes", columns: PROCESS_COLUMNS, line: TABLE_LINE, element: columnsLine });

/** One process somebody opened, with the name it had when they opened it. */
interface OpenProcess {
  readonly pid: number;
  readonly name: string;
}

const opened = ref<OpenProcess[]>([]);
const selected = ref<number | null>(null);

function translate(key: string, params?: Record<string, string>): string {
  return params ? t(key, params) : t(key);
}

// 进程列表搜索过滤条件（按用户名、进程名称、命令行组合过滤）
const processFilter = ref(createProcessFilter());
const rows = computed(() => filterProcesses(monitor.processes, processFilter.value));

/** Pressing a heading orders by it, and pressing the one in use turns the table around. */
function orderBy(key: ProcessSortKey, first: SortDirection): void {
  const chosen = monitor.processSort === key;
  monitor.sortProcesses(key, chosen ? !monitor.processDescending : startsDescending(first));
}

/** Opens a process under the table, or brings the tab that is already there forward. */
function open(pid: number, name: string): void {
  if (!opened.value.some((entry) => entry.pid === pid)) {
    opened.value = [...opened.value, { pid, name }];
    // Read once, when somebody asks about this process — never as part of the poll.
    void monitor.readProcessDetail(pid);
  }
  selected.value = pid;
}

function close(pid: number): void {
  opened.value = opened.value.filter((entry) => entry.pid !== pid);
  monitor.forgetProcess(pid);
  if (selected.value === pid) {
    selected.value = opened.value[opened.value.length - 1]?.pid ?? null;
  }
}

const detail = computed(() => (selected.value === null ? null : (monitor.details[selected.value] ?? null)));
const detailFailure = computed(() =>
  selected.value === null ? null : (monitor.detailFailures[selected.value] ?? null),
);
const opening = computed(() => selected.value !== null && monitor.readingDetail === selected.value);

/** A percentage, or a dash for a process that was not in the previous read to compare with. */
function cpu(row: (typeof rows.value)[number]): string {
  return row.cpuPercent === null ? UNKNOWN : row.cpuPercent.toFixed(1);
}

/**
 * The page's menus: the row's, the open process's, and one variable's.
 *
 * The row's menu offers the same thing clicking it does, and then the fields somebody came here for.
 * The variables are inside the detail panel, and their menu stops the event on the way up — otherwise
 * a variable would offer the process's own entries, and "Copy command line" under a right-clicked
 * `PATH=` would be answering a question nobody asked.
 */
// [custom] 进程多选关闭与右键终止二次确认弹窗状态与反馈
const selectedPids = ref<number[]>([]);
const pendingKillProcess = ref<
  | { kind: "single"; process: ProcessSample; force: boolean }
  | { kind: "batch"; processes: ProcessSample[]; force: boolean }
  | null
>(null);
const killFeedback = ref<string | null>(null);

/** 当前筛选结果中可关闭的进程（排除 PID <= 1）。 */
const killableRows = computed(() => rows.value.filter((r) => r.sample.pid > 1));

/** 当前筛选出的可关闭进程是否全部被勾选。 */
const allKillableSelected = computed(
  () => killableRows.value.length > 0 && killableRows.value.every((r) => selectedPids.value.includes(r.sample.pid)),
);

/**
 * [custom] 切换全选 / 取消全选当前筛选出的进程。
 * @author Silence
 * @created 2026-12-07
 */
function toggleSelectAllProcesses(): void {
  if (allKillableSelected.value) {
    const visibleSet = new Set(killableRows.value.map((r) => r.sample.pid));
    selectedPids.value = selectedPids.value.filter((pid) => !visibleSet.has(pid));
    return;
  }
  const merged = new Set(selectedPids.value);
  for (const r of killableRows.value) {
    merged.add(r.sample.pid);
  }
  selectedPids.value = Array.from(merged);
}

/**
 * [custom] 切换单个进程的勾选状态。
 * @author Silence
 * @created 2026-12-07
 */
function toggleSelectProcess(pid: number): void {
  if (pid <= 1) return;
  if (selectedPids.value.includes(pid)) {
    selectedPids.value = selectedPids.value.filter((item) => item !== pid);
  } else {
    selectedPids.value = [...selectedPids.value, pid];
  }
}

/**
 * [custom] 触发批量终止已勾选进程的二次确认弹框。
 * @author Silence
 * @created 2026-12-07
 */
function requestBatchKill(force: boolean): void {
  const pidSet = new Set(selectedPids.value);
  const targets = rows.value.map((r) => r.sample).filter((s) => pidSet.has(s.pid) && s.pid > 1);
  if (targets.length === 0) return;
  pendingKillProcess.value = { kind: "batch", processes: targets, force };
}

/**
 * [custom] 二次确认后执行单条或批量远程终止进程，并立即刷新进程列表。
 * @author Silence
 * @created 2026-12-07
 */
async function confirmKillProcess(): Promise<void> {
  const handle = monitor.target?.handle;
  const target = pendingKillProcess.value;
  pendingKillProcess.value = null;
  if (!handle || !target) return;
  try {
    if (target.kind === "single") {
      await hostKillProcess(handle, target.process.pid, target.force);
      selectedPids.value = selectedPids.value.filter((p) => p !== target.process.pid);
      killFeedback.value = `已发送${target.force ? "强制结束 (SIGKILL)" : "终止 (SIGTERM)"}信号到进程 ${target.process.name} (PID ${target.process.pid})`;
    } else {
      let okCount = 0;
      const failed: number[] = [];
      for (const proc of target.processes) {
        try {
          await hostKillProcess(handle, proc.pid, target.force);
          okCount += 1;
        } catch {
          failed.push(proc.pid);
        }
      }
      selectedPids.value = [];
      killFeedback.value =
        failed.length === 0
          ? `已批量${target.force ? "强制结束" : "终止"} ${okCount} 个进程`
          : `批量终止完成：成功 ${okCount} 个，失败 ${failed.length} 个（PID: ${failed.join(", ")}）`;
    }
    monitor.stopProcesses();
    monitor.startProcesses();
  } catch (err) {
    killFeedback.value = `终止进程失败：${err instanceof Error ? err.message : String(err)}`;
  }
  window.setTimeout(() => {
    killFeedback.value = null;
  }, 4000);
}

function openRowMenu(event: MouseEvent, process: ProcessSample): void {
  openMenu(event, { key: MENU_TITLES.process }, [
    ...processRowMenu(process, { open }),
    // [custom] 进程右键终止菜单项
    { kind: "separator", id: "custom-kill-sep" },
    {
      kind: "action",
      id: "custom-kill-term",
      labelKey: "",
      labelText: "终止进程 (SIGTERM)",
      icon: Skull,
      danger: true,
      disabled: process.pid <= 1,
      run: () => {
        pendingKillProcess.value = { kind: "single", process, force: false };
      },
    },
    {
      kind: "action",
      id: "custom-kill-force",
      labelKey: "",
      labelText: "强制结束进程 (kill -9)",
      icon: Skull,
      danger: true,
      disabled: process.pid <= 1,
      run: () => {
        pendingKillProcess.value = { kind: "single", process, force: true };
      },
    },
  ]);
}

function openDetailMenu(event: MouseEvent): void {
  const current = detail.value;
  if (!current) {
    return;
  }
  openMenu(
    event,
    { key: MENU_TITLES.detail },
    processDetailMenu(current, { refresh: () => void monitor.readProcessDetail(current.pid) }),
  );
}

function openEnvironmentMenu(event: MouseEvent, entry: EnvironmentEntry): void {
  openMenu(event, { key: MENU_TITLES.environment }, environmentMenu(entry));
}

// The list is read while this page is the tab on screen, and not otherwise.
watch(
  () => props.active,
  (active) => (active ? monitor.startProcesses() : monitor.stopProcesses()),
  { immediate: true },
);

onBeforeUnmount(() => {
  if (props.active) {
    monitor.stopProcesses();
  }
});

// A process that has gone cannot be the one the panel below is about: its tab is dropped rather
// than left showing the last thing it said under a name that is no longer running.
// 监听真实进程列表而非过滤结果，避免搜索过滤时误关闭已打开的进程详情标签
watch(
  () => monitor.processes,
  (current) => {
    const alive = new Set(current.map((row) => row.sample.pid));
    // Walking the list while closing tabs in it is safe here because closing assigns a new array
    // rather than removing from this one: the loop is over the array it started with.
    for (const entry of opened.value) {
      if (!alive.has(entry.pid)) {
        close(entry.pid);
      }
    }
  },
);
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-2">
    <p
      v-if="monitor.processFailure"
      class="shrink-0 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2"
    >
      <span class="text-xs">{{ describeShellError(translate, monitor.processFailure).message }}</span>
      <span class="mt-0.5 block font-mono text-[10px] text-muted-foreground">
        {{ describeShellError(translate, monitor.processFailure).code }}
      </span>
    </p>

    <ProcessFilterBar v-model="processFilter" :total="monitor.processes.length" :matched="rows.length" />

    <!-- [custom] 进程多选批量关闭操作栏 -->
    <div
      v-if="selectedPids.length > 0"
      class="mb-1.5 flex shrink-0 flex-wrap items-center gap-2 rounded-md border border-destructive/35 bg-destructive/10 px-3 py-1.5 text-xs"
    >
      <span class="font-medium text-destructive">已勾选 {{ selectedPids.length }} 个进程</span>
      <button
        type="button"
        class="inline-flex cursor-pointer items-center gap-1 rounded border border-destructive/40 bg-background px-2.5 py-0.5 text-xs text-destructive hover:bg-destructive/15"
        @click="requestBatchKill(false)"
      >
        <Skull :size="11" />
        批量终止 (SIGTERM)
      </button>
      <button
        type="button"
        class="inline-flex cursor-pointer items-center gap-1 rounded bg-destructive px-2.5 py-0.5 text-xs text-destructive-foreground hover:bg-destructive/90"
        @click="requestBatchKill(true)"
      >
        <Skull :size="11" />
        批量强制结束 (kill -9)
      </button>
      <button
        type="button"
        class="ml-auto cursor-pointer rounded border border-border bg-background px-2 py-0.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
        @click="selectedPids = []"
      >
        取消选择
      </button>
    </div>

    <div class="min-h-0 flex-1 overflow-auto">
      <table
        ref="columnsLine"
        :class="cn(TABLE.page.table, 'table-fixed')"
        :style="{ ...columnVars, minWidth: `${columnsMinWidth}px` }"
        :aria-label="t('inspect.processes.title')"
      >
        <thead :class="TABLE.page.head">
          <tr :class="TABLE.page.headRow">
            <!-- [custom] PID 列左对齐 -->
            <th class="relative w-[var(--col-pid)] text-left" :class="TABLE.page.headCell">
              <span class="flex items-center justify-start gap-1">
                <input
                  type="checkbox"
                  class="size-3 cursor-pointer accent-primary"
                  :checked="allKillableSelected"
                  :disabled="killableRows.length === 0"
                  title="全选 / 取消全选可关闭进程"
                  @change="toggleSelectAllProcesses()"
                />
                PID
                <LoaderCircle v-if="monitor.readingProcesses" :size="10" class="animate-spin" />
              </span>
              <ColumnResizeHandle
                v-bind="columnEdge('pid', 'PID')"
                data-column="pid"
                @move="moveColumn('pid', $event)"
                @reset="resetColumn('pid')"
              />
            </th>
            <th class="relative w-[var(--col-user)] text-center" :class="TABLE.page.headCell">
              {{ t("inspect.process.user") }}
              <ColumnResizeHandle
                v-bind="columnEdge('user', t('inspect.process.user'))"
                data-column="user"
                @move="moveColumn('user', $event)"
                @reset="resetColumn('user')"
              />
            </th>
            <th class="relative w-[var(--col-memory)] text-center" :class="TABLE.page.headCell">
              <SortHeader
                :label="t('monitor.processes.memory')"
                :sorted="monitor.processSort === 'memory'"
                :descending="monitor.processDescending"
                :hint="t('inspect.process.sortBy', { column: t('monitor.processes.memory') })"
                @sort="orderBy('memory', 'descending')"
              />
              <ColumnResizeHandle
                v-bind="columnEdge('memory', t('monitor.processes.memory'))"
                data-column="memory"
                @move="moveColumn('memory', $event)"
                @reset="resetColumn('memory')"
              />
            </th>
            <th
              class="relative w-[var(--col-cpu)] text-center"
              :class="TABLE.page.headCell"
              :title="t('inspect.process.cpuSinceRead')"
              :aria-sort="
                monitor.processSort === 'cpu' ? (monitor.processDescending ? 'descending' : 'ascending') : 'none'
              "
            >
              <SortHeader
                :label="t('monitor.processes.cpu')"
                :sorted="monitor.processSort === 'cpu'"
                :descending="monitor.processDescending"
                :hint="t('inspect.process.sortBy', { column: t('monitor.processes.cpu') })"
                @sort="orderBy('cpu', 'descending')"
              />
              <ColumnResizeHandle
                v-bind="columnEdge('cpu', t('monitor.processes.cpu'))"
                data-column="cpu"
                @move="moveColumn('cpu', $event)"
                @reset="resetColumn('cpu')"
              />
            </th>
            <th
              class="relative w-[var(--col-name)] text-center"
              :class="TABLE.page.headCell"
              :aria-sort="
                monitor.processSort === 'name' ? (monitor.processDescending ? 'descending' : 'ascending') : 'none'
              "
            >
              <SortHeader
                :label="t('inspect.process.name')"
                :sorted="monitor.processSort === 'name'"
                :descending="monitor.processDescending"
                :hint="t('inspect.process.sortBy', { column: t('inspect.process.name') })"
                @sort="orderBy('name', 'ascending')"
              />
              <ColumnResizeHandle
                v-bind="columnEdge('name', t('inspect.process.name'))"
                data-column="name"
                @move="moveColumn('name', $event)"
                @reset="resetColumn('name')"
              />
            </th>
            <th class="relative w-[var(--col-command)] text-center" :class="TABLE.page.headCell">
              {{ t("inspect.process.command") }}
              <ColumnResizeHandle
                v-bind="columnEdge('command', t('inspect.process.command'))"
                data-column="command"
                @move="moveColumn('command', $event)"
                @reset="resetColumn('command')"
              />
            </th>
            <th class="relative w-[var(--col-executable)] text-center" :class="TABLE.page.headCell">
              {{ t("inspect.process.executable") }}
              <ColumnResizeHandle
                v-bind="columnEdge('executable', t('inspect.process.executable'))"
                data-column="executable"
                @move="moveColumn('executable', $event)"
                @reset="resetColumn('executable')"
              />
            </th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="row in rows"
            :key="row.sample.pid"
            :class="rowClass('page', { clickable: true, selected: selected === row.sample.pid })"
            tabindex="0"
            :aria-selected="selected === row.sample.pid"
            @click="open(row.sample.pid, row.sample.name)"
            @contextmenu="openRowMenu($event, row.sample)"
            @keydown.enter.prevent="open(row.sample.pid, row.sample.name)"
            @keydown.space.prevent="open(row.sample.pid, row.sample.name)"
          >
            <!-- [custom] PID 列左对齐 -->
            <td class="text-left font-mono" :class="TABLE.page.cell">
              <span class="inline-flex items-center gap-1.5">
                <input
                  v-if="row.sample.pid > 1"
                  type="checkbox"
                  class="size-3 cursor-pointer accent-primary"
                  :checked="selectedPids.includes(row.sample.pid)"
                  @click.stop
                  @change="toggleSelectProcess(row.sample.pid)"
                />
                <span>{{ row.sample.pid }}</span>
              </span>
            </td>
            <td class="truncate font-mono" :class="TABLE.page.cell">{{ row.sample.user }}</td>
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ formatSize(row.sample.residentBytes) }}</td>
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ cpu(row) }}</td>
            <td class="truncate font-mono" :class="TABLE.page.cell" :title="row.sample.name">
              {{ row.sample.name }}
            </td>
            <td class="truncate font-mono text-muted-foreground" :class="TABLE.page.cell" :title="row.sample.command">
              {{ row.sample.command }}
            </td>
            <td
              class="truncate font-mono text-muted-foreground"
              :class="TABLE.page.cell"
              :title="row.sample.executable ?? ''"
            >
              {{ row.sample.executable ?? UNKNOWN }}
            </td>
          </tr>
          <tr v-if="rows.length === 0">
            <td colspan="7" :class="TABLE.page.emptyCell">{{ t("inspect.process.empty") }}</td>
          </tr>
        </tbody>
      </table>
    </div>

    <!--
      The processes somebody opened, one tab each. The strip says which of them the panel is about,
      because a panel that appeared under a table without saying which row would be a panel nobody
      could trust — and it is also what closes one.
    -->
    <section v-if="opened.length > 0" class="flex min-h-0 flex-1 flex-col border-t border-border pt-1">
      <div class="flex shrink-0 items-center gap-1 overflow-x-auto">
        <div
          v-for="entry in opened"
          :key="entry.pid"
          class="flex shrink-0 items-center gap-1 rounded-t-md border border-b-0 px-2 py-1 text-[11px]"
          :class="selected === entry.pid ? 'border-border bg-background' : 'border-transparent text-muted-foreground'"
        >
          <button type="button" class="max-w-48 truncate font-mono" @click="selected = entry.pid">
            {{ entry.pid }}-{{ entry.name }}
          </button>
          <button
            type="button"
            class="grid size-4 shrink-0 place-items-center rounded-sm transition-colors hover:bg-accent"
            :title="t('inspect.process.close')"
            :aria-label="t('inspect.process.close')"
            @click="close(entry.pid)"
          >
            <X :size="10" />
          </button>
        </div>

        <span class="flex-1"></span>
        <button
          v-if="selected !== null"
          type="button"
          class="flex shrink-0 items-center gap-1 rounded-md px-2 py-0.5 text-[10px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
          :title="t('inspect.process.refresh')"
          :aria-label="t('inspect.process.refresh')"
          @click="selected !== null && monitor.readProcessDetail(selected)"
        >
          <RefreshCw :size="11" :class="opening ? 'animate-spin' : ''" />
          {{ t("inspect.process.refresh") }}
        </button>
      </div>

      <div class="min-h-0 flex-1 overflow-auto pt-2">
        <p v-if="detailFailure" class="rounded-md border border-destructive/40 bg-destructive/10 px-3 py-2">
          <span class="text-xs">{{ describeShellError(translate, detailFailure).message }}</span>
          <span class="mt-0.5 block font-mono text-[10px] text-muted-foreground">
            {{ describeShellError(translate, detailFailure).code }}
          </span>
        </p>

        <p v-else-if="opening || !detail" class="text-xs text-muted-foreground">{{ t("common.status.loading") }}</p>

        <div v-else class="flex flex-col gap-4 lg:flex-row" @contextmenu="openDetailMenu">
          <dl class="grid min-w-0 flex-1 grid-cols-[7rem_1fr] gap-x-4 gap-y-1 text-xs">
            <dt class="text-muted-foreground">PID</dt>
            <dd class="font-mono">{{ detail.pid }}</dd>

            <dt class="text-muted-foreground">{{ t("inspect.process.name") }}</dt>
            <dd class="font-mono">{{ detail.name || UNKNOWN }}</dd>

            <dt class="text-muted-foreground">{{ t("inspect.process.executable") }}</dt>
            <dd class="min-w-0 truncate font-mono" :title="detail.executable">
              {{ detail.executable || UNKNOWN }}
            </dd>

            <dt class="text-muted-foreground">{{ t("inspect.process.workingDirectory") }}</dt>
            <dd class="min-w-0 truncate font-mono" :title="detail.workingDirectory">
              {{ detail.workingDirectory || UNKNOWN }}
            </dd>

            <dt class="text-muted-foreground">{{ t("inspect.process.command") }}</dt>
            <dd class="min-w-0 font-mono break-all">{{ detail.commandLine || UNKNOWN }}</dd>
          </dl>

          <div class="min-w-0 flex-1">
            <h3 class="mb-1 text-[11px] font-medium tracking-wide text-muted-foreground uppercase">
              {{ t("inspect.process.environment") }}
            </h3>
            <table
              v-if="detail.environment.length > 0"
              :class="TABLE.page.table"
              :aria-label="t('inspect.process.environment')"
            >
              <tbody>
                <tr
                  v-for="entry in detail.environment"
                  :key="entry.name"
                  :class="rowClass('page')"
                  @contextmenu="openEnvironmentMenu($event, entry)"
                >
                  <td
                    class="max-w-48 truncate align-top font-mono text-muted-foreground"
                    :class="TABLE.page.cell"
                    :title="entry.name"
                  >
                    {{ entry.name }}
                  </td>
                  <td class="font-mono break-all" :class="TABLE.page.cell">{{ entry.value }}</td>
                </tr>
              </tbody>
            </table>
            <p v-else class="text-xs text-muted-foreground">{{ t("inspect.process.environmentEmpty") }}</p>
          </div>
        </div>
      </div>
    </section>

    <!-- [custom] 终止进程操作反馈与二次确认弹框 -->
    <p v-if="killFeedback" class="mt-1 shrink-0 rounded-md border border-primary/30 bg-primary/10 px-3 py-1 text-xs">
      {{ killFeedback }}
    </p>
    <Teleport to="body">
      <div
        v-if="pendingKillProcess"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-[1px]"
        @click.self="pendingKillProcess = null"
      >
        <div class="w-full max-w-md rounded-lg border border-border bg-card p-4 shadow-2xl">
          <div class="mb-2 flex items-center gap-2 text-sm font-semibold text-destructive">
            <Skull :size="16" />
            <span>
              {{
                pendingKillProcess.kind === "single"
                  ? pendingKillProcess.force
                    ? "确认强制结束进程 (kill -9)"
                    : "确认终止进程 (SIGTERM)"
                  : pendingKillProcess.force
                    ? `确认批量强制结束 ${pendingKillProcess.processes.length} 个进程 (kill -9)`
                    : `确认批量终止 ${pendingKillProcess.processes.length} 个进程 (SIGTERM)`
              }}
            </span>
          </div>
          <div v-if="pendingKillProcess.kind === 'single'" class="mb-3 space-y-1 rounded bg-muted/40 p-2.5 text-xs">
            <div>
              <span class="text-muted-foreground">进程名：</span
              ><span class="font-mono font-semibold">{{ pendingKillProcess.process.name }}</span>
            </div>
            <div>
              <span class="text-muted-foreground">PID / 用户：</span
              ><span class="font-mono"
                >{{ pendingKillProcess.process.pid }} / {{ pendingKillProcess.process.user }}</span
              >
            </div>
            <div class="break-all">
              <span class="text-muted-foreground">命令行：</span
              ><span class="font-mono text-[11px]">{{ pendingKillProcess.process.command || "-" }}</span>
            </div>
          </div>
          <div v-else class="mb-3 max-h-36 space-y-1 overflow-auto rounded bg-muted/40 p-2.5 font-mono text-[11px]">
            <div v-for="proc in pendingKillProcess.processes" :key="proc.pid" class="truncate">
              PID {{ proc.pid }} · {{ proc.name }} ({{ proc.user }})
            </div>
          </div>
          <p class="mb-4 rounded border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-amber-500">
            警告：终止关键系统进程或数据库进程可能导致服务中断或数据丢失，请仔细确认。
          </p>
          <div class="flex justify-end gap-2">
            <button
              type="button"
              class="cursor-pointer rounded-md border border-border bg-background px-3 py-1.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
              @click="pendingKillProcess = null"
            >
              取消
            </button>
            <button
              type="button"
              class="cursor-pointer rounded-md bg-destructive px-3 py-1.5 text-xs font-medium text-destructive-foreground hover:bg-destructive/90"
              @click="confirmKillProcess"
            >
              {{ pendingKillProcess.force ? "确认强制结束" : "确认终止" }}
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>
