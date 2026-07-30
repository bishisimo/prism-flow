<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import type { ClientModelEntry, ClientModelMap, ModelProxy } from "../types";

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

const currentMap = computed(() =>
  maps.value.find((m) => m.client === selectedClient.value),
);

const modelEntries = computed(() => currentMap.value?.entries ?? []);

const selectedEntry = computed(() =>
  modelEntries.value.find((e) => e.client_model === selectedModel.value),
);

const enabledProxies = computed(() => proxies.value.filter((p) => p.enabled));

const proxyLabel = (id: string) => {
  const p = proxies.value.find((x) => x.id === id);
  return p ? `${p.display_name || p.id}` : id || "未绑定";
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
    const [proxyList, mapList] = await Promise.all([
      api.listModelProxies(),
      api.listClientModelMaps(),
    ]);
    proxies.value = proxyList;
    maps.value = mapList;

    // 确保内置客户端存在于本地列表（未落盘也先展示）
    for (const b of BUILTIN_CLIENTS) {
      ensureMapLocal(b.id);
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
      proxy_id: "",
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
    saveError.value = "请填写请求模型名";
    return;
  }
  const map = ensureMapLocal(selectedClient.value);
  if (map.entries.some((e) => e.client_model === name)) {
    saveError.value = "该请求模型已存在";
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
  if (!binding.proxy_id) {
    saveError.value = "请选择绑定的模型代理";
    return;
  }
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
    <button class="btn btn-primary" type="button" @click="nav.openModelProxyCreate()">
      管理上游代理
    </button>
  </div>

  <p class="hint-text">
    按客户端配置可选请求模型，再绑定到上游代理。默认提供 Codex / Claude Code，也可自定义客户端。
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

    <!-- 2. 请求模型 -->
    <section class="pane">
      <div class="pane-head">
        <span>请求模型</span>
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
          <div>
            <div class="item-title">
              {{ entry.client_model }}
              <span v-if="entry.is_default" class="tag">默认</span>
            </div>
            <div class="item-sub">{{ proxyLabel(entry.proxy_id) }}</div>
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
      <div v-else class="pane-empty">该客户端还没有请求模型</div>
    </section>

    <!-- 3. 绑定配置 -->
    <section class="pane pane-bind">
      <div class="pane-head">
        <span>绑定配置</span>
      </div>
      <div v-if="!selectedModel" class="pane-empty">选择左侧请求模型以配置绑定</div>
      <div v-else class="bind-form">
        <div class="bind-meta">
          <div><span class="dim">客户端</span> {{ clientLabel(selectedClient) }}</div>
          <div><span class="dim">请求模型</span> <code>{{ selectedModel }}</code></div>
        </div>
        <label>
          绑定模型代理
          <select v-model="binding.proxy_id">
            <option value="">未绑定</option>
            <option v-for="p in enabledProxies" :key="p.id" :value="p.id">
              {{ p.display_name || p.id }} ({{ p.id }})
            </option>
          </select>
        </label>
        <p v-if="!enabledProxies.length" class="hint-text">
          还没有上游代理，请先
          <button class="linkish" type="button" @click="nav.openModelProxyCreate()">创建代理</button>
        </p>
        <label class="checkbox-row">
          <input v-model="binding.published" type="checkbox" />
          发布到该客户端的 /models 列表
        </label>
        <label class="checkbox-row">
          <input v-model="binding.is_default" type="checkbox" />
          设为该客户端默认模型
        </label>
        <div class="btn-row">
          <button class="btn btn-primary" type="button" :disabled="saving" @click="saveBinding">
            {{ saving ? "保存中…" : "保存绑定" }}
          </button>
        </div>
        <p v-if="saveOk" class="ok-text">{{ saveOk }}</p>
        <p v-if="saveError" class="save-error">{{ saveError }}</p>
        <p v-if="selectedEntry && !selectedEntry.proxy_id" class="hint-text">
          尚未绑定上游代理，discovery 中不会生效。
        </p>
      </div>
    </section>
  </div>

  <div v-if="proxies.length" class="panel proxy-strip">
    <div class="panel-title">上游代理（绑定目标）</div>
    <div class="proxy-chips">
      <button
        v-for="p in proxies"
        :key="p.id"
        class="chip"
        type="button"
        @click="nav.openModelProxyEdit(p.id)"
      >
        {{ p.display_name || p.id }}
        <span class="chip-id">{{ p.id }}</span>
      </button>
      <button class="chip add" type="button" @click="nav.openModelProxyCreate()">+ 新建</button>
    </div>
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
  grid-template-columns: minmax(180px, 1fr) minmax(220px, 1.2fr) minmax(260px, 1.3fr);
  gap: 12px;
  min-height: 420px;
  margin-bottom: 16px;
}

.pane {
  background: var(--bg-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  display: flex;
  flex-direction: column;
  min-height: 0;
}

.pane-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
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
  padding: 10px 10px;
  border-radius: var(--radius-sm);
  cursor: pointer;
}

.item:hover {
  background: var(--bg-hover);
}

.item.active {
  background: var(--accent-soft);
}

.item-title {
  font-size: 0.9rem;
  font-weight: 560;
}

.item-sub {
  font-size: 0.75rem;
  color: var(--text-dim);
  font-family: var(--mono);
}

.tag {
  margin-left: 6px;
  font-size: 0.72rem;
  color: var(--accent);
  font-weight: 500;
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
}

.bind-form {
  padding: 14px;
  display: flex;
  flex-direction: column;
  gap: 12px;
}

.bind-meta {
  display: flex;
  flex-direction: column;
  gap: 6px;
  font-size: 0.88rem;
  margin-bottom: 4px;
}

.dim {
  color: var(--text-dim);
  margin-right: 8px;
}

.checkbox-row {
  display: flex;
  align-items: center;
  gap: 8px;
  font-size: 0.88rem;
}

.ok-text {
  margin: 0;
  color: var(--green);
  font-size: 0.85rem;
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

.proxy-strip {
  margin-top: 4px;
}

.proxy-chips {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
}

.chip {
  display: inline-flex;
  align-items: center;
  gap: 8px;
  padding: 8px 12px;
  border-radius: 999px;
  border: 1px solid var(--border);
  background: var(--bg-elevated);
  color: var(--text);
  cursor: pointer;
  font-size: 0.85rem;
}

.chip:hover {
  border-color: var(--accent);
}

.chip.add {
  color: var(--accent);
}

.chip-id {
  font-family: var(--mono);
  font-size: 0.72rem;
  color: var(--text-dim);
}

@media (max-width: 960px) {
  .tri-pane {
    grid-template-columns: 1fr;
    min-height: 0;
  }
}
</style>
