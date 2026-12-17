<script setup lang="ts">
import AppIcon from "../components/AppIcon.vue";
import { computed, onBeforeUnmount, onMounted, ref } from "vue";
import { NDrawer, NDrawerContent, NSpin } from "naive-ui";
import { api } from "../api";
import RequestWireView from "../components/logs/RequestWireView.vue";
import { useAppStore } from "../composables/useAppStore";
import { useDebouncedGatewayRefresh } from "../composables/useDebouncedGatewayRefresh";
import UsageThroughputChart from "../components/usage/UsageThroughputChart.vue";
import { formatDurationMs } from "../utils/formatDuration";
import type {
  RequestLogDetailView,
  RequestLogEntry,
  SelfCheckReport,
  UsageSummary,
  SettingsDiff,
} from "../types";

type IntegrationDiffResult = {
  differences: SettingsDiff[];
  settings_path: string;
};

const store = useAppStore();
const logs = ref<RequestLogEntry[]>([]);
const inspectId = ref<string | null>(null);
const inspectDetail = ref<RequestLogDetailView | null>(null);
const inspectLoading = ref(false);
const inspectError = ref("");
const providerLatency = ref<ProviderLatency[]>([]);
const providerMap = ref<Record<string, string>>({});
const loading = ref(false);
const checking = ref(false);
const includeUpstream = ref(false);
const selfCheck = ref<SelfCheckReport | null>(null);
type ClientId = "claude-code" | "codex";

interface ClientTarget {
  id: ClientId;
  name: string;
  file: string;
  installed: boolean;
  busy: boolean;
  message: string;
}

const clients = ref<ClientTarget[]>([
  {
    id: "claude-code",
    name: "Claude Code",
    file: "~/.claude/settings.json",
    installed: false,
    busy: false,
    message: "",
  },
  {
    id: "codex",
    name: "Codex",
    file: "~/.codex/config.toml",
    installed: false,
    busy: false,
    message: "",
  },
]);
const clientMenuOpen = ref(false);
const installedClientCount = computed(
  () => clients.value.filter((client) => client.installed).length,
);
const clientSummary = computed(() => {
  const installed = installedClientCount.value;
  if (installed === 0) return "接入客户端";
  if (installed === clients.value.length) return "客户端已接入";
  return `${installed}/${clients.value.length} 个客户端已接入`;
});

// 冲突确认弹窗（Claude Code / Codex 共用）
const diffVisible = ref(false);
const diffResult = ref<IntegrationDiffResult | null>(null);
const diffClient = ref<"claude-code" | "codex">("claude-code");
const diffResolving = ref(false);

const diffIntro = computed(() => {
  const client = clients.value.find((item) => item.id === diffClient.value);
  const file = client?.file ?? "本地配置";
  return `写入 ${client?.name ?? "客户端"} 将修改 ${file}。下面这些差异会生效。`;
});

const message = ref("");
const usageSummary = ref<UsageSummary | null>(null);

// ── S 级分析摘要 ──
const todaySummary = ref<UsageSummary | null>(null);

const cacheHitRate = computed(() => {
  const ca = todaySummary.value?.cache_analysis;
  return ca ? `${ca.overall_hit_rate.toFixed(1)}%` : "—";
});

const successRate = computed(() => {
  const ea = todaySummary.value?.error_analysis;
  return ea ? `${ea.success_rate.toFixed(1)}%` : "—";
});

const costAnomalyBadge = computed(() => {
  const ca = todaySummary.value?.cost_anomaly;
  if (!ca) return null;
  const spikes = ca.anomaly_days.filter(d => d.is_spike);
  if (spikes.length > 0) return { text: `${spikes.length} 天异常`, cls: "badge err" };
  if (ca.day_over_day_change != null && ca.day_over_day_change > 20) return { text: `日环比 +${ca.day_over_day_change.toFixed(0)}%`, cls: "badge warn" };
  return null;
});

interface ProviderLatency {
  providerId: string;
  name: string;
  count: number;
  avgConnect: number;
  avgTtft: number;
  avgTotal: number;
}

async function openLog(log: RequestLogEntry) {
  inspectId.value = log.id;
  inspectDetail.value = null;
  inspectError.value = "";
  inspectLoading.value = true;
  try {
    inspectDetail.value = await api.getRequestLogDetail(log.id);
  } catch (err) {
    inspectError.value = err instanceof Error ? err.message : String(err);
  } finally {
    inspectLoading.value = false;
  }
}

