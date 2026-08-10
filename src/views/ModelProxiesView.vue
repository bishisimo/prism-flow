<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import type { ClientModelEntry, ClientModelMap, ModelProxy, Provider } from "../types";

const BUILTIN_CLIENTS = [
  { id: "codex", label: "Codex" },
  { id: "claude-code", label: "Claude Code" },
] as const;

const CLIENT_MODEL_PRESETS: Record<string, string[]> = {
  codex: ["gpt-5", "gpt-5-mini", "o4-mini"],
  "claude-code": ["claude", "claude-sonnet", "claude-opus", "claude-haiku"],
};

const nav = useNavigation();
const proxies = ref<ModelProxy[]>([]);
const providers = ref<Provider[]>([]);
const maps = ref<ClientModelMap[]>([]);
const loading = ref(false);
const saving = ref(false);
const saveError = ref("");
const saveOk = ref("");

const selectedClient = ref("");
const selectedModel = ref("");
const showAddClient = ref(false);
const newClientId = ref("");
const newModelName = ref("");
const proxyFilter = ref("");

const binding = reactive({
  proxy_id: "",
  published: true,
  is_default: false,
});

const clientLabel = (id: string) =>
  BUILTIN_CLIENTS.find((c) => c.id === id)?.label ?? id;

const clientList = computed(() => {
  const ids = new Set(
    maps.value.map((m) => m.client).filter((id) => id !== "default"),
  );
  for (const b of BUILTIN_CLIENTS) ids.add(b.id);
  return [...ids].sort((a, b) => {
    const ai = BUILTIN_CLIENTS.findIndex((c) => c.id === a);
    const bi = BUILTIN_CLIENTS.findIndex((c) => c.id === b);
    if (ai >= 0 || bi >= 0) return (ai < 0 ? 99 : ai) - (bi < 0 ? 99 : bi);
    return a.localeCompare(b);
  });
});

const modelEntries = computed(
  () => maps.value.find((m) => m.client === selectedClient.value)?.entries ?? [],
);

const enabledProxies = computed(() => proxies.value.filter((p) => p.enabled));

const providerName = (id: string) =>
  providers.value.find((p) => p.id === id)?.name ?? id;

function primaryRoute(proxy: ModelProxy): string {
  const sorted = [...proxy.candidates].sort(
    (a, b) => (a.priority ?? 0) - (b.priority ?? 0),
  );
  const top = sorted[0];
  if (!top) return "无上游候选";
  return `${providerName(top.provider_id)} · ${top.upstream_model}`;
}

function proxySearchBlob(proxy: ModelProxy): string {
  const parts = [
    proxy.id,
    proxy.display_name,
    ...proxy.candidates.flatMap((c) => [
      c.upstream_model,
      c.provider_id,
      providerName(c.provider_id),
    ]),
  ];
  return parts.join(" ").toLowerCase();
}

const filteredProxies = computed(() => {
  const q = proxyFilter.value.trim().toLowerCase();
  const list = enabledProxies.value;
  if (!q) return list;
  return list.filter((p) => proxySearchBlob(p).includes(q));
});

const proxyLabel = (id: string) => {
  if (!id) return "未绑定";
  const p = proxies.value.find((x) => x.id === id);
  return p ? p.display_name || p.id : id;
};

function ensureMapLocal(client: string): ClientModelMap {
  let map = maps.value.find((m) => m.client === client);
  if (!map) {
    map = { client, entries: [] };
    maps.value = [...maps.value, map];
  }
  return map;
}

function selectClient(client: string) {
  selectedClient.value = client;
  selectedModel.value = "";
  saveError.value = "";
  saveOk.value = "";
  proxyFilter.value = "";
  ensureMapLocal(client);
  const entries = maps.value.find((m) => m.client === client)?.entries ?? [];
  if (entries.length) {
    selectModel(entries[0].client_model);
  }
}

function selectModel(name: string) {
  selectedModel.value = name;
  saveError.value = "";
  saveOk.value = "";
  const entry = maps.value
    .find((m) => m.client === selectedClient.value)
    ?.entries.find((e) => e.client_model === name);
  binding.proxy_id = entry?.proxy_id ?? "";
  binding.published = entry?.published ?? true;
  binding.is_default = entry?.is_default ?? false;
}

