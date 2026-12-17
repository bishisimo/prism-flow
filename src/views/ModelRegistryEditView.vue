<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { api } from "../api";
import AppSelect from "../components/AppSelect.vue";
import { useNavigation } from "../composables/useNavigation";
import type {
  ModelConnectivityResult,
  ModelLifecycle,
  ModelUpstream,
  Provider,
  UpsertModelDefinitionPayload,
} from "../types";
import { formatDurationMs } from "../utils/formatDuration";
import { formatTokenDisplay, parseTokenInput } from "../utils/tokenInput";

const nav = useNavigation();
const loading = ref(false);
const saving = ref(false);
const testing = ref(false);
const formNotice = ref("");
const connectivity = ref<ModelConnectivityResult | null>(null);

const providers = ref<Provider[]>([]);
const extraBindings = ref<ModelUpstream[]>([]);
const form = reactive<UpsertModelDefinitionPayload>({
  model_ref: "",
  name: "",
  group: undefined,
  tags: [],
  pricing: { input_per_million: 0, output_per_million: 0 },
  upstreams: [],
  lifecycle: "current",
});

const isEditing = computed(() => Boolean(nav.modelRegistryEditId.value));
const lifecycleOptions = [
  { label: "活跃", value: "current" },
  { label: "过时", value: "outdated" },
];
const providerOptions = computed(() =>
  providers.value.map((provider) => ({
    label: provider.name,
    value: provider.id,
  })),
);

function setLifecycle(value: string | number | null) {
  if (value === "current" || value === "outdated") form.lifecycle = value;
}

const contextDisplay = computed({
  get: () => formatTokenDisplay(form.max_context),
  set: (v: string) => {
    form.max_context = parseTokenInput(v);
  },
});
const outputDisplay = computed({
  get: () => formatTokenDisplay(form.max_output),
  set: (v: string) => {
    form.max_output = parseTokenInput(v);
  },
});

function resetCreateForm() {
  form.model_ref = "";
  form.name = "";
  form.group = undefined;
  form.tags = [];
  form.pricing = { input_per_million: 0, output_per_million: 0 };
  form.max_context = undefined;
  form.max_output = undefined;
  form.supports_streaming = undefined;
  form.supports_tools = undefined;
  form.supports_vision = undefined;
  form.upstreams = [];
  form.lifecycle = "current";
  extraBindings.value = [];
}

function bindProvider() {
  form.upstreams = [{ provider_id: providers.value[0]?.id ?? "", priority: 0 }];
}

function clearBinding() {
  form.upstreams = [];
}

function providerLabel(id: string): string {
  return providers.value.find((provider) => provider.id === id)?.name ?? id;
}

function applyDefinition(def: {
  model_ref: string;
  name: string;
  group?: string;
  tags: string[];
  pricing?: {
    input_per_million: number;
    output_per_million: number;
    cache_read_per_million?: number;
    cache_write_per_million?: number;
  };
  max_context?: number;
  max_output?: number;
  supports_streaming?: boolean;
  supports_tools?: boolean;
  supports_vision?: boolean;
  upstreams?: ModelUpstream[];
  lifecycle?: ModelLifecycle;
}) {
  form.model_ref = def.model_ref;
  form.name = def.name;
  form.group = def.group;
  form.tags = [...(def.tags ?? [])];
  form.pricing = def.pricing
    ? { ...def.pricing }
    : { input_per_million: 0, output_per_million: 0 };
  form.max_context = def.max_context;
  form.max_output = def.max_output;
  form.supports_streaming = def.supports_streaming;
  form.supports_tools = def.supports_tools;
  form.supports_vision = def.supports_vision;
  const sorted = [...(def.upstreams ?? [])].sort(
    (a, b) => (a.priority ?? 0) - (b.priority ?? 0),
  );
  form.upstreams = sorted.slice(0, 1).map((upstream) => ({ ...upstream }));
  extraBindings.value = sorted.slice(1).map((upstream) => ({ ...upstream }));
  form.lifecycle = def.lifecycle ?? "current";
}

