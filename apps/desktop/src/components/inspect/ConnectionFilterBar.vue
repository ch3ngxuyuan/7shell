<script setup lang="ts">
/**
 * 对应进程连接列表的搜索过滤条独立组件。
 *
 * 支持按对端 IP、对端端口、状态过滤，以及勾选“排除 127.0.0.1”，
 * 独立于上游 `NetworkReport.vue` 维护。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { Search, X } from "@lucide/vue";
import { computed } from "vue";
import { useI18n } from "vue-i18n";

import Select, { type SelectOption } from "@/components/ui/Select.vue";
import { createConnectionFilter, hasConnectionFilter, type ConnectionFilter } from "@/lib/monitor/inspectFilters";

const props = defineProps<{
  /** 当前连接过滤条件 */
  modelValue: ConnectionFilter;
  /** 可选状态列表（由当前选中监听端口的连接动态收集） */
  states: readonly string[];
  /** 过滤前总连接数 */
  total: number;
  /** 过滤后匹配连接数 */
  matched: number;
}>();

const emit = defineEmits<{
  /** 过滤条件变更事件 */
  "update:modelValue": [value: ConnectionFilter];
}>();

const { locale } = useI18n();

/** 根据当前语言环境提供轻量中英文文案。 */
const labels = computed(() =>
  String(locale.value).toLowerCase().startsWith("zh")
    ? {
        ip: "IP",
        location: "归属地",
        port: "端口",
        state: "全部状态",
        stateAria: "状态过滤",
        excludeLocalhost: "排除 127.0.0.1",
        dedupeIp: "过滤重复 IP",
        clear: "清空",
      }
    : {
        ip: "IP",
        location: "Location",
        port: "Port",
        state: "All states",
        stateAria: "State filter",
        excludeLocalhost: "Exclude 127.0.0.1",
        dedupeIp: "Unique IP",
        clear: "Clear",
      },
);

/** 确保已选状态即使在某次刷新中暂时消失也仍保留在下拉选项里。 */
const stateOptions = computed(() => {
  const current = props.modelValue.state;
  if (current && !props.states.includes(current)) {
    return [current, ...props.states];
  }
  return props.states;
});

/** 是否有任一连接过滤条件处于激活状态。 */
const active = computed(() => hasConnectionFilter(props.modelValue));

/**
 * 更新单个过滤字段并向上派发新对象。
 * @author Silence
 * @created 2026-12-07
 */
function updateField<K extends keyof ConnectionFilter>(key: K, value: ConnectionFilter[K]): void {
  emit("update:modelValue", { ...props.modelValue, [key]: value });
}

/**
 * 一键重置全部过滤条件。
 * @author Silence
 * @created 2026-12-07
 */
function clearAll(): void {
  emit("update:modelValue", createConnectionFilter());
}
</script>

<template>
  <div class="flex shrink-0 flex-wrap items-center gap-1.5 pb-1.5">
    <div class="relative flex w-44 items-center">
      <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
      <input
        type="search"
        spellcheck="false"
        :value="modelValue.ip"
        :placeholder="labels.ip"
        :aria-label="labels.ip"
        class="w-full rounded-md border border-border bg-background py-1 pr-2 pl-7 font-mono text-xs focus:outline-none"
        @input="updateField('ip', ($event.target as HTMLInputElement).value)"
      />
    </div>

    <div class="relative flex min-w-40 flex-1 items-center">
      <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
      <input
        type="search"
        spellcheck="false"
        :value="modelValue.location"
        :placeholder="labels.location"
        :aria-label="labels.location"
        class="w-full rounded-md border border-border bg-background py-1 pr-2 pl-7 text-xs focus:outline-none"
        @input="updateField('location', ($event.target as HTMLInputElement).value)"
      />
    </div>

    <div class="relative flex w-28 items-center">
      <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
      <input
        type="search"
        spellcheck="false"
        :value="modelValue.port"
        :placeholder="labels.port"
        :aria-label="labels.port"
        class="w-full rounded-md border border-border bg-background py-1 pr-2 pl-7 font-mono text-xs focus:outline-none"
        @input="updateField('port', ($event.target as HTMLInputElement).value)"
      />
    </div>

    <Select
      :model-value="modelValue.state"
      :options="[
        { value: '', label: labels.state },
        ...stateOptions.map((s): SelectOption => ({ value: s, label: s })),
      ]"
      size="compact"
      :aria-label="labels.stateAria"
      trigger-class="h-[26px] min-w-24 font-mono text-xs"
      @update:model-value="updateField('state', $event)"
    />

    <label
      class="flex shrink-0 cursor-pointer items-center gap-1.5 rounded-md border border-border px-2 py-1 text-xs text-muted-foreground select-none hover:bg-accent/50 hover:text-foreground"
    >
      <input
        type="checkbox"
        :checked="modelValue.excludeLocalhost"
        class="size-3.5 accent-primary"
        @change="updateField('excludeLocalhost', ($event.target as HTMLInputElement).checked)"
      />
      <span>{{ labels.excludeLocalhost }}</span>
    </label>

    <label
      class="flex shrink-0 cursor-pointer items-center gap-1.5 rounded-md border border-border px-2 py-1 text-xs text-muted-foreground select-none hover:bg-accent/50 hover:text-foreground"
    >
      <input
        type="checkbox"
        :checked="Boolean(modelValue.dedupeIp)"
        class="size-3.5 accent-primary"
        @change="updateField('dedupeIp', ($event.target as HTMLInputElement).checked)"
      />
      <span>{{ labels.dedupeIp }}</span>
    </label>

    <span v-if="active" class="font-mono text-[11px] text-muted-foreground">{{ matched }} / {{ total }}</span>

    <button
      v-if="active"
      type="button"
      class="flex shrink-0 items-center gap-1 rounded-md border border-border px-2 py-1 text-[11px] text-muted-foreground transition-colors hover:bg-accent hover:text-foreground"
      @click="clearAll"
    >
      <X :size="11" />
      {{ labels.clear }}
    </button>
  </div>
</template>
