<script setup lang="ts">
/**
 * 远程文件内容高级搜索板块：
 * 支持指定目录或单个文件、多后缀过滤、按新建/更新时间段筛选、关键词或正则表达式搜索、
 * 可选提取匹配位置前后 N 行上下文、自动输出到远程指定目录或文件，
 * 并展示文件大小、创建/修改时间、权限、拥有者，支持右键复制路径、在线编辑与打开对应目录。
 *
 * @author Silence
 * @created 2026-12-07
 */
import {
  Check,
  Copy,
  FilePenLine,
  FileSearch,
  FolderOpen,
  FolderOutput,
  History,
  Play,
  RotateCcw,
  Search,
  Trash2,
} from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";

import FileEditor from "@/components/files/FileEditor.vue";
import {
  type FileContentSearchResult,
  type FileSearchMatchItem,
  hostFileContentSearch,
} from "@/lib/backend/hostSecurity";
import { formatSize } from "@/lib/files/format";
import { pendingFileSearchTarget } from "@/lib/menu/sessionOpsCustom";
import { type FileSearchHistoryEntry, useFileSearchHistory } from "@/lib/monitor/searchHistory";
import { TABLE, rowClass } from "@/lib/table";
import { useFilesStore } from "@/stores/files";
import { useMonitorStore } from "@/stores/monitor";
import { type FilesTab, useTerminalsStore } from "@/stores/terminals";
import type { Session } from "@/types/session";

const props = defineProps<{
  live: boolean;
  active: boolean;
  session?: Session;
}>();

const monitor = useMonitorStore();
const terminals = useTerminalsStore();
const filesStore = useFilesStore();
const handle = computed(() => (props.live ? (monitor.target?.handle ?? null) : null));

const targetPath = ref("/www/wwwroot");

/**
 * 监听从文件浏览器右键「搜索内容」传递过来的预填路径，自动写入目标路径输入框。
 * @author Silence
 * @created 2026-12-07
 */
watch(
  pendingFileSearchTarget,
  (pending) => {
    if (!pending) return;
    if (props.session?.id && pending.sessionId !== props.session.id) return;
    targetPath.value = pending.path;
    pendingFileSearchTarget.value = null;
    flashFeedback(`已自动填入路径：${pending.path}`);
  },
  { immediate: true },
);
const extensions = ref("");
const timeFrom = ref("");
const timeTo = ref("");
const pattern = ref("");
const fileNameOnly = ref(false);
const dedupeFiles = ref(false);
const isRegex = ref(false);
const caseSensitive = ref(false);
const extractContext = ref(false);
const beforeLines = ref(2);
const afterLines = ref(2);
const maxResults = ref(200);
const outputPath = ref("");

const loading = ref(false);
const errorText = ref<string | null>(null);
const feedbackText = ref<string | null>(null);
const result = ref<FileContentSearchResult | null>(null);
const lastSearchUsedContext = ref(false);
const copied = ref(false);

// 右键菜单、历史搜索记录与原生文件编辑器状态
const {
  history: searchHistory,
  record: recordSearchHistory,
  remove: removeHistoryItem,
  clear: clearSearchHistory,
} = useFileSearchHistory();
const historyPanelOpen = ref(false);
const historyMenu = ref<{ x: number; y: number; entry: FileSearchHistoryEntry } | null>(null);
const contextMenu = ref<{ x: number; y: number; item: FileSearchMatchItem } | null>(null);
const editorOpen = ref(false);
const editorHandle = ref("");
const editorPath = ref("");

/**
 * 将历史搜索记录中的全套条件回填到当前表单（可选立即执行搜索）。
 * @author Silence
 * @created 2026-12-07
 */
