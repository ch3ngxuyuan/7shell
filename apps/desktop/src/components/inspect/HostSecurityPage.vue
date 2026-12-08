<script setup lang="ts">
/**
 * 远程主机安全与运维管理独立页面组件。
 *
 * 聚合四个运维子视图：
 * 1. 防火墙查看（firewalld / ufw / iptables 状态、开放端口、服务与原始规则）
 * 2. IP 黑名单管理（查看已封禁 IP + 归属地、手动封禁、一键解封）
 * 3. 在线登录用户管理（展示 TTY / PID / 来源 IP / 归属地，支持一键踢下线）
 * 4. 用户登录历史记录（成功登录 `last` + 失败登录 `lastb`，支持搜索过滤与一键拉黑/备注）
 *
 * @author Silence
 * @created 2026-12-07
 */
import {
  Ban,
  History,
  Pencil,
  Plus,
  Power,
  RefreshCw,
  Search,
  Shield,
  ShieldAlert,
  UserX,
  Users,
  X,
} from "@lucide/vue";
import { computed, ref, watch } from "vue";

import IpRemarkModal from "@/components/inspect/IpRemarkModal.vue";
import Select, { type SelectOption } from "@/components/ui/Select.vue";
import {
  type BlacklistSnapshot,
  type FirewallStatus,
  type LoginHistorySnapshot,
  type OnlineUserRow,
  hostBlacklistBan,
  hostBlacklistBanBatch,
  hostBlacklistList,
  hostBlacklistUnban,
  hostFirewallClosePort,
  hostFirewallOpenPort,
  hostFirewallReload,
  hostFirewallStatus,
  hostFirewallToggle,
  hostKickUser,
  hostLoginHistory,
  hostOnlineUsers,
} from "@/lib/backend/hostSecurity";
import { UNKNOWN } from "@/lib/monitor/format";
import { useHostBandwidth } from "@/lib/monitor/bandwidthConfig";
import { useIpGeo } from "@/lib/monitor/ipGeo";
import { TABLE, rowClass } from "@/lib/table";
import { useMonitorStore } from "@/stores/monitor";

type SecuritySection = "firewall" | "blacklist" | "users" | "history";

const props = defineProps<{
  /** 当前页面是否关联到已连接的活跃 SSH 会话 */
  live: boolean;
  /** 当前标签页是否处于激活显示状态 */
  active: boolean;
  /** [custom] 外部独立窗口模式下直接传入的共享 SSH handle */
  overrideHandle?: string | null;
}>();

const monitor = useMonitorStore();
const { lookup: lookupIpGeo, locationOf, remarkOf, hasRemark, setRemark } = useIpGeo();
const { highlightBlacklistedIpRed } = useHostBandwidth();

const section = ref<SecuritySection>("firewall");
const loading = ref(false);
const actionBusy = ref(false);
const errorText = ref<string | null>(null);
const noticeText = ref<string | null>(null);

const firewall = ref<FirewallStatus | null>(null);
const blacklist = ref<BlacklistSnapshot | null>(null);
const onlineUsers = ref<OnlineUserRow[]>([]);
const history = ref<LoginHistorySnapshot>({ logins: [], failures: [] });

// 过滤与表单状态
const banIpInput = ref("");
const blacklistKeyword = ref("");
const blacklistSortBy = ref<"ip" | "location" | null>(null);
const blacklistSortDir = ref<"asc" | "desc">("asc");
const historyKind = ref<"all" | "success" | "failed">("all");
const historyKeyword = ref("");
// 防火墙管理表单：放行端口与协议
const portInput = ref("");
const portProtocol = ref<"tcp" | "udp">("tcp");
// 登录历史批量选中 IP 集合
const selectedHistoryIps = ref<string[]>([]);

// IP 归属地手动备注弹窗状态
const remarkTargetIp = ref<string | null>(null);
// 防火墙关闭端口二次确认弹窗状态
const pendingClosePort = ref<{ port: string; proto: "tcp" | "udp" } | null>(null);
// IP 拉黑 / 批量拉黑 / 解封 二次确认弹窗状态
const pendingIpConfirm = ref<
  { kind: "ban"; ip: string } | { kind: "batchBan"; ips: string[] } | { kind: "unban"; ip: string } | null
>(null);

const currentHandle = computed(() => props.overrideHandle ?? (props.live ? (monitor.target?.handle ?? null) : null));

/**
 * 比较两个 IP 字符串（IPv4 按 4 段数字自然排序，其余按字典序排序）。
 * @author Silence
 * @created 2026-12-07
 */
function compareIpAddress(a: string, b: string): number {
  const pa = a.split(".").map(Number);
  const pb = b.split(".").map(Number);
  if (pa.length === 4 && pb.length === 4 && pa.every((n) => !Number.isNaN(n)) && pb.every((n) => !Number.isNaN(n))) {
    for (let i = 0; i < 4; i += 1) {
      if (pa[i]! !== pb[i]!) {
        return pa[i]! - pb[i]!;
      }
    }
    return 0;
  }
  return a.localeCompare(b, "en");
}

/**
 * 切换 IP 黑名单表格的排序列与方向。
 * @author Silence
 * @created 2026-12-07
 */
function toggleBlacklistSort(col: "ip" | "location"): void {
  if (blacklistSortBy.value === col) {
    blacklistSortDir.value = blacklistSortDir.value === "asc" ? "desc" : "asc";
  } else {
    blacklistSortBy.value = col;
    blacklistSortDir.value = "asc";
  }
}

