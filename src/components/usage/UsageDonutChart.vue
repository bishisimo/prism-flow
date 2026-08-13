<script setup lang="ts">
import { computed } from "vue";
import EChart from "./EChart.vue";
import type { ChartSeriesItem, DonutMetric } from "./chartUtils";
import { useChartTheme } from "../../composables/useChartTheme";

const props = withDefaults(
  defineProps<{
    items: ChartSeriesItem[];
    metric?: DonutMetric;
    emptyText?: string;
  }>(),
  { metric: "total_tokens", emptyText: "暂无数据" },
);

const { colors } = useChartTheme();

function metricValue(item: ChartSeriesItem): number {
  if (props.metric === "request_count") return item.request_count ?? 0;
  if (props.metric === "estimated_cost_usd") return item.estimated_cost_usd ?? 0;
  return item.total_tokens;
}

const segments = computed(() =>
  props.items
    .map((item) => ({ label: item.label, value: metricValue(item) }))
    .filter((s) => s.value > 0),
);

const total = computed(() =>
  segments.value.reduce((sum, s) => sum + s.value, 0),
);

const option = computed(() => {
  if (!segments.value.length) return {};
  const palette = colors.value;
  return {
    color: palette,
    tooltip: {
      trigger: "item",
      formatter({ data }: any) {
        const pct = total.value > 0 ? ((data.value / total.value) * 100).toFixed(1) : 0;
        return `${data.name}: ${pct}%`;
      },
    },
    legend: {
      show: true,
      orient: "vertical",
      right: 0,
      top: "middle",
      itemWidth: 8,
      itemHeight: 8,
      textStyle: { fontSize: 12 },
    },
    series: [
      {
        type: "pie",
        radius: ["50%", "70%"],
        center: ["35%", "50%"],
        avoidLabelOverlap: false,
        label: {
          show: true,
          position: "center",
          fontSize: 18,
          fontWeight: 600,
          formatter: `{total|${total.value.toLocaleString()}}\n{sub|${props.metric === "estimated_cost_usd" ? "USD" : props.metric === "request_count" ? "请求" : "Token"}}`,
          rich: {
            total: { fontSize: 18, fontWeight: 600, lineHeight: 26 },
            sub: { fontSize: 11, color: "var(--text-dim)", lineHeight: 18 },
          },
        },
        itemStyle: {
          borderWidth: 2,
          borderColor: "transparent",
        },
        data: segments.value.map((s, i) => ({
          name: s.label,
          value: s.value,
          itemStyle: { color: palette[i % palette.length] },
        })),
      },
    ],
  };
});
</script>

<template>
  <div v-if="!segments.length" class="chart-empty">{{ emptyText }}</div>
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