function closeLog() {
  inspectId.value = null;
  inspectDetail.value = null;
  inspectError.value = "";
}

function recentStart() {
  const d = new Date();
  d.setHours(d.getHours() - 2, 0, 0, 0);
  return d.toISOString();
}

async function refreshLive() {
  logs.value = (await api.getRequestLogs(8)).data;
  const [usage, today, latency] = await Promise.all([
    api.getUsageSummary({
      start: recentStart(),
      granularity: "minute",
    }),
    api.getUsageSummary({
      start: new Date(
        new Date().getFullYear(),
        new Date().getMonth(),
        new Date().getDate(),
      ).toISOString(),
      granularity: "daily",
    }),
    api.getProviderLatencyStats(recentStart()),
  ]);
  usageSummary.value = usage;
  todaySummary.value = today;
  providerLatency.value = latency.map((item) => ({
    providerId: item.provider_id,
    name: providerMap.value[item.provider_id] ?? item.provider_id,
    count: item.request_count,
    avgConnect: item.avg_connect_ms,
    avgTtft: item.avg_ttft_ms,
    avgTotal: item.avg_total_ms,
  }));
}

async function refresh() {
  await store.refreshGateway();
  const providers = await api.listProviders();
  providerMap.value = Object.fromEntries(providers.map((p) => [p.id, p.name]));
  const [claudeInstalled, codexInstalled] = await Promise.all([
    api.getClaudeCodeIntegrationInstalled(),
    api.getCodexIntegrationInstalled(),
  ]);
  setClientInstalled("claude-code", claudeInstalled);
  setClientInstalled("codex", codexInstalled);
  await refreshLive();
}

function clientById(id: ClientId) {
  return clients.value.find((client) => client.id === id);
}

function setClientInstalled(id: ClientId, installed: boolean) {
  const client = clientById(id);
  if (client) client.installed = installed;
}

async function writeClient(client: ClientTarget) {
  client.busy = true;
  client.message = "";
  try {
    const result =
      client.id === "codex"
        ? await api.installCodexIntegration()
        : await api.installClaudeCodeIntegration();
    if (result.has_conflicts) {
      diffClient.value = client.id;
      diffResult.value = result;
      diffVisible.value = true;
    } else {
      client.installed = result.ok;
      client.message = result.message;
    }
  } catch (err) {
    client.message = String(err);
  } finally {
    client.busy = false;
  }
}

async function confirmDiffInstall() {
  const client = clientById(diffClient.value);
  diffResolving.value = true;
  try {
    const result =
      diffClient.value === "codex"
        ? await api.confirmCodexIntegration()
        : await api.confirmClaudeCodeIntegration();
    if (client) {
      client.installed = result.ok;
      client.message = result.message;
    }
    diffVisible.value = false;
  } catch (err) {
    if (client) client.message = String(err);
  } finally {
    diffResolving.value = false;
    diffResult.value = null;
  }
}

function closeDiff() {
  diffVisible.value = false;
  diffResult.value = null;
}

const kindLabel = (k: string): string => ({
  added: "新增",
  modified: "修改",
  overwritten: "覆盖",
  removed: "移除",
  preserved: "保留",
}[k] ?? k);

function onDocumentClick(event: MouseEvent) {
  const target = event.target;
  if (target instanceof Element && target.closest("[data-client-menu]")) return;
  clientMenuOpen.value = false;
}

function onDocumentKey(event: KeyboardEvent) {
  if (event.key === "Escape") clientMenuOpen.value = false;
}

async function runSelfCheck() {
  checking.value = true;
  message.value = "";
  try {
    selfCheck.value = await api.runGatewaySelfCheck(includeUpstream.value);
    message.value = selfCheck.value.ok ? "自检通过" : "自检发现问题，请查看详情";
  } catch (err) {
    message.value = String(err);
  } finally {
    checking.value = false;
  }
}

async function toggleGateway() {
  loading.value = true;
  message.value = "";
  try {
    if (store.gateway.value.running) {
      await api.stopGateway();
    } else {
      await api.startGateway();
    }
    await store.refreshGateway();
  } catch (err) {
    message.value = String(err);
  } finally {
    loading.value = false;
  }
}

