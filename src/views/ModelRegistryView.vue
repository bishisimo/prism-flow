<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import { api } from "../api";
import type { ModelDefinition, UpsertModelDefinitionPayload } from "../types";

const models = ref<ModelDefinition[]>([]);
const loading = ref(false);
const syncing = ref(false);
const editingId = ref<string | null>(null);
const showForm = ref(false);
const formNotice = ref("");
const syncNotice = ref("");

const emptyForm = (): UpsertModelDefinitionPayload => ({
  display_name: "",
  family: "",
  aliases: [],
  pricing: { input_per_million: 0, output_per_million: 0 },
  deprecated: false,
});

const form = reactive<UpsertModelDefinitionPayload>(emptyForm());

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
    display_name: def.display_name,
    family: def.family,
    aliases: [...def.aliases],
    protocol: def.protocol,
    pricing: def.pricing
      ? { ...def.pricing }
      : { input_per_million: 0, output_per_million: 0 },
    max_context: def.max_context,
    max_output: def.max_output,
    supports_streaming: def.supports_streaming,
    supports_tools: def.supports_tools,
    supports_vision: def.supports_vision,
    deprecated: def.deprecated,
    successor: def.successor,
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
  if (!form.display_name.trim()) {
    formNotice.value = "显示名称不能为空";
    return;
  }
  if (!form.family.trim()) {
    formNotice.value = "模型族不能为空";
    return;
  }
  try {
    await api.upsertModelDefinition(form);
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

async function syncFromProviders() {
  syncing.value = true;
  syncNotice.value = "";
  try {
    const created = await api.syncModelsToRegistry();
    await refresh();
    syncNotice.value = created > 0
      ? `已同步，新增 ${created} 个模型定义`
      : "已同步，所有模型均已注册";
    setTimeout(() => { syncNotice.value = ""; }, 3000);
  } catch (err) {
    syncNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    syncing.value = false;
  }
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
    <div class="btn-row">
      <button class="btn btn-sm btn-primary" type="button" :disabled="syncing" @click="syncFromProviders">
        {{ syncing ? "同步中…" : "从 Provider 同步" }}
      </button>
      <button class="btn btn-sm" type="button" @click="openCreate">
        添加模型
      </button>
    </div>
  </div>

  <p class="registry-desc">
    集中管理模型的定价、上下文窗口和能力。保存 Provider 时自动同步，也可手动点击「从 Provider 同步」。
  </p>
  <p v-if="syncNotice" class="sync-notice">{{ syncNotice }}</p>

  <div v-if="loading" class="empty">加载中…</div>

  <div v-else-if="!models.length" class="empty">
    暂无模型定义。先添加一个 Provider，然后点击「从 Provider 同步」自动填充。
  </div>

  <div v-else class="registry-table-wrap">
    <table class="registry-table">
      <thead>
        <tr>
          <th>名称</th>
          <th>族</th>
          <th>上下文</th>
          <th>定价 (输入/输出)</th>
          <th>状态</th>
          <th>操作</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="def in models" :key="def.id">
          <td>
            <strong>{{ def.display_name }}</strong>
            <div class="model-id-hint">{{ def.id }}</div>
          </td>
          <td>{{ def.family }}</td>
          <td>{{ formatContext(def.max_context) }}</td>
          <td>{{ formatPricing(def.pricing) }}</td>
          <td>
            <span v-if="def.deprecated" class="chip chip-warn">已废弃</span>
            <span v-else class="chip chip-ok">可用</span>
          </td>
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

  <div v-if="showForm" class="registry-form-overlay" @click.self="closeForm">
    <div class="registry-form panel">
      <h3>{{ editingId ? "编辑模型定义" : "添加模型定义" }}</h3>

      <div class="form-grid">
        <label>
          显示名称
          <input v-model="form.display_name" placeholder="例如 Claude Sonnet 4" />
        </label>
        <label>
          模型族
          <input v-model="form.family" placeholder="例如 claude-sonnet" />
        </label>
        <label>
          别名（逗号分隔）
          <input
            :value="(form.aliases ?? []).join(', ')"
            placeholder="逗号分隔"
            @input="
              form.aliases = ($event.target as HTMLInputElement).value
                .split(',')
                .map((s) => s.trim())
                .filter(Boolean)
            "
          />
        </label>
        <label>
          协议限定
          <select v-model="form.protocol">
            <option :value="undefined">通用</option>
            <option value="open_ai_compatible">OpenAI 兼容</option>
            <option value="anthropic_compatible">Anthropic 兼容</option>
          </select>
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

      <label class="checkbox-row" style="margin-top: 12px">
        <input v-model="form.deprecated" type="checkbox" />
        已废弃
      </label>

      <p v-if="formNotice" class="err-text">{{ formNotice }}</p>

      <div class="btn-row" style="margin-top: 16px">
        <button class="btn btn-primary" type="button" @click="saveForm">保存</button>
        <button class="btn" type="button" @click="closeForm">取消</button>
      </div>
    </div>
  </div>
</template>

<style scoped>
.registry-desc {
  margin: 0 0 4px;
  color: var(--text-dim);
  font-size: 0.85rem;
}

.sync-notice {
  margin: 4px 0 12px;
  color: var(--green);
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

.model-id-hint {
  font-size: 0.78rem;
  color: var(--text-dim);
  margin-top: 2px;
}

.chip {
  display: inline-block;
  padding: 2px 10px;
  border-radius: 999px;
  font-size: 0.78rem;
  font-weight: 500;
  border: 1px solid;
}

.chip-ok {
  color: var(--green);
  border-color: var(--green-soft);
  background: var(--green-soft);
}

.chip-warn {
  color: var(--amber);
  border-color: var(--amber-soft);
  background: var(--amber-soft);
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
