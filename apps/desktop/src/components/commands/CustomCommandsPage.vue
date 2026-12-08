<script setup lang="ts">
/**
 * 常用命令管理功能列表独立页面组件。
 *
 * 直接复用 `useCommandsStore` 与 Vault 持久化存储（与底部命令面板数据完全互通），
 * 提供全屏表格化列表、分组与关键字过滤、新增/编辑/删除、一键发送到当前终端、
 * 一键复制以及内置运维命令模板导入，且不修改上游 `CommandsPanel.vue`。
 *
 * @author Silence
 * @created 2026-12-07
 */
import {
  Copy,
  FolderPlus,
  PanelBottom,
  Pencil,
  Play,
  Plus,
  Search,
  Sparkles,
  Trash2,
  WandSparkles,
  X,
} from "@lucide/vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";

import Select, { type SelectOption } from "@/components/ui/Select.vue";
import { backend } from "@/lib/backend/api";
import { autoDescribeCommand, useCommandRemarks } from "@/lib/commands/commandRemarks";
import { useHostBandwidth } from "@/lib/monitor/bandwidthConfig";
import { TABLE, rowClass } from "@/lib/table";
import { useCommandsStore } from "@/stores/commands";
import { useMonitorStore } from "@/stores/monitor";
import { useTerminalsStore } from "@/stores/terminals";
import type { Snippet } from "@/types/snippet";

/** 运维精选命令模板，用于用户一键导入常用排查命令。 */
const OPS_PRESETS: readonly { name: string; prefix: string; command: string }[] = [
  { name: "内存占用 Top 10", prefix: "memtop", command: "ps aux --sort=-%mem | head -n 11" },
  { name: "CPU 占用 Top 10", prefix: "cputop", command: "ps aux --sort=-%cpu | head -n 11" },
  {
    name: "磁盘空间与目录占用",
    prefix: "du1",
    command: "df -h && du -h --max-depth=1 2>/dev/null | sort -hr | head -n 15",
  },
  {
    name: "TCP 状态连接数统计",
    prefix: "tcpstat",
    command: "ss -tan | awk 'NR>1{s[$1]++} END{for(k in s) print k, s[k]}' | sort -k2 -nr",
  },
  {
    name: "对端 IP 连接数 Top 20",
    prefix: "iptop",
    command: "ss -ntu | awk 'NR>1{print $5}' | cut -d: -f1 | sort | uniq -c | sort -nr | head -n 20",
  },
  { name: "查看最近系统报错日志", prefix: "jerr", command: "journalctl -p err -n 50 --no-pager" },
  { name: "查看监听端口与进程", prefix: "ports", command: "ss -tunlp || netstat -tunlp" },
  {
    name: "查看最近 SSH 登录失败 IP Top 10",
    prefix: "sshfail",
    command:
      "lastb -i -n 200 2>/dev/null | awk '{print $3}' | grep -E '^[0-9]' | sort | uniq -c | sort -nr | head -n 10",
  },
];

const props = defineProps<{
  /** [custom] 外部独立窗口模式下直接传入的共享 SSH handle */
  overrideHandle?: string | null;
  /** [custom] 是否以底部固定停靠模式渲染在主工作区底部 */
  docked?: boolean;
}>();

const commands = useCommandsStore();
const monitor = useMonitorStore();
const terminals = useTerminalsStore();
const { remarkOf, setRemark, autoFillMissing } = useCommandRemarks();
const { commandsDockedBottom, setCommandsDockedBottom } = useHostBandwidth();

/**
 * 切换常用命令底部固定停靠状态：固定到底部后自动关闭当前重复的常用命令标签页回到终端视图。
 * @author Silence
 * @created 2026-12-08
 */
function toggleDockCommandsBottom(): void {
  const next = !commandsDockedBottom.value;
  setCommandsDockedBottom(next);
  if (next && terminals.activeTab?.kind === "inspect" && terminals.activeTab.view === "commands") {
    void terminals.closeTab(terminals.activeTab.id);
  }
}

// [custom] 常用命令列表行右键菜单状态
const rowMenu = ref<{ x: number; y: number; snippet: Snippet } | null>(null);

/**
 * 打开命令列表行右键菜单（发送 / 复制 / 编辑 / 删除）。
 * @author Silence
 * @created 2026-12-08
 */
