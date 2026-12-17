<script setup lang="ts">
import AppIcon from "../components/AppIcon.vue";
import WorkbenchSearch from "../components/WorkbenchSearch.vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api } from "../api";
import AppSelect from "../components/AppSelect.vue";
import ModelProbeDialog from "../components/ModelProbeDialog.vue";
import { useNavigation } from "../composables/useNavigation";
import { formatDurationMs } from "../utils/formatDuration";
import {
  probeKey,
  snapshotsFromLogs,
  upstreamModelName,
  type ProbeTarget,
} from "../utils/probeTargets";
import type {
  ModelDefinition,
  ModelTestResult,
  Provider,
  RequestLogEntry,
} from "../types";

const nav = useNavigation();
const models = ref<ModelDefinition[]>([]);
const providers = ref<Provider[]>([]);
const rawTestLogs = ref<RequestLogEntry[]>([]);
const sessionResults = ref<Record<string, ModelTestResult>>({});
const probeModel = ref<ModelDefinition | null>(null);
const testingKey = ref<string | null>(null);
const probeNotice = ref("");
const loading = ref(false);
const lifecycleFilter = ref<"all" | "current" | "outdated">("current");
const openMenu = ref<string | null>(null);
const lifecycleOptions = [
  { label: "全部状态", value: "all" },
  { label: "活跃", value: "current" },
  { label: "过时", value: "outdated" },
];
const outdatedCount = computed(
  () => models.value.filter((model) => model.lifecycle === "outdated").length,
);
const copySource = ref<ModelDefinition | null>(null);
const copyNotice = ref("");
const copyForm = ref({ model_ref: "", name: "" });

const canConfirmCopy = computed(() => {
  const modelRef = copyForm.value.model_ref.trim();
  const name = copyForm.value.name.trim();
  if (!modelRef || !name) return false;
  return !models.value.some((model) => model.model_ref === modelRef);
});

const search = ref("");
const category = ref<string | null>(null);
const loadError = ref("");
const categories = computed(() =>
  [...new Set(models.value.map((m) => m.group || "未分组"))].sort(),
);
const filteredModels = computed(() =>
  models.value.filter((m) => {
    if (lifecycleFilter.value === "current" && m.lifecycle === "outdated")
      return false;
    if (lifecycleFilter.value === "outdated" && m.lifecycle !== "outdated")
      return false;
    if (category.value !== null && (m.group || "未分组") !== category.value)
      return false;
    return [
      m.name,
      m.model_ref,
      m.group,
      ...(m.upstreams ?? []).map((u) => providerName(u.provider_id)),
    ]
      .join(" ")
      .toLowerCase()
      .includes(search.value.trim().toLowerCase());
  }),
);

const probeResults = computed(() => ({
  ...snapshotsFromLogs(rawTestLogs.value),
  ...sessionResults.value,
}));

const probeTargets = computed(() =>
  probeModel.value ? targetsForModel(probeModel.value) : [],
);

async function refresh() {
  loading.value = true;
  loadError.value = "";
  try {
    const [definitions, providerList, logs] = await Promise.all([
      api.listModelDefinitions(),
      api.listProviders().catch(() => [] as Provider[]),
      api.getLatestTestLogs().catch(() => [] as RequestLogEntry[]),
    ]);
    models.value = definitions;
    providers.value = providerList;
    rawTestLogs.value = logs;
  } catch (err) {
    loadError.value = String(err);
  } finally {
    loading.value = false;
  }
}

function providerName(id: string): string {
  return providers.value.find((provider) => provider.id === id)?.name ?? id;
}

function targetsForModel(def: ModelDefinition): ProbeTarget[] {
  // Older configs may still contain multiple upstream bindings. Match the
  // editor and router by probing only the first binding by priority.
  const upstream = [...(def.upstreams ?? [])].sort(
    (a, b) => (a.priority ?? 0) - (b.priority ?? 0),
  )[0];
  return upstream
    ? [upstream].map((upstream) => {
        const model = upstreamModelName(def, upstream);
        return {
          key: probeKey(upstream.provider_id, model),
          providerId: upstream.provider_id,
          model,
          title: providerName(upstream.provider_id),
          subtitle: model,
          active: true,
        };
      })
    : [];
}

function bindingRows(def: ModelDefinition) {
  return targetsForModel(def).map((target) => ({
    ...target,
    result: probeResults.value[target.key] ?? null,
  }));
}

function probeLabel(result: ModelTestResult | null): string {
  if (!result) return "未测";
  if (!result.ok) return "失败";
  return `成功 ${formatDurationMs(result.latency_ms)}`;
}