async function loadForm() {
  loading.value = true;
  formNotice.value = "";

  try {
    providers.value = await api.listProviders().catch(() => []);
    const editId = nav.modelRegistryEditId.value;
    if (!editId) {
      resetCreateForm();
      return;
    }

    const models = await api.listModelDefinitions();
    const def = models.find((m) => m.model_ref === editId);
    if (!def) {
      formNotice.value = "模型定义不存在或已被删除";
      return;
    }
    applyDefinition(def);
  } catch (err) {
    formNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    loading.value = false;
  }
}

function connectivityPayload(): UpsertModelDefinitionPayload {
  return {
    ...form,
    model_ref: form.model_ref.trim(),
    name: form.name.trim(),
    upstreams: (form.upstreams ?? []).map((upstream) => ({
      ...upstream,
      provider_id: upstream.provider_id.trim(),
      upstream_model: upstream.upstream_model?.trim() || undefined,
    })),
  };
}

async function testConnectivity() {
  if (!form.name.trim()) {
    formNotice.value = "上游模型名称不能为空";
    return;
  }
  if (!(form.upstreams ?? []).some((upstream) => upstream.provider_id.trim())) {
    formNotice.value = "先选择上游渠道，再验证连通性";
    return;
  }

  testing.value = true;
  connectivity.value = null;
  formNotice.value = "";
  try {
    connectivity.value = await api.testModelDefinition(connectivityPayload());
  } catch (err) {
    connectivity.value = {
      ok: false,
      latency_ms: 0,
      message: err instanceof Error ? err.message : String(err),
      upstream_results: [],
    };
  } finally {
    testing.value = false;
  }
}

async function saveForm() {
  if (!form.model_ref.trim()) {
    formNotice.value = "模型引用键不能为空";
    return;
  }
  if (!form.name.trim()) {
    formNotice.value = "上游模型名称不能为空";
    return;
  }

  if (extraBindings.value.length) {
    const names = extraBindings.value
      .map((upstream) => providerLabel(upstream.provider_id))
      .join("、");
    if (
      !window.confirm(
        `保存后这条模型只保留当前上游渠道。将去掉：${names}。其他账号请另建模型，再放进混合组。`,
      )
    ) {
      return;
    }
  }

  saving.value = true;
  formNotice.value = "";

  try {
    await api.upsertModelDefinition({
      ...form,
      model_ref: form.model_ref.trim(),
      name: form.name.trim(),
      upstreams: (form.upstreams ?? []).slice(0, 1),
    });
    nav.closeModelRegistryEdit();
  } catch (err) {
    formNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    saving.value = false;
  }
}

watch(
  () => nav.modelRegistryEditId.value,
  () => {
    void loadForm();
  },
);

onMounted(() => {
  void loadForm();
});
</script>

