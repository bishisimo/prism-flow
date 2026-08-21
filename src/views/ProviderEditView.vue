<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import { useProviderTestStore } from "../composables/useProviderTestStore";
import {
  cloneModel,
  CLAUDE_TIER_DEFS,
  CLAUDE_TIER_ORDER,
  BUILTIN_PROVIDER_PRESETS,
  emptyPricing,
  ensureModelPricing,
  getProviderPreset,
  presetsForProtocol,
  registryModelsForProtocol,
  type ProviderPresetId,
} from "../providerPresets";
import { formatDurationMs } from "../utils/formatDuration";
import { formatTokenDisplay, parseTokenInput } from "../utils/tokenInput";
import type {
  BalanceInfo,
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
  base_url: "",
  api_key: "",
  models: [{ registry_id: "", published: true, pricing: emptyPricing() }],
  enabled: true,
  proxy_url: "",
  channel_kind: null,
  allow_passthrough: false,
});

const syncing = ref(false);
const balanceLoading = ref(false);
const balanceInfo = ref<BalanceInfo | null>(null);

const isEditing = computed(() => Boolean(nav.providerEditId.value));
const pageTitle = computed(() => (isEditing.value ? "编辑 Provider" : "新建 Provider"));

const isAnthropicForm = computed(() => form.protocol === "anthropic_compatible");
const supportsBalance = computed(() => form.channel_kind === "deep_seek");
const hasUsableApiKey = computed(
  () => Boolean(form.api_key?.trim()) || (Boolean(form.id) && storedHasKey.value),
);

function modelContextDisplay(index: number): string {
  return formatTokenDisplay(form.models[index]?.max_context);
}
function setModelContext(index: number, raw: string) {
  const model = form.models[index];
  if (model) model.max_context = parseTokenInput(raw);
}

function applyProvider(provider: Provider) {
  form.id = provider.id;
  form.name = provider.name;
  form.protocol = provider.protocol;
  form.base_url = provider.base_url;
  form.api_key = "";
  form.models = provider.models.length
    ? provider.models.map((m) => {
        const cloned = cloneModel(m);
        ensureModelPricing(cloned);
        return cloned;
      })
    : presetsForProtocol(provider.protocol).map((m) => {
        const cloned = cloneModel(m);
        ensureModelPricing(cloned);
        return cloned;
      });
  form.enabled = provider.enabled;
  storedHasKey.value = provider.has_api_key ?? false;
  form.proxy_url = provider.proxy_url ?? "";
  form.channel_kind = provider.channel_kind ?? null;
  form.allow_passthrough = provider.allow_passthrough ?? false;
}

function resetCreateForm() {
  form.id = undefined;
  form.name = "";
  form.protocol = "open_ai_compatible";
  form.base_url = "";
  form.api_key = "";
  form.models = [{ registry_id: "", pricing: emptyPricing(), published: true }];
  form.enabled = true;
  form.proxy_url = "";
  form.channel_kind = null;
  form.allow_passthrough = false;
  storedHasKey.value = false;
  balanceInfo.value = null;
}

function applyBuiltinPreset(presetId: ProviderPresetId) {
  const preset = getProviderPreset(presetId);
  if (!preset) return;
  const defaults = preset.defaults();
  form.name = defaults.name;
  form.protocol = defaults.protocol;
  form.base_url = defaults.base_url;
  form.channel_kind = defaults.channel_kind;
  form.allow_passthrough = defaults.allow_passthrough;
  form.models = defaults.models.map((m) => {
    const cloned = cloneModel(m);
    ensureModelPricing(cloned);
    return cloned;
  });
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
  ensureModelPricing(model);
}

function setModelTier(index: number, raw: string) {
  const model = form.models[index];
  if (!model) return;
  model.tier = (raw || undefined) as ClaudeModelTier | undefined;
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
      if (nav.providerCreatePreset.value) {
        applyBuiltinPreset(nav.providerCreatePreset.value);
      }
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
  const models = form.models
    .filter((model) => model.registry_id.trim())
    .map((model) => ({
      ...model,
      registry_id: model.registry_id.trim(),
      tier: model.tier || undefined,
      published: model.published !== false,
    }));

  if (!models.length) {
    formNotice.value = "请至少配置一个模型";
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
    return `${formatDurationMs(result.latency_ms)} · ${okCount}/${result.model_results.length} 模型成功 · ${result.message}`;
  }
  return `${formatDurationMs(result.latency_ms)} · ${result.message}`;
}

