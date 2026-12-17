<script setup lang="ts">
import { computed } from "vue";
import EChart from "./EChart.vue";
import { formatTokens } from "./chartUtils";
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

function inputTokens(row: DailyUsage) {
  return row.input_tokens;
}

function cacheWrite(row: DailyUsage) {
  return row.cache_write_tokens ?? 0;
}

function outputTokens(row: DailyUsage) {
  return row.output_tokens;
}

const option = computed(() => {
  if (!rows.value.length) return {};
  const dates = rows.value.map((r) => r.date);
  const requests = series.value.requests;
  const up = series.value.input;
  const down = series.value.output;
  return {
    color: [requests, up, down],
    legend: {
      show: true,
      top: 0,
      itemWidth: 8,
      itemHeight: 8,
      textStyle: { fontSize: 12 },
    },
    grid: { top: 28, right: 52, bottom: 28, left: 48 },
    tooltip: {
      trigger: "axis",
      formatter(params: any[]) {
        const date = params[0]?.axisValue ?? "";
        const row = rows.value.find((item) => item.date === date);
        const lines = params.map((p: any) => {
          const val = p.seriesName === "请求数" ? p.value : formatTokens(p.value);
          return `${p.marker} ${p.seriesName}: ${val}`;
        });
        if (row && cacheWrite(row) > 0) {
          lines.push(`缓存写: ${formatTokens(cacheWrite(row))}`);
        }
        const cacheRead = row?.cache_read_tokens ?? 0;
        if (cacheRead > 0) {
          lines.push(`缓存读: ${formatTokens(cacheRead)}（命中后不再上传）`);
        }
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
        nameTextStyle: { color: requests, fontSize: 10 },
        axisLabel: { color: requests },
        splitLine: { lineStyle: { type: "dashed" } },
      },
      {
        type: "value",
        name: "Token",
        nameTextStyle: { fontSize: 10 },
        axisLabel: {
          formatter: (v: number) => formatTokens(v),
        },
        splitLine: { show: false },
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
        itemStyle: { color: requests },
        lineStyle: { width: 2.5, color: requests },
        data: rows.value.map((r) => r.request_count),
      },
      {
        name: "输入",
        type: "line",
        yAxisIndex: 1,
        smooth: true,
        symbol: "circle",
        symbolSize: 5,
        itemStyle: { color: up },
        lineStyle: { width: 2, color: up },
        areaStyle: { color: up, opacity: 0.08 },
        data: rows.value.map(inputTokens),
      },
      {
        name: "输出",
        type: "line",
        yAxisIndex: 1,
        smooth: true,
        symbol: "diamond",
        symbolSize: 6,
        itemStyle: { color: down },
        lineStyle: { width: 2, color: down },
        areaStyle: { color: down, opacity: 0.06 },
        data: rows.value.map(outputTokens),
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