function openModelProbe(def: ModelDefinition) {
  probeModel.value = def;
  probeNotice.value =
    (def.upstreams?.length ?? 0) > 1
      ? "该模型还保留旧的多渠道绑定；本次仅测试优先级最高的渠道。运行时仍可能回退到其他旧绑定，编辑并保存模型后会移除它们。"
      : "";
}

async function runBinding(target: ProbeTarget, keepTesting = false) {
  if (!keepTesting) testingKey.value = target.key;
  try {
    const result = await api.testProvider(target.providerId, {
      models: [target.model],
    });
    const item =
      (result.model_results ?? []).find((row) => row.model === target.model) ??
      result.model_results?.[0];
    if (item) {
      sessionResults.value = { ...sessionResults.value, [target.key]: item };
    } else if (result.message) {
      probeNotice.value = result.message;
    }
  } catch (err) {
    probeNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    if (!keepTesting) testingKey.value = null;
  }
}

function testOne(target: ProbeTarget) {
  void runBinding(target);
}

async function testAllBindings() {
  testingKey.value = "all";
  probeNotice.value = "";
  for (const target of probeTargets.value) {
    await runBinding(target, true);
  }
  testingKey.value = null;
  rawTestLogs.value = await api
    .getLatestTestLogs()
    .catch(() => rawTestLogs.value);
}

async function removeModel(id: string) {
  await api.deleteModelDefinition(id);
  await refresh();
}

function openCopy(def: ModelDefinition) {
  copySource.value = def;
  copyNotice.value = "";
  copyForm.value = { model_ref: "", name: "" };
}

function closeCopy() {
  copySource.value = null;
  copyNotice.value = "";
}

async function confirmCopy() {
  if (!copySource.value || !canConfirmCopy.value) {
    copyNotice.value = "请填写不冲突的模型引用键和上游名称";
    return;
  }
  try {
    const created = await api.duplicateModelDefinition({
      source_ref: copySource.value.model_ref,
      model_ref: copyForm.value.model_ref.trim(),
      name: copyForm.value.name.trim(),
    });
    closeCopy();
    nav.openModelRegistryEdit(created.model_ref);
  } catch (err) {
    copyNotice.value = err instanceof Error ? err.message : String(err);
  }
}

function setLifecycleFilter(value: string | number | null) {
  if (value === "all" || value === "current" || value === "outdated") {
    lifecycleFilter.value = value;
  }
}

function toggleMenu(id: string) {
  openMenu.value = openMenu.value === id ? null : id;
}

function closeMenu() {
  openMenu.value = null;
}

async function removeOutdated() {
  closeMenu();
  const outdated = models.value.filter(
    (model) => model.lifecycle === "outdated",
  );
  if (!outdated.length) return;
  const names = outdated.map((model) => model.model_ref).join("\n");
  if (
    !window.confirm(
      `将从模型目录删除以下过时模型，并清理指向它们的代理：\n${names}`,
    )
  ) {
    return;
  }
  await api.deleteOutdatedModels();
  await refresh();
}