function applyHistoryEntry(entry: FileSearchHistoryEntry, autoRun = false): void {
  historyMenu.value = null;
  targetPath.value = entry.targetPath;
  extensions.value = entry.extensions;
  timeFrom.value = entry.timeFrom;
  timeTo.value = entry.timeTo;
  pattern.value = entry.pattern;
  fileNameOnly.value = entry.fileNameOnly;
  dedupeFiles.value = entry.dedupeFiles;
  isRegex.value = entry.isRegex;
  caseSensitive.value = entry.caseSensitive;
  extractContext.value = entry.extractContext;
  beforeLines.value = entry.beforeLines;
  afterLines.value = entry.afterLines;
  maxResults.value = entry.maxResults;
  outputPath.value = entry.outputPath;
  flashFeedback("已复用历史搜索条件");
  if (autoRun) {
    void runSearch();
  }
}

/**
 * 打开历史搜索记录条目的右键菜单（复用条件 / 复用并立即搜索 / 删除）。
 * @author Silence
 * @created 2026-12-07
 */
function openHistoryMenu(event: MouseEvent, entry: FileSearchHistoryEntry): void {
  event.preventDefault();
  contextMenu.value = null;
  const x = Math.min(event.clientX, Math.max(8, window.innerWidth - 200));
  const y = Math.min(event.clientY, Math.max(8, window.innerHeight - 140));
  historyMenu.value = { x, y, entry };
}

/** 经过“过滤重复文件”处理后的展示结果列表。 */
const displayedItems = computed<readonly FileSearchMatchItem[]>(() => {
  const list = result.value?.items ?? [];
  if (!dedupeFiles.value) {
    return list;
  }
  const seen = new Set<string>();
  return list.filter((item) => {
    const key = item.file.trim();
    if (!key) return true;
    if (seen.has(key)) return false;
    seen.add(key);
    return true;
  });
});

/**
 * 执行远程文件内容搜索（并按需自动导出结果到远程目录/文件）。
 * @author Silence
 * @created 2026-12-07
 */
async function runSearch(): Promise<void> {
  if (!handle.value) {
    errorText.value = "当前主机未建立活跃 SSH 会话";
    return;
  }
  if (!targetPath.value.trim()) {
    errorText.value = "请输入要搜索的目录或文件路径";
    return;
  }
  loading.value = true;
  errorText.value = null;
  const useContext = extractContext.value && (beforeLines.value > 0 || afterLines.value > 0);
  // 记录本次搜索条件到历史列表，便于后续复用
  recordSearchHistory({
    targetPath: targetPath.value.trim(),
    extensions: extensions.value.trim(),
    timeFrom: timeFrom.value.trim(),
    timeTo: timeTo.value.trim(),
    pattern: pattern.value.trim(),
    fileNameOnly: fileNameOnly.value,
    dedupeFiles: dedupeFiles.value,
    isRegex: isRegex.value,
    caseSensitive: caseSensitive.value,
    extractContext: extractContext.value,
    beforeLines: beforeLines.value,
    afterLines: afterLines.value,
    maxResults: maxResults.value,
    outputPath: outputPath.value.trim(),
  });
  try {
    result.value = await hostFileContentSearch(handle.value, {
      targetPath: targetPath.value.trim(),
      extensions: extensions.value.trim() || undefined,
      timeFrom: timeFrom.value.trim() || undefined,
      timeTo: timeTo.value.trim() || undefined,
      pattern: pattern.value.trim() || undefined,
      fileNameOnly: fileNameOnly.value,
      isRegex: isRegex.value,
      caseSensitive: caseSensitive.value,
      beforeLines: !fileNameOnly.value && useContext ? beforeLines.value : 0,
      afterLines: !fileNameOnly.value && useContext ? afterLines.value : 0,
      maxResults: maxResults.value,
      outputPath: outputPath.value.trim() || undefined,
    });
    lastSearchUsedContext.value = !fileNameOnly.value && useContext;
  } catch (err) {
    errorText.value = err instanceof Error ? err.message : String(err);
    result.value = null;
  } finally {
    loading.value = false;
  }
}