function formatLastTestInfo(log: RequestLogEntry): string {
  const time = new Date(log.timestamp).toLocaleString();
  const status = log.status >= 200 && log.status < 300 ? "成功" : `失败 (HTTP ${log.status})`;
  const parts = [`状态: ${status}`, `上次测试: ${time}`];
  if (log.upstream_connect_ms != null) parts.push(`连接: ${formatDurationMs(log.upstream_connect_ms)}`);
  if (log.ttft_ms != null) parts.push(`TTFT: ${formatDurationMs(log.ttft_ms)}`);
  parts.push(`总计: ${formatDurationMs(log.latency_ms)}`);
  return parts.join(" · ");
}

function buildFormTestPayload() {
  const models = form.models.filter((model) => model.registry_id.trim());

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
        message: "请至少配置一个模型后再测试",
        models: [],
      };
      return;
    }

    // 始终按表单当前协议/地址探测（含未保存的协议切换），不要回落到已保存配置。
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
  form.models.push({ registry_id: "", published: true, pricing: emptyPricing() });
}

async function syncModelsFromUpstream() {
  if (!hasUsableApiKey.value) {
    formNotice.value = "请先填写 API Key，再同步上游模型";
    return;
  }
  syncing.value = true;
  formNotice.value = "";
  try {
    // 已保存且未改 Key：落盘同步；新建或正在改 Key：按表单草稿拉取并合并到表单
    // 新导入默认不发布，需在模型库存中勾选或一键发布
    if (form.id && !form.api_key?.trim()) {
      const result = await api.syncProviderModels(form.id, false);
      formNotice.value = `${result.message}。新导入默认未发布，请在下方勾选或「全部发布」`;
      const providers = await api.listProviders();
      const provider = providers.find((entry) => entry.id === form.id);
      if (provider) applyProvider(provider);
      return;
    }

    const remote = await api.listProviderRemoteModelsDraft(buildFormTestPayload());
    const existing = new Set(
      form.models.map((m) => m.registry_id.trim()).filter(Boolean),
    );
    let imported = 0;
    for (const item of remote) {
      const id = item.id.trim();
      if (!id || existing.has(id)) continue;
      existing.add(id);
      form.models.push({
        registry_id: id,
        published: false,
        pricing: emptyPricing(),
      });
      imported += 1;
    }
    // 去掉仅作占位的空行
    form.models = form.models.filter((m) => m.registry_id.trim());
    if (!form.models.length) {
      form.models = [{ registry_id: "", published: true, pricing: emptyPricing() }];
    }
    const saveHint = form.id ? "保存后写入配置" : "保存后生效";
    formNotice.value =
      imported > 0
        ? `已拉取上游 ${remote.length} 个模型，新导入 ${imported} 个（未发布，${saveHint}）。可在下方勾选或「全部发布」`
        : `上游 ${remote.length} 个模型均已在库存中，无新导入`;
  } catch (err) {
    formNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    syncing.value = false;
  }
}

function publishAllModels() {
  let count = 0;
  for (const model of form.models) {
    if (!model.registry_id.trim()) continue;
    if (model.published === false) {
      model.published = true;
      count += 1;
    }
  }
  formNotice.value =
    count > 0
      ? `已将 ${count} 个模型设为对外发布（保存后生效）`
      : "没有未发布的模型";
}

const unpublishedCount = computed(
  () =>
    form.models.filter((m) => m.registry_id.trim() && m.published === false).length,
);

async function refreshBalance() {
  if (!supportsBalance.value) {
    formNotice.value = "当前渠道不支持余额查询";
    return;
  }
  if (!hasUsableApiKey.value) {
    formNotice.value = "请先填写 API Key，再查询余额";
    return;
  }
  balanceLoading.value = true;
  try {
    balanceInfo.value =
      form.id && !form.api_key?.trim()
        ? await api.getProviderBalance(form.id)
        : await api.getProviderBalanceDraft(buildFormTestPayload());
    if (!balanceInfo.value) {
      formNotice.value = "当前渠道不支持余额查询";
    }
  } catch (err) {
    formNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    balanceLoading.value = false;
  }
}