function tokenTooltip(log: RequestLogEntry): string {
  if (log.total_tokens == null) return "";
  const parts = [`总计: ${log.total_tokens.toLocaleString()}`];
  if (log.input_tokens != null) parts.push(`输入: ${log.input_tokens.toLocaleString()}`);
  if (log.output_tokens != null) parts.push(`输出: ${log.output_tokens.toLocaleString()}`);
  if (log.cache_read_tokens) parts.push(`缓存读: ${log.cache_read_tokens.toLocaleString()}`);
  if (log.cache_write_tokens) parts.push(`缓存写: ${log.cache_write_tokens.toLocaleString()}`);
  return parts.join("\n");
}

onMounted(async () => {
  document.addEventListener("click", onDocumentClick);
  document.addEventListener("keydown", onDocumentKey);
  await refresh();
});

onBeforeUnmount(() => {
  document.removeEventListener("click", onDocumentClick);
  document.removeEventListener("keydown", onDocumentKey);
});
useDebouncedGatewayRefresh(refreshLive, 400, { immediate: false });

defineExpose({ refresh });
</script>

<template>
  <div class="panel gateway-panel">
    <div class="gateway-head">
      <div class="gateway-status">
        <div class="panel-title"><AppIcon name="pulse" :size="17" />本地网关</div>
        <div class="gateway-state" :class="store.gateway.value.running ? 'is-on' : 'is-off'">
          {{ store.gateway.value.running ? "运行中" : "已停止" }}
        </div>
        <div v-if="store.gateway.value.running" class="gateway-url">{{ store.gateway.value.url }}</div>
        <div class="gateway-toolbar">
          <div class="btn-row">
            <button
              class="btn"
              :class="store.gateway.value.running ? 'btn-danger' : 'btn-primary'"
              :disabled="loading"
              @click="toggleGateway"
            >
              {{ store.gateway.value.running ? "停止" : "启动" }}
            </button>
            <button class="btn" :disabled="checking" @click="runSelfCheck">
              {{ checking ? "自检中…" : "自检" }}
            </button>
          </div>
          <label class="checkbox-row gateway-check-option">
            <input v-model="includeUpstream" type="checkbox" />
            含上游连通性
          </label>
        </div>
      </div>

      <div class="client-publish" data-client-menu>
        <button
          type="button"
          class="client-publish-btn"
          :aria-expanded="clientMenuOpen"
          @click="clientMenuOpen = !clientMenuOpen"
        >
          {{ clientSummary }}
          <span class="client-publish-caret" :class="{ open: clientMenuOpen }" aria-hidden="true">▾</span>
        </button>
        <div v-if="clientMenuOpen" class="client-menu">
          <p class="client-menu-lead">把当前 Gateway 地址写进本地客户端。地址变了，再对那个客户端更新一次。</p>
          <div v-for="client in clients" :key="client.id" class="client-row">
            <div class="client-copy">
              <div class="client-name">
                {{ client.name }}
                <span v-if="client.installed" class="client-state">已接入</span>
              </div>
              <div class="client-file">{{ client.file }}</div>
              <p v-if="client.message" class="client-message">{{ client.message }}</p>
            </div>
            <button class="btn btn-sm" type="button" :disabled="client.busy" @click="writeClient(client)">
              {{ client.busy ? "写入中…" : client.installed ? "更新地址" : "写入" }}
            </button>
          </div>
        </div>
      </div>
    </div>
    <p v-if="message" class="gateway-note">{{ message }}</p>
    <ul v-if="selfCheck" class="self-check-list">
      <li v-for="item in selfCheck.checks" :key="item.id" class="self-check-item">
        <span class="badge" :class="item.ok ? 'ok' : 'err'">{{ item.ok ? "通过" : "失败" }}</span>
        <span class="self-check-name">{{ item.name }}</span>
        <span class="self-check-meta">{{ formatDurationMs(item.latency_ms) }} · {{ item.message }}</span>
      </li>
    </ul>
  </div>

  <!-- S 级分析摘要 -->
  <div v-if="todaySummary" class="dashboard-analysis">
    <div class="panel analysis-mini">
      <div class="analysis-mini-title">今日缓存命中率</div>
      <div class="analysis-mini-val" :class="(todaySummary.cache_analysis?.overall_hit_rate ?? 0) > 30 ? 'val-green' : 'val-amber'">{{ cacheHitRate }}</div>
      <div v-if="todaySummary.cache_analysis" class="analysis-mini-sub">
        节省 ${{ todaySummary.cache_analysis.estimated_savings_usd.toFixed(2) }}
      </div>
    </div>
    <div class="panel analysis-mini">
      <div class="analysis-mini-title">今日成功率</div>
      <div class="analysis-mini-val" :class="(todaySummary.error_analysis?.success_rate ?? 0) > 95 ? 'val-green' : 'val-rose'">{{ successRate }}</div>
      <div v-if="todaySummary.error_analysis && todaySummary.error_analysis.error_rate > 0" class="analysis-mini-sub">
        错误率 {{ todaySummary.error_analysis.error_rate.toFixed(1) }}%
      </div>
    </div>
    <div class="panel analysis-mini">
      <div class="analysis-mini-title">今日花费</div>
      <div class="analysis-mini-val">${{ (todaySummary.totals.estimated_cost_usd ?? 0).toFixed(2) }}</div>
      <div v-if="costAnomalyBadge" class="analysis-mini-sub">
        <span :class="costAnomalyBadge.cls">{{ costAnomalyBadge.text }}</span>
      </div>
    </div>
  </div>

  <!-- 配置冲突确认弹窗（Claude Code / Codex） -->
  <div v-if="diffVisible && diffResult" class="modal-overlay" @click.self="closeDiff">
    <div class="modal">
      <div class="modal-header">
        <h3>检测到现有配置冲突</h3>
        <button class="modal-close" @click="closeDiff">&times;</button>
      </div>
      <div class="modal-body">
        <p class="modal-intro">{{ diffIntro }}</p>

        <div
          v-for="d in diffResult.differences"
          :key="d.key"
          class="diff-row"
          :class="'diff-' + d.kind"
        >
          <div class="diff-key-row">
            <span class="diff-badge" :class="'badge-' + d.kind">{{ kindLabel(d.kind) }}</span>
            <code class="diff-key">{{ d.key }}</code>
          </div>
          <p class="diff-note">{{ d.note }}</p>
          <div v-if="d.current != null || d.incoming != null" class="diff-values">
            <div v-if="d.current != null" class="diff-value old">
              <span class="diff-value-label">当前</span>
              <code>{{ d.current }}</code>
            </div>
            <div v-if="d.incoming != null" class="diff-value new">
              <span class="diff-value-label">新值</span>
              <code>{{ d.incoming }}</code>
            </div>
          </div>
        </div>
      </div>
      <div class="modal-footer">
        <button class="btn" @click="closeDiff">取消</button>
        <button class="btn btn-primary" :disabled="diffResolving" @click="confirmDiffInstall">
          {{ diffResolving ? "安装中…" : "确认安装" }}
        </button>
      </div>
    </div>
  </div>

  <div v-if="usageSummary" class="panel">
    <div class="panel-title"><AppIcon name="chart" :size="17" />请求与 Token</div>
    <UsageThroughputChart :items="usageSummary.daily" />
  </div>

  <div v-if="providerLatency.length" class="panel">
    <div class="panel-title"><AppIcon name="clock" :size="17" />渠道延迟分解（近 200 次请求）</div>
    <div class="table-scroll">
    <table>
      <thead>
        <tr>
          <th>渠道</th>
          <th>请求数</th>
          <th>连接耗时</th>
          <th>首 Token (TTFT)</th>
          <th>总延迟</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="p in providerLatency" :key="p.providerId">
          <td>{{ p.name }}</td>
          <td>{{ p.count }}</td>
          <td>{{ formatDurationMs(p.avgConnect) }}</td>
          <td>{{ formatDurationMs(p.avgTtft) }}</td>
          <td>{{ formatDurationMs(p.avgTotal) }}</td>
        </tr>
      </tbody>
    </table>
    </div>
  </div>

  <div class="panel">
    <div class="panel-title"><AppIcon name="logs" :size="17" />最近请求</div>
    <div v-if="logs.length" class="table-scroll">
    <table>
      <thead>
        <tr>
          <th>时间</th>
          <th>渠道</th>
          <th>模型</th>
          <th>路径</th>
          <th>Tokens</th>
          <th>费用</th>
          <th>状态</th>
          <th>延迟</th>
        </tr>
      </thead>
      <tbody>
        <tr
          v-for="log in logs"
          :key="log.id"
          class="log-row"
          tabindex="0"
          @click="openLog(log)"
          @keydown.enter="openLog(log)"
        >
          <td>{{ new Date(log.timestamp).toLocaleTimeString() }}</td>
          <td>{{ log.provider_id ? (providerMap[log.provider_id] ?? log.provider_id) : "—" }}</td>
          <td>{{ log.model ?? "—" }}</td>
          <td>{{ log.path }}</td>
          <td :title="tokenTooltip(log)">{{ log.total_tokens?.toLocaleString() ?? "—" }}</td>
          <td>{{ log.estimated_cost_usd != null ? `$${log.estimated_cost_usd.toFixed(4)}` : "—" }}</td>
          <td>
            <span class="badge" :class="log.status < 400 ? 'ok' : 'err'">{{ log.status }}</span>
          </td>
          <td>
            <span :title="`连接: ${formatDurationMs(log.upstream_connect_ms)} / TTFT: ${formatDurationMs(log.ttft_ms)}`">{{ formatDurationMs(log.latency_ms) }}</span>
          </td>
        </tr>
      </tbody>
    </table>
    </div>
    <div v-else class="empty">暂无请求记录</div>
  </div>

  <NDrawer :show="inspectId !== null" :width="720" placement="right" @update:show="(open) => { if (!open) closeLog(); }">
    <NDrawerContent closable title="请求详情">
      <NSpin :show="inspectLoading">
        <p v-if="inspectError" class="inspect-error">{{ inspectError }}</p>
        <template v-else-if="inspectDetail">
          <div class="inspect-meta">
            <div><span>时间</span>{{ new Date(inspectDetail.log.timestamp).toLocaleString() }}</div>
            <div><span>状态</span>{{ inspectDetail.log.status }}</div>
            <div><span>路径</span><code>{{ inspectDetail.log.method }} {{ inspectDetail.log.path }}</code></div>
            <div><span>模型</span>{{ inspectDetail.log.model ?? "—" }}</div>
            <div><span>上游渠道</span>{{ inspectDetail.log.provider_id ? (providerMap[inspectDetail.log.provider_id] ?? inspectDetail.log.provider_id) : "—" }}</div>
            <div><span>延迟</span>{{ formatDurationMs(inspectDetail.log.latency_ms) }}</div>
          </div>
          <RequestWireView :detail="inspectDetail" />
        </template>
      </NSpin>
    </NDrawerContent>
  </NDrawer>
