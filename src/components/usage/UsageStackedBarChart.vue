<script setup lang="ts">
import { computed } from "vue";
import { type ChartSeriesItem, formatTokens, maxTotal } from "./chartUtils";

const props = withDefaults(
  defineProps<{
    items: ChartSeriesItem[];
    emptyText?: string;
    maxItems?: number;
  }>(),
  {
    emptyText: "暂无数据",
    maxItems: 8,
  },
);

const rows = computed(() =>
  [...props.items]
    .sort((a, b) => b.total_tokens - a.total_tokens)
    .slice(0, props.maxItems),
);

const scaleMax = computed(() => maxTotal(rows.value));
</script>

<template>
  <div v-if="!rows.length" class="chart-empty">{{ emptyText }}</div>
  <div v-else class="stacked-chart">
    <div class="chart-legend">
      <span><i class="dot input" />输入</span>
      <span><i class="dot output" />输出</span>
    </div>
    <div v-for="row in rows" :key="row.key" class="bar-row">
      <div class="bar-label" :title="row.label">{{ row.label }}</div>
      <div class="bar-track" :aria-label="`${row.label} token 用量`">
        <div
          class="bar-segment input"
          :style="{ width: `${(row.input_tokens / scaleMax) * 100}%` }"
        />
        <div
          class="bar-segment output"
          :style="{ width: `${(row.output_tokens / scaleMax) * 100}%` }"
        />
      </div>
      <div class="bar-meta">
        <span class="bar-total">{{ formatTokens(row.total_tokens) }}</span>
        <span class="bar-count">{{ row.request_count ?? 0 }} 次</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.chart-empty {
  color: var(--text-dim);
  font-size: 13px;
  padding: 24px 0;
  text-align: center;
}

.stacked-chart {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.chart-legend {
  display: flex;
  gap: 16px;
  font-size: 12px;
  color: var(--text-dim);
}

.chart-legend .dot {
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: 2px;
  margin-right: 6px;
  vertical-align: middle;
}

.chart-legend .dot.input {
  background: var(--accent);
}

.chart-legend .dot.output {
  background: var(--green);
}

.bar-row {
  display: grid;
  grid-template-columns: minmax(72px, 28%) 1fr auto;
  gap: 10px;
  align-items: center;
}

.bar-label {
  font-size: 12px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.bar-track {
  display: flex;
  height: 18px;
  border-radius: 6px;
  overflow: hidden;
  background: var(--bg-elevated);
  border: 1px solid var(--border-subtle);
}

.bar-segment {
  height: 100%;
  min-width: 2px;
  transition: width 0.25s ease;
}

.bar-segment.input {
  background: linear-gradient(90deg, var(--accent), color-mix(in srgb, var(--accent) 70%, #7c5cff));
}

.bar-segment.output {
  background: linear-gradient(90deg, var(--green), color-mix(in srgb, var(--green) 70%, #90be6d));
}

.bar-meta {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  min-width: 64px;
}

.bar-total {
  font-family: var(--mono);
  font-size: 12px;
  color: var(--text);
}

.bar-count {
  font-size: 11px;
  color: var(--text-dim);
}
</style>