function removeModelRow(index: number) {
  if (form.models.length <= 1) {
    return;
  }
  form.models.splice(index, 1);
}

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
                <option value="open_ai_compatible">OpenAI Chat Completions（/v1/chat/completions）</option>
                <option value="openai_responses">OpenAI Responses（/v1/responses · Codex 推荐）</option>
                <option value="anthropic_compatible">Anthropic Messages（/v1/messages）</option>
              </select>
              <span class="protocol-badge" :class="isAnthropicForm ? 'anthropic' : 'openai'">
                {{
                  isAnthropicForm
                    ? "Anthropic"
                    : form.protocol === "openai_responses"
                      ? "Responses"
                      : "Chat"
                }}
              </span>
            </div>
          </label>
          <label class="span-2">
            Base URL
            <input
              v-model="form.base_url"
              :placeholder="
                isAnthropicForm
                  ? '例如 https://api.example.com/anthropic'
                  : '例如 https://api.example.com/v1'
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
          <label class="span-2 checkbox-row">
            <input v-model="form.allow_passthrough" type="checkbox" />
            优先用此渠道接收未映射的模型名
          </label>
          <div v-if="!isEditing" class="span-2 preset-row">
            <button
              v-for="preset in BUILTIN_PROVIDER_PRESETS"
              :key="preset.id"
              class="btn btn-sm"
              type="button"
              @click="applyBuiltinPreset(preset.id)"
            >
              快捷：{{ preset.label }}
            </button>
            <span class="proxy-hint">预填官方地址与渠道能力；仍可自由修改</span>
          </div>
          <div class="span-2 sync-row">
            <button
              class="btn btn-sm"
              type="button"
              :disabled="syncing || !hasUsableApiKey"
              @click="syncModelsFromUpstream"
            >
              {{ syncing ? "同步中…" : "同步上游模型" }}
            </button>
            <span v-if="!hasUsableApiKey" class="proxy-hint">填写 API Key 后可拉取模型 / 查询余额</span>
          </div>
          <div
            v-if="supportsBalance"
            class="span-2 balance-panel"
            :class="{
              'has-result': Boolean(balanceInfo),
              available: balanceInfo?.is_available === true,
              unavailable: balanceInfo?.is_available === false,
            }"
          >
            <div class="balance-panel-head">
              <div>
                <div class="balance-panel-title">账户余额</div>
                <div class="balance-panel-sub">聚合展示渠道可用额度与分币种明细</div>
              </div>
              <button
                class="btn btn-sm"
                type="button"
                :disabled="balanceLoading || !hasUsableApiKey"
                @click="refreshBalance"
              >
                {{ balanceLoading ? "查询中…" : "查询余额" }}
              </button>
            </div>
            <div v-if="balanceInfo" class="balance-panel-body">
              <div
                class="balance-status"
                :class="balanceInfo.is_available ? 'ok' : 'warn'"
              >
                {{ balanceInfo.is_available ? "余额充足，可调用 API" : "余额不足或不可用" }}
              </div>
              <div v-if="balanceInfo.balances.length" class="balance-currencies">
                <div
                  v-for="b in balanceInfo.balances"
                  :key="b.currency"
                  class="balance-currency"
                >
                  <div class="balance-currency-code">{{ b.currency }}</div>
                  <div class="balance-currency-total">{{ b.total_balance }}</div>
                  <div class="balance-currency-meta">
                    <span v-if="b.granted_balance">赠送 {{ b.granted_balance }}</span>
                    <span v-if="b.topped_up_balance">充值 {{ b.topped_up_balance }}</span>
                  </div>
                </div>
              </div>
              <div v-else class="balance-empty-detail">上游未返回分币种明细</div>
            </div>
            <div v-else class="balance-panel-placeholder">
              {{ hasUsableApiKey ? "点击「查询余额」拉取账户信息" : "填写 API Key 后可查询" }}
            </div>
          </div>
        </div>
      </section>

      <!-- 统一模型库存（OpenAI / Anthropic 相同） -->
      <section class="edit-section inventory-section">
        <div class="section-header inventory-header">
          <span class="section-icon" :class="isAnthropicForm ? 'section-icon-anthropic' : 'section-icon-openai'">
            <svg v-if="isAnthropicForm" width="16" height="16" viewBox="0 0 16 16" fill="none"><rect x="2" y="3" width="12" height="10" rx="2" stroke="currentColor" stroke-width="1.4"/><path d="M5 7h6M5 10h4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>
            <svg v-else width="16" height="16" viewBox="0 0 16 16" fill="none"><circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="1.4"/><path d="M8 4v4l3 2" stroke="currentColor" stroke-width="1.4" stroke-linecap="round" stroke-linejoin="round"/></svg>
          </span>
          <div class="inventory-header-text">
            <div class="inventory-title-row">
              <div class="section-title">模型库存</div>
              <span class="inventory-count">{{ form.models.length }}</span>
            </div>
            <div class="section-sub">
              挂载上游模型；勾选发布后进入公开目录。
              <template v-if="isAnthropicForm">
                Claude 发现别名仅用于
                <code>/anthropic/v1/models</code>
                投影，不是 Provider 分层。
              </template>
            </div>
          </div>
          <div class="inventory-actions">
            <button class="btn btn-sm btn-accent-ghost" type="button" @click="addModelRow">
              <svg width="14" height="14" viewBox="0 0 14 14" fill="none"><path d="M7 3v8M3 7h8" stroke="currentColor" stroke-width="1.5" stroke-linecap="round"/></svg>
              添加
            </button>
            <button
              class="btn btn-sm"
              type="button"
              :disabled="unpublishedCount === 0"
              @click="publishAllModels"
            >
              全部发布{{ unpublishedCount > 0 ? `（${unpublishedCount}）` : "" }}
            </button>
          </div>
        </div>

        <div class="model-card-stack">
          <article
            v-for="(model, index) in form.models"
            :key="index"
            class="model-card"
            :class="{ 'is-published': model.published !== false, 'is-draft': model.published === false }"
          >
            <div class="model-card-toolbar">
              <div class="model-card-identity">
                <span class="model-card-ord">{{ String(index + 1).padStart(2, "0") }}</span>
                <code class="model-card-ref" :title="model.registry_id || undefined">
                  {{ model.registry_id.trim() || "未命名模型" }}
                </code>
                <span class="pub-pill" :class="model.published !== false ? 'on' : 'off'">
                  {{ model.published !== false ? "已发布" : "未发布" }}
                </span>
              </div>
              <div class="model-card-toolbar-actions">
                <label class="publish-switch" :class="{ active: model.published !== false }">
                  <input v-model="model.published" type="checkbox" />
                  <span class="publish-switch-track" aria-hidden="true" />
                  <span class="publish-switch-label">对外发布</span>
                </label>
                <button
                  class="model-card-remove"
                  type="button"
                  title="删除模型"
                  aria-label="删除模型"
                  :disabled="form.models.length <= 1"
                  @click="removeModelRow(index)"
                >
                  <svg width="14" height="14" viewBox="0 0 14 14" fill="none"><path d="M3.5 3.5l7 7M10.5 3.5l-7 7" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>
                </button>
              </div>
            </div>

            <div class="model-card-body">
              <div class="model-id-grid">
                <label>
                  模型引用键
                  <input v-model="model.registry_id" placeholder="model_ref / 上游模型 ID" />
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
              </div>

              <div class="model-meta-grid" :class="{ 'has-tier': isAnthropicForm }">
                <label v-if="isAnthropicForm">
                  Claude 发现别名
                  <select
                    :value="model.tier ?? ''"
                    @change="setModelTier(index, ($event.target as HTMLSelectElement).value)"
                  >
                    <option value="">无（仅公开 registry_id）</option>
                    <option v-for="tier in CLAUDE_TIER_ORDER" :key="tier" :value="tier">
                      {{ CLAUDE_TIER_DEFS[tier].label }} → {{ CLAUDE_TIER_DEFS[tier].aliases[0] }}
                    </option>
                  </select>
                </label>
                <label>
                  上下文窗口
                  <input
                    :value="modelContextDisplay(index)"
                    type="text"
                    placeholder="留空继承注册表 · 如 200K、1M"
                    @input="setModelContext(index, ($event.target as HTMLInputElement).value)"
                  />
                </label>
              </div>

              <div class="pricing-block">
                <div class="pricing-block-label">单价 · USD / 1M tokens</div>
                <div class="pricing-grid">
                  <label>
                    输入
                    <input
                      v-model.number="model.pricing!.input_per_million"
                      type="number"
                      min="0"
                      step="0.001"
                    />
                  </label>
                  <label>
                    输出
                    <input
                      v-model.number="model.pricing!.output_per_million"
                      type="number"
                      min="0"
                      step="0.001"
                    />
                  </label>
                  <label>
                    缓存读
                    <input
                      v-model.number="model.pricing!.cache_read_per_million"
                      type="number"
                      min="0"
                      step="0.001"
                    />
                  </label>
                  <label>
                    缓存写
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
          </article>
        </div>

        <p class="pricing-hint">
          未填单价的模型，用量花费会显示为「部分未知」。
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
            <div v-for="mr in formTestResult.model_results" :key="`${mr.model}-${mr.probe_kind ?? 'x'}`" class="model-test-row" :class="mr.ok ? 'ok' : 'err'">
              <span class="model-test-status">{{ mr.ok ? "✓" : "✗" }}</span>
              <code class="model-test-name">{{ mr.model }}</code>
              <span class="model-test-latency">{{ formatDurationMs(mr.latency_ms) }}</span>
              <span v-if="mr.probe_kind" class="model-test-detail">{{ mr.probe_kind }}</span>
              <span v-if="mr.upstream_connect_ms != null" class="model-test-detail">连接 {{ formatDurationMs(mr.upstream_connect_ms) }}</span>
              <span v-if="mr.ttft_ms != null" class="model-test-detail">TTFT {{ formatDurationMs(mr.ttft_ms) }}</span>
              <code v-if="mr.probe_url" class="model-test-url" :title="mr.probe_url">{{ mr.probe_url }}</code>
              <span v-if="mr.error" class="model-test-error">{{ mr.error }}</span>
            </div>
          </div>
          <p v-if="lastTestLog" class="last-test-info">{{ formatLastTestInfo(lastTestLog) }}</p>
          <p v-if="formNotice" class="provider-test-hint err-text">{{ formNotice }}</p>
          <p v-else class="provider-test-hint">
            保存前按所选协议探测唯一上游线缆：Chat → /v1/chat/completions，Responses → /v1/responses，Anthropic → /v1/messages。结果会显示实际 URL。编辑已有 Provider 时若 API Key 留空，将使用 Stronghold 中已保存的密钥。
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

