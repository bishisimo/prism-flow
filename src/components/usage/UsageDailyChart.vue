<script setup lang="ts">
import { computed } from "vue";
import EChart from "./EChart.vue";
import { useChartTheme } from "../../composables/useChartTheme";
import type { DailyUsage } from "../../types";

const props = withDefaults(
  defineProps<{
    items: DailyUsage[];
    emptyText?: string;
  }>(),
  { emptyText: "暂无数据" },
);

const { series } = useChartTheme();
const rows = computed(() => [...props.items].reverse());

const option = computed(() => {
  if (!rows.value.length) return {};
  const { input, output } = series.value;
  return {
    color: [input, output],
    grid: { top: 28, right: 16, bottom: 24, left: 48 },
    tooltip: { trigger: "axis" },
    legend: {
      show: true,
      top: 0,
      itemWidth: 8,
      itemHeight: 8,
      textStyle: { fontSize: 12 },
    },
    xAxis: {
      type: "category",
      data: rows.value.map((r) => r.date),
      axisLabel: {
        rotate: 30,
        formatter(val: string) {
          const idx = val.indexOf(" ");
          if (idx === -1) {
            const parts = val.split("-");
            return parts.length === 3 ? `${parts[1]}/${parts[2]}` : val;
          }
          return val.slice(idx + 1);
        },
      },
    },
    yAxis: {
      type: "value",
      axisLabel: { formatter: (v: number) => `${(v / 1000).toFixed(0)}K` },
    },
    series: [
      {
        name: "Input",
        type: "bar",
        stack: "tokens",
        itemStyle: { color: input },
        data: rows.value.map((r) => r.input_tokens),
      },
      {
        name: "Output",
        type: "bar",
        stack: "tokens",
        itemStyle: { color: output, borderRadius: [3, 3, 0, 0] },
        data: rows.value.map((r) => r.output_tokens),
      },
    ],
  };
});
</script>

<template>
  <div v-if="!rows.length" class="chart-empty">{{ emptyText }}</div>
  <EChart v-else :option="option" />
</template>

<style scoped>
.chart-empty {
  color: var(--text-dim);
  font-size: 13px;
  padding: 24px 0;
  text-align: center;
}
</style>
