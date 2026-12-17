<script setup lang="ts">
import AppIcon from "../components/AppIcon.vue";
import { computed, defineAsyncComponent, ref, watch } from "vue";
import { NDatePicker, NSelect } from "naive-ui";
import { api } from "../api";
import EChart from "../components/usage/EChart.vue";
import { formatCost, formatTokens } from "../components/usage/chartUtils";
import {
  USAGE_RANGE_PRESETS,
  resolveUsageRange,
  defaultCustomRange,
  type UsageRangePreset,
} from "../components/usage/usageRange";
import { useNavigation } from "../composables/useNavigation";
import { useChartTheme } from "../composables/useChartTheme";
import { useDebouncedGatewayRefresh } from "../composables/useDebouncedGatewayRefresh";
import type { Provider, UsageSummary, UsageBreakdown } from "../types";
const Diagnostics = defineAsyncComponent(
  () => import("./UsageDiagnosticsView.vue"),
);
const advanced = ref(false),
  loading = ref(false),
  error = ref("");
const summary = ref<UsageSummary | null>(null),
  providers = ref<Provider[]>([]);
const period = ref<UsageRangePreset>("today"),
  custom = ref<[number, number] | null>(null),
  provider = ref<string | null>(null);
const metric = ref<"requests" | "tokens" | "cost">("requests");
const dimension = ref<"by_provider" | "by_model" | "by_client">("by_provider");
const range = computed(() => resolveUsageRange(period.value, custom.value));
const nav = useNavigation();
const { series, baseOption } = useChartTheme();
let sequence = 0;
const totals = computed(() => summary.value?.totals);
const successRate = computed(
  () =>
    summary.value?.error_analysis?.success_rate ??
    (totals.value?.ok_count != null && totals.value.request_count
      ? (totals.value.ok_count / totals.value.request_count) * 100
      : null),
);
const rows = computed(() => summary.value?.[dimension.value] ?? []);
const channelName = (id: string) =>
  providers.value.find((p) => p.id === id)?.name ?? id;
