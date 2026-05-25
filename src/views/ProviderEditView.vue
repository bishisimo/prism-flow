<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import {
  claudeModelsToPayload,
  cloneModel,
  CLAUDE_TIER_DEFS,
  DEFAULT_BASE_URLS,
  emptyClaudeTierModels,
  normalizeClaudeModels,
  presetsForProtocol,
} from "../providerPresets";
import type {
  ClaudeModelTier,
  Provider,
  ProviderTestResult,
  UpsertProviderPayload,
} from "../types";

const nav = useNavigation();
const loading = ref(false);
const saving = ref(false);
const testingForm = ref(false);
const formNotice = ref("");
const formTestResult = ref<ProviderTestResult | null>(null);
const storedHasKey = ref(false);

const form = reactive<UpsertProviderPayload>({
  name: "",
  protocol: "open_ai_compatible",
  base_url: DEFAULT_BASE_URLS.open_ai_compatible,
  api_key: "",
  models: presetsForProtocol("open_ai_compatible"),
  enabled: true,
});

const isEditing = computed(() => Boolean(nav.providerEditId.value));
const pageTitle = computed(() => (isEditing.value ? "编辑 Provider" : "新建 Provider"));

const isAnthropicForm = computed(() => form.protocol === "anthropic_compatible");

const anthropicSlots = computed({
  get: () => normalizeClaudeModels(form.models),
  set: (models) => {
    form.models = models.map(cloneModel);
  },
});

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
  form.enabled = provider.enabled;
  storedHasKey.value = provider.has_api_key ?? false;
}

function resetCreateForm() {
  form.id = undefined;
  form.name = "";
  form.protocol = "open_ai_compatible";
  form.base_url = DEFAULT_BASE_URLS.open_ai_compatible;
  form.api_key = "";
  form.models = presetsForProtocol("open_ai_compatible");
  form.enabled = true;
  storedHasKey.value = false;
}

async function loadForm() {
  loading.value = true;
  formNotice.value = "";
  formTestResult.value = null;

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
  } catch (err) {
    formNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    loading.value = false;
  }
}