.sync-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 10px;
}

.balance-panel {
  display: grid;
  gap: 14px;
  padding: 16px;
  border-radius: var(--radius);
  border: 1px solid var(--border-subtle);
  background:
    linear-gradient(180deg, color-mix(in srgb, var(--cyan) 6%, var(--bg)) 0%, var(--bg) 100%);
}

.balance-panel.has-result.available {
  border-color: color-mix(in srgb, var(--green) 28%, var(--border));
  background:
    linear-gradient(180deg, color-mix(in srgb, var(--green) 8%, var(--bg)) 0%, var(--bg) 100%);
}

.balance-panel.has-result.unavailable {
  border-color: color-mix(in srgb, var(--amber) 30%, var(--border));
  background:
    linear-gradient(180deg, color-mix(in srgb, var(--amber) 8%, var(--bg)) 0%, var(--bg) 100%);
}

.balance-panel-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
}

.balance-panel-title {
  font-size: 0.9rem;
  font-weight: 650;
  color: var(--text);
}

.balance-panel-sub {
  margin-top: 2px;
  font-size: 0.75rem;
  color: var(--text-dim);
  line-height: 1.4;
}

.balance-panel-body {
  display: grid;
  gap: 12px;
}

.balance-status {
  display: inline-flex;
  align-items: center;
  width: fit-content;
  padding: 4px 10px;
  border-radius: 999px;
  font-size: 0.75rem;
  font-weight: 600;
}

