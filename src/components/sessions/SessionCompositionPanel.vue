<script setup lang="ts">
import { computed } from "vue";
import EChart from "../usage/EChart.vue";
import { formatCost, formatTokens } from "../usage/chartUtils";
import { useChartTheme } from "../../composables/useChartTheme";
import type { SessionComposition, SessionTurnStat } from "../../types";

const props = defineProps<{
  composition: SessionComposition | null;
  loading: boolean;
}>();

const { series, colors } = useChartTheme();

const turns = computed(() => props.composition?.turns ?? []);

const totalCost = computed(() =>
  turns.value.reduce((sum, turn) => sum + turn.estimated_cost_usd, 0),
);

const peakTurn = computed(() =>
  turns.value.reduce<SessionTurnStat | null>(
    (best, turn) =>
      !best || turn.estimated_cost_usd > best.estimated_cost_usd ? turn : best,
    null,
  ),
);

const summary = computed(() => {
  const rows = turns.value;
  if (!rows.length) return "";
  const peak = peakTurn.value;
  const first = rows[0];
  const last = rows[rows.length - 1];
  const parts = [`${rows.length} 轮`];
  if (peak) {
    parts.push(
      `费用最高的是第 ${peak.turn_number} 轮，${formatCost(peak.estimated_cost_usd)}，${peak.request_count} 次请求`,
    );
  }
  if (rows.length > 1 && first && last && last.max_input_tokens > first.max_input_tokens) {
    parts.push(
      `输入峰值从第 ${first.turn_number} 轮的 ${formatTokens(first.max_input_tokens)} 升到第 ${last.turn_number} 轮的 ${formatTokens(last.max_input_tokens)}`,
    );
  }
  return `${parts.join("。")}。`;
});

function share(value: number) {
  if (totalCost.value <= 0 || value <= 0) return 0;
  return (value / totalCost.value) * 100;
}

const shapes = computed(() => {
  const single = turns.value.filter((turn) => turn.request_count <= 1);
  const burst = turns.value.filter((turn) => turn.request_count > 1);
  return [single, burst]
    .map((group, index) => {
      const cost = group.reduce((sum, turn) => sum + turn.estimated_cost_usd, 0);
      const requests = group.reduce((sum, turn) => sum + turn.request_count, 0);
      return {
        label: index === 0 ? "单请求轮" : "多次请求轮",
        turns: group.length,
        requests,
        cost,
        percent: share(cost),
      };
    })
    .filter((row) => row.turns > 0);
});

const models = computed(() => {
  const rows = props.composition?.models ?? [];
  const costTotal = rows.reduce((sum, row) => sum + row.estimated_cost_usd, 0);
  return rows.map((row, index) => ({
    ...row,
    percent: costTotal > 0 ? (row.estimated_cost_usd / costTotal) * 100 : 0,
    color: colors.value[index % colors.value.length],
  }));
});

const failures = computed(() => props.composition?.failures ?? []);

const option = computed(() => {
  const rows = turns.value;
  if (!rows.length) return {};
  const { cost, input } = series.value;
  const showSymbol = rows.length <= 40;
  return {
    color: [cost, input],
    legend: {
      show: true,
      top: 0,
      itemWidth: 8,
      itemHeight: 8,
      textStyle: { fontSize: 12 },
      data: ["费用", "输入峰值"],
    },
    grid: { top: 32, right: 56, bottom: 28, left: 56 },
    tooltip: {
      trigger: "axis",
      formatter(params: { dataIndex?: number }[]) {
        const row = rows[params[0]?.dataIndex ?? -1];
        if (!row) return "";
        const lines = [
          `<b>第 ${row.turn_number} 轮</b>`,
          `费用 ${formatCost(row.estimated_cost_usd)}`,
          `输入峰值 ${formatTokens(row.max_input_tokens)}`,
          `输出 ${formatTokens(row.output_tokens)}`,
          `请求 ${row.request_count}`,
        ];
        if (row.failed_count > 0) lines.push(`失败 ${row.failed_count}`);
        return lines.join("<br/>");
      },
    },
    xAxis: {
      type: "category",
      name: "轮次",
      data: rows.map((row) => String(row.turn_number)),
      axisLabel: {
        hideOverlap: true,
      },
    },
    yAxis: [
      {
        type: "value",
        name: "费用",
        nameTextStyle: { color: cost, fontSize: 10 },
        axisLabel: {
          color: cost,
          formatter: (value: number) => formatCost(value),
        },
        splitLine: { lineStyle: { type: "dashed" } },
      },
      {
        type: "value",
        name: "输入",
        nameTextStyle: { color: input, fontSize: 10 },
        axisLabel: {
          color: input,
          formatter: (value: number) => formatTokens(value),
        },
        splitLine: { show: false },
      },
    ],
    series: [
      {
        name: "费用",
        type: "line",
        yAxisIndex: 0,
        showSymbol,
        symbolSize: 6,
        data: rows.map((row) => row.estimated_cost_usd),
        lineStyle: { width: 1.5 },
      },
      {
        name: "输入峰值",
        type: "line",
        yAxisIndex: 1,
        showSymbol,
        symbolSize: 6,
        data: rows.map((row) => row.max_input_tokens),
        lineStyle: { width: 1.5 },
      },
    ],
  };
});
</script>