function openRowMenu(event: MouseEvent, snippet: Snippet): void {
  event.preventDefault();
  const menuW = 176;
  const menuH = 160;
  const x = Math.min(event.clientX, Math.max(8, window.innerWidth - menuW - 8));
  const y = Math.min(event.clientY, Math.max(8, window.innerHeight - menuH - 8));
  rowMenu.value = { x, y, snippet };
}

function closeRowMenu(): void {
  rowMenu.value = null;
}

const selectedGroupId = ref<string>("all");
const keyword = ref("");
const notice = ref<string | null>(null);
const errorText = ref<string | null>(null);
const busy = ref(false);

// 新增分组输入
const newGroupName = ref("");

// 批量修改分组与删除二次确认状态
const selectedCommandIds = ref<string[]>([]);
const batchTargetGroupId = ref("");
const pendingDelete = ref<{ kind: "single"; snippet: Snippet } | { kind: "batch"; ids: string[] } | null>(null);

// 新增/编辑命令弹窗状态
const editorOpen = ref(false);
const editId = ref("");
const editGroupId = ref("");
const editName = ref("");
const editPrefix = ref("");
const editCommand = ref("");
const editRemark = ref("");
const editAppendCr = ref(true);

onMounted(async () => {
  window.addEventListener("click", closeRowMenu);
  if (!commands.loaded) {
    await commands.load();
  }
  autoFillMissing(flatCommands.value.map((item) => item.snippet));
  // 若检测到之前因并发初始化产生的重复默认命令，自动清理多余副本（保留首条）
  if (duplicateCommands.value.length > 0) {
    await deduplicateCommands(true);
  }
});

onBeforeUnmount(() => {
  window.removeEventListener("click", closeRowMenu);
});

// 当命令列表更新时，自动为尚无备注的现有命令补全功能备注
watch(
  () => commands.groups,
  () => {
    autoFillMissing(flatCommands.value.map((item) => item.snippet));
  },
);

/** 扁平化后的命令列表（附带所属分组名）。 */
const flatCommands = computed(() => {
  const result: { groupId: string; groupName: string; snippet: Snippet }[] = [];
  for (const group of commands.groups) {
    for (const snippet of group.commands) {
      result.push({ groupId: group.id, groupName: group.name, snippet });
    }
  }
  return result;
});

/** 检测同分组内名称与命令内容完全相同的多余重复记录（每组仅保留首条）。 */
const duplicateCommands = computed(() => {
  const seen = new Set<string>();
  const duplicates: Snippet[] = [];
  for (const item of flatCommands.value) {
    const key = `${item.groupId}::${item.snippet.name.trim()}::${item.snippet.command.trim()}`;
    if (seen.has(key)) {
      duplicates.push(item.snippet);
    } else {
      seen.add(key);
    }
  }
  return duplicates;
});

/**
 * 清理重复的常用命令（保留每组同名同命令的首条记录）。
 * @author Silence
 * @created 2026-12-07
 */