</template>

<style scoped>
.panel-title svg { color: var(--accent); flex-shrink: 0; }
.dashboard-analysis { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 14px; margin-block: 14px; }
.dashboard-analysis .analysis-mini { margin: 0; }
@media (max-width: 610px) {
  .dashboard-analysis { grid-template-columns: 1fr; gap: 8px; }
  .dashboard-analysis .analysis-mini { flex-direction: row; align-items: center; flex-wrap: wrap; padding: 12px; }
  .analysis-mini .analysis-mini-val { font-size: 19px; margin-left: auto; }
  .analysis-mini-sub { flex-basis: 100%; }
}

.log-row {
  cursor: pointer;
}

.inspect-error {
  color: var(--rose);
  font-size: 0.84rem;
}

.inspect-meta {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px 16px;
  font-size: 0.8rem;
  color: var(--text);
}

.inspect-meta span {
  display: block;
  margin-bottom: 2px;
  color: var(--text-dim);
  font-size: 0.72rem;
}

.inspect-meta code {
  font-family: var(--mono);
  font-size: 0.75rem;
}

.gateway-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
}

.gateway-status { display: flex; align-items: center; gap: 14px; flex-wrap: wrap; }
.gateway-status .panel-title { margin: 0; }
.gateway-status .gateway-url { margin: 0; overflow-wrap: anywhere; }
.gateway-status { min-width: 0; }
.gateway-panel .client-menu { max-width: calc(100vw - 126px); }

