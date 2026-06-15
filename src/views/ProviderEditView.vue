<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import { useProviderTestStore } from "../composables/useProviderTestStore";
import {
  claudeModelsToPayload,
  cloneModel,
  CLAUDE_TIER_DEFS,
  CLAUDE_TIER_ORDER,
  DEFAULT_BASE_URLS,
  emptyPricing,
  normalizeClaudeModels,
  presetsForProtocol,
  registryModelsForProtocol,
} from "../providerPresets";
import { formatTokenDisplay, parseTokenInput } from "../utils/tokenInput";
import type {
  ClaudeModelTier,
  ModelDefinition,
  Provider,
  ProviderTestResult,
  RequestLogEntry,
  UpsertProviderPayload,
} from "../types";

const nav = useNavigation();
const testStore = useProviderTestStore();
const loading = ref(false);
const saving = ref(false);
const testingForm = ref(false);
const formNotice = ref("");
const formTestResult = ref<ProviderTestResult | null>(null);
const storedHasKey = ref(false);
const registryModels = ref<ModelDefinition[]>([]);
const activeTier = ref<ClaudeModelTier>("default");
const lastTestLog = ref<RequestLogEntry | null>(null);

async function loadRegistry() {
  try {
    registryModels.value = await api.listModelDefinitions();
  } catch {
    registryModels.value = [];
  }
}

const registryOptions = computed(() =>
  registryModelsForProtocol(registryModels.value),
);

const form = reactive<UpsertProviderPayload>({
  name: "",
  protocol: "open_ai_compatible",
  base_url: DEFAULT_BASE_URLS.open_ai_compatible,
  api_key: "",
  models: [{ registry_id: "" }],
  enabled: true,
  proxy_url: "",
});

const isEditing = computed(() => Boolean(nav.providerEditId.value));
const pageTitle = computed(() => (isEditing.value ? "编辑 Provider" : "新建 Provider"));

const isAnthropicForm = computed(() => form.protocol === "anthropic_compatible");

const activeTierSlot = computed(() => form.models.find((m) => m.tier === activeTier.value));

const tierContextDisplay = computed({
  get: () => formatTokenDisplay(activeTierSlot.value?.max_context),
  set: (v: string) => {
    const slot = activeTierSlot.value;
    if (slot) slot.max_context = parseTokenInput(v);
  },
});

function modelContextDisplay(index: number): string {
  return formatTokenDisplay(form.models[index]?.max_context);
}
function setModelContext(index: number, raw: string) {
  const model = form.models[index];
  if (model) model.max_context = parseTokenInput(raw);
}

function syncAnthropicModels() {
  form.models = normalizeClaudeModels(form.models);
}

function applyProvider(provider: Provider) {
  form.id = provider.id;
  form.name = provider.name;
  form.protocol = provider.protocol;
  form.base_url = provider.base_url;
  form.api_key = "";
  form.models =
    provider.protocol === "anthropic_compatible"
      ? normalizeClaudeModels(provider.models)
      : provider.models.length
        ? provider.models.map(cloneModel)
        : presetsForProtocol(provider.protocol);
  if (provider.protocol === "anthropic_compatible") {
    syncAnthropicModels();
  }
  form.enabled = provider.enabled;
  storedHasKey.value = provider.has_api_key ?? false;
  form.proxy_url = provider.proxy_url ?? "";
}

function resetCreateForm() {
  form.id = undefined;
  form.name = "";
  form.protocol = "open_ai_compatible";
  form.base_url = DEFAULT_BASE_URLS.open_ai_compatible;
  form.api_key = "";
  form.models = [{ registry_id: "", pricing: emptyPricing() }];
  form.enabled = true;
  form.proxy_url = "";
  storedHasKey.value = false;
}

async function loadForm() {
  loading.value = true;
  formNotice.value = "";
  formTestResult.value = null;
  lastTestLog.value = null;

  try {
    const editId = nav.providerEditId.value;
    if (!editId) {
      resetCreateForm();
      return;
    }

    const providers = await api.listProviders();
    const provider = providers.find((entry) => entry.id === editId);
    if (!provider) {
      formNotice.value = "Provider 不存在或已被删除";
      return;
    }
    applyProvider(provider);

    // Fetch last test log for this provider
    try {
      const logs = await api.getLatestTestLogs();
      lastTestLog.value = logs.find((l) => l.provider_id === editId) ?? null;
    } catch {
      // ignore
    }

    // Restore cached test result
    const cached = testStore.getResult(editId);
    if (cached) formTestResult.value = cached;
  } catch (err) {
    formNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    loading.value = false;
  }
}

