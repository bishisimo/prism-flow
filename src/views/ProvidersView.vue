<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import { BUILTIN_PROVIDER_PRESETS, providerModelDisplayItems, type ProviderPresetId } from "../providerPresets";
import { formatDurationMs } from "../utils/formatDuration";
import type { Provider, ProviderProtocol, ProviderTestResult, RequestLogEntry } from "../types";

const nav = useNavigation();
const providers = ref<Provider[]>([]);
const defaultId = ref<string | null>(null);
const testingId = ref<string | null>(null);
const openMenuId = ref<string | null>(null);
const addMenuOpen = ref(false);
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
  return `${formatDurationMs(result.latency_ms)} · ${result.message}`;
}

function formatLastTestTooltip(log: RequestLogEntry, result?: ProviderTestResult): string {
  const time = new Date(log.timestamp).toLocaleString();
  const status = log.status >= 200 && log.status < 300 ? "成功" : `失败 (HTTP ${log.status})`;
  const parts = [`状态: ${status}`, `时间: ${time}`];
  if (log.upstream_connect_ms != null) parts.push(`连接耗时: ${formatDurationMs(log.upstream_connect_ms)}`);
  if (log.ttft_ms != null) parts.push(`首 Token: ${formatDurationMs(log.ttft_ms)}`);
  parts.push(`总延迟: ${formatDurationMs(log.latency_ms)}`);

  if (result?.model_results?.length) {
    parts.push("--- 各模型结果 ---");
    for (const mr of result.model_results) {
      const mrStatus = mr.ok ? "✓" : "✗";
      const latency = formatDurationMs(mr.latency_ms);
      const connect = mr.upstream_connect_ms != null ? ` (连接${formatDurationMs(mr.upstream_connect_ms)})` : "";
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
  addMenuOpen.value = false;
}

function createCustom() {
  addMenuOpen.value = false;
  nav.openProviderCreate();
}

function createFromPreset(presetId: ProviderPresetId) {
  addMenuOpen.value = false;
  nav.openProviderCreate(presetId);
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
        <div class="add-menu-wrap">
          <button class="btn btn-primary" @click.stop="addMenuOpen = !addMenuOpen">
            添加
            <svg class="add-menu-chevron" width="12" height="12" viewBox="0 0 12 12" fill="currentColor" aria-hidden="true">
              <path d="M3 4.5 6 7.5 9 4.5" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" />
            </svg>
          </button>
          <div v-if="addMenuOpen" class="add-menu" @click.stop>
            <div v-if="BUILTIN_PROVIDER_PRESETS.length" class="add-menu-section">内置渠道</div>
            <button
              v-for="preset in BUILTIN_PROVIDER_PRESETS"
              :key="preset.id"
              class="add-menu-item"
              type="button"
              @click="createFromPreset(preset.id)"
            >
              <span class="add-menu-item-label">{{ preset.label }}</span>
              <span class="add-menu-item-desc">{{ preset.description }}</span>
            </button>
            <div class="add-menu-divider" />
            <button class="add-menu-item" type="button" @click="createCustom">
              <span class="add-menu-item-label">自定义</span>
              <span class="add-menu-item-desc">自行填写协议、地址与模型</span>
            </button>
          </div>
        </div>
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
                  @click.stop="openMenuId = openMenuId === provider.id ? null : provider.id; addMenuOpen = false"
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

.add-menu-wrap {
  position: relative;
}

.add-menu-wrap .btn-primary {
  display: inline-flex;
  align-items: center;
  gap: 6px;
}

.add-menu-chevron {
  opacity: 0.85;
}

.add-menu {
  position: absolute;
  top: calc(100% + 4px);
  right: 0;
  min-width: 240px;
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  box-shadow: var(--shadow);
  z-index: 100;
  padding: 4px 0;
}

.add-menu-section {
  padding: 6px 14px 4px;
  font-size: 0.7rem;
  color: var(--text-muted);
  letter-spacing: 0.02em;
}

.add-menu-divider {
  height: 1px;
  margin: 4px 0;
  background: var(--border);
}

.add-menu-item {
  display: flex;
  flex-direction: column;
  gap: 2px;
  width: 100%;
  padding: 8px 14px;
  border: none;
  background: none;
  color: var(--text);
  text-align: left;
  cursor: pointer;
}

.add-menu-item:hover {
  background: var(--bg-hover, var(--bg-panel));
}

.add-menu-item-label {
  font-size: 0.85rem;
  font-weight: 500;
}

.add-menu-item-desc {
  font-size: 0.72rem;
  color: var(--text-muted);
  line-height: 1.35;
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
