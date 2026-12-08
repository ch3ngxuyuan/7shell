<script setup lang="ts">
/**
 * 网络连接关联 Web 访问日志弹窗：展示指定远程 IP 在当前主机 Web 服务（Nginx / Apache / 宝塔 / OpenResty / Caddy）
 * 近期访问的站点、请求方法、接口路径、HTTP 状态码、Referer 与 User-Agent。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { Check, ChevronDown, ChevronRight, Copy, ExternalLink, Globe, RefreshCw, Search, X } from "@lucide/vue";
import { computed, ref, watch } from "vue";

import { openDetachedWindow } from "@/lib/backend/detachedWindow";
import {
  type ConnectionWebLogsSnapshot,
  type WebRequestLogRow,
  hostConnectionWebLogs,
} from "@/lib/backend/hostSecurity";
import { TABLE, rowClass } from "@/lib/table";

const props = withDefaults(
  defineProps<{
    /** 当前主机活跃终端 handle（null 时不查询）。 */
    handle: string | null;
    /** 要查询的远程 IP（null 时弹窗关闭）。 */
    ip: string | null;
    /** 关联监听进程 PID（可选，用于通过 /proc/<pid>/fd 精准定位日志）。 */
    pid: number | null;
    /** 关联监听进程名称（用于标题提示）。 */
    processName?: string;
    /** 该 IP 当前展示的归属地文本。 */
    location?: string;
    /** 是否以嵌入式全屏模式运行在系统级外部独立窗口中。 */
    embedded?: boolean;
    /** 弹出独立窗口时用于恢复原弹窗筛选与查询快照的键名。 */
    snapshotKey?: string;
  }>(),
  { embedded: false, snapshotKey: "" },
);

const emit = defineEmits<{
  close: [];
}>();

const loading = ref(false);
const errorText = ref<string | null>(null);
const snapshot = ref<ConnectionWebLogsSnapshot | null>(null);
const limitInput = ref(50);
const fullFile = ref(false);
const selectedFiles = ref<string[]>([]);
const filesInitialized = ref(false);
const keyword = ref("");
const keywordRegex = ref(false);
const timeStart = ref("");
const timeEnd = ref("");
const pathFilter = ref("");
const uaFilter = ref("");
const showScannedFiles = ref(false);
const expandedRowIndex = ref<number | null>(null);
const copiedKey = ref<string | null>(null);

/** 编译后的关键词正则（正则语法无效时返回错误提示）。 */
const compiledKeywordRegex = computed<{ re: RegExp | null; err: string | null }>(() => {
  const q = keyword.value.trim();
  if (!keywordRegex.value || !q) return { re: null, err: null };
  try {
    return { re: new RegExp(q, "i"), err: null };
  } catch (e) {
    return { re: null, err: e instanceof Error ? e.message : "正则表达式无效" };
  }
});

/**
 * 比较日志时间 `YYYY-MM-DD HH:MM:SS` 是否落在起止时间段内（兼容仅输入时分如 `10:00`~`12:30`）。
 * @author Silence
 * @created 2026-12-07
 */
function matchTimeRange(rowTime: string, start: string, end: string): boolean {
  const s = start.trim();
  const e = end.trim();
  if (!s && !e) return true;
  if (!rowTime) return false;
  // 若用户输入不含日期（仅 HH:MM 或 HH:MM:SS），取日志的后半段时分秒进行字典序范围比对
  const useTimeOnly = (s && !s.includes("-")) || (e && !e.includes("-"));
  const comparable = useTimeOnly && rowTime.length >= 19 ? rowTime.slice(11) : rowTime;
  if (s && comparable < s) return false;
  if (e && comparable > (e.length === 5 ? `${e}:59` : e)) return false;
  return true;
}