/** 过滤并排序后的黑名单列表。 */
const filteredBlacklist = computed(() => {
  const entries = blacklist.value?.entries ?? [];
  const kw = blacklistKeyword.value.trim().toLowerCase();
  const matched = !kw
    ? [...entries]
    : entries.filter(
        (item) =>
          item.ip.toLowerCase().includes(kw) ||
          locationOf(item.ip).toLowerCase().includes(kw) ||
          item.rule.toLowerCase().includes(kw),
      );

  if (!blacklistSortBy.value) {
    return matched;
  }
  const factor = blacklistSortDir.value === "asc" ? 1 : -1;
  return matched.sort((left, right) => {
    if (blacklistSortBy.value === "ip") {
      return compareIpAddress(left.ip, right.ip) * factor;
    }
    return locationOf(left.ip).localeCompare(locationOf(right.ip), "zh-CN") * factor;
  });
});

/** 过滤后的登录历史列表。 */
const filteredHistory = computed(() => {
  const combined =
    historyKind.value === "success"
      ? history.value.logins
      : historyKind.value === "failed"
        ? history.value.failures
        : [...history.value.logins, ...history.value.failures];

  const kw = historyKeyword.value.trim().toLowerCase();
  if (!kw) {
    return combined;
  }
  return combined.filter(
    (item) =>
      item.user.toLowerCase().includes(kw) ||
      item.ip.toLowerCase().includes(kw) ||
      locationOf(item.ip).toLowerCase().includes(kw) ||
      item.tty.toLowerCase().includes(kw),
  );
});

/** 当前防火墙黑名单中已封禁的 IP 集合（自动剥离 ::ffff: 前缀便于准确匹配）。 */
const blacklistedIpSet = computed(() => {
  const set = new Set<string>();
  for (const entry of blacklist.value?.entries ?? []) {
    const normalized = entry.ip.trim().replace(/^::ffff:/i, "");
    if (normalized) {
      set.add(normalized);
    }
  }
  return set;
});

/**
 * 判断指定 IP 是否已在当前主机的防火墙黑名单中。
 * @author Silence
 * @created 2026-12-07
 */
function isIpBlacklisted(ip: string): boolean {
  const normalized = ip.trim().replace(/^::ffff:/i, "");
  return normalized.length > 0 && blacklistedIpSet.value.has(normalized);
}

/** 当前筛选出的登录历史中可拉黑的去重 IP 列表（排除空值、本地地址及已拉黑 IP）。 */
const bannableHistoryIps = computed(() => {
  const unique = new Set<string>();
  for (const item of filteredHistory.value) {
    const ip = item.ip.trim();
    if (ip && ip !== "0.0.0.0" && ip !== "127.0.0.1" && ip !== "::1" && !isIpBlacklisted(ip)) {
      unique.add(ip);
    }
  }
  return [...unique];
});

/** 当前筛选出的可拉黑 IP 是否已全部勾选。 */
const allHistorySelected = computed(
  () =>
    bannableHistoryIps.value.length > 0 &&
    bannableHistoryIps.value.every((ip) => selectedHistoryIps.value.includes(ip)),
);

/**
 * 切换登录历史全选 / 取消全选状态。
 * @author Silence
 * @created 2026-12-07
 */
function toggleSelectAllHistory(): void {
  if (allHistorySelected.value) {
    selectedHistoryIps.value = [];
  } else {
    selectedHistoryIps.value = [...bannableHistoryIps.value];
  }
}

/**
 * 切换单个登录历史 IP 的批量选中状态。
 * @author Silence
 * @created 2026-12-07
 */
function toggleHistoryIp(ip: string): void {
  if (selectedHistoryIps.value.includes(ip)) {
    selectedHistoryIps.value = selectedHistoryIps.value.filter((item) => item !== ip);
  } else {
    selectedHistoryIps.value = [...selectedHistoryIps.value, ip];
  }
}

/**
 * 触发批量封禁已勾选登录历史 IP 的二次确认弹框。
 * @author Silence
 * @created 2026-12-07
 */
function batchBanSelectedHistory(): void {
  const targets = selectedHistoryIps.value;
  if (!currentHandle.value || targets.length === 0) {
    return;
  }
  pendingIpConfirm.value = { kind: "batchBan", ips: [...targets] };
}

/**
 * 触发单条 IP 拉黑或解封的二次确认弹框。
 * @author Silence
 * @created 2026-12-07
 */
function requestIpConfirm(kind: "ban" | "unban", ip: string): void {
  const trimmed = ip.trim();
  if (!trimmed) return;
  pendingIpConfirm.value = { kind, ip: trimmed };
}

/**
 * 二次确认弹框确认后执行单条拉黑、批量拉黑或解封。
 * @author Silence
 * @created 2026-12-07
 */
async function executePendingIpConfirm(): Promise<void> {
  const handle = currentHandle.value;
  const req = pendingIpConfirm.value;
  pendingIpConfirm.value = null;
  if (!handle || !req) return;

  actionBusy.value = true;
  errorText.value = null;
  noticeText.value = null;
  try {
    if (req.kind === "ban") {
      blacklist.value = await hostBlacklistBan(handle, req.ip);
      banIpInput.value = "";
      noticeText.value = `已将 ${req.ip} 加入防火墙黑名单`;
    } else if (req.kind === "unban") {
      blacklist.value = await hostBlacklistUnban(handle, req.ip);
      noticeText.value = `已从防火墙黑名单解封 ${req.ip}`;
    } else {
      blacklist.value = await hostBlacklistBanBatch(handle, req.ips);
      selectedHistoryIps.value = [];
      noticeText.value = `已批量将 ${req.ips.length} 个 IP 加入防火墙黑名单`;
    }
    void lookupIpGeo(blacklist.value.entries.map((item) => item.ip));
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    actionBusy.value = false;
  }
}