async function deduplicateCommands(silentConfirm = false): Promise<void> {
  const list = duplicateCommands.value;
  if (list.length === 0) {
    return;
  }
  if (!silentConfirm && !window.confirm(`检测到 ${list.length} 条重复的常用命令，确定清理多余副本吗？`)) {
    return;
  }
  busy.value = true;
  errorText.value = null;
  try {
    for (const dup of list) {
      await backend.commands.delete(dup.id);
    }
    await commands.load();
    notice.value = `已自动清理 ${list.length} 条重复的常用命令`;
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

/** 按分组和关键字过滤后的命令列表。 */
const filteredCommands = computed(() => {
  const kw = keyword.value.trim().toLowerCase();
  return flatCommands.value.filter((item) => {
    if (selectedGroupId.value !== "all" && item.groupId !== selectedGroupId.value) {
      return false;
    }
    if (!kw) {
      return true;
    }
    return (
      item.snippet.name.toLowerCase().includes(kw) ||
      item.snippet.prefix.toLowerCase().includes(kw) ||
      item.snippet.command.toLowerCase().includes(kw) ||
      remarkOf(item.snippet).toLowerCase().includes(kw) ||
      item.groupName.toLowerCase().includes(kw)
    );
  });
});

/** 当前筛选结果是否全部被选中。 */
const allFilteredSelected = computed(() => {
  if (filteredCommands.value.length === 0) return false;
  const picked = new Set(selectedCommandIds.value);
  return filteredCommands.value.every((item) => picked.has(item.snippet.id));
});

/**
 * 切换全选/取消全选当前筛选出的命令列表。
 * @author Silence
 * @created 2026-12-07
 */
function toggleSelectAllFiltered(): void {
  if (allFilteredSelected.value) {
    const visibleIds = new Set(filteredCommands.value.map((item) => item.snippet.id));
    selectedCommandIds.value = selectedCommandIds.value.filter((id) => !visibleIds.has(id));
    return;
  }
  const merged = new Set(selectedCommandIds.value);
  for (const item of filteredCommands.value) {
    merged.add(item.snippet.id);
  }
  selectedCommandIds.value = Array.from(merged);
  if (!batchTargetGroupId.value && commands.groups[0]) {
    batchTargetGroupId.value = commands.groups[0].id;
  }
}

/**
 * 切换单条命令的批量勾选状态。
 * @author Silence
 * @created 2026-12-07
 */
function toggleSelectCommand(id: string): void {
  if (selectedCommandIds.value.includes(id)) {
    selectedCommandIds.value = selectedCommandIds.value.filter((item) => item !== id);
  } else {
    selectedCommandIds.value = [...selectedCommandIds.value, id];
    if (!batchTargetGroupId.value && commands.groups[0]) {
      batchTargetGroupId.value = commands.groups[0].id;
    }
  }
}

/**
 * 批量修改已勾选常用命令的所属分组。
 * @author Silence
 * @created 2026-12-07
 */
async function batchMoveGroup(): Promise<void> {
  const targetGroupId = batchTargetGroupId.value;
  if (!targetGroupId || selectedCommandIds.value.length === 0) {
    return;
  }
  const targetGroup = commands.groups.find((g) => g.id === targetGroupId);
  if (!targetGroup) {
    errorText.value = "请选择有效的目标分组";
    return;
  }
  const idSet = new Set(selectedCommandIds.value);
  const targets = flatCommands.value.filter((item) => idSet.has(item.snippet.id) && item.groupId !== targetGroupId);
  if (targets.length === 0) {
    notice.value = `所选命令均已在分组“${targetGroup.name}”中`;
    selectedCommandIds.value = [];
    return;
  }

  busy.value = true;
  errorText.value = null;
  try {
    for (const item of targets) {
      const s = item.snippet;
      await backend.commands.save({
        id: s.id,
        groupId: targetGroupId,
        name: s.name,
        prefix: s.prefix,
        command: s.command,
        appendCr: s.appendCr,
        enabled: s.enabled,
        order: s.order,
        slotHistory: s.slotHistory,
      });
    }
    await commands.load();
    selectedCommandIds.value = [];
    notice.value = `已将 ${targets.length} 条常用命令移动至分组“${targetGroup.name}”`;
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

/**
 * 打开新增常用命令弹窗。
 * @author Silence
 * @created 2026-12-07
 */
function openCreate(): void {
  editId.value = "";
  editGroupId.value = selectedGroupId.value !== "all" ? selectedGroupId.value : (commands.groups[0]?.id ?? "");
  editName.value = "";
  editPrefix.value = "";
  editCommand.value = "";
  editRemark.value = "";
  editAppendCr.value = true;
  editorOpen.value = true;
}

/**
 * 打开编辑常用命令弹窗。
 * @author Silence
 * @created 2026-12-07
 */
function openEdit(snippet: Snippet): void {
  editId.value = snippet.id;
  editGroupId.value = snippet.groupId;
  editName.value = snippet.name;
  editPrefix.value = snippet.prefix;
  editCommand.value = snippet.command;
  editRemark.value = remarkOf(snippet);
  editAppendCr.value = snippet.appendCr;
  editorOpen.value = true;
}

/**
 * 手动触发为当前所有尚无备注的命令批量自动补全功能备注。
 * @author Silence
 * @created 2026-12-07
 */
function runAutoRemarkAll(): void {
  const count = autoFillMissing(flatCommands.value.map((item) => item.snippet));
  notice.value = count > 0 ? `已为 ${count} 条现有命令自动补充功能备注` : "所有现有命令均已有功能备注";
}

/**
 * 保存新增或修改的常用命令。
 * @author Silence
 * @created 2026-12-07
 */
async function saveCommand(): Promise<void> {
  if (!editName.value.trim() || !editCommand.value.trim() || !editGroupId.value) {
    return;
  }
  busy.value = true;
  errorText.value = null;
  try {
    const existing = flatCommands.value.find((item) => item.snippet.id === editId.value)?.snippet;
    const saved = await backend.commands.save({
      id: editId.value,
      groupId: editGroupId.value,
      name: editName.value.trim(),
      prefix: editPrefix.value.trim(),
      command: editCommand.value,
      appendCr: editAppendCr.value,
      enabled: existing?.enabled ?? true,
      order: existing?.order ?? 0,
      slotHistory: existing?.slotHistory ?? [],
    });
    const finalRemark = editRemark.value.trim() || autoDescribeCommand(editName.value, editCommand.value);
    setRemark(saved.id, finalRemark);
    await commands.load();
    editorOpen.value = false;
    notice.value = editId.value ? "已更新常用命令" : "已新增常用命令";
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

/**
 * 触发单条常用命令删除的二次确认弹框。
 * @author Silence
 * @created 2026-12-07
 */
function removeCommand(snippet: Snippet): void {
  pendingDelete.value = { kind: "single", snippet };
}

/**
 * 触发批量删除已勾选常用命令的二次确认弹框。
 * @author Silence
 * @created 2026-12-07
 */
function requestBatchDelete(): void {
  if (selectedCommandIds.value.length === 0) return;
  pendingDelete.value = { kind: "batch", ids: [...selectedCommandIds.value] };
}

/**
 * 在二次确认弹框中确认后执行单条或批量删除。
 * @author Silence
 * @created 2026-12-07
 */
async function confirmDeleteCommands(): Promise<void> {
  const target = pendingDelete.value;
  pendingDelete.value = null;
  if (!target) return;

  busy.value = true;
  errorText.value = null;
  try {
    if (target.kind === "single") {
      await commands.remove(target.snippet.id);
      selectedCommandIds.value = selectedCommandIds.value.filter((id) => id !== target.snippet.id);
      notice.value = `已删除常用命令“${target.snippet.name}”`;
    } else {
      for (const id of target.ids) {
        await backend.commands.delete(id);
      }
      await commands.load();
      selectedCommandIds.value = [];
      notice.value = `已批量删除 ${target.ids.length} 条常用命令`;
    }
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

/**
 * 新建命令分组。
 * @author Silence
 * @created 2026-12-07
 */
async function createGroup(): Promise<void> {
  const name = newGroupName.value.trim();
  if (!name) {
    return;
  }
  busy.value = true;
  errorText.value = null;
  try {
    const created = await commands.addGroup(name);
    if (created) {
      newGroupName.value = "";
      selectedGroupId.value = created.id;
      notice.value = `已新建分组“${created.name}”`;
    }
  } finally {
    busy.value = false;
  }
}

/**
 * 一键导入内置常用运维命令模板（自动跳过同名命令）。
 * @author Silence
 * @created 2026-12-07
 */
async function importOpsPresets(): Promise<void> {
  busy.value = true;
  errorText.value = null;
  try {
    let targetGroup = commands.groups.find((g) => g.name === "运维常用");
    if (!targetGroup) {
      const created = await commands.addGroup("运维常用");
      if (created) {
        targetGroup = created;
      }
    }
    const groupId = targetGroup?.id ?? commands.groups[0]?.id;
    if (!groupId) {
      return;
    }

    const existingNames = new Set(flatCommands.value.map((item) => item.snippet.name.trim()));
    const existingCmds = new Set(flatCommands.value.map((item) => item.snippet.command.trim()));
    let imported = 0;
    for (const preset of OPS_PRESETS) {
      if (existingNames.has(preset.name.trim()) || existingCmds.has(preset.command.trim())) {
        continue;
      }
      await backend.commands.save({
        id: "",
        groupId,
        name: preset.name,
        prefix: preset.prefix,
        command: preset.command,
        appendCr: true,
        enabled: true,
        order: 0,
        slotHistory: [],
      });
      imported += 1;
    }
    await commands.load();
    selectedGroupId.value = groupId;
    notice.value = imported > 0 ? `已导入 ${imported} 条运维常用命令` : "内置运维常用命令已全部存在";
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    busy.value = false;
  }
}

/**
 * 将命令一键发送到当前主机的活跃终端。
 * @author Silence
 * @created 2026-12-07
 */
async function sendToTerminal(snippet: Snippet): Promise<void> {
  const handle = props.overrideHandle ?? monitor.target?.handle;
  if (!handle) {
    errorText.value = "当前没有可写入的活跃 SSH 终端";
    return;
  }
  errorText.value = null;
  try {
    await backend.commands.send({ kind: "terminals", handles: [handle] }, snippet.command, snippet.appendCr, true);
    notice.value = `已发送到终端：${snippet.name}`;
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  }
}

/**
 * 复制命令内容到剪贴板。
 * @author Silence
 * @created 2026-12-07
 */
async function copyCommand(snippet: Snippet): Promise<void> {
  try {
    await navigator.clipboard.writeText(snippet.command);
    notice.value = `已复制命令：${snippet.name}`;
  } catch {
    errorText.value = "复制到剪贴板失败";
  }
}
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-2">
    <!-- 顶部操作栏：分组筛选、关键字搜索、新增命令、导入运维模板 -->
    <div class="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-border pb-2">
      <Select
        :model-value="selectedGroupId"
        :options="[
          { value: 'all', label: `全部分组（${flatCommands.length}）` },
          ...commands.groups.map((g): SelectOption => ({ value: g.id, label: `${g.name}（${g.commands.length}）` })),
        ]"
        size="compact"
        aria-label="命令分组筛选"
        trigger-class="h-[26px] min-w-32 text-xs"
        @update:model-value="selectedGroupId = $event"
      />

      <div class="relative flex min-w-52 flex-1 items-center">
        <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
        <input
          v-model="keyword"
          type="search"
          spellcheck="false"
          placeholder="搜索命令名称 / 备注 / 快捷前缀 / 命令内容"
          class="w-full rounded-md border border-border bg-background py-1 pr-2 pl-7 text-xs focus:outline-none"
        />
      </div>

      <div class="flex items-center gap-1">
        <input
          v-model="newGroupName"
          type="text"
          placeholder="新分组名称"
          class="w-28 rounded-md border border-border bg-background px-2 py-1 text-xs focus:outline-none"
          @keydown.enter.prevent="createGroup"
        />
        <button
          type="button"
          class="flex items-center gap-1 rounded-md border border-border px-2 py-1 text-xs text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50"
          :disabled="busy || !newGroupName.trim()"
          @click="createGroup"
        >
          <FolderPlus :size="12" />
          建组
        </button>
      </div>

      <button
        v-if="duplicateCommands.length > 0"
        type="button"
        class="flex items-center gap-1 rounded-md border border-amber-500/40 bg-amber-500/10 px-2.5 py-1 text-xs text-amber-500 hover:bg-amber-500/20 disabled:opacity-50"
        :disabled="busy"
        title="清理同分组内完全重复的常用命令"
        @click="deduplicateCommands(false)"
      >
        <Trash2 :size="12" />
        去重（{{ duplicateCommands.length }}）
      </button>

      <button
        type="button"
        class="flex items-center gap-1 rounded-md border border-border px-2.5 py-1 text-xs text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50"
        :disabled="busy"
        @click="runAutoRemarkAll"
      >
        <WandSparkles :size="12" />
        自动备注
      </button>

      <button
        type="button"
        class="flex cursor-pointer items-center gap-1 rounded-md border border-border px-2.5 py-1 text-xs text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50"
        :disabled="busy"
        title="一键添加内置运维常用命令（自动按名称与内容去重，不会重复添加）"
        @click="importOpsPresets"
      >
        <Sparkles :size="12" />
        一键添加常用命令
      </button>

      <button
        v-if="!props.docked && !props.overrideHandle"
        type="button"
        class="flex cursor-pointer items-center gap-1 rounded-md border px-2.5 py-1 text-xs transition-colors"
        :class="
          commandsDockedBottom
            ? 'border-primary/50 bg-primary/15 text-primary'
            : 'border-border text-muted-foreground hover:bg-accent hover:text-foreground'
        "
        :title="commandsDockedBottom ? '取消底部固定' : '将常用命令面板固定到窗口底部，切换终端时可随时点发'"
        @click="toggleDockCommandsBottom()"
      >
        <PanelBottom :size="12" />
        {{ commandsDockedBottom ? "已固定底部" : "固定到底部" }}
      </button>

      <button
        type="button"
        class="flex items-center gap-1 rounded-md bg-primary px-2.5 py-1 text-xs text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
        :disabled="busy || commands.groups.length === 0"
        @click="openCreate"
      >
        <Plus :size="12" />
        新增命令
      </button>
    </div>

    <p v-if="errorText" class="shrink-0 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-1.5 text-xs">
      {{ errorText }}
    </p>
    <p v-if="notice" class="shrink-0 rounded-md border border-primary/30 bg-primary/10 px-3 py-1.5 text-xs">
      {{ notice }}
    </p>

    <!-- 批量修改分组操作条 -->
    <div
      v-if="selectedCommandIds.length > 0"
      class="flex shrink-0 flex-wrap items-center gap-2 rounded-md border border-primary/40 bg-primary/10 px-3 py-1.5 text-xs"
    >
      <span class="font-medium text-primary">已勾选 {{ selectedCommandIds.length }} 条命令</span>
      <span class="text-muted-foreground">移动到分组：</span>
      <Select
        :model-value="batchTargetGroupId"
        :options="commands.groups.map((g): SelectOption => ({ value: g.id, label: g.name }))"
        size="compact"
        aria-label="目标分组"
        trigger-class="h-6 min-w-28 text-xs"
        @update:model-value="batchTargetGroupId = $event"
      />
      <button
        type="button"
        class="cursor-pointer rounded bg-primary px-2.5 py-0.5 text-xs text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
        :disabled="busy || !batchTargetGroupId"
        @click="batchMoveGroup"
      >
        批量修改分组
      </button>
      <button
        type="button"
        class="inline-flex cursor-pointer items-center gap-1 rounded bg-destructive px-2.5 py-0.5 text-xs text-destructive-foreground hover:bg-destructive/90 disabled:opacity-50"
        :disabled="busy"
        @click="requestBatchDelete"
      >
        <Trash2 :size="11" />
        批量删除（{{ selectedCommandIds.length }}）
      </button>
      <button
        type="button"
        class="ml-auto cursor-pointer rounded border border-border bg-background px-2 py-0.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
        @click="selectedCommandIds = []"
      >
        取消选择
      </button>
    </div>

    <!-- 常用命令表格列表 -->
    <div class="min-h-0 flex-1 overflow-auto">
      <table :class="TABLE.page.table" aria-label="常用命令列表">
        <thead :class="TABLE.page.head">
          <tr :class="TABLE.page.headRow">
            <th class="w-8 text-center" :class="TABLE.page.headCell">
              <input
                type="checkbox"
                class="size-3.5 cursor-pointer accent-primary"
                :checked="allFilteredSelected"
                title="全选/取消全选当前列表"
                @change="toggleSelectAllFiltered"
              />
            </th>
            <th class="w-24 text-left" :class="TABLE.page.headCell">分组</th>
            <th class="w-36 text-left" :class="TABLE.page.headCell">名称</th>
            <th class="w-48 text-left" :class="TABLE.page.headCell">备注</th>
            <th class="w-20 text-left" :class="TABLE.page.headCell">前缀</th>
            <th class="w-[500px] max-w-[500px] text-left" :class="TABLE.page.headCell">命令内容</th>
            <th class="w-36 text-right" :class="TABLE.page.headCell">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr
            v-for="item in filteredCommands"
            :key="item.snippet.id"
            :class="rowClass('page')"
            @contextmenu="openRowMenu($event, item.snippet)"
          >
            <td class="text-center" :class="TABLE.page.cell">
              <input
                type="checkbox"
                class="size-3.5 cursor-pointer accent-primary"
                :checked="selectedCommandIds.includes(item.snippet.id)"
                @change="toggleSelectCommand(item.snippet.id)"
              />
            </td>
            <td class="truncate text-muted-foreground" :class="TABLE.page.cell">{{ item.groupName }}</td>
            <td class="truncate font-medium" :class="TABLE.page.cell" :title="item.snippet.name">
              {{ item.snippet.name }}
            </td>
            <td class="truncate text-muted-foreground" :class="TABLE.page.cell" :title="remarkOf(item.snippet)">
              {{ remarkOf(item.snippet) || "-" }}
            </td>
            <td class="truncate font-mono text-muted-foreground" :class="TABLE.page.cell">
              {{ item.snippet.prefix || "-" }}
            </td>
            <td
              class="max-w-[500px] font-mono text-muted-foreground"
              :class="TABLE.page.cell"
              :title="item.snippet.command"
            >
              <div class="max-w-[500px] truncate">{{ item.snippet.command }}</div>
            </td>
            <td class="text-right" :class="TABLE.page.cell">
              <div class="inline-flex items-center gap-1">
                <button
                  type="button"
                  class="rounded border border-primary/40 px-1.5 py-0.5 text-[11px] text-primary hover:bg-primary/10"
                  title="发送到当前终端"
                  @click="sendToTerminal(item.snippet)"
                >
                  <Play :size="11" />
                </button>
                <button
                  type="button"
                  class="rounded border border-border px-1.5 py-0.5 text-[11px] text-muted-foreground hover:bg-accent hover:text-foreground"
                  title="复制命令"
                  @click="copyCommand(item.snippet)"
                >
                  <Copy :size="11" />
                </button>
                <button
                  type="button"
                  class="rounded border border-border px-1.5 py-0.5 text-[11px] text-muted-foreground hover:bg-accent hover:text-foreground"
                  title="编辑"
                  @click="openEdit(item.snippet)"
                >
                  <Pencil :size="11" />
                </button>
                <button
                  type="button"
                  class="rounded border border-destructive/40 px-1.5 py-0.5 text-[11px] text-destructive hover:bg-destructive/10"
                  title="删除"
                  @click="removeCommand(item.snippet)"
                >
                  <Trash2 :size="11" />
                </button>
              </div>
            </td>
          </tr>
          <tr v-if="filteredCommands.length === 0">
            <td colspan="7" :class="TABLE.page.emptyCell">
              暂无匹配的常用命令，可点击右上角“新增命令”或“导入运维模板”
            </td>
          </tr>
        </tbody>
      </table>
    </div>

    <!-- [custom] 行右键菜单：发送到终端 / 复制 / 编辑 / 删除 -->
    <Teleport to="body">
      <div
        v-if="rowMenu"
        class="fixed z-50 w-44 rounded-md border border-border bg-card p-1 text-xs text-card-foreground shadow-xl"
        :style="{ left: `${rowMenu.x}px`, top: `${rowMenu.y}px` }"
        @click.stop
      >
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left text-primary hover:bg-accent"
          @click="
            sendToTerminal(rowMenu.snippet);
            closeRowMenu();
          "
        >
          <Play :size="12" />
          <span>发送到当前终端</span>
        </button>
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-accent"
          @click="
            copyCommand(rowMenu.snippet);
            closeRowMenu();
          "
        >
          <Copy :size="12" class="text-muted-foreground" />
          <span>复制命令</span>
        </button>
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left hover:bg-accent"
          @click="
            openEdit(rowMenu.snippet);
            closeRowMenu();
          "
        >
          <Pencil :size="12" class="text-muted-foreground" />
          <span>编辑命令</span>
        </button>
        <div class="my-1 h-px bg-border" />
        <button
          type="button"
          class="flex w-full cursor-pointer items-center gap-2 rounded px-2 py-1.5 text-left text-destructive hover:bg-destructive/10"
          @click="
            removeCommand(rowMenu.snippet);
            closeRowMenu();
          "
        >
          <Trash2 :size="12" />
          <span>删除命令</span>
        </button>
      </div>
    </Teleport>

    <!-- 新增/编辑命令弹窗 -->
    <div
      v-if="editorOpen"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
      @click.self="editorOpen = false"
    >
      <div class="w-full max-w-lg rounded-lg border border-border bg-card p-4 shadow-lg">
        <div class="mb-3 flex items-center justify-between">
          <h3 class="text-sm font-medium">{{ editId ? "编辑常用命令" : "新增常用命令" }}</h3>
          <button
            type="button"
            class="grid size-6 place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
            @click="editorOpen = false"
          >
            <X :size="14" />
          </button>
        </div>

        <div class="space-y-2.5 text-xs">
          <div class="grid grid-cols-2 gap-2">
            <div>
              <label class="mb-1 block text-muted-foreground">所属分组</label>
              <Select
                :model-value="editGroupId"
                :options="commands.groups.map((g): SelectOption => ({ value: g.id, label: g.name }))"
                size="compact"
                aria-label="所属分组"
                trigger-class="h-[30px] w-full text-xs"
                @update:model-value="editGroupId = $event"
              />
            </div>
            <div>
              <label class="mb-1 block text-muted-foreground">快捷前缀（可选）</label>
              <input
                v-model="editPrefix"
                type="text"
                placeholder="例如：memtop"
                class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 font-mono text-xs focus:outline-none"
              />
            </div>
          </div>

          <div>
            <label class="mb-1 block text-muted-foreground">命令名称</label>
            <input
              v-model="editName"
              type="text"
              placeholder="例如：查看内存占用前 10 进程"
              class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 text-xs focus:outline-none"
            />
          </div>

          <div>
            <label class="mb-1 block text-muted-foreground">功能备注（留空将根据命令自动生成）</label>
            <input
              v-model="editRemark"
              type="text"
              placeholder="例如：排查内存占用最高的进程"
              class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 text-xs focus:outline-none"
            />
          </div>

          <div>
            <label class="mb-1 block text-muted-foreground">命令内容</label>
            <textarea
              v-model="editCommand"
              rows="4"
              spellcheck="false"
              placeholder="输入要执行的 Shell 命令..."
              class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 font-mono text-xs focus:outline-none"
            />
          </div>

          <label class="flex cursor-pointer items-center gap-2 text-muted-foreground select-none">
            <input v-model="editAppendCr" type="checkbox" class="size-3.5 accent-primary" />
            <span>发送后自动追加回车执行</span>
          </label>
        </div>

        <div class="mt-4 flex items-center justify-end gap-2">
          <button
            type="button"
            class="rounded-md border border-border px-2.5 py-1 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
            @click="editorOpen = false"
          >
            取消
          </button>
          <button
            type="button"
            class="rounded-md bg-primary px-3 py-1 text-xs text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
            :disabled="busy || !editName.trim() || !editCommand.trim()"
            @click="saveCommand"
          >
            保存
          </button>
        </div>
      </div>
    </div>

    <!-- 删除 / 批量删除常用命令二次确认弹框 -->
    <Teleport to="body">
      <div
        v-if="pendingDelete"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-[1px]"
        @click.self="pendingDelete = null"
      >
        <div class="w-full max-w-md rounded-lg border border-border bg-card p-4 shadow-2xl">
          <div class="mb-2 flex items-center gap-2 text-sm font-semibold text-destructive">
            <Trash2 :size="15" />
            <span>{{ pendingDelete.kind === "single" ? "确认删除常用命令" : "确认批量删除常用命令" }}</span>
          </div>
          <p v-if="pendingDelete.kind === 'single'" class="mb-4 text-xs leading-relaxed text-foreground">
            确定要永久删除常用命令
            <code class="mx-1 rounded bg-muted px-1.5 py-0.5 font-mono font-semibold">{{
              pendingDelete.snippet.name
            }}</code>
            吗？此操作无法撤销。
          </p>
          <p v-else class="mb-4 text-xs leading-relaxed text-foreground">
            确定要永久删除已勾选的
            <strong class="mx-1 text-destructive">{{ pendingDelete.ids.length }}</strong>
            条常用命令吗？此操作无法撤销。
          </p>
          <div class="flex justify-end gap-2">
            <button
              type="button"
              class="cursor-pointer rounded-md border border-border bg-background px-3 py-1.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
              @click="pendingDelete = null"
            >
              取消
            </button>
            <button
              type="button"
              class="cursor-pointer rounded-md bg-destructive px-3 py-1.5 text-xs font-medium text-destructive-foreground hover:bg-destructive/90"
              @click="confirmDeleteCommands"
            >
              确认删除
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>
