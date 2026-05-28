<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import { useAppStore } from "../composables/useAppStore";
import UsageThroughputChart from "../components/usage/UsageThroughputChart.vue";
import type {
  ClientSetup,
  RequestLogEntry,
  SelfCheckReport,
  UsageSummary,
} from "../types";

const store = useAppStore();
const clientSetup = ref<ClientSetup | null>(null);
const logs = ref<RequestLogEntry[]>([]);
const allLogs = ref<RequestLogEntry[]>([]);
const providerMap = ref<Record<string, string>>({});
const profileCount = ref(0);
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
const message = ref("");
const usageSummary = ref<UsageSummary | null>(null);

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
  const [profiles, providers] = await Promise.all([
    api.listProjectProfiles(),
    api.listProviders(),
  ]);
  profileCount.value = profiles.filter((p) => p.enabled).length;
  providerCount.value = providers.filter((p) => p.enabled).length;
  providerMap.value = Object.fromEntries(providers.map((p) => [p.id, p.name]));
  ccIntegrationInstalled.value = await api.getClaudeCodeIntegrationInstalled();
  codexIntegrationInstalled.value = await api.getCodexIntegrationInstalled();
  usageSummary.value = await api.getUsageSummary({
    start: recentStart(),
    granularity: "minute",
  });
}

async function installCcIntegration() {
  ccInstalling.value = true;
  ccMessage.value = "";
  try {
    const result = await api.installClaudeCodeIntegration();
    ccIntegrationInstalled.value = result.ok;
    ccMessage.value = result.message;
  } catch (err) {
    ccMessage.value = String(err);
  } finally {
    ccInstalling.value = false;
  }
}

async function installCodexIntegration() {
  codexInstalling.value = true;
  codexMessage.value = "";
  try {
    const result = await api.installCodexIntegration();
    codexIntegrationInstalled.value = result.ok;
    codexMessage.value = result.message;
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
    store.refreshGateway();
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
      <div class="metric-val">{{ profileCount }}</div>
      <div class="metric-label">项目路由 Profile</div>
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
        <span class="self-check-meta">{{ item.latency_ms }}ms · {{ item.message }}</span>
      </li>
    </ul>
  </div>

  <div class="grid-2">
    <div class="panel integration-card">
      <div class="panel-title">
        <span>Claude Code 集成</span>
        <span class="info-trigger">
          <span class="info-icon">?</span>
          <span class="info-tooltip">
            写入 <code>~/.claude/settings.json</code>（仅需一次）：Gateway 地址、Session Hook 与 Bearer 认证。
            安装后在「项目路由」为各目录配置 Provider；切换项目时 CC 自动上报目录并匹配路由。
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
    <div class="panel integration-card">
      <div class="panel-title">
        <span>Codex / OpenAI 接入</span>
        <span class="info-trigger">
          <span class="info-icon">?</span>
          <span class="info-tooltip">
            写入 <code>~/.codex/config.toml</code> 的 <code>base_url</code> 指向 Gateway。
            安装后 Codex 自动通过网关路由请求。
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
          <td>{{ p.avgConnect }}ms</td>
          <td>{{ p.avgTtft }}ms</td>
          <td>{{ p.avgTotal }}ms</td>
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
          <th>Workspace</th>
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
          <td>{{ log.workspace ?? "—" }}</td>
          <td :title="tokenTooltip(log)">{{ log.total_tokens?.toLocaleString() ?? "—" }}</td>
          <td>{{ log.estimated_cost_usd != null ? `$${log.estimated_cost_usd.toFixed(4)}` : "—" }}</td>
          <td>
            <span class="badge" :class="log.status < 400 ? 'ok' : 'err'">{{ log.status }}</span>
          </td>
          <td>
            <span :title="`连接: ${log.upstream_connect_ms ?? '—'}ms / TTFT: ${log.ttft_ms ?? '—'}ms`">{{ log.latency_ms }}ms</span>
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

.integration-card {
  display: flex;
  flex-direction: column;
}

.integration-card-footer {
  margin-top: auto;
  min-height: 20px;
}

.table-scroll {
  overflow-x: auto;
}

.table-scroll table {
  min-width: 700px;
}
</style>
