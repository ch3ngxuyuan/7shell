<script setup lang="ts">
/**
 * 进程列表搜索过滤条独立组件。
 *
 * 支持按用户名、进程名称、命令行三个维度实时组合过滤，
 * 通过 v-model 与外层表格解耦，便于后续同步上游代码时避免冲突。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { Search, X } from "@lucide/vue";
import { computed } from "vue";
import { useI18n } from "vue-i18n";

import { createProcessFilter, hasProcessFilter, type ProcessFilter } from "@/lib/monitor/inspectFilters";

const props = defineProps<{
  /** 当前过滤条件 */
  modelValue: ProcessFilter;
  /** 过滤前总进程数 */
  total: number;
  /** 过滤后匹配进程数 */
  matched: number;
}>();

const emit = defineEmits<{
  /** 过滤条件变更事件 */
  "update:modelValue": [value: ProcessFilter];
}>();

const { locale } = useI18n();

/** 根据当前语言环境提供轻量中英文文案，不改动上游公共 i18n JSON 文件。 */
const labels = computed(() =>
  String(locale.value).toLowerCase().startsWith("zh")
    ? {
        user: "用户名",
        name: "进程名称",
        command: "命令行",
        clear: "清空",
      }
    : {
        user: "User",
        name: "Process name",
        command: "Command",
        clear: "Clear",
      },
);

/** 是否有任一过滤条件处于激活状态。 */
const active = computed(() => hasProcessFilter(props.modelValue));

/**
 * 更新单个过滤字段并向上派发新对象，保持单向数据流。
 * @author Silence
 * @created 2026-12-07
 */
function updateField<K extends keyof ProcessFilter>(key: K, value: ProcessFilter[K]): void {
  emit("update:modelValue", { ...props.modelValue, [key]: value });
}

/**
 * 一键重置全部过滤条件。
 * @author Silence
 * @created 2026-12-07
 */
function clearAll(): void {
  emit("update:modelValue", createProcessFilter());
}
</script>

<template>
  <div class="flex shrink-0 flex-wrap items-center gap-1.5 border-b border-border pb-2">
    <div class="relative flex w-36 items-center">
      <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
      <input
        type="search"
        spellcheck="false"
        :value="modelValue.user"
        :placeholder="labels.user"
        :aria-label="labels.user"
        class="w-full rounded-md border border-border bg-background py-1 pr-2 pl-7 text-xs focus:outline-none"
        @input="updateField('user', ($event.target as HTMLInputElement).value)"
      />
    </div>

    <div class="relative flex w-44 items-center">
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

    <div class="relative flex min-w-52 flex-1 items-center">
      <Search :size="12" class="pointer-events-none absolute left-2 text-muted-foreground" />
      <input
        type="search"
        spellcheck="false"
        :value="modelValue.command"
        :placeholder="labels.command"
        :aria-label="labels.command"
        class="w-full rounded-md border border-border bg-background py-1 pr-2 pl-7 text-xs focus:outline-none"
        @input="updateField('command', ($event.target as HTMLInputElement).value)"
      />
    </div>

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
