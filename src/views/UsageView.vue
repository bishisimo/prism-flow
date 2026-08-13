<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { NDatePicker, NSelect } from "naive-ui";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import UsageCostBarChart from "../components/usage/UsageCostBarChart.vue";
import UsageCostTrendChart from "../components/usage/UsageCostTrendChart.vue";
import UsageDailyChart from "../components/usage/UsageDailyChart.vue";
import UsageDonutChart from "../components/usage/UsageDonutChart.vue";
import UsageStackedBarChart from "../components/usage/UsageStackedBarChart.vue";
import UsageCacheTrendChart from "../components/usage/UsageCacheTrendChart.vue";
import UsageSuccessTrendChart from "../components/usage/UsageSuccessTrendChart.vue";
import { formatCost, formatTokens, type ChartSeriesItem } from "../components/usage/chartUtils";
import {
  defaultCustomRange,
  formatUsageRangeLabel,
  isCalendarPreset,
  resolveUsageRange,
  USAGE_RANGE_PRESETS,
  type UsageRangePreset,
} from "../components/usage/usageRange";
import type { Provider, TimeGranularity, UsageBreakdown, UsageSummary, UsageSummaryQuery, CacheAnalysis, ErrorAnalysis, CostAnomalyReport } from "../types";

type UsagePanelMode = "overview" | "analysis";

const USAGE_PANEL_MODES: { id: UsagePanelMode; label: string }[] = [
  { id: "overview", label: "概览" },
  { id: "analysis", label: "分析" },
];

const overviewSummary = ref<UsageSummary | null>(null);
const detailSummary = ref<UsageSummary | null>(null);
const providers = ref<Provider[]>([]);
const loading = ref(false);
const detailLoading = ref(false);
const rangePreset = ref<UsageRangePreset>("today");
const customRange = ref<[number, number] | null>(null);
const selectedProviderId = ref<string | null>(null);
const usagePanelMode = ref<UsagePanelMode>("overview");
const granularity = ref<TimeGranularity>("daily");
const nav = useNavigation();
let detailRequestSeq = 0;

const timeQuery = computed<UsageSummaryQuery>(() =>
  resolveUsageRange(rangePreset.value, customRange.value),
);

const rangeLabel = computed(() =>
  formatUsageRangeLabel(rangePreset.value, timeQuery.value),
);

const customRangeIncomplete = computed(
  () => rangePreset.value === "custom" && (!timeQuery.value.start || !timeQuery.value.end),
);

const GRANULARITY_OPTIONS: { id: TimeGranularity; label: string }[] = [
  { id: "daily", label: "按日" },
  { id: "hourly", label: "按时" },
];

const trendTitle = computed(() => {
  const g = GRANULARITY_OPTIONS.find((o) => o.id === granularity.value);
  return `${g?.label ?? "按日"}趋势`;
});

function autoGranularity() {
  const preset = rangePreset.value;
  if (preset === "today" || preset === "day") {
    granularity.value = "hourly";
    return;
  }
  if (isCalendarPreset(preset)) {
    granularity.value = "daily";
    return;
  }
  const q = timeQuery.value;
  if (q.start && q.end) {
    const ms = new Date(q.end).getTime() - new Date(q.start).getTime();
    const hours = ms / 3_600_000;
    if (hours <= 24) granularity.value = "hourly";
    else granularity.value = "daily";
  } else {
    granularity.value = "daily";
  }
}

watch([rangePreset, customRange], () => { autoGranularity(); }, { immediate: true });

const summary = computed(() =>
  selectedProviderId.value ? detailSummary.value : overviewSummary.value,
);

const pageReady = computed(() => Boolean(overviewSummary.value));

const detailsReady = computed(
  () => !selectedProviderId.value || Boolean(detailSummary.value),
);

const isProviderDetail = computed(() => selectedProviderId.value !== null);

const providerNameById = computed(
  () => new Map(providers.value.map((provider) => [provider.id, provider.name])),
);

function providerLabel(id: string, fallback?: string) {
  return providerNameById.value.get(id) ?? fallback ?? id;
}

function withProviderNames(items: UsageBreakdown[]): ChartSeriesItem[] {
  return items.map((item) => ({
    ...item,
    label: providerLabel(item.key, item.label),
  }));
}

const providerCostItems = computed(() =>
  overviewSummary.value ? withProviderNames(overviewSummary.value.by_provider) : [],
);

const modelTokenItems = computed<ChartSeriesItem[]>(() =>
  summary.value ? summary.value.by_model : [],
);

const providerOptions = computed(() => {
  const counts = new Map(
    (overviewSummary.value?.by_provider ?? []).map((item) => [item.key, item.request_count]),
  );
  const seen = new Set<string>();
  const options: { label: string; value: string }[] = [];

  for (const provider of providers.value) {
    seen.add(provider.id);
    const count = counts.get(provider.id) ?? 0;
    const label = count > 0 ? `${provider.name} (${count})` : provider.name;
    options.push({ label, value: provider.id });
  }

  for (const item of overviewSummary.value?.by_provider ?? []) {
    if (seen.has(item.key)) continue;
    options.push({
      label: `${providerLabel(item.key, item.label)} (${item.request_count})`,
      value: item.key,
    });
  }

  options.sort((a, b) => a.label.localeCompare(b.label, "zh-CN"));
  return options;
});

const selectedProviderLabel = computed(() =>
  selectedProviderId.value
    ? providerLabel(selectedProviderId.value)
    : null,
);