async function saveProvider() {
  const models = isAnthropicForm.value
    ? claudeModelsToPayload(form.models)
    : form.models.filter((model) => model.registry_id.trim());

  if (!models.length) {
    formNotice.value = isAnthropicForm.value
      ? "请至少配置一个 Claude 分层模型（主模型 / Opus / Sonnet / Haiku）"
      : "请至少配置一个模型";
    return;
  }

  const trimmedKey = form.api_key?.trim();
  if (!form.id && !trimmedKey) {
    formNotice.value = "新建 Provider 必须填写 API Key";
    return;
  }

  try {
    saving.value = true;
    const trimmedProxy = form.proxy_url?.trim();
    const saved = await api.upsertProvider({
      ...form,
      models,
      api_key: trimmedKey || undefined,
      proxy_url: trimmedProxy || undefined,
    });
    if (!saved.has_api_key) {
      formNotice.value = "Provider 已保存，但 API Key 未写入凭证库，请重新填写密钥";
      return;
    }
    nav.closeProviderEdit();
  } catch (err) {
    formNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    saving.value = false;
  }
}

function formatTestSummary(result: ProviderTestResult) {
  if (result.model_results?.length) {
    const okCount = result.model_results.filter((r) => r.ok).length;
    return `${result.latency_ms}ms · ${okCount}/${result.model_results.length} 模型成功 · ${result.message}`;
  }
  return `${result.latency_ms}ms · ${result.message}`;
}

function formatLastTestInfo(log: RequestLogEntry): string {
  const time = new Date(log.timestamp).toLocaleString();
  const status = log.status >= 200 && log.status < 300 ? "成功" : `失败 (HTTP ${log.status})`;
  const parts = [`状态: ${status}`, `上次测试: ${time}`];
  if (log.upstream_connect_ms != null) parts.push(`连接: ${log.upstream_connect_ms}ms`);
  if (log.ttft_ms != null) parts.push(`TTFT: ${log.ttft_ms}ms`);
  parts.push(`总计: ${log.latency_ms}ms`);
  return parts.join(" · ");
}

function buildFormTestPayload() {
  const models = isAnthropicForm.value
    ? claudeModelsToPayload(form.models)
    : form.models.filter((model) => model.registry_id.trim());

  return {
    ...form,
    models,
    api_key: form.api_key?.trim() || undefined,
  };
}

async function testProviderForm() {
  testingForm.value = true;
  formTestResult.value = null;
  formNotice.value = "";

  try {
    const payload = buildFormTestPayload();
    if (!payload.models.length) {
      formTestResult.value = {
        ok: false,
        latency_ms: 0,
        message: isAnthropicForm.value
          ? "请至少配置一个 Claude 分层模型后再测试"
          : "请至少配置一个模型后再测试",
        models: [],
      };
      return;
    }

    if (form.id && !payload.api_key) {
      formTestResult.value = await api.testProvider(form.id);
      return;
    }

    formTestResult.value = await api.testProviderDraft(payload);
  } catch (err) {
    formTestResult.value = {
      ok: false,
      latency_ms: 0,
      message: err instanceof Error ? err.message : String(err),
      models: [],
    };
  } finally {
    testingForm.value = false;
    // Cache test result in shared store
    if (form.id && formTestResult.value) {
      testStore.setResult(form.id, formTestResult.value);
    }
    // Refresh last test log
    if (form.id) {
      try {
        const logs = await api.getLatestTestLogs();
        lastTestLog.value = logs.find((l) => l.provider_id === form.id) ?? lastTestLog.value;
      } catch { /* ignore */ }
    }
  }
}

function addModelRow() {
  form.models.push({ registry_id: "" });
}

function removeModelRow(index: number) {
  if (form.models.length <= 1) {
    return;
  }
  form.models.splice(index, 1);
}

function updateAnthropicSlot(tier: ClaudeModelTier, registryId: string) {
  const slot = form.models.find((entry) => entry.tier === tier);
  if (!slot) {
    return;
  }
  slot.registry_id = registryId;
}

function onProtocolChange() {
  if (!form.id) {
    form.base_url = DEFAULT_BASE_URLS[form.protocol];
  }
}

