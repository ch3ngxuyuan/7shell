/**
 * 文件搜索与网站日志搜索的历史条件记录持久化模块（支持一键复用、右键复用并搜索、单条删除与清空）。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { ref } from "vue";

const FILE_SEARCH_HISTORY_KEY = "sevenshell:custom:file-search-history:v1";
const WEBLOG_SEARCH_HISTORY_KEY = "sevenshell:custom:weblog-search-history:v1";
const MAX_HISTORY_ITEMS = 30;

/** 文件搜索历史条件记录。 */
export interface FileSearchHistoryEntry {
  readonly id: string;
  readonly savedAt: string;
  readonly targetPath: string;
  readonly extensions: string;
  readonly timeFrom: string;
  readonly timeTo: string;
  readonly pattern: string;
  readonly fileNameOnly: boolean;
  readonly dedupeFiles: boolean;
  readonly isRegex: boolean;
  readonly caseSensitive: boolean;
  readonly extractContext: boolean;
  readonly beforeLines: number;
  readonly afterLines: number;
  readonly maxResults: number;
  readonly outputPath: string;
}

/** 网站日志历史搜索条件记录。 */
export interface WebLogSearchHistoryEntry {
  readonly id: string;
  readonly savedAt: string;
  readonly file: string;
  readonly pattern: string;
  readonly isRegex: boolean;
  readonly caseSensitive: boolean;
  readonly beforeLines: number;
  readonly afterLines: number;
  readonly limit: number;
}

/**
 * 格式化当前本地时间为 `YYYY-MM-DD HH:MM:SS`。
 * @author Silence
 * @created 2026-12-07
 */
function nowLabel(): string {
  const d = new Date();
  const pad = (n: number) => String(n).padStart(2, "0");
  return `${d.getFullYear()}-${pad(d.getMonth() + 1)}-${pad(d.getDate())} ${pad(d.getHours())}:${pad(d.getMinutes())}:${pad(d.getSeconds())}`;
}

function loadList<T>(key: string): T[] {
  try {
    const raw = window.localStorage.getItem(key);
    if (!raw) return [];
    const parsed = JSON.parse(raw) as unknown;
    return Array.isArray(parsed) ? (parsed as T[]) : [];
  } catch {
    return [];
  }
}

function saveList<T>(key: string, list: readonly T[]): void {
  try {
    window.localStorage.setItem(key, JSON.stringify(list));
  } catch {
    // 忽略存储空间受限异常
  }
}

const fileSearchHistory = ref<FileSearchHistoryEntry[]>(loadList<FileSearchHistoryEntry>(FILE_SEARCH_HISTORY_KEY));
const webLogSearchHistory = ref<WebLogSearchHistoryEntry[]>(
  loadList<WebLogSearchHistoryEntry>(WEBLOG_SEARCH_HISTORY_KEY),
);

/**
 * 管理「文件内容搜索」的历史条件记录（自动去重并置顶最新记录）。
 * @author Silence
 * @created 2026-12-07
 */
export function useFileSearchHistory() {
  function record(entry: Omit<FileSearchHistoryEntry, "id" | "savedAt">): void {
    const sig = JSON.stringify(entry);
    const filtered = fileSearchHistory.value.filter((item) => {
      const { id: _id, savedAt: _at, ...rest } = item;
      return JSON.stringify(rest) !== sig;
    });
    const next: FileSearchHistoryEntry = {
      id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
      savedAt: nowLabel(),
      ...entry,
    };
    fileSearchHistory.value = [next, ...filtered].slice(0, MAX_HISTORY_ITEMS);
    saveList(FILE_SEARCH_HISTORY_KEY, fileSearchHistory.value);
  }

  function remove(id: string): void {
    fileSearchHistory.value = fileSearchHistory.value.filter((item) => item.id !== id);
    saveList(FILE_SEARCH_HISTORY_KEY, fileSearchHistory.value);
  }

  function clear(): void {
    fileSearchHistory.value = [];
    saveList(FILE_SEARCH_HISTORY_KEY, []);
  }

  return {
    history: fileSearchHistory,
    record,
    remove,
    clear,
  };
}

/**
 * 管理「网站日志搜索」的历史条件记录（自动去重并置顶最新记录）。
 * @author Silence
 * @created 2026-12-07
 */
export function useWebLogSearchHistory() {
  function record(entry: Omit<WebLogSearchHistoryEntry, "id" | "savedAt">): void {
    const sig = JSON.stringify(entry);
    const filtered = webLogSearchHistory.value.filter((item) => {
      const { id: _id, savedAt: _at, ...rest } = item;
      return JSON.stringify(rest) !== sig;
    });
    const next: WebLogSearchHistoryEntry = {
      id: `${Date.now()}-${Math.random().toString(36).slice(2, 7)}`,
      savedAt: nowLabel(),
      ...entry,
    };
    webLogSearchHistory.value = [next, ...filtered].slice(0, MAX_HISTORY_ITEMS);
    saveList(WEBLOG_SEARCH_HISTORY_KEY, webLogSearchHistory.value);
  }

  function remove(id: string): void {
    webLogSearchHistory.value = webLogSearchHistory.value.filter((item) => item.id !== id);
    saveList(WEBLOG_SEARCH_HISTORY_KEY, webLogSearchHistory.value);
  }

  function clear(): void {
    webLogSearchHistory.value = [];
    saveList(WEBLOG_SEARCH_HISTORY_KEY, []);
  }

  return {
    history: webLogSearchHistory,
    record,
    remove,
    clear,
  };
}