async function refresh() {
  loading.value = true;
  saveError.value = "";
  try {
    const [proxyList, mapList, providerList] = await Promise.all([
      api.listModelProxies(),
      api.listClientModelMaps(),
      api.listProviders(),
    ]);
    proxies.value = proxyList;
    maps.value = mapList;
    providers.value = providerList;

    for (const b of BUILTIN_CLIENTS) {
      ensureMapLocal(b.id);
    }

    // 内置客户端空门面时自动落盘默认槽位
    for (const b of BUILTIN_CLIENTS) {
      const map = maps.value.find((m) => m.client === b.id);
      const preset = CLIENT_MODEL_PRESETS[b.id];
      if (map && preset && map.entries.length === 0) {
        const entries: ClientModelEntry[] = preset.map((name, i) => ({
          client_model: name,
          proxy_id: proxyList.some((p) => p.enabled && p.id === name) ? name : "",
          published: true,
          is_default: i === 0,
        }));
        try {
          const saved = await api.upsertClientModelMap({ client: b.id, entries });
          const idx = maps.value.findIndex((m) => m.client === saved.client);
          if (idx >= 0) maps.value[idx] = saved;
          else maps.value.push(saved);
        } catch {
          // 保持本地预设展示，下一次操作再落盘
          map.entries = entries;
        }
      }
    }

    if (!selectedClient.value || !clientList.value.includes(selectedClient.value)) {
      selectClient(clientList.value[0] ?? "codex");
    } else if (selectedModel.value) {
      selectModel(selectedModel.value);
    } else {
      selectClient(selectedClient.value);
    }
  } finally {
    loading.value = false;
  }
}

async function persistCurrentMap(entries: ClientModelEntry[]) {
  if (!selectedClient.value) return;
  saving.value = true;
  saveError.value = "";
  saveOk.value = "";
  try {
    const saved = await api.upsertClientModelMap({
      client: selectedClient.value,
      entries,
    });
    const idx = maps.value.findIndex((m) => m.client === saved.client);
    if (idx >= 0) maps.value[idx] = saved;
    else maps.value.push(saved);
    saveOk.value = "已保存";
  } catch (err) {
    saveError.value = err instanceof Error ? err.message : String(err);
  } finally {
    saving.value = false;
  }
}

async function addClient() {
  const id = newClientId.value.trim().toLowerCase();
  if (!id) {
    saveError.value = "请填写客户端 ID";
    return;
  }
  if (!/^[a-z0-9_-]+$/.test(id)) {
    saveError.value = "客户端 ID 仅支持小写字母、数字、下划线和连字符";
    return;
  }
  if (clientList.value.includes(id)) {
    saveError.value = "客户端已存在";
    return;
  }

  const preset = CLIENT_MODEL_PRESETS[id] ?? [];
  const entries: ClientModelEntry[] = preset.map((name, i) => ({
    client_model: name,
    proxy_id: "",
    published: true,
    is_default: i === 0,
  }));

  try {
    saving.value = true;
    const saved = await api.upsertClientModelMap({ client: id, entries });
    maps.value = [...maps.value.filter((m) => m.client !== id), saved];
    showAddClient.value = false;
    newClientId.value = "";
    selectClient(id);
  } catch (err) {
    saveError.value = err instanceof Error ? err.message : String(err);
  } finally {
    saving.value = false;
  }
}

async function seedBuiltinModels() {
  const client = selectedClient.value;
  const preset = CLIENT_MODEL_PRESETS[client];
  if (!preset?.length) return;
  const map = ensureMapLocal(client);
  const existing = new Set(map.entries.map((e) => e.client_model));
  const next = [...map.entries];
  for (const name of preset) {
    if (existing.has(name)) continue;
    next.push({
      client_model: name,
      proxy_id: enabledProxies.value.some((p) => p.id === name) ? name : "",
      published: true,
      is_default: next.length === 0,
    });
  }
  await persistCurrentMap(next);
  if (!selectedModel.value && next.length) selectModel(next[0].client_model);
}

async function addModel() {
  const name = newModelName.value.trim();
  if (!name) {
    saveError.value = "请填写客户端可见名";
    return;
  }
  const map = ensureMapLocal(selectedClient.value);
  if (map.entries.some((e) => e.client_model === name)) {
    saveError.value = "该可见名已存在";
    return;
  }
  const next = [
    ...map.entries,
    {
      client_model: name,
      proxy_id: "",
      published: true,
      is_default: map.entries.length === 0,
    },
  ];
  newModelName.value = "";
  await persistCurrentMap(next);
  selectModel(name);
}

