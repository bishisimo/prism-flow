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

function transferred(item: ChartSeriesItem) {
  return item.input_tokens + (item.cache_write_tokens ?? 0) + item.output_tokens;
}

const sorted = computed(() =>
  [...props.items]
    .sort((a, b) => transferred(b) - transferred(a))
    .slice(0, props.maxItems),
);

const hasCacheWrite = computed(() =>
  sorted.value.some((i) => (i.cache_write_tokens ?? 0) > 0),
);

const option = computed(() => {
  if (!sorted.value.length) return {};
  const labels = sorted.value.map((i) => i.label);
  const { input, cache, output } = series.value;
  return {
    color: [input, cache, output],
    grid: { top: 12, right: 60, bottom: hasCacheWrite.value ? 28 : 4, left: 100 },
    tooltip: {
      trigger: "axis",
      axisPointer: { type: "shadow" },
      formatter(params: any[]) {
        const item = sorted.value.find((row) => row.label === params[0]?.name);
        const lines = params
          .filter((p: any) => p.value > 0 || p.seriesName !== "缓存写")
          .map(
            (p: any) => `${p.marker} ${p.seriesName}: ${formatTokens(p.value)}`,
          );
        const cacheRead = item?.cache_read_tokens ?? 0;
        if (cacheRead > 0) {
          lines.push(`缓存读: ${formatTokens(cacheRead)}（命中后不再上传）`);
        }
        return `${params[0]?.name ?? ""}<br/>${lines.join("<br/>")}`;
      },
    },
    legend: {
      show: true,
      bottom: 0,
      itemWidth: 8,
      itemHeight: 8,
      textStyle: { fontSize: 12 },
      data: hasCacheWrite.value ? ["输入", "缓存写", "输出"] : ["输入", "输出"],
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
        name: "输入",
        type: "bar",
        stack: "tokens",
        barWidth: 14,
        itemStyle: { color: input },
        data: sorted.value.map((i) => i.input_tokens),
      },
      {
        name: "缓存写",
        type: "bar",
        stack: "tokens",
        barWidth: 14,
        data: sorted.value.map((i) => i.cache_write_tokens ?? 0),
        itemStyle: { color: cache, opacity: hasCacheWrite.value ? 1 : 0 },
        emphasis: { itemStyle: { opacity: hasCacheWrite.value ? 1 : 0 } },
      },
      {
        name: "输出",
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
            if (!item) return "";
            return formatTokens(item.input_tokens + (item.cache_write_tokens ?? 0) + item.output_tokens);
          },
        },
      },
    ],
  };
});
</script>

<template>
  <div v-if="!sorted.length" class="chart-empty">{{ emptyText }}</div>
  <EChart v-else :option="option" :height="Math.max(120, sorted.length * 28 + (hasCacheWrite ? 16 : 0))" />
</template>

<style scoped>
.chart-empty {
  color: var(--text-dim);
  font-size: 13px;
  padding: 24px 0;
  text-align: center;
}
</style>
