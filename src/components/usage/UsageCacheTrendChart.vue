<script setup lang="ts">
import { computed } from "vue";
import EChart from "./EChart.vue";
import { formatTokens } from "./chartUtils";
import { useChartTheme } from "../../composables/useChartTheme";
import type { DailyCacheTrend } from "../../types";

const props = withDefaults(
  defineProps<{
    items: DailyCacheTrend[];
    emptyText?: string;
  }>(),
  { emptyText: "暂无数据" },
);

const { series } = useChartTheme();
const rows = computed(() => [...props.items]);

const option = computed(() => {
  if (!rows.value.length) return {};
  const dates = rows.value.map((r) => r.date);
  const color = series.value.cacheHit;
  return {
    color: [color],
    grid: { top: 24, right: 16, bottom: 24, left: 48 },
    tooltip: {
      trigger: "axis",
      formatter(params: any[]) {
        const p = params[0];
        if (!p) return "";
        const idx = rows.value.findIndex((r) => r.date === p.axisValue);
        if (idx === -1) return `${p.axisValue}<br/>${p.marker} 命中率: ${p.value}%`;
        const day = rows.value[idx];
        return [
          `<b>${day.date}</b>`,
          `${params[0].marker} 命中率: ${day.hit_rate.toFixed(1)}%`,
          `缓存读: ${formatTokens(day.cache_read_tokens)}`,
          `缓存写: ${formatTokens(day.cache_write_tokens)}`,
        ].join("<br/>");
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
    yAxis: {
      type: "value",
      name: "命中率 (%)",
      nameTextStyle: { color, fontSize: 10 },
      axisLabel: {
        color,
        formatter: (v: number) => `${v.toFixed(0)}%`,
      },
      splitLine: { lineStyle: { type: "dashed" } },
    },
    series: [
      {
        name: "缓存命中率",
        type: "line",
        smooth: true,
        symbol: "circle",
        symbolSize: 6,
        itemStyle: { color },
        lineStyle: { width: 2.5, color },
        areaStyle: { color, opacity: 0.1 },
        data: rows.value.map((r) => r.hit_rate),
        markLine: {
          silent: true,
          data: [{ yAxis: 30, label: { formatter: "基线 30%", color: series.value.danger } }],
          lineStyle: { type: "dashed", color: series.value.danger, opacity: 0.55 },
        },
      },
    ],
  };
});
</script>

<template>
  <div v-if="!rows.length" class="chart-empty">{{ emptyText }}</div>
  <EChart v-else :option="option" :height="160" />
</template>

<style scoped>
.chart-empty {
  color: var(--text-dim);
  font-size: 13px;
  padding: 24px 0;
  text-align: center;
}
</style>