function applyRegistryToModel(modelIndex: number, registryId: string) {
  const def = registryModels.value.find((m) => m.model_ref === registryId);
  if (!def) return;
  const model = form.models[modelIndex];
  if (!model) return;
  model.registry_id = def.model_ref;
  model.is_customized = false;
  model.pricing = def.pricing ? { ...def.pricing } : emptyPricing();
  model.max_context = undefined;
}

function applyRegistryToTier(tier: ClaudeModelTier, registryId: string) {
  const def = registryModels.value.find((m) => m.model_ref === registryId);
  if (!def) return;
  const slot = form.models.find((m) => m.tier === tier);
  if (!slot) return;
  slot.registry_id = def.model_ref;
  slot.is_customized = false;
  slot.pricing = def.pricing ? { ...def.pricing } : emptyPricing();
  slot.max_context = undefined;
}

watch(
  () => form.protocol,
  (next, prev) => {
    if (prev !== undefined) {
      onProtocolChange();
    }
    if (next === "anthropic_compatible" && !form.id) {
      syncAnthropicModels();
    }
  },
);

watch(
  () => nav.providerEditId.value,
  () => {
    void loadForm();
  },
);

onMounted(() => {
  void loadForm();
  void loadRegistry();
});
</script>

<template>
  <div class="provider-edit">
    <div class="page-header">
      <button class="btn btn-sm" type="button" @click="nav.closeProviderEdit()">← 返回列表</button>
      <h2 class="page-title">{{ pageTitle }}</h2>
      <span v-if="isEditing" class="edit-badge">ID: {{ nav.providerEditId.value?.slice(0, 8) }}…</span>
    </div>

    <div v-if="loading" class="empty">加载中…</div>

    <div v-else class="edit-layout">
      <!-- Connection Section -->
      <section class="edit-section">
        <div class="section-header">
          <span class="section-icon section-icon-conn">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none"><path d="M8 1a4 4 0 0 1 4 4v2a4 4 0 0 1-8 0V5a4 4 0 0 1 4-4Z" stroke="currentColor" stroke-width="1.4"/><path d="M4.5 13.5h7M8 9v4.5" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>
          </span>
          <div>
            <div class="section-title">连接配置</div>
            <div class="section-sub">设置 Provider 名称、协议与访问凭证</div>
          </div>
        </div>
        <div class="form-grid">
          <label>
            名称
            <input v-model="form.name" placeholder="例如：Anthropic 官方" />
          </label>
          <label>
            协议类型
            <div class="protocol-select-wrap">
              <select v-model="form.protocol">
                <option value="open_ai_compatible">OpenAI 兼容</option>
                <option value="anthropic_compatible">Anthropic 兼容（Claude）</option>
              </select>
              <span class="protocol-badge" :class="isAnthropicForm ? 'anthropic' : 'openai'">
                {{ isAnthropicForm ? 'Claude' : 'OpenAI' }}
              </span>
            </div>
          </label>
          <label class="span-2">
            Base URL
            <input
              v-model="form.base_url"
              :placeholder="
                isAnthropicForm ? 'https://api.anthropic.com' : 'https://api.example.com/v1'
              "
            />
          </label>
          <label class="span-2">
            API Key
            <div class="key-input-wrap">
              <input
                v-model="form.api_key"
                type="password"
                :placeholder="
                  form.id
                    ? storedHasKey
                      ? '已加密保存，留空则保留现有密钥'
                      : '尚未配置，填写后保存'
                    : '必填，保存后加密写入本地 Stronghold vault'
                "
              />
              <span v-if="form.id && storedHasKey && !form.api_key" class="key-stored-badge">
                <svg width="12" height="12" viewBox="0 0 12 12" fill="none"><path d="M2.5 6.5 5 9l4.5-6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>
                Stronghold 加密存储
              </span>
            </div>
          </label>
          <label class="span-2">
            代理地址（可选）
            <input
              v-model="form.proxy_url"
              placeholder="http://127.0.0.1:7890 或 socks5://127.0.0.1:1080"
            />
            <span class="proxy-hint">支持 HTTP / SOCKS5 代理，留空则直连上游</span>
          </label>
        </div>
      </section>

      <!-- Anthropic Tier Section -->
      <section v-if="isAnthropicForm" class="edit-section">
        <div class="section-header">
          <span class="section-icon section-icon-anthropic">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none"><rect x="2" y="3" width="12" height="10" rx="2" stroke="currentColor" stroke-width="1.4"/><path d="M5 7h6M5 10h4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>
          </span>
          <div>
            <div class="section-title">Claude 模型分层</div>
            <div class="section-sub">按主模型、Opus、Sonnet、Haiku 四层配置；每层填写当前上游模型 ID</div>
          </div>
        </div>
        <div class="tier-tabs">
          <button
            v-for="tier in CLAUDE_TIER_ORDER"
            :key="tier"
            class="tier-tab"
            :class="{ active: activeTier === tier }"
            type="button"
            @click="activeTier = tier"
          >
            {{ CLAUDE_TIER_DEFS[tier].label }}
          </button>
        </div>
        <div v-if="activeTierSlot" class="claude-tier-card">
          <div class="claude-tier-head">
            <strong>{{ CLAUDE_TIER_DEFS[activeTier].label }}</strong>
            <span>{{ CLAUDE_TIER_DEFS[activeTier].description }}</span>
          </div>
          <div class="model-field-grid">
            <label>
              上游模型 ID
              <input
                :value="activeTierSlot.registry_id"
                :placeholder="CLAUDE_TIER_DEFS[activeTier].placeholder"
                @input="updateAnthropicSlot(activeTier, ($event.target as HTMLInputElement).value)"
              />
            </label>
            <label>
              从注册表选择
              <select
                :value="activeTierSlot.registry_id ?? ''"
                @change="applyRegistryToTier(activeTier, ($event.target as HTMLSelectElement).value)"
              >
                <option value="">— 手动配置 —</option>
                <option
                  v-for="def in registryOptions"
                  :key="def.model_ref"
                  :value="def.model_ref"
                >
                  {{ def.name }}
                </option>
              </select>
            </label>
            <label>
              上下文窗口
              <input
                v-model="tierContextDisplay"
                type="text"
                placeholder="留空则使用 provider 默认值"
              />
            </label>
          </div>
          <div class="pricing-grid">
            <label>
              输入 $/1M
              <input
                v-model.number="activeTierSlot.pricing!.input_per_million"
                type="number"
                min="0"
                step="0.001"
              />
            </label>
            <label>
              输出 $/1M
              <input
                v-model.number="activeTierSlot.pricing!.output_per_million"
                type="number"
                min="0"
                step="0.001"
              />
            </label>
            <label>
              缓存读 $/1M
              <input
                v-model.number="activeTierSlot.pricing!.cache_read_per_million"
                type="number"
                min="0"
                step="0.001"
              />
            </label>
            <label>
              缓存写 $/1M
              <input
                v-model.number="activeTierSlot.pricing!.cache_write_per_million"
                type="number"
                min="0"
                step="0.001"
              />
            </label>
          </div>
        </div>
        <p class="pricing-hint">
          未填写单价的模型，用量统计中的花费将显示为「部分未知」。单价单位：USD / 100 万 token。
        </p>
      </section>

      <!-- OpenAI Model Section -->
      <section v-else class="edit-section">
        <div class="section-header">
          <span class="section-icon section-icon-openai">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none"><circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="1.4"/><path d="M8 4v4l3 2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>
          </span>
          <div>
            <div class="section-title">模型与别名</div>
            <div class="section-sub">配置此 Provider 支持的模型列表与定价信息</div>
          </div>
        </div>
        <div class="btn-row" style="margin-bottom: 12px">
          <button class="btn btn-sm btn-accent-ghost" type="button" @click="addModelRow">
            <svg width="14" height="14" viewBox="0 0 14 14" fill="none"><path d="M7 3v8M3 7h8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
            添加模型
          </button>
        </div>
        <div class="model-card-stack">
          <div v-for="(model, index) in form.models" :key="index" class="model-card">
            <div class="model-card-header">
              <span class="model-card-index">#{{ index + 1 }}</span>
              <button
                class="btn btn-sm btn-ghost model-card-remove"
                type="button"
                :disabled="form.models.length <= 1"
                @click="removeModelRow(index)"
              >
                <svg width="14" height="14" viewBox="0 0 14 14" fill="none"><path d="M3.5 3.5l7 7M10.5 3.5l-7 7" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>
                删除
              </button>
            </div>
            <div class="model-card-main">
              <div class="model-field-grid">
                <label>
                  模型引用键
                  <input v-model="model.registry_id" placeholder="注册表中的 model_ref" />
                </label>
                <label>
                  从注册表选择
                  <select
                    :value="model.registry_id ?? ''"
                    @change="applyRegistryToModel(index, ($event.target as HTMLSelectElement).value)"
                  >
                    <option value="">— 手动配置 —</option>
                    <option
                      v-for="def in registryOptions"
                      :key="def.model_ref"
                      :value="def.model_ref"
                    >
                      {{ def.name }}
                    </option>
                  </select>
                </label>
                <label>
                  上下文窗口
                  <input
                    :value="modelContextDisplay(index)"
                    type="text"
                    placeholder="留空则继承注册表，支持 1M、200K 等格式"
                    @input="setModelContext(index, ($event.target as HTMLInputElement).value)"
                  />
                </label>
              </div>
              <div class="pricing-grid">
                <label>
                  输入 $/1M
                  <input
                    v-model.number="model.pricing!.input_per_million"
                    type="number"
                    min="0"
                    step="0.001"
                  />
                </label>
                <label>
                  输出 $/1M
                  <input
                    v-model.number="model.pricing!.output_per_million"
                    type="number"
                    min="0"
                    step="0.001"
                  />
                </label>
                <label>
                  缓存读 $/1M
                  <input
                    v-model.number="model.pricing!.cache_read_per_million"
                    type="number"
                    min="0"
                    step="0.001"
                  />
                </label>
                <label>
                  缓存写 $/1M
                  <input
                    v-model.number="model.pricing!.cache_write_per_million"
                    type="number"
                    min="0"
                    step="0.001"
                  />
                </label>
              </div>
            </div>
          </div>
        </div>
        <p class="pricing-hint">
          未填写单价的模型，用量统计中的花费将显示为「部分未知」。单价单位：USD / 100 万 token。
        </p>
      </section>

      <!-- Test & Save Section -->
      <section class="edit-section edit-section-footer">
        <label class="checkbox-row">
          <input v-model="form.enabled" type="checkbox" />
          <span class="checkbox-label">启用此 Provider</span>
        </label>

        <div class="provider-test-panel">
          <div class="btn-row">
            <button
              class="btn btn-sm btn-accent-ghost"
              type="button"
              :disabled="testingForm"
              @click="testProviderForm"
            >
              <svg v-if="!testingForm" width="14" height="14" viewBox="0 0 14 14" fill="none"><path d="M7 1v6l4 2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/><circle cx="7" cy="7" r="6" stroke="currentColor" stroke-width="1.4"/></svg>
              <span v-if="testingForm" class="spinner"></span>
              {{ testingForm ? "测试中…" : "测试连通性" }}
            </button>
          </div>
          <div
            v-if="formTestResult"
            class="provider-test-result"
            :class="formTestResult.ok ? 'ok' : 'err'"
          >
            <span class="provider-test-status">{{ formTestResult.ok ? "成功" : "失败" }}</span>
            <span>{{ formatTestSummary(formTestResult) }}</span>
          </div>
          <div v-if="formTestResult?.model_results?.length" class="model-test-results">
            <div v-for="mr in formTestResult.model_results" :key="mr.model" class="model-test-row" :class="mr.ok ? 'ok' : 'err'">
              <span class="model-test-status">{{ mr.ok ? "✓" : "✗" }}</span>
              <code class="model-test-name">{{ mr.model }}</code>
              <span class="model-test-latency">{{ mr.latency_ms }}ms</span>
              <span v-if="mr.upstream_connect_ms != null" class="model-test-detail">连接 {{ mr.upstream_connect_ms }}ms</span>
              <span v-if="mr.ttft_ms != null" class="model-test-detail">TTFT {{ mr.ttft_ms }}ms</span>
              <span v-if="mr.error" class="model-test-error">{{ mr.error }}</span>
            </div>
          </div>
          <p v-if="lastTestLog" class="last-test-info">{{ formatLastTestInfo(lastTestLog) }}</p>
          <p v-if="formNotice" class="provider-test-hint err-text">{{ formNotice }}</p>
          <p v-else class="provider-test-hint">
            保存前可先发送最小对话请求验证连通性；编辑已有 Provider 时若 API Key 留空，将使用 Stronghold 中已保存的密钥。
          </p>
        </div>

        <div class="btn-row save-row">
          <button class="btn btn-primary btn-save" :disabled="saving" @click="saveProvider">
            {{ saving ? "保存中…" : "保存" }}
          </button>
          <button class="btn" type="button" @click="nav.closeProviderEdit()">取消</button>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.provider-edit {
  display: flex;
  flex-direction: column;
  gap: 0;
}

