<script setup lang="ts">
import { computed, onMounted, reactive, ref } from "vue";
import { api } from "../api";
import type {
  MatchRuleType,
  ProjectProfile,
  Provider,
  ResolvedRoute,
  UpsertProjectProfilePayload,
} from "../types";
import {
  defaultModelForClient,
  modelOptionsForProvider,
} from "../providerPresets";

const profiles = ref<ProjectProfile[]>([]);
const providers = ref<Provider[]>([]);
const manualProfileId = ref<string | null>(null);
const editing = ref(false);
const preview = ref<ResolvedRoute | null>(null);

const previewForm = reactive({
  workspace: "",
  client: "codex",
  model: "",
});

const form = reactive<UpsertProjectProfilePayload>({
  name: "",
  match_rule: { rule_type: "path_prefix", pattern: "" },
  bindings: {
    default: { provider_id: "", model: "gpt-4o" },
    codex: { provider_id: "", model: "gpt-4o" },
    "claude-code": { provider_id: "", model: "default" },
  },
  enabled: true,
});

const ruleTypeOptions: { value: MatchRuleType; label: string }[] = [
  { value: "exact_path", label: "精确路径" },
  { value: "path_prefix", label: "路径前缀" },
  { value: "git_remote", label: "Git Remote（正则）" },
];

const clientKeys = ["default", "codex", "claude-code"] as const;

function providerById(id: string) {
  return providers.value.find((p) => p.id === id);
}

function bindingModelOptions(providerId: string) {
  return modelOptionsForProvider(providerById(providerId));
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
  const first = providers.value[0];
  form.id = undefined;
  form.name = "";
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
}

function openCreateForm() {
  clearForm();
  editing.value = true;
}

function editProfile(profile: ProjectProfile) {
  form.id = profile.id;
  form.name = profile.name;
  form.match_rule = { ...profile.match_rule };
  form.bindings = {
    default: profile.bindings.default ?? {
      provider_id: providers.value[0]?.id ?? "",
      model: "gpt-4o",
    },
    codex: profile.bindings.codex ?? {
      provider_id: providers.value[0]?.id ?? "",
      model: "gpt-4o",
    },
    "claude-code": profile.bindings["claude-code"] ?? {
      provider_id: providers.value[0]?.id ?? "",
      model: "default",
    },
  };
  form.enabled = profile.enabled;
  for (const key of clientKeys) {
    ensureBindingModel(key);
  }
  editing.value = true;
}

async function refresh() {
  profiles.value = await api.listProjectProfiles();
  providers.value = await api.listProviders();
  manualProfileId.value = await api.getManualProfileId();
}

