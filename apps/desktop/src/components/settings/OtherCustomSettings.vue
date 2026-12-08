<script setup lang="ts">
/**
 * 设置页「其他设置」独立分区组件：
 * 集中管理会话列表隐私（隐藏主机用户和 IP）、已拉黑 IP 红色高亮、CPU/内存/硬盘红色告警百分比阈值、
 * 全局默认网络带宽上限（自动实时换算并提示理论峰值速率）、网络图表模式（条形图 / 波形图），
 * 以及完整的 IP / 网段备注管理（批量粘贴、文件导入导出、行内编辑、批量删除、清空、排序与搜索）。
 *
 * @author Silence
 * @created 2026-12-07
 */
import {
  Activity,
  BarChart3,
  Check,
  Download,
  EyeOff,
  Gauge,
  Pencil,
  Search,
  ShieldAlert,
  Tags,
  Trash2,
  Upload,
  X,
} from "@lucide/vue";
import { computed, onMounted, ref } from "vue";

import Select, { type SelectOption } from "@/components/ui/Select.vue";
import { formatSize } from "@/lib/files/format";
import { DEFAULT_IP_LOOKUP_URL_TEMPLATE, mbpsToBytesPerSec, useHostBandwidth } from "@/lib/monitor/bandwidthConfig";
import { useIpGeo } from "@/lib/monitor/ipGeo";

const {
  chartMode,
  alertThresholds,
  hideSessionEndpoint,
  highlightBlacklistedIpRed,
  ipLookupUrlTemplate,
  defaultBandwidthMbps,
  setDefaultBandwidthMbps,
  setAlertThresholds,
  setHideSessionEndpoint,
  setHighlightBlacklistedIpRed,
  setIpLookupUrlTemplate,
  toggleChartMode,
} = useHostBandwidth();

const { allRemarks, setRemark, lookup } = useIpGeo();

const cpuInput = ref(alertThresholds.cpu);
const memInput = ref(alertThresholds.memory);
const diskInput = ref(alertThresholds.disk);
const defaultBwInput = ref<string>(defaultBandwidthMbps.value !== null ? String(defaultBandwidthMbps.value) : "");
const savedNotice = ref<string | null>(null);

// --- IP / 网段备注管理状态 ---
const batchRemarkText = ref("");
const batchBusy = ref(false);
const remarkSearch = ref("");
const remarkSort = ref<"added-asc" | "added-desc" | "ip-asc" | "ip-desc">("added-asc");
const selectedRemarkKeys = ref<string[]>([]);
const editingOriginalKey = ref<string | null>(null);
const editingKeyDraft = ref("");
const editingValDraft = ref("");
const fileInputRef = ref<HTMLInputElement | null>(null);
const pendingRemarkDelete = ref<{ kind: "batch"; keys: string[] } | { kind: "clearAll" } | null>(null);

onMounted(() => {
  void lookup([]);
});

/**
 * 比较两个 IP / 网段字符串（提取首段 IPv4 按 4 段数值自然排序，其余按字典序）。
 * @author Silence
 * @created 2026-12-07
 */
function compareIpKey(a: string, b: string): number {
  const firstIp = (s: string) => s.split(/[-/]/)[0]?.trim() ?? s;
  const pa = firstIp(a).split(".").map(Number);
  const pb = firstIp(b).split(".").map(Number);
  if (pa.length === 4 && pb.length === 4 && pa.every((n) => !Number.isNaN(n)) && pb.every((n) => !Number.isNaN(n))) {
    for (let i = 0; i < 4; i += 1) {
      if (pa[i]! !== pb[i]!) return pa[i]! - pb[i]!;
    }
    return a.localeCompare(b, "en");
  }
  return a.localeCompare(b, "en");
}

/** 经过搜索过滤与排序后的已保存 IP / 网段备注列表。 */
const displayedRemarks = computed(() => {
  const entries = Object.entries(allRemarks);
  const q = remarkSearch.value.trim().toLowerCase();
  const filtered = q
    ? entries.filter(([key, val]) => key.toLowerCase().includes(q) || val.toLowerCase().includes(q))
    : [...entries];

  if (remarkSort.value === "added-desc") {
    return filtered.reverse();
  }
  if (remarkSort.value === "ip-asc") {
    return filtered.sort((a, b) => compareIpKey(a[0], b[0]));
  }
  if (remarkSort.value === "ip-desc") {
    return filtered.sort((a, b) => compareIpKey(b[0], a[0]));
  }
  return filtered;
});