.edit-layout {
  display: flex;
  flex-direction: column;
  gap: 20px;
}

/* Section cards */
.edit-section {
  background: var(--bg-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-lg);
  padding: 24px;
  box-shadow: var(--shadow-sm);
  position: relative;
  overflow: hidden;
}

.edit-section::before {
  content: "";
  position: absolute;
  inset: 0 0 auto;
  height: 3px;
  background: var(--gradient-brand);
  opacity: 0.5;
}

.edit-section-footer {
  background: var(--bg-elevated);
  border: 1px solid var(--border);
}

.edit-section-footer::before {
  height: 3px;
  background: linear-gradient(
    90deg,
    var(--accent-muted) 0%,
    var(--violet) 40%,
    var(--cyan) 100%
  );
  opacity: 0.45;
}

/* Section header */
.section-header {
  display: flex;
  align-items: flex-start;
  gap: 14px;
  margin-bottom: 20px;
}

.section-icon {
  width: 36px;
  height: 36px;
  border-radius: 10px;
  display: grid;
  place-items: center;
  flex-shrink: 0;
}

.section-icon-conn {
  background: var(--accent-soft);
  color: var(--accent);
  border: 1px solid color-mix(in srgb, var(--accent) 20%, transparent);
}

.section-icon-anthropic {
  background: var(--violet);
  color: #fff;
  border: 1px solid color-mix(in srgb, var(--violet) 30%, transparent);
  box-shadow: 0 2px 8px color-mix(in srgb, var(--violet) 20%, transparent);
}

