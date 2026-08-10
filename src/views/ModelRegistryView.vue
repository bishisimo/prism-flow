<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import type { ModelDefinition } from "../types";

const nav = useNavigation();
const models = ref<ModelDefinition[]>([]);
const loading = ref(false);

interface ModelGroup {
  name: string;
  models: ModelDefinition[];
}

const groupedModels = computed<ModelGroup[]>(() => {
  const map = new Map<string, ModelDefinition[]>();
  const noGroup: ModelDefinition[] = [];
  for (const m of models.value) {
    if (m.group) {
      const list = map.get(m.group) ?? [];
      list.push(m);
      map.set(m.group, list);
    } else {
      noGroup.push(m);
    }
  }
  const result: ModelGroup[] = [];
  for (const [name, list] of [...map.entries()].sort((a, b) => a[0].localeCompare(b[0]))) {
    result.push({ name, models: list });
  }
  if (noGroup.length) {
    result.push({ name: "", models: noGroup });
  }
  return result;
});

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

async function removeModel(id: string) {
  await api.deleteModelDefinition(id);
  await refresh();
}

async function autoGroup() {
  loading.value = true;
  try {
    models.value = await api.autoGroupModels();
  } catch {
    // ignore
  } finally {
    loading.value = false;
  }
}

function formatContext(tokens?: number): string {
  if (!tokens) return "—";
  if (tokens >= 1_000_000) return `${(tokens / 1_000_000).toFixed(1)}M`;
  return `${(tokens / 1000).toFixed(0)}K`;
}

function formatPricing(p?: {
  input_per_million: number;
  output_per_million: number;
  cache_read_per_million?: number;
}): string {
  if (!p) return "—";
  const cache =
    p.cache_read_per_million != null && Number.isFinite(p.cache_read_per_million)
      ? `$${p.cache_read_per_million}`
      : "—";
  return `$${p.input_per_million}/$${p.output_per_million}/${cache}`;
}

watch(
  () => nav.currentView.value,
  (view) => {
    if (view === "model-registry") {
      void refresh();
    }
  },
);

onMounted(refresh);
</script>

<template>
  <div class="page-header">
    <h2 class="page-title">模型注册表</h2>
    <button
      class="btn"
      type="button"
      style="margin-left: auto"
      @click="autoGroup"
    >
      自动分组
    </button>
    <button
      class="btn btn-primary"
      type="button"
      @click="nav.openModelRegistryCreate()"
    >
      添加模型
    </button>
  </div>

  <p class="registry-desc">
    集中管理模型的定价、上下文窗口和能力。Provider 中的模型引用此处的定义。
  </p>

  <div v-if="loading" class="empty">加载中…</div>

  <div v-else-if="!models.length" class="empty-state">
    <div class="empty-icon">⊞</div>
    <div class="empty-title">暂无模型定义</div>
    <div class="empty-sub">点击「添加模型」注册你的第一个模型定义</div>
    <button
      class="btn btn-primary"
      type="button"
      @click="nav.openModelRegistryCreate()"
    >
      添加模型
    </button>
  </div>

  <div v-else class="registry-accordion">
    <details
      v-for="group in groupedModels"
      :key="group.name || '__ungrouped'"
      class="accordion-item"
      open
    >
      <summary class="accordion-trigger">
        <span class="accordion-chevron">
          <svg width="12" height="12" viewBox="0 0 12 12" fill="none">
            <path d="M3 4.5 6 7.5 9 4.5" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round"/>
          </svg>
        </span>
        <span v-if="group.name" class="accordion-title">{{ group.name }}</span>
        <span v-else class="accordion-title accordion-title-dim">未分组</span>
        <span class="accordion-badge">{{ group.models.length }}</span>
      </summary>
      <div class="accordion-content">
        <table class="registry-table">
          <thead>
            <tr>
              <th>模型 ID</th>
              <th>标签</th>
              <th>上下文</th>
              <th>定价 (输入/输出/缓存)</th>
              <th>能力</th>
              <th>操作</th>
            </tr>
          </thead>
          <tbody>
            <tr v-for="def in group.models" :key="def.model_ref">
              <td>
                <code class="model-id">{{ def.name }}</code>
                <span v-if="def.model_ref !== def.name" class="model-ref-hint">{{ def.model_ref }}</span>
              </td>
              <td>
                <span v-for="tag in (def.tags ?? [])" :key="tag" class="chip chip-tag">{{ tag }}</span>
                <span v-if="!(def.tags ?? []).length" class="text-dim">—</span>
              </td>
              <td class="mono">{{ formatContext(def.max_context) }}</td>
              <td class="mono">{{ formatPricing(def.pricing) }}</td>
              <td>
                <span v-if="def.supports_streaming" class="cap-badge" title="流式输出">S</span>
                <span v-if="def.supports_tools" class="cap-badge" title="工具调用">T</span>
                <span v-if="def.supports_vision" class="cap-badge" title="视觉理解">V</span>
                <span v-if="!def.supports_streaming && !def.supports_tools && !def.supports_vision" class="text-dim">—</span>
              </td>
              <td>
                <div class="btn-row">
                  <button class="btn btn-sm" type="button" @click="nav.openModelRegistryEdit(def.model_ref)">编辑</button>
                  <button class="btn btn-sm btn-danger-text" type="button" @click="removeModel(def.model_ref)">删除</button>
                </div>
              </td>
            </tr>
          </tbody>
        </table>
      </div>
    </details>
  </div>