/** 当前列表是否全部被选中。 */
const allRemarksSelected = computed(
  () =>
    displayedRemarks.value.length > 0 &&
    displayedRemarks.value.every(([key]) => selectedRemarkKeys.value.includes(key)),
);

/** 根据输入的带宽（Mbps）实时计算理论峰值速率提示文案。 */
function formatPeakHint(raw: unknown): string {
  const text = String(raw ?? "").trim();
  const mbps = Number(text);
  if (!text || !Number.isFinite(mbps) || mbps <= 0) {
    return "未设置全局默认带宽（设置后将在网络图表上绘制临界虚线并在超限时告警；单台主机可在“编辑会话”中单独覆盖）";
  }
  const bytesPerSec = mbpsToBytesPerSec(mbps);
  const mbPerSec = (bytesPerSec / (1024 * 1024)).toFixed(2);
  const kbPerSec = Math.round(bytesPerSec / 1024).toLocaleString();
  return `理论峰值速率：${formatSize(bytesPerSec)}/s（约 ${mbPerSec} MiB/s / ${kbPerSec} KiB/s）`;
}

const defaultPeakHint = computed(() => formatPeakHint(defaultBwInput.value));

/**
 * 展示短暂的保存成功反馈。
 * @author Silence
 * @created 2026-12-07
 */
function flashSaved(msg: string): void {
  savedNotice.value = msg;
  window.setTimeout(() => {
    if (savedNotice.value === msg) {
      savedNotice.value = null;
    }
  }, 3000);
}

/**
 * 保存 CPU / 内存 / 硬盘告警百分比阈值。
 * @author Silence
 * @created 2026-12-07
 */
function saveThresholds(): void {
  setAlertThresholds({
    cpu: Number(cpuInput.value),
    memory: Number(memInput.value),
    disk: Number(diskInput.value),
  });
  cpuInput.value = alertThresholds.cpu;
  memInput.value = alertThresholds.memory;
  diskInput.value = alertThresholds.disk;
  flashSaved("已保存 CPU / 内存 / 硬盘告警阈值");
}

/**
 * 保存全局默认带宽（Mbps）。
 * @author Silence
 * @created 2026-12-07
 */
function saveDefaultBandwidth(): void {
  const raw = String(defaultBwInput.value ?? "").trim();
  if (!raw) {
    setDefaultBandwidthMbps(null);
    defaultBwInput.value = "";
    flashSaved("已清除全局默认带宽");
    return;
  }
  const parsed = Number(raw);
  if (Number.isFinite(parsed) && parsed > 0) {
    setDefaultBandwidthMbps(parsed);
    defaultBwInput.value = String(defaultBandwidthMbps.value ?? parsed);
    flashSaved(`已保存全局默认带宽：${defaultBandwidthMbps.value ?? parsed} Mbps`);
  } else {
    flashSaved("请输入大于 0 的有效带宽数值");
  }
}

/**
 * 解析文本或 JSON 格式的 IP / 网段备注并批量写入。
 * @author Silence
 * @created 2026-12-07
 */
async function importRemarksFromRawText(rawText: string): Promise<void> {
  const trimmed = rawText.trim();
  if (!trimmed) {
    flashSaved("请先输入或选择至少一条 IP / 网段备注");
    return;
  }
  const pairs: [string, string][] = [];
  if (trimmed.startsWith("{")) {
    try {
      const obj = JSON.parse(trimmed) as Record<string, unknown>;
      for (const [k, v] of Object.entries(obj)) {
        if (typeof v === "string" && k.trim() && v.trim()) {
          pairs.push([k.trim(), v.trim()]);
        }
      }
    } catch {
      flashSaved("JSON 格式解析失败，请检查文件内容");
      return;
    }
  } else {
    const lines = trimmed
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter((l) => l && !l.startsWith("#"));
    for (const line of lines) {
      const match = /^([^\s,，=]+)[\s,，=]+(.+)$/.exec(line);
      if (match?.[1] && match[2]) {
        pairs.push([match[1].trim(), match[2].trim()]);
      }
    }
  }

  if (pairs.length === 0) {
    flashSaved("未识别到有效的 IP 备注行（格式：IP或网段 备注）");
    return;
  }

  batchBusy.value = true;
  let success = 0;
  let skipped = 0;
  try {
    for (const [key, val] of pairs) {
      try {
        await setRemark(key, val);
        success += 1;
      } catch {
        skipped += 1;
      }
    }
    flashSaved(
      skipped > 0
        ? `批量导入完成：成功 ${success} 条，跳过无效格式 ${skipped} 条`
        : `已成功批量保存 ${success} 条 IP / 网段备注`,
    );
  } finally {
    batchBusy.value = false;
  }
}

