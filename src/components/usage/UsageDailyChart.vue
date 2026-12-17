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

function uplinkInput(row: DailyUsage) {
  return row.input_tokens;
}

function uplinkCacheWrite(row: DailyUsage) {
  return row.cache_write_tokens ?? 0;
}

function downlink(row: DailyUsage) {
  return row.output_tokens;
}

function cacheRead(row: DailyUsage) {
  return row.cache_read_tokens ?? 0;
}

function axisDate(val: string) {
  const idx = val.indexOf(" ");
  if (idx === -1) {
    const parts = val.split("-");
    return parts.length === 3 ? `${parts[1]}/${parts[2]}` : val;
  }
  return val.slice(idx + 1);
}

const hasCacheWrite = computed(() => rows.value.some((row) => uplinkCacheWrite(row) > 0));

const option = computed(() => {
  if (!rows.value.length) return {};
  const { input, cache, output } = series.value;
  const legend = ["输入"];
  if (hasCacheWrite.value) legend.push("缓存写");
  legend.push("输出");

  const inputSeries = {
    name: "输入",
    type: "bar",
    stack: "input",
    yAxisIndex: 0,
    barGap: "30%",
    itemStyle: {
      color: input,
      borderRadius: hasCacheWrite.value ? [0, 0, 0, 0] : [3, 3, 0, 0],
    },
    data: rows.value.map(uplinkInput),
  };
  const cacheSeries = {
    name: "缓存写",
    type: "bar",
    stack: "input",
    yAxisIndex: 0,
    itemStyle: { color: cache, borderRadius: [3, 3, 0, 0] },
    data: rows.value.map(uplinkCacheWrite),
  };
  const outputSeries = {
    name: "输出",
    type: "bar",
    yAxisIndex: 1,
    barGap: "30%",
    itemStyle: { color: output, borderRadius: [3, 3, 0, 0] },
    data: rows.value.map(downlink),
  };

  return {
    color: [input, cache, output],
    legend: {
      show: true,
      top: 0,
      itemWidth: 8,
      itemHeight: 8,
      textStyle: { fontSize: 12 },
      data: legend,
    },
    grid: { top: 32, right: 52, bottom: 28, left: 52 },
    tooltip: {
      trigger: "axis",
      formatter(params: any[]) {
        const label = params[0]?.axisValue ?? "";
        const row = rows.value.find((item) => item.date === label);
        if (!row) return String(label);
        const lines = [
          `<b>${label}</b>`,
          `输入 ${formatTokens(uplinkInput(row))}`,
        ];
        if (uplinkCacheWrite(row) > 0) {
          lines.push(`缓存写 ${formatTokens(uplinkCacheWrite(row))}`);
        }
        lines.push(`输出 ${formatTokens(downlink(row))}`);
        if (cacheRead(row) > 0) {
          lines.push(`缓存读 ${formatTokens(cacheRead(row))}（命中后不再上传）`);
        }
        return lines.join("<br/>");
      },
    },
    xAxis: {
      type: "category",
      data: rows.value.map((row) => row.date),
      axisLabel: { formatter: axisDate },
    },
    yAxis: [
      {
        type: "value",
        name: "输入",
        nameTextStyle: { color: input, fontSize: 10 },
        axisLabel: {
          color: input,
          formatter: (value: number) => formatTokens(value),
        },
        splitLine: { lineStyle: { type: "dashed" } },
      },
      {
        type: "value",
        name: "输出",
        nameTextStyle: { color: output, fontSize: 10 },
        axisLabel: {
          color: output,
          formatter: (value: number) => formatTokens(value),
        },
        splitLine: { show: false },
      },
    ],
    series: hasCacheWrite.value
      ? [inputSeries, cacheSeries, outputSeries]
      : [inputSeries, outputSeries],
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
