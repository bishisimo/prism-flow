<script setup lang="ts">
import { computed, onMounted, reactive, ref, watch } from "vue";
import { api } from "../api";
import AppSelect from "../components/AppSelect.vue";
import { useNavigation } from "../composables/useNavigation";
import type { ModelDefinition, ModelProxy, UpsertModelProxyPayload } from "../types";

const nav = useNavigation();
const loading = ref(false);
const saving = ref(false);
const saveError = ref("");
const definitions = ref<ModelDefinition[]>([]);
const existing = ref<ModelProxy[]>([]);

const form = reactive<{
  id: string;
  display_name: string;
  enabled: boolean;
  targets: { model_ref: string; priority: number }[];
}>({
  id: "",
  display_name: "",
  enabled: true,
  targets: [
    { model_ref: "", priority: 0 },
    { model_ref: "", priority: 1 },
  ],
});

const isEditing = computed(() => Boolean(nav.modelProxyEditId.value));
const definitionOptions = computed(() =>
  definitions.value.map((def) => ({
    label: def.model_ref !== def.name ? `${def.name} · ${def.model_ref}` : def.name,
    value: def.model_ref,
  })),
);
function resetCreate() {
  form.id = "";
  form.display_name = "";
  form.enabled = true;
  form.targets = [
    { model_ref: "", priority: 0 },
    { model_ref: "", priority: 1 },
  ];
  saveError.value = "";
}

function applyProxy(proxy: ModelProxy) {
  form.id = proxy.id;
  form.display_name = proxy.display_name;
  form.enabled = proxy.enabled;
  form.targets = proxy.targets.length
    ? proxy.targets.map((target) => ({
        model_ref: target.model_ref,
        priority: target.priority ?? 0,
      }))
    : [{ model_ref: "", priority: 0 }];
  saveError.value = "";
}

async function loadForm() {
  loading.value = true;
  saveError.value = "";
  try {
    const [definitionList, proxyList] = await Promise.all([
      api.listModelDefinitions(),
      api.listModelProxies(),
    ]);
    definitions.value = definitionList;
    existing.value = proxyList;

    const editId = nav.modelProxyEditId.value;
    if (!editId) {
      resetCreate();
      return;
    }
    const proxy = proxyList.find((p) => p.id === editId);
    if (!proxy) {
      saveError.value = "混合组不存在或已被删除";
      return;
    }
    applyProxy(proxy);
  } finally {
    loading.value = false;
  }
}

function addTarget() {
  form.targets.push({
    model_ref: definitions.value[0]?.model_ref ?? "",
    priority: form.targets.length,
  });
}

function removeTarget(index: number) {
  form.targets.splice(index, 1);
}

function validate(): string {
  if (!form.id.trim()) return "请填写组 ID";
  if (!/^[a-zA-Z0-9._:-]+$/.test(form.id.trim())) {
    return "组 ID 仅支持字母、数字与 . _ : -";
  }
  if (!isEditing.value && existing.value.some((p) => p.id === form.id.trim())) {
    return "组 ID 已存在";
  }
  if (form.targets.length < 2) return "混合组至少包含两个模型";
  const seen = new Set<string>();
  for (const target of form.targets) {
    const ref = target.model_ref.trim();
    if (!ref) return "每个目标需选择模型";
    if (seen.has(ref)) return "同一个模型不用重复加入混合组";
    seen.add(ref);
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
    targets: form.targets.map((target, index) => ({
      model_ref: target.model_ref.trim(),
      priority: target.priority ?? index,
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
  <Teleport to="#app-topbar-actions">
    <div class="edit-bar-actions">
      <span v-if="saveError" class="edit-bar-error" :title="saveError">{{ saveError }}</span>
      <button class="btn btn-sm" type="button" :disabled="saving" @click="nav.closeModelProxyEdit()">取消</button>
      <button class="btn btn-sm btn-primary" type="button" :disabled="saving || loading" @click="save">
        {{ saving ? "保存中…" : "保存" }}
      </button>
    </div>
  </Teleport>

  <div v-if="loading" class="empty">加载中…</div>

  <div v-else class="panel">
    <p class="hint-text">
      混合组按选用顺序使用模型目录里的模型。多个账号提供同一个上游模型时，先各建一条引用键不同的模型，再按顺序放进这里。只使用一个模型时，在「模型代理」里直接绑定该模型。
    </p>

    <div class="section-label">1. 组身份</div>
    <div class="form-grid">
      <label>
        组 ID
        <input
          v-model="form.id"
          :readonly="isEditing"
          placeholder="例如：fast-fallback"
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

    <div class="section-label">2. 成员模型（选用顺序）</div>
    <p class="hint-text">数字越小越优先。选用第一个已启用且有密钥的模型。请求发出后失败，不会改用下一条。</p>
    <div v-for="(target, index) in form.targets" :key="index" class="candidate-row">
      <AppSelect
        :model-value="target.model_ref || null"
        :options="definitionOptions"
        placeholder="选择模型"
        @update:model-value="(value) => { target.model_ref = typeof value === 'string' ? value : '' }"
      />
      <input v-model.number="target.priority" type="number" min="0" class="prio" aria-label="选用顺序" title="选用顺序，数字越小越先用" />
      <button class="btn btn-sm" type="button" @click="removeTarget(index)">移除</button>
    </div>
    <button class="btn btn-sm" type="button" style="margin-top: 8px" @click="addTarget">
      添加目标
    </button>

  </div>
</template>

<style scoped>
.panel { width: 100%; max-width: 920px; margin-inline: auto; }
.form-grid label, .form-grid input { min-width: 0; }
@media (max-width: 700px) {
  .form-grid { grid-template-columns: minmax(0, 1fr); }
  .candidate-row .app-select { grid-column: 1 / -1; }
  .candidate-row .prio { grid-column: 1; }
}
.edit-bar-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.edit-bar-error {
  max-width: 240px;
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
  color: var(--rose);
  font-size: 0.78rem;
}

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
  grid-template-columns: minmax(0, 1fr) 70px auto;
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
