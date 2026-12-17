<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, reactive, ref } from "vue";
import { NSelect } from "naive-ui";
import AppIcon from "../components/AppIcon.vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import { registerLeaveGuard } from "../composables/useLeaveGuard";
import type {
  ClientModelEntry,
  ClientModelMap,
  ModelDefinition,
  ModelProxy,
  Provider,
} from "../types";
const nav = useNavigation();
const maps = ref<ClientModelMap[]>([]),
  models = ref<ModelDefinition[]>([]),
  proxies = ref<ModelProxy[]>([]),
  providers = ref<Provider[]>([]);
const client = ref("codex"),
  selected = ref<string | null>(null),
  isNew = ref(false);
const loading = ref(false),
  saving = ref(false),
  error = ref(""),
  notice = ref("");
const addClientOpen = ref(false),
  newClient = ref("");
const draft = reactive({
  name: "",
  targets: [""],
  is_default: false,
});
const firstLabel = computed(() => draft.targets.length === 1 ? "目标模型" : "主模型");
function moveUp(index: number) {
  const [model] = draft.targets.splice(index, 1);
  draft.targets.splice(index - 1, 0, model);
}
const saved = ref("");
const dirty = computed(
  () => saved.value !== "" && JSON.stringify(draft) !== saved.value,
);
const clients = computed(() => [
  ...new Set(["codex", "claude-code", ...maps.value.map((m) => m.client)]),
]);
const entries = computed(
  () => maps.value.find((m) => m.client === client.value)?.entries ?? [],
);
const current = computed(() =>
  entries.value.find((e) => e.client_model === selected.value),
);
const label = (id: string) =>
  id === "codex" ? "Codex" : id === "claude-code" ? "Claude Code" : id;
const modelName = (id: string) =>
  models.value.find((m) => m.model_ref === id)?.name ?? id;