/** 按时间段、接口路径、User-Agent 与综合关键字（支持正则）进行多维组合筛选。 */
const filteredEntries = computed<readonly WebRequestLogRow[]>(() => {
  const rows = snapshot.value?.entries ?? [];
  const q = keyword.value.trim();
  const qLower = q.toLowerCase();
  const re = compiledKeywordRegex.value.re;
  const ts = timeStart.value.trim();
  const te = timeEnd.value.trim();
  const pf = pathFilter.value.trim().toLowerCase();
  const uf = uaFilter.value.trim().toLowerCase();
  if (!q && !ts && !te && !pf && !uf) {
    return rows;
  }
  return rows.filter((row) => {
    if (!matchTimeRange(row.time, ts, te)) return false;
    if (pf && !row.path.toLowerCase().includes(pf)) return false;
    if (uf && !row.userAgent.toLowerCase().includes(uf)) return false;
    if (q) {
      if (keywordRegex.value) {
        if (!re) return false;
        const combined = `${row.site} ${row.method} ${row.path} ${row.status} ${row.userAgent} ${row.referer} ${row.time} ${row.rawLine}`;
        if (!re.test(combined)) return false;
      } else {
        const hit =
          row.site.toLowerCase().includes(qLower) ||
          row.method.toLowerCase().includes(qLower) ||
          row.path.toLowerCase().includes(qLower) ||
          row.status.toLowerCase().includes(qLower) ||
          row.userAgent.toLowerCase().includes(qLower) ||
          row.referer.toLowerCase().includes(qLower) ||
          row.time.toLowerCase().includes(qLower);
        if (!hit) return false;
      }
    }
    return true;
  });
});

/**
 * 弹出为真正的操作系统级外部独立窗口（可拖出软件外/副屏）。
 * @author Silence
 * @created 2026-12-07
 */
async function popOutToOsWindow(): Promise<void> {
  if (!props.handle || !props.ip) return;
  const snapKey = `${props.handle}-${props.ip}-${Date.now()}`;
  try {
    window.localStorage.setItem(
      `sevenshell:custom:detached-weblog:${snapKey}`,
      JSON.stringify({
        snapshot: snapshot.value,
        limitInput: limitInput.value,
        fullFile: fullFile.value,
        selectedFiles: selectedFiles.value,
        filesInitialized: filesInitialized.value,
        keyword: keyword.value,
        keywordRegex: keywordRegex.value,
        timeStart: timeStart.value,
        timeEnd: timeEnd.value,
        pathFilter: pathFilter.value,
        uaFilter: uaFilter.value,
      }),
    );
  } catch {
    // 忽略存储空间受限异常
  }
  const opened = await openDetachedWindow({
    kind: "web-logs",
    key: `${props.handle}-${props.ip}`,
    title: `Web 请求追踪 · ${props.ip}`,
    params: {
      handle: props.handle,
      ip: props.ip,
      pid: props.pid ?? "",
      process: props.processName ?? "",
      location: props.location ?? "",
      snapshotKey: snapKey,
    },
    width: 1120,
    height: 680,
  });
  if (opened) {
    emit("close");
  }
}

/**
 * 规范化用户输入的查询条数（限制在 1 ~ 5000 之间）。
 * @author Silence
 * @created 2026-12-07
 */
function normalizedLimit(): number {
  const num = Number(limitInput.value);
  if (!Number.isFinite(num) || num < 1) return 50;
  return Math.min(5000, Math.floor(num));
}

/**
 * 切换单个日志文件的多选勾选状态。
 * @author Silence
 * @created 2026-12-07
 */
function toggleLogFile(file: string): void {
  if (selectedFiles.value.includes(file)) {
    selectedFiles.value = selectedFiles.value.filter((item) => item !== file);
  } else {
    selectedFiles.value = [...selectedFiles.value, file];
  }
}

/**
 * 一键单选指定日志文件并立即重新查询。
 * @author Silence
 * @created 2026-12-07
 */
function selectOnlyLogFile(file: string): void {
  selectedFiles.value = [file];
  void loadLogs();
}

/**
 * 全选所有自动扫描到的日志文件。
 * @author Silence
 * @created 2026-12-07
 */
function selectAllLogFiles(): void {
  selectedFiles.value = [...(snapshot.value?.scannedFiles ?? [])];
}

/**
 * 执行远程 Web 访问日志查询。
 * @author Silence
 * @created 2026-12-07
 */
async function loadLogs(): Promise<void> {
  if (!props.ip || !props.handle) {
    snapshot.value = null;
    return;
  }
  const safeLimit = normalizedLimit();
  limitInput.value = safeLimit;
  loading.value = true;
  errorText.value = null;
  expandedRowIndex.value = null;
  try {
    const useCustomFiles = filesInitialized.value && selectedFiles.value.length > 0;
    const res = await hostConnectionWebLogs(
      props.handle,
      props.pid,
      props.ip,
      safeLimit,
      fullFile.value,
      useCustomFiles ? selectedFiles.value : undefined,
    );
    snapshot.value = res;
    if (!filesInitialized.value) {
      // 首次查询自动全选扫描到的所有日志文件
      selectedFiles.value = [...res.scannedFiles];
      filesInitialized.value = true;
    }
  } catch (err) {
    errorText.value = err instanceof Error ? err.message : String(err);
    snapshot.value = null;
  } finally {
    loading.value = false;
  }
}

