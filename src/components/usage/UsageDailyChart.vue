<script setup lang="ts">
import { computed } from "vue";
import type { DailyUsage } from "../../types";
import { formatTokens } from "./chartUtils";

const props = withDefaults(
  defineProps<{
    items: DailyUsage[];
    emptyText?: string;
  }>(),
  {
    emptyText: "暂无数据",
  },
);

const rows = computed(() => [...props.items].reverse());

const scaleMax = computed(() =>
  rows.value.reduce((max, row) => Math.max(max, row.total_tokens), 0) || 1,
);

function barHeight(value: number) {
  return `${Math.max(4, (value / scaleMax.value) * 100)}%`;
}

function shortLabel(date: string) {
  const spaceIdx = date.indexOf(" ");
  if (spaceIdx === -1) {
    const parts = date.split("-");
    return parts.length === 3 ? `${parts[1]}/${parts[2]}` : date;
  }
  return date.slice(spaceIdx + 1);
}
</script>

<template>
  <div v-if="!rows.length" class="chart-empty">{{ emptyText }}</div>
  <div v-else class="daily-chart">
    <div class="chart-legend">
      <span><i class="dot input" />输入</span>
      <span><i class="dot output" />输出</span>
    </div>
    <div class="daily-grid">
      <div v-for="row in rows" :key="row.date" class="daily-col">
        <div class="daily-bars" :title="`${row.date} · ${formatTokens(row.total_tokens)} token`">
          <div class="daily-stack">
            <div class="daily-segment output" :style="{ height: barHeight(row.output_tokens) }" />
            <div class="daily-segment input" :style="{ height: barHeight(row.input_tokens) }" />
          </div>
        </div>
        <div class="daily-label">{{ shortLabel(row.date) }}</div>
        <div class="daily-meta">{{ row.request_count }} 次</div>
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

.daily-chart {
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

.daily-grid {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(42px, 1fr));
  gap: 8px;
  align-items: end;
  min-height: 180px;
  padding-top: 8px;
}

.daily-col {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 6px;
  min-width: 0;
}

.daily-bars {
  width: 100%;
  height: 140px;
  display: flex;
  align-items: flex-end;
  justify-content: center;
}

.daily-stack {
  width: min(100%, 36px);
  height: 100%;
  display: flex;
  flex-direction: column;
  justify-content: flex-end;
  gap: 2px;
}

.daily-segment {
  width: 100%;
  border-radius: 4px 4px 0 0;
  transition: height 0.25s ease;
}

.daily-segment.input {
  background: linear-gradient(180deg, var(--accent), color-mix(in srgb, var(--accent) 65%, transparent));
}

.daily-segment.output {
  background: linear-gradient(180deg, var(--green), color-mix(in srgb, var(--green) 65%, transparent));
}

.daily-label {
  font-size: 11px;
  color: var(--text-muted);
  font-family: var(--mono);
}

.daily-meta {
  font-size: 10px;
  color: var(--text-dim);
}
</style>
