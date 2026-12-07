<script setup lang="ts">
/**
 * A row of bars, one per sample, for a value that has no meaning on its own.
 *
 * The bars share one scale, and the scale is the largest value across every series rather than
 * within each: two series drawn against their own maxima would cross each other the moment the
 * quieter one moved, which is a picture of nothing. What the reader gets instead is what the
 * numbers are — a busy series is visibly taller than a quiet one.
 *
 * Bars rather than a line, because a line implies the values between the samples were measured and
 * they were not: the monitor samples on a timer, and a bar says "this is what the interval was".
 *
 * Nothing is drawn for an empty history, and nothing pretends to be a chart of zeroes: the row
 * keeps its height so the panel does not jump when the first sample arrives.
 */
import { computed } from "vue";

export interface SparkSeries {
  readonly values: readonly number[];
  /** The bar's colour, as a Tailwind class; the panel decides what each series means. */
  readonly class: string;
  /** [custom] 波形图模式下可选的线条/面积颜色（CSS 颜色表达式，默认自动跟随主题色）。 */
  readonly stroke?: string;
}

const props = defineProps<{
  series: readonly SparkSeries[];
  /** What the bars mean, for a reader who cannot see them. */
  label: string;
  /** How tall the row is. The panel's charts are small; a page that is about them draws taller. */
  heightClass?: string;
  /** [custom] 图表模式：bar 条形图（默认）或 wave 波形图。 */
  mode?: "bar" | "wave";
  /** [custom] 带宽临界阈值（与 values 同单位，如 bytes/s），传入后显示虚线临界线。 */
  threshold?: number | null;
  /** [custom] 临界线角标文案（如 `10M`）。 */
  thresholdLabel?: string;
}>();

/** The tallest value on screen. At least one, so an idle host draws a flat row rather than nothing. */
const peak = computed(() => {
  const maxVal = Math.max(1, ...props.series.flatMap((entry) => entry.values));
  if (props.threshold && props.threshold > 0) {
    return Math.max(maxVal, props.threshold * 1.15);
  }
  return maxVal;
});

/** How many bars one row holds: the longest series, with the others padded by the template. */
const samples = computed(() => Math.max(0, ...props.series.map((entry) => entry.values.length)));

/** [custom] 是否存在任意采样点超过设定的带宽临界值。 */
const exceeded = computed(() => {
  if (!props.threshold || props.threshold <= 0) return false;
  return props.series.some((entry) => entry.values.some((v) => v > props.threshold!));
});

/** [custom] 临界线距底部的百分比位置（0 ~ 100）。 */
const thresholdBottomPercent = computed<number | null>(() => {
  if (!props.threshold || props.threshold <= 0) return null;
  const pct = (props.threshold / peak.value) * 100;
  return Math.min(Math.max(pct, 4), 96);
});

const WAVE_W = 200;
const WAVE_H = 48;

/**
 * [custom] 计算指定序列在波形图 SVG 中的折线与面积路径点。
 * @author Silence
 * @created 2026-12-07
 */
function waveGeometry(values: readonly number[]): { line: string; area: string } {
  const count = Math.max(samples.value, values.length);
  if (count === 0) return { line: "", area: "" };
  const pts: string[] = [];
  for (let i = 0; i < count; i += 1) {
    const val = values[i] ?? 0;
    const x = count === 1 ? WAVE_W : (i / (count - 1)) * WAVE_W;
    const ratio = Math.min(Math.max(val / peak.value, 0), 1);
    const y = WAVE_H - ratio * (WAVE_H - 2) - 1;
    pts.push(`${x.toFixed(1)},${y.toFixed(1)}`);
  }
  const line = pts.join(" ");
  const area = `0,${WAVE_H} ${line} ${WAVE_W},${WAVE_H}`;
  return { line, area };
}

/** [custom] 波形图临界线在 SVG 坐标系中的 Y 位置。 */
const thresholdWaveY = computed<number | null>(() => {
  if (thresholdBottomPercent.value === null) return null;
  return WAVE_H - (thresholdBottomPercent.value / 100) * WAVE_H;
});

function height(value: number | undefined): string {
  const num = value ?? 0;
  if (num <= 0) return "0%";
  const share = num / peak.value;
  // 非零流量在存在高带宽临界线时保留至少 4% 可见高度，避免贴底看不见
  const pct = Math.round(Math.min(Math.max(share, 0), 1) * 100);
  return `${Math.max(pct, 4)}%`;
}
</script>

<template>
  <div
    class="relative overflow-hidden rounded-sm"
    :class="[props.heightClass ?? 'h-12', thresholdBottomPercent !== null ? 'bg-muted/25' : '']"
    role="img"
    :aria-label="props.label"
  >
    <!-- [custom] 波形图模式 -->
    <svg
      v-if="props.mode === 'wave'"
      class="h-full w-full overflow-visible"
      :viewBox="`0 0 ${WAVE_W} ${WAVE_H}`"
      preserveAspectRatio="none"
    >
      <template v-for="(entry, seriesIndex) in props.series" :key="seriesIndex">
        <polygon
          v-if="waveGeometry(entry.values).area"
          :points="waveGeometry(entry.values).area"
          :fill="entry.stroke ?? (seriesIndex === 0 ? 'var(--primary)' : 'var(--muted-foreground)')"
          :fill-opacity="seriesIndex === 0 ? 0.22 : 0.14"
        />
        <polyline
          v-if="waveGeometry(entry.values).line"
          :points="waveGeometry(entry.values).line"
          fill="none"
          :stroke="entry.stroke ?? (seriesIndex === 0 ? 'var(--primary)' : 'var(--muted-foreground)')"
          stroke-width="1.5"
          vector-effect="non-scaling-stroke"
        />
      </template>
      <line
        v-if="thresholdWaveY !== null"
        x1="0"
        :y1="thresholdWaveY"
        :x2="WAVE_W"
        :y2="thresholdWaveY"
        :stroke="exceeded ? 'var(--destructive)' : '#f59e0b'"
        stroke-width="1.2"
        stroke-dasharray="4 3"
        vector-effect="non-scaling-stroke"
      />
    </svg>

    <!-- 默认条形图模式 -->
    <div v-else class="flex h-full items-end gap-px">
      <div v-for="index in samples" :key="index" class="flex h-full min-w-0 flex-1 items-end gap-px">
        <span
          v-for="(entry, seriesIndex) in props.series"
          :key="seriesIndex"
          class="min-w-0 flex-1 rounded-t-[1px]"
          :class="entry.class"
          :style="{ height: height(entry.values[index - 1]) }"
        />
      </div>
      <div
        v-if="thresholdBottomPercent !== null"
        class="pointer-events-none absolute inset-x-0 border-t-2 border-dashed"
        :class="exceeded ? 'border-destructive' : 'border-amber-500'"
        :style="{ bottom: `${thresholdBottomPercent}%` }"
      />
    </div>

    <!-- [custom] 临界线数值标签 -->
    <span
      v-if="thresholdBottomPercent !== null && props.thresholdLabel"
      class="pointer-events-none absolute right-0.5 rounded px-1 font-mono text-[9px] font-medium leading-tight"
      :class="exceeded ? 'bg-destructive/20 text-destructive' : 'bg-amber-500/20 text-amber-500'"
      :style="{ top: '1px' }"
    >
      阈值 {{ props.thresholdLabel }}
    </span>
  </div>
</template>