function buildSummaryQuery(providerId: string | null = null): UsageSummaryQuery {
  const time = timeQuery.value;
  return {
    start: time.start ?? null,
    end: time.end ?? null,
    provider_id: providerId,
    granularity: granularity.value,
  };
}

function hasSummaryFilters(query: UsageSummaryQuery): boolean {
  return Boolean(query.start || query.end || query.provider_id || (query.granularity && query.granularity !== "daily"));
}

async function requestUsageSummary(providerId: string | null = null) {
  const query = buildSummaryQuery(providerId);
  return api.getUsageSummary(hasSummaryFilters(query) ? query : undefined);
}

async function loadProviderDetail(providerId: string) {
  const requestSeq = ++detailRequestSeq;
  detailLoading.value = true;
  detailSummary.value = null;

  try {
    const detail = await requestUsageSummary(providerId);
    if (requestSeq !== detailRequestSeq) {
      return;
    }
    if (detail.filtered_provider_id !== providerId) {
      console.warn("Usage summary provider filter mismatch", {
        expected: providerId,
        actual: detail.filtered_provider_id,
      });
    }
    detailSummary.value = detail;
  } finally {
    if (requestSeq === detailRequestSeq) {
      detailLoading.value = false;
    }
  }
}

async function refresh() {
  if (customRangeIncomplete.value) {
    return;
  }

  const requestSeq = ++detailRequestSeq;
  loading.value = true;
  if (selectedProviderId.value) {
    detailLoading.value = true;
    detailSummary.value = null;
  }

  try {
    const [overview, providerList] = await Promise.all([
      requestUsageSummary(),
      api.listProviders(),
    ]);
    overviewSummary.value = overview;
    providers.value = providerList;

    const providerKeys = new Set(overview.by_provider.map((item) => item.key));
    const activeProviderId = selectedProviderId.value;
    if (activeProviderId && !providerKeys.has(activeProviderId)) {
      selectedProviderId.value = null;
      detailSummary.value = null;
      detailLoading.value = false;
      return;
    }

    if (!activeProviderId) {
      detailSummary.value = null;
      detailLoading.value = false;
      return;
    }

    const detail = await requestUsageSummary(activeProviderId);
    if (requestSeq !== detailRequestSeq) {
      return;
    }
    detailSummary.value = detail;
  } finally {
    loading.value = false;
    if (requestSeq === detailRequestSeq) {
      detailLoading.value = false;
    }
  }
}

function selectPreset(preset: UsageRangePreset) {
  rangePreset.value = preset;
  if (preset === "custom" && !customRange.value) {
    customRange.value = defaultCustomRange();
  }
}

function selectProviderFromChart(providerId: string) {
  selectedProviderId.value =
    selectedProviderId.value === providerId ? null : providerId;
}

function openSessionLogs(item: UsageBreakdown) {
  nav.openSessions(item.key);
}

function openConversationLogs(item: UsageBreakdown) {
  nav.openLogs({
    conversation_key: item.key,
    label: item.label,
    source: "usage",
  });
}

const coverage = computed(() => {
  if (!summary.value?.totals.request_count) return "0%";
  const rate =
    (summary.value.totals.requests_with_usage / summary.value.totals.request_count) * 100;
  return `${rate.toFixed(0)}%`;
});

const pricingCoverage = computed(() => {
  const withUsage = summary.value?.totals.requests_with_usage ?? 0;
  if (!withUsage) return "0%";
  const rate = ((summary.value?.totals.priced_request_count ?? 0) / withUsage) * 100;
  return `${rate.toFixed(0)}%`;
});

const hasPartialUnknown = computed(
  () => (summary.value?.totals.unpriced_request_count ?? 0) > 0,
);

const costLabel = computed(() =>
  hasPartialUnknown.value ? "预估花费（部分未知）" : "预估花费",
);

// ── S 级分析计算属性 ──

const cacheData = computed<CacheAnalysis | null>(() =>
  summary.value?.cache_analysis ?? null,
);

const errorData = computed<ErrorAnalysis | null>(() =>
  summary.value?.error_analysis ?? null,
);

const costAnomalyData = computed<CostAnomalyReport | null>(() =>
  summary.value?.cost_anomaly ?? null,
);

function formatPercent(v: number | null | undefined): string {
  if (v == null) return "—";
  return `${v.toFixed(1)}%`;
}

function formatTokensShort(n: number): string {
  if (n >= 1_000_000) return `${(n / 1_000_000).toFixed(1)}M`;
  if (n >= 1_000) return `${(n / 1_000).toFixed(1)}K`;
  return n.toLocaleString();
}

const anomalyCount = computed(() =>
  costAnomalyData.value?.anomaly_days.filter((d) => d.is_spike).length ?? 0,
);

// ── 会话 / 对话分析计算属性 ──

const TOP_N = 5;

function itemHitRate(item: UsageBreakdown): number | null {
  const cr = item.cache_read_tokens ?? 0;
  const ci = item.cache_input_tokens ?? 0;
  const denom = cr + ci;
  return denom > 0 ? Math.round((cr / denom) * 10000) / 100 : null;
}

const sessionCacheAnalysis = computed(() => {
  const items = summary.value?.by_client_session ?? [];
  const withRates = items
    .filter((item) => !item.partial_history)
    .map((item) => ({ item, hitRate: itemHitRate(item) }))
    .filter((r) => r.hitRate !== null);
  const sorted = [...withRates].sort((a, b) => (b.hitRate ?? 0) - (a.hitRate ?? 0));
  return {
    top: sorted.slice(0, TOP_N),
    bottom: [...withRates]
      .filter((r) => (r.item.cache_read_tokens ?? 0) > 0)
      .sort((a, b) => (a.hitRate ?? 0) - (b.hitRate ?? 0))
      .slice(0, TOP_N),
    count: withRates.length,
  };
});