.gateway-state {
  font-size: 14px;
  font-weight: 650;
  letter-spacing: -0.02em;
}

.gateway-state.is-on {
  color: var(--green);
}

.gateway-state.is-off {
  color: var(--text-muted);
}

.gateway-url {
  margin: 4px 0 12px;
  color: var(--text-dim);
  font-family: var(--mono);
  font-size: 0.78rem;
}

.client-publish {
  position: relative;
  flex-shrink: 0;
}

.client-publish-btn {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  height: 32px;
  padding: 0 10px 0 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg);
  color: var(--text);
  font-size: 0.82rem;
}

.client-publish-btn:hover {
  border-color: var(--accent);
}

.client-publish-caret {
  color: var(--text-dim);
  font-size: 0.72rem;
  line-height: 1;
}

.client-publish-caret.open {
  transform: rotate(180deg);
}

.client-menu {
  position: absolute;
  top: calc(100% + 6px);
  right: 0;
  z-index: 30;
  width: min(360px, calc(100vw - 48px));
  padding: 12px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--bg-panel);
  box-shadow: var(--shadow);
}

.client-menu-lead {
  margin: 0 0 10px;
  color: var(--text-muted);
  font-size: 0.78rem;
  line-height: 1.5;
}

.client-row {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 0;
}

