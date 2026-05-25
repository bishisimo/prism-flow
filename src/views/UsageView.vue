<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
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

function formatTokens(value: number) {
  return value.toLocaleString();
}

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

  <div v-if="summary" class="panel" style="margin-bottom: 16px">
    <div class="panel-title">统计范围</div>
    <p style="margin: 0; color: var(--text-muted); font-size: 0.88rem">
      基于最近 {{ summary.totals.request_count }} 条请求日志，其中
      {{ summary.totals.requests_with_usage }} 条包含 usage（覆盖率 {{ coverage }}）。
    </p>
  </div>

  <div v-if="summary" class="grid-2">
    <div class="panel">
      <div class="panel-title">按 Provider</div>
      <table v-if="summary.by_provider.length">
        <thead>
          <tr>
            <th>Provider</th>
            <th>请求</th>
            <th>输入</th>
            <th>输出</th>
            <th>合计</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in summary.by_provider" :key="row.key">
            <td>{{ row.label }}</td>
            <td>{{ row.request_count }}</td>
            <td>{{ formatTokens(row.input_tokens) }}</td>
            <td>{{ formatTokens(row.output_tokens) }}</td>
            <td>{{ formatTokens(row.total_tokens) }}</td>
          </tr>
        </tbody>
      </table>
      <div v-else class="empty">暂无数据</div>
    </div>

    <div class="panel">
      <div class="panel-title">按模型</div>
      <table v-if="summary.by_model.length">
        <thead>
          <tr>
            <th>模型</th>
            <th>请求</th>
            <th>输入</th>
            <th>输出</th>
            <th>合计</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in summary.by_model" :key="row.key">
            <td>{{ row.label }}</td>
            <td>{{ row.request_count }}</td>
            <td>{{ formatTokens(row.input_tokens) }}</td>
            <td>{{ formatTokens(row.output_tokens) }}</td>
            <td>{{ formatTokens(row.total_tokens) }}</td>
          </tr>
        </tbody>
      </table>
      <div v-else class="empty">暂无数据</div>
    </div>
  </div>

  <div v-if="summary" class="grid-2" style="margin-top: 16px">
    <div class="panel">
      <div class="panel-title">按 Client</div>
      <table v-if="summary.by_client.length">
        <thead>
          <tr>
            <th>Client</th>
            <th>请求</th>
            <th>合计 Token</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in summary.by_client" :key="row.key">
            <td>{{ row.label }}</td>
            <td>{{ row.request_count }}</td>
            <td>{{ formatTokens(row.total_tokens) }}</td>
          </tr>
        </tbody>
      </table>
      <div v-else class="empty">暂无数据</div>
    </div>

    <div class="panel">
      <div class="panel-title">按日汇总</div>
      <table v-if="summary.daily.length">
        <thead>
          <tr>
            <th>日期</th>
            <th>请求</th>
            <th>合计 Token</th>
          </tr>
        </thead>
        <tbody>
          <tr v-for="row in summary.daily" :key="row.date">
            <td>{{ row.date }}</td>
            <td>{{ row.request_count }}</td>
            <td>{{ formatTokens(row.total_tokens) }}</td>
          </tr>
        </tbody>
      </table>
      <div v-else class="empty">暂无数据</div>
    </div>
  </div>

  <div v-else class="empty">加载中…</div>
</template>