async function importBatchRemarks(): Promise<void> {
  await importRemarksFromRawText(batchRemarkText.value);
  batchRemarkText.value = "";
}

/**
 * 触发选择本地 .txt / .json 文件导入 IP 备注。
 * @author Silence
 * @created 2026-12-07
 */
async function onImportFileSelected(event: Event): Promise<void> {
  const input = event.target as HTMLInputElement;
  const file = input.files?.[0];
  input.value = "";
  if (!file) return;
  const content = await file.text();
  await importRemarksFromRawText(content);
}

/**
 * 导出全部已保存的 IP / 网段备注为 .txt 文件。
 * @author Silence
 * @created 2026-12-07
 */
function exportRemarksFile(): void {
  const entries = Object.entries(allRemarks);
  if (entries.length === 0) {
    flashSaved("暂无可导出的 IP 备注");
    return;
  }
  const text = entries.map(([k, v]) => `${k}\t${v}`).join("\n");
  const blob = new Blob([text], { type: "text/plain;charset=utf-8" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = `7shell-ip-remarks-${new Date().toISOString().slice(0, 10)}.txt`;
  link.click();
  URL.revokeObjectURL(url);
  flashSaved(`已导出 ${entries.length} 条 IP 备注`);
}

/**
 * 进入单条 IP 备注行内编辑模式。
 * @author Silence
 * @created 2026-12-07
 */
function startEditRemark(key: string, val: string): void {
  editingOriginalKey.value = key;
  editingKeyDraft.value = key;
  editingValDraft.value = val;
}

/**
 * 保存行内编辑后的 IP / 网段备注（若修改了 IP 键则自动移除旧键）。
 * @author Silence
 * @created 2026-12-07
 */
async function saveEditRemark(): Promise<void> {
  const orig = editingOriginalKey.value;
  const nextKey = editingKeyDraft.value.trim();
  const nextVal = editingValDraft.value.trim();
  if (!orig || !nextKey || !nextVal) {
    flashSaved("IP / 网段与备注内容均不能为空");
    return;
  }
  batchBusy.value = true;
  try {
    await setRemark(nextKey, nextVal);
    if (orig !== nextKey) {
      await setRemark(orig, "");
      selectedRemarkKeys.value = selectedRemarkKeys.value.filter((k) => k !== orig);
    }
    editingOriginalKey.value = null;
    flashSaved(`已更新备注：${nextKey}`);
  } catch (err) {
    flashSaved(`更新失败：${err instanceof Error ? err.message : String(err)}`);
  } finally {
    batchBusy.value = false;
  }
}

function toggleSelectAllRemarks(): void {
  if (allRemarksSelected.value) {
    const visibleSet = new Set(displayedRemarks.value.map(([k]) => k));
    selectedRemarkKeys.value = selectedRemarkKeys.value.filter((k) => !visibleSet.has(k));
  } else {
    const merged = new Set(selectedRemarkKeys.value);
    for (const [k] of displayedRemarks.value) {
      merged.add(k);
    }
    selectedRemarkKeys.value = Array.from(merged);
  }
}

function toggleSelectRemarkKey(key: string): void {
  if (selectedRemarkKeys.value.includes(key)) {
    selectedRemarkKeys.value = selectedRemarkKeys.value.filter((k) => k !== key);
  } else {
    selectedRemarkKeys.value = [...selectedRemarkKeys.value, key];
  }
}

async function removeSavedRemark(key: string): Promise<void> {
  await setRemark(key, "");
  selectedRemarkKeys.value = selectedRemarkKeys.value.filter((k) => k !== key);
  flashSaved(`已删除备注：${key}`);
}

/**
 * 在二次确认弹框确认后执行批量删除或清空全部 IP 备注。
 * @author Silence
 * @created 2026-12-07
 */
async function confirmPendingRemarkDelete(): Promise<void> {
  const task = pendingRemarkDelete.value;
  pendingRemarkDelete.value = null;
  if (!task) return;
  const keys = task.kind === "batch" ? task.keys : Object.keys(allRemarks);
  if (keys.length === 0) return;

  batchBusy.value = true;
  try {
    for (const k of keys) {
      await setRemark(k, "");
    }
    selectedRemarkKeys.value = [];
    flashSaved(task.kind === "batch" ? `已批量删除 ${keys.length} 条 IP 备注` : `已清空全部 ${keys.length} 条 IP 备注`);
  } finally {
    batchBusy.value = false;
  }
}
</script>

<template>
  <div class="space-y-5 text-sm">
    <p
      v-if="savedNotice"
      class="rounded-md border border-emerald-500/40 bg-emerald-500/10 px-3 py-1.5 text-xs text-emerald-500"
    >
      {{ savedNotice }}
    </p>

    <!-- 1. 会话列表与显示偏好 -->
    <section class="space-y-2 rounded-lg border border-border bg-card/40 p-4">
      <div class="flex items-center gap-2 font-medium">
        <EyeOff :size="15" class="text-primary" />
        <span>显示与隐私</span>
      </div>
      <label class="flex cursor-pointer items-center justify-between gap-4 pt-1">
        <div>
          <div class="text-xs font-medium text-foreground">隐藏用户与主机地址</div>
          <div class="text-[11px] text-muted-foreground">
            开启后，隐藏会话列表、主机监控、终端底部状态栏、标签页及独立窗口标题中的用户与主机
            IP/地址（适合录屏或演示保护隐私）
          </div>
        </div>
        <input
          type="checkbox"
          class="size-4 cursor-pointer accent-primary"
          :checked="hideSessionEndpoint"
          @change="setHideSessionEndpoint(($event.target as HTMLInputElement).checked)"
        />
      </label>
      <label class="flex cursor-pointer items-center justify-between gap-4 border-t border-border/60 pt-2.5">
        <div>
          <div class="text-xs font-medium text-foreground">已拉黑 IP 在各页面红色高亮显示</div>
          <div class="text-[11px] text-muted-foreground">
            开启后，已在防火墙黑名单中的 IP 在网络连接、登录历史、黑名单与终端实时 IP 提取窗中均以红色醒目显示
          </div>
        </div>
        <input
          type="checkbox"
          class="size-4 cursor-pointer accent-primary"
          :checked="highlightBlacklistedIpRed"
          @change="setHighlightBlacklistedIpRed(($event.target as HTMLInputElement).checked)"
        />
      </label>
      <!-- [custom] 在线 IP 归属地浏览器查询链接模板配置 -->
      <div class="space-y-1.5 border-t border-border/60 pt-2.5">
        <div class="text-xs font-medium text-foreground">在线 IP 查询链接模板（默认浏览器打开）</div>
        <div class="text-[11px] text-muted-foreground">
          在终端实时 IP 提取窗口右键“在线查询归属地”时使用默认浏览器打开，使用
          <code class="rounded bg-muted px-1 font-mono">{ip}</code> 作为 IP 占位符。
        </div>
        <div class="flex items-center gap-2">
          <input
            type="text"
            spellcheck="false"
            :value="ipLookupUrlTemplate"
            :placeholder="DEFAULT_IP_LOOKUP_URL_TEMPLATE"
            class="h-8 min-w-0 flex-1 rounded-md border border-input bg-background px-2.5 font-mono text-xs outline-none focus:border-primary"
            @change="setIpLookupUrlTemplate(($event.target as HTMLInputElement).value)"
          />
          <button
            type="button"
            class="h-8 shrink-0 cursor-pointer rounded-md border border-border bg-background px-2.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
            @click="setIpLookupUrlTemplate(DEFAULT_IP_LOOKUP_URL_TEMPLATE)"
          >
            恢复默认
          </button>
        </div>
      </div>
    </section>

    <!-- 2. CPU / 内存 / 硬盘告警阈值设置 -->
    <section class="space-y-3 rounded-lg border border-border bg-card/40 p-4">
      <div class="flex items-center gap-2 font-medium">
        <ShieldAlert :size="15" class="text-destructive" />
        <span>主机监控红色告警阈值（%）</span>
      </div>
      <p class="text-[11px] text-muted-foreground">
        当右侧主机监控面板中的 CPU、内存或主硬盘使用率达到或超过设定百分比时，对应进度条与数值将高亮显示为红色。
      </p>
      <div class="grid grid-cols-1 gap-3 sm:grid-cols-3">
        <label class="flex flex-col gap-1">
          <span class="text-xs text-muted-foreground">CPU 告警百分比 (%)</span>
          <input
            v-model.number="cpuInput"
            type="number"
            min="1"
            max="100"
            class="h-8 rounded-md border border-input bg-background px-2.5 font-mono text-xs outline-none focus:border-primary"
          />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-xs text-muted-foreground">内存告警百分比 (%)</span>
          <input
            v-model.number="memInput"
            type="number"
            min="1"
            max="100"
            class="h-8 rounded-md border border-input bg-background px-2.5 font-mono text-xs outline-none focus:border-primary"
          />
        </label>
        <label class="flex flex-col gap-1">
          <span class="text-xs text-muted-foreground">硬盘告警百分比 (%)</span>
          <input
            v-model.number="diskInput"
            type="number"
            min="1"
            max="100"
            class="h-8 rounded-md border border-input bg-background px-2.5 font-mono text-xs outline-none focus:border-primary"
          />
        </label>
      </div>
      <div class="flex justify-end">
        <button
          type="button"
          class="cursor-pointer rounded-md bg-primary px-3 py-1.5 text-xs font-medium text-primary-foreground hover:bg-primary/90"
          @click="saveThresholds()"
        >
          保存告警阈值
        </button>
      </div>
    </section>

    <!-- 3. 网络带宽上限与图表样式 -->
    <section class="space-y-4 rounded-lg border border-border bg-card/40 p-4">
      <div class="flex items-center justify-between gap-2">
        <div class="flex items-center gap-2 font-medium">
          <Gauge :size="15" class="text-amber-500" />
          <span>主机网络带宽上限与图表模式</span>
        </div>
        <button
          type="button"
          class="inline-flex cursor-pointer items-center gap-1.5 rounded-md border border-border bg-background px-2.5 py-1 text-xs hover:bg-accent"
          @click="toggleChartMode()"
        >
          <Activity v-if="chartMode === 'wave'" :size="13" class="text-primary" />
          <BarChart3 v-else :size="13" class="text-primary" />
          当前图表：{{ chartMode === "wave" ? "波形图（点击切换条形图）" : "条形图（点击切换波形图）" }}
        </button>
      </div>

      <div class="space-y-1.5">
        <label class="block text-xs text-muted-foreground">全局默认带宽上限（Mbps，未单独配置的主机将使用此值）</label>
        <div class="flex items-center gap-2">
          <input
            v-model="defaultBwInput"
            type="number"
            min="1"
            step="1"
            placeholder="例如：10、50、100"
            class="h-8 w-48 rounded-md border border-input bg-background px-2.5 font-mono text-xs outline-none focus:border-primary"
            @keydown.enter.prevent="saveDefaultBandwidth()"
          />
          <span class="text-xs text-muted-foreground">Mbps</span>
          <button
            type="button"
            class="cursor-pointer rounded-md bg-primary px-3 py-1.5 text-xs font-medium text-primary-foreground hover:bg-primary/90"
            @click="saveDefaultBandwidth()"
          >
            保存默认带宽
          </button>
          <button
            v-if="defaultBandwidthMbps !== null"
            type="button"
            class="cursor-pointer rounded-md border border-border bg-background px-2.5 py-1.5 text-xs text-muted-foreground hover:bg-accent"
            @click="
              defaultBwInput = '';
              saveDefaultBandwidth();
            "
          >
            清除
          </button>
        </div>
        <p class="font-mono text-[11px] text-amber-500">{{ defaultPeakHint }}</p>
        <p class="text-[11px] text-muted-foreground">
          提示：如需为某台主机单独设置不同带宽，请在左侧会话列表右键「编辑」该会话进行配置。
        </p>
      </div>
    </section>

    <!-- 4. IP / 网段备注批量导入导出与管理 -->
    <section class="space-y-3 rounded-lg border border-border bg-card/40 p-4">
      <div class="flex flex-wrap items-center justify-between gap-2">
        <div class="flex items-center gap-2 font-medium">
          <Tags :size="15" class="text-primary" />
          <span>IP / 网段备注管理</span>
        </div>
        <div class="flex items-center gap-1.5 text-xs">
          <input
            ref="fileInputRef"
            type="file"
            accept=".txt,.json,.csv"
            class="hidden"
            @change="onImportFileSelected"
          />
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 py-1 text-xs hover:bg-accent"
            @click="fileInputRef?.click()"
          >
            <Upload :size="12" />
            导入文件
          </button>
          <button
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 rounded border border-border bg-background px-2 py-1 text-xs hover:bg-accent"
            @click="exportRemarksFile()"
          >
            <Download :size="12" />
            导出
          </button>
          <button
            v-if="Object.keys(allRemarks).length > 0"
            type="button"
            class="inline-flex cursor-pointer items-center gap-1 rounded border border-destructive/40 px-2 py-1 text-xs text-destructive hover:bg-destructive/10"
            :disabled="batchBusy"
            @click="pendingRemarkDelete = { kind: 'clearAll' }"
          >
            <Trash2 :size="12" />
            清空全部
          </button>
        </div>
      </div>

      <p class="text-[11px] text-muted-foreground">
        每行一条，格式为 <code class="font-mono">IP或网段 备注</code>（支持单 IP、区间
        <code class="font-mono">180.142.71.196-180.142.71.255</code> 或 CIDR
        <code class="font-mono">180.142.71.1/16</code>，可用空格/逗号/等号分隔）。备注会自动追加显示在归属地之后。
      </p>
      <textarea
        v-model="batchRemarkText"
        rows="3"
        spellcheck="false"
        placeholder="示例：&#10;119.130.58.103 公司办公出口&#10;180.142.71.196-180.142.71.255 合作方业务段&#10;180.142.71.1/16 华东机房"
        class="w-full rounded-md border border-input bg-background p-2.5 font-mono text-xs outline-none focus:border-primary"
      />
      <div class="flex justify-end">
        <button
          type="button"
          class="cursor-pointer rounded-md bg-primary px-3 py-1.5 text-xs font-medium text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
          :disabled="batchBusy || !batchRemarkText.trim()"
          @click="importBatchRemarks()"
        >
          {{ batchBusy ? "保存中..." : "批量保存 IP 备注" }}
        </button>
      </div>

      <!-- 已保存列表：搜索、排序、批量删除、行内编辑 -->
      <div class="space-y-2 rounded-md border border-border/70 bg-muted/20 p-2.5">
        <div class="flex flex-wrap items-center gap-2 text-xs">
          <label class="inline-flex cursor-pointer items-center gap-1.5 text-[11px] text-muted-foreground select-none">
            <input
              type="checkbox"
              class="size-3.5 cursor-pointer accent-primary"
              :checked="allRemarksSelected"
              :disabled="displayedRemarks.length === 0"
              @change="toggleSelectAllRemarks()"
            />
            全选（{{ displayedRemarks.length }}）
          </label>
          <label class="relative flex min-w-40 flex-1 items-center">
            <Search :size="11" class="pointer-events-none absolute left-2 text-muted-foreground" />
            <input
              v-model="remarkSearch"
              type="search"
              placeholder="搜索 IP / 网段 / 备注..."
              class="h-7 w-full rounded border border-input bg-background pr-2 pl-6 text-xs outline-none focus:border-primary"
            />
          </label>
          <Select
            :model-value="remarkSort"
            :options="
              [
                { value: 'added-asc', label: '按添加顺序（旧→新）' },
                { value: 'added-desc', label: '按添加顺序（新→旧）' },
                { value: 'ip-asc', label: '按 IP 升序' },
                { value: 'ip-desc', label: '按 IP 降序' },
              ] as readonly SelectOption[]
            "
            size="compact"
            aria-label="备注排序方式"
            trigger-class="h-7 min-w-36 text-xs"
            @update:model-value="remarkSort = $event as typeof remarkSort"
          />
          <button
            v-if="selectedRemarkKeys.length > 0"
            type="button"
            class="inline-flex h-7 cursor-pointer items-center gap-1 rounded bg-destructive px-2.5 text-xs text-destructive-foreground hover:bg-destructive/90"
            :disabled="batchBusy"
            @click="pendingRemarkDelete = { kind: 'batch', keys: [...selectedRemarkKeys] }"
          >
            <Trash2 :size="11" />
            批量删除（{{ selectedRemarkKeys.length }}）
          </button>
        </div>

        <div v-if="displayedRemarks.length === 0" class="py-6 text-center text-xs text-muted-foreground">
          暂无匹配的 IP / 网段备注
        </div>

        <div v-else class="max-h-60 space-y-1 overflow-auto">
          <div
            v-for="[key, val] in displayedRemarks"
            :key="key"
            class="flex items-center gap-2 rounded px-2 py-1 text-xs hover:bg-accent/50"
          >
            <input
              type="checkbox"
              class="size-3.5 shrink-0 cursor-pointer accent-primary"
              :checked="selectedRemarkKeys.includes(key)"
              @change="toggleSelectRemarkKey(key)"
            />

            <template v-if="editingOriginalKey === key">
              <input
                v-model="editingKeyDraft"
                type="text"
                spellcheck="false"
                class="h-6 w-48 rounded border border-input bg-background px-1.5 font-mono text-xs outline-none focus:border-primary"
              />
              <input
                v-model="editingValDraft"
                type="text"
                class="h-6 min-w-0 flex-1 rounded border border-input bg-background px-1.5 text-xs outline-none focus:border-primary"
                @keydown.enter.prevent="saveEditRemark()"
              />
              <button
                type="button"
                class="shrink-0 cursor-pointer text-emerald-500 hover:text-emerald-400"
                title="保存修改"
                @click="saveEditRemark()"
              >
                <Check :size="13" />
              </button>
              <button
                type="button"
                class="shrink-0 cursor-pointer text-muted-foreground hover:text-foreground"
                title="取消编辑"
                @click="editingOriginalKey = null"
              >
                <X :size="13" />
              </button>
            </template>

            <template v-else>
              <div class="min-w-0 flex-1 truncate">
                <span class="font-mono text-foreground">{{ key }}</span>
                <span class="ml-2 text-primary">[{{ val }}]</span>
              </div>
              <button
                type="button"
                class="shrink-0 cursor-pointer text-muted-foreground hover:text-foreground"
                title="编辑修改"
                @click="startEditRemark(key, val)"
              >
                <Pencil :size="12" />
              </button>
              <button
                type="button"
                class="shrink-0 cursor-pointer text-muted-foreground hover:text-destructive"
                title="删除该备注"
                @click="removeSavedRemark(key)"
              >
                <Trash2 :size="12" />
              </button>
            </template>
          </div>
        </div>
      </div>
    </section>

    <!-- 批量删除 / 清空 IP 备注二次确认弹框 -->
    <Teleport to="body">
      <div
        v-if="pendingRemarkDelete"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-[1px]"
        @click.self="pendingRemarkDelete = null"
      >
        <div class="w-full max-w-md rounded-lg border border-border bg-card p-4 shadow-2xl">
          <div class="mb-2 flex items-center gap-2 text-sm font-semibold text-destructive">
            <Trash2 :size="15" />
            <span>{{ pendingRemarkDelete.kind === "batch" ? "确认批量删除 IP 备注" : "确认清空全部 IP 备注" }}</span>
          </div>
          <p v-if="pendingRemarkDelete.kind === 'batch'" class="mb-4 text-xs leading-relaxed text-foreground">
            确定要删除已勾选的
            <strong class="mx-1 text-destructive">{{ pendingRemarkDelete.keys.length }}</strong>
            条 IP / 网段备注吗？
          </p>
          <p v-else class="mb-4 text-xs leading-relaxed text-foreground">
            确定要清空全部已保存的
            <strong class="mx-1 text-destructive">{{ Object.keys(allRemarks).length }}</strong>
            条 IP / 网段备注吗？建议先点击“导出”备份。
          </p>
          <div class="flex justify-end gap-2">
            <button
              type="button"
              class="cursor-pointer rounded-md border border-border bg-background px-3 py-1.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
              @click="pendingRemarkDelete = null"
            >
              取消
            </button>
            <button
              type="button"
              class="cursor-pointer rounded-md bg-destructive px-3 py-1.5 text-xs font-medium text-destructive-foreground hover:bg-destructive/90"
              @click="confirmPendingRemarkDelete()"
            >
              确认删除
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>
