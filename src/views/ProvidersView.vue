<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import { providerModelDisplayItems } from "../providerPresets";
import type { Provider, ProviderProtocol, ProviderTestResult, RequestLogEntry } from "../types";

const nav = useNavigation();
const providers = ref<Provider[]>([]);
const defaultId = ref<string | null>(null);
const testingId = ref<string | null>(null);
const openMenuId = ref<string | null>(null);
const testResults = ref<Record<string, ProviderTestResult>>({});
const rawTestLogs = ref<RequestLogEntry[]>([]);

const lastTestMap = computed(() => {
  const map = new Map<string, RequestLogEntry>();
  for (const log of rawTestLogs.value) {
    const pid = log.provider_id;
    if (pid && !map.has(pid)) map.set(pid, log);
  }
  return map;
});

async function refresh() {
  providers.value = await api.listProviders();
  defaultId.value = await api.getDefaultProviderId();
  rawTestLogs.value = await api.getLatestTestLogs().catch(() => []);
}

async function removeProvider(id: string) {
  await api.deleteProvider(id);
  await refresh();
}

async function makeDefault(id: string) {
  await api.setDefaultProvider(id);
  defaultId.value = id;
}

function formatTestSummary(result: ProviderTestResult) {
  return `${result.latency_ms}ms · ${result.message}`;
}

function formatLastTestTooltip(log: RequestLogEntry, result?: ProviderTestResult): string {
  const time = new Date(log.timestamp).toLocaleString();
  const status = log.status >= 200 && log.status < 300 ? "成功" : `失败 (HTTP ${log.status})`;
  const parts = [`状态: ${status}`, `时间: ${time}`];
  if (log.upstream_connect_ms != null) parts.push(`连接耗时: ${log.upstream_connect_ms}ms`);
  if (log.ttft_ms != null) parts.push(`首 Token: ${log.ttft_ms}ms`);
  parts.push(`总延迟: ${log.latency_ms}ms`);

  // Show per-model results
  if (result?.model_results?.length) {
    parts.push("--- 各模型结果 ---");
    for (const mr of result.model_results) {
      const mrStatus = mr.ok ? "✓" : "✗";
      const latency = `${mr.latency_ms}ms`;
      const connect = mr.upstream_connect_ms != null ? ` (连接${mr.upstream_connect_ms}ms)` : "";
      parts.push(`${mrStatus} ${mr.model}: ${latency}${connect}`);
    }
  }

  return parts.join("\n");
}

async function testProvider(id: string) {
  testingId.value = id;
  try {
    const result = await api.testProvider(id);
    testResults.value = { ...testResults.value, [id]: result };
  } catch (err) {
    testResults.value = {
      ...testResults.value,
      [id]: {
        ok: false,
        latency_ms: 0,
        message: err instanceof Error ? err.message : String(err),
        models: [],
      },
    };
  } finally {
    testingId.value = null;
    rawTestLogs.value = await api.getLatestTestLogs().catch(() => rawTestLogs.value);
  }
}

function protocolLabel(protocol: ProviderProtocol) {
  if (protocol === "openai_responses") return "OpenAI Responses";
  if (protocol === "anthropic_compatible") return "Anthropic Messages";
  return "OpenAI Chat";
}

function configuredModels(provider: Provider) {
  return providerModelDisplayItems(provider).filter((item) => item.configured);
}

watch(
  () => nav.currentView.value,
  (view) => {
    if (view === "providers") {
      void refresh();
    }
  },
);

function closeAllMenus() {
  openMenuId.value = null;
}

onMounted(() => {
  refresh();
  document.addEventListener("click", closeAllMenus);
});

onBeforeUnmount(() => {
  document.removeEventListener("click", closeAllMenus);
});

defineExpose({ refresh });
</script>

