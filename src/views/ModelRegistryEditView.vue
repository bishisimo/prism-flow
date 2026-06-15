<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import type { UpsertModelDefinitionPayload } from "../types";
import { formatTokenDisplay, parseTokenInput } from "../utils/tokenInput";

const nav = useNavigation();
const loading = ref(false);
const saving = ref(false);
const formNotice = ref("");

const form = reactive<UpsertModelDefinitionPayload>({
  model_ref: "",
  name: "",
  group: undefined,
  tags: [],
  pricing: { input_per_million: 0, output_per_million: 0 },
});

const isEditing = computed(() => Boolean(nav.modelRegistryEditId.value));

const contextDisplay = computed({
  get: () => formatTokenDisplay(form.max_context),
  set: (v: string) => { form.max_context = parseTokenInput(v); },
});
const outputDisplay = computed({
  get: () => formatTokenDisplay(form.max_output),
  set: (v: string) => { form.max_output = parseTokenInput(v); },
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
}

function applyDefinition(def: { model_ref: string; name: string; group?: string; tags: string[]; pricing?: { input_per_million: number; output_per_million: number; cache_read_per_million?: number; cache_write_per_million?: number }; max_context?: number; max_output?: number; supports_streaming?: boolean; supports_tools?: boolean; supports_vision?: boolean }) {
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
}

async function loadForm() {
  loading.value = true;
  formNotice.value = "";

  try {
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

async function saveForm() {
  if (!form.model_ref.trim()) {
    formNotice.value = "模型引用键不能为空";
    return;
  }
  if (!form.name.trim()) {
    formNotice.value = "上游模型名称不能为空";
    return;
  }

  saving.value = true;
  formNotice.value = "";

  try {
    await api.upsertModelDefinition({
      ...form,
      model_ref: form.model_ref.trim(),
      name: form.name.trim(),
    });
    nav.closeModelRegistryEdit();
  } catch (err) {
    formNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    saving.value = false;
  }
}

function toggleCapability(field: "supports_streaming" | "supports_tools" | "supports_vision") {
  form[field] = form[field] === true ? undefined : true;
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
  <div class="registry-edit">
    <div class="page-header">
      <button class="btn btn-sm" type="button" @click="nav.closeModelRegistryEdit()">← 返回列表</button>
      <h2 class="page-title">{{ isEditing ? "编辑模型定义" : "添加模型定义" }}</h2>
      <span v-if="isEditing" class="edit-badge">{{ nav.modelRegistryEditId.value }} → {{ form.name }}</span>
    </div>

    <div v-if="loading" class="empty">加载中…</div>

    <div v-else class="edit-layout">
      <!-- Basic Info Section -->
      <section class="edit-section">
        <div class="section-header">
          <span class="section-icon section-icon-basic">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none"><rect x="2" y="2" width="12" height="12" rx="2" stroke="currentColor" stroke-width="1.4"/><path d="M5 6h6M5 9h4" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>
          </span>
          <div>
            <div class="section-title">基本信息</div>
            <div class="section-sub">模型引用键用于 Provider 绑定，上游名称是发给 API 的实际标识</div>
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
            <input v-model="contextDisplay" type="text" placeholder="例如 200K、1M、128000" />
          </label>
          <label>
            最大输出 tokens
            <input v-model="outputDisplay" type="text" placeholder="例如 16K、200K、32000" />
          </label>
        </div>
      </section>

      <!-- Pricing Section -->
      <section class="edit-section">
        <div class="section-header">
          <span class="section-icon section-icon-pricing">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none"><circle cx="8" cy="8" r="6" stroke="currentColor" stroke-width="1.4"/><path d="M8 4.5v7M6 6.5c0-.83.9-1.5 2-1.5s2 .67 2 1.5c0 1.5-2 1.25-2 2.5M6.5 11h3" stroke="currentColor" stroke-width="1.2" stroke-linecap="round" stroke-linejoin="round"/></svg>
          </span>
          <div>
            <div class="section-title">定价</div>
            <div class="section-sub">USD / 100 万 token，用于用量统计中的花费预估</div>
          </div>
        </div>
        <div class="pricing-grid">
          <label>
            输入
            <input v-model.number="form.pricing!.input_per_million" type="number" min="0" step="0.01" />
          </label>
          <label>
            输出
            <input v-model.number="form.pricing!.output_per_million" type="number" min="0" step="0.01" />
          </label>
          <label>
            缓存读
            <input v-model.number="form.pricing!.cache_read_per_million" type="number" min="0" step="0.01" />
          </label>
          <label>
            缓存写
            <input v-model.number="form.pricing!.cache_write_per_million" type="number" min="0" step="0.01" />
          </label>
        </div>
        <p class="pricing-hint">
          未填写单价的字段留空即可。Provider 中引用此模型时可覆盖定价。
        </p>
      </section>

      <!-- Capabilities Section -->
      <section class="edit-section">
        <div class="section-header">
          <span class="section-icon section-icon-cap">
            <svg width="16" height="16" viewBox="0 0 16 16" fill="none"><path d="M8 1l2 4 4.5.7-3.25 3.2.8 4.6L8 11.3l-4.05 2.2.8-4.6L1.5 5.7 6 5z" stroke="currentColor" stroke-width="1.3" stroke-linejoin="round"/></svg>
          </span>
          <div>
            <div class="section-title">能力标记</div>
            <div class="section-sub">标记模型支持的能力，供网关匹配和前端展示使用</div>
          </div>
        </div>
        <div class="capabilities-row">
          <button
            type="button"
            class="cap-chip"
            :class="{ active: form.supports_streaming === true }"
            @click="toggleCapability('supports_streaming')"
          >
            <svg v-if="form.supports_streaming === true" width="12" height="12" viewBox="0 0 12 12" fill="none"><path d="M2.5 6.5 5 9l4.5-6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>
            <svg v-else width="12" height="12" viewBox="0 0 12 12" fill="none"><circle cx="6" cy="6" r="4" stroke="currentColor" stroke-width="1.2"/></svg>
            流式输出
          </button>
          <button
            type="button"
            class="cap-chip"
            :class="{ active: form.supports_tools === true }"
            @click="toggleCapability('supports_tools')"
          >
            <svg v-if="form.supports_tools === true" width="12" height="12" viewBox="0 0 12 12" fill="none"><path d="M2.5 6.5 5 9l4.5-6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>
            <svg v-else width="12" height="12" viewBox="0 0 12 12" fill="none"><circle cx="6" cy="6" r="4" stroke="currentColor" stroke-width="1.2"/></svg>
            工具调用
          </button>
          <button
            type="button"
            class="cap-chip"
            :class="{ active: form.supports_vision === true }"
            @click="toggleCapability('supports_vision')"
          >
            <svg v-if="form.supports_vision === true" width="12" height="12" viewBox="0 0 12 12" fill="none"><path d="M2.5 6.5 5 9l4.5-6" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/></svg>
            <svg v-else width="12" height="12" viewBox="0 0 12 12" fill="none"><circle cx="6" cy="6" r="4" stroke="currentColor" stroke-width="1.2"/></svg>
            视觉理解
          </button>
        </div>
      </section>

      <!-- Save Section -->
      <section class="edit-section edit-section-footer">
        <p v-if="formNotice" class="err-text">{{ formNotice }}</p>
        <div class="btn-row save-row">
          <button class="btn btn-primary btn-save" :disabled="saving" @click="saveForm">
            {{ saving ? "保存中…" : "保存" }}
          </button>
          <button class="btn" type="button" @click="nav.closeModelRegistryEdit()">取消</button>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.registry-edit {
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

.section-icon-cap {
  background: color-mix(in srgb, var(--violet) 12%, transparent);
  color: var(--violet);
  border: 1px solid color-mix(in srgb, var(--violet) 20%, transparent);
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

.form-grid input {
  width: 100%;
}

/* Pricing */
.pricing-grid {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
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
  border: 1px dashed var(--border-subtle);
}

/* Capabilities */
.capabilities-row {
  display: flex;
  gap: 10px;
  flex-wrap: wrap;
}

.cap-chip {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  padding: 8px 16px;
  border-radius: 999px;
  font-size: 0.82rem;
  font-weight: 500;
  cursor: pointer;
  transition: all var(--transition);
  background: var(--bg);
  border: 1px solid var(--border-subtle);
  color: var(--text-dim);
}

.cap-chip:hover {
  border-color: var(--border);
  color: var(--text);
  background: var(--bg-hover);
}

.cap-chip.active {
  background: var(--accent-soft);
  border-color: var(--accent);
  color: var(--accent);
  font-weight: 600;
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

@media (max-width: 700px) {
  .edit-section {
    padding: 16px;
  }

  .form-grid,
  .pricing-grid {
    grid-template-columns: 1fr;
  }
}
</style>