</template>

<style scoped>
.btn-ghost {
  background: transparent;
  border-color: transparent;
  color: var(--text-dim);
}
.btn-ghost:hover:not(:disabled) {
  background: var(--rose-soft);
  border-color: transparent;
}

.btn-danger-text {
  background: transparent;
  border-color: transparent;
  color: var(--rose);
}
.btn-danger-text:hover:not(:disabled) {
  background: var(--rose-soft);
  border-color: transparent;
  color: var(--rose);
}

.registry-desc {
  margin: 0 0 16px;
  color: var(--text-dim);
  font-size: 0.85rem;
}

/* Empty state */
.empty-state {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 12px;
  padding: 64px 24px;
  text-align: center;
}
.empty-icon { font-size: 2.4rem; color: var(--text-dim); opacity: 0.4; margin-bottom: 4px; }
.empty-title { font-size: 1rem; font-weight: 600; color: var(--text); }
.empty-sub { font-size: 0.85rem; color: var(--text-dim); margin-bottom: 8px; }

/* Accordion */
.registry-accordion {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.accordion-item {
  background: var(--bg-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-lg);
  box-shadow: var(--shadow-sm);
  overflow: hidden;
}

.accordion-trigger {
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 12px 16px;
  cursor: pointer;
  list-style: none;
  user-select: none;
  transition: background var(--transition);
  font-weight: 600;
}
.accordion-trigger::-webkit-details-marker { display: none; }
.accordion-trigger::marker { display: none; content: ""; }
.accordion-trigger:hover { background: var(--bg-hover); }

.accordion-chevron {
  display: inline-flex;
  color: var(--text-dim);
  transition: transform 0.2s ease;
  flex-shrink: 0;
}
.accordion-item:not([open]) .accordion-chevron {
  transform: rotate(-90deg);
}

.accordion-title {
  font-size: 0.88rem;
  font-weight: 700;
  color: var(--violet);
  letter-spacing: 0.02em;
}
.accordion-title-dim {
  color: var(--text-dim);
  font-weight: 600;
}

.accordion-badge {
  font-family: var(--mono);
  font-size: 0.72rem;
  font-weight: 600;
  color: var(--text-dim);
  background: var(--bg-hover);
  border: 1px solid var(--border-subtle);
  border-radius: 999px;
  padding: 1px 8px;
  margin-left: auto;
}

.accordion-content {
  border-top: 1px solid var(--border-subtle);
  overflow: hidden;
}

/* Table */
.registry-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.88rem;
}
.registry-table th,
.registry-table td {
  padding: 10px 14px;
  text-align: left;
  border-bottom: 1px solid var(--border-subtle);
}
.registry-table th {
  font-weight: 600;
  color: var(--text-dim);
  font-size: 0.78rem;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  background: color-mix(in srgb, var(--bg-elevated) 50%, transparent);
}
.registry-table tbody tr:last-child td { border-bottom: none; }
.registry-table tbody tr:hover { background: var(--bg-hover); }
.registry-table tbody tr { transition: background var(--transition); }

.model-id { font-family: var(--mono); font-size: 0.84rem; color: var(--text); font-weight: 500; }
.model-ref-hint { display: block; font-family: var(--mono); font-size: 0.7rem; color: var(--text-dim); margin-top: 2px; opacity: 0.7; }
.mono { font-family: var(--mono); font-size: 0.84rem; }
.text-dim { color: var(--text-dim); font-size: 0.82rem; }

.chip {
  display: inline-block;
  padding: 2px 10px;
  border-radius: 999px;
  font-size: 0.76rem;
  font-weight: 500;
  border: 1px solid;
  margin-right: 4px;
}
.chip-tag {
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 30%, transparent);
  background: var(--accent-soft);
}

.cap-badge {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 22px;
  height: 22px;
  border-radius: 6px;
  font-family: var(--mono);
  font-size: 0.7rem;
  font-weight: 700;
  margin-right: 4px;
  background: color-mix(in srgb, var(--violet) 12%, transparent);
  color: var(--violet);
  border: 1px solid color-mix(in srgb, var(--violet) 25%, transparent);
}
</style>
