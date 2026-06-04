<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import {
  defaultModelForClient,
  GLOBAL_DEFAULT_BINDING_PROVIDER_ID,
  isGlobalDefaultBindingProvider,
  modelOptionsForProvider,
} from "../providerPresets";
import type {
  ProjectProfile,
  Provider,
  UpsertProjectProfilePayload,
} from "../types";

const nav = useNavigation();
const loading = ref(false);
const saving = ref(false);
const saveError = ref("");
const formRoutingId = ref("");
const providers = ref<Provider[]>([]);
const profiles = ref<ProjectProfile[]>([]);

const form = reactive<UpsertProjectProfilePayload>({
  name: "",
  project_dir: "",
  match_rule: { rule_type: "path_prefix", pattern: "" },
  bindings: {
    default: { provider_id: "", model: "gpt-4o" },
    codex: { provider_id: "", model: "gpt-4o" },
    "claude-code": { provider_id: "", model: "default" },
  },
  enabled: true,
});

const clientKeys = ["claude-code", "codex", "default"] as const;

const clientLabels: Record<(typeof clientKeys)[number], string> = {
  "claude-code": "Claude Code",
  codex: "Codex",
  default: "其他客户端",
};

const isEditing = computed(() => Boolean(nav.projectEditId.value));
const pageTitle = computed(() => (isEditing.value ? "编辑项目配置" : "新建项目配置"));

const enabledProviders = computed(() => providers.value.filter((p) => p.enabled));

function providerById(id: string) {
  return providers.value.find((p) => p.id === id);
}

function bindingModelOptions(providerId: string) {
  if (isGlobalDefaultBindingProvider(providerId)) {
    return [];
  }
  return modelOptionsForProvider(providerById(providerId));
}

function slugifyProfileId(name: string) {
  return name
    .trim()
    .toLowerCase()
    .replace(/\s+/g, "-")
    .replace(/[^a-z0-9_-]/g, "")
    .slice(0, 48);
}

function profileIdPattern(id: string) {
  return /^[a-zA-Z0-9_-]+$/.test(id);
}

function onBindingProviderChange(client: (typeof clientKeys)[number]) {
  const providerId = form.bindings[client].provider_id;
  if (isGlobalDefaultBindingProvider(providerId)) {
    form.bindings[client].model = "";
    return;
  }
  const provider = providerById(providerId);
  form.bindings[client].model = defaultModelForClient(client, provider);
}

function ensureBindingModel(client: (typeof clientKeys)[number]) {
  if (isGlobalDefaultBindingProvider(form.bindings[client].provider_id)) {
    return;
  }
  const options = bindingModelOptions(form.bindings[client].provider_id);
  if (!options.length) {
    return;
  }
  if (!options.some((option) => option.value === form.bindings[client].model)) {
    form.bindings[client].model = options[0].value;
  }
}

function resetCreateForm() {
  const first = enabledProviders.value[0];
  form.id = undefined;
  formRoutingId.value = "";
  form.name = "";
  form.project_dir = "";
  form.match_rule = { rule_type: "path_prefix", pattern: "" };
  form.bindings = {
    default: {
      provider_id: first?.id ?? "",
      model: defaultModelForClient("default", first),
    },
    codex: {
      provider_id: first?.id ?? "",
      model: defaultModelForClient("codex", first),
    },
    "claude-code": {
      provider_id: first?.id ?? "",
      model: defaultModelForClient("claude-code", first),
    },
  };
  form.enabled = true;
  saveError.value = "";
}

function applyProfile(profile: ProjectProfile) {
  form.id = profile.id;
  formRoutingId.value = profile.id;
  form.name = profile.name;
  form.project_dir = profile.project_dir ?? "";
  form.match_rule = { ...profile.match_rule };
  form.bindings = {
    default: profile.bindings.default ?? {
      provider_id: enabledProviders.value[0]?.id ?? "",
      model: "gpt-4o",
    },
    codex: profile.bindings.codex ?? {
      provider_id: enabledProviders.value[0]?.id ?? "",
      model: "gpt-4o",
    },
    "claude-code": profile.bindings["claude-code"] ?? {
      provider_id: enabledProviders.value[0]?.id ?? "",
      model: "default",
    },
  };
  form.enabled = profile.enabled;
  for (const key of clientKeys) {
    ensureBindingModel(key);
  }
  saveError.value = "";
}