.section-icon-openai {
  background: var(--cyan);
  color: #000;
  border: 1px solid color-mix(in srgb, var(--cyan) 30%, transparent);
  box-shadow: 0 2px 8px color-mix(in srgb, var(--cyan) 20%, transparent);
}

.section-title {
  font-size: 0.95rem;
  font-weight: 700;
  color: var(--text);
  letter-spacing: -0.01em;
}

.section-sub {
  font-size: 0.8rem;
  color: var(--text-dim);
  margin-top: 2px;
  line-height: 1.45;
}

/* Edit badge */
.edit-badge {
  font-family: var(--mono);
  font-size: 0.72rem;
  color: var(--text-dim);
  background: var(--bg-hover);
  border: 1px solid var(--border-subtle);
  border-radius: 999px;
  padding: 2px 10px;
  margin-left: auto;
}

/* Protocol badge */
.protocol-select-wrap {
  position: relative;
  display: grid;
  gap: 8px;
}

.protocol-badge {
  display: inline-flex;
  align-items: center;
  gap: 4px;
  font-size: 0.72rem;
  font-weight: 600;
  padding: 3px 10px;
  border-radius: 999px;
  width: fit-content;
}

.protocol-badge.anthropic {
  background: color-mix(in srgb, var(--violet) 14%, transparent);
  color: var(--violet);
  border: 1px solid color-mix(in srgb, var(--violet) 30%, var(--border));
}