const options = computed(() =>
  models.value.map((m) => ({
    value: m.model_ref,
    label: `${m.name} · ${(m.upstreams ?? []).map((u) => providers.value.find((p) => p.id === u.provider_id)?.name ?? u.provider_id).join(" / ") || "未绑定渠道"}`,
  })),
);
function targets(e?: ClientModelEntry) {
  if (!e) return [];
  if (e.model_ref) return [e.model_ref];
  return [...(proxies.value.find((p) => p.id === e.proxy_id)?.targets ?? [])]
    .sort((a, b) => (a.priority ?? 0) - (b.priority ?? 0))
    .map((t) => t.model_ref);
}
const routeRows = computed(() => entries.value.map(entry => ({
  entry,
  models: targets(entry).map(modelName),
})));
function load(e?: ClientModelEntry) {
  selected.value = e?.client_model ?? null;
  isNew.value = !e;
  const values = targets(e);
  Object.assign(draft, {
    name: e?.client_model ?? "",
    targets: values.length ? values : [""],
    is_default: e?.is_default ?? false,
  });
  saved.value = JSON.stringify(draft);
  error.value = "";
  notice.value = "";
}
function canLeave() {
  return (
    !saving.value &&
    (!dirty.value || window.confirm("当前路由尚未保存，放弃修改？"))
  );
}
registerLeaveGuard(canLeave);
function beforeUnload(e: BeforeUnloadEvent) {
  if (dirty.value) {
    e.preventDefault();
    e.returnValue = "";
  }
}
onMounted(() => window.addEventListener("beforeunload", beforeUnload));
onBeforeUnmount(() => window.removeEventListener("beforeunload", beforeUnload));
function choose(e?: ClientModelEntry) {
  if (canLeave()) load(e);
}
function chooseClient(id: string) {
  if (!canLeave()) return;
  client.value = id;
  load(entries.value[0]);
}
async function refresh() {
  loading.value = true;
  error.value = "";
  try {
    [maps.value, models.value, proxies.value, providers.value] =
      await Promise.all([
        api.listClientModelMaps(),
        api.listModelDefinitions(),
        api.listModelProxies(),
        api.listProviders(),
      ]);
    load(
      entries.value.find((e) => e.client_model === selected.value) ??
        entries.value[0],
    );
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
}
async function save() {
  const name = draft.name.trim(),
    selectedTargets = draft.targets.filter(Boolean);
  if (!name || !draft.targets[0]) {
    error.value = `请填写可见名称并选择${firstLabel.value}。`;
    return;
  }
  if (new Set(selectedTargets).size !== selectedTargets.length) {
    error.value = "主模型和备用模型不能重复。";
    return;
  }
  if (
    entries.value.some(
      (e) => e.client_model === name && e.client_model !== selected.value,
    )
  ) {
    error.value = "该客户端已有同名路由。";
    return;
  }
  saving.value = true;
  error.value = "";
  try {
    const map = await api.saveClientRoute({
      client: client.value,
      original_name: selected.value,
      name,
      targets: selectedTargets,
      is_default: draft.is_default,
    });
    maps.value = maps.value.filter((m) => m.client !== map.client).concat(map);
    selected.value = name;
    isNew.value = false;
    draft.targets = selectedTargets;
    saved.value = JSON.stringify(draft);
    notice.value = "已保存";
    // Persist succeeded; failure to refresh the auxiliary group cache must not report a failed save.
    try {
      proxies.value = await api.listModelProxies();
    } catch {
      notice.value = "已保存，模型信息刷新失败";
    }
  } catch (e) {
    error.value = String(e);
  } finally {
    saving.value = false;
  }
}
async function remove() {
  if (
    !current.value ||
    !canLeave() ||
    !window.confirm(`删除路由 ${current.value.client_model}？`)
  )
    return;
  saving.value = true;
  try {
    const map = await api.upsertClientModelMap({
      client: client.value,
      entries: entries.value.filter((e) => e.client_model !== selected.value),
    });
    maps.value = maps.value.filter((m) => m.client !== map.client).concat(map);
    load(entries.value[0]);
  } catch (e) {
    error.value = String(e);
  } finally {
    saving.value = false;
  }
}
async function removeClient() {
  if (
    !canLeave() ||
    !window.confirm(`清除 ${label(client.value)} 的全部路由？`)
  )
    return;
  saving.value = true;
  error.value = "";
  try {
    await api.deleteClientModelMap(client.value);
    maps.value = maps.value.filter((m) => m.client !== client.value);
    client.value = "codex";
    load(entries.value[0]);
  } catch (e) {
    error.value = String(e);
  } finally {
    saving.value = false;
  }
}
function addClient() {
  if (!canLeave()) return;
  const id = newClient.value.trim().toLowerCase();
  if (!/^[a-z0-9_-]+$/.test(id) || clients.value.includes(id)) {
    error.value = "客户端 ID 无效或已存在";
    return;
  }
  maps.value.push({ client: id, entries: [] });
  client.value = id;
  load();
  addClientOpen.value = false;
  newClient.value = "";
}
onMounted(refresh);
</script>
<template>
  <div class="route-page workbench-page">
    <div v-if="loading" class="empty">加载中…</div>
    <div v-else class="route-workspace workbench-surface">
      <aside class="route-clients">
        <div class="workbench-heading">
          <h3>客户端</h3>
          <button
            class="btn btn-sm"
            @click="addClientOpen = !addClientOpen"
            :disabled="saving"
          >
            新增
          </button>
        </div>
        <form
          v-if="addClientOpen"
          class="client-add"
          @submit.prevent="addClient"
        >
          <input
            v-model="newClient"
            aria-label="客户端 ID"
            placeholder="客户端 ID"
          /><button class="btn btn-sm">添加</button>
        </form>
        <button
          v-for="id in clients"
          :key="id"
          class="client-choice" :title="id"
          :class="{ active: client === id }"
          :disabled="saving"
          @click="chooseClient(id)"
        >
          <AppIcon :name="id === 'codex' ? 'box' : 'terminal'" /><span
            >{{ label(id) }}</span
          >
        </button>
        <button
          v-if="!['codex', 'claude-code'].includes(client)"
          class="workbench-link"
          :disabled="saving || !maps.some((m) => m.client === client)"
          @click="removeClient"
        >
          删除客户端
        </button>
      </aside>
      <aside class="route-names">
        <div class="workbench-heading">
          <h3>
            可见模型 <span>{{ entries.length }}</span>
          </h3>
          <button
            class="btn btn-sm"
            aria-label="添加路由"
            :disabled="saving"
            @click="choose()"
          >
            <AppIcon name="plus" :size="15" />
          </button>
        </div>
        <button
          v-for="{ entry, models: names } in routeRows"
          :key="entry.client_model"
          class="route-name"
          :class="{ active: !isNew && selected === entry.client_model }"
          :disabled="saving"
          @click="choose(entry)"
        >
          <span>
            <strong>{{ entry.client_model }}</strong>
            <span v-if="names.length > 1" class="badge">{{ names.length - 1 }} 个备用</span>
          </span>
          <small :title="names.join(' → ')">{{ names[0] || "未绑定模型" }}</small>
        </button>
        <p v-if="!entries.length" class="empty">还没有模型路由</p>
      </aside>
      <form class="route-editor" @submit.prevent="save">
        <div class="workbench-heading">
          <h2>{{ isNew ? "添加路由" : selected }}</h2>
          <span
            class="badge"
            :class="dirty ? 'warn' : current ? 'ok' : ''"
            >{{ dirty ? "未保存" : current ? "已保存" : "新建路由" }}</span
          >
        </div>
        <p class="workbench-muted">
          {{ label(client) }} · {{ draft.targets.length > 1 ? "按顺序选择可用模型" : "直接绑定目标模型" }}
        </p>
        <fieldset :disabled="saving" class="route-fields">
          <label
            >客户端可见名称<input
              v-model="draft.name"
              aria-label="客户端可见名称"
              placeholder="例如 fast"
          /></label>
          <div
            v-for="(_, index) in draft.targets"
            :key="index"
            class="route-target"
          >
            <label>
              <span>{{ index === 0 ? firstLabel : `备用模型 ${index}` }}</span>
              <NSelect
                :value="draft.targets[index] || null"
                :aria-label="index === 0 ? firstLabel : `备用模型 ${index}`"
                :options="options"
                filterable
                :disabled="saving"
                :placeholder="index === 0 ? `选择${firstLabel}` : '选择备用模型'"
                @update:value="draft.targets[index] = $event ?? ''"
              />
            </label>
            <template v-if="index > 0">
              <button
                type="button"
                class="btn btn-sm"
                :disabled="!draft.targets[index]"
                :aria-label="`上移备用模型 ${index}`"
                :title="index === 1 ? '设为主模型' : '上移一位'"
                @click="moveUp(index)"
              >上移</button>
              <button
                type="button"
                class="btn btn-sm"
                :aria-label="`移除备用模型 ${index}`"
                @click="draft.targets.splice(index, 1)"
              >移除</button>
            </template>
          </div>
          <button
            type="button"
            class="workbench-link"
            :disabled="draft.targets.slice(1).includes('')"
            @click="draft.targets.push('')"
          >
            ＋ 添加备用模型
          </button>
          <label class="checkbox-row"
            ><input
              v-model="draft.is_default"
              type="checkbox"
            />请求未指定模型时使用</label
          >
        </fieldset>
        <p v-if="error" class="form-error" role="alert">{{ error }}</p>
        <p v-if="notice" role="status" class="workbench-muted">{{ notice }}</p>
        <div class="route-actions">
          <button
            class="btn btn-primary"
            :disabled="saving || (!dirty && !isNew)"
          >
            {{ saving ? "保存中…" : "保存路由" }}</button
          ><button
            type="button"
            class="btn"
            :disabled="saving || !dirty"
            @click="
              Object.assign(draft, JSON.parse(saved));
              error = '';
            "
          >
            撤销修改</button
          ><button
            v-if="current"
            type="button"
            class="workbench-link danger"
            :disabled="saving"
            @click="remove"
          >
            删除路由
          </button>
        </div>
      </form>
    </div>
  </div>
</template>
<style scoped>
 .route-workspace .workbench-heading { margin-bottom: 8px; }
.route-clients > .workbench-link:last-child { color: var(--rose); display: flex; }
.client-choice:hover:not(.active), .route-name:hover:not(.active) { background: var(--bg-hover); }
.client-choice.active, .route-name.active strong { color: var(--accent); }
.route-editor .badge { flex-shrink: 0; }
.route-fields input { min-width: 0; }

.route-editor > * { max-width: 780px; }
.route-workspace {
  display: grid;
  grid-template-columns: 176px minmax(200px, 23%) minmax(0, 1fr);
  flex: 1;
  min-height: 440px;
  overflow: auto;
}
.route-clients,
.route-names {
  padding: 16px 12px;
  overflow-y: auto;
  border-right: 1px solid var(--border);
  min-width: 0;
}
.route-clients {
  background: var(--bg-elevated);
}
.route-editor {
  padding: 20px;
  overflow-y: auto;
  min-width: 0;
}
.route-editor h2 {
  overflow-wrap: anywhere;
}
.route-editor > .workbench-muted {
  margin: 8px 0 22px;
}
.route-fields {
  display: grid;
  gap: 16px;
  border: 0;
  min-width: 0;
}
.route-fields label {
  min-width: 0;
}
.route-target {
  display: flex;
  align-items: flex-end;
  gap: 8px;
}
.route-target label {
  flex: 1;
}
.route-target button { flex: none; margin-bottom: 2px; }
.route-fields > .workbench-link { justify-self: start; }
@media (max-width: 500px) {
  .route-target { flex-wrap: wrap; }
  .route-target label { flex-basis: 100%; }
}
.route-actions {
  display: flex;
  align-items: center;
  flex-wrap: wrap;
  gap: 12px;
  margin-top: 24px;
  padding-top: 18px;
  border-top: 1px solid var(--border);
}
.route-actions .danger {
  margin-left: auto;
  color: var(--rose);
}
.client-choice,
.route-name {
  width: 100%;
  text-align: left;
  border: 0;
  border-radius: 6px;
  background: transparent;
  color: var(--text);
  padding: 12px 10px;
  margin-top: 4px;
  overflow-wrap: anywhere;
}
.client-choice {
  display: flex;
  gap: 10px;
  align-items: center;
}
.route-name small {
  display: block;
  margin-top: 5px;
  font-size: 12px;
  color: var(--text-muted);
}
.client-choice.active,
.route-name.active {
  background: var(--accent-soft);
}
.route-name > span {
  display: flex;
  align-items: start;
  justify-content: space-between;
  gap: 8px;
}
.route-name .badge {
  flex-shrink: 0;
  font-style: normal;
}
.route-name strong {
  font-size: 13px;
}
.client-add {
  display: flex;
  gap: 4px;
}
.client-add input {
  width: 100%;
  min-width: 0;
}
.route-clients > .workbench-link {
  margin: 16px 10px;
}
.form-error {
  color: var(--rose);
  margin-top: 16px;
}
@media (max-width: 1100px) {
  .route-workspace {
    grid-template-columns: 140px 190px minmax(0, 1fr);
  }
  .route-editor { padding: 16px; }
  .client-choice { gap: 6px; padding: 10px 6px; font-size: 13px; }
  .client-choice svg { flex-shrink: 0; }
}
@media (max-width: 800px) {
  .route-page { flex: none; }
  .route-workspace {
    display: flex;
    flex-direction: column;
    flex: none;
    overflow: visible;
  }
  .route-clients,
  .route-names {
    border-right: 0;
    border-bottom: 1px solid var(--border);
  }
  .route-clients {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px;
  }
  .route-clients .workbench-heading { width: 100%; }
  .route-clients > .workbench-link { margin: 6px 8px; }
  .client-choice {
    flex: 1 1 116px;
    padding: 8px;
    width: auto;
  }
  .route-names {
    max-height: 218px;
    overflow: auto;
  }
  .route-editor {
    padding: 16px;
  }
}
</style>