async function loadForm() {
  loading.value = true;
  saveError.value = "";

  try {
    const [providerList, profileList] = await Promise.all([
      api.listProviders(),
      api.listProjectProfiles(),
    ]);
    providers.value = providerList;
    profiles.value = profileList;

    const editId = nav.projectEditId.value;
    if (!editId) {
      resetCreateForm();
      return;
    }

    const profile = profileList.find((entry) => entry.id === editId);
    if (!profile) {
      saveError.value = "项目配置不存在或已被删除";
      return;
    }
    applyProfile(profile);
  } finally {
    loading.value = false;
  }
}

async function pickProjectDirectory() {
  const selected = await open({
    directory: true,
    multiple: false,
    title: "选择 Claude Code 项目目录",
  });
  if (typeof selected === "string") {
    form.project_dir = selected;
  }
}

function validateForm() {
  if (!form.name.trim()) {
    return "请填写项目名称";
  }
  if (!form.project_dir?.trim()) {
    return "请选择项目目录，用于 Session 自动匹配路由";
  }
  if (!enabledProviders.value.length) {
    return "请先在 Providers 页添加并启用至少一个 Provider";
  }

  const routingId =
    form.id ?? (formRoutingId.value.trim() || slugifyProfileId(form.name));
  if (!routingId) {
    return "请填写路由 ID";
  }
  if (!profileIdPattern(routingId)) {
    return "路由 ID 仅支持字母、数字、下划线和连字符";
  }
  if (!form.id && profiles.value.some((profile) => profile.id === routingId)) {
    return "路由 ID 已存在";
  }

  for (const key of clientKeys) {
    const binding = form.bindings[key];
    if (!binding.provider_id) {
      return `请为 ${clientLabels[key]} 选择 Provider`;
    }
    if (
      !isGlobalDefaultBindingProvider(binding.provider_id) &&
      !binding.model.trim()
    ) {
      return `请为 ${clientLabels[key]} 选择或填写模型`;
    }
  }
  return "";
}

async function saveProfile() {
  const error = validateForm();
  if (error) {
    saveError.value = error;
    return;
  }
  saveError.value = "";

  const payload: UpsertProjectProfilePayload = {
    ...form,
    id: form.id ?? (formRoutingId.value.trim() || slugifyProfileId(form.name)),
    project_dir: form.project_dir?.trim() || null,
  };

  try {
    saving.value = true;
    await api.upsertProjectProfile(payload);
    nav.closeProjectEdit();
  } catch (err) {
    saveError.value = err instanceof Error ? err.message : String(err);
  } finally {
    saving.value = false;
  }
}

watch(
  () => nav.projectEditId.value,
  () => {
    void loadForm();
  },
);

onMounted(() => {
  void loadForm();
});
</script>