async function autoGroup() {
  loading.value = true;
  try {
    models.value = await api.autoGroupModels();
  } catch (err) {
    loadError.value = String(err);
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
    p.cache_read_per_million != null &&
    Number.isFinite(p.cache_read_per_million)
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

function onDocumentClick(event: MouseEvent) {
  const target = event.target;
  if (target instanceof Element && target.closest("[data-menu-root]")) return;
  closeMenu();
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") closeMenu();
}

onMounted(() => {
  void refresh();
  document.addEventListener("click", onDocumentClick);
  document.addEventListener("keydown", onKeydown);
});

onBeforeUnmount(() => {
  document.removeEventListener("click", onDocumentClick);
  document.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <div class="page-header">
    <WorkbenchSearch v-model="search" label="搜索模型" placeholder="搜索模型、引用键或渠道" />
    <AppSelect
      class="lifecycle-filter"
      :model-value="lifecycleFilter"
      :options="lifecycleOptions"
      @update:model-value="setLifecycleFilter"
    />
    <button class="btn" type="button" @click="autoGroup">自动分组</button>
    <div class="overflow" data-menu-root>
      <button class="btn" type="button" @click="toggleMenu('page')">
        更多
      </button>
      <div v-if="openMenu === 'page'" class="overflow-menu">
        <button
          class="menu-item danger"
          type="button"
          :disabled="!outdatedCount"
          @click="removeOutdated"
        >
          删除过时模型{{ outdatedCount ? `（${outdatedCount}）` : "" }}
        </button>
      </div>
    </div>
    <button
      class="btn btn-primary header-add"
      type="button"
      @click="nav.openModelRegistryCreate()"
    >
      <AppIcon name="plus" :size="16" />添加模型
    </button>
  </div>

  <div class="category-tabs" aria-label="模型分类">
    <span class="catalog-count">{{ filteredModels.length }} 个模型</span>
    <button
      :class="{ active: category === null }"
      :aria-pressed="category === null"
      @click="category = null"
    >
      全部分类</button
    ><button
      v-for="name in categories"
      :key="name"
      :class="{ active: category === name }"
      :aria-pressed="category === name"
      @click="category = name"
    >
      {{ name }}
    </button>
  </div>
  <div v-if="loadError" class="system-status warn" role="alert">
    {{ loadError }}<button class="btn btn-sm" @click="refresh">重试</button>
  </div>
  <div v-if="loading && !models.length" class="empty">加载中…</div>
  <div v-else-if="filteredModels.length" class="catalog-grid">
    <article
      v-for="def in filteredModels"
      :key="def.model_ref"
      class="catalog-card"
    >
      <div class="catalog-card-head">
        <span class="model-icon"><AppIcon name="box" :size="20" /></span>
        <div class="model-identity">
        <button
          class="catalog-card-title" :title="def.name"
          @click="nav.openModelRegistryEdit(def.model_ref)"
        >
          {{ def.name }}</button>
          <span class="catalog-meta">{{ def.group || "未分组" }}</span>
        </div>
        <span
          class="badge"
          :class="def.lifecycle === 'outdated' ? '' : 'ok'"
          >{{ def.lifecycle === "outdated" ? "过时" : "活跃" }}</span
        >
      </div>
      <code class="model-reference" :title="def.model_ref">{{ def.model_ref }}</code>
      <dl class="catalog-facts">
        <div>
          <dt>上下文</dt>
          <dd>{{ formatContext(def.max_context) }}</dd>
        </div>
        <div>
          <dt>输入 / 输出 / 缓存（每百万）</dt>
          <dd>{{ formatPricing(def.pricing) }}</dd>
        </div>
      </dl>
      <div class="catalog-bindings">
        <div
          v-for="row in bindingRows(def)"
          :key="row.key"
          class="catalog-meta"
        >
          <span>{{ row.title }}</span><span
            :class="row.result?.ok ? 'text-success' : ''"
            >{{ probeLabel(row.result) }}</span
          >
        </div>
        <span v-if="(def.upstreams?.length ?? 0) > 1" class="catalog-meta"
          >保留
          {{ def.upstreams.length }} 条旧渠道绑定；优先级最高的一条为首选</span
        ><span v-if="!def.upstreams?.length" class="catalog-meta"
          >未绑定渠道</span
        >
      </div>
      <div class="catalog-card-footer">
        <button
          class="btn btn-sm"
          @click="nav.openModelRegistryEdit(def.model_ref)"
        >
          <AppIcon name="settings" :size="15" /> 编辑</button
        ><button
          class="btn btn-sm"
          :disabled="!def.upstreams?.length"
          @click="openModelProbe(def)"
        >
          测试</button
        ><button class="btn btn-sm" @click="openCopy(def)"><AppIcon name="copy" :size="15" /> 复制</button
        ><button
          class="btn btn-sm btn-danger"
          :aria-label="'删除模型 ' + def.name" title="删除模型"
          @click="removeModel(def.model_ref)"
        >
          <AppIcon name="trash" :size="16" />
        </button>
      </div>
    </article>
  </div>
  <div v-else-if="!loadError" class="empty">
    {{ models.length ? "没有符合筛选的模型" : "尚未添加模型" }}
  </div>

  <Teleport to="body">
    <div v-if="copySource" class="copy-backdrop" @click.self="closeCopy">
      <form class="copy-dialog" @submit.prevent="confirmCopy">
        <h3>复制 {{ copySource.name }}</h3>
        <p class="copy-hint">
          绑定、定价和上下文会一并复制。客户端用新的引用键或上游名称请求即可。
        </p>
        <label>
          模型引用键（model_ref）
          <input v-model="copyForm.model_ref" placeholder="例如 gpt-6.0-sol" />
        </label>
        <label>
          上游模型名称（name）
          <input v-model="copyForm.name" placeholder="例如 gpt-6.0-sol" />
        </label>
        <p v-if="copyNotice" class="form-error">{{ copyNotice }}</p>
        <div class="btn-row">
          <button class="btn" type="button" @click="closeCopy">取消</button>
          <button
            class="btn btn-primary"
            type="submit"
            :disabled="!canConfirmCopy"
          >
            创建
          </button>
        </div>
      </form>
    </div>
  </Teleport>

  <ModelProbeDialog
    v-if="probeModel"
    :title="`测试 ${probeModel.name}`"
    :targets="probeTargets"
    :results="probeResults"
    :testing-key="testingKey"
    :notice="probeNotice"
    all-label="测试上游渠道"
    @close="probeModel = null"
    @test-one="testOne"
    @test-all="testAllBindings"
  />
</template>

<style scoped>
 .page-header { flex-wrap: wrap; gap: 10px; margin-bottom: 12px; }
.page-header .workbench-search { flex: 1; max-width: 330px; }
.header-add, .catalog-card-footer .btn { display: inline-flex; align-items: center; gap: 6px; }
.category-tabs { align-items: center; }
.category-tabs .catalog-count { order: 1; margin-left: auto; }
.catalog-card-head { align-items: center; }
.model-icon { display: grid; place-items: center; width: 38px; height: 38px; border-radius: 10px; background: var(--bg); color: var(--text-muted); flex: none; }
.model-identity { flex: 1; min-width: 0; }
.catalog-card-title, .model-reference { display: block; max-width: 100%; overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }
.catalog-card-title { margin-bottom: 3px; }
.model-reference { padding: 8px 10px; color: var(--text-muted); background: var(--bg); border-radius: 6px; font: 12px/1.4 var(--mono); }
.catalog-facts { grid-template-columns: minmax(64px, 1fr) minmax(0, 2fr); font-variant-numeric: tabular-nums; }
.catalog-facts dd { overflow-wrap: anywhere; }
.catalog-card-footer .btn { border: 0; box-shadow: none; padding: 5px 7px; color: var(--text-muted); background: transparent; }
.catalog-card-footer .btn:first-child { color: var(--text); font-weight: 600; }
.catalog-card-footer .btn:hover { background: var(--bg-hover); }
.catalog-card-footer .btn-danger:hover { color: var(--rose); background: var(--rose-soft); }
@media (max-width: 940px) {
  .page-header .workbench-search { max-width: none; flex-basis: calc(100% - 165px); }
}
@media (max-width: 560px) {
  .page-header { gap: 8px; }
  .page-header .lifecycle-filter { flex-basis: 94px; width: 94px; }
  .page-header .workbench-search { flex-basis: calc(100% - 102px); }
  .page-header .btn { padding: 7px 10px; font-size: 13px; }
  .page-header .overflow-menu { right: auto; left: -54px; }
}
.catalog-bindings {
  display: flex;
  flex-direction: column;
  gap: 6px;
}
.catalog-bindings > div {
  display: flex;
  justify-content: space-between;
  gap: 12px;
}

.copy-backdrop {
  position: fixed;
  inset: 0;
  z-index: 1000;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(0, 0, 0, 0.45);
}
.copy-dialog {
  width: min(440px, calc(100vw - 32px));
  max-height: min(85vh, 640px);
  overflow: auto;
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius);
  box-shadow: var(--shadow-lg);
  padding: 16px 20px;
  display: flex;
  flex-direction: column;
  gap: 12px;
  color: var(--text);
}
.copy-dialog h3 {
  margin: 0;
  font-size: 1rem;
  font-weight: 600;
}
.copy-hint {
  margin: 0;
  color: var(--text-muted);
  font-size: 0.85rem;
}
.copy-dialog label:not(.checkbox-row) {
  display: flex;
  flex-direction: column;
  gap: 4px;
  font-size: 12px;
  color: var(--text-dim);
}
</style>

<style scoped>
.lifecycle-filter {
  width: 148px;
  flex: 0 0 148px;
}
.header-add {
  margin-left: auto;
}
.overflow {
  position: relative;
}
.overflow-menu {
  position: absolute;
  top: calc(100% + 4px);
  right: 0;
  z-index: 20;
  min-width: 180px;
  padding: 4px 0;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-panel);
  box-shadow: var(--shadow);
}
.menu-item {
  display: block;
  width: 100%;
  padding: 8px 12px;
  border: none;
  background: none;
  color: var(--text);
  font-size: 13px;
  text-align: left;
}
.menu-item:hover {
  background: var(--bg-hover);
}
.menu-item.danger {
  color: var(--rose);
}
.menu-item:disabled {
  opacity: 0.5;
  cursor: not-allowed;
}
.form-error {
  color: var(--rose);
}
.text-success {
  color: var(--green);
}
</style>