/**
 * 复制文本到剪贴板并短暂展示已复制状态。
 * @author Silence
 * @created 2026-12-07
 */
async function copyText(key: string, text: string): Promise<void> {
  if (!text) return;
  try {
    await navigator.clipboard.writeText(text);
    copiedKey.value = key;
    window.setTimeout(() => {
      if (copiedKey.value === key) {
        copiedKey.value = null;
      }
    }, 1400);
  } catch {
    // 忽略无剪贴板权限时的异常
  }
}

/**
 * 根据 HTTP 状态码返回对应的醒目颜色样式类。
 * @author Silence
 * @created 2026-12-07
 */
function statusClass(status: string): string {
  if (status.startsWith("2")) return "bg-emerald-500/15 text-emerald-500";
  if (status.startsWith("3")) return "bg-sky-500/15 text-sky-500";
  if (status.startsWith("4")) return "bg-amber-500/15 text-amber-500";
  if (status.startsWith("5")) return "bg-destructive/15 text-destructive";
  return "bg-muted text-muted-foreground";
}

/**
 * 根据 HTTP 请求方法返回对应的标签样式类。
 * @author Silence
 * @created 2026-12-07
 */
function methodClass(method: string): string {
  const upper = method.toUpperCase();
  if (upper === "GET") return "text-sky-500";
  if (upper === "POST") return "text-emerald-500";
  if (upper === "PUT" || upper === "PATCH") return "text-amber-500";
  if (upper === "DELETE") return "text-destructive";
  return "text-muted-foreground";
}

let snapshotRestored = false;

watch(
  () => [props.ip, props.handle, props.pid] as const,
  ([ip]) => {
    if (props.embedded && props.snapshotKey && !snapshotRestored) {
      snapshotRestored = true;
      const storageKey = `sevenshell:custom:detached-weblog:${props.snapshotKey}`;
      try {
        const raw = window.localStorage.getItem(storageKey);
        if (raw) {
          const parsed = JSON.parse(raw) as {
            snapshot?: ConnectionWebLogsSnapshot | null;
            limitInput?: number;
            fullFile?: boolean;
            selectedFiles?: string[];
            filesInitialized?: boolean;
            keyword?: string;
            keywordRegex?: boolean;
            timeStart?: string;
            timeEnd?: string;
            pathFilter?: string;
            uaFilter?: string;
          };
          if (parsed.snapshot) snapshot.value = parsed.snapshot;
          if (typeof parsed.limitInput === "number") limitInput.value = parsed.limitInput;
          if (typeof parsed.fullFile === "boolean") fullFile.value = parsed.fullFile;
          if (Array.isArray(parsed.selectedFiles)) selectedFiles.value = parsed.selectedFiles;
          if (typeof parsed.filesInitialized === "boolean") filesInitialized.value = parsed.filesInitialized;
          if (typeof parsed.keyword === "string") keyword.value = parsed.keyword;
          if (typeof parsed.keywordRegex === "boolean") keywordRegex.value = parsed.keywordRegex;
          if (typeof parsed.timeStart === "string") timeStart.value = parsed.timeStart;
          if (typeof parsed.timeEnd === "string") timeEnd.value = parsed.timeEnd;
          if (typeof parsed.pathFilter === "string") pathFilter.value = parsed.pathFilter;
          if (typeof parsed.uaFilter === "string") uaFilter.value = parsed.uaFilter;
          window.localStorage.removeItem(storageKey);
          if (snapshot.value) {
            return;
          }
        }
      } catch {
        // 忽略损坏快照并回退重新查询
      }
    }
    keyword.value = "";
    showScannedFiles.value = false;
    filesInitialized.value = false;
    selectedFiles.value = [];
    if (ip) {
      void loadLogs();
    } else {
      snapshot.value = null;
      errorText.value = null;
    }
  },
  { immediate: true },
);
</script>

