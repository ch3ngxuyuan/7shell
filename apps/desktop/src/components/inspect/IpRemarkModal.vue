<script setup lang="ts">
/**
 * IP 手动归属地备注编辑弹窗组件。
 *
 * 用于为指定 IP 设置自定义归属地备注（例如“公司出口网关”、“测试机”），
 * 保存后全局优先于本机/内网/离线库显示；留空保存则清除备注并恢复自动识别。
 *
 * @author Silence
 * @created 2026-12-07
 */
import { Trash2, X } from "@lucide/vue";
import { computed, nextTick, ref, watch } from "vue";

import { useIpGeo } from "@/lib/monitor/ipGeo";

const props = defineProps<{
  /** 目标 IP 地址（null 时隐藏弹窗） */
  ip: string | null;
  /** 当前已有备注 */
  currentRemark: string;
  /** 当前展示的归属地参考文本 */
  currentLocation: string;
}>();

const emit = defineEmits<{
  /** 关闭弹窗 */
  close: [];
  /** 提交备注内容（空字符串代表清除备注） */
  save: [ip: string, remark: string];
}>();

const { allRemarks, setRemark } = useIpGeo();
const targetDraft = ref("");
const draft = ref("");
const errorMsg = ref("");
const inputRef = ref<HTMLInputElement | null>(null);

const savedRemarkEntries = computed(() => Object.entries(allRemarks));

watch(
  () => props.ip,
  async (ip) => {
    if (!ip) {
      return;
    }
    targetDraft.value = ip;
    draft.value = props.currentRemark;
    errorMsg.value = "";
    await nextTick();
    inputRef.value?.focus();
    inputRef.value?.select();
  },
);

/**
 * 提交当前单 IP 或 IP 段备注内容。
 * @author Silence
 * @created 2026-12-07
 */
function submit(): void {
  const target = targetDraft.value.trim();
  if (!target) {
    errorMsg.value = "请输入单 IP、IP 范围或 CIDR 网段";
    return;
  }
  errorMsg.value = "";
  emit("save", target, draft.value.trim());
}

/**
 * 清空当前目标的手动备注。
 * @author Silence
 * @created 2026-12-07
 */
function clearRemark(): void {
  const target = targetDraft.value.trim();
  if (!target) {
    return;
  }
  emit("save", target, "");
}

/**
 * 直接删除列表中某条已保存的 IP/网段备注。
 * @author Silence
 * @created 2026-12-07
 */
async function deleteEntry(key: string): Promise<void> {
  await setRemark(key, "");
}
</script>

<template>
  <Teleport to="body">
    <div
      v-if="ip"
      class="fixed inset-0 z-50 flex items-center justify-center bg-black/50 p-4"
      @click.self="emit('close')"
    >
      <div class="w-full max-w-lg rounded-lg border border-border bg-card p-4 shadow-lg">
        <div class="mb-3 flex items-center justify-between">
          <h3 class="text-sm font-medium">备注 IP / 网段（显示在归属地之后）</h3>
          <button
            type="button"
            class="grid size-6 cursor-pointer place-items-center rounded-md text-muted-foreground hover:bg-accent hover:text-foreground"
            @click="emit('close')"
          >
            <X :size="14" />
          </button>
        </div>

        <div class="space-y-2.5 text-xs">
          <div>
            <label class="mb-1 block text-muted-foreground">
              目标 IP 或网段（支持单 IP、区间 <code class="font-mono">180.142.71.196-180.142.71.255</code> 或 CIDR
              <code class="font-mono">180.142.71.1/16</code>）
            </label>
            <input
              v-model="targetDraft"
              type="text"
              spellcheck="false"
              placeholder="例如：180.142.71.196 或 180.142.71.196-180.142.71.255 或 180.142.71.1/16"
              class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 font-mono text-xs focus:outline-none"
            />
          </div>

          <div class="flex items-center justify-between rounded-md bg-muted/40 px-2.5 py-1.5">
            <span class="text-muted-foreground">当前归属地显示</span>
            <span class="truncate">{{ currentLocation }}</span>
          </div>

          <div>
            <label class="mb-1 block text-muted-foreground">备注内容（将追加显示在归属地后面）</label>
            <input
              ref="inputRef"
              v-model="draft"
              type="text"
              placeholder="例如：公司办公出口 / 合作方爬虫 / 阿里云 CDN"
              class="w-full rounded-md border border-border bg-background px-2.5 py-1.5 text-xs focus:outline-none"
              @keydown.enter.prevent="submit"
              @keydown.escape.prevent="emit('close')"
            />
          </div>

          <p v-if="errorMsg" class="text-[11px] text-destructive">{{ errorMsg }}</p>

          <div v-if="savedRemarkEntries.length > 0" class="rounded-md border border-border/70 bg-muted/20 p-2">
            <div class="mb-1 text-[11px] text-muted-foreground">
              已保存的 IP / 网段备注（{{ savedRemarkEntries.length }}）
            </div>
            <div class="max-h-28 space-y-1 overflow-auto">
              <div
                v-for="[key, val] in savedRemarkEntries"
                :key="key"
                class="flex items-center gap-2 rounded px-1.5 py-0.5 hover:bg-accent/50"
              >
                <button
                  type="button"
                  class="min-w-0 flex-1 cursor-pointer truncate text-left font-mono text-[11px]"
                  title="点击填入编辑"
                  @click="
                    targetDraft = key;
                    draft = val;
                  "
                >
                  <span class="text-foreground">{{ key }}</span>
                  <span class="ml-2 font-sans text-primary">[{{ val }}]</span>
                </button>
                <button
                  type="button"
                  class="shrink-0 cursor-pointer text-muted-foreground hover:text-destructive"
                  title="删除该备注"
                  @click="deleteEntry(key)"
                >
                  <Trash2 :size="11" />
                </button>
              </div>
            </div>
          </div>
        </div>

        <div class="mt-4 flex items-center justify-end gap-2">
          <button
            v-if="currentRemark"
            type="button"
            class="cursor-pointer rounded-md border border-border px-2.5 py-1 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
            @click="clearRemark"
          >
            清除备注
          </button>
          <button
            type="button"
            class="cursor-pointer rounded-md border border-border px-2.5 py-1 text-xs text-muted-foreground hover:bg-accent hover:text-foreground"
            @click="emit('close')"
          >
            取消
          </button>
          <button
            type="button"
            class="cursor-pointer rounded-md bg-primary px-3 py-1 text-xs text-primary-foreground hover:bg-primary/90"
            @click="submit"
          >
            保存
          </button>
        </div>
      </div>
    </div>
  </Teleport>
</template>