<template>
  <div class="panel providers-panel">
    <div class="panel-header">
      <div class="panel-title">已注册 Provider</div>
      <div class="panel-header-actions">
        <button class="btn" @click="nav.openProviderCreate('deepseek')">添加 DeepSeek</button>
        <button class="btn btn-primary" @click="nav.openProviderCreate()">自定义添加</button>
      </div>
    </div>
    <table v-if="providers.length">
      <thead>
        <tr>
          <th>名称</th>
          <th>协议</th>
          <th>Base URL</th>
          <th>模型</th>
          <th>操作</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="provider in providers" :key="provider.id">
          <td>
            <strong style="color: var(--text)">{{ provider.name }}</strong>
            <span v-if="defaultId === provider.id" class="badge default" style="margin-left: 8px">默认</span>
            <span v-if="!provider.has_api_key" class="badge err" style="margin-left: 8px">无 Key</span>
          </td>
          <td>{{ protocolLabel(provider.protocol) }}</td>
          <td>{{ provider.base_url }}</td>
          <td class="provider-models-cell">
            <div
              v-if="configuredModels(provider).length"
              class="model-inline-wrap"
              :class="{ 'has-more': configuredModels(provider).length > 1 }"
            >
              <div class="model-inline-preview">
                <span
                  v-if="configuredModels(provider)[0].tierLabel"
                  class="model-chip-tier"
                >
                  {{ configuredModels(provider)[0].tierLabel }}
                </span>
                <code class="model-chip-id" :title="configuredModels(provider)[0].id">
                  {{ configuredModels(provider)[0].id }}
                </code>
                <span v-if="configuredModels(provider).length > 1" class="model-more-count">
                  +{{ configuredModels(provider).length - 1 }}
                </span>
              </div>
              <div v-if="configuredModels(provider).length > 1" class="model-popover">
                <div
                  v-for="item in configuredModels(provider)"
                  :key="item.key"
                  class="model-chip"
                >
                  <div class="model-chip-top">
                    <span v-if="item.tierLabel" class="model-chip-tier">{{ item.tierLabel }}</span>
                    <code class="model-chip-id">{{ item.id }}</code>
                  </div>
                </div>
              </div>
            </div>
            <span v-else class="model-empty">—</span>
          </td>
          <td class="provider-actions-cell">
            <div class="provider-actions">
              <button class="btn btn-sm" @click="nav.openProviderEdit(provider.id)">编辑</button>
              <span class="test-btn-wrap">
                <button
                  class="btn btn-sm"
                  :disabled="testingId === provider.id"
                  @click="testProvider(provider.id)"
                >
                  {{ testingId === provider.id ? "测试中…" : "测试" }}
                </button>
                <span
                  v-if="lastTestMap.get(provider.id)"
                  class="test-tooltip"
                  :class="lastTestMap.get(provider.id)!.status >= 200 && lastTestMap.get(provider.id)!.status < 300 ? 'test-ok' : 'test-err'"
                >
                  {{ formatLastTestTooltip(lastTestMap.get(provider.id)!, testResults[provider.id]) }}
                </span>
              </span>
              <div class="more-menu-wrap">
                <button
                  class="btn btn-sm btn-icon more-btn"
                  @click.stop="openMenuId = openMenuId === provider.id ? null : provider.id"
                >
                  <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor">
                    <circle cx="3" cy="8" r="1.5" />
                    <circle cx="8" cy="8" r="1.5" />
                    <circle cx="13" cy="8" r="1.5" />
                  </svg>
                </button>
                <div v-if="openMenuId === provider.id" class="more-menu">
                  <button
                    v-if="defaultId !== provider.id"
                    class="more-menu-item"
                    @click="makeDefault(provider.id); openMenuId = null"
                  >设为默认</button>
                  <button
                    class="more-menu-item more-menu-item--danger"
                    @click="removeProvider(provider.id)"
                  >删除</button>
                </div>
              </div>
            </div>
            <div
              v-if="testResults[provider.id]"
              class="provider-test-result compact"
              :class="testResults[provider.id].ok ? 'ok' : 'err'"
            >
              <span class="provider-test-status">
                {{ testResults[provider.id].ok ? "成功" : "失败" }}
              </span>
              <span>{{ formatTestSummary(testResults[provider.id]) }}</span>
            </div>
          </td>
        </tr>
      </tbody>
    </table>
    <div v-else class="empty">还没有 Provider。添加一个上游 API 以开始代理。</div>
  </div>
</template>

<style scoped>
.providers-panel {
  overflow-x: visible;
}

.provider-actions {
  display: flex;
  align-items: center;
  gap: 6px;
}

.provider-actions .btn {
  text-align: center;
  padding-left: 6px;
  padding-right: 6px;
  white-space: nowrap;
  min-width: 0;
}

.more-menu-wrap {
  position: relative;
}

.more-btn {
  padding: 4px 6px !important;
  line-height: 1;
  color: var(--text-muted);
}

.more-btn:hover {
  color: var(--text);
  background: var(--bg-hover, var(--bg-panel));
}

.more-menu {
  position: absolute;
  top: calc(100% + 4px);
  right: 0;
  min-width: 100px;
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  box-shadow: var(--shadow);
  z-index: 100;
  padding: 4px 0;
}

.more-menu-item {
  display: block;
  width: 100%;
  padding: 6px 14px;
  border: none;
  background: none;
  color: var(--text);
  font-size: 0.8rem;
  text-align: left;
  cursor: pointer;
  white-space: nowrap;
}

.more-menu-item:hover {
  background: var(--bg-hover, var(--bg-panel));
}

.more-menu-item--danger {
  color: var(--rose);
}

.more-menu-item--danger:hover {
  background: rgba(244, 63, 94, 0.1);
}

.panel-header {
  display: flex;
  justify-content: space-between;
  align-items: center;
  margin-bottom: 16px;
}

.panel-header-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}

.test-btn-wrap {
  position: relative;
  display: inline-block;
}

.test-tooltip {
  position: absolute;
  bottom: calc(100% + 6px);
  left: 50%;
  transform: translateX(-50%);
  width: max-content;
  max-width: 280px;
  padding: 8px 10px;
  border-radius: var(--radius-sm);
  background: var(--bg-panel);
  border: 1px solid var(--border);
  box-shadow: var(--shadow);
  color: var(--text-muted);
  font-size: 0.75rem;
  line-height: 1.6;
  white-space: pre-line;
  pointer-events: none;
  opacity: 0;
  transition: opacity var(--transition);
  z-index: 100;
}

.test-tooltip::after {
  content: "";
  position: absolute;
  top: 100%;
  left: 50%;
  transform: translateX(-50%);
  border: 5px solid transparent;
  border-top-color: var(--border);
}

.test-btn-wrap:hover .test-tooltip {
  opacity: 1;
}

.test-tooltip.test-ok {
  border-color: var(--green);
}

.test-tooltip.test-err {
  border-color: var(--rose);
}
</style>