<template>
  <Teleport to="body" :disabled="embedded">
    <div
      v-if="ip"
      :class="
        embedded
          ? 'flex min-h-0 flex-1 flex-col overflow-hidden bg-background'
          : 'fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-[1px]'
      "
      @click.self="!embedded && emit('close')"
    >
      <div
        :class="
          embedded
            ? 'flex min-h-0 flex-1 flex-col overflow-hidden'
            : 'flex h-[80vh] w-[min(96vw,1120px)] min-h-[380px] min-w-[640px] max-h-[96vh] max-w-[98vw] resize flex-col overflow-hidden rounded-lg border border-border bg-card shadow-2xl'
        "
      >
        <header class="flex shrink-0 items-center justify-between gap-3 border-b border-border bg-muted/30 px-4 py-2.5">
          <div class="flex min-w-0 items-center gap-2">
            <Globe :size="15" class="shrink-0 text-primary" />
            <h3 class="truncate text-sm font-semibold">近期 Web 请求追踪</h3>
            <span class="rounded bg-primary/15 px-1.5 py-0.5 font-mono text-xs font-medium text-primary">
              {{ ip }}
            </span>
            <span v-if="location" class="truncate text-xs text-muted-foreground">{{ location }}</span>
            <span v-if="processName" class="rounded bg-muted px-1.5 py-0.5 font-mono text-[11px] text-muted-foreground">
              {{ processName }}<template v-if="pid"> (PID {{ pid }})</template>
            </span>
          </div>
          <div v-if="!embedded" class="flex shrink-0 items-center gap-1">
            <button
              type="button"
              class="grid size-6 cursor-pointer place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
              title="弹出到软件外部独立窗口（可拖至副屏）"
              @click="popOutToOsWindow()"
            >
              <ExternalLink :size="13" />
            </button>
            <button
              type="button"
              class="grid size-6 cursor-pointer place-items-center rounded text-muted-foreground hover:bg-accent hover:text-foreground"
              title="关闭"
              @click="emit('close')"
            >
              <X :size="14" />
            </button>
          </div>
        </header>

        <div class="flex shrink-0 flex-wrap items-center gap-2 border-b border-border/70 px-4 py-2 text-xs">
          <label class="relative flex min-w-36 flex-1 items-center">
            <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
            <input
              v-model="keyword"
              type="text"
              :placeholder="keywordRegex ? '正则关键词 (如 /api/(v1|v2)|50[0-9])' : '综合关键字...'"
              class="h-7 w-full rounded border border-input bg-background pr-2 pl-7 text-xs outline-none focus:border-primary"
              :class="compiledKeywordRegex.err ? 'border-destructive' : ''"
            />
          </label>
          <label
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-border/70 px-2 text-[11px] text-muted-foreground select-none hover:bg-accent"
          >
            <input v-model="keywordRegex" type="checkbox" class="size-3 accent-primary" />
            正则
          </label>
          <input
            v-model="timeStart"
            type="text"
            placeholder="起始时间 (如 10:00)"
            title="起始时间，支持 HH:MM / HH:MM:SS 或 YYYY-MM-DD HH:MM:SS"
            class="h-7 w-36 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
          />
          <span class="text-muted-foreground">~</span>
          <input
            v-model="timeEnd"
            type="text"
            placeholder="结束时间 (如 12:00)"
            title="结束时间，支持 HH:MM / HH:MM:SS 或 YYYY-MM-DD HH:MM:SS"
            class="h-7 w-36 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
          />
          <input
            v-model="pathFilter"
            type="text"
            placeholder="过滤接口 (如 /api/)"
            class="h-7 w-32 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
          />
          <input
            v-model="uaFilter"
            type="text"
            placeholder="过滤 UA (如 Chrome)"
            class="h-7 w-32 rounded border border-input bg-background px-2 text-xs outline-none focus:border-primary"
          />
          <div class="inline-flex h-7 items-center gap-1 rounded border border-input bg-background px-2 text-xs">
            <span class="text-muted-foreground">条数</span>
            <input
              v-model.number="limitInput"
              type="number"
              min="1"
              max="5000"
              step="50"
              class="w-16 bg-transparent text-right font-mono text-xs outline-none"
              title="自定义返回条数（1 ~ 5000），按回车查询"
              @keydown.enter="loadLogs()"
            />
          </div>
          <label
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-border/70 px-2 text-[11px] text-muted-foreground select-none hover:bg-accent hover:text-foreground"
            title="勾选后扫描整个日志文件（默认仅扫末尾 3000 行）"
          >
            <input v-model="fullFile" type="checkbox" class="size-3 accent-primary" @change="loadLogs()" />
            扫描整个文件
          </label>
          <button
            type="button"
            class="inline-flex h-7 items-center gap-1 rounded border border-border bg-background px-2.5 text-xs hover:bg-accent disabled:opacity-50"
            :disabled="loading"
            @click="loadLogs()"
          >
            <RefreshCw :size="12" :class="{ 'animate-spin': loading }" />
            查询
          </button>
          <button
            v-if="snapshot && snapshot.scannedFiles.length > 0"
            type="button"
            class="inline-flex h-7 items-center gap-1 rounded border border-border/70 px-2 text-[11px] text-muted-foreground hover:bg-accent hover:text-foreground"
            @click="showScannedFiles = !showScannedFiles"
          >
            <ChevronDown v-if="showScannedFiles" :size="12" />
            <ChevronRight v-else :size="12" />
            日志文件（已选 {{ selectedFiles.length }}/{{ snapshot.scannedFiles.length }}）
          </button>
          <span class="ml-auto text-[11px] text-muted-foreground tabular-nums">
            命中 {{ filteredEntries.length }} / {{ snapshot?.entries.length ?? 0 }} 条
          </span>
        </div>

        <div
          v-if="showScannedFiles && snapshot && snapshot.scannedFiles.length > 0"
          class="max-h-36 shrink-0 overflow-auto border-b border-border/60 bg-muted/20 px-4 py-2 text-[11px]"
        >
          <div class="mb-1.5 flex items-center gap-2">
            <span class="text-muted-foreground">选择要扫描的日志文件（默认全选）：</span>
            <button
              type="button"
              class="rounded border border-border bg-background px-1.5 py-0.5 text-[10px] hover:bg-accent"
              @click="selectAllLogFiles()"
            >
              全选
            </button>
            <button
              type="button"
              class="rounded border border-border bg-background px-1.5 py-0.5 text-[10px] hover:bg-accent"
              @click="selectedFiles = []"
            >
              清空
            </button>
            <button
              type="button"
              class="rounded bg-primary px-2 py-0.5 text-[10px] text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
              :disabled="loading || selectedFiles.length === 0"
              @click="loadLogs()"
            >
              按选中文件查询
            </button>
          </div>
          <div class="grid grid-cols-1 gap-1 sm:grid-cols-2">
            <div
              v-for="file in snapshot.scannedFiles"
              :key="file"
              class="flex items-center gap-1.5 rounded px-1 py-0.5 hover:bg-accent/50"
            >
              <label class="flex min-w-0 flex-1 cursor-pointer items-center gap-1.5 font-mono text-muted-foreground">
                <input
                  type="checkbox"
                  class="size-3 shrink-0 accent-primary"
                  :checked="selectedFiles.includes(file)"
                  @change="toggleLogFile(file)"
                />
                <span class="truncate" :title="file">{{ file }}</span>
              </label>
              <button
                type="button"
                class="shrink-0 rounded border border-border/70 px-1 py-0.2 text-[10px] text-muted-foreground hover:bg-accent hover:text-foreground"
                title="仅扫描此单个日志文件"
                @click="selectOnlyLogFile(file)"
              >
                单选
              </button>
            </div>
          </div>
        </div>

        <div v-if="errorText" class="shrink-0 bg-destructive/10 px-4 py-2 text-xs text-destructive">
          {{ errorText }}
        </div>

        <div class="min-h-0 flex-1 overflow-auto px-4 py-2">
          <div v-if="loading && !snapshot" class="py-12 text-center text-xs text-muted-foreground">
            正在检索远程 Web 访问日志（/proc/{{ pid ?? "?" }}/fd 及常见日志目录）...
          </div>

          <table v-else :class="TABLE.page.table" aria-label="近期 Web 请求记录">
            <thead :class="TABLE.page.head">
              <tr :class="TABLE.page.headRow">
                <th class="w-36 text-left" :class="TABLE.page.headCell">时间</th>
                <th class="w-40 text-left" :class="TABLE.page.headCell">站点</th>
                <th class="w-16 text-left" :class="TABLE.page.headCell">方法</th>
                <th class="text-left" :class="TABLE.page.headCell">请求接口 / 路径</th>
                <th class="w-16 text-center" :class="TABLE.page.headCell">状态</th>
                <th class="w-64 text-left" :class="TABLE.page.headCell">User-Agent</th>
              </tr>
            </thead>
            <tbody>
              <template v-for="(row, index) in filteredEntries" :key="`${row.time}-${index}`">
                <tr
                  :class="[rowClass('page'), 'cursor-pointer']"
                  title="点击展开原始日志与来源文件"
                  @click="expandedRowIndex = expandedRowIndex === index ? null : index"
                >
                  <td class="truncate font-mono text-[11px] text-muted-foreground" :class="TABLE.page.cell">
                    {{ row.time || "-" }}
                  </td>
                  <td class="truncate font-mono text-xs" :class="TABLE.page.cell" :title="row.site">
                    {{ row.site || "-" }}
                  </td>
                  <td class="font-mono text-xs font-semibold" :class="[TABLE.page.cell, methodClass(row.method)]">
                    {{ row.method || "-" }}
                  </td>
                  <td class="max-w-0 truncate font-mono text-xs" :class="TABLE.page.cell" :title="row.path">
                    <span class="inline-flex max-w-full items-center gap-1">
                      <span class="min-w-0 truncate">{{ row.path || row.rawLine }}</span>
                      <button
                        v-if="row.path"
                        type="button"
                        class="shrink-0 text-muted-foreground/60 hover:text-foreground"
                        title="复制请求路径"
                        @click.stop="copyText(`path-${index}`, row.path)"
                      >
                        <Check v-if="copiedKey === `path-${index}`" :size="11" class="text-emerald-500" />
                        <Copy v-else :size="11" />
                      </button>
                    </span>
                  </td>
                  <td class="text-center" :class="TABLE.page.cell">
                    <span
                      v-if="row.status"
                      class="inline-block rounded px-1.5 py-0.5 font-mono text-[11px] font-medium"
                      :class="statusClass(row.status)"
                    >
                      {{ row.status }}
                    </span>
                    <span v-else class="text-muted-foreground">-</span>
                  </td>
                  <td
                    class="max-w-0 truncate text-xs text-muted-foreground"
                    :class="TABLE.page.cell"
                    :title="row.userAgent"
                  >
                    <span class="inline-flex max-w-full items-center gap-1">
                      <span class="min-w-0 truncate">{{ row.userAgent || "-" }}</span>
                      <button
                        v-if="row.userAgent"
                        type="button"
                        class="shrink-0 text-muted-foreground/60 hover:text-foreground"
                        title="复制 User-Agent"
                        @click.stop="copyText(`ua-${index}`, row.userAgent)"
                      >
                        <Check v-if="copiedKey === `ua-${index}`" :size="11" class="text-emerald-500" />
                        <Copy v-else :size="11" />
                      </button>
                    </span>
                  </td>
                </tr>
                <tr v-if="expandedRowIndex === index" class="bg-muted/25">
                  <td colspan="6" :class="TABLE.page.cell">
                    <div class="py-1 text-[11px]">
                      <div class="mb-1 flex flex-wrap items-center gap-3 text-muted-foreground">
                        <span
                          >日志文件：<code class="font-mono text-foreground">{{ row.logFile }}</code></span
                        >
                        <span v-if="row.referer"
                          >Referer：<code class="font-mono text-foreground">{{ row.referer }}</code></span
                        >
                        <span v-if="row.bytes"
                          >响应字节：<code class="font-mono text-foreground">{{ row.bytes }}</code></span
                        >
                      </div>
                      <div class="break-all rounded bg-background/80 p-2 font-mono text-[11px] text-muted-foreground">
                        {{ row.rawLine }}
                      </div>
                    </div>
                  </td>
                </tr>
              </template>
              <tr v-if="!loading && filteredEntries.length === 0">
                <td colspan="6" :class="TABLE.page.emptyCell">
                  未在最近日志中匹配到 {{ ip }} 的 Web 访问记录（可能为非 HTTP/HTTPS 连接，或日志文件位于非标准路径）
                </td>
              </tr>
            </tbody>
          </table>
        </div>
      </div>
    </div>
  </Teleport>
</template>