/**
 * 展示短暂操作提示。
 * @author Silence
 * @created 2026-12-07
 */
function flashFeedback(msg: string): void {
  feedbackText.value = msg;
  window.setTimeout(() => {
    if (feedbackText.value === msg) {
      feedbackText.value = null;
    }
  }, 3000);
}

/**
 * 打开结果行/卡片的右键菜单（复制路径 / 编辑 / 打开对应目录）。
 * @author Silence
 * @created 2026-12-07
 */
function openItemMenu(event: MouseEvent, item: FileSearchMatchItem): void {
  if (!item.file) return;
  event.preventDefault();
  const x = Math.min(event.clientX, Math.max(8, window.innerWidth - 200));
  const y = Math.min(event.clientY, Math.max(8, window.innerHeight - 140));
  contextMenu.value = { x, y, item };
}

function closeItemMenu(): void {
  contextMenu.value = null;
  historyMenu.value = null;
}

/**
 * 提取远程文件的父目录路径。
 * @author Silence
 * @created 2026-12-07
 */
function parentDirectory(filePath: string): string {
  const idx = filePath.lastIndexOf("/");
  if (idx <= 0) return "/";
  return filePath.slice(0, idx);
}

/**
 * 确保当前会话已建立 SFTP 文件通道并返回其 handle。
 * @author Silence
 * @created 2026-12-07
 */
async function ensureSftpHandle(focusTab: boolean): Promise<string | null> {
  if (!props.session) {
    errorText.value = "未关联会话，无法打开 SFTP 文件通道";
    return null;
  }
  await terminals.openFiles(props.session, { focus: focusTab });
  const filesTab = terminals.tabs.find(
    (tab): tab is FilesTab => tab.kind === "files" && tab.session.id === props.session!.id && tab.handle !== null,
  );
  if (!filesTab?.handle) {
    errorText.value = "未能建立该主机的 SFTP 文件通道";
    return null;
  }
  return filesTab.handle;
}

/**
 * 复制文件路径到剪贴板。
 * @author Silence
 * @created 2026-12-07
 */
async function copyFilePath(filePath: string): Promise<void> {
  closeItemMenu();
  try {
    await navigator.clipboard.writeText(filePath);
    flashFeedback(`已复制路径：${filePath}`);
  } catch {
    errorText.value = "复制到剪贴板失败";
  }
}

/**
 * 在文件管理器中打开该文件所在的目录。
 * @author Silence
 * @created 2026-12-07
 */
async function openParentFolder(filePath: string): Promise<void> {
  closeItemMenu();
  const sftp = await ensureSftpHandle(true);
  if (!sftp) return;
  const dir = parentDirectory(filePath);
  await filesStore.navigate(sftp, dir);
}

/**
 * 使用 7Shell 内置远程文件编辑器打开并编辑该文件。
 * @author Silence
 * @created 2026-12-07
 */
async function editRemoteFile(filePath: string): Promise<void> {
  closeItemMenu();
  const sftp = await ensureSftpHandle(false);
  if (!sftp) return;
  editorHandle.value = sftp;
  editorPath.value = filePath;
  editorOpen.value = true;
}

/**
 * 复制全部搜索结果文本。
 * @author Silence
 * @created 2026-12-07
 */
async function copyAll(): Promise<void> {
  if (!result.value?.rawOutput) return;
  try {
    await navigator.clipboard.writeText(result.value.rawOutput);
    copied.value = true;
    window.setTimeout(() => {
      copied.value = false;
    }, 1500);
  } catch {
    // 忽略无剪贴板权限异常
  }
}

onMounted(() => {
  window.addEventListener("click", closeItemMenu);
});

