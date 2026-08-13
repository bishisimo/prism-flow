<script setup lang="ts">
import { computed } from "vue";
import EChart from "./EChart.vue";
import type { ChartSeriesItem, DonutMetric } from "./chartUtils";
import { formatCost, formatTokens } from "./chartUtils";
import { useChartTheme } from "../../composables/useChartTheme";

const props = withDefaults(
  defineProps<{
    items: ChartSeriesItem[];
    metric?: DonutMetric;
    emptyText?: string;
    maxItems?: number;
    selectable?: boolean;
    selectedKey?: string | null;
  }>(),
  {
    metric: "estimated_cost_usd",
    emptyText: "暂无数据",
    maxItems: 12,
    selectable: false,
    selectedKey: null,
  },
);

const emit = defineEmits<{ select: [key: string] }>();
const { series, colors } = useChartTheme();

function metricValue(item: ChartSeriesItem): number {
  if (props.metric === "request_count") return item.request_count ?? 0;
  if (props.metric === "estimated_cost_usd") return item.estimated_cost_usd ?? 0;
  return item.total_tokens;
}

function formatValue(value: number): string {
  if (props.metric === "estimated_cost_usd") return formatCost(value);
  if (props.metric === "request_count") return value.toLocaleString();
  return formatTokens(value);
}

const barColor = computed(() => {
  if (props.metric === "estimated_cost_usd") return series.value.cost;
  if (props.metric === "request_count") return series.value.requests;
  return series.value.tokens;
});

const filtered = computed(() => {
  const list = [...props.items]
    .filter((i) => {
      if (props.metric === "estimated_cost_usd") {
        return (
          (i.estimated_cost_usd ?? 0) > 0 ||
          (i.priced_request_count ?? 0) > 0 ||
          (i.unpriced_request_count ?? 0) > 0
        );
      }
      return metricValue(i) > 0;
    })
    .sort((a, b) => metricValue(b) - metricValue(a))
    .slice(0, props.maxItems);
  return list;
});

const option = computed(() => {
  if (!filtered.value.length) return {};
  const labels = filtered.value.map((i) => i.label);
  const values = filtered.value.map((i) => metricValue(i));
  const base = barColor.value;
  const palette = colors.value;
  return {
    color: [base],
    grid: { top: 4, right: 80, bottom: 4, left: 100 },
    tooltip: {
      trigger: "axis",
      axisPointer: { type: "shadow" },
      formatter(params: any[]) {
        const p = params[0];
        return `${p?.name ?? ""}<br/>${p?.marker ?? ""} ${formatValue(Number(p?.value ?? 0))}`;
      },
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
        type: "bar",
        barWidth: 14,
        data: values.map((v, i) => {
          const item = filtered.value[i];
          const isSelected = props.selectable && item.key === props.selectedKey;
          const color = props.selectable ? palette[i % palette.length] : base;
          return {
            value: v,
            itemStyle: {
              color,
              borderRadius: [0, 3, 3, 0],
              opacity: !props.selectable
                ? 1
                : isSelected
                  ? 1
                  : props.selectedKey
                    ? 0.45
                    : 0.9,
            },
          };
        }),
        label: {
          show: true,
          position: "right",
          fontSize: 11,
          formatter(params: any) {
            return formatValue(Number(params.value));
          },
        },
      },
    ],
  };
});

function handleClick(params: any) {
  if (!props.selectable) return;
  const item = filtered.value[params.dataIndex];
  if (item) emit("select", item.key);
}
</script>

<template>
  <div v-if="!filtered.length" class="chart-empty">{{ emptyText }}</div>
  <EChart
    v-else
    :option="option"
    :height="Math.max(120, filtered.length * 28)"
    @click="handleClick"
  />
</template>

<style scoped>
.chart-empty {
  color: var(--text-dim);
  font-size: 13px;
  padding: 24px 0;
  text-align: center;
}
</style>