<template>
  <div class="page-header">
    <button class="btn btn-sm" type="button" @click="nav.closeProjectEdit()">← 返回列表</button>
    <h2 class="page-title">{{ pageTitle }}</h2>
  </div>

  <div v-if="!enabledProviders.length" class="panel" style="margin-bottom: 16px">
    <div class="panel-title">无法配置路由</div>
    <p class="hint-text">
      请先在 Providers 页添加并启用 Provider，再回到此处为每个项目指定 Provider 与模型。
    </p>
  </div>

  <div v-else-if="loading" class="empty">加载中…</div>

  <div v-else class="panel">
    <p class="hint-text">
      选择项目目录并绑定 Provider。请先在控制台安装 Claude Code 集成；在不同目录打开 CC 时，Session Hook 会自动上报目录并匹配路由。
    </p>

    <div class="section-label">1. 项目目录</div>
    <div class="dir-row">
      <input
        v-model="form.project_dir"
        class="dir-input"
        placeholder="/Users/you/project-a"
      />
      <button class="btn" type="button" @click="pickProjectDirectory">选择目录…</button>
    </div>

    <div class="section-label">2. 基本信息</div>
    <div class="form-grid">
      <label>
        名称
        <input v-model="form.name" placeholder="例如：项目 A" />
      </label>
      <label>
        路由 ID（可选，手动覆盖用）
        <input
          v-model="formRoutingId"
          :readonly="Boolean(form.id)"
          placeholder="例如：project-a"
        />
      </label>
    </div>
    <p v-if="form.id" class="field-hint">
      路由 ID：<code>{{ form.id }}</code>，保存后不可修改。
    </p>
    <p v-else class="field-hint">留空则根据名称自动生成。</p>

    <div class="section-label">3. Provider / 模型绑定</div>
    <table class="binding-table">
      <thead>
        <tr>
          <th>客户端</th>
          <th>Provider</th>
          <th>模型</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="key in clientKeys" :key="key">
          <td>
            <div class="client-name">{{ clientLabels[key] }}</div>
            <div class="client-key">{{ key }}</div>
          </td>
          <td>
            <select
              v-model="form.bindings[key].provider_id"
              class="binding-select"
              @change="onBindingProviderChange(key)"
            >
              <option disabled value="">选择 Provider</option>
              <option :value="GLOBAL_DEFAULT_BINDING_PROVIDER_ID">
                全局默认（跟随切换）
              </option>
              <option v-for="p in enabledProviders" :key="p.id" :value="p.id">
                {{ p.name }}
              </option>
            </select>
          </td>
          <td>
            <span
              v-if="isGlobalDefaultBindingProvider(form.bindings[key].provider_id)"
              class="binding-follow-hint"
            >
              跟随全局默认模型
            </span>
            <select
              v-else-if="bindingModelOptions(form.bindings[key].provider_id).length"
              v-model="form.bindings[key].model"
              class="binding-select"
            >
              <option
                v-for="option in bindingModelOptions(form.bindings[key].provider_id)"
                :key="option.value"
                :value="option.value"
              >
                {{ option.label }}
              </option>
            </select>
            <input
              v-else
              v-model="form.bindings[key].model"
              class="binding-input"
              placeholder="模型 ID 或别名"
            />
          </td>
        </tr>
      </tbody>
    </table>

    <label class="checkbox-row" style="margin-top: 12px">
      <input v-model="form.enabled" type="checkbox" />
      启用
    </label>

    <p v-if="saveError" class="save-error">{{ saveError }}</p>

    <div class="btn-row" style="margin-top: 16px">
      <button class="btn btn-primary" :disabled="saving" @click="saveProfile">
        {{ saving ? "保存中…" : "保存" }}
      </button>
      <button class="btn" type="button" @click="nav.closeProjectEdit()">取消</button>
    </div>
  </div>
</template>

<style scoped>
.hint-text,
.field-hint {
  margin: 0 0 12px;
  color: var(--text-muted);
  font-size: 0.88rem;
  line-height: 1.5;
}

.field-hint code {
  font-family: var(--mono);
  font-size: 0.84rem;
}

.section-label {
  margin: 16px 0 10px;
  font-size: 0.92rem;
  font-weight: 600;
  color: var(--text);
}

.dir-row {
  display: flex;
  gap: 10px;
  align-items: center;
}

.dir-input {
  flex: 1;
}

.binding-table {
  width: 100%;
  margin-top: 8px;
}

.binding-table th {
  text-align: left;
  font-size: 12px;
  color: var(--text-dim);
  font-weight: 600;
  padding-bottom: 8px;
}

.binding-table td {
  vertical-align: top;
  padding: 10px 8px 10px 0;
}

.client-name {
  font-weight: 600;
  font-size: 13px;
}

.client-key {
  font-size: 11px;
  color: var(--text-dim);
  font-family: var(--mono);
  margin-top: 2px;
}

.binding-follow-hint {
  font-size: 13px;
  color: var(--text-muted);
}

.binding-select,
.binding-input {
  width: 100%;
  min-width: 160px;
}

.save-error {
  margin-top: 12px;
  color: var(--rose);
  font-size: 13px;
}
</style>
