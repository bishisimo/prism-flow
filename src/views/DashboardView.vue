<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import { useAppStore } from "../composables/useAppStore";
import UsageThroughputChart from "../components/usage/UsageThroughputChart.vue";
import { formatDurationMs } from "../utils/formatDuration";
import type {
  ClientSetup,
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
const clientSetup = ref<ClientSetup | null>(null);
const logs = ref<RequestLogEntry[]>([]);
const allLogs = ref<RequestLogEntry[]>([]);
const providerMap = ref<Record<string, string>>({});
const proxyCount = ref(0);
const providerCount = ref(0);
const loading = ref(false);
const checking = ref(false);
const includeUpstream = ref(false);
const selfCheck = ref<SelfCheckReport | null>(null);
const ccIntegrationInstalled = ref(false);
const ccInstalling = ref(false);
const ccMessage = ref("");
const codexIntegrationInstalled = ref(false);
const codexInstalling = ref(false);
const codexMessage = ref("");

// 冲突确认弹窗（Claude Code / Codex 共用）
const diffVisible = ref(false);
const diffResult = ref<IntegrationDiffResult | null>(null);
const diffClient = ref<"claude-code" | "codex">("claude-code");
const diffResolving = ref(false);

const diffIntro = computed(() =>
  diffClient.value === "codex"
    ? "安装 Codex 集成将修改 ~/.codex/config.toml（自定义 model_providers.prism-flow）。以下变更将被应用。请仔细检查后确认。"
    : "安装 Claude Code 集成将修改 ~/.claude/settings.json。以下变更将被应用。请仔细检查后确认。",
);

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

const providerLatency = computed<ProviderLatency[]>(() => {
  const map = new Map<string, { connect: number[]; ttft: number[]; total: number[] }>();
  for (const log of allLogs.value) {
    const id = log.provider_id;
    if (!id) continue;
    if (!map.has(id)) map.set(id, { connect: [], ttft: [], total: [] });
    const bucket = map.get(id)!;
    if (log.upstream_connect_ms != null) bucket.connect.push(log.upstream_connect_ms);
    if (log.ttft_ms != null) bucket.ttft.push(log.ttft_ms);
    bucket.total.push(log.latency_ms);
  }
  const result: ProviderLatency[] = [];
  for (const [id, data] of map) {
    const avg = (arr: number[]) => arr.length ? Math.round(arr.reduce((a, b) => a + b, 0) / arr.length) : 0;
    result.push({
      providerId: id,
      name: providerMap.value[id] ?? id,
      count: data.total.length,
      avgConnect: avg(data.connect),
      avgTtft: avg(data.ttft),
      avgTotal: avg(data.total),
    });
  }
  return result.sort((a, b) => b.count - a.count);
});

function recentStart() {
  const d = new Date();
  d.setHours(d.getHours() - 2, 0, 0, 0);
  return d.toISOString();
}

async function refresh() {
  await store.refreshGateway();
  clientSetup.value = await api.getClientSetup();
  logs.value = (await api.getRequestLogs(8)).data;
  allLogs.value = (await api.getRequestLogs(200)).data;
  const [proxies, providers] = await Promise.all([
    api.listModelProxies(),
    api.listProviders(),
  ]);
  proxyCount.value = proxies.filter((p) => p.enabled).length;
  providerCount.value = providers.filter((p) => p.enabled).length;
  providerMap.value = Object.fromEntries(providers.map((p) => [p.id, p.name]));
  ccIntegrationInstalled.value = await api.getClaudeCodeIntegrationInstalled();
  codexIntegrationInstalled.value = await api.getCodexIntegrationInstalled();
  usageSummary.value = await api.getUsageSummary({
    start: recentStart(),
    granularity: "minute",
  });
  // 加载今日分析摘要
  const now = new Date();
  const todayStart = new Date(now.getFullYear(), now.getMonth(), now.getDate()).toISOString();
  todaySummary.value = await api.getUsageSummary({
    start: todayStart,
    granularity: "daily",
  });
}

async function installCcIntegration() {
  ccInstalling.value = true;
  ccMessage.value = "";
  try {
    const result = await api.installClaudeCodeIntegration();

    if (result.has_conflicts) {
      diffClient.value = "claude-code";
      diffResult.value = result;
      diffVisible.value = true;
    } else {
      ccIntegrationInstalled.value = result.ok;
      ccMessage.value = result.message;
    }
  } catch (err) {
    ccMessage.value = String(err);
  } finally {
    ccInstalling.value = false;
  }
}

async function confirmDiffInstall() {
  diffResolving.value = true;
  try {
    if (diffClient.value === "codex") {
      const result = await api.confirmCodexIntegration();
      codexIntegrationInstalled.value = result.ok;
      codexMessage.value = result.message;
    } else {
      const result = await api.confirmClaudeCodeIntegration();
      ccIntegrationInstalled.value = result.ok;
      ccMessage.value = result.message;
    }
    diffVisible.value = false;
  } catch (err) {
    if (diffClient.value === "codex") {
      codexMessage.value = String(err);
    } else {
      ccMessage.value = String(err);
    }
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

async function installCodexIntegration() {
  codexInstalling.value = true;
  codexMessage.value = "";
  try {
    const result = await api.installCodexIntegration();

    if (result.has_conflicts) {
      diffClient.value = "codex";
      diffResult.value = result;
      diffVisible.value = true;
    } else {
      codexIntegrationInstalled.value = result.ok;
      codexMessage.value = result.message;
    }
  } catch (err) {
    codexMessage.value = String(err);
  } finally {
    codexInstalling.value = false;
  }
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
    clientSetup.value = await api.getClientSetup();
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
  await refresh();
  await listen<RequestLogEntry>("gateway:request_completed", () => {
    void refresh();
  });
});

defineExpose({ refresh });
</script>

<template>
  <div class="grid-3">
    <div class="metric">
      <div class="metric-val">{{ store.gateway.value.running ? "运行中" : "已停止" }}</div>
      <div class="metric-label">Gateway 状态</div>
    </div>
    <div class="metric">
      <div class="metric-val">{{ providerCount }}</div>
      <div class="metric-label">已启用 Provider</div>
    </div>
    <div class="metric">
      <div class="metric-val">{{ proxyCount }}</div>
      <div class="metric-label">已启用模型代理</div>
    </div>
  </div>

  <div class="panel gateway-panel">
    <div class="panel-title">Gateway 控制</div>
    <div class="gateway-toolbar">
      <div class="btn-row">
        <button
          class="btn"
          :class="store.gateway.value.running ? 'btn-danger' : 'btn-primary'"
          :disabled="loading"
          @click="toggleGateway"
        >
          {{ store.gateway.value.running ? "停止 Gateway" : "启动 Gateway" }}
        </button>
        <button class="btn btn-primary" :disabled="checking" @click="runSelfCheck">
          {{ checking ? "自检中…" : "运行自检" }}
        </button>
      </div>
      <label class="checkbox-row gateway-check-option">
        <input v-model="includeUpstream" type="checkbox" />
        包含上游 Provider 连通性测试
      </label>
    </div>
    <p v-if="message" class="gateway-note">{{ message }}</p>
    <ul v-if="selfCheck" class="self-check-list">
      <li v-for="item in selfCheck.checks" :key="item.id" class="self-check-item">
        <span class="badge" :class="item.ok ? 'ok' : 'err'">{{ item.ok ? "通过" : "失败" }}</span>
        <span class="self-check-name">{{ item.name }}</span>
        <span class="self-check-meta">{{ formatDurationMs(item.latency_ms) }} · {{ item.message }}</span>
      </li>
    </ul>

    <div class="gateway-integrations">
      <div class="gateway-integrations-title">客户端集成</div>
      <div class="grid-2 gateway-integrations-grid">
        <div class="integration-card">
          <div class="panel-title">
            <span>Claude Code 集成</span>
            <span class="info-trigger">
              <span class="info-icon">?</span>
              <span class="info-tooltip">
                写入 <code>~/.claude/settings.json</code>（仅需一次）：Gateway 地址与 Bearer 认证。
                安装后在「模型代理」配置公开模型与上游渠道。
              </span>
            </span>
          </div>
          <div class="cc-status-row">
            <span v-if="ccIntegrationInstalled" class="cc-installed-badge">已安装 ✓</span>
            <button
              v-if="!ccIntegrationInstalled"
              class="btn btn-primary"
              :disabled="ccInstalling"
              @click="installCcIntegration"
            >
              {{ ccInstalling ? "安装中…" : "安装 Claude Code 集成" }}
            </button>
            <button
              v-else
              class="btn"
              :disabled="ccInstalling"
              @click="installCcIntegration"
            >
              {{ ccInstalling ? "更新中…" : "重新安装" }}
            </button>
          </div>
          <div class="integration-card-footer">
            <p v-if="ccIntegrationInstalled" class="cc-status-hint">若 Gateway 地址变更，可重新安装以更新配置。</p>
            <p v-if="ccMessage" class="panel-hint cc-message">{{ ccMessage }}</p>
          </div>
        </div>
        <div class="integration-card">
          <div class="panel-title">
            <span>Codex / OpenAI 接入</span>
            <span class="info-trigger">
              <span class="info-icon">?</span>
              <span class="info-tooltip">
                写入 <code>~/.codex/config.toml</code> 的自定义
                <code>[model_providers.prism-flow]</code>（<code>base_url</code> → Gateway <code>/v1</code>），
                并将 <code>model_provider</code> 指向它。不劫持内置 openai，可与 ChatGPT 登录共存。
              </span>
            </span>
          </div>
          <div class="cc-status-row">
            <span v-if="codexIntegrationInstalled" class="cc-installed-badge">已安装 ✓</span>
            <button
              v-if="!codexIntegrationInstalled"
              class="btn btn-primary"
              :disabled="codexInstalling"
              @click="installCodexIntegration"
            >
              {{ codexInstalling ? "安装中…" : "安装 Codex 集成" }}
            </button>
            <button
              v-else
              class="btn"
              :disabled="codexInstalling"
              @click="installCodexIntegration"
            >
              {{ codexInstalling ? "更新中…" : "重新安装" }}
            </button>
          </div>
          <div class="integration-card-footer">
            <p v-if="codexIntegrationInstalled" class="cc-status-hint">若 Gateway 地址变更，可重新安装以更新配置。</p>
            <p v-if="codexMessage" class="panel-hint cc-message">{{ codexMessage }}</p>
          </div>
        </div>
      </div>
    </div>
  </div>

  <!-- S 级分析摘要 -->
  <div v-if="todaySummary" class="grid-3 dashboard-analysis">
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
    <div class="panel-title">实时流量</div>
    <UsageThroughputChart :items="usageSummary.daily" />
  </div>

  <div v-if="providerLatency.length" class="panel">
    <div class="panel-title">Provider 延迟分解（近 200 次请求）</div>
    <div class="table-scroll">
    <table>
      <thead>
        <tr>
          <th>Provider</th>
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
    <div class="panel-title">最近请求</div>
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
        <tr v-for="log in logs" :key="log.id">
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
    <div v-else class="empty">暂无请求记录。启动 Gateway 并配置 Provider 后开始代理。</div>
  </div>
</template>

<style scoped>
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

.gateway-integrations {
  margin-top: 18px;
  padding-top: 16px;
  border-top: 1px solid var(--border-subtle);
}

.gateway-integrations-title {
  font-size: 0.78rem;
  font-weight: 600;
  color: var(--text-muted);
  letter-spacing: 0.02em;
  margin-bottom: 10px;
}

.gateway-integrations-grid {
  gap: 12px;
}

.integration-card {
  display: flex;
  flex-direction: column;
  padding: 14px;
  border-radius: var(--radius);
  border: 1px solid var(--border-subtle);
  background: var(--bg);
}

.integration-card-footer {
  margin-top: auto;
  min-height: 20px;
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

.cc-status-row {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 14px;
}

.cc-status-hint {
  margin: 8px 0 0;
  color: var(--text-dim);
  font-size: 0.82rem;
}

.cc-installed-badge {
  display: inline-flex;
  align-items: center;
  padding: 6px 12px;
  border-radius: 999px;
  font-size: 0.88rem;
  font-weight: 600;
  color: var(--green);
  background: color-mix(in srgb, var(--green) 12%, transparent);
  border: 1px solid color-mix(in srgb, var(--green) 35%, transparent);
}

.cc-message {
  margin-top: 12px;
  margin-bottom: 0;
  color: var(--text-muted);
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
.dashboard-analysis {
  margin-top: 16px;
}

.analysis-mini {
  display: flex;
  flex-direction: column;
  gap: 6px;
  margin-bottom: 0;
}

.analysis-mini-title {
  font-size: 0.72rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--text-dim);
}

.analysis-mini-val {
  font-size: 1.4rem;
  font-weight: 700;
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
</style>