const granular = computed(() =>
  period.value === "today" || period.value === "day" ? "hourly" : "daily",
);
const chart = computed(() => {
  const entries = [...(summary.value?.daily ?? [])].sort((a, b) =>
      a.date.localeCompare(b.date),
    ),
    key =
      metric.value === "requests"
        ? "request_count"
        : metric.value === "tokens"
          ? "total_tokens"
          : "estimated_cost_usd";
  return {
    animation: false,
    tooltip: { ...baseOption.value.tooltip, trigger: "axis" },
    grid: { left: 55, right: 20, top: 20, bottom: 32 },
    xAxis: {
      type: "category",
      data: entries.map((e) => e.date),
      axisLabel: {
        color: baseOption.value.textStyle.color,
        formatter: (v: string) =>
          v.includes("T") ? v.slice(11, 16) : v.slice(5),
      },
    },
    yAxis: {
      type: "value",
      axisLabel: { color: baseOption.value.textStyle.color },
      splitLine: {
        lineStyle: {
          color: baseOption.value.categoryAxis.axisLine.lineStyle.color,
        },
      },
    },
    series: [
      {
        type: "line",
        name:
          metric.value === "requests"
            ? "请求数"
            : metric.value === "tokens"
              ? "Token"
              : "费用（USD）",
        data: entries.map((e) => e[key]),
        smooth: 0.2,
        symbol: "circle",
        symbolSize: 5,
        itemStyle: { color: series.value.requests },
        lineStyle: { width: 2 },
        areaStyle: { opacity: 0.08 },
      },
    ],
  };
});
async function refresh() {
  const seq = ++sequence;
  if (period.value === "custom" && !custom.value) {
    summary.value = null;
    loading.value = false;
    error.value = "";
    return;
  }
  loading.value = true;
  error.value = "";
  try {
    const [data, channels] = await Promise.all([
      api.getUsageSummary({
        ...range.value,
        provider_id: provider.value,
        granularity: granular.value,
      }),
      api.listProviders(),
    ]);
    if (seq === sequence) {
      summary.value = data;
      providers.value = channels;
    }
  } catch (e) {
    if (seq === sequence) error.value = String(e);
  } finally {
    if (seq === sequence) loading.value = false;
  }
}
function choosePeriod(value: UsageRangePreset) {
  if (value === "custom" && !custom.value) custom.value = defaultCustomRange();
  period.value = value;
}
function openRequests(row?: UsageBreakdown, failed = false) {
  nav.openLogs({
    ...range.value,
    provider_id:
      dimension.value === "by_provider" && row ? row.key : provider.value,
    client: dimension.value === "by_client" ? row?.key : null,
    search: dimension.value === "by_model" ? row?.key : null,
    outcome: failed ? "failed" : null,
    label: row
      ? dimension.value === "by_provider"
        ? channelName(row.key)
        : row.label
      : "当前用量范围",
    source: "usage",
  });
}
watch([period, custom, provider], refresh);
useDebouncedGatewayRefresh(refresh);
</script>
<template>
  <div v-if="advanced" class="workbench-page">
    <div class="workbench-heading">
      <button class="workbench-link" @click="advanced = false">
        ‹ 返回用量总览
      </button>
    </div>
    <Diagnostics />
  </div>
  <div v-else class="workbench-page usage-overview">
    <div class="workbench-toolbar">
      <strong>用量总览</strong
      ><NSelect
        :value="period"
        :options="
          USAGE_RANGE_PRESETS.map((p) => ({ label: p.label, value: p.id }))
        "
        aria-label="用量时间范围"
        @update:value="choosePeriod"
      /><NDatePicker
        v-if="period === 'custom'"
        v-model:value="custom"
        type="daterange"
        aria-label="自定义时间范围"
      /><NSelect
        v-model:value="provider"
        :options="providers.map((p) => ({ label: p.name, value: p.id }))"
        clearable
        placeholder="全部渠道"
        aria-label="用量渠道"
      /><button class="workbench-link usage-advanced" @click="advanced = true">
        缓存、质量与会话分析 →
      </button>
    </div>
    <div v-if="error" class="workbench-error" role="alert">
      {{ error }}<button class="btn btn-sm" @click="refresh">重试</button>
    </div>
    <div v-if="loading && !summary" class="workbench-empty">加载中…</div>
    <template v-if="summary && totals">
      <div class="usage-metrics">
        <article class="workbench-surface">
          <small><AppIcon name="logs" :size="16" />请求总数</small
          ><strong
            >{{ totals.request_count.toLocaleString() }}<span>次</span></strong
          >
          <p>{{ summary.by_client.length }} 个客户端</p>
        </article>
        <article class="workbench-surface">
          <small><AppIcon name="pulse" :size="16" />请求成功率</small
          ><strong
            >{{ successRate == null ? "—" : successRate.toFixed(1)
            }}<span v-if="successRate != null">%</span></strong
          >
          <p>
            <span>{{ totals.error_count ?? "—" }} 次失败</span
            ><button
              class="workbench-link"
              @click="openRequests(undefined, true)"
            >
              查看异常 ↗
            </button>
          </p>
        </article>
        <article class="workbench-surface">
          <small><AppIcon name="chart" :size="16" />Token 用量</small
          ><strong>{{ formatTokens(totals.total_tokens) }}</strong>
          <p>
            输入 {{ formatTokens(totals.input_tokens) }} · 输出
            {{ formatTokens(totals.output_tokens) }}
          </p>
        </article>
        <article class="workbench-surface">
          <small><AppIcon name="layers" :size="16" />预估费用</small
          ><strong>{{ formatCost(totals.estimated_cost_usd) }}</strong>
          <p>
            {{
              totals.unpriced_request_count
                ? `${totals.unpriced_request_count} 次请求未计价`
                : "已配置单价的请求"
            }}
            · USD
          </p>
        </article>
      </div>
      <div class="usage-middle">
        <section class="workbench-surface usage-chart">
          <div class="workbench-heading">
            <h3>
              用量趋势
              <span>{{ granular === "hourly" ? "按小时" : "按日" }}</span>
            </h3>
            <div class="category-tabs">
              <button
                v-for="m in [
                  { id: 'requests', name: '请求数' },
                  { id: 'tokens', name: 'Token' },
                  { id: 'cost', name: '费用' },
                ] as const"
                :key="m.id"
                :class="{ active: metric === m.id }"
                :aria-pressed="metric === m.id"
                @click="metric = m.id"
              >
                {{ m.name }}
              </button>
            </div>
          </div>
          <EChart :option="chart" :height="230" />
        </section>
        <section class="workbench-surface channel-status">
          <div class="workbench-heading">
            <h3>渠道状态</h3>
            <button class="workbench-link" @click="nav.navigate('providers')">
              管理渠道 →
            </button>
          </div>
          <div v-for="p in providers" :key="p.id" class="channel-status-row">
            <span
              ><strong>{{ p.name }}</strong
              ><small>{{ p.base_url }}</small></span
            ><i class="badge" :class="p.enabled && p.has_api_key ? 'ok' : ''">{{
              !p.enabled ? "已停用" : p.has_api_key ? "已配置" : "缺少凭证"
            }}</i>
          </div>
          <p v-if="!providers.length" class="workbench-empty">暂无渠道</p>
        </section>
      </div>
      <section class="workbench-surface usage-breakdown">
        <div class="workbench-heading">
          <h3>
            {{
              dimension === "by_provider"
                ? "渠道"
                : dimension === "by_model"
                  ? "模型"
                  : "客户端"
            }}用量明细
          </h3>
          <div class="category-tabs">
            <button
              v-for="d in [
                { id: 'by_provider', name: '渠道' },
                { id: 'by_model', name: '模型' },
                { id: 'by_client', name: '客户端' },
              ] as const"
              :key="d.id"
              :class="{ active: dimension === d.id }"
              @click="dimension = d.id"
            >
              {{ d.name }}
            </button>
          </div>
        </div>
        <div class="table-scroll">
          <table>
            <thead>
              <tr>
                <th>
                  {{
                    dimension === "by_provider"
                      ? "上游渠道"
                      : dimension === "by_model"
                        ? "模型"
                        : "客户端"
                  }}
                </th>
                <th class="numeric">请求数</th>
                <th class="numeric">Token 用量</th>
                <th>费用占比</th>
                <th class="numeric">预估费用</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="row in rows" :key="row.key">
                <td>
                  <strong>{{
                    dimension === "by_provider"
                      ? channelName(row.key)
                      : row.label
                  }}</strong>
                </td>
                <td class="numeric">
                  {{ row.request_count.toLocaleString() }}
                </td>
                <td class="numeric">{{ row.total_tokens.toLocaleString() }}</td>
                <td>
                  <div class="usage-cost-bar">
                    <i
                      :style="{
                        width: `${Math.min(100, (row.estimated_cost_usd / Math.max(totals.estimated_cost_usd, 0.0001)) * 100)}%`,
                      }"
                    />
                  </div>
                </td>
                <td class="numeric">
                  {{ formatCost(row.estimated_cost_usd) }}
                </td>
                <td>
                  <button class="workbench-link" @click="openRequests(row)">
                    查看请求 →
                  </button>
                </td>
              </tr>
            </tbody>
          </table>
        </div>
        <div v-if="!rows.length" class="workbench-empty">当前范围暂无用量</div>
      </section>
    </template>
    <p v-else-if="!loading && !error" class="workbench-empty">请选择时间范围</p>
  </div>