<template>
  <Teleport to="#app-topbar-main">
    <span v-if="isEditing" class="edit-badge">
      {{ nav.modelRegistryEditId.value
      }}<template v-if="form.name"> → {{ form.name }}</template>
    </span>
  </Teleport>
  <Teleport to="#app-topbar-actions">
    <div class="edit-bar-actions">
      <span v-if="formNotice" class="edit-bar-error" :title="formNotice">{{
        formNotice
      }}</span>
      <button
        class="btn btn-sm"
        type="button"
        :disabled="saving"
        @click="nav.closeModelRegistryEdit()"
      >
        取消
      </button>
      <button
        class="btn btn-sm btn-primary"
        type="button"
        :disabled="saving || loading"
        @click="saveForm"
      >
        {{ saving ? "保存中…" : "保存" }}
      </button>
    </div>
  </Teleport>

  <div class="registry-edit">
    <div v-if="loading" class="empty">加载中…</div>

    <div v-else class="edit-layout">
      <!-- Basic Info Section -->
      <section class="edit-section">
        <div class="section-header">
          <span class="section-icon section-icon-basic">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <rect
                x="2"
                y="2"
                width="12"
                height="12"
                rx="2"
                stroke="currentColor"
                stroke-width="1.4"
              />
              <path
                d="M5 6h6M5 9h4"
                stroke="currentColor"
                stroke-width="1.4"
                stroke-linecap="round"
              />
            </svg>
          </span>
          <div>
            <div class="section-title">基本信息</div>
            <div class="section-sub">
              模型引用键用于 上游渠道绑定，上游名称是发给 API 的实际标识
            </div>
          </div>
        </div>
        <div class="form-grid">
          <label>
            模型引用键（model_ref）
            <input
              v-model="form.model_ref"
              :disabled="isEditing"
              placeholder="例如 gpt-4o、claude-sonnet-v4"
            />
          </label>
          <label>
            上游模型名称（name）
            <input
              v-model="form.name"
              placeholder="例如 gpt-4o、claude-sonnet-4-20250514"
            />
          </label>
          <label>
            分组
            <input
              v-model="form.group"
              placeholder="例如 claude、deepseek（留空则无分组）"
            />
          </label>
          <label>
            标签（逗号分隔）
            <input
              :value="(form.tags ?? []).join(', ')"
              placeholder="例如 channel:azure, default"
              @input="
                form.tags = ($event.target as HTMLInputElement).value
                  .split(',')
                  .map((s) => s.trim())
                  .filter(Boolean)
              "
            />
          </label>
          <label>
            上下文窗口
            <input
              v-model="contextDisplay"
              type="text"
              placeholder="例如 200K、1M、128000"
            />
          </label>
          <label>
            最大输出 tokens
            <input
              v-model="outputDisplay"
              type="text"
              placeholder="例如 16K、200K、32000"
            />
          </label>
          <label>
            生命周期
            <AppSelect
              :model-value="form.lifecycle ?? 'current'"
              :options="lifecycleOptions"
              @update:model-value="setLifecycle"
            />
            <span class="field-hint"
              >过时模型仍可被请求选路，但不会进入
              上游渠道的批量连通性测试。这里仍可单独验证这条模型。</span
            >
          </label>
        </div>
      </section>

      <!-- Pricing Section -->
      <section class="edit-section">
        <div class="section-header">
          <span class="section-icon section-icon-pricing">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <circle
                cx="8"
                cy="8"
                r="6"
                stroke="currentColor"
                stroke-width="1.4"
              />
              <path
                d="M8 4.5v7M6 6.5c0-.83.9-1.5 2-1.5s2 .67 2 1.5c0 1.5-2 1.25-2 2.5M6.5 11h3"
                stroke="currentColor"
                stroke-width="1.2"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
          </span>
          <div>
            <div class="section-title">定价</div>
            <div class="section-sub">
              USD / 100 万 token，用于用量统计中的花费预估
            </div>
          </div>
        </div>
        <div class="pricing-grid">
          <label>
            输入
            <input
              v-model.number="form.pricing!.input_per_million"
              type="number"
              min="0"
              step="0.01"
            />
          </label>
          <label>
            输出
            <input
              v-model.number="form.pricing!.output_per_million"
              type="number"
              min="0"
              step="0.01"
            />
          </label>
          <label>
            缓存读
            <input
              v-model.number="form.pricing!.cache_read_per_million"
              type="number"
              min="0"
              step="0.01"
            />
          </label>
          <label>
            缓存写
            <input
              v-model.number="form.pricing!.cache_write_per_million"
              type="number"
              min="0"
              step="0.01"
            />
          </label>
        </div>
        <p class="pricing-hint">
          未填写单价的字段留空即可。绑定上游渠道
          之后，可以在该账号上单独覆盖上游名和单价。
        </p>
      </section>

      <section class="edit-section">
        <div class="section-header">
          <span class="section-icon section-icon-bind">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none">
              <path
                d="M6.2 9.8 9.8 6.2"
                stroke="currentColor"
                stroke-width="1.4"
                stroke-linecap="round"
              />
              <path
                d="M8.6 4.2 10 2.8a2.1 2.1 0 0 1 3 3L11.6 7.2"
                stroke="currentColor"
                stroke-width="1.4"
                stroke-linecap="round"
              />
              <path
                d="M7.4 11.8 6 13.2a2.1 2.1 0 0 1-3-3l1.4-1.4"
                stroke="currentColor"
                stroke-width="1.4"
                stroke-linecap="round"
              />
            </svg>
          </span>
          <div>
            <div class="section-title">上游绑定</div>
            <div class="section-sub">
              一条模型只绑定一个上游渠道。多个账号提供同一个上游模型时，另建一条引用键不同的模型，再放进混合组排序。上游名留空时，请求和验证都使用模型名称。
            </div>
          </div>
        </div>
        <p v-if="extraBindings.length" class="binding-note">
          这条模型还保留旧的渠道绑定：{{
            extraBindings
              .map((upstream) => providerLabel(upstream.provider_id))
              .join("、")
          }}。保存后只保留当前这一个。
        </p>
        <p v-if="!(form.upstreams ?? []).length" class="binding-empty">
          还没有绑定。选择上游渠道后，这个模型会通过该账号请求上游。
        </p>
        <div v-else class="binding-list">
          <div
            v-for="upstream in form.upstreams ?? []"
            :key="upstream.provider_id"
            class="binding-card"
          >
            <div class="binding-card-head">
              <span class="binding-index">上游渠道</span>
              <button
                class="binding-remove"
                type="button"
                @click="clearBinding"
              >
                解除绑定
              </button>
            </div>
            <div class="binding-fields">
              <label>
                上游渠道
                <AppSelect
                  :model-value="upstream.provider_id || null"
                  :options="providerOptions"
                  placeholder="选择上游渠道"
                  @update:model-value="
                    (value) => {
                      upstream.provider_id =
                        typeof value === 'string' ? value : '';
                    }
                  "
                />
              </label>
              <label>
                上游名覆盖
                <input
                  v-model="upstream.upstream_model"
                  placeholder="留空则使用模型名称"
                />
              </label>
            </div>
          </div>
        </div>
        <div class="binding-actions">
          <button
            v-if="!(form.upstreams ?? []).length"
            class="btn btn-sm"
            type="button"
            @click="bindProvider"
          >
            绑定上游渠道
          </button>
          <button
            class="btn btn-sm btn-accent-ghost"
            type="button"
            :disabled="testing"
            @click="testConnectivity"
          >
            {{ testing ? "验证中…" : "验证连通性" }}
          </button>
        </div>
        <div
          v-if="connectivity"
          class="provider-test-result"
          :class="connectivity.ok ? 'ok' : 'err'"
        >
          <span class="provider-test-status">{{
            connectivity.ok ? "成功" : "失败"
          }}</span>
          <span
            >{{ formatDurationMs(connectivity.latency_ms) }} ·
            {{ connectivity.message }}</span
          >
        </div>
        <div
          v-if="connectivity?.upstream_results.length"
          class="model-test-results"
        >
          <div
            v-for="item in connectivity.upstream_results"
            :key="`${item.provider_id}-${item.upstream_model}`"
            class="model-test-row"
            :class="item.ok ? 'ok' : 'err'"
          >
            <span class="model-test-status">{{ item.ok ? "✓" : "✗" }}</span>
            <span>{{ item.provider_name }}</span>
            <code class="model-test-name">{{ item.upstream_model }}</code>
            <span class="model-test-latency">{{
              formatDurationMs(item.latency_ms)
            }}</span>
            <span v-if="item.probe_kind" class="model-test-detail">{{
              item.probe_kind
            }}</span>
            <span
              v-if="item.upstream_connect_ms != null"
              class="model-test-detail"
              >连接 {{ formatDurationMs(item.upstream_connect_ms) }}</span
            >
            <code
              v-if="item.probe_url"
              class="model-test-url"
              :title="item.probe_url"
              >{{ item.probe_url }}</code
            >
            <span v-if="item.error" class="model-test-error">{{
              item.error
            }}</span>
          </div>
        </div>
        <p class="provider-test-hint">
          按当前表单探测这个上游渠道，使用已保存的密钥和协议。结果不写入模型目录，保存前也可以验证。
        </p>
      </section>
    </div>
  </div>