.protocol-badge.openai {
  background: color-mix(in srgb, var(--cyan) 12%, transparent);
  color: var(--cyan);
  border: 1px solid color-mix(in srgb, var(--cyan) 30%, var(--border));
}

/* Key input */
.key-input-wrap {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.key-input-wrap input {
  width: 100%;
}

.key-stored-badge {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  font-size: 0.78rem;
  color: var(--green);
  background: var(--green-soft);
  border: 1px solid color-mix(in srgb, var(--green) 25%, var(--border));
  border-radius: 999px;
  padding: 4px 12px;
  width: fit-content;
}

.proxy-hint {
  font-size: 0.75rem;
  color: var(--text-dim);
  margin-top: 4px;
}

/* Tier tabs */
.tier-tabs {
  display: flex;
  gap: 3px;
  margin-bottom: 16px;
  background: var(--bg);
  border-radius: var(--radius);
  padding: 4px;
  border: 1px solid var(--border-subtle);
}

.tier-tab {
  flex: 1;
  padding: 9px 12px;
  border: none;
  background: transparent;
  color: var(--text-dim);
  font-size: 0.85rem;
  font-weight: 500;
  cursor: pointer;
  border-radius: calc(var(--radius) - 3px);
  transition: all var(--transition);
}

.tier-tab:hover {
  color: var(--text);
  background: var(--bg-hover);
}

.tier-tab.active {
  color: #fff;
  background: var(--gradient-brand);
  box-shadow: 0 2px 8px var(--accent-glow);
  font-weight: 600;
}

/* Pricing */
.pricing-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 12px;
  margin-top: 16px;
  padding-top: 16px;
  border-top: 1px solid var(--border-subtle);
}

