<script setup lang="ts">
import { computed } from "vue";
import EChart from "./EChart.vue";
import type { ChartSeriesItem } from "./chartUtils";
import { formatTokens } from "./chartUtils";
import { useChartTheme } from "../../composables/useChartTheme";

const props = withDefaults(
  defineProps<{
    items: ChartSeriesItem[];
    emptyText?: string;
    maxItems?: number;
  }>(),
  { emptyText: "暂无数据", maxItems: 8 },
);

const { series } = useChartTheme();

const sorted = computed(() =>
  [...props.items]
    .sort((a, b) => b.total_tokens - a.total_tokens)
    .slice(0, props.maxItems),
);

const hasCache = computed(() =>
  sorted.value.some(
    (i) => (i.cache_read_tokens ?? 0) > 0 || (i.cache_write_tokens ?? 0) > 0,
  ),
);

const option = computed(() => {
  if (!sorted.value.length) return {};
  const labels = sorted.value.map((i) => i.label);
  const { input, cache, output } = series.value;
  return {
    color: [input, cache, output],
    grid: { top: 12, right: 60, bottom: hasCache.value ? 28 : 4, left: 100 },
    tooltip: {
      trigger: "axis",
      axisPointer: { type: "shadow" },
      formatter(params: any[]) {
        const lines = params
          .filter((p: any) => p.value > 0 || p.seriesName !== "Cache")
          .map(
            (p: any) => `${p.marker} ${p.seriesName}: ${formatTokens(p.value)}`,
          );
        return `${params[0]?.name ?? ""}<br/>${lines.join("<br/>")}`;
      },
    },
    legend: {
      show: true,
      bottom: 0,
      itemWidth: 8,
      itemHeight: 8,
      textStyle: { fontSize: 12 },
      data: hasCache.value ? ["Input", "Cache", "Output"] : ["Input", "Output"],
    },
    xAxis: { type: "value", show: false },
    yAxis: {
      type: "category",
      data: labels,
      inverse: true,
      axisLabel: {
        width: 90,
        overflow: "truncate",
        fontSize: 12,
      },
    },
    series: [
      {
        name: "Input",
        type: "bar",
        stack: "tokens",
        barWidth: 14,
        itemStyle: { color: input },
        data: sorted.value.map((i) => i.input_tokens),
      },
      {
        name: "Cache",
        type: "bar",
        stack: "tokens",
        barWidth: 14,
        data: sorted.value.map(
          (i) => (i.cache_read_tokens ?? 0) + (i.cache_write_tokens ?? 0),
        ),
        itemStyle: { color: cache, opacity: hasCache.value ? 1 : 0 },
        emphasis: { itemStyle: { opacity: hasCache.value ? 1 : 0 } },
      },
      {
        name: "Output",
        type: "bar",
        stack: "tokens",
        barWidth: 14,
        itemStyle: { color: output, borderRadius: [0, 3, 3, 0] },
        data: sorted.value.map((i) => i.output_tokens),
        label: {
          show: true,
          position: "right",
          fontSize: 11,
          formatter(params: any) {
            const item = sorted.value[params.dataIndex];
            return item ? formatTokens(item.total_tokens) : "";
          },
        },
      },
    ],
  };
});
</script>

<template>
  <div v-if="!sorted.length" class="chart-empty">{{ emptyText }}</div>
  <EChart v-else :option="option" :height="Math.max(120, sorted.length * 28 + (hasCache ? 16 : 0))" />
</template>

<style scoped>
.chart-empty {
  color: var(--text-dim);
  font-size: 13px;
  padding: 24px 0;
  text-align: center;
}
</style>
