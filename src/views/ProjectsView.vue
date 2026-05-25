<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import { open } from "@tauri-apps/plugin-dialog";
import { NTabPane, NTabs } from "naive-ui";
import { api } from "../api";
import type {
  ProjectProfile,
  Provider,
  ResolvedRoute,
  UpsertProjectProfilePayload,
} from "../types";
import {
  defaultModelForClient,
  modelOptionsForProvider,
} from "../providerPresets";

type ProjectsTab = "config" | "preview";

const activeTab = ref<ProjectsTab>("config");
const profiles = ref<ProjectProfile[]>([]);
const providers = ref<Provider[]>([]);
const manualProfileId = ref<string | null>(null);
const ccIntegrationInstalled = ref(false);
const ccInstalling = ref(false);
const editing = ref(false);
const preview = ref<ResolvedRoute | null>(null);
const previewError = ref("");
const previewLoading = ref(false);
const saveError = ref("");
const statusHint = ref("");
const formRoutingId = ref("");

const previewForm = reactive({
  selectedProfileId: "",
  profile: "",
  workspace: "",
  client: "claude-code",
  model: "",
});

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

const enabledProviders = computed(() => providers.value.filter((p) => p.enabled));

function providerById(id: string) {
  return providers.value.find((p) => p.id === id);
}