/**
 * 开启或关闭远程主机防火墙。
 * @author Silence
 * @created 2026-12-07
 */
async function toggleFirewall(enable: boolean): Promise<void> {
  const handle = currentHandle.value;
  if (!handle) {
    return;
  }
  if (!window.confirm(enable ? "确定开启远程主机防火墙吗？" : "确定关闭远程主机防火墙吗？")) {
    return;
  }
  actionBusy.value = true;
  errorText.value = null;
  noticeText.value = null;
  try {
    firewall.value = await hostFirewallToggle(handle, enable);
    noticeText.value = enable ? "已开启防火墙" : "已关闭防火墙";
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    actionBusy.value = false;
  }
}

/**
 * 重载远程主机防火墙规则。
 * @author Silence
 * @created 2026-12-07
 */
async function reloadFirewall(): Promise<void> {
  const handle = currentHandle.value;
  if (!handle) {
    return;
  }
  actionBusy.value = true;
  errorText.value = null;
  noticeText.value = null;
  try {
    firewall.value = await hostFirewallReload(handle);
    noticeText.value = "防火墙规则已重载";
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    actionBusy.value = false;
  }
}

/**
 * 放行指定端口或端口段。
 * @author Silence
 * @created 2026-12-07
 */
async function openFirewallPort(): Promise<void> {
  const handle = currentHandle.value;
  const port = portInput.value.trim();
  if (!handle || !port) {
    return;
  }
  actionBusy.value = true;
  errorText.value = null;
  noticeText.value = null;
  try {
    firewall.value = await hostFirewallOpenPort(handle, port, portProtocol.value);
    portInput.value = "";
    noticeText.value = `已放行端口 ${port}/${portProtocol.value}`;
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    actionBusy.value = false;
  }
}

/**
 * 触发关闭已放行端口的二次确认弹框（如 `8080/tcp`）。
 * @author Silence
 * @created 2026-12-07
 */
function requestCloseFirewallPort(portToken: string): void {
  const [portPart, protoPart] = portToken.split("/");
  const port = (portPart ?? "").trim();
  const proto: "tcp" | "udp" = protoPart?.toLowerCase() === "udp" ? "udp" : "tcp";
  if (!port) {
    return;
  }
  pendingClosePort.value = { port, proto };
}

/**
 * 在二次确认弹框确认后执行关闭防火墙放行端口。
 * @author Silence
 * @created 2026-12-07
 */
async function confirmCloseFirewallPort(): Promise<void> {
  const handle = currentHandle.value;
  const target = pendingClosePort.value;
  if (!handle || !target) {
    pendingClosePort.value = null;
    return;
  }
  const { port, proto } = target;
  pendingClosePort.value = null;
  actionBusy.value = true;
  errorText.value = null;
  noticeText.value = null;
  try {
    firewall.value = await hostFirewallClosePort(handle, port, proto);
    noticeText.value = `已关闭端口 ${port}/${proto}`;
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    actionBusy.value = false;
  }
}

/**
 * 刷新当前激活子页签的数据，并自动触发可见 IP 的批量归属地查询。
 * @author Silence
 * @created 2026-12-07
 */
async function refreshCurrent(): Promise<void> {
  const handle = currentHandle.value;
  if (!handle) {
    return;
  }
  loading.value = true;
  errorText.value = null;
  try {
    if (section.value === "firewall") {
      firewall.value = await hostFirewallStatus(handle);
    } else if (section.value === "blacklist") {
      blacklist.value = await hostBlacklistList(handle);
      void lookupIpGeo(blacklist.value.entries.map((item) => item.ip));
    } else if (section.value === "users") {
      onlineUsers.value = await hostOnlineUsers(handle);
      void lookupIpGeo(onlineUsers.value.map((item) => item.fromIp));
    } else {
      // 并行同步黑名单，确保登录历史中准确标记“已拉黑”状态
      const [historyRes, blacklistRes] = await Promise.all([
        hostLoginHistory(handle, 100),
        hostBlacklistList(handle).catch(() => blacklist.value),
      ]);
      history.value = historyRes;
      if (blacklistRes) {
        blacklist.value = blacklistRes;
      }
      void lookupIpGeo([
        ...history.value.logins.map((item) => item.ip),
        ...history.value.failures.map((item) => item.ip),
      ]);
    }
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    loading.value = false;
  }
}

/**
 * 封禁指定 IP 并同步刷新黑名单。
 * @author Silence
 * @created 2026-12-07
 */
async function banIp(ip: string): Promise<void> {
  const handle = currentHandle.value;
  const trimmed = ip.trim();
  if (!handle || !trimmed) {
    return;
  }
  actionBusy.value = true;
  errorText.value = null;
  noticeText.value = null;
  try {
    blacklist.value = await hostBlacklistBan(handle, trimmed);
    banIpInput.value = "";
    noticeText.value = `已将 ${trimmed} 加入防火墙黑名单`;
    void lookupIpGeo(blacklist.value.entries.map((item) => item.ip));
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    actionBusy.value = false;
  }
}

/**
 * 踢下线指定在线用户（带二次确认）。
 * @author Silence
 * @created 2026-12-07
 */
async function kickUser(row: OnlineUserRow): Promise<void> {
  const handle = currentHandle.value;
  if (!handle) {
    return;
  }
  const confirmed = window.confirm(`确定强制踢下线用户 ${row.user} (${row.tty}) 吗？`);
  if (!confirmed) {
    return;
  }
  actionBusy.value = true;
  errorText.value = null;
  noticeText.value = null;
  try {
    await hostKickUser(handle, row.tty, row.pid);
    noticeText.value = `已向 ${row.user} (${row.tty}) 发送下线指令`;
    onlineUsers.value = await hostOnlineUsers(handle);
  } catch (error) {
    errorText.value = error instanceof Error ? error.message : String(error);
  } finally {
    actionBusy.value = false;
  }
}

