<script setup lang="ts">
/**
 * 网站日志查看与历史检索板块：
 * - 实时查看（tail 模式）：自动发现 Web 日志目录或手输路径，支持自定义行数、包含/排除过滤、正则、大小写、自动刷新。
 * - 历史搜索（grep 模式）：全文件关键词/正则搜索、前后上下文行数与行号展示。
 *
 * @author Silence
 * @created 2026-12-07
 */
import {
  Copy,
  FileText,
  History,
  Pause,
  Play,
  Radar,
  RefreshCw,
  RotateCcw,
  Search,
  Terminal,
  Trash2,
  WrapText,
} from "@lucide/vue";
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from "vue";

import Select, { type SelectOption } from "@/components/ui/Select.vue";
import { backend } from "@/lib/backend/api";
import { hostWebLogList, hostWebLogSearch, hostWebLogTail } from "@/lib/backend/hostSecurity";
import { useIpGeo } from "@/lib/monitor/ipGeo"; // [custom] 网站日志行首 IP 归属地查询
import { type WebLogSearchHistoryEntry, useWebLogSearchHistory } from "@/lib/monitor/searchHistory";
import { collectUniqueIps, extractFirstIpFromLogLine, stripGrepLineNumberPrefix } from "@/lib/monitor/webLogLineTools"; // [custom] 网站日志去行号与 IP 提取工具
import { ingestExternalLogLines, openTerminalIpExtractor } from "@/lib/terminal/terminalIpExtractor";
import { useMonitorStore } from "@/stores/monitor";

const props = defineProps<{
  live: boolean;
  active: boolean;
}>();

const monitor = useMonitorStore();
const handle = computed(() => (props.live ? (monitor.target?.handle ?? null) : null));

const mode = ref<"tail" | "history">("tail");
const discoveredFiles = ref<string[]>([]);
const currentFile = ref("");
const loading = ref(false);
const errorText = ref<string | null>(null);
const lines = ref<string[]>([]);
const logContainer = ref<HTMLElement | null>(null);

// 实时 tail 参数
const tailLines = ref(200);
const includePattern = ref("");
const excludePattern = ref("");
const isRegex = ref(false);
const excludeRegex = ref(true);
const caseSensitive = ref(false);
const wordWrap = ref(false);
const autoFollow = ref(true);
const polling = ref(false);
const pollIntervalSec = ref(2);
const lastIngestedTailLine = ref("");
// [custom] 实时查看与历史搜索共用的时间戳正则提取转换配置（例如 [timestamp]=(\d{10,13})）
const timestampPattern = ref("");
// [custom] 实时与历史共用的行首显示 IP 归属地开关；以及历史搜索专用的去除源文件行号开关
const showIpGeo = ref(false);
const stripHistoryLineNumber = ref(false);
const { lookup: lookupIpGeo, locationOf: ipLocationOf } = useIpGeo();

const discoveredFileOptions = computed<SelectOption[]>(() =>
  discoveredFiles.value.map((file) => ({ value: file, label: file })),
);

/**
 * 编译用户设置的时间戳提取正则（支持捕获组，如 `[timestamp]=(\d{10,13})`）。
 * @author Silence
 * @created 2026-12-08
 */
const compiledTimestampRegex = computed<{ re: RegExp | null; err: string | null }>(() => {
  const raw = timestampPattern.value.trim();
  if (!raw) return { re: null, err: null };
  try {
    return { re: new RegExp(raw, "g"), err: null };
  } catch (e) {
    return { re: null, err: e instanceof Error ? e.message : "正则表达式无效" };
  }
});

/**
 * 将 10 位秒级或 13 位毫秒级时间戳格式化为 `YYYY-MM-DD HH:mm:ss`。
 * @author Silence
 * @created 2026-12-08
 */
