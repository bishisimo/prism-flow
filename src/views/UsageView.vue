<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import UsageDailyChart from "../components/usage/UsageDailyChart.vue";
import UsageDonutChart from "../components/usage/UsageDonutChart.vue";
import UsageStackedBarChart from "../components/usage/UsageStackedBarChart.vue";
import { formatTokens } from "../components/usage/chartUtils";
import type { UsageSummary } from "../types";

const summary = ref<UsageSummary | null>(null);

async function refresh() {
  summary.value = await api.getUsageSummary();
}

const coverage = computed(() => {
  if (!summary.value?.totals.request_count) return "0%";
  const rate =
    (summary.value.totals.requests_with_usage / summary.value.totals.request_count) * 100;
  return `${rate.toFixed(0)}%`;
});

onMounted(async () => {
  await refresh();
  await listen("gateway:request_completed", () => {
    void refresh();
  });
});

defineExpose({ refresh });
</script>

<template>
  <div v-if="summary" class="grid-3">
    <div class="metric">
      <div class="metric-val">{{ formatTokens(summary.totals.total_tokens) }}</div>
      <div class="metric-label">总 Token</div>
    </div>
    <div class="metric">
      <div class="metric-val">{{ formatTokens(summary.totals.input_tokens) }}</div>
      <div class="metric-label">输入 Token</div>
    </div>
    <div class="metric">
      <div class="metric-val">{{ formatTokens(summary.totals.output_tokens) }}</div>
      <div class="metric-label">输出 Token</div>
    </div>
  </div>

  <div v-if="summary" class="panel usage-scope">
    <div class="panel-title">统计范围</div>
    <p class="usage-scope-text">
      基于最近 {{ summary.totals.request_count }} 条请求日志，其中
      {{ summary.totals.requests_with_usage }} 条包含 usage（覆盖率 {{ coverage }}）。
    </p>
  </div>

  <div v-if="summary" class="panel">
    <div class="panel-title">按日趋势</div>
    <UsageDailyChart :items="summary.daily" />
  </div>

  <div v-if="summary" class="grid-2 usage-charts">
    <div class="panel">
      <div class="panel-title">Provider 分布</div>
      <UsageDonutChart :items="summary.by_provider" />
    </div>

    <div class="panel">
      <div class="panel-title">Client 分布</div>
      <UsageDonutChart :items="summary.by_client" metric="request_count" />
    </div>
  </div>

  <div v-if="summary" class="grid-2 usage-charts">
    <div class="panel">
      <div class="panel-title">Provider Token 用量</div>
      <UsageStackedBarChart :items="summary.by_provider" />
    </div>

    <div class="panel">
      <div class="panel-title">模型 Token 用量</div>
      <UsageStackedBarChart :items="summary.by_model" />
    </div>
  </div>

  <div v-else class="empty">加载中…</div>
</template>

<style scoped>
.usage-scope {
  margin-bottom: 16px;
}

.usage-scope-text {
  margin: 0;
  color: var(--text-muted);
  font-size: 0.88rem;
}

.usage-charts {
  margin-top: 16px;
}
</style>
