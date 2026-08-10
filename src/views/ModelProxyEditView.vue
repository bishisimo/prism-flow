<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import type { ModelProxy, Provider, UpsertModelProxyPayload } from "../types";

const nav = useNavigation();
const loading = ref(false);
const saving = ref(false);
const saveError = ref("");
const providers = ref<Provider[]>([]);
const existing = ref<ModelProxy[]>([]);

const form = reactive<{
  id: string;
  display_name: string;
  enabled: boolean;
  candidates: { provider_id: string; upstream_model: string; priority: number }[];
}>({
  id: "",
  display_name: "",
  enabled: true,
  candidates: [{ provider_id: "", upstream_model: "", priority: 0 }],
});

const isEditing = computed(() => Boolean(nav.modelProxyEditId.value));
const pageTitle = computed(() => (isEditing.value ? "编辑模型路由" : "新建模型路由"));
const enabledProviders = computed(() => providers.value.filter((p) => p.enabled));

function resetCreate() {
  const first = enabledProviders.value[0];
  form.id = "";
  form.display_name = "";
  form.enabled = true;
  form.candidates = [
    {
      provider_id: first?.id ?? "",
      upstream_model: first?.models[0]?.registry_id ?? "",
      priority: 0,
    },
  ];
  saveError.value = "";
}

function applyProxy(proxy: ModelProxy) {
  form.id = proxy.id;
  form.display_name = proxy.display_name;
  form.enabled = proxy.enabled;
  form.candidates = proxy.candidates.length
    ? proxy.candidates.map((c) => ({
        provider_id: c.provider_id,
        upstream_model: c.upstream_model,
        priority: c.priority ?? 0,
      }))
    : [{ provider_id: "", upstream_model: "", priority: 0 }];
  saveError.value = "";
}

async function loadForm() {
  loading.value = true;
  saveError.value = "";
  try {
    const [providerList, proxyList] = await Promise.all([
      api.listProviders(),
      api.listModelProxies(),
    ]);
    providers.value = providerList;
    existing.value = proxyList;

    const editId = nav.modelProxyEditId.value;
    if (!editId) {
      resetCreate();
      return;
    }
    const proxy = proxyList.find((p) => p.id === editId);
    if (!proxy) {
      saveError.value = "模型路由不存在或已被删除";
      return;
    }
    applyProxy(proxy);
  } finally {
    loading.value = false;
  }
}

function addCandidate() {
  form.candidates.push({
    provider_id: enabledProviders.value[0]?.id ?? "",
    upstream_model: "",
    priority: form.candidates.length,
  });
}

function removeCandidate(index: number) {
  form.candidates.splice(index, 1);
}

function upstreamOptions(providerId: string) {
  const provider = providers.value.find((p) => p.id === providerId);
  return provider?.models.map((m) => m.registry_id) ?? [];
}

function validate(): string {
  if (!form.id.trim()) return "请填写路由 ID";
  if (!/^[a-zA-Z0-9._:-]+$/.test(form.id.trim())) {
    return "路由 ID 仅支持字母、数字与 . _ : -";
  }
  if (!isEditing.value && existing.value.some((p) => p.id === form.id.trim())) {
    return "路由 ID 已存在";
  }
  if (!form.candidates.length) return "至少添加一个上游候选";
  for (const c of form.candidates) {
    if (!c.provider_id.trim() || !c.upstream_model.trim()) {
      return "每个候选需指定 Provider 与上游模型名";
    }
  }
  return "";
}

async function save() {
  const error = validate();
  if (error) {
    saveError.value = error;
    return;
  }
  saveError.value = "";

  const payload: UpsertModelProxyPayload = {
    id: form.id.trim(),
    display_name: form.display_name.trim() || form.id.trim(),
    enabled: form.enabled,
    candidates: form.candidates.map((c, i) => ({
      provider_id: c.provider_id.trim(),
      upstream_model: c.upstream_model.trim(),
      priority: c.priority ?? i,
    })),
    client_aliases: [],
  };

  try {
    saving.value = true;
    await api.upsertModelProxy(payload);
    nav.closeModelProxyEdit();
  } catch (err) {
    saveError.value = err instanceof Error ? err.message : String(err);
  } finally {
    saving.value = false;
  }
}

watch(
  () => nav.modelProxyEditId.value,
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
    <button class="btn btn-sm" type="button" @click="nav.closeModelProxyEdit()">← 返回</button>
    <h2 class="page-title">{{ pageTitle }}</h2>
  </div>

  <div v-if="loading" class="empty">加载中…</div>

  <div v-else class="panel">
    <p class="hint-text">
      路由决定请求最终打到哪个 Provider、哪个上游型号；可挂多个候选做主备。客户端可见名请在「模型代理」主页绑定。
    </p>

    <div class="section-label">1. 路由身份</div>
    <div class="form-grid">
      <label>
        路由 ID
        <input
          v-model="form.id"
          :readonly="isEditing"
          placeholder="例如：deepseek-chat"
        />
      </label>
      <label>
        显示名
        <input v-model="form.display_name" placeholder="可选，默认同 ID" />
      </label>
    </div>
    <label class="checkbox-row" style="margin-top: 10px">
      <input v-model="form.enabled" type="checkbox" />
      启用
    </label>

    <div class="section-label">2. 上游候选（按优先级）</div>
    <p class="hint-text">同一路由可挂多个 Provider；按 priority 从小到大选用第一个可用渠道。</p>
    <div v-for="(c, index) in form.candidates" :key="index" class="candidate-row">
      <select v-model="c.provider_id">
        <option value="">选择 Provider</option>
        <option v-for="p in enabledProviders" :key="p.id" :value="p.id">{{ p.name }}</option>
      </select>
      <input
        v-model="c.upstream_model"
        list="upstream-suggestions"
        placeholder="上游模型名，如 deepseek-chat"
      />
      <datalist id="upstream-suggestions">
        <option
          v-for="name in upstreamOptions(c.provider_id)"
          :key="name"
          :value="name"
        />
      </datalist>
      <input v-model.number="c.priority" type="number" min="0" class="prio" title="priority" />
      <button class="btn btn-sm" type="button" @click="removeCandidate(index)">移除</button>
    </div>
    <button class="btn btn-sm" type="button" style="margin-top: 8px" @click="addCandidate">
      添加候选
    </button>

    <p v-if="saveError" class="save-error">{{ saveError }}</p>
    <div class="btn-row" style="margin-top: 16px">
      <button class="btn btn-primary" :disabled="saving" @click="save">
        {{ saving ? "保存中…" : "保存" }}
      </button>
      <button class="btn" type="button" @click="nav.closeModelProxyEdit()">取消</button>
    </div>
  </div>
</template>

<style scoped>
.hint-text {
  margin: 0 0 10px;
  color: var(--text-muted);
  font-size: 0.88rem;
  line-height: 1.5;
}

.section-label {
  margin: 18px 0 10px;
  font-size: 0.92rem;
  font-weight: 600;
}

.candidate-row {
  display: grid;
  grid-template-columns: 1.2fr 1.4fr 70px auto;
  gap: 8px;
  margin-bottom: 8px;
  align-items: center;
}

.prio {
  width: 70px;
}

.checkbox-row {
  display: flex;
  align-items: center;
  gap: 8px;
}
</style>