function formatUnixTimestamp(rawDigits: string): string | null {
  if (!/^\d{10}(\d{3})?$/.test(rawDigits)) return null;
  const num = Number(rawDigits);
  const ms = rawDigits.length === 10 ? num * 1000 : num;
  if (!Number.isFinite(ms)) return null;
  const d = new Date(ms);
  if (Number.isNaN(d.getTime())) return null;
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

/**
 * 从单行日志中按正则提取时间戳并转换为 `YYYY-MM-DD HH:mm:ss` 展示文本。
 * @author Silence
 * @created 2026-12-08
 */
function extractFormattedTimestamps(line: string): string {
  const re = compiledTimestampRegex.value.re;
  if (!re) return "";
  re.lastIndex = 0;
  const formatted: string[] = [];
  let match: RegExpExecArray | null;
  let guard = 0;
  while ((match = re.exec(line)) !== null && guard < 10) {
    guard += 1;
    const candidate = match[1] ?? match[0] ?? "";
    const digitsMatch = /\d{13}|\d{10}/.exec(candidate);
    if (digitsMatch) {
      const ts = formatUnixTimestamp(digitsMatch[0]);
      if (ts && !formatted.includes(ts)) {
        formatted.push(ts);
      }
    }
    if (match[0].length === 0) {
      re.lastIndex += 1;
    }
  }
  return formatted.join(" | ");
}

// 历史搜索参数与耗时进度
const historyPattern = ref("");
const historyRegex = ref(true);
const historyCaseSensitive = ref(false);
const beforeLines = ref(0);
const afterLines = ref(0);
const historyLimit = ref(300);
const searchElapsedSec = ref(0);
let searchTimer: number | null = null;

// 网站日志历史搜索记录
const {
  history: logSearchHistory,
  record: recordLogHistory,
  remove: removeLogHistory,
  clear: clearLogHistory,
} = useWebLogSearchHistory();
const historyPanelOpen = ref(false);
const historyMenu = ref<{ x: number; y: number; entry: WebLogSearchHistoryEntry } | null>(null);

/**
 * 复用一条网站日志历史搜索条件（可选立即执行历史搜索）。
 * @author Silence
 * @created 2026-12-07
 */
function applyLogHistory(entry: WebLogSearchHistoryEntry, autoRun = false): void {
  historyMenu.value = null;
  mode.value = "history";
  currentFile.value = entry.file;
  historyPattern.value = entry.pattern;
  historyRegex.value = entry.isRegex;
  historyCaseSensitive.value = entry.caseSensitive;
  beforeLines.value = entry.beforeLines;
  afterLines.value = entry.afterLines;
  historyLimit.value = entry.limit;
  if (autoRun) {
    void runHistorySearch();
  }
}

/**
 * 打开网站日志历史搜索记录的右键菜单。
 * @author Silence
 * @created 2026-12-07
 */
function openLogHistoryMenu(event: MouseEvent, entry: WebLogSearchHistoryEntry): void {
  event.preventDefault();
  const x = Math.min(event.clientX, Math.max(8, window.innerWidth - 200));
  const y = Math.min(event.clientY, Math.max(8, window.innerHeight - 140));
  historyMenu.value = { x, y, entry };
}

function closeLogHistoryMenu(): void {
  historyMenu.value = null;
}

let pollTimer: number | null = null;

/**
 * 扫描远程主机常见 Web 日志目录。
 * @author Silence
 * @created 2026-12-07
 */
async function refreshFileList(): Promise<void> {
  if (!handle.value) return;
  try {
    const list = await hostWebLogList(handle.value);
    discoveredFiles.value = list;
    if (!currentFile.value && list[0]) {
      currentFile.value = list[0];
      void runTailOnce();
    }
  } catch (err) {
    errorText.value = err instanceof Error ? err.message : String(err);
  }
}

/**
 * 执行一次实时 tail 读取，并将增量新增行实时推送给终端 IP 提取悬浮窗。
 * @author Silence
 * @created 2026-12-07
 */
async function runTailOnce(): Promise<void> {
  if (!handle.value || !currentFile.value.trim()) return;
  loading.value = true;
  errorText.value = null;
  try {
    const res = await hostWebLogTail(handle.value, currentFile.value.trim(), {
      lines: tailLines.value,
      includePattern: includePattern.value,
      excludePattern: excludePattern.value,
      isRegex: isRegex.value,
      excludeRegex: excludeRegex.value,
      caseSensitive: caseSensitive.value,
    });
    const nextLines = [...res.lines];
    // 计算增量新增行并喂给实时 IP 提取悬浮窗（若悬浮窗已打开）
    if (nextLines.length > 0) {
      const prevAnchor = lastIngestedTailLine.value;
      const anchorIdx = prevAnchor ? nextLines.lastIndexOf(prevAnchor) : -1;
      const delta = anchorIdx >= 0 ? nextLines.slice(anchorIdx + 1) : nextLines;
      if (delta.length > 0) {
        ingestExternalLogLines(delta);
      }
      lastIngestedTailLine.value = nextLines[nextLines.length - 1] ?? "";
    }
    lines.value = nextLines;
    if (autoFollow.value) {
      await nextTick();
      if (logContainer.value) {
        logContainer.value.scrollTop = logContainer.value.scrollHeight;
      }
    }
  } catch (err) {
    errorText.value = err instanceof Error ? err.message : String(err);
  } finally {
    loading.value = false;
  }
}

/**
 * 将当前过滤条件组装为原生 `tail -f` 命令并发送到当前主机 SSH 终端实时流式运行。
 * @author Silence
 * @created 2026-12-07
 */
async function runNativeTailInTerminal(): Promise<void> {
  if (!handle.value || !currentFile.value.trim()) return;
  const quote = (s: string) => `'${s.replace(/'/g, "'\\''")}'`;
  const caseFlag = caseSensitive.value ? "" : " -i";
  let cmd = `tail -n ${tailLines.value} -f -- ${quote(currentFile.value.trim())}`;
  if (includePattern.value.trim()) {
    const incFlag = isRegex.value ? "-E" : "-F";
    cmd += ` | grep --line-buffered ${incFlag}${caseFlag} -- ${quote(includePattern.value.trim())}`;
  }
  if (excludePattern.value.trim()) {
    const excFlag = excludeRegex.value ? "-E" : "-F";
    cmd += ` | grep --line-buffered -v ${excFlag}${caseFlag} -- ${quote(excludePattern.value.trim())}`;
  }
  await backend.commands.send({ kind: "terminals", handles: [handle.value] }, cmd, true, true);
  openTerminalIpExtractor(handle.value);
}

/**
 * 执行一次历史日志全文件关键词/正则检索（带实时耗时进度）。
 * @author Silence
 * @created 2026-12-07
 */
async function runHistorySearch(): Promise<void> {
  if (!handle.value || !currentFile.value.trim()) return;
  if (!historyPattern.value.trim()) {
    errorText.value = "请输入要搜索的关键词或正则表达式";
    return;
  }
  stopPolling();
  loading.value = true;
  errorText.value = null;
  // 记录本次历史日志搜索条件，便于后续一键复用
  recordLogHistory({
    file: currentFile.value.trim(),
    pattern: historyPattern.value.trim(),
    isRegex: historyRegex.value,
    caseSensitive: historyCaseSensitive.value,
    beforeLines: beforeLines.value,
    afterLines: afterLines.value,
    limit: historyLimit.value,
  });
  searchElapsedSec.value = 0;
  const startedAt = Date.now();
  if (searchTimer !== null) window.clearInterval(searchTimer);
  searchTimer = window.setInterval(() => {
    searchElapsedSec.value = Number(((Date.now() - startedAt) / 1000).toFixed(1));
  }, 200);
  try {
    const res = await hostWebLogSearch(handle.value, currentFile.value.trim(), historyPattern.value.trim(), {
      isRegex: historyRegex.value,
      caseSensitive: historyCaseSensitive.value,
      beforeLines: beforeLines.value,
      afterLines: afterLines.value,
      limit: historyLimit.value,
    });
    lines.value = [...res.lines];
  } catch (err) {
    errorText.value = err instanceof Error ? err.message : String(err);
  } finally {
    loading.value = false;
    if (searchTimer !== null) {
      window.clearInterval(searchTimer);
      searchTimer = null;
    }
  }
}

/**
 * 启动/停止实时 tail 轮询。
 * @author Silence
 * @created 2026-12-07
 */
function startPolling(): void {
  stopPolling();
  const safeSec = Math.min(300, Math.max(1, Math.floor(Number(pollIntervalSec.value) || 2)));
  pollIntervalSec.value = safeSec;
  polling.value = true;
  void runTailOnce();
  pollTimer = window.setInterval(() => {
    if (props.active && mode.value === "tail" && !loading.value) {
      void runTailOnce();
    }
  }, safeSec * 1000);
}

function stopPolling(): void {
  polling.value = false;
  if (pollTimer !== null) {
    window.clearInterval(pollTimer);
    pollTimer = null;
  }
}

function togglePolling(): void {
  if (polling.value) {
    stopPolling();
  } else {
    startPolling();
  }
}

/**
 * 计算展示用的日志行对象（按需去除历史搜索行号前缀、提取首个 IP 与格式化时间戳）。
 * @author Silence
 * @created 2026-12-08
 */
const renderedLines = computed(() => {
  const shouldStrip = mode.value === "history" && stripHistoryLineNumber.value;
  const needIp = showIpGeo.value;
  return lines.value.map((rawLine) => {
    const text = shouldStrip ? stripGrepLineNumberPrefix(rawLine) : rawLine;
    const ip = needIp ? extractFirstIpFromLogLine(text) : "";
    const ts = extractFormattedTimestamps(text);
    return { text, ip, ts };
  });
});

/**
 * 复制当前展示的全部日志内容。
 * @author Silence
 * @created 2026-12-07
 */
async function copyAllLines(): Promise<void> {
  if (renderedLines.value.length === 0) return;
  try {
    await navigator.clipboard.writeText(renderedLines.value.map((item) => item.text).join("\n"));
  } catch {
    // 忽略无剪贴板权限异常
  }
}

// [custom] 勾选“显示IP归属地”后，自动对当前展示日志中提取到的 IP 发起批量归属地查询
watch(
  [renderedLines, showIpGeo],
  ([items, enabled]) => {
    if (!enabled || items.length === 0) return;
    const ips = collectUniqueIps(items.map((item) => item.ip));
    if (ips.length > 0) {
      void lookupIpGeo(ips);
    }
  },
  { immediate: true },
);

watch(handle, (next) => {
  if (next) {
    void refreshFileList();
  }
});

watch(mode, (next) => {
  if (next === "history") {
    stopPolling();
  }
});

watch(pollIntervalSec, () => {
  if (polling.value) {
    startPolling();
  }
});

onMounted(() => {
  window.addEventListener("click", closeLogHistoryMenu);
  if (handle.value) {
    void refreshFileList();
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("click", closeLogHistoryMenu);
  stopPolling();
  if (searchTimer !== null) {
    window.clearInterval(searchTimer);
    searchTimer = null;
  }
});
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-2 p-3">
    <!-- 顶栏：模式切换 + 日志文件选择 -->
    <div class="flex shrink-0 flex-wrap items-center gap-2 border-b border-border pb-2 text-xs">
      <div class="inline-flex overflow-hidden rounded-md border border-border">
        <button
          type="button"
          class="cursor-pointer px-2.5 py-1 text-xs transition-colors"
          :class="
            mode === 'tail'
              ? 'bg-primary text-primary-foreground'
              : 'bg-background text-muted-foreground hover:bg-accent'
          "
          @click="mode = 'tail'"
        >
          实时查看 (tail)
        </button>
        <button
          type="button"
          class="cursor-pointer px-2.5 py-1 text-xs transition-colors"
          :class="
            mode === 'history'
              ? 'bg-primary text-primary-foreground'
              : 'bg-background text-muted-foreground hover:bg-accent'
          "
          @click="mode = 'history'"
        >
          历史搜索 (正则)
        </button>
      </div>

      <FileText :size="13" class="shrink-0 text-muted-foreground" />
      <Select
        v-if="discoveredFiles.length > 0"
        :model-value="currentFile"
        :options="discoveredFileOptions"
        size="compact"
        aria-label="选择日志文件"
        trigger-class="h-7 max-w-xs font-mono text-xs"
        content-class="max-w-lg font-mono"
        @update:model-value="
          currentFile = $event;
          mode === 'tail' && runTailOnce();
        "
      />
      <input
        v-model="currentFile"
        type="text"
        spellcheck="false"
        placeholder="或手动输入日志绝对路径，如 /var/log/nginx/access.log"
        class="h-7 min-w-52 flex-1 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
      />
      <button
        type="button"
        class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
        title="重新扫描 Web 日志目录"
        @click="refreshFileList()"
      >
        <RefreshCw :size="12" />
        扫描日志
      </button>
      <button
        type="button"
        class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
        :class="historyPanelOpen ? 'border-primary/50 text-primary' : ''"
        title="查看并复用历史搜索记录（支持右键复用）"
        @click="historyPanelOpen = !historyPanelOpen"
      >
        <History :size="12" />
        历史（{{ logSearchHistory.length }}）
      </button>
      <button
        type="button"
        class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
        title="打开实时 IP 提取悬浮窗（自动联动当前网站日志提取 IP 与归属地）"
        @click="openTerminalIpExtractor(handle)"
      >
        <Radar :size="12" />
        提取 IP
      </button>
      <button
        type="button"
        class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
        :class="wordWrap ? 'border-primary/40 text-primary' : ''"
        title="切换自动换行 / 水平滚动"
        @click="wordWrap = !wordWrap"
      >
        <WrapText :size="12" />
        {{ wordWrap ? "已换行" : "不换行" }}
      </button>
      <button
        type="button"
        class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
        :disabled="lines.length === 0"
        @click="copyAllLines()"
      >
        <Copy :size="12" />
        复制
      </button>
    </div>

    <!-- 实时 tail 参数栏：搜索与排除各占一行的一半，下方为行数/自定义刷新秒数/操作按钮 -->
    <div v-if="mode === 'tail'" class="flex shrink-0 flex-col gap-1.5 text-xs">
      <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <div class="flex min-w-0 items-center gap-2">
          <input
            v-model="includePattern"
            type="text"
            placeholder="包含过滤（关键词或正则）"
            class="h-7 min-w-0 flex-1 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
            @keydown.enter="runTailOnce()"
          />
          <label
            class="inline-flex shrink-0 cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none"
          >
            <input v-model="isRegex" type="checkbox" class="size-3 accent-primary" />
            包含正则
          </label>
        </div>
        <div class="flex min-w-0 items-center gap-2">
          <input
            v-model="excludePattern"
            type="text"
            placeholder="排除过滤（如 \.js|\.css|health）"
            class="h-7 min-w-0 flex-1 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
            @keydown.enter="runTailOnce()"
          />
          <label
            class="inline-flex shrink-0 cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none"
          >
            <input v-model="excludeRegex" type="checkbox" class="size-3 accent-primary" />
            正则排除
          </label>
        </div>
      </div>

      <div class="flex flex-wrap items-center gap-2">
        <label class="inline-flex cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none">
          <input v-model="caseSensitive" type="checkbox" class="size-3 accent-primary" />
          区分大小写
        </label>
        <label class="inline-flex items-center gap-1 text-[11px] text-muted-foreground">
          行数
          <input
            v-model.number="tailLines"
            type="number"
            min="10"
            max="2000"
            step="50"
            class="h-7 w-16 rounded border border-input bg-background px-1.5 text-right font-mono text-xs"
          />
        </label>
        <label
          class="inline-flex items-center gap-1 text-[11px] text-muted-foreground"
          title="自定义自动刷新间隔（1 ~ 300 秒）"
        >
          刷新
          <input
            v-model.number="pollIntervalSec"
            type="number"
            min="1"
            max="300"
            step="1"
            class="h-7 w-14 rounded border border-input bg-background px-1.5 text-right font-mono text-xs"
          />
          秒
        </label>
        <label class="inline-flex cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none">
          <input v-model="autoFollow" type="checkbox" class="size-3 accent-primary" />
          自动滚底
        </label>
        <button
          type="button"
          class="inline-flex h-7 cursor-pointer items-center gap-1 rounded px-2.5 text-xs font-medium"
          :class="
            polling ? 'bg-amber-500/20 text-amber-500 border border-amber-500/40' : 'bg-primary text-primary-foreground'
          "
          :disabled="!currentFile.trim()"
          @click="togglePolling()"
        >
          <Pause v-if="polling" :size="12" />
          <Play v-else :size="12" />
          {{ polling ? "暂停实时" : "开始实时" }}
        </button>
        <button
          type="button"
          class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-primary/40 bg-primary/10 px-2 text-xs text-primary hover:bg-primary/20"
          :disabled="!currentFile.trim() || !handle"
          title="将当前过滤条件转为原生 tail -f 发送到 SSH 终端执行，并自动打开 IP 提取悬浮窗"
          @click="runNativeTailInTerminal()"
        >
          <Terminal :size="12" />
          终端 tail -f
        </button>
        <button
          type="button"
          class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 text-xs hover:bg-accent"
          :disabled="loading || !currentFile.trim()"
          @click="runTailOnce()"
        >
          <RefreshCw :size="12" :class="{ 'animate-spin': loading }" />
          刷新
        </button>
      </div>
    </div>

    <!-- 历史正则搜索参数栏 -->
    <div v-else class="flex shrink-0 flex-wrap items-center gap-2 text-xs">
      <label class="relative flex min-w-52 flex-1 items-center">
        <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
        <input
          v-model="historyPattern"
          type="text"
          placeholder="输入关键词或正则表达式（如 50[0-9]|timeout|119\\.130）"
          class="h-7 w-full rounded border border-input bg-background pr-2 pl-7 font-mono text-xs outline-none focus:border-primary"
          @keydown.enter="runHistorySearch()"
        />
      </label>
      <label class="inline-flex cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none">
        <input v-model="historyRegex" type="checkbox" class="size-3 accent-primary" />
        正则
      </label>
      <label class="inline-flex cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none">
        <input v-model="historyCaseSensitive" type="checkbox" class="size-3 accent-primary" />
        区分大小写
      </label>
      <!-- [custom] 历史搜索结果去除 grep -n 自带的文件行号前缀 -->
      <label
        class="inline-flex cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none"
        title="去除历史搜索结果行首自带的文件行号前缀（如 123: 或 123-）"
      >
        <input v-model="stripHistoryLineNumber" type="checkbox" class="size-3 accent-primary" />
        去除搜索记录的行号
      </label>
      <label class="inline-flex items-center gap-1 text-[11px] text-muted-foreground">
        前
        <input
          v-model.number="beforeLines"
          type="number"
          min="0"
          max="15"
          class="h-7 w-12 rounded border border-input bg-background px-1 text-right font-mono text-xs"
        />
        后
        <input
          v-model.number="afterLines"
          type="number"
          min="0"
          max="15"
          class="h-7 w-12 rounded border border-input bg-background px-1 text-right font-mono text-xs"
        />
        行
      </label>
      <label class="inline-flex items-center gap-1 text-[11px] text-muted-foreground">
        上限
        <input
          v-model.number="historyLimit"
          type="number"
          min="1"
          max="3000"
          step="100"
          class="h-7 w-16 rounded border border-input bg-background px-1.5 text-right font-mono text-xs"
        />
      </label>
      <button
        type="button"
        class="inline-flex h-7 cursor-pointer items-center gap-1 rounded bg-primary px-3 text-xs text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
        :disabled="loading || !currentFile.trim() || !historyPattern.trim()"
        @click="runHistorySearch()"
      >
        <Search :size="12" />
        搜索历史
      </button>
    </div>

    <!-- [custom] 实时查看与历史搜索共用的显示 IP 归属地与时间戳正则提取转换栏 -->
    <div class="flex shrink-0 flex-wrap items-center gap-2 text-xs">
      <label
        class="inline-flex shrink-0 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 py-1 text-[11px] text-muted-foreground select-none hover:bg-accent hover:text-foreground"
        :class="showIpGeo ? 'border-primary/40 text-primary' : ''"
        title="勾选后自动提取每行日志中的 IP 并在行首显示归属地"
      >
        <input v-model="showIpGeo" type="checkbox" class="size-3 accent-primary" />
        显示IP归属地
      </label>
      <span class="shrink-0 text-[11px] text-muted-foreground">时间戳提取转换</span>
      <input
        v-model="timestampPattern"
        type="text"
        spellcheck="false"
        placeholder="正则提取时间戳（如 [timestamp]=(\d{10,13})），自动转为 YYYY-MM-DD HH:mm:ss 显示到行尾"
        class="h-7 min-w-64 flex-1 rounded border bg-background px-2 font-mono text-xs outline-none focus:border-primary"
        :class="compiledTimestampRegex.err ? 'border-destructive' : 'border-input'"
      />
      <button
        v-if="!timestampPattern"
        type="button"
        class="h-7 shrink-0 cursor-pointer rounded border border-border bg-background px-2 text-[11px] text-muted-foreground hover:bg-accent hover:text-foreground"
        title="快速填入示例正则 [timestamp]=(\d{10,13})"
        @click="timestampPattern = '[timestamp]=(\\d{10,13})'"
      >
        填入示例
      </button>
      <span v-if="compiledTimestampRegex.err" class="text-[11px] text-destructive">
        {{ compiledTimestampRegex.err }}
      </span>
    </div>

    <!-- 网站日志历史搜索记录抽屉 -->
    <div v-if="historyPanelOpen" class="shrink-0 space-y-1.5 rounded-md border border-border bg-muted/20 p-2.5 text-xs">
      <div class="flex items-center justify-between text-[11px] text-muted-foreground">
        <span>历史日志搜索记录（单击或右键任意条可复用条件 / 立即搜索）</span>
        <button
          v-if="logSearchHistory.length > 0"
          type="button"
          class="cursor-pointer text-destructive/80 hover:text-destructive"
          @click="clearLogHistory()"
        >
          清空历史
        </button>
      </div>
      <div v-if="logSearchHistory.length === 0" class="py-3 text-center text-[11px] text-muted-foreground">
        暂无历史日志搜索记录，在「历史搜索」模式执行搜索后将自动记录
      </div>
      <div v-else class="max-h-36 space-y-1 overflow-auto">
        <div
          v-for="entry in logSearchHistory"
          :key="entry.id"
          class="flex cursor-pointer items-center gap-2 rounded border border-transparent px-2 py-1 hover:border-border hover:bg-accent/50"
          title="单击复用条件，右键可选择复用并立即搜索"
          @click="applyLogHistory(entry, false)"
          @contextmenu="openLogHistoryMenu($event, entry)"
        >
          <span class="shrink-0 font-mono text-[10px] text-muted-foreground">{{ entry.savedAt.slice(5, 16) }}</span>
          <span class="max-w-52 truncate font-mono text-primary">{{ entry.file }}</span>
          <span class="truncate font-mono text-foreground">「{{ entry.pattern }}」</span>
          <span v-if="entry.isRegex" class="rounded bg-amber-500/15 px-1 text-[10px] text-amber-500">正则</span>
          <span
            v-if="entry.beforeLines > 0 || entry.afterLines > 0"
            class="font-mono text-[10px] text-muted-foreground"
          >
            前{{ entry.beforeLines }}/后{{ entry.afterLines }}行
          </span>
          <button
            type="button"
            class="ml-auto shrink-0 cursor-pointer text-muted-foreground hover:text-primary"
            title="复用并立即搜索"
            @click.stop="applyLogHistory(entry, true)"
          >
            <Play :size="11" />
          </button>
          <button
            type="button"
            class="shrink-0 cursor-pointer text-muted-foreground hover:text-destructive"
            title="删除该历史记录"
            @click.stop="removeLogHistory(entry.id)"
          >
            <Trash2 :size="11" />
          </button>
        </div>
      </div>
    </div>

    <p v-if="errorText" class="shrink-0 rounded bg-destructive/10 px-3 py-1.5 text-xs text-destructive">
      {{ errorText }}
    </p>

    <!-- 历史搜索加载进度条 -->
    <div
      v-if="loading && mode === 'history'"
      class="shrink-0 space-y-1 rounded-md border border-primary/30 bg-primary/5 px-3 py-2 text-xs"
    >
      <div class="flex items-center justify-between text-primary">
        <span class="inline-flex items-center gap-1.5">
          <RefreshCw :size="12" class="animate-spin" />
          正在全文件检索历史日志...
        </span>
        <span class="font-mono text-[11px] tabular-nums">已耗时 {{ searchElapsedSec.toFixed(1) }}s</span>
      </div>
      <div class="h-1.5 w-full overflow-hidden rounded-full bg-muted">
        <div class="h-full w-1/3 animate-pulse rounded-full bg-primary" />
      </div>
    </div>

    <div class="flex shrink-0 items-center justify-between text-[11px] text-muted-foreground">
      <span class="truncate font-mono">{{ currentFile || "未选择日志文件" }}</span>
      <span class="tabular-nums">共 {{ lines.length }} 行</span>
    </div>

    <!-- 日志输出区 -->
    <div
      ref="logContainer"
      class="min-h-0 flex-1 overflow-auto rounded-md border border-border bg-[#0d1016] p-2.5 font-mono text-[11px] leading-relaxed text-zinc-200 select-text"
    >
      <div v-if="lines.length === 0" class="py-10 text-center text-muted-foreground">
        {{ loading ? "正在读取日志..." : "暂无日志内容，选择日志文件后点击“开始实时”或“搜索历史”" }}
      </div>
      <div
        v-for="(item, idx) in renderedLines"
        :key="idx"
        class="border-b border-white/5 py-0.5 hover:bg-white/5"
        :class="wordWrap ? 'whitespace-pre-wrap break-all' : 'whitespace-pre'"
      >
        <span class="mr-2 inline-block w-8 select-none text-right text-zinc-500">{{ idx + 1 }}</span
        ><span
          v-if="showIpGeo && item.ip"
          class="mr-2 inline-block rounded bg-sky-500/15 px-1.5 py-0.2 text-[10px] text-sky-300"
          :title="`IP: ${item.ip}`"
          >[{{ ipLocationOf(item.ip) }}]</span
        >{{ item.text
        }}<span
          v-if="item.ts"
          class="ml-2 inline-block rounded bg-emerald-500/15 px-1.5 py-0.2 text-[10px] text-emerald-400"
        >
          [{{ item.ts }}]
        </span>
      </div>
    </div>

    <!-- 历史记录右键菜单 -->
    <Teleport to="body">
      <div
        v-if="historyMenu"
        class="fixed z-50 w-44 rounded-md border border-border bg-card p-1 text-xs text-card-foreground shadow-xl"
        :style="{ left: `${historyMenu.x}px`, top: `${historyMenu.y}px` }"
        @click.stop
      >
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-accent"
          @click="applyLogHistory(historyMenu.entry, false)"
        >
          <RotateCcw :size="12" class="text-muted-foreground" />
          <span>复用搜索条件</span>
        </button>
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left text-primary hover:bg-accent"
          @click="applyLogHistory(historyMenu.entry, true)"
        >
          <Play :size="12" />
          <span>复用并立即搜索</span>
        </button>
        <div class="my-1 h-px bg-border" />
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left text-destructive hover:bg-destructive/10"
          @click="
            removeLogHistory(historyMenu.entry.id);
            historyMenu = null;
          "
        >
          <Trash2 :size="12" />
          <span>删除该记录</span>
        </button>
      </div>
    </Teleport>
  </div>
</template>