/**
 * 打开指定 IP 的手动归属地备注弹窗。
 * @author Silence
 * @created 2026-12-07
 */
function openRemark(ip: string): void {
  if (!ip.trim()) {
    return;
  }
  remarkTargetIp.value = ip.trim();
}

/**
 * 保存或清除 IP 手动归属地备注。
 * @author Silence
 * @created 2026-12-07
 */
async function saveRemark(ip: string, remark: string): Promise<void> {
  await setRemark(ip, remark);
  remarkTargetIp.value = null;
}

watch(
  [() => props.active, currentHandle, section],
  ([active, handle]) => {
    if (active && handle) {
      void refreshCurrent();
    }
  },
  { immediate: true },
);
</script>

<template>
  <div class="flex min-h-0 flex-1 flex-col gap-2">
    <!-- 顶部子页签切换与刷新按钮 -->
    <div class="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-border pb-2">
      <button
        type="button"
        class="flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs transition-colors"
        :class="section === 'firewall' ? 'bg-primary text-primary-foreground' : 'text-muted-foreground hover:bg-accent'"
        @click="section = 'firewall'"
      >
        <Shield :size="13" />
        防火墙
      </button>
      <button
        type="button"
        class="flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs transition-colors"
        :class="
          section === 'blacklist' ? 'bg-primary text-primary-foreground' : 'text-muted-foreground hover:bg-accent'
        "
        @click="section = 'blacklist'"
      >
        <ShieldAlert :size="13" />
        IP 黑名单
      </button>
      <button
        type="button"
        class="flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs transition-colors"
        :class="section === 'users' ? 'bg-primary text-primary-foreground' : 'text-muted-foreground hover:bg-accent'"
        @click="section = 'users'"
      >
        <Users :size="13" />
        登录用户
      </button>
      <button
        type="button"
        class="flex items-center gap-1.5 rounded-md px-2.5 py-1 text-xs transition-colors"
        :class="section === 'history' ? 'bg-primary text-primary-foreground' : 'text-muted-foreground hover:bg-accent'"
        @click="section = 'history'"
      >
        <History :size="13" />
        登录历史
      </button>

      <span class="flex-1" />

      <button
        type="button"
        class="flex items-center gap-1 rounded-md border border-border px-2.5 py-1 text-xs text-muted-foreground transition-colors hover:bg-accent hover:text-foreground disabled:opacity-50"
        :disabled="loading || !currentHandle"
        @click="refreshCurrent"
      >
        <RefreshCw :size="12" :class="loading ? 'animate-spin' : ''" />
        刷新
      </button>
    </div>

    <p v-if="errorText" class="shrink-0 rounded-md border border-destructive/40 bg-destructive/10 px-3 py-1.5 text-xs">
      {{ errorText }}
    </p>
    <p v-if="noticeText" class="shrink-0 rounded-md border border-primary/30 bg-primary/10 px-3 py-1.5 text-xs">
      {{ noticeText }}
    </p>

    <!-- 1. 防火墙查看与管理 -->
    <div v-if="section === 'firewall'" class="flex min-h-0 flex-1 flex-col gap-3 overflow-auto">
      <div class="flex shrink-0 flex-wrap items-center gap-1.5">
        <input
          v-model="portInput"
          type="text"
          spellcheck="false"
          placeholder="放行端口，如 8080 或 8000-8010"
          class="w-56 rounded-md border border-border bg-background px-2.5 py-1 font-mono text-xs focus:outline-none"
          @keydown.enter.prevent="openFirewallPort"
        />
        <Select
          :model-value="portProtocol"
          :options="
            [
              { value: 'tcp', label: 'tcp' },
              { value: 'udp', label: 'udp' },
            ] as readonly SelectOption[]
          "
          size="compact"
          aria-label="放行端口协议"
          trigger-class="h-[26px] min-w-16 font-mono text-xs"
          @update:model-value="portProtocol = $event as 'tcp' | 'udp'"
        />
        <button
          type="button"
          class="flex items-center gap-1 rounded-md bg-primary px-2.5 py-1 text-xs text-primary-foreground hover:bg-primary/90 disabled:opacity-50"
          :disabled="actionBusy || !portInput.trim()"
          @click="openFirewallPort"
        >
          <Plus :size="12" />
          放行端口
        </button>

        <span class="flex-1" />

        <button
          type="button"
          class="flex items-center gap-1 rounded-md border border-border px-2.5 py-1 text-xs text-muted-foreground hover:bg-accent hover:text-foreground disabled:opacity-50"
          :disabled="actionBusy || !firewall || firewall.backend === 'none'"
          @click="reloadFirewall"
        >
          <RefreshCw :size="12" />
          重载规则
        </button>
        <button
          v-if="firewall && (firewall.backend === 'firewalld' || firewall.backend === 'ufw')"
          type="button"
          class="flex items-center gap-1 rounded-md border px-2.5 py-1 text-xs disabled:opacity-50"
          :class="
            firewall.active
              ? 'border-destructive/40 text-destructive hover:bg-destructive/10'
              : 'border-success/40 text-success hover:bg-success/10'
          "
          :disabled="actionBusy"
          @click="toggleFirewall(!firewall.active)"
        >
          <Power :size="12" />
          {{ firewall.active ? "关闭防火墙" : "开启防火墙" }}
        </button>
      </div>

      <div class="grid grid-cols-1 gap-2 sm:grid-cols-3">
        <div class="rounded-md border border-border bg-card/40 px-3 py-2">
          <div class="text-[11px] text-muted-foreground">防火墙后端</div>
          <div class="mt-0.5 font-mono text-sm font-medium">{{ firewall?.backend ?? UNKNOWN }}</div>
        </div>
        <div class="rounded-md border border-border bg-card/40 px-3 py-2">
          <div class="text-[11px] text-muted-foreground">运行状态</div>
          <div class="mt-0.5 text-sm font-medium" :class="firewall?.active ? 'text-success' : 'text-muted-foreground'">
            {{ firewall ? (firewall.active ? "已启用" : "未启用") : UNKNOWN }}
          </div>
        </div>
        <div class="rounded-md border border-border bg-card/40 px-3 py-2">
          <div class="text-[11px] text-muted-foreground">摘要</div>
          <div class="mt-0.5 truncate font-mono text-xs">{{ firewall?.summary || UNKNOWN }}</div>
        </div>
      </div>

      <div class="grid grid-cols-1 gap-2 sm:grid-cols-2">
        <div class="rounded-md border border-border bg-card/30 p-3">
          <div class="mb-1.5 text-xs font-medium text-muted-foreground">已放行端口</div>
          <div v-if="firewall && firewall.ports.length > 0" class="flex flex-wrap gap-1.5">
            <span
              v-for="port in firewall.ports"
              :key="port"
              class="inline-flex items-center gap-1 rounded border border-border bg-background px-2 py-0.5 font-mono text-xs"
            >
              {{ port }}
              <button
                type="button"
                class="text-muted-foreground/70 hover:text-destructive"
                title="关闭该放行端口"
                :disabled="actionBusy"
                @click="requestCloseFirewallPort(port)"
              >
                <X :size="11" />
              </button>
            </span>
          </div>
          <p v-else class="text-xs text-muted-foreground">暂无单独放行的端口记录</p>
        </div>

        <div class="rounded-md border border-border bg-card/30 p-3">
          <div class="mb-1.5 text-xs font-medium text-muted-foreground">已放行服务</div>
          <div v-if="firewall && firewall.services.length > 0" class="flex flex-wrap gap-1.5">
            <span
              v-for="service in firewall.services"
              :key="service"
              class="rounded border border-border bg-background px-2 py-0.5 font-mono text-xs"
            >
              {{ service }}
            </span>
          </div>
          <p v-else class="text-xs text-muted-foreground">暂无服务白名单记录</p>
        </div>
      </div>

      <div class="flex min-h-0 flex-1 flex-col rounded-md border border-border bg-card/20 p-3">
        <div class="mb-1.5 text-xs font-medium text-muted-foreground">原始规则输出</div>
        <pre class="min-h-0 flex-1 overflow-auto font-mono text-xs leading-relaxed whitespace-pre-wrap">{{
          firewall?.rawOutput || "暂无规则输出"
        }}</pre>
      </div>
    </div>

    <!-- 2. IP 黑名单管理 -->
    <div v-else-if="section === 'blacklist'" class="flex min-h-0 flex-1 flex-col gap-2">
      <div class="flex shrink-0 flex-wrap items-center gap-1.5">
        <input
          v-model="banIpInput"
          type="text"
          spellcheck="false"
          placeholder="输入要封禁的 IP（IPv4 / IPv6）"
          class="w-60 rounded-md border border-border bg-background px-2.5 py-1 font-mono text-xs focus:outline-none"
          @keydown.enter.prevent="banIp(banIpInput)"
        />
        <button
          type="button"
          class="flex items-center gap-1 rounded-md bg-destructive px-2.5 py-1 text-xs text-destructive-foreground hover:bg-destructive/90 disabled:opacity-50"
          :disabled="actionBusy || !banIpInput.trim()"
          @click="banIp(banIpInput)"
        >
          <Ban :size="12" />
          封禁 IP
        </button>

        <Select
          :model-value="blacklistSortBy ? `${blacklistSortBy}:${blacklistSortDir}` : 'default'"
          :options="
            [
              { value: 'default', label: '排序：默认顺序' },
              { value: 'ip:asc', label: '排序：按 IP 升序' },
              { value: 'ip:desc', label: '排序：按 IP 降序' },
              { value: 'location:asc', label: '排序：按归属地升序' },
              { value: 'location:desc', label: '排序：按归属地降序' },
            ] as readonly SelectOption[]
          "
          size="compact"
          aria-label="黑名单排序"
          trigger-class="ml-auto h-[26px] min-w-36 text-xs"
          @update:model-value="
            (() => {
              if ($event === 'default') {
                blacklistSortBy = null;
              } else {
                const [col, dir] = $event.split(':') as ['ip' | 'location', 'asc' | 'desc'];
                blacklistSortBy = col;
                blacklistSortDir = dir;
              }
            })()
          "
        />

        <div class="relative flex w-56 items-center">
          <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
          <input
            v-model="blacklistKeyword"
            type="search"
            spellcheck="false"
            placeholder="搜索已封禁 IP / 归属地"
            class="w-full rounded-md border border-border bg-background py-1 pr-2 pl-7 text-xs focus:outline-none"
          />
        </div>
      </div>

      <div class="min-h-0 flex-1 overflow-auto">
        <table :class="TABLE.page.table" aria-label="IP 黑名单">
          <thead :class="TABLE.page.head">
            <tr :class="TABLE.page.headRow">
              <th class="w-40 text-left" :class="TABLE.page.headCell">
                <button
                  type="button"
                  class="inline-flex cursor-pointer items-center gap-1 hover:text-foreground"
                  title="点击按 IP 排序"
                  @click="toggleBlacklistSort('ip')"
                >
                  <span>IP</span>
                  <span class="text-[10px]" :class="blacklistSortBy === 'ip' ? 'text-primary' : 'opacity-40'">
                    {{ blacklistSortBy === "ip" ? (blacklistSortDir === "asc" ? "↑" : "↓") : "↕" }}
                  </span>
                </button>
              </th>
              <th class="w-48 text-left" :class="TABLE.page.headCell">
                <button
                  type="button"
                  class="inline-flex cursor-pointer items-center gap-1 hover:text-foreground"
                  title="点击按归属地排序"
                  @click="toggleBlacklistSort('location')"
                >
                  <span>归属地</span>
                  <span class="text-[10px]" :class="blacklistSortBy === 'location' ? 'text-primary' : 'opacity-40'">
                    {{ blacklistSortBy === "location" ? (blacklistSortDir === "asc" ? "↑" : "↓") : "↕" }}
                  </span>
                </button>
              </th>
              <th class="text-left" :class="TABLE.page.headCell">规则</th>
              <th class="w-28 text-right" :class="TABLE.page.headCell">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="entry in filteredBlacklist" :key="entry.ip" :class="rowClass('page')">
              <td
                class="font-mono"
                :class="[TABLE.page.cell, highlightBlacklistedIpRed ? 'font-semibold text-destructive' : '']"
              >
                {{ entry.ip }}
              </td>
              <td class="truncate" :class="TABLE.page.cell" :title="locationOf(entry.ip)">
                <span :class="hasRemark(entry.ip) ? 'text-primary font-medium' : 'text-muted-foreground'">
                  {{ locationOf(entry.ip) }}
                </span>
              </td>
              <td class="truncate font-mono text-muted-foreground" :class="TABLE.page.cell" :title="entry.rule">
                {{ entry.rule }}
              </td>
              <td class="text-right" :class="TABLE.page.cell">
                <div class="inline-flex items-center gap-1.5">
                  <button
                    type="button"
                    class="rounded border border-border px-1.5 py-0.5 text-[11px] text-muted-foreground hover:bg-accent hover:text-foreground"
                    title="备注归属地"
                    @click="openRemark(entry.ip)"
                  >
                    <Pencil :size="11" />
                  </button>
                  <button
                    type="button"
                    class="cursor-pointer rounded border border-border px-2 py-0.5 text-[11px] text-muted-foreground hover:bg-accent hover:text-foreground"
                    :disabled="actionBusy"
                    @click="requestIpConfirm('unban', entry.ip)"
                  >
                    解封
                  </button>
                </div>
              </td>
            </tr>
            <tr v-if="filteredBlacklist.length === 0">
              <td colspan="4" :class="TABLE.page.emptyCell">
                当前没有黑名单记录（后端：{{ blacklist?.backend ?? UNKNOWN }}）
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>

    <!-- 3. 在线登录用户管理 -->
    <div v-else-if="section === 'users'" class="min-h-0 flex-1 overflow-auto">
      <table :class="TABLE.page.table" aria-label="在线登录用户">
        <thead :class="TABLE.page.head">
          <tr :class="TABLE.page.headRow">
            <th class="w-28 text-left" :class="TABLE.page.headCell">用户</th>
            <th class="w-24 text-left" :class="TABLE.page.headCell">终端</th>
            <th class="w-20 text-right" :class="TABLE.page.headCell">PID</th>
            <th class="w-36 text-left" :class="TABLE.page.headCell">来源 IP</th>
            <th class="w-44 text-left" :class="TABLE.page.headCell">归属地</th>
            <th class="w-36 text-left" :class="TABLE.page.headCell">登录时间</th>
            <th class="w-28 text-right" :class="TABLE.page.headCell">操作</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="user in onlineUsers" :key="`${user.user}:${user.tty}:${user.pid ?? 0}`" :class="rowClass('page')">
            <td class="font-mono" :class="TABLE.page.cell">{{ user.user }}</td>
            <td class="font-mono text-muted-foreground" :class="TABLE.page.cell">{{ user.tty }}</td>
            <td class="text-right font-mono" :class="TABLE.page.cell">{{ user.pid ?? UNKNOWN }}</td>
            <td class="font-mono" :class="TABLE.page.cell">{{ user.fromIp || UNKNOWN }}</td>
            <td class="truncate" :class="TABLE.page.cell" :title="locationOf(user.fromIp)">
              <span :class="hasRemark(user.fromIp) ? 'text-primary font-medium' : 'text-muted-foreground'">
                {{ locationOf(user.fromIp) }}
              </span>
            </td>
            <td class="font-mono text-muted-foreground" :class="TABLE.page.cell">{{ user.loginTime }}</td>
            <td class="text-right" :class="TABLE.page.cell">
              <div class="inline-flex items-center gap-1.5">
                <button
                  v-if="user.fromIp"
                  type="button"
                  class="rounded border border-border px-1.5 py-0.5 text-[11px] text-muted-foreground hover:bg-accent hover:text-foreground"
                  title="备注归属地"
                  @click="openRemark(user.fromIp)"
                >
                  <Pencil :size="11" />
                </button>
                <button
                  type="button"
                  class="inline-flex items-center gap-1 rounded border border-destructive/40 px-2 py-0.5 text-[11px] text-destructive hover:bg-destructive/10"
                  :disabled="actionBusy"
                  @click="kickUser(user)"
                >
                  <UserX :size="11" />
                  踢下线
                </button>
              </div>
            </td>
          </tr>
          <tr v-if="onlineUsers.length === 0">
            <td colspan="7" :class="TABLE.page.emptyCell">当前没有检测到在线登录用户</td>
          </tr>
        </tbody>
      </table>
    </div>

    <!-- 4. 用户登录历史记录 -->
    <div v-else class="flex min-h-0 flex-1 flex-col gap-2">
      <div class="flex shrink-0 flex-wrap items-center gap-1.5">
        <Select
          :model-value="historyKind"
          :options="
            [
              { value: 'all', label: `全部记录（${history.logins.length + history.failures.length}）` },
              { value: 'success', label: `成功登录（${history.logins.length}）` },
              { value: 'failed', label: `失败登录（${history.failures.length}）` },
            ] as readonly SelectOption[]
          "
          size="compact"
          aria-label="登录记录类型"
          trigger-class="h-[26px] min-w-32 text-xs"
          @update:model-value="historyKind = $event as typeof historyKind"
        />

        <div class="relative flex min-w-52 flex-1 items-center">
          <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
          <input
            v-model="historyKeyword"
            type="search"
            spellcheck="false"
            placeholder="搜索用户名 / IP / 归属地 / 终端"
            class="w-full rounded-md border border-border bg-background py-1 pr-2 pl-7 text-xs focus:outline-none"
          />
        </div>

        <button
          type="button"
          class="flex shrink-0 items-center gap-1 rounded-md bg-destructive px-2.5 py-1 text-xs text-destructive-foreground hover:bg-destructive/90 disabled:opacity-50"
          :disabled="actionBusy || selectedHistoryIps.length === 0"
          @click="batchBanSelectedHistory"
        >
          <Ban :size="12" />
          批量拉黑（{{ selectedHistoryIps.length }}）
        </button>
      </div>

      <div class="min-h-0 flex-1 overflow-auto">
        <table :class="TABLE.page.table" aria-label="用户登录历史">
          <thead :class="TABLE.page.head">
            <tr :class="TABLE.page.headRow">
              <th class="w-9 text-center" :class="TABLE.page.headCell">
                <input
                  type="checkbox"
                  :checked="allHistorySelected"
                  :disabled="bannableHistoryIps.length === 0"
                  title="全选 / 取消全选可拉黑 IP"
                  class="size-3.5 accent-primary"
                  @change="toggleSelectAllHistory"
                />
              </th>
              <th class="w-16 text-left" :class="TABLE.page.headCell">类型</th>
              <th class="w-28 text-left" :class="TABLE.page.headCell">用户</th>
              <th class="w-24 text-left" :class="TABLE.page.headCell">终端</th>
              <th class="w-36 text-left" :class="TABLE.page.headCell">来源 IP</th>
              <th class="w-44 text-left" :class="TABLE.page.headCell">归属地</th>
              <th class="text-left" :class="TABLE.page.headCell">时间 / 时长</th>
              <th class="w-28 text-right" :class="TABLE.page.headCell">操作</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="(item, index) in filteredHistory"
              :key="`${item.kind}:${item.user}:${item.ip}:${index}`"
              :class="rowClass('page')"
            >
              <td class="text-center" :class="TABLE.page.cell">
                <input
                  v-if="
                    item.ip &&
                    item.ip !== '0.0.0.0' &&
                    item.ip !== '127.0.0.1' &&
                    item.ip !== '::1' &&
                    !isIpBlacklisted(item.ip)
                  "
                  type="checkbox"
                  :checked="selectedHistoryIps.includes(item.ip)"
                  class="size-3.5 accent-primary"
                  @change="toggleHistoryIp(item.ip)"
                />
              </td>
              <td :class="TABLE.page.cell">
                <span
                  class="rounded px-1.5 py-0.5 text-[10px]"
                  :class="item.kind === 'failed' ? 'bg-destructive/15 text-destructive' : 'bg-success/15 text-success'"
                >
                  {{ item.kind === "failed" ? "失败" : "成功" }}
                </span>
              </td>
              <td class="font-mono" :class="TABLE.page.cell">{{ item.user }}</td>
              <td class="font-mono text-muted-foreground" :class="TABLE.page.cell">{{ item.tty }}</td>
              <td
                class="font-mono"
                :class="[
                  TABLE.page.cell,
                  highlightBlacklistedIpRed && isIpBlacklisted(item.ip) ? 'font-semibold text-destructive' : '',
                ]"
              >
                {{ item.ip || UNKNOWN }}
              </td>
              <td class="truncate" :class="TABLE.page.cell" :title="locationOf(item.ip)">
                <span :class="hasRemark(item.ip) ? 'text-primary font-medium' : 'text-muted-foreground'">
                  {{ locationOf(item.ip) }}
                </span>
              </td>
              <td class="truncate font-mono text-muted-foreground" :class="TABLE.page.cell" :title="item.timeInfo">
                {{ item.timeInfo }}
              </td>
              <td class="text-right" :class="TABLE.page.cell">
                <div v-if="item.ip && item.ip !== '0.0.0.0'" class="inline-flex items-center gap-1">
                  <button
                    type="button"
                    class="rounded border border-border px-1.5 py-0.5 text-[11px] text-muted-foreground hover:bg-accent hover:text-foreground"
                    title="备注归属地"
                    @click="openRemark(item.ip)"
                  >
                    <Pencil :size="11" />
                  </button>
                  <span
                    v-if="isIpBlacklisted(item.ip)"
                    class="rounded border border-border bg-muted px-1.5 py-0.5 text-[11px] text-muted-foreground"
                    title="该 IP 已在防火墙黑名单中"
                  >
                    已拉黑
                  </span>
                  <button
                    v-else
                    type="button"
                    class="cursor-pointer rounded border border-destructive/40 px-1.5 py-0.5 text-[11px] text-destructive hover:bg-destructive/10"
                    title="加入防火墙黑名单"
                    :disabled="actionBusy"
                    @click="requestIpConfirm('ban', item.ip)"
                  >
                    拉黑
                  </button>
                </div>
              </td>
            </tr>
            <tr v-if="filteredHistory.length === 0">
              <td colspan="8" :class="TABLE.page.emptyCell">暂无匹配的登录历史记录</td>
            </tr>
          </tbody>
        </table>
      </div>
    </div>

    <IpRemarkModal
      :ip="remarkTargetIp"
      :current-remark="remarkTargetIp ? remarkOf(remarkTargetIp) : ''"
      :current-location="remarkTargetIp ? locationOf(remarkTargetIp) : ''"
      @close="remarkTargetIp = null"
      @save="saveRemark"
    />

    <!-- 防火墙关闭端口二次确认弹框 -->
    <Teleport to="body">
      <div
        v-if="pendingClosePort"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-[1px]"
        @click.self="pendingClosePort = null"
      >
        <div class="w-full max-w-md rounded-lg border border-border bg-card p-4 shadow-2xl">
          <div class="mb-2 flex items-center gap-2 text-sm font-semibold text-destructive">
            <ShieldAlert :size="16" />
            <span>确认关闭防火墙放行端口</span>
          </div>
          <p class="mb-2 text-xs leading-relaxed text-foreground">
            确定要关闭远程主机防火墙的放行端口
            <code class="mx-1 rounded bg-destructive/15 px-1.5 py-0.5 font-mono font-semibold text-destructive">
              {{ pendingClosePort.port }}/{{ pendingClosePort.proto }}
            </code>
            吗？
          </p>
          <p class="mb-4 rounded border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-amber-500">
            注意：请勿误关当前 SSH 登录端口（如 22/tcp）或线上核心业务端口，否则可能导致连接中断。
          </p>
          <div class="flex justify-end gap-2">
            <button
              type="button"
              class="rounded-md border border-border bg-background px-3 py-1.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
              @click="pendingClosePort = null"
            >
              取消
            </button>
            <button
              type="button"
              class="rounded-md bg-destructive px-3 py-1.5 text-xs font-medium text-destructive-foreground hover:bg-destructive/90"
              @click="confirmCloseFirewallPort"
            >
              确认关闭端口
            </button>
          </div>
        </div>
      </div>
    </Teleport>
    <!-- IP 拉黑 / 批量拉黑 / 解封二次确认弹框 -->
    <Teleport to="body">
      <div
        v-if="pendingIpConfirm"
        class="fixed inset-0 z-50 flex items-center justify-center bg-black/55 p-4 backdrop-blur-[1px]"
        @click.self="pendingIpConfirm = null"
      >
        <div class="w-full max-w-md rounded-lg border border-border bg-card p-4 shadow-2xl">
          <div
            class="mb-2 flex items-center gap-2 text-sm font-semibold"
            :class="pendingIpConfirm.kind === 'unban' ? 'text-amber-500' : 'text-destructive'"
          >
            <Ban :size="15" />
            <span>
              {{
                pendingIpConfirm.kind === "ban"
                  ? "确认拉黑该 IP"
                  : pendingIpConfirm.kind === "batchBan"
                    ? "确认批量拉黑 IP"
                    : "确认解封该 IP"
              }}
            </span>
          </div>
          <p v-if="pendingIpConfirm.kind === 'ban'" class="mb-2 text-xs leading-relaxed text-foreground">
            确定将 IP
            <code class="mx-1 rounded bg-muted px-1.5 py-0.5 font-mono font-semibold">{{ pendingIpConfirm.ip }}</code>
            （{{ locationOf(pendingIpConfirm.ip) }}）加入防火墙黑名单吗？
          </p>
          <p v-else-if="pendingIpConfirm.kind === 'unban'" class="mb-4 text-xs leading-relaxed text-foreground">
            确定从防火墙黑名单中解封 IP
            <code class="mx-1 rounded bg-muted px-1.5 py-0.5 font-mono font-semibold">{{ pendingIpConfirm.ip }}</code>
            （{{ locationOf(pendingIpConfirm.ip) }}）吗？
          </p>
          <p v-else class="mb-2 text-xs leading-relaxed text-foreground">
            确定批量将已勾选的
            <strong class="mx-1 text-destructive">{{ pendingIpConfirm.ips.length }}</strong>
            个 IP 加入防火墙黑名单吗？
          </p>
          <p
            v-if="pendingIpConfirm.kind !== 'unban'"
            class="mb-4 rounded border border-amber-500/30 bg-amber-500/10 px-2.5 py-1.5 text-[11px] text-amber-500"
          >
            注意：请确认不要误封自己当前用于 SSH 登录的出口 IP。
          </p>
          <div class="flex justify-end gap-2">
            <button
              type="button"
              class="cursor-pointer rounded-md border border-border bg-background px-3 py-1.5 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
              @click="pendingIpConfirm = null"
            >
              取消
            </button>
            <button
              type="button"
              class="cursor-pointer rounded-md px-3 py-1.5 text-xs font-medium"
              :class="
                pendingIpConfirm.kind === 'unban'
                  ? 'bg-primary text-primary-foreground hover:bg-primary/90'
                  : 'bg-destructive text-destructive-foreground hover:bg-destructive/90'
              "
              @click="executePendingIpConfirm"
            >
              {{
                pendingIpConfirm.kind === "ban"
                  ? "确认拉黑"
                  : pendingIpConfirm.kind === "batchBan"
                    ? "确认批量拉黑"
                    : "确认解封"
              }}
            </button>
          </div>
        </div>
      </div>
    </Teleport>
  </div>
</template>