async function saveProvider() {
  const models = isAnthropicForm.value
    ? claudeModelsToPayload(form.models)
    : form.models.filter((model) => model.id.trim());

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
    const saved = await api.upsertProvider({
      ...form,
      models,
      api_key: trimmedKey || undefined,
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
  return `${result.latency_ms}ms · ${result.message}`;
}

function buildFormTestPayload() {
  const models = isAnthropicForm.value
    ? claudeModelsToPayload(form.models)
    : form.models.filter((model) => model.id.trim());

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
  }
}

function addModelRow() {
  form.models.push({ id: "", aliases: [] });
}

function removeModelRow(index: number) {
  if (form.models.length <= 1) {
    return;
  }
  form.models.splice(index, 1);
}

function updateAnthropicSlot(
  tier: ClaudeModelTier,
  field: "id" | "aliases",
  value: string | string[],
) {
  const slots = normalizeClaudeModels(form.models);
  const slot = slots.find((entry) => entry.tier === tier);
  if (!slot) {
    return;
  }
  if (field === "id") {
    slot.id = value as string;
  } else {
    slot.aliases = value as string[];
  }
  anthropicSlots.value = slots;
}

function onProtocolChange() {
  if (!form.id) {
    form.base_url = DEFAULT_BASE_URLS[form.protocol];
    form.models = presetsForProtocol(form.protocol);
  } else if (form.protocol === "anthropic_compatible") {
    form.models = normalizeClaudeModels(form.models);
  }
}

function resetAnthropicSlots() {
  form.models = emptyClaudeTierModels();
}

watch(
  () => form.protocol,
  (_next, prev) => {
    if (prev !== undefined) {
      onProtocolChange();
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
});
</script>

<template>
  <div class="page-header">
    <button class="btn btn-sm" type="button" @click="nav.closeProviderEdit()">← 返回列表</button>
    <h2 class="page-title">{{ pageTitle }}</h2>
  </div>

  <div v-if="loading" class="empty">加载中…</div>

  <div v-else class="panel">
    <div class="form-grid">
      <label>
        名称
        <input v-model="form.name" placeholder="例如：Anthropic 官方" />
      </label>
      <label>
        协议类型
        <select v-model="form.protocol">
          <option value="open_ai_compatible">OpenAI 兼容</option>
          <option value="anthropic_compatible">Anthropic 兼容（Claude）</option>
        </select>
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
        <span
          v-if="form.id && storedHasKey && !form.api_key"
          style="display: block; margin-top: 6px; color: var(--text-dim); font-size: 0.82rem"
        >
          当前已保存密钥（Stronghold 加密存储）
        </span>
      </label>

      <div v-if="isAnthropicForm" class="span-2">
        <div class="panel-title" style="margin-bottom: 8px">Claude 模型分层</div>
        <p style="margin: 0 0 12px; color: var(--text-dim); font-size: 0.82rem">
          按主模型、Opus、Sonnet、Haiku 四层配置；每层只填写当前上游模型 ID。版本更新时改对应层即可，路由与项目绑定使用稳定分层名。
        </p>
        <div class="btn-row" style="margin-bottom: 12px">
          <button class="btn btn-sm" type="button" @click="resetAnthropicSlots">重置分层</button>
        </div>
        <div class="claude-tier-stack">
          <div v-for="slot in anthropicSlots" :key="slot.tier" class="claude-tier-card">
            <div class="claude-tier-head">
              <strong>{{ CLAUDE_TIER_DEFS[slot.tier!].label }}</strong>
              <span>{{ CLAUDE_TIER_DEFS[slot.tier!].description }}</span>
            </div>
            <div class="model-field-grid">
              <label>
                上游模型 ID
                <input
                  :value="slot.id"
                  :placeholder="CLAUDE_TIER_DEFS[slot.tier!].placeholder"
                  @input="updateAnthropicSlot(slot.tier!, 'id', ($event.target as HTMLInputElement).value)"
                />
              </label>
              <label>
                路由别名
                <input
                  :value="slot.aliases.join(', ')"
                  placeholder="逗号分隔"
                  @input="
                    updateAnthropicSlot(
                      slot.tier!,
                      'aliases',
                      ($event.target as HTMLInputElement).value
                        .split(',')
                        .map((part) => part.trim())
                        .filter(Boolean),
                    )
                  "
                />
              </label>
            </div>
          </div>
        </div>
      </div>

      <div v-else class="span-2">
        <div class="panel-title" style="margin-bottom: 8px">模型与别名</div>
        <div class="btn-row" style="margin-bottom: 10px">
          <button
            class="btn btn-sm"
            type="button"
            @click="form.models = presetsForProtocol('open_ai_compatible')"
          >
            加载 OpenAI 预设
          </button>
          <button class="btn btn-sm" type="button" @click="addModelRow">添加模型</button>
        </div>
        <div class="model-card-stack">
          <div v-for="(model, index) in form.models" :key="index" class="model-card">
            <div class="model-field-grid">
              <label>
                模型 ID
                <input v-model="model.id" placeholder="例如 gpt-4o" />
              </label>
              <label>
                别名
                <input
                  :value="model.aliases.join(', ')"
                  placeholder="逗号分隔"
                  @input="
                    model.aliases = ($event.target as HTMLInputElement).value
                      .split(',')
                      .map((part) => part.trim())
                      .filter(Boolean)
                  "
                />
              </label>
            </div>
            <button
              class="btn btn-sm btn-ghost model-card-remove"
              type="button"
              :disabled="form.models.length <= 1"
              @click="removeModelRow(index)"
            >
              删除
            </button>
          </div>
        </div>
      </div>

      <label class="checkbox-row span-2">
        <input v-model="form.enabled" type="checkbox" />
        启用
      </label>

      <div class="span-2 provider-test-panel">
        <div class="btn-row">
          <button
            class="btn btn-sm"
            type="button"
            :disabled="testingForm"
            @click="testProviderForm"
          >
            {{ testingForm ? "测试中…" : "测试对话" }}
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
        <p v-if="formNotice" class="provider-test-hint err-text">{{ formNotice }}</p>
        <p v-else class="provider-test-hint">
          保存前可先发送最小对话请求验证连通性；编辑已有 Provider 时若 API Key 留空，将使用 Stronghold 中已保存的密钥。
        </p>
      </div>

      <div class="btn-row span-2">
        <button class="btn btn-primary" :disabled="saving" @click="saveProvider">
          {{ saving ? "保存中…" : "保存" }}
        </button>
        <button class="btn" type="button" @click="nav.closeProviderEdit()">取消</button>
      </div>
    </div>
  </div>
</template>