function bindingModelOptions(providerId: string) {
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

function showStatus(message: string) {
  statusHint.value = message;
  window.setTimeout(() => {
    statusHint.value = "";
  }, 4000);
}

function onBindingProviderChange(client: (typeof clientKeys)[number]) {
  const provider = providerById(form.bindings[client].provider_id);
  form.bindings[client].model = defaultModelForClient(client, provider);
}

function ensureBindingModel(client: (typeof clientKeys)[number]) {
  const options = bindingModelOptions(form.bindings[client].provider_id);
  if (!options.length) {
    return;
  }
  if (!options.some((option) => option.value === form.bindings[client].model)) {
    form.bindings[client].model = options[0].value;
  }
}

function clearForm() {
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

function openCreateForm() {
  clearForm();
  editing.value = true;
  activeTab.value = "config";
}

function editProfile(profile: ProjectProfile) {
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
  editing.value = true;
  activeTab.value = "config";
}

async function refresh() {
  profiles.value = await api.listProjectProfiles();
  providers.value = await api.listProviders();
  manualProfileId.value = await api.getManualProfileId();
  ccIntegrationInstalled.value = await api.getClaudeCodeIntegrationInstalled();
}

async function installCcIntegration() {
  ccInstalling.value = true;
  try {
    const result = await api.installClaudeCodeIntegration();
    ccIntegrationInstalled.value = result.ok;
    showStatus(result.message);
  } catch (err) {
    showStatus(String(err));
  } finally {
    ccInstalling.value = false;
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
    if (!binding.model.trim()) {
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

  await api.upsertProjectProfile(payload);
  editing.value = false;
  clearForm();
  await refresh();
  showStatus("项目配置已保存");
}

async function removeProfile(id: string) {
  await api.deleteProjectProfile(id);
  await refresh();
}

async function toggleManual(id: string) {
  const next = manualProfileId.value === id ? null : id;
  await api.setManualProfile(next);
  manualProfileId.value = next;
}

function onPreviewProfileSelect(profileId: string) {
  previewForm.selectedProfileId = profileId;
  if (!profileId) {
    return;
  }
  const profile = profiles.value.find((item) => item.id === profileId);
  if (!profile) {
    return;
  }
  previewForm.profile = profile.id;
  previewForm.workspace = profile.project_dir ?? profile.match_rule.pattern ?? "";
}

async function runPreview() {
  previewLoading.value = true;
  previewError.value = "";
  try {
    preview.value = await api.resolveRoutePreview({
      profile: previewForm.profile.trim() || undefined,
      workspace: previewForm.workspace.trim() || undefined,
      client: previewForm.client || undefined,
      model: previewForm.model.trim() || undefined,
    });
  } catch (err) {
    preview.value = null;
    previewError.value = String(err);
  } finally {
    previewLoading.value = false;
  }
}

function providerName(id: string) {
  return providers.value.find((p) => p.id === id)?.name ?? id;
}

function bindingSummary(profile: ProjectProfile, client: (typeof clientKeys)[number]) {
  const binding = profile.bindings[client];
  if (!binding?.provider_id) {
    return "未配置";
  }
  return `${providerName(binding.provider_id)} / ${binding.model}`;
}

const manualProfileName = computed(() => {
  if (!manualProfileId.value) return null;
  return profiles.value.find((p) => p.id === manualProfileId.value)?.name ?? manualProfileId.value;
});

const previewProviderName = computed(() =>
  preview.value ? providerName(preview.value.provider_id) : "",
);

onMounted(refresh);

defineExpose({ refresh });
</script>

<template>
  <NTabs v-model:value="activeTab" type="line" animated class="projects-tabs">
    <NTabPane name="config" tab="项目配置">
      <div class="tab-body">
        <div class="panel cc-integration-panel" style="margin-bottom: 16px">
          <div class="panel-title">Claude Code 集成（仅需一次）</div>
          <p v-if="!ccIntegrationInstalled" class="hint-text">
            写入 <code>~/.claude/settings.json</code>：Gateway 地址、Session Hook 与 Bearer 认证。
            切换项目时 CC 自动上报当前目录，无需修改各项目 settings。
          </p>
          <p v-else class="hint-text">
            已写入 <code>~/.claude/settings.json</code>。切换项目时由 Session 自动上报目录。
          </p>
          <div class="cc-integration-actions">
            <span v-if="ccIntegrationInstalled" class="cc-installed-badge">已安装 ✓</span>
            <button
              v-if="!ccIntegrationInstalled"
              class="btn btn-primary"
              :disabled="ccInstalling"
              @click="installCcIntegration"
            >
              {{ ccInstalling ? "安装中…" : "安装 Claude Code 集成" }}
            </button>
            <button
              v-else
              class="btn btn-ghost"
              :disabled="ccInstalling"
              @click="installCcIntegration"
            >
              {{ ccInstalling ? "更新中…" : "重新安装" }}
            </button>
          </div>
        </div>

        <div v-if="!enabledProviders.length" class="panel" style="margin-bottom: 16px">
          <div class="panel-title">无法配置路由</div>
          <p class="hint-text">
            请先在 Providers 页添加并启用 Provider，再回到此处为每个项目指定 Provider 与模型。
          </p>
        </div>

        <div v-if="manualProfileName" class="panel" style="margin-bottom: 16px">
          <div class="panel-title">手动覆盖</div>
          <p class="hint-text">
            当前强制使用：<strong>{{ manualProfileName }}</strong>
            <button class="btn btn-ghost" style="margin-left: 8px" @click="toggleManual(manualProfileId!)">
              清除
            </button>
          </p>
        </div>

        <p v-if="statusHint" class="status-hint">{{ statusHint }}</p>

        <div class="btn-row" style="margin-bottom: 16px">
          <button class="btn btn-primary" :disabled="!enabledProviders.length" @click="openCreateForm">
            添加项目配置
          </button>
        </div>

        <div v-if="editing" class="panel" style="margin-bottom: 16px">
          <div class="panel-title">{{ form.id ? "编辑项目配置" : "新建项目配置" }}</div>
          <p class="hint-text">
            选择项目目录并绑定 Provider。Claude Code 在不同目录打开时，Session Hook 会自动上报目录并匹配路由。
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
                    <option v-for="p in enabledProviders" :key="p.id" :value="p.id">
                      {{ p.name }}
                    </option>
                  </select>
                </td>
                <td>
                  <select
                    v-if="bindingModelOptions(form.bindings[key].provider_id).length"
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
            <button class="btn btn-primary" @click="saveProfile">保存</button>
            <button class="btn btn-ghost" @click="editing = false">取消</button>
          </div>
        </div>

        <div class="panel">
          <div class="panel-title">已配置项目</div>
          <table v-if="profiles.length" class="profile-table">
            <thead>
              <tr>
                <th>项目</th>
                <th>目录</th>
                <th>路由 ID</th>
                <th>Claude Code</th>
                <th>状态</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              <tr v-for="profile in profiles" :key="profile.id">
                <td>{{ profile.name }}</td>
                <td class="mono-cell">{{ profile.project_dir ?? "—" }}</td>
                <td><code>{{ profile.id }}</code></td>
                <td>{{ bindingSummary(profile, "claude-code") }}</td>
                <td>
                  <span class="badge" :class="profile.enabled ? 'ok' : 'err'">
                    {{ profile.enabled ? "启用" : "禁用" }}
                  </span>
                </td>
                <td>
                  <div class="btn-row">
                    <button class="btn btn-ghost" @click="editProfile(profile)">编辑</button>
                    <button class="btn btn-ghost" @click="toggleManual(profile.id)">
                      {{ manualProfileId === profile.id ? "取消覆盖" : "强制使用" }}
                    </button>
                    <button class="btn btn-ghost" @click="removeProfile(profile.id)">删除</button>
                  </div>
                </td>
              </tr>
            </tbody>
          </table>
          <div v-else class="empty">暂无项目配置。未匹配时将使用全局默认 Provider。</div>
        </div>
      </div>
    </NTabPane>

    <NTabPane name="preview" tab="路由预览">
      <div class="tab-body">
        <div class="panel">
          <div class="panel-title">模拟路由结果</div>
          <p class="hint-text">
            填写 Profile ID 或项目路径即可预览；Claude Code 实际路由优先使用 Session 上报的目录。
          </p>
          <div class="form-grid">
            <label>
              从已配置项目选择
              <select v-model="previewForm.selectedProfileId" @change="onPreviewProfileSelect(previewForm.selectedProfileId)">
                <option value="">手动填写</option>
                <option v-for="profile in profiles" :key="profile.id" :value="profile.id">
                  {{ profile.name }} ({{ profile.id }})
                </option>
              </select>
            </label>
            <label>
              Profile ID
              <input v-model="previewForm.profile" placeholder="project-a" />
            </label>
            <label>
              客户端
              <select v-model="previewForm.client">
                <option value="claude-code">Claude Code</option>
                <option value="codex">Codex</option>
                <option value="default">其他</option>
              </select>
            </label>
            <label>
              项目路径（兜底，可选）
              <input v-model="previewForm.workspace" placeholder="/Users/you/project-a" />
            </label>
            <label>
              请求模型（可选）
              <input v-model="previewForm.model" placeholder="留空则使用绑定里的默认模型" />
            </label>
          </div>
          <div class="btn-row" style="margin-top: 12px">
            <button class="btn" :disabled="previewLoading" @click="runPreview">
              {{ previewLoading ? "预览中…" : "预览路由" }}
            </button>
          </div>
          <p v-if="previewError" class="save-error">{{ previewError }}</p>
          <div v-if="preview" class="preview-result">
            <div class="preview-row">
              <span class="preview-label">命中项目</span>
              <span>{{ preview.profile_name ?? "未匹配（使用全局默认 Provider）" }}</span>
            </div>
            <div class="preview-row">
              <span class="preview-label">Provider</span>
              <span>{{ previewProviderName }}</span>
            </div>
            <div class="preview-row">
              <span class="preview-label">模型</span>
              <span>{{ preview.model }}</span>
            </div>
            <div class="preview-row">
              <span class="preview-label">Client</span>
              <span>{{ preview.client ?? "—" }}</span>
            </div>
          </div>
        </div>
      </div>
    </NTabPane>
  </NTabs>
</template>

<style scoped>
.projects-tabs :deep(.n-tabs-nav) {
  margin-bottom: 16px;
}

.tab-body {
  min-height: 200px;
}

.hint-text,
.field-hint {
  margin: 0 0 12px;
  color: var(--text-muted);
  font-size: 0.88rem;
  line-height: 1.5;
}

.field-hint code,
.profile-table code {
  font-family: var(--mono);
  font-size: 0.84rem;
}

.status-hint {
  margin: 0 0 12px;
  color: var(--green);
  font-size: 0.88rem;
}

.cc-integration-actions {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}

.cc-installed-badge {
  display: inline-flex;
  align-items: center;
  padding: 6px 12px;
  border-radius: 999px;
  font-size: 0.88rem;
  font-weight: 600;
  color: var(--green);
  background: color-mix(in srgb, var(--green) 12%, transparent);
  border: 1px solid color-mix(in srgb, var(--green) 35%, transparent);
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

.binding-table,
.profile-table {
  width: 100%;
  margin-top: 8px;
}

.binding-table th,
.profile-table th {
  text-align: left;
  font-size: 12px;
  color: var(--text-dim);
  font-weight: 600;
  padding-bottom: 8px;
}

.binding-table td,
.profile-table td {
  vertical-align: top;
  padding: 10px 8px 10px 0;
}

.mono-cell {
  font-family: var(--mono);
  font-size: 12px;
  max-width: 280px;
  word-break: break-all;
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

.binding-select,
.binding-input {
  width: 100%;
  min-width: 160px;
}

.preview-result {
  margin-top: 14px;
  padding: 12px 14px;
  border-radius: 8px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-subtle);
  display: grid;
  gap: 8px;
}

.preview-row {
  display: grid;
  grid-template-columns: 88px 1fr;
  gap: 12px;
  font-size: 13px;
}

.preview-label {
  color: var(--text-dim);
}

.save-error {
  margin-top: 12px;
  color: var(--rose);
  font-size: 13px;
}
</style>
