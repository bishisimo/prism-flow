<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { NTabPane, NTabs } from "naive-ui";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import { isGlobalDefaultBindingProvider } from "../providerPresets";
import type {
  ProjectProfile,
  Provider,
  ResolvedRoute,
} from "../types";

type ProjectsTab = "config" | "preview";

const nav = useNavigation();
const activeTab = ref<ProjectsTab>("config");
const profiles = ref<ProjectProfile[]>([]);
const providers = ref<Provider[]>([]);
const manualProfileId = ref<string | null>(null);
const preview = ref<ResolvedRoute | null>(null);
const previewError = ref("");
const previewLoading = ref(false);

const previewForm = reactive({
  selectedProfileId: "",
  profile: "",
  workspace: "",
  client: "claude-code",
  model: "",
});

const clientKeys = ["claude-code", "codex", "default"] as const;

const enabledProviders = computed(() => providers.value.filter((p) => p.enabled));

async function refresh() {
  profiles.value = await api.listProjectProfiles();
  providers.value = await api.listProviders();
  manualProfileId.value = await api.getManualProfileId();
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
  if (isGlobalDefaultBindingProvider(binding.provider_id)) {
    const model = binding.model.trim() ? binding.model : "跟随全局默认";
    return `全局默认 / ${model}`;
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

watch(
  () => nav.currentView.value,
  (view) => {
    if (view === "projects") {
      void refresh();
    }
  },
);

onMounted(refresh);

defineExpose({ refresh });
</script>

<template>
  <NTabs v-model:value="activeTab" type="line" animated class="projects-tabs">
    <NTabPane name="config" tab="项目配置">
      <div class="tab-body">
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
            <button class="btn btn-sm" style="margin-left: 8px" @click="toggleManual(manualProfileId!)">
              清除
            </button>
          </p>
        </div>

        <div class="btn-row" style="margin-bottom: 16px">
          <button
            class="btn btn-primary"
            :disabled="!enabledProviders.length"
            @click="nav.openProjectCreate()"
          >
            添加项目配置
          </button>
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
                <td>{{ profile.name }} <span v-if="profile.auto_created" class="badge auto">自动</span></td>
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
                    <button class="btn btn-sm" @click="nav.openProjectEdit(profile.id)">编辑</button>
                    <button class="btn btn-sm" @click="toggleManual(profile.id)">
                      {{ manualProfileId === profile.id ? "取消覆盖" : "强制使用" }}
                    </button>
                    <button class="btn btn-sm btn-danger" @click="removeProfile(profile.id)">删除</button>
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
              <select
                v-model="previewForm.selectedProfileId"
                @change="onPreviewProfileSelect(previewForm.selectedProfileId)"
              >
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
              <span>{{ preview.profile_name ?? "未匹配（使用全局默认策略）" }}</span>
            </div>
            <div class="preview-row">
              <span class="preview-label">公开模型</span>
              <span>{{ preview.public_model ?? preview.model }}</span>
            </div>
            <div class="preview-row">
              <span class="preview-label">上游模型</span>
              <span>{{ preview.upstream_model ?? preview.model }}</span>
            </div>
            <div class="preview-row">
              <span class="preview-label">Provider</span>
              <span>{{ previewProviderName }}</span>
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

.hint-text {
  margin: 0 0 12px;
  color: var(--text-muted);
  font-size: 0.88rem;
  line-height: 1.5;
}

.profile-table code {
  font-family: var(--mono);
  font-size: 0.84rem;
}

.profile-table {
  width: 100%;
  margin-top: 8px;
}

.profile-table th {
  text-align: left;
  font-size: 12px;
  color: var(--text-dim);
  font-weight: 600;
  padding-bottom: 8px;
}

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

.badge.auto {
  color: var(--accent);
  border-color: color-mix(in srgb, var(--accent) 35%, var(--border));
  background: color-mix(in srgb, var(--accent) 10%, transparent);
}
</style>
