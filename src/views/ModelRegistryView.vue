<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import { api } from "../api";
import type { ModelDefinition, UpsertModelDefinitionPayload } from "../types";

const models = ref<ModelDefinition[]>([]);
const loading = ref(false);
const editingId = ref<string | null>(null);
const showForm = ref(false);
const formNotice = ref("");

const emptyForm = (): UpsertModelDefinitionPayload & { id: string } => ({
  id: "",
  tags: [],
  pricing: { input_per_million: 0, output_per_million: 0 },
});

const form = reactive<UpsertModelDefinitionPayload & { id: string }>(emptyForm());

async function refresh() {
  loading.value = true;
  try {
    models.value = await api.listModelDefinitions();
  } catch {
    models.value = [];
  } finally {
    loading.value = false;
  }
}

function openCreate() {
  editingId.value = null;
  Object.assign(form, emptyForm());
  showForm.value = true;
  formNotice.value = "";
}

function openEdit(def: ModelDefinition) {
  editingId.value = def.id;
  Object.assign(form, {
    id: def.id,
    tags: [...def.tags],
    pricing: def.pricing
      ? { ...def.pricing }
      : { input_per_million: 0, output_per_million: 0 },
    max_context: def.max_context,
    max_output: def.max_output,
    supports_streaming: def.supports_streaming,
    supports_tools: def.supports_tools,
    supports_vision: def.supports_vision,
  });
  showForm.value = true;
  formNotice.value = "";
}

function closeForm() {
  showForm.value = false;
  editingId.value = null;
  formNotice.value = "";
}

async function saveForm() {
  if (!form.id.trim()) {
    formNotice.value = "模型 ID 不能为空";
    return;
  }
  try {
    await api.upsertModelDefinition({ ...form, id: form.id.trim() });
    closeForm();
    await refresh();
  } catch (err) {
    formNotice.value = err instanceof Error ? err.message : String(err);
  }
}

async function removeModel(id: string) {
  await api.deleteModelDefinition(id);
  await refresh();
}

function formatContext(tokens?: number): string {
  if (!tokens) return "—";
  if (tokens >= 1_000_000) return `${(tokens / 1_000_000).toFixed(1)}M`;
  return `${(tokens / 1000).toFixed(0)}K`;
}

function formatPricing(p?: { input_per_million: number; output_per_million: number }): string {
  if (!p) return "—";
  return `$${p.input_per_million}/$${p.output_per_million}`;
}

onMounted(refresh);
</script>

<template>
  <div class="page-header">
    <h2 class="page-title">模型注册表</h2>
    <button class="btn btn-primary" type="button" @click="openCreate" style="margin-left: auto">
      添加模型
    </button>
  </div>

  <p class="registry-desc">
    集中管理模型的定价、上下文窗口和能力。Provider 中的模型引用此处的定义。
  </p>

  <div v-if="loading" class="empty">加载中…</div>

  <div v-else-if="!models.length" class="empty">
    暂无模型定义。点击「添加模型」手动创建。
  </div>

  <div v-else class="registry-table-wrap">
    <table class="registry-table">
      <thead>
        <tr>
          <th>模型 ID</th>
          <th>标签</th>
          <th>上下文</th>
          <th>定价 (输入/输出)</th>
          <th>操作</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="def in models" :key="def.id">
          <td>
            <code class="model-id">{{ def.id }}</code>
          </td>
          <td>
            <span v-for="tag in def.tags" :key="tag" class="chip chip-tag">{{ tag }}</span>
            <span v-if="!def.tags.length" class="text-dim">—</span>
          </td>
          <td>{{ formatContext(def.max_context) }}</td>
          <td>{{ formatPricing(def.pricing) }}</td>
          <td>
            <div class="btn-row">
              <button class="btn btn-sm" type="button" @click="openEdit(def)">编辑</button>
              <button class="btn btn-sm btn-ghost" type="button" @click="removeModel(def.id)">
                删除
              </button>
            </div>
          </td>
        </tr>
      </tbody>
    </table>
  </div>

  <Transition name="overlay">
    <div v-if="showForm" class="registry-form-overlay" @click.self="closeForm">
      <Transition name="form-panel">
        <div v-if="showForm" class="registry-form panel">
          <h3>{{ editingId ? "编辑模型定义" : "添加模型定义" }}</h3>

          <div class="form-grid">
            <label>
              模型 ID（上游 API 名称）
              <input
                v-model="form.id"
                :disabled="Boolean(editingId)"
                placeholder="例如 gpt-4o、claude-sonnet-4-20250514"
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
              <input v-model.number="form.max_context" type="number" min="0" step="1000" placeholder="例如 200000" />
            </label>
            <label>
              最大输出 tokens
              <input v-model.number="form.max_output" type="number" min="0" step="1000" placeholder="例如 16000" />
            </label>
          </div>

          <div class="panel-title" style="margin: 16px 0 8px">定价 ($/1M tokens)</div>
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

          <p v-if="formNotice" class="err-text">{{ formNotice }}</p>

          <div class="btn-row" style="margin-top: 16px">
            <button class="btn btn-primary" type="button" @click="saveForm">保存</button>
            <button class="btn" type="button" @click="closeForm">取消</button>
          </div>
        </div>
      </Transition>
    </div>
  </Transition>
</template>

<style scoped>
.btn-ghost {
  background: transparent;
  border-color: transparent;
  color: var(--text-dim);
}

.btn-ghost:hover:not(:disabled) {
  background: var(--rose-soft);
}

.overlay-enter-active,
.overlay-leave-active {
  transition: opacity var(--transition);
}

.overlay-enter-from,
.overlay-leave-to {
  opacity: 0;
}

.form-panel-enter-active,
.form-panel-leave-active {
  transition:
    opacity var(--transition),
    transform var(--transition);
}

.form-panel-enter-from,
.form-panel-leave-to {
  opacity: 0;
  transform: translateY(8px);
}

.registry-desc {
  margin: 0 0 4px;
  color: var(--text-dim);
  font-size: 0.85rem;
}

.registry-table-wrap {
  overflow-x: auto;
}

.registry-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.88rem;
}

.registry-table th,
.registry-table td {
  padding: 8px 12px;
  text-align: left;
  border-bottom: 1px solid var(--border-subtle);
}

.registry-table th {
  font-weight: 600;
  color: var(--text-dim);
  font-size: 0.8rem;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.model-id {
  font-family: var(--mono);
  font-size: 0.85rem;
  color: var(--text);
}

.text-dim {
  color: var(--text-dim);
  font-size: 0.82rem;
}

.chip {
  display: inline-block;
  padding: 2px 10px;
  border-radius: 999px;
  font-size: 0.78rem;
  font-weight: 500;
  border: 1px solid;
  margin-right: 4px;
}

.chip-tag {
  color: var(--accent);
  border-color: var(--accent-soft);
  background: var(--accent-soft);
}

.registry-form-overlay {
  position: fixed;
  inset: 0;
  background: rgba(0, 0, 0, 0.5);
  display: flex;
  align-items: center;
  justify-content: center;
  z-index: 100;
}

.registry-form {
  width: 560px;
  max-height: 85vh;
  overflow-y: auto;
  padding: 24px;
}

.registry-form h3 {
  margin: 0 0 16px;
}

.registry-form .form-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}

.registry-form .form-grid label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 0.82rem;
  color: var(--text-dim);
}

.registry-form .form-grid input,
.registry-form .form-grid select {
  width: 100%;
}

.pricing-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px;
}

.pricing-grid label {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 0.82rem;
  color: var(--text-dim);
}

.pricing-grid input {
  width: 100%;
}
</style>