.pricing-grid label {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 0.8rem;
  color: var(--text-dim);
  font-weight: 500;
}

.pricing-grid input {
  width: 100%;
}

.pricing-hint {
  margin: 14px 0 0;
  color: var(--text-dim);
  font-size: 0.78rem;
  line-height: 1.5;
  padding: 10px 14px;
  background: var(--bg);
  border-radius: var(--radius-sm);
  border: 1px dashed var(--border-subtle);
}

/* Model cards */
.model-card {
  display: flex;
  flex-direction: column;
  gap: 0;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg);
  padding: 0;
  transition: border-color var(--transition), box-shadow var(--transition);
}

.model-card:hover {
  border-color: color-mix(in srgb, var(--accent) 25%, var(--border));
  box-shadow: 0 2px 12px color-mix(in srgb, var(--accent) 8%, transparent);
}

.model-card-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 16px;
  border-bottom: 1px solid var(--border-subtle);
  background: color-mix(in srgb, var(--accent) 4%, var(--bg));
}

.model-card-index {
  font-family: var(--mono);
  font-size: 0.78rem;
  font-weight: 600;
  color: var(--accent);
  background: var(--accent-soft);
  border-radius: 999px;
  padding: 2px 10px;
}

.model-card-main {
  display: grid;
  gap: 12px;
  padding: 16px;
  min-width: 0;
}

.model-field-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}

.model-field-grid label {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 0.82rem;
  color: var(--text-dim);
  font-weight: 500;
}

.model-field-grid input,
.model-field-grid select {
  width: 100%;
}

/* Claude tier card */
.claude-tier-card {
  border: 1px solid color-mix(in srgb, var(--violet) 20%, var(--border-subtle));
  border-radius: var(--radius);
  background: color-mix(in srgb, var(--violet) 3%, var(--bg));
  padding: 18px 20px;
}

.claude-tier-head {
  display: flex;
  flex-direction: column;
  gap: 4px;
  margin-bottom: 16px;
  padding-bottom: 12px;
  border-bottom: 1px solid var(--border-subtle);
}

.claude-tier-head strong {
  color: var(--violet);
  font-size: 0.95rem;
}

.claude-tier-head span {
  color: var(--text-dim);
  font-size: 0.78rem;
  line-height: 1.45;
}

/* Ghost button */
.btn-ghost {
  background: transparent;
  border-color: transparent;
  color: var(--text-dim);
}

.btn-ghost:hover:not(:disabled) {
  color: var(--rose);
  background: var(--rose-soft);
  border-color: transparent;
}

/* Accent ghost button */
.btn-accent-ghost {
  background: var(--accent-soft);
  border-color: color-mix(in srgb, var(--accent) 25%, var(--border));
  color: var(--accent);
}

.btn-accent-ghost:hover:not(:disabled) {
  background: color-mix(in srgb, var(--accent) 18%, var(--bg-elevated));
  border-color: var(--accent);
}

.btn-row .btn-sm:hover:not(:disabled) {
  background: var(--bg-elevated);
  border-color: var(--border);
}

/* Checkbox */
.checkbox-label {
  font-size: 0.88rem;
  color: var(--text);
  font-weight: 500;
}

/* Save row */
.save-row {
  justify-content: flex-end;
  margin-top: 20px;
  padding-top: 20px;
  border-top: 1px solid var(--border-subtle);
}

.btn-save {
  min-width: 120px;
  font-weight: 600;
  letter-spacing: 0.02em;
}

/* Spinner */
.spinner {
  display: inline-block;
  width: 14px;
  height: 14px;
  border: 2px solid var(--accent-soft);
  border-top-color: var(--accent);
  border-radius: 50%;
  animation: spin 0.6s linear infinite;
}

@keyframes spin {
  to {
    transform: rotate(360deg);
  }
}

@media (max-width: 700px) {
  .edit-section {
    padding: 16px;
  }

  .pricing-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .model-field-grid {
    grid-template-columns: 1fr;
  }
}
</style>
