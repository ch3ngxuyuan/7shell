<script setup lang="ts">
/**
 * 网络监听列表搜索过滤条独立组件。
 *
 * 支持按名称（进程名）、监听端口、协议三个维度组合过滤，
 * 独立于上游 `NetworkReport.vue` 维护。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { Search, X } from "@lucide/vue";
import { computed } from "vue";
import { useI18n } from "vue-i18n";

import Select, { type SelectOption } from "@/components/ui/Select.vue";
import { createListenerFilter, hasListenerFilter, type ListenerFilter } from "@/lib/monitor/inspectFilters";

const props = defineProps<{
  /** 当前监听过滤条件 */
  modelValue: ListenerFilter;
  /** 可选协议列表（由当前监听套接字动态收集） */
  protocols: readonly string[];
  /** 过滤前总监听数 */
  total: number;
  /** 过滤后匹配监听数 */
  matched: number;
}>();

const emit = defineEmits<{
  /** 过滤条件变更事件 */
  "update:modelValue": [value: ListenerFilter];
}>();

const { locale } = useI18n();

/** 根据当前语言环境提供轻量中英文文案。 */
const labels = computed(() =>
  String(locale.value).toLowerCase().startsWith("zh")
    ? {
        name: "名称",
        port: "端口",
        protocol: "全部协议",
        protocolAria: "协议过滤",
        clear: "清空",
      }
    : {
        name: "Name",
        port: "Port",
        protocol: "All protocols",
        protocolAria: "Protocol filter",
        clear: "Clear",
      },
);

/** 确保已选协议即使在某次刷新中暂时消失也仍保留在下拉选项里。 */
const protocolOptions = computed(() => {
  const current = props.modelValue.protocol;
  if (current && !props.protocols.includes(current)) {
    return [current, ...props.protocols];
  }
  return props.protocols;
});

/** 是否有任一监听过滤条件处于激活状态。 */
const active = computed(() => hasListenerFilter(props.modelValue));

/**
 * 更新单个过滤字段并向上派发新对象。
 * @author Silence
 * @created 2026-12-07
 */
function updateField<K extends keyof ListenerFilter>(key: K, value: ListenerFilter[K]): void {
  emit("update:modelValue", { ...props.modelValue, [key]: value });
}

/**
 * 一键重置全部过滤条件。
 * @author Silence
 * @created 2026-12-07
 */
function clearAll(): void {
  emit("update:modelValue", createListenerFilter());
}
</script>

<template>
  <div class="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-border pb-2">
    <div class="relative flex min-w-40 flex-1 items-center">
      <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
      <input
        type="search"
        spellcheck="false"
        :value="modelValue.name"
        :placeholder="labels.name"
        :aria-label="labels.name"
        class="w-full rounded-md border border-border bg-background py-1 pr-2 pl-7 text-xs focus:outline-none"
        @input="updateField('name', ($event.target as HTMLInputElement).value)"
      />
    </div>

    <div class="relative flex w-32 items-center">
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
      :model-value="modelValue.protocol"
      :options="[
        { value: '', label: labels.protocol },
        ...protocolOptions.map((p): SelectOption => ({ value: p, label: p })),
      ]"
      size="compact"
      :aria-label="labels.protocolAria"
      trigger-class="h-[26px] min-w-24 font-mono text-xs"
      @update:model-value="updateField('protocol', $event)"
    />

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