async function removeModel(name: string) {
  const map = ensureMapLocal(selectedClient.value);
  const next = map.entries.filter((e) => e.client_model !== name);
  if (selectedModel.value === name) selectedModel.value = "";
  await persistCurrentMap(next);
  if (next.length) selectModel(next[0].client_model);
}

async function removeClient(client: string) {
  if (BUILTIN_CLIENTS.some((b) => b.id === client)) {
    try {
      saving.value = true;
      const saved = await api.upsertClientModelMap({ client, entries: [] });
      const idx = maps.value.findIndex((m) => m.client === client);
      if (idx >= 0) maps.value[idx] = saved;
      else maps.value.push(saved);
      if (selectedClient.value === client) {
        selectedModel.value = "";
      }
    } catch (err) {
      saveError.value = err instanceof Error ? err.message : String(err);
    } finally {
      saving.value = false;
    }
    return;
  }
  try {
    await api.deleteClientModelMap(client);
    maps.value = maps.value.filter((m) => m.client !== client);
    if (selectedClient.value === client) {
      selectClient(clientList.value[0] ?? "codex");
    }
  } catch (err) {
    saveError.value = err instanceof Error ? err.message : String(err);
  }
}

async function saveBinding() {
  if (!selectedClient.value || !selectedModel.value) return;
  const map = ensureMapLocal(selectedClient.value);
  const next = map.entries.map((e) => {
    if (e.client_model !== selectedModel.value) {
      return binding.is_default ? { ...e, is_default: false } : e;
    }
    return {
      client_model: e.client_model,
      proxy_id: binding.proxy_id,
      published: binding.published,
      is_default: binding.is_default,
    };
  });
  await persistCurrentMap(next);
}

async function pickProxy(proxyId: string) {
  if (!selectedModel.value) return;
  binding.proxy_id = proxyId;
  await saveBinding();
}

async function clearProxy() {
  binding.proxy_id = "";
  await saveBinding();
}

watch(
  () => nav.currentView.value,
  (view) => {
    if (view === "model-proxies") void refresh();
  },
);

onMounted(refresh);
</script>

