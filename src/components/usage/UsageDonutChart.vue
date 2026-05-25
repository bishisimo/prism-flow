<script setup lang="ts">
import { computed } from "vue";
import {
  type ChartSeriesItem,
  donutArcs,
  formatCost,
  formatTokens,
  toDonutSegments,
  type DonutMetric,
} from "./chartUtils";

const props = withDefaults(
  defineProps<{
    items: ChartSeriesItem[];
    metric?: DonutMetric;
    emptyText?: string;
  }>(),
  {
    metric: "total_tokens",
    emptyText: "暂无数据",
  },
);

const segments = computed(() => toDonutSegments(props.items, props.metric));
const arcs = computed(() => donutArcs(segments.value));
const total = computed(() =>
  segments.value.reduce((sum, item) => sum + item.value, 0),
);

const centerLabel = computed(() => {
  if (props.metric === "request_count") return "请求";
  if (props.metric === "estimated_cost_usd") return "花费";
  return "Token";
});

function formatMetricValue(value: number) {
  if (props.metric === "estimated_cost_usd") {
    return formatCost(value);
  }
  if (props.metric === "request_count") {
    return value.toLocaleString();
  }
  return formatTokens(value);
}
</script>

<template>
  <div v-if="!segments.length" class="chart-empty">{{ emptyText }}</div>
  <div v-else class="donut-layout">
    <div class="donut-wrap">
      <svg viewBox="0 0 120 120" class="donut-svg" role="img" aria-label="用量分布图">
        <circle cx="60" cy="60" r="42" class="donut-bg" />
        <circle
          v-for="arc in arcs"
          :key="arc.key"
          cx="60"
          cy="60"
          :r="arc.radius"
          class="donut-segment"
          :stroke="arc.color"
          :stroke-dasharray="arc.dasharray"
          :stroke-dashoffset="arc.dashoffset"
        />
      </svg>
      <div class="donut-center">
        <div class="donut-total">{{ formatMetricValue(total) }}</div>
        <div class="donut-sub">{{ centerLabel }}</div>
      </div>
    </div>
    <ul class="donut-legend">
      <li v-for="segment in segments" :key="segment.key">
        <span class="legend-dot" :style="{ background: segment.color }" />
        <span class="legend-label">{{ segment.label }}</span>
        <span class="legend-value">
          {{ formatMetricValue(segment.value) }}
          <span class="legend-pct">{{ (segment.percent * 100).toFixed(0) }}%</span>
        </span>
      </li>
    </ul>
  </div>
</template>

<style scoped>
.chart-empty {
  color: var(--text-dim);
  font-size: 13px;
  padding: 24px 0;
  text-align: center;
}

.donut-layout {
  display: grid;
  grid-template-columns: 140px 1fr;
  gap: 16px;
  align-items: center;
}

.donut-wrap {
  position: relative;
  width: 140px;
  height: 140px;
}

.donut-svg {
  width: 100%;
  height: 100%;
  transform: rotate(-90deg);
}

.donut-bg {
  fill: none;
  stroke: var(--border-subtle);
  stroke-width: 14;
}

.donut-segment {
  fill: none;
  stroke-width: 14;
  stroke-linecap: butt;
}

.donut-center {
  position: absolute;
  inset: 0;
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  pointer-events: none;
}

.donut-total {
  font-size: 18px;
  font-weight: 700;
  letter-spacing: -0.02em;
}

.donut-sub {
  font-size: 11px;
  color: var(--text-dim);
  margin-top: 2px;
}

.donut-legend {
  list-style: none;
  display: flex;
  flex-direction: column;
  gap: 10px;
  min-width: 0;
}

.donut-legend li {
  display: grid;
  grid-template-columns: 10px 1fr auto;
  gap: 8px;
  align-items: center;
  font-size: 12px;
}

.legend-dot {
  width: 10px;
  height: 10px;
  border-radius: 999px;
}

.legend-label {
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.legend-value {
  font-family: var(--mono);
  color: var(--text);
  white-space: nowrap;
}

.legend-pct {
  margin-left: 6px;
  color: var(--text-dim);
}
</style>