.balance-status.ok {
  color: var(--green);
  background: var(--green-soft);
  border: 1px solid color-mix(in srgb, var(--green) 28%, var(--border));
}

.balance-status.warn {
  color: var(--amber);
  background: var(--amber-soft);
  border: 1px solid color-mix(in srgb, var(--amber) 28%, var(--border));
}

.balance-currencies {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
  gap: 10px;
}

.balance-currency {
  display: grid;
  gap: 4px;
  padding: 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: color-mix(in srgb, var(--bg-elevated) 72%, transparent);
}

.balance-currency-code {
  font-size: 0.72rem;
  font-weight: 600;
  letter-spacing: 0.04em;
  color: var(--text-muted);
}

.balance-currency-total {
  font-family: var(--mono);
  font-size: 1.15rem;
  font-weight: 650;
  color: var(--text);
  letter-spacing: -0.02em;
}

.balance-currency-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  font-size: 0.72rem;
  color: var(--text-dim);
}

.balance-panel-placeholder,
.balance-empty-detail {
  font-size: 0.8rem;
  color: var(--text-dim);
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  border: 1px dashed var(--border-subtle);
  background: color-mix(in srgb, var(--bg-elevated) 50%, transparent);
}

/* Pricing */
.pricing-block {
  display: grid;
  gap: 10px;
  margin-top: 4px;
  padding: 12px 14px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: color-mix(in srgb, var(--bg-elevated) 55%, transparent);
}

