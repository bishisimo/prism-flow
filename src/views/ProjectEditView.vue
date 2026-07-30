<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import {
  defaultModelForClient,
  GLOBAL_DEFAULT_BINDING_PROVIDER_ID,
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
  policy: {
    default_model: "gpt-4o",
    allowlist: [],
    pin_provider: null,
  },
  enabled: true,
});

const allowlistText = ref("");
const showAdvancedPin = ref(false);

const clientKeys = ["claude-code", "codex", "default"] as const;

const clientLabels: Record<(typeof clientKeys)[number], string> = {
  "claude-code": "Claude Code",
  codex: "Codex",
  default: "其他客户端",
};

const isEditing = computed(() => Boolean(nav.projectEditId.value));
const pageTitle = computed(() => (isEditing.value ? "编辑项目配置" : "新建项目配置"));

const enabledProviders = computed(() => providers.value.filter((p) => p.enabled));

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
  form.policy = {
    default_model: defaultModelForClient("default", first),
    allowlist: [],
    pin_provider: null,
  };
  allowlistText.value = "";
  showAdvancedPin.value = false;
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
  form.policy = {
    default_model:
      profile.policy?.default_model ??
      profile.bindings.codex?.model ??
      profile.bindings.default?.model ??
      "gpt-4o",
    allowlist: [...(profile.policy?.allowlist ?? [])],
    pin_provider: profile.policy?.pin_provider ?? null,
  };
  allowlistText.value = (form.policy.allowlist ?? []).join("\n");
  showAdvancedPin.value = Boolean(form.policy.pin_provider);
  form.enabled = profile.enabled;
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

  if (!form.policy?.default_model?.trim()) {
    return "请填写默认公开模型";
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

  const allowlist = allowlistText.value
    .split(/[\n,]/)
    .map((s) => s.trim())
    .filter(Boolean);

  const defaultModel = form.policy?.default_model?.trim() || "gpt-4o";
  // 同步旧 bindings，保持兼容
  for (const key of clientKeys) {
    form.bindings[key] = {
      provider_id:
        form.policy?.pin_provider?.trim() ||
        GLOBAL_DEFAULT_BINDING_PROVIDER_ID,
      model: defaultModel,
    };
  }

  const payload: UpsertProjectProfilePayload = {
    ...form,
    id: form.id ?? (formRoutingId.value.trim() || slugifyProfileId(form.name)),
    project_dir: form.project_dir?.trim() || null,
    policy: {
      default_model: defaultModel,
      allowlist,
      pin_provider: showAdvancedPin.value
        ? form.policy?.pin_provider?.trim() || null
        : null,
    },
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

    <div class="section-label">3. 模型策略（Model-first）</div>
    <p class="hint-text">
      按项目设置默认公开模型与允许列表；上游渠道由全局 ModelRoute 自动选择。需要钉死某渠道时再展开高级选项。
    </p>
    <div class="form-grid">
      <label>
        默认公开模型
        <input
          v-model="form.policy!.default_model"
          placeholder="例如：gpt-4o / claude-sonnet / deepseek-chat"
        />
      </label>
      <label>
        允许列表（可选，每行一个，支持前缀*）
        <textarea
          v-model="allowlistText"
          rows="3"
          placeholder="留空=全部开放&#10;claude-*&#10;gpt-4o"
        />
      </label>
    </div>
    <label class="checkbox-row" style="margin: 12px 0">
      <input v-model="showAdvancedPin" type="checkbox" />
      高级：钉死到指定 Provider
    </label>
    <label v-if="showAdvancedPin">
      pin_provider
      <select v-model="form.policy!.pin_provider">
        <option :value="null">不钉死</option>
        <option v-for="p in enabledProviders" :key="p.id" :value="p.id">
          {{ p.name }}
        </option>
      </select>
    </label>

    <details class="legacy-bindings">
      <summary>兼容：按客户端查看旧 Binding（保存时由策略同步）</summary>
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
            <code>{{ form.bindings[key].provider_id || "—" }}</code>
          </td>
          <td>
            <code>{{ form.bindings[key].model || "—" }}</code>
          </td>
        </tr>
      </tbody>
    </table>
    </details>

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