onBeforeUnmount(() => {
  window.removeEventListener("click", closeItemMenu);
});
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-2.5 p-3">
    <!-- 搜索条件表单 -->
    <div class="shrink-0 space-y-2 rounded-md border border-border bg-card/40 p-3 text-xs">
      <div class="grid grid-cols-1 gap-2 md:grid-cols-3">
        <label class="flex flex-col gap-1">
          <span class="text-[11px] text-muted-foreground">目录或文件路径</span>
          <input
            v-model="targetPath"
            type="text"
            spellcheck="false"
            placeholder="/www/wwwroot 或 /etc/nginx/nginx.conf"
            class="h-7 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
          />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-[11px] text-muted-foreground">文件后缀（逗号分隔，留空不限）</span>
          <input
            v-model="extensions"
            type="text"
            spellcheck="false"
            placeholder="php,js,vue,conf,log"
            class="h-7 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
          />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-[11px] text-muted-foreground">关键词 / 正则表达式（留空则仅列符合文件）</span>
          <input
            v-model="pattern"
            type="text"
            spellcheck="false"
            placeholder="如 eval\(|password|error"
            class="h-7 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
            @keydown.enter="runSearch()"
          />
        </label>
      </div>

      <div class="grid grid-cols-1 gap-2 md:grid-cols-3">
        <label class="flex flex-col gap-1">
          <span class="text-[11px] text-muted-foreground">新建/更新起始时间（可选）</span>
          <input
            v-model="timeFrom"
            type="text"
            spellcheck="false"
            placeholder="2026-12-01 00:00:00"
            class="h-7 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
          />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-[11px] text-muted-foreground">新建/更新截止时间（可选）</span>
          <input
            v-model="timeTo"
            type="text"
            spellcheck="false"
            placeholder="2026-12-07 23:59:59"
            class="h-7 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
          />
        </label>
        <label class="flex flex-col gap-1">
          <span class="flex items-center gap-1 text-[11px] text-muted-foreground">
            <FolderOutput :size="11" />
            结果自动输出到远程目录或文件（可选）
          </span>
          <input
            v-model="outputPath"
            type="text"
            spellcheck="false"
            placeholder="/tmp/search_out/ 或 /tmp/result.txt"
            class="h-7 rounded border border-input bg-background px-2 font-mono text-xs outline-none focus:border-primary"
          />
        </label>
      </div>

      <div class="flex flex-wrap items-center gap-3 pt-1">
        <label class="inline-flex cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none">
          <input v-model="fileNameOnly" type="checkbox" class="size-3 accent-primary" />
          只搜索文件名
        </label>
        <label class="inline-flex cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none">
          <input v-model="dedupeFiles" type="checkbox" class="size-3 accent-primary" />
          过滤重复文件
        </label>
        <label class="inline-flex cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none">
          <input v-model="isRegex" type="checkbox" class="size-3 accent-primary" />
          正则表达式 (grep -E)
        </label>
        <label class="inline-flex cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none">
          <input v-model="caseSensitive" type="checkbox" class="size-3 accent-primary" />
          区分大小写
        </label>
        <label
          v-if="!fileNameOnly"
          class="inline-flex cursor-pointer items-center gap-1 text-[11px] text-muted-foreground select-none"
        >
          <input v-model="extractContext" type="checkbox" class="size-3 accent-primary" />
          提取前后行
        </label>
        <label
          v-if="!fileNameOnly && extractContext"
          class="inline-flex items-center gap-1 text-[11px] text-muted-foreground"
        >
          前
          <input
            v-model.number="beforeLines"
            type="number"
            min="0"
            max="20"
            class="h-6 w-12 rounded border border-input bg-background px-1 text-right font-mono text-xs"
          />
          行 / 后
          <input
            v-model.number="afterLines"
            type="number"
            min="0"
            max="20"
            class="h-6 w-12 rounded border border-input bg-background px-1 text-right font-mono text-xs"
          />
          行
        </label>
        <label class="inline-flex items-center gap-1 text-[11px] text-muted-foreground">
          最多返回
          <input
            v-model.number="maxResults"
            type="number"
            min="1"
            max="2000"
            step="50"
            class="h-6 w-16 rounded border border-input bg-background px-1.5 text-right font-mono text-xs"
          />
          条
        </label>

        <div class="ml-auto flex items-center gap-2">
          <button
            type="button"
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
            :class="historyPanelOpen ? 'border-primary/50 text-primary' : ''"
            title="查看并复用历史搜索条件（支持右键复用）"
            @click="historyPanelOpen = !historyPanelOpen"
          >
            <History :size="12" />
            历史记录（{{ searchHistory.length }}）
          </button>
          <button
            v-if="result?.rawOutput"
            type="button"
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded border border-border bg-background px-2.5 text-xs hover:bg-accent"
            @click="copyAll()"
          >
            <Check v-if="copied" :size="12" class="text-emerald-500" />
            <Copy v-else :size="12" />
            {{ copied ? "已复制" : "复制全部" }}
          </button>
          <button
            type="button"
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded bg-primary px-3 text-xs font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
            :disabled="loading || !handle"
            @click="runSearch()"
          >
            <Search :size="12" />
            {{ loading ? "搜索中..." : "开始搜索" }}
          </button>
        </div>
      </div>
    </div>

    <!-- 历史搜索记录抽屉（支持点击或右键复用条件） -->
    <div v-if="historyPanelOpen" class="shrink-0 space-y-1.5 rounded-md border border-border bg-muted/20 p-2.5 text-xs">
      <div class="flex items-center justify-between text-[11px] text-muted-foreground">
        <span>历史搜索记录（单击或右键任意条可复用条件 / 立即搜索）</span>
        <button
          v-if="searchHistory.length > 0"
          type="button"
          class="cursor-pointer text-destructive/80 hover:text-destructive"
          @click="clearSearchHistory()"
        >
          清空历史
        </button>
      </div>
      <div v-if="searchHistory.length === 0" class="py-3 text-center text-[11px] text-muted-foreground">
        暂无历史搜索记录，执行一次搜索后将自动保存条件
      </div>
      <div v-else class="max-h-36 space-y-1 overflow-auto">
        <div
          v-for="entry in searchHistory"
          :key="entry.id"
          class="flex cursor-pointer items-center gap-2 rounded border border-transparent px-2 py-1 hover:border-border hover:bg-accent/50"
          title="单击复用条件，右键可选择复用并立即搜索"
          @click="applyHistoryEntry(entry, false)"
          @contextmenu="openHistoryMenu($event, entry)"
        >
          <span class="shrink-0 font-mono text-[10px] text-muted-foreground">{{ entry.savedAt.slice(5, 16) }}</span>
          <span class="max-w-44 truncate font-mono text-primary">{{ entry.targetPath }}</span>
          <span v-if="entry.pattern" class="truncate font-mono text-foreground">「{{ entry.pattern }}」</span>
          <span v-if="entry.extensions" class="rounded bg-muted px-1 text-[10px] text-muted-foreground"
            >.{{ entry.extensions }}</span
          >
          <span v-if="entry.fileNameOnly" class="rounded bg-sky-500/15 px-1 text-[10px] text-sky-500">仅文件名</span>
          <span v-if="entry.isRegex" class="rounded bg-amber-500/15 px-1 text-[10px] text-amber-500">正则</span>
          <span v-if="entry.timeFrom || entry.timeTo" class="truncate font-mono text-[10px] text-muted-foreground">
            {{ entry.timeFrom || "*" }} ~ {{ entry.timeTo || "*" }}
          </span>
          <button
            type="button"
            class="ml-auto shrink-0 cursor-pointer text-muted-foreground hover:text-primary"
            title="复用并立即搜索"
            @click.stop="applyHistoryEntry(entry, true)"
          >
            <Play :size="11" />
          </button>
          <button
            type="button"
            class="shrink-0 cursor-pointer text-muted-foreground hover:text-destructive"
            title="删除该历史记录"
            @click.stop="removeHistoryItem(entry.id)"
          >
            <Trash2 :size="11" />
          </button>
        </div>
      </div>
    </div>

    <p v-if="errorText" class="shrink-0 rounded bg-destructive/10 px-3 py-1.5 text-xs text-destructive">
      {{ errorText }}
    </p>
    <p v-if="feedbackText" class="shrink-0 rounded bg-primary/10 px-3 py-1.5 text-xs text-primary">
      {{ feedbackText }}
    </p>
    <p
      v-if="result?.savedTo"
      class="shrink-0 rounded border border-emerald-500/40 bg-emerald-500/10 px-3 py-1.5 text-xs text-emerald-500"
    >
      搜索结果已自动保存到远程主机：<code class="font-mono font-semibold">{{ result.savedTo }}</code>
    </p>

    <div class="flex shrink-0 items-center justify-between text-[11px] text-muted-foreground">
      <span class="inline-flex items-center gap-1">
        <FileSearch :size="12" />
        搜索结果（右键任意项可复制路径 / 编辑 / 打开目录）
      </span>
      <span v-if="result" class="tabular-nums">
        显示 {{ displayedItems.length
        }}<template v-if="dedupeFiles && displayedItems.length !== result.total"> / {{ result.total }}</template> 条
      </span>
    </div>

    <!-- 搜索结果列表 -->
    <div class="min-h-0 flex-1 space-y-2 overflow-auto">
      <div
        v-if="!result && !loading"
        class="rounded-md border border-dashed border-border py-12 text-center text-xs text-muted-foreground"
      >
        填写目录、后缀、时间段或关键词/正则后点击“开始搜索”
      </div>
      <div
        v-else-if="result && result.items.length === 0"
        class="rounded-md border border-dashed border-border py-12 text-center text-xs text-muted-foreground"
      >
        未找到匹配的文件或内容
      </div>

      <!-- 未启用提取前后行时：合并紧凑表格展示（含文件大小/权限/拥有者/创建与修改时间） -->
      <table v-else-if="result && !lastSearchUsedContext" :class="TABLE.page.table" aria-label="文件搜索结果列表">
        <thead :class="TABLE.page.head">
          <tr :class="TABLE.page.headRow">
            <th class="text-left" :class="TABLE.page.headCell">文件路径 / 命中内容</th>
            <th class="w-20 text-right" :class="TABLE.page.headCell">大小</th>
            <th class="w-24 text-left" :class="TABLE.page.headCell">权限</th>
            <th class="w-24 text-left" :class="TABLE.page.headCell">拥有者</th>
            <th class="w-36 text-left" :class="TABLE.page.headCell">修改时间</th>
            <th class="w-36 text-left" :class="TABLE.page.headCell">创建时间</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="(item, idx) in displayedItems"
            :key="idx"
            :class="rowClass('page')"
            @contextmenu="openItemMenu($event, item)"
          >
            <td class="max-w-0 truncate font-mono text-xs" :class="TABLE.page.cell" :title="item.content">
              <span class="text-primary">{{ item.file }}</span>
              <span v-if="item.lineNumber > 0" class="ml-1 text-amber-500">:{{ item.lineNumber }}</span>
              <span v-if="item.content !== item.file" class="ml-2 text-muted-foreground">{{ item.content }}</span>
            </td>
            <td class="text-right font-mono text-[11px] text-muted-foreground" :class="TABLE.page.cell">
              {{ item.sizeBytes > 0 ? formatSize(item.sizeBytes) : "-" }}
            </td>
            <td class="truncate font-mono text-[11px] text-muted-foreground" :class="TABLE.page.cell">
              {{ item.permissions || "-" }}
            </td>
            <td class="truncate font-mono text-[11px] text-muted-foreground" :class="TABLE.page.cell">
              {{ item.owner || "-" }}
            </td>
            <td class="truncate font-mono text-[11px] text-muted-foreground" :class="TABLE.page.cell">
              {{ item.modifiedAt || "-" }}
            </td>
            <td class="truncate font-mono text-[11px] text-muted-foreground" :class="TABLE.page.cell">
              {{ item.createdAt || "-" }}
            </td>
          </tr>
        </tbody>
      </table>

      <!-- 启用提取前后行时：按命中片段分卡片展示（标题栏展示完整元数据） -->
      <template v-else-if="result">
        <div
          v-for="(item, idx) in displayedItems"
          :key="idx"
          class="overflow-hidden rounded-md border border-border bg-card/40"
          @contextmenu="openItemMenu($event, item)"
        >
          <div
            class="flex flex-wrap items-center gap-x-3 gap-y-0.5 border-b border-border/60 bg-muted/30 px-2.5 py-1 font-mono text-[11px]"
          >
            <span class="truncate text-primary">{{ item.file }}</span>
            <span v-if="item.lineNumber > 0" class="text-amber-500">第 {{ item.lineNumber }} 行</span>
            <span class="ml-auto flex flex-wrap items-center gap-2 text-[10px] text-muted-foreground">
              <span v-if="item.sizeBytes > 0">{{ formatSize(item.sizeBytes) }}</span>
              <span v-if="item.permissions">{{ item.permissions }}</span>
              <span v-if="item.owner">{{ item.owner }}</span>
              <span v-if="item.modifiedAt">改 {{ item.modifiedAt }}</span>
              <span v-if="item.createdAt">建 {{ item.createdAt }}</span>
            </span>
          </div>
          <pre
            class="overflow-x-auto bg-[#0d1016] p-2 font-mono text-[11px] leading-relaxed text-zinc-200 select-text"
            >{{ item.content }}</pre
          >
        </div>
      </template>
    </div>

    <!-- 右键菜单 -->
    <Teleport to="body">
      <div
        v-if="contextMenu"
        class="fixed z-50 w-44 rounded-md border border-border bg-card p-1 text-xs text-card-foreground shadow-xl"
        :style="{ left: `${contextMenu.x}px`, top: `${contextMenu.y}px` }"
        @click.stop
      >
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-accent"
          @click="copyFilePath(contextMenu.item.file)"
        >
          <Copy :size="12" class="text-muted-foreground" />
          <span>复制文件路径</span>
        </button>
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-accent"
          @click="editRemoteFile(contextMenu.item.file)"
        >
          <FilePenLine :size="12" class="text-muted-foreground" />
          <span>编辑文件</span>
        </button>
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-accent"
          @click="openParentFolder(contextMenu.item.file)"
        >
          <FolderOpen :size="12" class="text-muted-foreground" />
          <span>打开对应目录</span>
        </button>
      </div>
    </Teleport>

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
          @click="applyHistoryEntry(historyMenu.entry, false)"
        >
          <RotateCcw :size="12" class="text-muted-foreground" />
          <span>复用搜索条件</span>
        </button>
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left text-primary hover:bg-accent"
          @click="applyHistoryEntry(historyMenu.entry, true)"
        >
          <Play :size="12" />
          <span>复用并立即搜索</span>
        </button>
        <div class="my-1 h-px bg-border" />
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left text-destructive hover:bg-destructive/10"
          @click="
            removeHistoryItem(historyMenu.entry.id);
            historyMenu = null;
          "
        >
          <Trash2 :size="12" />
          <span>删除该记录</span>
        </button>
      </div>
    </Teleport>

    <!-- 复用 7Shell 原生远程文件编辑器 -->
    <FileEditor
      v-if="editorHandle && editorPath"
      :open="editorOpen"
      :handle="editorHandle"
      :path="editorPath"
      @update:open="editorOpen = $event"
    />
  </div>
</template>
