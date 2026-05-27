<script setup lang="ts">
import { computed } from "vue";
import EChart from "./EChart.vue";
import type { ChartSeriesItem } from "./chartUtils";
import { formatCost } from "./chartUtils";

const props = withDefaults(
  defineProps<{
    items: ChartSeriesItem[];
    emptyText?: string;
    maxItems?: number;
    selectable?: boolean;
    selectedKey?: string | null;
  }>(),
  {
    emptyText: "暂无已定价花费数据",
    maxItems: 12,
    selectable: false,
    selectedKey: null,
  },
);

const emit = defineEmits<{ select: [key: string] }>();

const filtered = computed(() =>
  [...props.items]
    .filter(
      (i) =>
        (i.estimated_cost_usd ?? 0) > 0 ||
        (i.priced_request_count ?? 0) > 0 ||
        (i.unpriced_request_count ?? 0) > 0,
    )
    .sort((a, b) => (b.estimated_cost_usd ?? 0) - (a.estimated_cost_usd ?? 0))
    .slice(0, props.maxItems),
);

const option = computed(() => {
  if (!filtered.value.length) return {};
  const labels = filtered.value.map((i) => i.label);
  const values = filtered.value.map((i) => i.estimated_cost_usd ?? 0);
  return {
    grid: { top: 4, right: 80, bottom: 4, left: 100 },
    tooltip: {
      trigger: "axis",
      axisPointer: { type: "shadow" },
      formatter(params: any[]) {
        const p = params[0];
        return `${p?.name ?? ""}<br/>${p?.marker ?? ""} ${formatCost(p?.value ?? 0)}`;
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
          return {
            value: v,
            itemStyle: {
              borderRadius: [0, 3, 3, 0],
              opacity: isSelected ? 1 : 0.85,
            },
          };
        }),
        label: {
          show: true,
          position: "right",
          fontSize: 11,
          formatter(params: any) {
            return formatCost(params.value);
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