</template>

<style scoped>
.registry-edit { width: 100%; max-width: 1280px; margin-inline: auto; container-type: inline-size; }
.edit-layout { display: grid; grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr); gap: 16px; align-items: start; }
.edit-section { min-width: 0; background: var(--bg-panel); border: 1px solid var(--border); border-radius: var(--radius); padding: 18px; }
.edit-section:first-child { grid-row: span 2; }
.edit-section :is(label, input) { min-width: 0; }
@container (max-width: 850px) {
  .edit-layout { grid-template-columns: minmax(0, 1fr); }
  .edit-section:first-child { grid-row: auto; }
}

/* Section header */
.section-header {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  margin-bottom: 16px;
}

.section-icon {
  width: 36px;
  height: 36px;
  border-radius: 10px;
  display: grid;
  place-items: center;
  flex-shrink: 0;
}

.section-icon-basic {
  background: var(--accent-soft);
  color: var(--accent);
  border: 1px solid color-mix(in srgb, var(--accent) 20%, transparent);
}

.section-icon-pricing {
  background: color-mix(in srgb, var(--green) 12%, transparent);
  color: var(--green);
  border: 1px solid color-mix(in srgb, var(--green) 20%, transparent);
}

.section-icon-bind {
  background: color-mix(in srgb, var(--cyan) 12%, transparent);
  color: var(--cyan);
  border: 1px solid color-mix(in srgb, var(--cyan) 20%, transparent);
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
  max-width: 280px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.edit-bar-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.edit-bar-error {
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--rose);
  font-size: 0.78rem;
}