const sessionCostLeaders = computed(() => {
  const items = summary.value?.by_client_session ?? [];
  return [...items]
    .filter((item) => (item.estimated_cost_usd ?? 0) > 0)
    .sort((a, b) => (b.estimated_cost_usd ?? 0) - (a.estimated_cost_usd ?? 0))
    .slice(0, TOP_N);
});

const conversationCacheAnalysis = computed(() => {
  const items = summary.value?.by_conversation ?? [];
  const withRates = items
    .filter((item) => !item.partial_history)
    .map((item) => ({ item, hitRate: itemHitRate(item) }))
    .filter((r) => r.hitRate !== null);
  const sorted = [...withRates].sort((a, b) => (b.hitRate ?? 0) - (a.hitRate ?? 0));
  return {
    top: sorted.slice(0, TOP_N),
    bottom: [...withRates]
      .filter((r) => (r.item.cache_read_tokens ?? 0) > 0)
      .sort((a, b) => (a.hitRate ?? 0) - (b.hitRate ?? 0))
      .slice(0, TOP_N),
    count: withRates.length,
  };
});

const conversationCostLeaders = computed(() => {
  const items = summary.value?.by_conversation ?? [];
  return [...items]
    .filter((item) => (item.estimated_cost_usd ?? 0) > 0)
    .sort((a, b) => (b.estimated_cost_usd ?? 0) - (a.estimated_cost_usd ?? 0))
    .slice(0, TOP_N);
});

watch(selectedProviderId, (providerId, previous) => {
  if (providerId === previous) {
    return;
  }
  if (!providerId) {
    detailRequestSeq += 1;
    detailSummary.value = null;
    detailLoading.value = false;
    return;
  }
  void loadProviderDetail(providerId);
});

watch(providerOptions, (options) => {
  if (
    selectedProviderId.value &&
    !options.some((option) => option.value === selectedProviderId.value)
  ) {
    selectedProviderId.value = null;
  }
});

watch([rangePreset, customRange], () => {
  void refresh();
});