</template>
<style scoped>
.usage-overview {
  flex: none;
}
.usage-advanced {
  margin-left: auto;
}
.usage-metrics {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 12px;
}
.usage-metrics article {
  padding: 18px;
}
.usage-metrics small {
  display: flex; align-items: center; gap: 7px;
  font-size: 12px;
  color: var(--text-muted);
}
.usage-metrics strong {
  display: block;
  font-size: clamp(23px, 2.2vw, 28px);
  font-variant-numeric: tabular-nums;
  overflow-wrap: anywhere;
  line-height: 1.6;
  font-weight: 600;
}
.usage-metrics strong span {
  font-size: 13px;
  color: var(--text-muted);
  margin-left: 6px;
}
.usage-metrics small svg { color: var(--text-muted); }
.usage-metrics p {
  flex-wrap: wrap;
  display: flex;
  justify-content: space-between;
  gap: 8px;
  font-size: 11px;
  color: var(--text-muted);
}
.usage-middle {
  display: grid;
  grid-template-columns: minmax(0, 2fr) minmax(270px, 1fr);
  gap: 14px;
}
.usage-chart,
.channel-status,
.usage-breakdown {
  padding: 18px;
}
.category-tabs {
  margin-bottom: 0;
}
.category-tabs button {
  padding: 5px 10px;
}
.channel-status {
  max-height: 300px;
  overflow: auto;
}
.channel-status-row {
  display: flex;
  align-items: center;
  gap: 12px;
  justify-content: space-between;
  padding: 16px 0;
  border-bottom: 1px solid var(--border);
}
.channel-status-row > span {
  min-width: 0;
}
.channel-status-row strong {
  overflow-wrap: anywhere;
  font-size: 13px;
}
.channel-status-row small {
  display: block;
  font-size: 11px;
  margin-top: 5px;
  color: var(--text-muted);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}
.channel-status-row i {
  font-style: normal;
  white-space: nowrap;
}
.usage-breakdown > .workbench-heading {
  margin-bottom: 14px;
}
.numeric {
  text-align: right;
  font-variant-numeric: tabular-nums;
}
.usage-cost-bar {
  width: 120px;
  height: 5px;
  background: var(--bg-hover);
  border-radius: 3px;
  overflow: hidden;
}
.usage-cost-bar i {
  display: block;
  height: 100%;
  background: var(--ornament);
}
@media (max-width: 1100px) {
  .usage-metrics {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
  .usage-middle {
    grid-template-columns: minmax(0, 1fr);
  }
  .channel-status {
    max-height: 220px;
  }
}
@media (max-width: 600px) {
  .usage-metrics { gap: 8px; }
  .usage-metrics article {
    padding: 12px;
  }
  .usage-metrics strong {
    font-size: 20px;
  }
.usage-metrics p {
  flex-wrap: wrap;
    flex-wrap: wrap;
  }
  .usage-chart,
  .channel-status,
  .usage-breakdown {
    padding: 12px;
  }
}
</style>
