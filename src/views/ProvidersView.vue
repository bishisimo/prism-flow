<script setup lang="ts">
import WorkbenchSearch from "../components/WorkbenchSearch.vue";
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { NPopover } from "naive-ui";
import ChannelIcon from "../components/ChannelIcon.vue";
import AppIcon from "../components/AppIcon.vue";
import { api } from "../api";
import ProviderAccount from "../components/ProviderAccount.vue";
import ModelProbeDialog from "../components/ModelProbeDialog.vue";
import { useNavigation } from "../composables/useNavigation";
import { channelOrigin, BUILTIN_PROVIDER_PRESETS, modelsForProvider, providerModelDisplayItems, type ProviderPresetId } from "../providerPresets";
import { probeKey, snapshotsFromLogs, upstreamModelName, type ProbeTarget } from "../utils/probeTargets";
import type { ModelDefinition, ModelTestResult, Provider, ProviderProtocol, RequestLogEntry } from "../types";

const nav = useNavigation();
const providers = ref<Provider[]>([]);
const search = ref("");
const loading = ref(false);
const loadError = ref("");
const origins = ["全部", "内置", "自定义"] as const;
const origin = ref<(typeof origins)[number]>("全部");
const filteredProviders = computed(() => {
  const query = search.value.trim().toLowerCase();
  return providers.value.filter((p) => {
    const source = channelOrigin(p.channel_kind);
    if (origin.value !== "全部" && !source.startsWith(origin.value)) return false;
    return [p.name, source, p.base_url, protocolLabel(p.protocol)].join(" ").toLowerCase().includes(query);
  });
});
const registryModels = ref<ModelDefinition[]>([]);
const addMenuOpen = ref(false);
const rawTestLogs = ref<RequestLogEntry[]>([]);
const sessionResults = ref<Record<string, ModelTestResult>>({});
const probeProviderId = ref<string | null>(null);
const testingKey = ref<string | null>(null);
const probeNotice = ref("");

const probeResults = computed(() => ({
  ...snapshotsFromLogs(rawTestLogs.value),
  ...sessionResults.value,
}));
const probeProvider = computed(
  () => providers.value.find((provider) => provider.id === probeProviderId.value) ?? null,
);
const probeTargets = computed(() =>
  probeProvider.value ? probeTargetsFor(probeProvider.value) : [],
);

async function refresh() {
  loading.value = true;
  loadError.value = "";
  try {
  const [providerList, definitions] = await Promise.all([
    api.listProviders(),
    api.listModelDefinitions().catch(() => [] as ModelDefinition[]),
  ]);
  providers.value = providerList;
  registryModels.value = definitions;
  rawTestLogs.value = await api.getLatestTestLogs().catch(() => []);
  } catch (err) { loadError.value = String(err); } finally { loading.value = false; }
}

async function removeProvider(id: string) {
  if (!window.confirm("删除这个渠道？关联模型的绑定可能失效。")) return;
  try { await api.deleteProvider(id); await refresh(); } catch (err) { loadError.value = String(err); }
}

function probeTargetsFor(provider: Provider): ProbeTarget[] {
  return modelsForProvider(registryModels.value, provider.id).map((def) => {
    const upstream = (def.upstreams ?? []).find((item) => item.provider_id === provider.id);
    const model = upstream ? upstreamModelName(def, upstream) : def.name;
    const sameName = model === def.name;
    return {
      key: probeKey(provider.id, model),
      providerId: provider.id,
      model,
      title: def.name || def.model_ref,
      subtitle: sameName ? def.model_ref : `${def.model_ref} · 上游 ${model}`,
      active: def.lifecycle !== "outdated",
    };
  });
}

function openProbe(id: string) {
  probeProviderId.value = id;
  probeNotice.value = "";
}

async function runProbe(models?: string[]) {
  const provider = probeProvider.value;
  if (!provider) return;
  testingKey.value = models?.length === 1 ? probeKey(provider.id, models[0]) : "all";
  probeNotice.value = "";
  try {
    const result = await api.testProvider(provider.id, { models });
    const next = { ...sessionResults.value };
    for (const item of result.model_results ?? []) {
      next[probeKey(provider.id, item.model)] = item;
    }
    sessionResults.value = next;
    if (!(result.model_results ?? []).length) probeNotice.value = result.message;
    rawTestLogs.value = await api.getLatestTestLogs().catch(() => rawTestLogs.value);
  } catch (err) {
    probeNotice.value = err instanceof Error ? err.message : String(err);
  } finally {
    testingKey.value = null;
  }
}