watch(granularity, () => {
  void refresh();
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
  <div class="panel usage-toolbar">
    <div class="toolbar-row">
      <span class="toolbar-label">时间</span>
      <div class="toolbar-controls">
        <NSelect
          :value="rangePreset"
          :options="USAGE_RANGE_PRESETS.map(p => ({ label: p.label, value: p.id }))"
          size="small"
          class="preset-select"
          @update:value="selectPreset"
        />
        <NDatePicker
          v-if="rangePreset === 'custom'"
          v-model:value="customRange"
          type="daterange"
          clearable
          size="small"
          class="custom-range-picker"
        />
      </div>
    </div>

    <div class="toolbar-row toolbar-divider">
      <span class="toolbar-label">视图</span>
      <div class="toolbar-controls">
        <div class="filter-tabs">
          <button
            v-for="item in USAGE_PANEL_MODES"
            :key="item.id"
            type="button"
            class="filter-tab"
            :class="{ active: usagePanelMode === item.id }"
            @click="usagePanelMode = item.id"
          >
            {{ item.label }}
          </button>
        </div>
      </div>
    </div>

    <div
      v-if="pageReady && providerOptions.length"
      class="toolbar-row toolbar-divider toolbar-row-provider"
    >
      <span class="toolbar-label">Provider</span>
      <div class="toolbar-controls">
        <NSelect
          v-model:value="selectedProviderId"
          :options="providerOptions"
          placeholder="全部 Provider"
          clearable
          filterable
          size="small"
          class="provider-select"
        />
      </div>
    </div>
  </div>

  <div v-if="customRangeIncomplete" class="empty">请选择自定义日期范围。</div>

  <div v-else-if="loading && !pageReady" class="empty">加载中…</div>

  <template v-else-if="pageReady">
    <div v-if="isProviderDetail && detailLoading && !detailsReady" class="empty">
      加载 Provider 详情…
    </div>

    <template v-else-if="summary">
    <div class="usage-metrics-top">
      <div class="metric">
        <div class="metric-val">{{ formatCost(summary.totals.estimated_cost_usd) }}</div>
        <div class="metric-label">{{ costLabel }}</div>
      </div>
      <div class="metric">
        <div class="metric-val">{{ formatTokens(summary.totals.total_tokens) }}</div>
        <div class="metric-label">总 Token</div>
      </div>
      <div class="metric">
        <div class="metric-val">{{ formatTokens(summary.totals.input_tokens + (summary.totals.cache_read_tokens ?? 0) + (summary.totals.cache_write_tokens ?? 0)) }}</div>
        <div class="metric-label">读取</div>
      </div>
      <div class="metric">
        <div class="metric-val">{{ formatTokens(summary.totals.output_tokens) }}</div>
        <div class="metric-label">输出</div>
      </div>
      <div class="metric">
        <div class="metric-val">{{ formatTokens(summary.totals.cache_read_tokens ?? 0) }}</div>
        <div class="metric-label">缓存读取</div>
      </div>
      <div class="metric">
        <div class="metric-val">{{ formatTokens(summary.totals.input_tokens) }}</div>
        <div class="metric-label">非缓存读取</div>
      </div>
      <div class="metric">
        <div class="metric-val">{{ formatTokens(summary.totals.cache_write_tokens ?? 0) }}</div>
        <div class="metric-label">缓存写入</div>
      </div>
    </div>

    <div class="panel usage-scope">
      <div class="panel-title">{{ isProviderDetail ? "Provider 使用详情" : "统计范围" }}</div>
      <p class="usage-scope-text">时间范围：{{ rangeLabel }}<template v-if="selectedProviderLabel"> · Provider：{{ selectedProviderLabel }}</template></p>
      <div class="grid-3 usage-scope-grid">
        <div class="metric">
          <div class="metric-val">{{ summary.totals.request_count }}</div>
          <div class="metric-label">请求数</div>
        </div>
        <div class="metric">
          <div class="metric-val">{{ coverage }}</div>
          <div class="metric-label">Usage 覆盖率</div>
        </div>
        <div class="metric">
          <div class="metric-val">{{ pricingCoverage }}</div>
          <div class="metric-label">定价覆盖率</div>
        </div>
      </div>
      <p v-if="hasPartialUnknown" class="usage-scope-text usage-scope-note">
        {{ summary.totals.unpriced_request_count }} 条因未配置单价未计入花费。
      </p>
    </div>

    <template v-if="usagePanelMode === 'overview'">
      <!-- ── 总用量与费用 ── -->
      <div class="panel">
        <div class="panel-title-row">
          <div class="panel-title">总用量与费用</div>
          <div class="filter-tabs">
            <button
              v-for="opt in GRANULARITY_OPTIONS"
              :key="opt.id"
              type="button"
              class="filter-tab"
              :class="{ active: granularity === opt.id }"
              @click="granularity = opt.id"
            >{{ opt.label }}</button>
          </div>
        </div>
        <UsageCostTrendChart
          :key="`${selectedProviderId ?? 'all'}-${granularity}-cost-trend`"
          :items="summary.daily"
        />
      </div>
    </template>

    <template v-if="!isProviderDetail && usagePanelMode === 'overview'">
      <!-- ── Provider 维度 ── -->
      <div class="usage-section-label">Provider 维度</div>

      <div class="usage-charts">
        <div class="panel">
          <div class="panel-title">Provider 预估花费</div>
          <p class="usage-scope-text provider-cost-note">
            点击条目可查看该 Provider 的使用详情。
            <template v-if="hasPartialUnknown">
              仅统计已配置单价的请求；各 Provider 若有未计价请求会在明细中标注。
            </template>
          </p>
          <UsageCostBarChart
            :items="providerCostItems"
            selectable
            :selected-key="selectedProviderId"
            @select="selectProviderFromChart"
          />
        </div>
      </div>

      <div class="grid-2 usage-charts">
        <div class="panel">
          <div class="panel-title">Provider Token 分布</div>
          <UsageDonutChart :items="providerCostItems" />
        </div>
        <div class="panel">
          <div class="panel-title">Provider 花费占比</div>
          <UsageDonutChart
            :items="providerCostItems"
            metric="estimated_cost_usd"
            empty-text="暂无已定价 Provider 花费"
          />
        </div>
      </div>
    </template>

    <!-- ════════════════════════════════════════════ -->
    <!--  S 级：分析面板                               -->
    <!-- ════════════════════════════════════════════ -->
    <template v-if="usagePanelMode === 'analysis'">

      <!-- ── 缓存分析 ── -->
      <div v-if="cacheData" class="panel">
        <div class="panel-title">缓存分析</div>
        <div class="grid-4 analysis-metrics">
          <div class="metric">
            <div class="metric-val" :class="cacheData.overall_hit_rate > 30 ? 'val-green' : 'val-amber'">
              {{ formatPercent(cacheData.overall_hit_rate) }}
            </div>
            <div class="metric-label">缓存命中率</div>
          </div>
          <div class="metric">
            <div class="metric-val val-green">{{ formatTokensShort(cacheData.net_saved_tokens) }}</div>
            <div class="metric-label">净节省 Token</div>
          </div>
          <div class="metric">
            <div class="metric-val val-green">${{ cacheData.estimated_savings_usd.toFixed(2) }}</div>
            <div class="metric-label">节省金额</div>
          </div>
          <div class="metric">
            <div class="metric-val">${{ cacheData.cache_read_cost.toFixed(2) }}</div>
            <div class="metric-label">缓存读取花费</div>
          </div>
        </div>

        <!-- 按模型缓存命中率 -->
        <div v-if="cacheData.by_model.length" class="analysis-subsection">
          <div class="analysis-subtitle">按模型缓存命中率排名</div>
          <div class="table-scroll">
          <table>
            <thead>
              <tr><th>模型</th><th>命中率</th><th>缓存读</th><th>缓存写</th><th>非缓存输入</th><th>请求数</th></tr>
            </thead>
            <tbody>
              <tr v-for="item in cacheData.by_model" :key="item.key">
                <td>{{ item.label }}</td>
                <td><span class="badge" :class="item.hit_rate > 30 ? 'ok' : 'warn'">{{ formatPercent(item.hit_rate) }}</span></td>
                <td>{{ formatTokensShort(item.cache_read_tokens) }}</td>
                <td>{{ formatTokensShort(item.cache_write_tokens) }}</td>
                <td>{{ formatTokensShort(item.non_cache_input) }}</td>
                <td>{{ item.request_count }}</td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>

        <!-- 按 Provider 缓存命中率 -->
        <div v-if="cacheData.by_provider.length" class="analysis-subsection">
          <div class="analysis-subtitle">按 Provider 缓存命中率排名</div>
          <div class="table-scroll">
          <table>
            <thead>
              <tr><th>Provider</th><th>命中率</th><th>缓存读</th><th>缓存写</th><th>非缓存输入</th><th>请求数</th></tr>
            </thead>
            <tbody>
              <tr v-for="item in cacheData.by_provider" :key="item.key">
                <td>{{ item.label }}</td>
                <td><span class="badge" :class="item.hit_rate > 30 ? 'ok' : 'warn'">{{ formatPercent(item.hit_rate) }}</span></td>
                <td>{{ formatTokensShort(item.cache_read_tokens) }}</td>
                <td>{{ formatTokensShort(item.cache_write_tokens) }}</td>
                <td>{{ formatTokensShort(item.non_cache_input) }}</td>
                <td>{{ item.request_count }}</td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>

        <!-- 每日缓存命中率趋势 -->
        <div v-if="cacheData.daily_trend.length" class="analysis-subsection">
          <div class="analysis-subtitle">每日缓存命中率趋势</div>
          <UsageCacheTrendChart :items="cacheData.daily_trend" />
        </div>

        <p v-else class="analysis-empty">当前范围内无缓存相关数据。</p>
      </div>
      <div v-else class="panel">
        <div class="panel-title">缓存分析</div>
        <p class="analysis-empty">暂无数据</p>
      </div>

      <!-- ── 错误分析 ── -->
      <div v-if="errorData" class="panel">
        <div class="panel-title">错误分析</div>
        <div class="grid-4 analysis-metrics">
          <div class="metric">
            <div class="metric-val" :class="errorData.success_rate > 95 ? 'val-green' : 'val-rose'">
              {{ formatPercent(errorData.success_rate) }}
            </div>
            <div class="metric-label">成功率</div>
          </div>
          <div class="metric">
            <div class="metric-val" :class="errorData.error_rate < 5 ? 'val-green' : 'val-rose'">
              {{ formatPercent(errorData.error_rate) }}
            </div>
            <div class="metric-label">错误率</div>
          </div>
          <div class="metric">
            <div class="metric-val">{{ formatPercent(errorData.partial_rate) }}</div>
            <div class="metric-label">部分失败率</div>
          </div>
          <div class="metric">
            <div class="metric-val">{{ summary?.totals.request_count ?? 0 }}</div>
            <div class="metric-label">总请求数</div>
          </div>
        </div>

        <!-- 错误类型分布 -->
        <div v-if="errorData.by_kind.length" class="analysis-subsection">
          <div class="analysis-subtitle">错误类型分布</div>
          <div class="table-scroll">
          <table>
            <thead>
              <tr><th>层级</th><th>错误类型</th><th>次数</th><th>占比</th></tr>
            </thead>
            <tbody>
              <tr v-for="item in errorData.by_kind" :key="item.layer + item.kind">
                <td>
                  <span class="badge" :class="item.layer === 'gateway' ? 'warn' : (item.layer === 'upstream' ? 'err' : 'info')">
                    {{ item.layer === 'gateway' ? 'Gateway' : (item.layer === 'upstream' ? '上游' : '客户端') }}
                  </span>
                </td>
                <td>{{ item.kind }}</td>
                <td>{{ item.count }}</td>
                <td>{{ formatPercent(item.percentage) }}</td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>
        <p v-else class="analysis-empty">当前范围内无错误。</p>

        <!-- 按 Provider 错误率 -->
        <div v-if="errorData.by_provider.length" class="analysis-subsection">
          <div class="analysis-subtitle">按 Provider 错误率</div>
          <div class="table-scroll">
          <table>
            <thead>
              <tr><th>Provider</th><th>请求数</th><th>错误数</th><th>错误率</th></tr>
            </thead>
            <tbody>
              <tr v-for="item in errorData.by_provider" :key="item.provider_id">
                <td>{{ item.provider_name }}</td>
                <td>{{ item.request_count }}</td>
                <td :class="item.error_count > 0 ? 'val-rose' : ''">{{ item.error_count }}</td>
                <td>
                  <span v-if="item.error_rate > 0" class="badge err">{{ formatPercent(item.error_rate) }}</span>
                  <span v-else class="badge ok">0%</span>
                </td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>

        <!-- 每日成功率趋势 -->
        <div v-if="errorData.daily_trend.length" class="analysis-subsection">
          <div class="analysis-subtitle">每日成功率趋势</div>
          <UsageSuccessTrendChart :items="errorData.daily_trend" />
        </div>
      </div>
      <div v-else class="panel">
        <div class="panel-title">错误分析</div>
        <p class="analysis-empty">暂无数据</p>
      </div>

      <!-- ── 成本异常 ── -->
      <div v-if="costAnomalyData" class="panel">
        <div class="panel-title">成本异常</div>
        <div class="grid-4 analysis-metrics">
          <div class="metric">
            <div class="metric-val">${{ costAnomalyData.avg_daily_cost.toFixed(2) }}</div>
            <div class="metric-label">日均花费</div>
          </div>
          <div class="metric">
            <div class="metric-val" :class="(costAnomalyData.day_over_day_change ?? 0) > 20 ? 'val-rose' : ((costAnomalyData.day_over_day_change ?? 0) < -10 ? 'val-green' : '')">
              {{ costAnomalyData.day_over_day_change != null ? (costAnomalyData.day_over_day_change > 0 ? '+' : '') + costAnomalyData.day_over_day_change.toFixed(1) + '%' : '—' }}
            </div>
            <div class="metric-label">日环比</div>
          </div>
          <div class="metric">
            <div class="metric-val" :class="(costAnomalyData.week_over_week_change ?? 0) > 20 ? 'val-rose' : ((costAnomalyData.week_over_week_change ?? 0) < -10 ? 'val-green' : '')">
              {{ costAnomalyData.week_over_week_change != null ? (costAnomalyData.week_over_week_change > 0 ? '+' : '') + costAnomalyData.week_over_week_change.toFixed(1) + '%' : '—' }}
            </div>
            <div class="metric-label">周同比</div>
          </div>
          <div class="metric">
            <div class="metric-val" :class="anomalyCount > 0 ? 'val-rose' : 'val-green'">
              {{ anomalyCount > 0 ? anomalyCount + ' 天' : '无' }}
            </div>
            <div class="metric-label">异常天数</div>
          </div>
        </div>

        <!-- 异常日明细 -->
        <div v-if="anomalyCount > 0" class="analysis-subsection">
          <div class="analysis-subtitle">花费突增日</div>
          <div class="table-scroll">
          <table>
            <thead>
              <tr><th>日期</th><th>花费</th><th>基线均值</th><th>偏差</th></tr>
            </thead>
            <tbody>
              <tr v-for="day in costAnomalyData.anomaly_days.filter(d => d.is_spike)" :key="day.date">
                <td>{{ day.date }}</td>
                <td class="val-rose">${{ day.cost.toFixed(2) }}</td>
                <td>${{ (day.baseline_avg ?? 0).toFixed(2) }}</td>
                <td><span class="badge err">{{ day.deviation_percent != null ? '+' + day.deviation_percent.toFixed(0) + '%' : '—' }}</span></td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>
      </div>
      <div v-else class="panel">
        <div class="panel-title">成本异常</div>
        <p class="analysis-empty">暂无数据</p>
      </div>

      <!-- ── 会话分析 ── -->
      <div v-if="sessionCacheAnalysis.count > 0 || sessionCostLeaders.length > 0" class="panel">
        <div class="panel-title">会话分析</div>

        <!-- 缓存命中率 TOP -->
        <div v-if="sessionCacheAnalysis.top.length" class="analysis-subsection">
          <div class="analysis-subtitle">缓存命中率最高</div>
          <div class="table-scroll">
          <table class="analysis-table">
            <thead>
              <tr><th>会话</th><th>请求数</th><th>缓存命中率</th><th>花费</th></tr>
            </thead>
            <tbody>
              <tr
                v-for="r in sessionCacheAnalysis.top"
                :key="r.item.key"
                class="analysis-row-clickable"
                @click="openSessionLogs(r.item)"
              >
                <td class="analysis-name">{{ r.item.label }}</td>
                <td class="num">{{ r.item.request_count }}</td>
                <td><span class="badge ok">{{ formatPercent(r.hitRate) }}</span></td>
                <td class="num">{{ formatCost(r.item.estimated_cost_usd) }}</td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>

        <!-- 缓存命中率最低 -->
        <div v-if="sessionCacheAnalysis.bottom.length" class="analysis-subsection">
          <div class="analysis-subtitle">缓存命中率最低</div>
          <div class="table-scroll">
          <table class="analysis-table">
            <thead>
              <tr><th>会话</th><th>请求数</th><th>缓存命中率</th><th>花费</th></tr>
            </thead>
            <tbody>
              <tr
                v-for="r in sessionCacheAnalysis.bottom"
                :key="r.item.key"
                class="analysis-row-clickable"
                @click="openSessionLogs(r.item)"
              >
                <td class="analysis-name">{{ r.item.label }}</td>
                <td class="num">{{ r.item.request_count }}</td>
                <td><span class="badge" :class="(r.hitRate ?? 0) > 0 ? 'warn' : 'err'">{{ formatPercent(r.hitRate) }}</span></td>
                <td class="num">{{ formatCost(r.item.estimated_cost_usd) }}</td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>

        <!-- 开销最高 -->
        <div v-if="sessionCostLeaders.length" class="analysis-subsection">
          <div class="analysis-subtitle">预估花费最高</div>
          <div class="table-scroll">
          <table class="analysis-table">
            <thead>
              <tr><th>会话</th><th>请求数</th><th>Token</th><th>花费</th></tr>
            </thead>
            <tbody>
              <tr
                v-for="item in sessionCostLeaders"
                :key="item.key"
                class="analysis-row-clickable"
                @click="openSessionLogs(item)"
              >
                <td class="analysis-name">{{ item.label }}</td>
                <td class="num">{{ item.request_count }}</td>
                <td class="num">{{ formatTokens(item.total_tokens) }}</td>
                <td class="num cost">{{ formatCost(item.estimated_cost_usd) }}</td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>

        <p v-if="sessionCacheAnalysis.count === 0 && sessionCostLeaders.length === 0" class="analysis-empty">当前范围内无会话数据。</p>
      </div>

      <!-- ── 对话分析 ── -->
      <div v-if="conversationCacheAnalysis.count > 0 || conversationCostLeaders.length > 0" class="panel">
        <div class="panel-title">对话分析</div>

        <!-- 缓存命中率 TOP -->
        <div v-if="conversationCacheAnalysis.top.length" class="analysis-subsection">
          <div class="analysis-subtitle">缓存命中率最高</div>
          <div class="table-scroll">
          <table class="analysis-table">
            <thead>
              <tr><th>对话</th><th>请求数</th><th>缓存命中率</th><th>花费</th></tr>
            </thead>
            <tbody>
              <tr
                v-for="r in conversationCacheAnalysis.top"
                :key="r.item.key"
                class="analysis-row-clickable"
                @click="openConversationLogs(r.item)"
              >
                <td class="analysis-name">{{ r.item.label }}</td>
                <td class="num">{{ r.item.request_count }}</td>
                <td><span class="badge ok">{{ formatPercent(r.hitRate) }}</span></td>
                <td class="num">{{ formatCost(r.item.estimated_cost_usd) }}</td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>

        <!-- 缓存命中率最低 -->
        <div v-if="conversationCacheAnalysis.bottom.length" class="analysis-subsection">
          <div class="analysis-subtitle">缓存命中率最低</div>
          <div class="table-scroll">
          <table class="analysis-table">
            <thead>
              <tr><th>对话</th><th>请求数</th><th>缓存命中率</th><th>花费</th></tr>
            </thead>
            <tbody>
              <tr
                v-for="r in conversationCacheAnalysis.bottom"
                :key="r.item.key"
                class="analysis-row-clickable"
                @click="openConversationLogs(r.item)"
              >
                <td class="analysis-name">{{ r.item.label }}</td>
                <td class="num">{{ r.item.request_count }}</td>
                <td><span class="badge" :class="(r.hitRate ?? 0) > 0 ? 'warn' : 'err'">{{ formatPercent(r.hitRate) }}</span></td>
                <td class="num">{{ formatCost(r.item.estimated_cost_usd) }}</td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>

        <!-- 开销最高 -->
        <div v-if="conversationCostLeaders.length" class="analysis-subsection">
          <div class="analysis-subtitle">预估花费最高</div>
          <div class="table-scroll">
          <table class="analysis-table">
            <thead>
              <tr><th>对话</th><th>请求数</th><th>Token</th><th>花费</th></tr>
            </thead>
            <tbody>
              <tr
                v-for="item in conversationCostLeaders"
                :key="item.key"
                class="analysis-row-clickable"
                @click="openConversationLogs(item)"
              >
                <td class="analysis-name">{{ item.label }}</td>
                <td class="num">{{ item.request_count }}</td>
                <td class="num">{{ formatTokens(item.total_tokens) }}</td>
                <td class="num cost">{{ formatCost(item.estimated_cost_usd) }}</td>
              </tr>
            </tbody>
          </table>
          </div>
        </div>

        <p v-if="conversationCacheAnalysis.count === 0 && conversationCostLeaders.length === 0" class="analysis-empty">当前范围内无对话数据。</p>
      </div>
    </template>

    <template v-if="usagePanelMode === 'overview'">
      <!-- ── Model 维度 ── -->
      <div class="usage-section-label">Model 维度</div>

      <div class="grid-2 usage-charts">
        <div class="panel">
          <div class="panel-title">模型 Token 用量</div>
          <UsageStackedBarChart
            :key="`${selectedProviderId ?? 'all'}-model-stacked`"
            :items="modelTokenItems"
          />
        </div>
        <div class="panel">
          <div class="panel-title">模型费用</div>
          <UsageCostBarChart
            :key="`${selectedProviderId ?? 'all'}-model-cost-bar`"
            :items="modelTokenItems"
            :max-items="8"
            empty-text="暂无已定价模型花费"
          />
        </div>
      </div>

      <div class="grid-2 usage-charts">
        <div class="panel">
          <div class="panel-title">模型 Token 分布</div>
          <UsageDonutChart
            :key="`${selectedProviderId ?? 'all'}-model-donut`"
            :items="modelTokenItems"
          />
        </div>
        <div class="panel">
          <div class="panel-title">模型费用占比</div>
          <UsageDonutChart
            :key="`${selectedProviderId ?? 'all'}-model-cost`"
            :items="modelTokenItems"
            metric="estimated_cost_usd"
            empty-text="暂无已定价模型花费"
          />
        </div>
      </div>

      <!-- ── Token 构成 ── -->
      <div class="panel">
        <div class="panel-title">{{ trendTitle }} · Token 构成</div>
        <UsageDailyChart :key="`${selectedProviderId ?? 'all'}-${granularity}-daily`" :items="summary.daily" />
      </div>

      <div class="grid-2 usage-charts">
        <div class="panel">
          <div class="panel-title">Client 请求量</div>
          <UsageCostBarChart
            :key="`${selectedProviderId ?? 'all'}-client-bar`"
            :items="summary.by_client"
            metric="request_count"
            :max-items="8"
            empty-text="暂无 Client 请求数据"
          />
        </div>
        <div class="panel">
          <div class="panel-title">Client 分布</div>
          <UsageDonutChart
            :key="`${selectedProviderId ?? 'all'}-client`"
            :items="summary.by_client"
            metric="request_count"
          />
        </div>
      </div>
    </template>
    </template>
  </template>

  <div v-else class="empty">暂无数据</div>
</template>

<style scoped>
.usage-toolbar {
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin-bottom: 16px;
  padding-top: 12px;
  padding-bottom: 12px;
}

.toolbar-row {
  display: flex;
  flex-wrap: wrap;
  gap: 10px 12px;
  align-items: flex-start;
}

.toolbar-divider {
  padding-top: 10px;
  border-top: 1px solid var(--border);
}

.toolbar-label {
  flex: 0 0 56px;
  padding-top: 6px;
  font-size: 0.78rem;
  font-weight: 500;
  letter-spacing: 0.02em;
  color: var(--text-dim);
  text-transform: uppercase;
}

.toolbar-controls {
  display: flex;
  flex: 1;
  flex-wrap: wrap;
  gap: 10px 12px;
  align-items: center;
  min-width: 0;
}

.panel-title-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 12px;
}

.panel-title-row .panel-title {
  margin-bottom: 0;
}

.filter-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.filter-tab {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  border: 1px solid var(--border);
  background: var(--bg-elevated);
  color: var(--text-muted);
  border-radius: 999px;
  padding: 5px 12px;
  font-size: 0.82rem;
  cursor: pointer;
  transition:
    background 0.15s ease,
    color 0.15s ease,
    border-color 0.15s ease;
}

.filter-tab:hover {
  color: var(--text);
  border-color: color-mix(in srgb, var(--accent) 35%, var(--border));
}

.filter-tab.active {
  background: color-mix(in srgb, var(--accent) 16%, var(--bg-elevated));
  border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  color: var(--text);
}

.provider-select {
  flex: 1 1 150px;
  min-width: 120px;
  max-width: 240px;
}

.preset-select {
  flex: 0 0 120px;
  width: 120px;
}

.custom-range-picker {
  flex: 1 1 200px;
  max-width: 320px;
  min-width: 180px;
}

@media (min-width: 900px) {
  .usage-toolbar {
    flex-direction: row;
    align-items: flex-start;
    gap: 0;
  }

  .toolbar-row {
    flex: 1;
    min-width: 0;
  }

  .toolbar-divider {
    flex: 1.2;
    padding-top: 0;
    padding-left: 16px;
    border-top: none;
    border-left: 1px solid var(--border);
  }

  .toolbar-row-provider {
    flex: 1;
    min-width: 0;
  }

  .toolbar-row-provider .toolbar-controls {
    flex-wrap: wrap;
    align-items: center;
  }
}

@media (max-width: 960px) {
  .provider-select {
    flex: 1 1 100%;
    width: 100%;
    max-width: none;
  }
}

.usage-metrics-top {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(140px, 1fr));
  gap: 14px;
  margin-bottom: 0;
}