.pricing-block-label {
  font-size: 0.72rem;
  font-weight: 600;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--text-dim);
}

.pricing-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
}

.pricing-grid label {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 0.78rem;
  color: var(--text-dim);
  font-weight: 500;
}

.pricing-grid input {
  width: 100%;
  font-family: var(--mono);
  font-size: 0.84rem;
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

/* Inventory section */
.inventory-header {
  align-items: flex-start;
  margin-bottom: 16px;
}

.inventory-header-text {
  flex: 1;
  min-width: 0;
}

.inventory-title-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.inventory-count {
  font-family: var(--mono);
  font-size: 0.72rem;
  font-weight: 600;
  color: var(--text-dim);
  background: var(--bg-hover);
  border: 1px solid var(--border-subtle);
  border-radius: 999px;
  padding: 1px 8px;
}

.inventory-actions {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin-left: auto;
  flex-shrink: 0;
}

.inventory-section .section-sub code {
  font-family: var(--mono);
  font-size: 0.76em;
  padding: 1px 5px;
  border-radius: 4px;
  background: var(--bg-hover);
  color: var(--text-muted);
}

.model-card-stack {
  display: grid;
  gap: 10px;
}

.model-card {
  display: flex;
  flex-direction: column;
  gap: 0;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg);
  padding: 0;
  overflow: hidden;
  transition:
    border-color var(--transition),
    box-shadow var(--transition);
}

.model-card.is-published {
  border-color: color-mix(in srgb, var(--green) 22%, var(--border-subtle));
}

.model-card.is-draft {
  border-color: color-mix(in srgb, var(--amber) 18%, var(--border-subtle));
}

.model-card:hover {
  border-color: color-mix(in srgb, var(--accent) 28%, var(--border));
  box-shadow: 0 2px 12px color-mix(in srgb, var(--accent) 8%, transparent);
}

.model-card-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 14px;
  border-bottom: 1px solid var(--border-subtle);
  background: color-mix(in srgb, var(--bg-elevated) 70%, transparent);
}

.model-card.is-published .model-card-toolbar {
  background: linear-gradient(
    90deg,
    color-mix(in srgb, var(--green) 7%, transparent) 0%,
    color-mix(in srgb, var(--bg-elevated) 70%, transparent) 48%
  );
}

.model-card.is-draft .model-card-toolbar {
  background: linear-gradient(
    90deg,
    color-mix(in srgb, var(--amber) 7%, transparent) 0%,
    color-mix(in srgb, var(--bg-elevated) 70%, transparent) 48%
  );
}

.model-card-identity {
  display: flex;
  align-items: center;
  gap: 10px;
  min-width: 0;
  flex: 1;
}

.model-card-ord {
  font-family: var(--mono);
  font-size: 0.72rem;
  font-weight: 600;
  color: var(--text-dim);
  letter-spacing: 0.02em;
  flex-shrink: 0;
}