.client-row + .client-row {
  border-top: 1px solid var(--border-subtle);
}

.client-copy {
  min-width: 0;
}

.client-name {
  display: flex;
  align-items: center;
  gap: 8px;
  color: var(--text);
  font-size: 0.84rem;
  font-weight: 600;
}

.client-state {
  color: var(--green);
  font-size: 0.72rem;
  font-weight: 600;
}

.client-file {
  margin-top: 2px;
  color: var(--text-dim);
  font-family: var(--mono);
  font-size: 0.72rem;
}

.client-message {
  margin: 4px 0 0;
  color: var(--text-muted);
  font-size: 0.75rem;
  line-height: 1.4;
}

.gateway-toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 12px 16px;
}

.gateway-check-option {
  font-size: 0.82rem;
  color: var(--text-muted);
}

.gateway-note {
  margin: 10px 0 0;
  color: var(--text-muted);
  font-size: 0.88rem;
}

.self-check-list {
  list-style: none;
  margin: 10px 0 0;
  padding: 0;
  display: grid;
  gap: 6px;
}

.self-check-item {
  display: grid;
  grid-template-columns: auto minmax(5rem, max-content) minmax(0, 1fr);
  gap: 8px 10px;
  align-items: baseline;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  background: var(--bg);
  border: 1px solid var(--border-subtle);
  font-size: 0.84rem;
}

.self-check-name {
  font-weight: 500;
  color: var(--text);
  white-space: nowrap;
}

.self-check-meta {
  color: var(--text-muted);
  min-width: 0;
  word-break: break-word;
}

.panel-title {
  display: flex;
  align-items: center;
  gap: 6px;
}

.info-trigger {
  position: relative;
  display: inline-flex;
  cursor: help;
}

.info-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 15px;
  height: 15px;
  border-radius: 50%;
  background: var(--text-dim);
  color: var(--bg);
  font-size: 0.6rem;
  font-weight: 700;
  line-height: 1;
  opacity: 0.6;
  transition: opacity var(--transition);
}

.info-trigger:hover .info-icon {
  opacity: 1;
}

.info-tooltip {
  position: absolute;
  top: calc(100% + 6px);
  left: 50%;
  transform: translateX(-50%);
  width: 260px;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  background: var(--bg-panel);
  border: 1px solid var(--border);
  box-shadow: var(--shadow);
  color: var(--text-muted);
  font-size: 0.78rem;
  line-height: 1.55;
  text-transform: none;
  letter-spacing: 0;
  font-weight: 400;
  pointer-events: none;
  opacity: 0;
  transition: opacity var(--transition);
  z-index: 100;
}

.info-tooltip::before {
  content: "";
  position: absolute;
  bottom: 100%;
  left: 50%;
  transform: translateX(-50%);
  border: 5px solid transparent;
  border-bottom-color: var(--border);
}

.info-trigger:hover .info-tooltip {
  opacity: 1;
  pointer-events: auto;
}

.info-tooltip code {
  font-family: var(--mono);
  font-size: 0.78rem;
  color: var(--accent);
}

.table-scroll {
  overflow-x: auto;
}

.table-scroll table {
  min-width: 700px;
}

/* 冲突弹窗 */
.modal-overlay {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.45);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 1000;
}

