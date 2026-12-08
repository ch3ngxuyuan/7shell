<script setup lang="ts">
/**
 * 操作系统级外部独立终端视图：通过 Tauri 广播的 `terminal:data` / `terminal:closed` 事件
 * 直接共享主窗口已建立的 SSH 会话 `handle`，支持实时收发数据、自适应缩放、选中复制与右键粘贴。
 * 关闭此窗口不会断开底层 SSH 连接。
 *
 * @author Silence
 * @created 2026-12-07
 */
import "@xterm/xterm/css/xterm.css";

import { FitAddon } from "@xterm/addon-fit";
import { Terminal } from "@xterm/xterm";
import { onBeforeUnmount, onMounted, ref } from "vue";

import { backend } from "@/lib/backend/api";
import { encodeBase64, onTerminalEnded, registerTerminalSink, startTerminalBus } from "@/lib/terminal/bus";
import { usePreferencesStore } from "@/stores/preferences";

const props = defineProps<{
  /** 共享的 SSH 终端会话 handle。 */
  handle: string;
  /** 弹出前保存的屏幕历史快照键名（用于在独立窗口还原弹出前的终端内容）。 */
  snapshotKey?: string;
}>();

const preferences = usePreferencesStore();
const hostEl = ref<HTMLElement | null>(null);
const endedReason = ref<string | null>(null);

let term: Terminal | null = null;
let fitAddon: FitAddon | null = null;
let unregisterSink: (() => void) | null = null;
let unregisterEnded: (() => void) | null = null;
let resizeObserver: ResizeObserver | null = null;
const textEncoder = new TextEncoder();

/**
 * 将终端尺寸变化同步到远端 PTY。
 * @author Silence
 * @created 2026-12-07
 */
function syncSize(): void {
  if (!term || !fitAddon) return;
  try {
    fitAddon.fit();
    if (term.cols > 0 && term.rows > 0) {
      void backend.terminal.resize(props.handle, term.cols, term.rows);
    }
  } catch {
    // 窗口极小或尚未完成布局时忽略 fit 异常
  }
}

onMounted(async () => {
  await startTerminalBus();

  const container = hostEl.value;
  if (!container) return;

  term = new Terminal({
    cursorBlink: true,
    fontSize: preferences.terminalFontSize || 14,
    fontFamily: preferences.terminalFont || 'Consolas, "Cascadia Mono", "Courier New", monospace',
    scrollback: 5000,
    theme: {
      background: "#111318",
      foreground: "#e5e7eb",
      cursor: "#60a5fa",
    },
  });
  fitAddon = new FitAddon();
  term.loadAddon(fitAddon);
  term.open(container);

  // [custom] 回放弹出前原终端屏幕的最近历史输出，保持内容不丢失
  if (props.snapshotKey) {
    const storageKey = `sevenshell:custom:detached-term:${props.snapshotKey}`;
    try {
      const saved = window.localStorage.getItem(storageKey);
      if (saved) {
        term.write(saved.replace(/\r?\n/g, "\r\n"));
        window.localStorage.removeItem(storageKey);
      }
    } catch {
      // 忽略存储异常
    }
  }

  // 键盘输入实时转发到共享 SSH handle
  term.onData((data) => {
    if (endedReason.value) return;
    const bytes = textEncoder.encode(data);
    void backend.terminal.write(props.handle, encodeBase64(bytes));
  });

  // 接收后端实时广播的 PTY 字节流
  unregisterSink = registerTerminalSink(props.handle, (bytes) => {
    term?.write(bytes);
  });

  unregisterEnded = onTerminalEnded((closedHandle, reason) => {
    if (closedHandle === props.handle) {
      endedReason.value = reason || "SSH 会话已关闭";
    }
  });

  resizeObserver = new ResizeObserver(() => {
    syncSize();
  });
  resizeObserver.observe(container);

  // 初始适配尺寸并聚焦输入
  window.setTimeout(() => {
    syncSize();
    term?.focus();
  }, 60);
});

onBeforeUnmount(() => {
  resizeObserver?.disconnect();
  resizeObserver = null;
  unregisterSink?.();
  unregisterSink = null;
  unregisterEnded?.();
  unregisterEnded = null;
  term?.dispose();
  term = null;
  fitAddon = null;
});
</script>

<template>
  <div class="relative flex min-h-0 flex-1 flex-col bg-[#111318]">
    <div
      v-if="endedReason"
      class="shrink-0 border-b border-destructive/40 bg-destructive/15 px-3 py-1.5 text-xs text-destructive"
    >
      连接已结束：{{ endedReason }}
    </div>
    <div ref="hostEl" class="min-h-0 flex-1 p-1.5" />
  </div>
</template>