function testOne(target: ProbeTarget) {
  void runProbe([target.model]);
}

function testAllActive() {
  const models = probeTargets.value.filter((target) => target.active).map((target) => target.model);
  void runProbe(models);
}

function protocolLabel(protocol: ProviderProtocol) {
  if (protocol === "openai_responses") return "OpenAI Responses";
  if (protocol === "anthropic_compatible") return "Anthropic Messages";
  return "OpenAI Chat";
}

function configuredModels(provider: Provider) {
  const testable = modelsForProvider(registryModels.value, provider.id).filter(
    (model) => model.lifecycle !== "outdated",
  );
  return providerModelDisplayItems(testable).filter((item) => item.configured);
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
  <div class="providers-panel">
    <div class="panel-header">
      <WorkbenchSearch v-model="search" class="search-box" label="搜索渠道" placeholder="搜索渠道、协议或地址" />
      <div class="filters" role="group" aria-label="渠道来源">
        <button v-for="item in origins" :key="item" :aria-pressed="origin === item" @click="origin = item">{{ item }}</button>
      </div>
      <span class="catalog-count">{{ filteredProviders.length }} 个渠道</span>
      <div class="panel-header-actions">
        <div class="add-menu-wrap" @keydown.esc="closeAllMenus">
          <button class="btn btn-primary" :aria-expanded="addMenuOpen" @click.stop="addMenuOpen = !addMenuOpen">
            <AppIcon name="plus" :size="16" />添加渠道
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
              <ChannelIcon :kind="preset.id === 'deepseek' ? 'deep_seek' : preset.id" />
              <span class="add-menu-item-label">{{ preset.label }}</span>
              <span v-if="preset.billing" class="billing">{{ preset.billing }}</span>
            </button>
            <button class="add-menu-item custom-entry" type="button" @click="createCustom">
              <ChannelIcon />
              <span class="add-menu-item-label">自定义渠道</span>
            </button>
          </div>
        </div>
      </div>
    </div>
    <div v-if="loadError" class="system-status warn" role="alert">{{ loadError }}<button class="btn btn-sm" @click="refresh">重试</button></div>
    <div v-if="loading && !providers.length" class="empty">加载中…</div>
    <div v-else-if="filteredProviders.length" class="catalog-grid">
      <article v-for="provider in filteredProviders" :key="provider.id" class="catalog-card">
        <div class="catalog-card-head">
          <span class="channel-icon" :class="{ custom: !provider.channel_kind }">
            <ChannelIcon :kind="provider.channel_kind" :size="23" />
          </span>
          <div class="identity">
            <button class="catalog-card-title" :title="provider.name" @click="nav.openProviderEdit(provider.id)">{{ provider.name }}</button>
            <span class="catalog-meta">{{ channelOrigin(provider.channel_kind) }}</span>
          </div>
          <span class="state" :class="{ enabled: provider.enabled }">{{ provider.enabled ? '已启用' : '已停用' }}</span>
        </div>
        <code class="endpoint" :title="provider.base_url">{{ provider.base_url }}</code>
        <dl class="catalog-facts">
          <div><dt>协议</dt><dd>{{ protocolLabel(provider.protocol) }}</dd></div>
          <div><dt>活跃模型</dt><dd>{{ configuredModels(provider).length }}</dd></div>
          <div><dt>凭证</dt><dd :class="{ missing: !provider.has_api_key }">{{ provider.has_api_key ? '已配置' : '未配置' }}</dd></div>
        </dl>
        <div class="catalog-card-footer">
          <button class="action primary" @click="nav.openProviderEdit(provider.id)">
            <AppIcon name="settings" :size="15" />{{ configuredModels(provider).length ? "配置" : "配置与测试" }}
          </button>
          <button v-if="configuredModels(provider).length" class="action" @click="openProbe(provider.id)">测试连接</button>
          <NPopover v-if="provider.has_api_key && (provider.channel_kind === 'deep_seek' || provider.channel_kind === 'opencode_go')"
            trigger="click" placement="bottom" :width="290" :show-arrow="false">
            <template #trigger>
              <button class="action">{{ provider.channel_kind === 'deep_seek' ? '查询余额' : '查询套餐额度' }}</button>
            </template>
            <ProviderAccount compact :kind="provider.channel_kind" :source="provider.id" :has-key="true" />
          </NPopover>
          <button class="action delete" :aria-label="'删除渠道 ' + provider.name" title="删除渠道" @click="removeProvider(provider.id)">
            <AppIcon name="trash" :size="16" />
          </button>
        </div>
      </article>
    </div>
    <div v-else-if="!loadError" class="empty">
      {{ providers.length ? '没有匹配的渠道' : '尚未添加上游渠道' }}
      <button v-if="providers.length" class="workbench-link" @click="search = ''; origin = '全部'">清除筛选</button>
      <button v-else class="workbench-link" @click.stop="addMenuOpen = true">添加首个渠道</button>
    </div>
  </div>

  <ModelProbeDialog
    v-if="probeProvider"
    :title="`测试 ${probeProvider.name}`"
    :targets="probeTargets"
    :results="probeResults"
    :testing-key="testingKey"
    :notice="probeNotice"
    all-label="测试全部活跃模型"
    @close="probeProviderId = null"
    @test-one="testOne"
    @test-all="testAllActive"
  />
</template>

<style scoped>
.providers-panel { container-type: inline-size; }
.panel-header, .filters, .search-box, .action, .state, .channel-icon { display: flex; align-items: center; }
.panel-header { gap: 12px; margin-bottom: 16px; flex-wrap: wrap; }
.search-box { position: relative; flex: 1; max-width: 330px; min-width: 0; color: var(--text-muted); }
.filters { border: 1px solid var(--border); background: var(--bg-panel); border-radius: 7px; padding: 3px; }
.filters button, .action { border: 0; color: var(--text-muted); font-size: 13px; background: transparent; border-radius: 5px; padding: 5px 10px; }
.filters button[aria-pressed="true"] { background: var(--accent-soft); color: var(--accent); font-weight: 600; }
.panel-header-actions { margin-left: auto; }
.catalog-card { gap: 15px; transition: border-color var(--transition); }
.catalog-card:hover { border-color: color-mix(in srgb, var(--accent) 36%, var(--border)); }
.catalog-card-head { align-items: center; }
.channel-icon { width: 38px; height: 38px; flex: none; justify-content: center; border-radius: 10px; background: var(--bg-elevated); border: 1px solid var(--border-subtle); }
.channel-icon.custom { color: var(--cyan); background: color-mix(in srgb, var(--cyan) 10%, transparent); }
.identity { flex: 1; min-width: 0; }
.identity .catalog-card-title { display: block; white-space: nowrap; max-width: 100%; text-overflow: ellipsis; margin-bottom: 3px; }
.state { flex: none; gap: 6px; color: var(--text-muted); font-size: 12px; }
.state::before { content: ""; width: 6px; height: 6px; border-radius: 50%; background: currentColor; }
.enabled { color: var(--green); }
.endpoint { display: block; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; background: var(--bg); padding: 8px 10px; border-radius: 6px; color: var(--text-muted); font: 12px/1.4 var(--mono); }
.catalog-facts { grid-template-columns: minmax(0, 1fr) auto auto; gap: 16px; }
.catalog-facts dd { overflow-wrap: anywhere; font-weight: 500; }
.catalog-card-footer { gap: 2px; margin-inline: -4px; padding-top: 10px; }
.action { gap: 5px; min-height: 30px; padding: 4px 6px; font-size: 12px; }
.action:hover, .filters button:hover { background: var(--bg-hover); color: var(--text); }
.primary { color: var(--text); font-weight: 600; }
.delete { margin-left: auto; }
.missing, .delete:hover { color: var(--rose); }
.delete:hover { background: var(--rose-soft); }
.empty { display: grid; justify-items: center; gap: 10px; }
@container (max-width: 585px) {
  .panel-header { gap: 8px; }
  .filters { order: 3; }
  .catalog-count { order: 4; }
  .panel-header-actions { margin-left: 0; }
  .search-box { max-width: none; flex-basis: calc(100% - 138px); }
  .catalog-facts { gap: 10px; }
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
  width: min(254px, 100cqw);
  max-height: calc(100dvh - 235px);
  overflow-y: auto;
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  box-shadow: var(--shadow);
  z-index: 100;
  padding: 4px 0 0;
  scroll-padding-bottom: 42px;
}

.add-menu-section {
  padding: 6px 14px 4px;
  font-size: 0.7rem;
  color: var(--text-muted);
  letter-spacing: 0.02em;
}

.add-menu-item.custom-entry {
  position: sticky;
  bottom: 0;
  border-top: 1px solid var(--border);
  background: var(--bg-panel);
}

.add-menu-item {
  display: flex;
  align-items: center;
  gap: 11px;
  width: 100%;
  padding: 10px 14px;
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

.billing {
  margin-left: auto;
  font-size: 0.72rem;
  color: var(--text-muted);
  line-height: 1.35;
}

</style>
