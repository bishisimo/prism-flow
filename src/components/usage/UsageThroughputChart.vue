<script setup lang="ts">
import { computed } from "vue";
import EChart from "./EChart.vue";
import { formatTokens } from "./chartUtils";
import type { DailyUsage } from "../../types";

const props = withDefaults(
  defineProps<{
    items: DailyUsage[];
    emptyText?: string;
  }>(),
  { emptyText: "暂无数据" },
);

const rows = computed(() => [...props.items].reverse());

const option = computed(() => {
  if (!rows.value.length) return {};
  const dates = rows.value.map((r) => r.date);
  return {
    legend: {
      top: 0,
      itemWidth: 8,
      itemHeight: 8,
      textStyle: { fontSize: 12 },
    },
    grid: { top: 28, right: 48, bottom: 28, left: 48 },
    tooltip: {
      trigger: "axis",
      formatter(params: any[]) {
        const date = params[0]?.axisValue ?? "";
        const lines = params.map((p: any) => {
          const val =
            p.seriesName === "Token" ? formatTokens(p.value) : p.value;
          return `${p.marker} ${p.seriesName}: ${val}`;
        });
        return `${date}<br/>${lines.join("<br/>")}`;
      },
    },
    xAxis: {
      type: "category",
      data: dates,
      axisLabel: {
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
    yAxis: [
      {
        type: "value",
        name: "请求数",
        nameTextStyle: { color: "var(--cyan)", fontSize: 10 },
        splitLine: { lineStyle: { type: "dashed" } },
      },
      {
        type: "value",
        name: "Token",
        nameTextStyle: { color: "var(--accent)", fontSize: 10 },
        splitLine: { show: false },
        axisLabel: { formatter: (v: number) => formatTokens(v) },
      },
    ],
    series: [
      {
        name: "请求数",
        type: "line",
        yAxisIndex: 0,
        smooth: true,
        symbol: "circle",
        symbolSize: 6,
        lineStyle: { width: 2 },
        areaStyle: { opacity: 0.08 },
        data: rows.value.map((r) => r.request_count),
      },
      {
        name: "Token",
        type: "line",
        yAxisIndex: 1,
        smooth: true,
        symbol: "circle",
        symbolSize: 6,
        lineStyle: { width: 2 },
        areaStyle: { opacity: 0.08 },
        data: rows.value.map((r) => r.total_tokens),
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