<template>
  <div class="panel composition-panel">
    <div class="panel-title">轮次</div>
    <div v-if="loading && !turns.length" class="composition-note">正在统计轮次…</div>
    <div v-else-if="!turns.length" class="composition-note">这个会话还没有请求记录</div>
    <template v-else>
      <p class="composition-summary">{{ summary }}</p>
      <EChart :option="option" :height="220" />
      <div class="composition-split">
        <div v-if="models.length" class="composition-block">
          <div class="composition-heading">模型费用</div>
          <div class="composition-rows">
            <div v-for="row in models" :key="row.model" class="composition-row">
              <div class="composition-row-label">
                <span class="composition-swatch" :style="{ background: row.color }" />
                <span class="composition-name">{{ row.model }}</span>
                <span class="composition-value">{{ formatCost(row.estimated_cost_usd) }}</span>
                <span class="composition-percent">{{ row.percent.toFixed(1) }}%</span>
              </div>
              <div class="composition-row-meta">{{ row.request_count }} 次请求</div>
              <div class="composition-track">
                <span
                  class="composition-track-fill"
                  :style="{ width: `${row.percent}%`, background: row.color }"
                />
              </div>
            </div>
          </div>
        </div>
        <div v-if="shapes.length" class="composition-block">
          <div class="composition-heading">轮次形态</div>
          <div class="composition-rows">
            <div v-for="row in shapes" :key="row.label" class="composition-row">
              <div class="composition-row-label">
                <span class="composition-name">{{ row.label }}</span>
                <span class="composition-value">{{ formatCost(row.cost) }}</span>
                <span class="composition-percent">{{ row.percent.toFixed(1) }}%</span>
              </div>
              <div class="composition-row-meta">{{ row.turns }} 轮 · {{ row.requests }} 次请求</div>
              <div class="composition-track">
                <span class="composition-track-fill shape-fill" :style="{ width: `${row.percent}%` }" />
              </div>
            </div>
          </div>
        </div>
      </div>
      <div v-if="failures.length" class="composition-block">
        <div class="composition-heading">失败</div>
        <div class="failure-list">
          <div v-for="(row, index) in failures" :key="`${row.turn_number}-${row.status}-${index}`" class="failure-row">
            <div class="failure-title">
              第 {{ row.turn_number }} 轮 · HTTP {{ row.status }} · {{ row.model }} · {{ row.count }} 次
            </div>
            <div v-if="row.sample_error" class="failure-error">{{ row.sample_error }}</div>
          </div>
        </div>
      </div>
    </template>
  </div>
</template>

<style scoped>
.composition-panel {
  position: relative;
  overflow: hidden;
}

.composition-note,
.composition-summary {
  margin: 0;
  color: var(--text-muted);
  font-size: 0.82rem;
  line-height: 1.5;
}

.composition-summary {
  margin-bottom: 8px;
}

.composition-split {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 18px;
  margin-top: 14px;
}

.composition-split + .composition-block {
  margin-top: 14px;
}

.composition-heading {
  margin-bottom: 8px;
  font-size: 0.75rem;
  font-weight: 600;
  color: var(--text-muted);
}

.composition-rows,
.failure-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.composition-row-label {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  font-size: 0.78rem;
}

.composition-swatch {
  width: 8px;
  height: 8px;
  flex-shrink: 0;
  border-radius: 2px;
}

.composition-name {
  flex: 1;
  min-width: 0;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--text);
}

.composition-value,
.composition-percent,
.composition-row-meta,
.failure-error {
  color: var(--text-dim);
  font-variant-numeric: tabular-nums;
}

.composition-value,
.composition-percent {
  flex-shrink: 0;
}

.composition-row-meta,
.failure-error,
.failure-title {
  font-size: 0.75rem;
}

.composition-row-meta {
  margin-top: 2px;
}

.composition-track {
  height: 4px;
  margin-top: 4px;
  overflow: hidden;
  border-radius: 999px;
  background: var(--bg);
}

.composition-track-fill {
  display: block;
  height: 100%;
  border-radius: 999px;
}

.shape-fill {
  background: var(--accent);
}

.failure-title {
  color: var(--text);
}

.failure-error {
  margin-top: 2px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

@media (max-width: 860px) {
  .composition-split {
    grid-template-columns: 1fr;
  }
}
</style>