.model-card-ref {
  font-family: var(--mono);
  font-size: 0.84rem;
  font-weight: 550;
  color: var(--text);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  min-width: 0;
}

.pub-pill {
  flex-shrink: 0;
  font-size: 0.7rem;
  font-weight: 650;
  letter-spacing: 0.02em;
  padding: 2px 8px;
  border-radius: 999px;
  border: 1px solid;
}

.pub-pill.on {
  color: var(--green);
  background: var(--green-soft);
  border-color: color-mix(in srgb, var(--green) 28%, var(--border));
}

.pub-pill.off {
  color: var(--amber);
  background: var(--amber-soft);
  border-color: color-mix(in srgb, var(--amber) 28%, var(--border));
}

.model-card-toolbar-actions {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-shrink: 0;
}

.publish-switch {
  position: relative;
  display: inline-flex;
  align-items: center;
  gap: 8px;
  cursor: pointer;
  user-select: none;
  margin: 0;
}

.publish-switch input {
  position: absolute;
  inset: 0;
  opacity: 0;
  margin: 0;
  cursor: pointer;
}

.publish-switch-track {
  position: relative;
  width: 32px;
  height: 18px;
  border-radius: 999px;
  background: var(--bg-hover);
  border: 1px solid var(--border);
  flex-shrink: 0;
  transition:
    background var(--transition),
    border-color var(--transition);
}

.publish-switch-track::after {
  content: "";
  position: absolute;
  top: 1px;
  left: 1px;
  width: 14px;
  height: 14px;
  border-radius: 50%;
  background: var(--text-muted);
  transition:
    transform var(--transition),
    background var(--transition);
}

.publish-switch.active .publish-switch-track,
.publish-switch:has(input:checked) .publish-switch-track {
  background: color-mix(in srgb, var(--green) 28%, var(--bg));
  border-color: color-mix(in srgb, var(--green) 45%, var(--border));
}

.publish-switch.active .publish-switch-track::after,
.publish-switch:has(input:checked) .publish-switch-track::after {
  transform: translateX(14px);
  background: var(--green);
}

.publish-switch-label {
  font-size: 0.78rem;
  font-weight: 550;
  color: var(--text-muted);
}

.publish-switch.active .publish-switch-label,
.publish-switch:has(input:checked) .publish-switch-label {
  color: var(--green);
}

.model-card-body {
  display: grid;
  gap: 14px;
  padding: 14px 16px 16px;
  min-width: 0;
}

.model-id-grid,
.model-meta-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}

.model-meta-grid:not(.has-tier) {
  grid-template-columns: minmax(0, 1fr);
  max-width: 320px;
}

.model-id-grid label,
.model-meta-grid label {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 0.8rem;
  color: var(--text-dim);
  font-weight: 500;
}

.model-id-grid input,
.model-id-grid select,
.model-meta-grid input,
.model-meta-grid select {
  width: 100%;
}

.model-card-remove {
  display: grid;
  place-items: center;
  width: 30px;
  height: 30px;
  padding: 0;
  border-radius: var(--radius-sm);
  border: 1px solid transparent;
  background: transparent;
  color: var(--text-dim);
  transition:
    color var(--transition),
    background var(--transition),
    border-color var(--transition);
}

.model-card-remove:hover:not(:disabled) {
  color: var(--rose);
  background: var(--rose-soft);
  border-color: color-mix(in srgb, var(--rose) 20%, transparent);
}

.model-card-remove:disabled {
  opacity: 0.35;
  cursor: not-allowed;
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

@media (max-width: 860px) {
  .inventory-header {
    flex-wrap: wrap;
  }

  .inventory-actions {
    width: 100%;
    margin-left: 0;
    padding-left: 50px;
  }
}

@media (max-width: 700px) {
  .edit-section {
    padding: 16px;
  }

  .pricing-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .model-id-grid,
  .model-meta-grid,
  .model-meta-grid.has-tier {
    grid-template-columns: 1fr;
    max-width: none;
  }

  .model-card-toolbar {
    flex-wrap: wrap;
    align-items: flex-start;
  }

  .model-card-toolbar-actions {
    width: 100%;
    justify-content: space-between;
  }

  .inventory-actions {
    padding-left: 0;
  }

  .publish-switch-label {
    display: none;
  }
}
</style>