async function saveProfile() {
  await api.upsertProjectProfile(form);
  editing.value = false;
  clearForm();
  await refresh();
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

async function runPreview() {
  preview.value = await api.resolveRoutePreview({
    workspace: previewForm.workspace || undefined,
    client: previewForm.client || undefined,
    model: previewForm.model || undefined,
  });
}

function providerName(id: string) {
  return providers.value.find((p) => p.id === id)?.name ?? id;
}

function ruleLabel(ruleType: MatchRuleType) {
  return ruleTypeOptions.find((o) => o.value === ruleType)?.label ?? ruleType;
}

const manualProfileName = computed(() => {
  if (!manualProfileId.value) return null;
  return profiles.value.find((p) => p.id === manualProfileId.value)?.name ?? manualProfileId.value;
});

onMounted(refresh);

defineExpose({ refresh });
</script>

<template>
  <div class="btn-row" style="margin-bottom: 16px">
    <button class="btn btn-primary" @click="openCreateForm">添加项目配置</button>
  </div>

  <div v-if="manualProfileName" class="panel" style="margin-bottom: 16px">
    <div class="panel-title">手动覆盖</div>
    <p style="color: var(--text-muted); margin: 0">
      当前强制使用：<strong>{{ manualProfileName }}</strong>
      <button class="btn btn-ghost" style="margin-left: 8px" @click="toggleManual(manualProfileId!)">
        清除
      </button>
    </p>
  </div>

  <div class="panel" style="margin-bottom: 16px">
    <div class="panel-title">路由预览</div>
    <div class="form-grid">
      <label>
        Workspace 路径
        <input v-model="previewForm.workspace" placeholder="/Users/you/project" />
      </label>
      <label>
        Client
        <select v-model="previewForm.client">
          <option value="codex">codex</option>
          <option value="claude-code">claude-code</option>
          <option value="default">default</option>
        </select>
      </label>
      <label>
        模型（可选）
        <input v-model="previewForm.model" placeholder="留空则用绑定默认模型" />
      </label>
    </div>
    <div class="btn-row" style="margin-top: 12px">
      <button class="btn" @click="runPreview">预览路由</button>
    </div>
    <pre v-if="preview" class="code-block" style="margin-top: 12px">{{ JSON.stringify(preview, null, 2) }}</pre>
  </div>

  <div v-if="editing" class="panel" style="margin-bottom: 16px">
    <div class="panel-title">{{ form.id ? "编辑项目配置" : "新建项目配置" }}</div>
    <div class="form-grid">
      <label>
        名称
        <input v-model="form.name" placeholder="例如：主仓库" />
      </label>
      <label>
        匹配类型
        <select v-model="form.match_rule.rule_type">
          <option v-for="opt in ruleTypeOptions" :key="opt.value" :value="opt.value">
            {{ opt.label }}
          </option>
        </select>
      </label>
      <label class="span-2">
        匹配模式
        <input
          v-model="form.match_rule.pattern"
          :placeholder="
            form.match_rule.rule_type === 'git_remote'
              ? 'github\\.com/my-org/.*'
              : '/Users/you/src/my-project'
          "
        />
      </label>
    </div>

    <div class="panel-title" style="margin-top: 16px; font-size: 0.95rem">Client 绑定</div>
    <div v-for="key in clientKeys" :key="key" class="form-grid" style="margin-top: 8px">
      <label>
        {{ key }}
        <select
          v-model="form.bindings[key].provider_id"
          @change="onBindingProviderChange(key)"
        >
          <option v-for="p in providers" :key="p.id" :value="p.id">{{ p.name }}</option>
        </select>
      </label>
      <label>
        模型
        <select
          v-if="bindingModelOptions(form.bindings[key].provider_id).length"
          v-model="form.bindings[key].model"
        >
          <option
            v-for="option in bindingModelOptions(form.bindings[key].provider_id)"
            :key="option.value"
            :value="option.value"
          >
            {{ option.label }}
          </option>
        </select>
        <input v-else v-model="form.bindings[key].model" placeholder="模型 ID 或别名" />
      </label>
    </div>

    <label class="checkbox-row" style="margin-top: 12px">
      <input v-model="form.enabled" type="checkbox" />
      启用
    </label>

    <div class="btn-row" style="margin-top: 16px">
      <button class="btn btn-primary" @click="saveProfile">保存</button>
      <button class="btn btn-ghost" @click="editing = false">取消</button>
    </div>
  </div>

  <div class="panel">
    <div class="panel-title">项目配置列表</div>
    <table v-if="profiles.length">
      <thead>
        <tr>
          <th>名称</th>
          <th>匹配</th>
          <th>绑定</th>
          <th>状态</th>
          <th>操作</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="profile in profiles" :key="profile.id">
          <td>{{ profile.name }}</td>
          <td>{{ ruleLabel(profile.match_rule.rule_type) }} · {{ profile.match_rule.pattern }}</td>
          <td>
            <div v-for="key in clientKeys" :key="key" style="font-size: 0.85rem">
              {{ key }} → {{ providerName(profile.bindings[key]?.provider_id ?? "") }} /
              {{ profile.bindings[key]?.model ?? "—" }}
            </div>
          </td>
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
</template>
