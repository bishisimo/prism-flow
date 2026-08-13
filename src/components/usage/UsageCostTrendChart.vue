<script setup lang="ts">
import { computed } from "vue";
import EChart from "./EChart.vue";
import { formatCost, formatTokens } from "./chartUtils";
import { useChartTheme } from "../../composables/useChartTheme";
import type { DailyUsage } from "../../types";

const props = withDefaults(
  defineProps<{
    items: DailyUsage[];
    emptyText?: string;
  }>(),
  { emptyText: "暂无数据" },
);

const { dualLinePair } = useChartTheme();
const rows = computed(() => [...props.items].reverse());

function formatAxisDate(val: string) {
  const idx = val.indexOf(" ");
  if (idx === -1) {
    const parts = val.split("-");
    return parts.length === 3 ? `${parts[1]}/${parts[2]}` : val;
  }
  return val.slice(idx + 1);
}

const option = computed(() => {
  if (!rows.value.length) return {};
  const dates = rows.value.map((r) => r.date);
  const usage = dualLinePair.value.cool;
  const cost = dualLinePair.value.warm;
  return {
    color: [usage, cost],
    legend: {
      show: true,
      top: 0,
      itemWidth: 8,
      itemHeight: 8,
      textStyle: { fontSize: 12 },
    },
    grid: { top: 32, right: 56, bottom: 28, left: 56 },
    tooltip: {
      trigger: "axis",
      formatter(params: any[]) {
        const date = params[0]?.axisValue ?? "";
        const lines = params.map((p: any) => {
          const val =
            p.seriesName === "费用"
              ? formatCost(Number(p.value ?? 0))
              : formatTokens(Number(p.value ?? 0));
          return `${p.marker} ${p.seriesName}: ${val}`;
        });
        return `${date}<br/>${lines.join("<br/>")}`;
      },
    },
    xAxis: {
      type: "category",
      data: dates,
      boundaryGap: false,
      axisLabel: { formatter: formatAxisDate },
    },
    yAxis: [
      {
        type: "value",
        name: "Token",
        nameTextStyle: { color: usage, fontSize: 10 },
        axisLabel: {
          color: usage,
          formatter: (v: number) => formatTokens(v),
        },
        splitLine: { lineStyle: { type: "dashed" } },
      },
      {
        type: "value",
        name: "费用",
        nameTextStyle: { color: cost, fontSize: 10 },
        axisLabel: {
          color: cost,
          formatter: (v: number) => formatCost(v),
        },
        splitLine: { show: false },
      },
    ],
    series: [
      {
        name: "总用量",
        type: "line",
        yAxisIndex: 0,
        smooth: true,
        symbol: "circle",
        symbolSize: 6,
        itemStyle: { color: usage },
        lineStyle: { width: 2.5, color: usage },
        areaStyle: { color: usage, opacity: 0.1 },
        data: rows.value.map((r) => r.total_tokens),
      },
      {
        name: "费用",
        type: "line",
        yAxisIndex: 1,
        smooth: true,
        symbol: "diamond",
        symbolSize: 7,
        itemStyle: { color: cost },
        lineStyle: { width: 2.5, color: cost },
        areaStyle: { color: cost, opacity: 0.08 },
        data: rows.value.map((r) => r.estimated_cost_usd),
      },
    ],
  };
});
</script>

<template>
  <div v-if="!rows.length" class="chart-empty">{{ emptyText }}</div>
  <EChart v-else :option="option" :height="220" />
</template>

<style scoped>
.chart-empty {
  color: var(--text-dim);
  font-size: 13px;
  padding: 24px 0;
  text-align: center;
}
</style>