.usage-scope {
  margin-bottom: 16px;
}

.usage-scope-grid {
  margin-top: 10px;
}

.usage-scope-text {
  margin: 0 0 6px;
  color: var(--text-muted);
  font-size: 0.88rem;
}

.usage-scope-text:last-child {
  margin-bottom: 0;
}

.provider-cost-note {
  margin: 0 0 12px;
}

.usage-scope-note {
  color: var(--text-dim);
  font-size: 0.82rem;
}

.usage-charts {
  margin-top: 16px;
}

.panel-title-help {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  margin-left: 4px;
  font-size: 0.7rem;
  font-weight: 600;
  color: var(--text-dim);
  border: 1px solid var(--border);
  border-radius: 50%;
  cursor: help;
  vertical-align: middle;
  line-height: 1;
  user-select: none;
}

.help-tooltip-content {
  white-space: normal;
  line-height: 1.6;
}

/* ── S 级分析面板样式 ── */

.analysis-metrics {
  margin-bottom: 16px;
}

.analysis-subsection {
  margin-top: 16px;
  padding-top: 14px;
  border-top: 1px solid var(--border-subtle);
}

.analysis-subtitle {
  font-size: 0.82rem;
  font-weight: 600;
  color: var(--text-muted);
  margin-bottom: 10px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.analysis-empty {
  color: var(--text-dim);
  font-size: 0.84rem;
  margin: 8px 0;
}

.val-green {
  color: var(--green, #2ecc71) !important;
}

.val-amber {
  color: var(--amber, #f39c12) !important;
}

.val-rose {
  color: var(--rose, #e74c3c) !important;
}

/* 趋势图网格 */
.grid-4 {
  display: grid;
  grid-template-columns: repeat(auto-fit, minmax(120px, 1fr));
  gap: 10px;
}

.badge.info {
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 30%, transparent);
  background: color-mix(in srgb, var(--accent) 10%, transparent);
}

.badge.warn {
  color: var(--amber);
  border-color: color-mix(in srgb, var(--amber) 30%, transparent);
  background: color-mix(in srgb, var(--amber) 10%, transparent);
}

/* ── 维度分区标签 ── */

.usage-section-label {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 24px;
  margin-bottom: 8px;
  padding-bottom: 6px;
  font-size: 0.82rem;
  font-weight: 700;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--text-muted);
  border-bottom: 1px solid var(--border-subtle);
}

.usage-section-label:first-child {
  margin-top: 0;
}

/* ── 分析子表格 ── */

.analysis-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.84rem;
}

.analysis-table th,
.analysis-table td {
  padding: 8px 10px;
  border-bottom: 1px solid var(--border);
  text-align: left;
  vertical-align: middle;
  white-space: nowrap;
}

.analysis-table th {
  font-size: 0.72rem;
  font-weight: 500;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--text-dim);
}

.analysis-table td {
  color: var(--text-muted);
}

.analysis-table .num {
  text-align: right;
  font-family: var(--mono);
  font-size: 0.82rem;
}

.analysis-table .cost {
  color: var(--text);
  font-weight: 600;
}

.analysis-name {
  color: var(--text);
  font-weight: 500;
  max-width: 200px;
  overflow: hidden;
  text-overflow: ellipsis;
}

.analysis-row-clickable {
  cursor: pointer;
}

.analysis-row-clickable:hover td {
  background: color-mix(in srgb, var(--accent) 8%, transparent);
}
</style>