/* Form grid */
.form-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
}

.form-grid label {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 0.82rem;
  color: var(--text-dim);
  font-weight: 500;
}

.form-grid input,
.form-grid select {
  width: 100%;
}

.field-hint {
  font-size: 0.75rem;
  font-weight: 400;
  color: var(--text-dim);
  line-height: 1.45;
}

.binding-empty {
  margin: 0 0 14px;
  padding: 16px;
  text-align: center;
  color: var(--text-dim);
  font-size: 0.82rem;
  background: var(--bg);

  border-radius: var(--radius);
}

.binding-list {
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin-bottom: 14px;
}

.binding-actions {
  display: flex;
  gap: 8px;
  flex-wrap: wrap;
}

.binding-card {
  background: var(--bg);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  padding: 12px 14px;
}

.binding-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  margin-bottom: 10px;
}

.binding-index {
  font-size: 0.75rem;
  font-weight: 600;
  color: var(--text-muted);
}

.binding-remove {
  background: transparent;
  border: none;
  color: var(--rose);
  font-size: 0.8rem;
  padding: 2px 6px;
}

.binding-remove:hover {
  background: var(--rose-soft);
  border-radius: var(--radius-sm);
}

.binding-note {
  margin: 0 0 12px;
  color: var(--text-muted);
  font-size: 0.8rem;
  line-height: 1.5;
}

.binding-fields {
  display: grid;
  grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
  gap: 12px;
}

.binding-fields label {
  display: flex;
  flex-direction: column;
  gap: 5px;
  font-size: 0.82rem;
  color: var(--text-dim);
  font-weight: 500;
}

.binding-fields input,
.binding-fields select {
  width: 100%;
}

/* Pricing */
.pricing-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px;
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

}

@media (max-width: 700px) {
  .edit-section {
    padding: 16px;
  }

  .form-grid,
  .pricing-grid,
  .binding-fields {
    grid-template-columns: 1fr;
  }
}
</style>
