<script setup lang="ts">
import { computed } from "vue";
import { type ChartSeriesItem, formatCost, maxCost } from "./chartUtils";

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

const emit = defineEmits<{
  select: [key: string];
}>();

const rows = computed(() =>
  [...props.items]
    .filter(
      (item) =>
        (item.estimated_cost_usd ?? 0) > 0 ||
        (item.priced_request_count ?? 0) > 0 ||
        (item.unpriced_request_count ?? 0) > 0,
    )
    .sort((a, b) => (b.estimated_cost_usd ?? 0) - (a.estimated_cost_usd ?? 0))
    .slice(0, props.maxItems),
);

const scaleMax = computed(() => maxCost(rows.value));
</script>

<template>
  <div v-if="!rows.length" class="chart-empty">{{ emptyText }}</div>
  <div v-else class="cost-chart">
    <div v-for="row in rows" :key="row.key" class="bar-row" :class="{ selectable, selected: selectedKey === row.key }" @click="selectable && emit('select', row.key)">
      <div class="bar-label" :title="row.label">{{ row.label }}</div>
      <div class="bar-track" :aria-label="`${row.label} 预估花费`">
        <div
          class="bar-fill"
          :style="{ width: `${((row.estimated_cost_usd ?? 0) / scaleMax) * 100}%` }"
        />
      </div>
      <div class="bar-meta">
        <span class="bar-cost">
          {{
            (row.estimated_cost_usd ?? 0) > 0
              ? formatCost(row.estimated_cost_usd ?? 0)
              : "—"
          }}
        </span>
        <span v-if="(row.unpriced_request_count ?? 0) > 0" class="bar-note">
          {{ row.unpriced_request_count }} 条未计入
        </span>
        <span v-else class="bar-note muted">{{ row.priced_request_count ?? 0 }} 条已定价</span>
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

.cost-chart {
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.bar-row {
  display: grid;
  grid-template-columns: minmax(88px, 30%) 1fr auto;
  gap: 10px;
  align-items: center;
}

.bar-row.selectable {
  cursor: pointer;
  border-radius: 8px;
  padding: 4px 6px;
  margin: -4px -6px;
  transition: background 0.15s ease;
}

.bar-row.selectable:hover {
  background: color-mix(in srgb, var(--accent) 8%, transparent);
}

.bar-row.selected {
  background: color-mix(in srgb, var(--accent) 14%, transparent);
}

.bar-label {
  font-size: 12px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.bar-track {
  height: 18px;
  border-radius: 6px;
  overflow: hidden;
  background: var(--bg-elevated);
  border: 1px solid var(--border-subtle);
}

.bar-fill {
  height: 100%;
  min-width: 2px;
  border-radius: 6px;
  background: linear-gradient(90deg, var(--amber), color-mix(in srgb, var(--amber) 65%, var(--rose)));
  transition: width 0.25s ease;
}

.bar-meta {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  min-width: 88px;
}

.bar-cost {
  font-family: var(--mono);
  font-size: 12px;
  color: var(--text);
}

.bar-note {
  font-size: 11px;
  color: var(--amber);
}

.bar-note.muted {
  color: var(--text-dim);
}
</style>