<template>
  <div class="page-header">
    <h2 class="page-title">模型代理</h2>
    <button class="btn" type="button" style="margin-left: auto" @click="nav.openModelProxyCreate()">
      管理路由
    </button>
  </div>

  <p class="hint-text">
    为客户端配置可见模型名，再绑定到真实路由（Provider + 上游型号）。Codex 默认只有 GPT 系名字；Claude Code 默认是 Claude 发现名。
  </p>

  <div v-if="loading" class="empty">加载中…</div>

  <div v-else class="tri-pane">
    <!-- 1. 客户端 -->
    <section class="pane">
      <div class="pane-head">
        <span>客户端</span>
        <button class="btn btn-sm" type="button" @click="showAddClient = !showAddClient">
          新增
        </button>
      </div>
      <div v-if="showAddClient" class="add-box">
        <input v-model="newClientId" placeholder="client-id，如 cursor" @keyup.enter="addClient" />
        <button class="btn btn-sm btn-primary" type="button" :disabled="saving" @click="addClient">
          添加
        </button>
      </div>
      <ul class="item-list">
        <li
          v-for="client in clientList"
          :key="client"
          class="item"
          :class="{ active: selectedClient === client }"
          @click="selectClient(client)"
        >
          <div>
            <div class="item-title">{{ clientLabel(client) }}</div>
            <code class="item-sub">{{ client }}</code>
          </div>
          <button
            class="btn btn-sm ghost"
            type="button"
            title="清空或删除"
            @click.stop="removeClient(client)"
          >
            ×
          </button>
        </li>
      </ul>
    </section>

    <!-- 2. 客户端可见名 -->
    <section class="pane">
      <div class="pane-head">
        <span>可见模型名</span>
        <button
          v-if="CLIENT_MODEL_PRESETS[selectedClient]"
          class="btn btn-sm"
          type="button"
          :disabled="saving"
          @click="seedBuiltinModels"
        >
          填入默认
        </button>
      </div>
      <div class="add-box">
        <input
          v-model="newModelName"
          :placeholder="selectedClient === 'claude-code' ? 'claude-sonnet' : 'gpt-5'"
          @keyup.enter="addModel"
        />
        <button class="btn btn-sm btn-primary" type="button" :disabled="saving" @click="addModel">
          添加
        </button>
      </div>
      <ul v-if="modelEntries.length" class="item-list">
        <li
          v-for="entry in modelEntries"
          :key="entry.client_model"
          class="item"
          :class="{ active: selectedModel === entry.client_model }"
          @click="selectModel(entry.client_model)"
        >
          <div class="item-main">
            <div class="item-title">
              <code>{{ entry.client_model }}</code>
              <span v-if="entry.is_default" class="tag">默认</span>
              <span v-if="!entry.published" class="tag muted">隐藏</span>
            </div>
            <div class="item-sub" :class="{ unbound: !entry.proxy_id }">
              {{ entry.proxy_id ? proxyLabel(entry.proxy_id) : "未绑定" }}
            </div>
          </div>
          <button
            class="btn btn-sm ghost"
            type="button"
            @click.stop="removeModel(entry.client_model)"
          >
            ×
          </button>
        </li>
      </ul>
      <div v-else class="pane-empty">该客户端还没有可见模型名</div>
    </section>

    <!-- 3. 绑定到模型（可筛选列表） -->
    <section class="pane pane-bind">
      <div class="pane-head">
        <span>绑定到模型</span>
        <button class="btn btn-sm" type="button" @click="nav.openModelProxyCreate()">
          新建路由
        </button>
      </div>

      <div v-if="!selectedModel" class="pane-empty">先在中间选择一个可见模型名</div>

      <template v-else>
        <div class="bind-toolbar">
          <input
            v-model="proxyFilter"
            class="filter-input"
            placeholder="筛选：ID / 显示名 / Provider / 上游型号"
          />
          <div class="flag-row">
            <label class="flag" :class="{ on: binding.published }">
              <input v-model="binding.published" type="checkbox" @change="saveBinding" />
              出现在 /models
            </label>
            <label class="flag" :class="{ on: binding.is_default }">
              <input v-model="binding.is_default" type="checkbox" @change="saveBinding" />
              设为默认
            </label>
            <button
              v-if="binding.proxy_id"
              class="btn btn-sm ghost-clear"
              type="button"
              :disabled="saving"
              @click="clearProxy"
            >
              取消绑定
            </button>
          </div>
        </div>

        <p v-if="!enabledProxies.length" class="pane-empty">
          还没有可用路由。Provider 发布模型后会自动生成；也可
          <button class="linkish" type="button" @click="nav.openModelProxyCreate()">手动新建</button>。
        </p>

        <ul v-else class="proxy-list">
          <li
            v-for="p in filteredProxies"
            :key="p.id"
            class="proxy-item"
            :class="{ active: binding.proxy_id === p.id }"
            @click="pickProxy(p.id)"
          >
            <div class="proxy-top">
              <span class="proxy-name">{{ p.display_name || p.id }}</span>
              <span v-if="binding.proxy_id === p.id" class="bound-mark">已选</span>
            </div>
            <code class="proxy-id">{{ p.id }}</code>
            <div class="proxy-route">{{ primaryRoute(p) }}</div>
            <button
              class="edit-link"
              type="button"
              title="编辑路由"
              @click.stop="nav.openModelProxyEdit(p.id)"
            >
              编辑
            </button>
          </li>
        </ul>

        <p v-if="enabledProxies.length && !filteredProxies.length" class="pane-empty">
          无匹配项，试试别的关键词
        </p>

        <div class="status-row">
          <span v-if="saveOk" class="ok-text">{{ saveOk }}</span>
          <span v-if="saveError" class="save-error">{{ saveError }}</span>
          <span v-else-if="saving" class="dim">保存中…</span>
        </div>
      </template>
    </section>
  </div>
</template>

<style scoped>
.hint-text {
  margin: 0 0 16px;
  color: var(--text-muted);
  font-size: 0.88rem;
  line-height: 1.5;
}

.tri-pane {
  display: grid;
  grid-template-columns: minmax(160px, 0.9fr) minmax(200px, 1.1fr) minmax(280px, 1.5fr);
  gap: 12px;
  min-height: 440px;
}

.pane {
  background: var(--bg-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
}

.pane-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 12px 14px;
  border-bottom: 1px solid var(--border-subtle);
  font-weight: 600;
  font-size: 0.92rem;
}