.modal {
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  box-shadow: var(--shadow-lg);
  width: min(90vw, 640px);
  max-height: 85vh;
  display: flex;
  flex-direction: column;
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 16px 20px;
  border-bottom: 1px solid var(--border-subtle);
}

.modal-header h3 {
  margin: 0;
  font-size: 1rem;
  font-weight: 600;
}

.modal-close {
  background: none;
  border: none;
  font-size: 1.4rem;
  line-height: 1;
  cursor: pointer;
  color: var(--text-dim);
  padding: 0 4px;
}

.modal-close:hover {
  color: var(--text);
}

.modal-body {
  padding: 16px 20px;
  overflow-y: auto;
  flex: 1;
}

.modal-intro {
  font-size: 0.88rem;
  color: var(--text-muted);
  margin: 0 0 14px;
}

.modal-intro code {
  font-family: var(--mono);
  font-size: 0.84rem;
  color: var(--accent);
}

.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 8px;
  padding: 12px 20px;
  border-top: 1px solid var(--border-subtle);
}

/* 差异行 */
.diff-row {
  padding: 10px 12px;
  margin-bottom: 8px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: var(--bg);
}

.diff-key-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 4px;
}

.diff-badge {
  display: inline-flex;
  align-items: center;
  padding: 1px 7px;
  border-radius: 999px;
  font-size: 0.72rem;
  font-weight: 600;
  white-space: nowrap;
}

.badge-added {
  color: var(--green);
  background: color-mix(in srgb, var(--green) 12%, transparent);
  border: 1px solid color-mix(in srgb, var(--green) 30%, transparent);
}

.badge-modified {
  color: var(--accent);
  background: color-mix(in srgb, var(--accent) 12%, transparent);
  border: 1px solid color-mix(in srgb, var(--accent) 30%, transparent);
}

.badge-overwritten {
  color: var(--rose);
  background: var(--rose-soft);
  border: 1px solid color-mix(in srgb, var(--rose) 30%, transparent);
}

.badge-removed {
  color: var(--rose);
  background: var(--rose-soft);
  border: 1px solid color-mix(in srgb, var(--rose) 30%, transparent);
}

.badge-preserved {
  color: var(--text-dim);
  background: color-mix(in srgb, var(--text-dim) 10%, transparent);
  border: 1px solid color-mix(in srgb, var(--text-dim) 20%, transparent);
}

.diff-key {
  font-family: var(--mono);
  font-size: 0.84rem;
  color: var(--text);
  font-weight: 500;
}

.diff-note {
  margin: 2px 0 0;
  font-size: 0.8rem;
  color: var(--text-dim);
}

.diff-values {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
  margin-top: 6px;
}

.diff-value {
  display: flex;
  flex-direction: column;
  gap: 2px;
}

.diff-value-label {
  font-size: 0.72rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.04em;
  color: var(--text-dim);
}

.diff-value code {
  font-family: var(--mono);
  font-size: 0.78rem;
  padding: 3px 6px;
  border-radius: 3px;
  white-space: pre-wrap;
  word-break: break-all;
}

.diff-value.old code {
  background: var(--rose-soft);
  color: var(--rose);
}

.diff-value.new code {
  background: color-mix(in srgb, var(--green) 8%, transparent);
  color: var(--green);
}

.diff-overwritten {
  border-left: 3px solid var(--rose);
}

.diff-removed {
  border-left: 3px solid var(--rose);
}

.diff-modified {
  border-left: 3px solid var(--accent);
}

.diff-added {
  border-left: 3px solid var(--green);
}

.diff-preserved {
  border-left: 3px solid transparent;
}

/* ── S 级分析摘要面板样式 ── */

.analysis-mini {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-bottom: 0;
}

.analysis-mini-title {
  font-size: 12px;
  font-weight: 500;
  color: var(--text-dim);
}

.analysis-mini-val {
  font-size: clamp(22px, 2.2vw, 28px);
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--text);
  letter-spacing: -0.02em;
  line-height: 1.1;
}

.analysis-mini-sub {
  font-size: 0.78rem;
  color: var(--text-muted);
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

@media (max-width: 720px) {
  .gateway-head {
    flex-direction: column;
  }

  .client-menu {
    left: 0;
    right: auto;
  }
}
</style>