.add-box {
  display: flex;
  gap: 6px;
  padding: 10px 12px;
  border-bottom: 1px solid var(--border-subtle);
}

.add-box input {
  flex: 1;
  min-width: 0;
}

.item-list {
  list-style: none;
  margin: 0;
  padding: 6px;
  overflow: auto;
  flex: 1;
}

.item {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  padding: 10px;
  border-radius: var(--radius-sm);
  cursor: pointer;
}

.item:hover {
  background: var(--bg-hover);
}

.item.active {
  background: var(--accent-soft);
}

.item-main {
  min-width: 0;
  flex: 1;
}

.item-title {
  font-size: 0.9rem;
  font-weight: 560;
  display: flex;
  align-items: center;
  gap: 6px;
  flex-wrap: wrap;
}

.item-title code {
  font-family: var(--mono);
  font-size: 0.86rem;
}

.item-sub {
  font-size: 0.75rem;
  color: var(--text-dim);
  margin-top: 2px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.item-sub.unbound {
  color: var(--amber);
}

.tag {
  font-size: 0.7rem;
  font-weight: 600;
  color: var(--accent);
  background: var(--accent-soft);
  border-radius: 999px;
  padding: 1px 7px;
}

.tag.muted {
  color: var(--text-dim);
  background: var(--bg-hover);
}

.ghost {
  opacity: 0.45;
  padding: 2px 8px;
}

.ghost:hover {
  opacity: 1;
}

.pane-empty {
  padding: 24px 16px;
  color: var(--text-dim);
  font-size: 0.88rem;
  line-height: 1.5;
}

.bind-toolbar {
  display: grid;
  gap: 10px;
  padding: 12px;
  border-bottom: 1px solid var(--border-subtle);
}

.filter-input {
  width: 100%;
}

.flag-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
}

.flag {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  padding: 4px 10px;
  border-radius: 999px;
  border: 1px solid var(--border-subtle);
  background: var(--bg);
  font-size: 0.78rem;
  color: var(--text-muted);
  cursor: pointer;
  user-select: none;
}

.flag.on {
  color: var(--green);
  border-color: color-mix(in srgb, var(--green) 30%, var(--border));
  background: var(--green-soft);
}

.ghost-clear {
  margin-left: auto;
  color: var(--text-dim);
}

.proxy-list {
  list-style: none;
  margin: 0;
  padding: 8px;
  overflow: auto;
  flex: 1;
  display: grid;
  gap: 6px;
  align-content: start;
}

.proxy-item {
  position: relative;
  display: grid;
  gap: 3px;
  padding: 10px 12px;
  padding-right: 52px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: var(--bg);
  cursor: pointer;
  transition:
    border-color var(--transition),
    background var(--transition);
}

.proxy-item:hover {
  border-color: color-mix(in srgb, var(--accent) 35%, var(--border));
  background: var(--bg-hover);
}

.proxy-item.active {
  border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  background: var(--accent-soft);
}

.proxy-top {
  display: flex;
  align-items: center;
  gap: 8px;
}

.proxy-name {
  font-size: 0.9rem;
  font-weight: 600;
  color: var(--text);
}

.bound-mark {
  font-size: 0.7rem;
  font-weight: 650;
  color: var(--accent);
}

.proxy-id {
  font-family: var(--mono);
  font-size: 0.74rem;
  color: var(--text-dim);
}

.proxy-route {
  font-size: 0.78rem;
  color: var(--text-muted);
}

.edit-link {
  position: absolute;
  top: 10px;
  right: 10px;
  background: none;
  border: none;
  color: var(--text-dim);
  font-size: 0.75rem;
  cursor: pointer;
  padding: 2px 4px;
}

.edit-link:hover {
  color: var(--accent);
}

.status-row {
  display: flex;
  gap: 10px;
  padding: 8px 12px;
  border-top: 1px solid var(--border-subtle);
  min-height: 32px;
  align-items: center;
  font-size: 0.82rem;
}

.ok-text {
  color: var(--green);
}

.dim {
  color: var(--text-dim);
}

.linkish {
  background: none;
  border: none;
  color: var(--accent);
  cursor: pointer;
  padding: 0;
  font: inherit;
  text-decoration: underline;
}

@media (max-width: 960px) {
  .tri-pane {
    grid-template-columns: 1fr;
    min-height: 0;
  }

  .pane {
    max-height: 360px;
  }
}
</style>
