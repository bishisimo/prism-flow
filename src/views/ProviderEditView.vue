<script setup lang="ts">
import {
  computed,
  onBeforeUnmount,
  onMounted,
  reactive,
  ref,
  watch,
} from "vue";
import { useMessage } from "naive-ui";
import { api } from "../api";
import ProviderAccount from "../components/ProviderAccount.vue";
import AppIcon from "../components/AppIcon.vue";
import AppSelect from "../components/AppSelect.vue";
import { registerLeaveGuard } from "../composables/useLeaveGuard";
import { useNavigation } from "../composables/useNavigation";
import { useProviderTestStore } from "../composables/useProviderTestStore";
import {
  getProviderPreset,
  opencodeHeaders,
  channelOrigin,
  modelsForProvider,
  templatesForProtocol,
  type ProviderPresetId,
} from "../providerPresets";
import { formatDurationMs } from "../utils/formatDuration";
import type {
  ModelDefinition,
  ModelLifecycle,
  ModelUpstream,
  Provider,
  ProviderTestResult,
  RequestLogEntry,
  UpsertProviderPayload,
} from "../types";

interface BindingDraft {
  priority: string;
  upstream_model: string;
  input: string;
  output: string;
}

interface ProviderSnapshot {
  name: string;
  protocol: UpsertProviderPayload["protocol"];
  base_url: string;
  api_key: string;
  enabled: boolean;
  proxy_url: string;
  request_headers: [string, string][];
  channel_kind: UpsertProviderPayload["channel_kind"];
}

const MORE_MENU = "more";
const PROBE_HINT =
  "按所选协议探测此账号的全部活跃模型。API Key 留空时使用已保存的密钥。";

const nav = useNavigation();
const message = useMessage();
const testStore = useProviderTestStore();
const loading = ref(false);
const saving = ref(false);
const testingForm = ref(false);
const syncing = ref(false);
const mutating = ref(false);
const formTestResult = ref<ProviderTestResult | null>(null);
const storedHasKey = ref(false);
const registryModels = ref<ModelDefinition[]>([]);
const lastTestLog = ref<RequestLogEntry | null>(null);
const attachRef = ref("");
const probeModel = ref("");
const headerRows = ref<[string, string][]>([]);

function addOpenCodeHeaders() {
  for (const row of opencodeHeaders()) {
    if (!headerRows.value.some(([key]) => key.trim().toLowerCase() === row[0].toLowerCase())) {
      headerRows.value.push(row);
    }
  }
}
const openMenu = ref<string | null>(null);
const drafts = ref<Record<string, BindingDraft>>({});
const baselines = ref<Record<string, BindingDraft>>({});
const providerBaseline = ref<ProviderSnapshot | null>(null);

const form = reactive<UpsertProviderPayload>({
  name: "",
  protocol: "open_ai_compatible",
  base_url: "",
  api_key: "",
  enabled: true,
  proxy_url: "",
  channel_kind: null,
});

const boundModels = computed(() =>
  form.id ? modelsForProvider(registryModels.value, form.id) : [],
);
const currentModels = computed(() =>
  boundModels.value.filter((model) => model.lifecycle !== "outdated"),
);
const outdatedModels = computed(() =>
  boundModels.value.filter((model) => model.lifecycle === "outdated"),
);
const attachableModels = computed(() =>
  registryModels.value.filter((model) => (model.upstreams ?? []).length === 0),
);
const protocolTemplates = computed(() => {
  if (form.channel_kind === "deep_seek" || !form.channel_kind || form.channel_kind === "open_ai") {
    return templatesForProtocol(form.protocol);
  }
  return [];
});
const isEditing = computed(() => Boolean(nav.providerEditId.value));
const pageTitle = computed(() =>
  isEditing.value ? "编辑上游渠道" : "新建上游渠道",
);
const isAnthropicForm = computed(
  () => form.protocol === "anthropic_compatible",
);
const accountSource = computed(() => form.id && !providerDirty.value ? form.id : buildFormTestPayload());
const isOpenCode = computed(() => form.channel_kind === "opencode_go" || form.channel_kind === "opencode_zen");
const showHeaderEditor = computed(() => !form.channel_kind || isOpenCode.value || headerRows.value.length > 0);
const canCompleteHeaders = computed(() =>
  (!form.channel_kind || isOpenCode.value) && opencodeHeaders().some(([name]) =>
    !headerRows.value.some(([key]) => key.trim().toLowerCase() === name.toLowerCase()),
  ),
);
watch(() => form.protocol, (protocol, previous) => {
  if (loading.value || !isOpenCode.value) return;
  if (!form.base_url.startsWith("https://opencode.ai/inference/")) return;
  const segment = (anthropic: boolean) => anthropic ? "/anthropic/v1" : "/openai/v1";
  const oldSuffix = segment(previous === "anthropic_compatible");
  if (form.base_url.endsWith(oldSuffix)) {
    form.base_url = form.base_url.slice(0, -oldSuffix.length) + segment(protocol === "anthropic_compatible");
  }
}, { flush: "sync" });
const supportsModelSync = computed(
  () =>
    form.channel_kind === "deep_seek" ||
    isOpenCode.value ||
    form.protocol === "open_ai_compatible" ||
    form.protocol === "openai_responses",
);
const hasUsableApiKey = computed(
  () =>
    Boolean(form.api_key?.trim()) || (Boolean(form.id) && storedHasKey.value),
);
const protocolHint = computed(() => {
  if (form.protocol === "anthropic_compatible") return "探测 POST /v1/messages";
  if (form.protocol === "openai_responses") return "探测 POST /v1/responses";
  return "探测 POST /v1/chat/completions";
});
const protocolOptions = [
  { label: "OpenAI Chat Completions", value: "open_ai_compatible" },
  { label: "OpenAI Responses", value: "openai_responses" },
  { label: "Anthropic Messages", value: "anthropic_compatible" },
];
const attachOptions = computed(() =>
  attachableModels.value.map((model) => ({
    label:
      model.model_ref !== model.name
        ? `${model.name} · ${model.model_ref}`
        : model.name,
    value: model.model_ref,
  })),
);
const providerDirty = computed(() => {
  if (!providerBaseline.value) return false;
  return JSON.stringify(snapshot()) !== JSON.stringify(providerBaseline.value);
});
const bindingsDirty = computed(() =>
  boundModels.value.some((model) => isBindingDirty(model.model_ref)),
);
const dirty = computed(() => providerDirty.value || bindingsDirty.value);
const saveLabel = computed(() => {
  if (saving.value) return "保存中…";
  if (dirty.value) return "保存";
  return isEditing.value ? "已保存" : "保存";
});
const showProbe = computed(
  () =>
    testingForm.value ||
    formTestResult.value !== null ||
    lastTestLog.value !== null,
);
const lastTestMeta = computed(() => {
  const log = lastTestLog.value;
  if (!log) return [];
  const status =
    log.status >= 200 && log.status < 300 ? "成功" : `失败 HTTP ${log.status}`;
  const parts = [status, new Date(log.timestamp).toLocaleString()];
  if (log.upstream_connect_ms != null)
    parts.push(`连接 ${formatDurationMs(log.upstream_connect_ms)}`);
  if (log.ttft_ms != null) parts.push(`TTFT ${formatDurationMs(log.ttft_ms)}`);
  parts.push(`总计 ${formatDurationMs(log.latency_ms)}`);
  return parts;
});

registerLeaveGuard(() => {
  if (!dirty.value) return true;
  return window.confirm("有未保存的修改，离开后会丢失。");
});

function cardMenuId(modelRef: string) {
  return `card:${modelRef}`;
}

function snapshot(): ProviderSnapshot {
  return {
    name: form.name,
    protocol: form.protocol,
    base_url: form.base_url,
    api_key: form.api_key ?? "",
    enabled: form.enabled,
    proxy_url: form.proxy_url ?? "",
    channel_kind: form.channel_kind ?? null,
    request_headers: headerRows.value.map(([key, value]) => [key, value]),
  };
}

function captureBaseline() {
  providerBaseline.value = snapshot();
}

function normPrice(raw: string) {
  const value = Number(raw.trim());
  if (!raw.trim() || !Number.isFinite(value) || value <= 0) return "";
  return String(value);
}

function normPriority(raw: string) {
  const value = Number(raw.trim());
  if (!Number.isFinite(value) || value < 0) return "0";
  return String(value);
}

function sameDraft(left: BindingDraft, right: BindingDraft) {
  return (
    normPriority(left.priority) === normPriority(right.priority) &&
    left.upstream_model.trim() === right.upstream_model.trim() &&
    normPrice(left.input) === normPrice(right.input) &&
    normPrice(left.output) === normPrice(right.output)
  );
}

function draftFromModel(model: ModelDefinition): BindingDraft {
  const binding = model.upstreams?.find(
    (upstream) => upstream.provider_id === form.id,
  );
  return {
    priority: String(binding?.priority ?? 0),
    upstream_model: binding?.upstream_model ?? "",
    input: binding?.pricing?.input_per_million
      ? String(binding.pricing.input_per_million)
      : "",
    output: binding?.pricing?.output_per_million
      ? String(binding.pricing.output_per_million)
      : "",
  };
}

function isBindingDirty(modelRef: string) {
  const draft = drafts.value[modelRef];
  const baseline = baselines.value[modelRef];
  return Boolean(draft && baseline && !sameDraft(draft, baseline));
}

function syncDrafts() {
  const id = form.id;
  if (!id) {
    drafts.value = {};
    baselines.value = {};
    return;
  }
  const nextDrafts: Record<string, BindingDraft> = {};
  const nextBaselines: Record<string, BindingDraft> = {};
  for (const model of modelsForProvider(registryModels.value, id)) {
    const server = draftFromModel(model);
    const previousDraft = drafts.value[model.model_ref];
    const previousBaseline = baselines.value[model.model_ref];
    const dirtyDraft =
      previousDraft &&
      previousBaseline &&
      !sameDraft(previousDraft, previousBaseline);
    nextBaselines[model.model_ref] = server;
    nextDrafts[model.model_ref] = dirtyDraft ? previousDraft : { ...server };
  }
  drafts.value = nextDrafts;
  baselines.value = nextBaselines;
}

function upstreamFromDraft(draft: BindingDraft): ModelUpstream {
  const input = normPrice(draft.input);
  const output = normPrice(draft.output);
  const upstreamModel = draft.upstream_model.trim();
  return {
    provider_id: form.id ?? "",
    priority: Number(normPriority(draft.priority)),
    upstream_model: upstreamModel || undefined,
    pricing:
      input || output
        ? {
            input_per_million: input ? Number(input) : 0,
            output_per_million: output ? Number(output) : 0,
          }
        : undefined,
  };
}

function applyProvider(provider: Provider) {
  form.id = provider.id;
  form.name = provider.name;
  form.protocol = provider.protocol;
  form.base_url = provider.base_url;
  form.api_key = "";
  form.enabled = provider.enabled;
  storedHasKey.value = provider.has_api_key ?? false;
  form.proxy_url = provider.proxy_url ?? "";
  form.channel_kind = provider.channel_kind ?? null;
  headerRows.value = provider.request_headers ?? [];
}

function resetCreateForm() {
  form.id = undefined;
  form.name = "";
  form.protocol = "open_ai_compatible";
  form.base_url = "";
  form.api_key = "";
  form.enabled = true;
  form.proxy_url = "";
  form.channel_kind = null;
  storedHasKey.value = false;
  headerRows.value = [];
}

function applyBuiltinPreset(presetId: ProviderPresetId) {
  const preset = getProviderPreset(presetId);
  if (!preset) return;
  const defaults = preset.defaults();
  form.name = defaults.name;
  form.protocol = defaults.protocol;
  form.base_url = defaults.base_url;
  form.channel_kind = defaults.channel_kind;
  headerRows.value = defaults.request_headers ?? [];
}

async function loadRegistry() {
  try {
    registryModels.value = await api.listModelDefinitions();
  } catch {
    registryModels.value = [];
  }
  syncDrafts();
}

async function loadForm() {
  loading.value = true;
  formTestResult.value = null;
  lastTestLog.value = null;
  openMenu.value = null;

  try {
    const editId = nav.providerEditId.value;
    if (!editId) {
      resetCreateForm();
      if (nav.providerCreatePreset.value) {
        applyBuiltinPreset(nav.providerCreatePreset.value);
      }
      captureBaseline();
      return;
    }

    const providers = await api.listProviders();
    const provider = providers.find((entry) => entry.id === editId);
    if (!provider) {
      message.error("上游渠道不存在或已被删除");
      return;
    }
    applyProvider(provider);

    captureBaseline();

    try {
      const logs = await api.getLatestTestLogs();
      lastTestLog.value =
        logs.find((entry) => entry.provider_id === editId) ?? null;
    } catch {
      lastTestLog.value = null;
    }

    const cached = testStore.getResult(editId);
    if (cached) formTestResult.value = cached;
  } catch (err) {
    message.error(err instanceof Error ? err.message : String(err));
  } finally {
    loading.value = false;
    syncDrafts();
  }
}

async function saveDefinition(
  model: ModelDefinition,
  upstreams: ModelUpstream[],
  lifecycle: ModelLifecycle = model.lifecycle ?? "current",
) {
  await api.upsertModelDefinition({
    model_ref: model.model_ref,
    name: model.name,
    group: model.group,
    tags: model.tags,
    pricing: model.pricing,
    max_context: model.max_context,
    max_output: model.max_output,
    supports_streaming: model.supports_streaming,
    supports_tools: model.supports_tools,
    supports_vision: model.supports_vision,
    upstreams,
    lifecycle,
  });
}

async function writeBinding(model: ModelDefinition) {
  const draft = drafts.value[model.model_ref];
  if (!draft || !form.id) return;
  const next = upstreamFromDraft(draft);
  const upstreams = (model.upstreams ?? []).map((upstream) =>
    upstream.provider_id === form.id ? next : upstream,
  );
  await saveDefinition(model, upstreams);
}

async function saveProvider() {
  const trimmedKey = form.api_key?.trim();
  if (!form.id && !trimmedKey) {
    message.warning("新建上游渠道 必须填写 API Key");
    return;
  }

  saving.value = true;
  try {
    const saved = await api.upsertProvider({
      ...form,
      request_headers: headerRows.value,
      api_key: trimmedKey || undefined,
      proxy_url: form.proxy_url?.trim() || undefined,
    });
    form.id = saved.id;
    storedHasKey.value = Boolean(saved.has_api_key);
    if (!saved.has_api_key) {
      captureBaseline();
      message.error("上游渠道已保存，但 API Key 未写入凭证库，请重新填写密钥");
      return;
    }
    form.api_key = "";
    captureBaseline();
    const pending = boundModels.value.filter((model) =>
      isBindingDirty(model.model_ref),
    );
    for (const model of pending) {
      await writeBinding(model);
      await loadRegistry();
    }
    nav.closeProviderEdit();
  } catch (err) {
    message.error(err instanceof Error ? err.message : String(err));
  } finally {
    saving.value = false;
  }
}

function formatTestSummary(result: ProviderTestResult) {
  if (result.model_results?.length) {
    const okCount = result.model_results.filter((entry) => entry.ok).length;
    return `${formatDurationMs(result.latency_ms)} · ${okCount}/${result.model_results.length} 模型成功 · ${result.message}`;
  }
  return `${formatDurationMs(result.latency_ms)} · ${result.message}`;
}

function buildFormTestPayload() {
  return {
    ...form,
    request_headers: headerRows.value,
    api_key: form.api_key?.trim() || undefined,
  };
}

async function testProviderForm() {
  testingForm.value = true;
  formTestResult.value = null;
  try {
    formTestResult.value = await api.testProviderDraft(
      buildFormTestPayload(), currentModels.value.length ? undefined : probeModel.value.trim(),
    );
    if (form.id) testStore.setResult(form.id, formTestResult.value);
  } catch (err) {
    formTestResult.value = {
      ok: false,
      latency_ms: 0,
      message: err instanceof Error ? err.message : String(err),
      models: [],
    };
  } finally {
    testingForm.value = false;
    if (form.id) {
      try {
        const logs = await api.getLatestTestLogs();
        lastTestLog.value =
          logs.find((entry) => entry.provider_id === form.id) ??
          lastTestLog.value;
      } catch {
        /* 测试结果本身已经展示 */
      }
    }
  }
}

async function runMutation(work: () => Promise<string | void>) {
  if (mutating.value) return;
  mutating.value = true;
  openMenu.value = null;
  try {
    const notice = await work();
    if (notice) message.success(notice);
  } catch (err) {
    message.error(err instanceof Error ? err.message : String(err));
  } finally {
    mutating.value = false;
  }
}

async function setLifecycle(model: ModelDefinition, lifecycle: ModelLifecycle) {
  openMenu.value = null;
  await runMutation(async () => {
    await saveDefinition(model, model.upstreams ?? [], lifecycle);
    await loadRegistry();
    return lifecycle === "outdated"
      ? `已将「${model.name}」标为过时`
      : `已将「${model.name}」标为活跃`;
  });
}

async function unbindModel(model: ModelDefinition) {
  if (!form.id) return;
  openMenu.value = null;
  const discard = isBindingDirty(model.model_ref)
    ? "未保存的上游名和单价会丢弃。"
    : "";
  if (!window.confirm(`解除与「${model.name}」的绑定？${discard}`)) return;
  await runMutation(async () => {
    await saveDefinition(
      model,
      (model.upstreams ?? []).filter(
        (upstream) => upstream.provider_id !== form.id,
      ),
    );
    await loadRegistry();
    return `已解除「${model.name}」的绑定`;
  });
}

function onAttachPick(value: string | number | null) {
  if (typeof value !== "string" || !value) return;
  attachRef.value = value;
  void attachSelected();
}

async function attachSelected() {
  if (!form.id || !attachRef.value) return;
  const model = registryModels.value.find(
    (item) => item.model_ref === attachRef.value,
  );
  if (!model) return;
  const selected = attachRef.value;
  await runMutation(async () => {
    if (
      (model.upstreams ?? []).some(
        (upstream) => upstream.provider_id === form.id,
      )
    ) {
      return "该模型已经绑定";
    }
    if ((model.upstreams ?? []).length) {
      return `「${model.name || selected}」已经绑在别的上游渠道。请新建一条引用键不同的模型，上游名仍可使用「${model.name || selected}」。`;
    }
    await saveDefinition(model, [{ provider_id: form.id ?? "", priority: 0 }]);
    attachRef.value = "";
    await loadRegistry();
    return `已挂接「${model.name || selected}」`;
  });
}

async function addTemplate(modelRef: string, name: string) {
  openMenu.value = null;
  const providerId = form.id;
  if (!providerId) {
    message.warning("请先保存上游渠道，再添加模型");
    return;
  }
  await runMutation(async () => {
    const existing = registryModels.value.find(
      (model) => model.model_ref === modelRef,
    );
    if (existing) {
      if (
        (existing.upstreams ?? []).some(
          (upstream) => upstream.provider_id === providerId,
        )
      ) {
        return "该模型已经绑定";
      }
      if ((existing.upstreams ?? []).length) {
        return `「${existing.name}」已经绑在别的上游渠道。请新建一条引用键不同的模型，上游名仍可使用「${name}」。`;
      }
      await saveDefinition(existing, [
        { provider_id: providerId, priority: 0 },
      ]);
    } else {
      await api.upsertModelDefinition({
        model_ref: modelRef,
        name,
        lifecycle: "current",
        upstreams: [{ provider_id: providerId, priority: 0 }],
        tags: [],
      });
    }
    await loadRegistry();
    return `已添加「${name}」`;
  });
}

async function deleteOutdatedHere() {
  if (!form.id || !outdatedModels.value.length) return;
  openMenu.value = null;
  const names = outdatedModels.value.map((model) => model.model_ref).join("\n");
  if (!window.confirm(`将从模型目录删除绑到此账号的过时模型：\n${names}`))
    return;
  const count = outdatedModels.value.length;
  await runMutation(async () => {
    await api.deleteOutdatedModels(form.id ?? "");
    await loadRegistry();
    return `已删除 ${count} 个过时模型`;
  });
}

async function syncModelsFromUpstream() {
  if (!supportsModelSync.value) return;
  if (!hasUsableApiKey.value) {
    message.warning("请先填写 API Key，再同步上游模型");
    return;
  }
  if (!form.id) {
    message.warning("请先保存上游渠道，再同步到模型目录");
    return;
  }
  if (dirty.value) {
    message.warning("请先保存修改，再同步模型");
    return;
  }
  syncing.value = true;
  try {
    const result = await api.syncProviderModels(form.id);
    await loadRegistry();
    message.success(result.message);
  } catch (err) {
    message.error(err instanceof Error ? err.message : String(err));
  } finally {
    syncing.value = false;
  }
}

function toggleMenu(id: string) {
  openMenu.value = openMenu.value === id ? null : id;
}

function onDocumentClick(event: MouseEvent) {
  const target = event.target;
  if (target instanceof Element && target.closest("[data-menu-root]")) return;
  openMenu.value = null;
}

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") openMenu.value = null;
}

watch(
  () => [nav.providerEditId.value, nav.providerCreatePreset.value] as const,
  () => {
    if (nav.currentView.value !== "provider-edit") return;
    void loadForm();
  },
);

onMounted(() => {
  void loadForm();
  void loadRegistry();
  document.addEventListener("click", onDocumentClick);
  document.addEventListener("keydown", onKeydown);
});

onBeforeUnmount(() => {
  document.removeEventListener("click", onDocumentClick);
  document.removeEventListener("keydown", onKeydown);
});
</script>

<template>
  <Teleport to="#app-topbar-main">
    <div class="edit-bar-title">
      <button class="btn btn-sm" type="button" @click="nav.closeProviderEdit()">
        ← 返回
      </button>
      <h2 class="page-title">{{ pageTitle }}</h2>
      <span v-if="!loading" class="badge">{{ channelOrigin(form.channel_kind) }}</span>
    </div>
  </Teleport>
  <Teleport to="#app-topbar-actions">
    <div class="edit-bar-actions">
      <label class="enable-toggle">
        <input v-model="form.enabled" type="checkbox" :disabled="loading" />
        启用
      </label>
      <button
        class="btn btn-sm"
        type="button"
        :title="PROBE_HINT"
        :disabled="loading || testingForm || !form.enabled || !hasUsableApiKey || (!currentModels.length && !probeModel.trim())"
        @click="testProviderForm"
      >
        {{ testingForm ? "测试中…" : "测试连通性" }}
      </button>
      <button
        class="btn btn-sm btn-primary"
        type="button"
        :disabled="loading || saving || !dirty"
        @click="saveProvider"
      >
        {{ saveLabel }}
      </button>
    </div>
  </Teleport>

  <div class="provider-edit">
    <div v-if="loading" class="empty">加载中…</div>
    <template v-else>
      <section v-if="showProbe" class="panel">
        <h3 class="panel-title">连通性</h3>
        <p v-if="testingForm" class="quiet">正在探测活跃模型…</p>
        <div v-if="formTestResult" class="probe-summary">
          <span class="badge" :class="formTestResult.ok ? 'ok' : 'err'">
            {{ formTestResult.ok ? "成功" : "失败" }}
          </span>
          <span>{{ formatTestSummary(formTestResult) }}</span>
        </div>
        <div v-else-if="lastTestMeta.length" class="probe-summary">
          <span class="badge">上次测试</span>
          <span v-for="part in lastTestMeta" :key="part">{{ part }}</span>
        </div>
        <table v-if="formTestResult?.model_results?.length" class="probe-table">
          <thead>
            <tr>
              <th>模型</th>
              <th>结果</th>
              <th>延迟</th>
              <th>连接</th>
              <th>TTFT</th>
              <th>错误</th>
            </tr>
          </thead>
          <tbody>
            <tr
              v-for="row in formTestResult.model_results"
              :key="`${row.model}-${row.probe_kind ?? 'x'}`"
            >
              <td>
                <code :title="row.probe_url || row.probe_kind || row.model">{{
                  row.model
                }}</code>
              </td>
              <td :class="row.ok ? 'ok-text' : 'err-text'">
                {{ row.ok ? "成功" : "失败" }}
              </td>
              <td>{{ formatDurationMs(row.latency_ms) }}</td>
              <td>
                {{
                  row.upstream_connect_ms != null
                    ? formatDurationMs(row.upstream_connect_ms)
                    : "—"
                }}
              </td>
              <td>
                {{ row.ttft_ms != null ? formatDurationMs(row.ttft_ms) : "—" }}
              </td>
              <td class="probe-error">{{ row.error || "—" }}</td>
            </tr>
          </tbody>
        </table>
        <p class="quiet">{{ PROBE_HINT }}</p>
      </section>

      <ProviderAccount :kind="form.channel_kind" :source="accountSource" :has-key="hasUsableApiKey" />
      <div class="connection-layout">
      <section class="panel connection">
        <h3 class="panel-title"><AppIcon name="link" />连接设置</h3>
        <div class="form-grid">
          <label>
            名称
            <input v-model="form.name" placeholder="例如：Anthropic 官方" />
          </label>
          <label>
            协议
            <AppSelect v-model="form.protocol" :options="protocolOptions" />
          </label>
          <label class="span-2">
            <span class="url-label">Base URL <code>{{ protocolHint }}</code></span>
            <input
              v-model="form.base_url"
              :placeholder="
                isAnthropicForm
                  ? '例如 https://api.example.com/anthropic'
                  : '例如 https://api.example.com/v1'
              "
            />
          </label>
          <label class="span-2">
            API Key
            <input
              v-model="form.api_key"
              type="password"
              :placeholder="
                form.id
                  ? storedHasKey
                    ? '已加密保存，留空则保留现有密钥'
                    : '尚未配置，填写后保存'
                  : '必填，保存后加密存储在本地'
              "
            />
            <span
              v-if="form.id && storedHasKey && !form.api_key"
              class="key-stored"
              >已加密保存</span
            >
          </label>
          <label class="span-2">
            代理地址
            <input
              v-model="form.proxy_url"
              placeholder="http://127.0.0.1:7890 或 socks5://127.0.0.1:1080"
            />
            <span class="field-hint"
              >可选。支持 HTTP / SOCKS5，留空则直连上游</span
            >
          </label>
          <button v-if="!showHeaderEditor" class="workbench-link add-header" type="button" @click="headerRows.push(['', ''])">
            <AppIcon name="plus" :size="15" />添加请求头
          </button>
        </div>
      </section>

      <div v-if="showHeaderEditor || !currentModels.length" class="connection-extra">
        <section v-if="showHeaderEditor" class="panel header-editor">
          <div class="header-actions">
            <h3 class="panel-title"><AppIcon name="terminal" />附加请求头</h3>
            <button class="workbench-link" type="button" @click="headerRows.push(['', ''])"><AppIcon name="plus" :size="15" />添加请求头</button>
          </div>
          <div v-if="headerRows.length" class="header-row labels" aria-hidden="true"><span>名称</span><span>值</span></div>
          <div v-for="(row, i) in headerRows" :key="i" class="header-row">
            <input v-model="row[0]" :aria-label="`请求头名称 ${i + 1}`" placeholder="名称，如 User-Agent" spellcheck="false" />
            <input v-model="row[1]" :aria-label="`请求头值 ${i + 1}`" placeholder="值" spellcheck="false" />
            <button class="remove-header" type="button" :aria-label="`移除请求头 ${i + 1}`" title="移除请求头" @click="headerRows.splice(i, 1)"><AppIcon name="close" :size="16" /></button>
          </div>
          <button v-if="canCompleteHeaders" class="workbench-link complete" type="button" @click="addOpenCodeHeaders">补全 OpenCode 请求头</button>
          <p class="field-hint">请求头明文保存，请勿填写密钥。<template v-if="isOpenCode || !form.channel_kind"><code>{session_id}</code> 自动传递会话 ID，缺失时为本次请求生成。</template></p>
        </section>
        <section v-if="!currentModels.length" class="panel">
          <h3 class="panel-title"><AppIcon name="pulse" />连通性测试</h3>
          <label>测试模型
            <input v-model="probeModel" placeholder="填写上游模型 ID，仅用于本次测试" />
          </label>
        </section>
      </div>
      </div>

      <section class="panel">
        <div class="section-head">
          <h3 class="panel-title">
            <AppIcon name="box" />关联模型
            <span class="count">{{ boundModels.length }}</span>
          </h3>
        </div>
        <p v-if="!form.id" class="quiet">
          保存渠道后，可关联已有模型{{ supportsModelSync ? "或从上游同步" : "" }}。
        </p>
        <template v-else>
          <p class="quiet">
            可关联尚未绑定渠道的模型，并单独设置上游名称和单价。多账号路由请为每个账号创建不同的模型引用，再加入混合组。
          </p>
          <div class="toolbar">
            <AppSelect
              class="attach-select"
              :model-value="null"
              :options="attachOptions"
              placeholder="添加已有模型"
              size="small"
              :disabled="mutating || !attachOptions.length"
              @update:model-value="onAttachPick"
            />
            <div class="menu-root" data-menu-root>
              <button
                class="btn btn-sm"
                type="button"
                :disabled="mutating"
                @click="toggleMenu(MORE_MENU)"
              >
                更多
              </button>
              <div v-if="openMenu === MORE_MENU" class="menu menu-left">
                <div v-if="protocolTemplates.length" class="menu-label">
                  从模板添加
                </div>
                <button
                  v-for="template in protocolTemplates"
                  :key="template.model_ref"
                  class="menu-item"
                  type="button"
                  @click="addTemplate(template.model_ref, template.name)"
                >
                  {{ template.name }}
                </button>
                <div v-if="protocolTemplates.length" class="menu-divider" />
                <button
                  class="menu-item danger"
                  type="button"
                  :disabled="!outdatedModels.length"
                  @click="deleteOutdatedHere"
                >
                  删除过时模型
                </button>
              </div>
            </div>
            <button
              v-if="supportsModelSync"
              class="btn btn-sm sync-btn"
              type="button"
              :disabled="syncing || mutating || !hasUsableApiKey"
              title="使用已保存的 API Key 拉取上游模型"
              @click="syncModelsFromUpstream"
            >
              {{ syncing ? "同步中…" : "同步上游模型" }}
            </button>
          </div>
          <p v-if="currentModels.length" class="quiet">连通性测试只探测活跃模型。</p>

          <div class="group-label">活跃</div>
          <p v-if="!currentModels.length" class="quiet">
            暂无活跃模型，可在上方填写测试模型 ID 进行临时探测。
          </p>
          <div v-else class="card-list">
            <article
              v-for="model in currentModels"
              :key="model.model_ref"
              class="model-card"
              :class="{ dirty: isBindingDirty(model.model_ref) }"
            >
              <div class="model-card-head">
                <div class="model-card-name">
                  <span>{{ model.name }}</span>
                  <code v-if="model.model_ref !== model.name">{{
                    model.model_ref
                  }}</code>
                  <span v-if="isBindingDirty(model.model_ref)" class="unsaved"
                    >未保存</span
                  >
                </div>
                <div class="model-card-actions">
                  <button
                    class="btn btn-sm btn-text"
                    type="button"
                    @click="nav.openModelRegistryEdit(model.model_ref)"
                  >
                    编辑模型
                  </button>
                  <div class="menu-root" data-menu-root>
                    <button
                      class="btn btn-sm more-btn"
                      type="button"
                      aria-label="更多操作"
                      :disabled="mutating"
                      @click="toggleMenu(cardMenuId(model.model_ref))"
                    >
                      ···
                    </button>
                    <div
                      v-if="openMenu === cardMenuId(model.model_ref)"
                      class="menu"
                    >
                      <button
                        class="menu-item"
                        type="button"
                        @click="setLifecycle(model, 'outdated')"
                      >
                        标为过时
                      </button>
                      <button
                        class="menu-item danger"
                        type="button"
                        @click="unbindModel(model)"
                      >
                        解除绑定
                      </button>
                    </div>
                  </div>
                </div>
              </div>
              <div v-if="drafts[model.model_ref]" class="model-card-body">
                <details class="overrides">
                  <summary>上游名和单价</summary>
                  <div class="model-fields">
                    <label>
                      上游名
                      <input
                        v-model="drafts[model.model_ref].upstream_model"
                        placeholder="留空使用模型名称"
                      />
                    </label>
                    <label>
                      输入单价
                      <input
                        v-model="drafts[model.model_ref].input"
                        type="number"
                        min="0"
                        step="0.001"
                        placeholder="留空用模型定价"
                      />
                    </label>
                    <label>
                      输出单价
                      <input
                        v-model="drafts[model.model_ref].output"
                        type="number"
                        min="0"
                        step="0.001"
                        placeholder="留空用模型定价"
                      />
                    </label>
                  </div>
                </details>
              </div>
            </article>
          </div>

          <details v-if="outdatedModels.length" class="fold">
            <summary>过时 {{ outdatedModels.length }}</summary>
            <div class="card-list">
              <article
                v-for="model in outdatedModels"
                :key="model.model_ref"
                class="model-card"
              >
                <div class="model-card-head">
                  <div class="model-card-name">
                    <span>{{ model.name }}</span>
                    <code v-if="model.model_ref !== model.name">{{
                      model.model_ref
                    }}</code>
                    <span v-if="isBindingDirty(model.model_ref)" class="unsaved"
                      >未保存</span
                    >
                  </div>
                  <div class="model-card-actions">
                    <button
                      class="btn btn-sm btn-text"
                      type="button"
                      @click="nav.openModelRegistryEdit(model.model_ref)"
                    >
                      编辑模型
                    </button>
                    <div class="menu-root" data-menu-root>
                      <button
                        class="btn btn-sm more-btn"
                        type="button"
                        aria-label="更多操作"
                        :disabled="mutating"
                        @click="toggleMenu(cardMenuId(model.model_ref))"
                      >
                        ···
                      </button>
                      <div
                        v-if="openMenu === cardMenuId(model.model_ref)"
                        class="menu"
                      >
                        <button
                          class="menu-item"
                          type="button"
                          @click="setLifecycle(model, 'current')"
                        >
                          标为活跃
                        </button>
                        <button
                          class="menu-item danger"
                          type="button"
                          @click="unbindModel(model)"
                        >
                          解除绑定
                        </button>
                      </div>
                    </div>
                  </div>
                </div>
                <div v-if="drafts[model.model_ref]" class="model-card-body">
                  <details class="overrides">
                    <summary>上游名和单价</summary>
                    <div class="model-fields">
                      <label>
                        上游名
                        <input
                          v-model="drafts[model.model_ref].upstream_model"
                          placeholder="留空使用模型名称"
                        />
                      </label>
                      <label>
                        输入单价
                        <input
                          v-model="drafts[model.model_ref].input"
                          type="number"
                          min="0"
                          step="0.001"
                        />
                      </label>
                      <label>
                        输出单价
                        <input
                          v-model="drafts[model.model_ref].output"
                          type="number"
                          min="0"
                          step="0.001"
                        />
                      </label>
                    </div>
                  </details>
                </div>
              </article>
            </div>
          </details>
        </template>
      </section>
    </template>
  </div>
</template>

<style scoped>
.connection-layout { display: grid; grid-template-columns: minmax(0, 1.14fr) minmax(0, 1fr); gap: 16px; align-items: start; }
.connection-extra { min-width: 0; }
.connection:only-child { grid-column: 1 / -1; }
.add-header { justify-self: start; }
.connection-layout .form-grid { align-items: start; gap: 15px; }
.connection-layout label { min-width: 0; }
.connection-layout input { min-width: 0; width: 100%; height: 35px; }
.connection-layout .field-hint { margin: 0; }
.url-label, .header-actions { display: flex; justify-content: space-between; align-items: center; flex-wrap: wrap; gap: 6px; }
.url-label code { font-size: 11px; color: var(--text-muted); }
.panel-title { display: flex; align-items: center; gap: 8px; }
.panel-title svg { color: var(--accent); }
.header-actions .panel-title { margin: 0; }
.header-editor, .header-row { display: grid; gap: 8px; min-width: 0; }
.header-editor { container-type: inline-size; }
.header-row { grid-template-columns: minmax(0, 1fr) minmax(0, 1.1fr) 28px; align-items: center; }
.header-row input { font: 12px var(--mono); padding-inline: 8px; }
.labels { margin-top: 6px; color: var(--text-muted); font-size: 12px; }
.complete { justify-self: start; margin-block: 5px; }
.remove-header { display: grid; place-items: center; height: 30px; background: none; color: var(--text-muted); border: 0; border-radius: 5px; }
.remove-header:hover { background: var(--rose-soft); color: var(--rose); }
@container (max-width: 370px) {
  .header-row { grid-template-columns: minmax(0, 1fr) 28px; }
  .header-row input:first-child { grid-column: 1 / -1; }
  .labels { display: none; }
}
@container editor (max-width: 880px) {
  .connection-layout { grid-template-columns: minmax(0, 1fr); }
}
.edit-bar-title,
.edit-bar-actions {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
}

.edit-bar-title .page-title {
  margin: 0;
  font-size: 0.975rem;
  font-weight: 600;
  white-space: nowrap;
}

.enable-toggle {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  margin: 0;
  color: var(--text);
  font-size: 0.82rem;
  white-space: nowrap;
}

.enable-toggle input {
  width: 15px;
  height: 15px;
  margin: 0;
  padding: 0;
  box-shadow: none;
}

.provider-edit {
  container: editor / inline-size;
  gap: 16px;
  width: 100%;
  max-width: 1280px;
  margin-inline: auto;
  display: flex;
  flex-direction: column;
}

.provider-edit > .panel { margin-top: 0; }
.provider-edit > .panel:has(.probe-table) { overflow-x: auto; }
.section-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
}

.section-head .panel-title,
.panel > .panel-title {
  margin-bottom: 12px;
}

.section-head .panel-title {
  margin-bottom: 0;
}

.count {
  margin-left: 6px;
  font-family: var(--mono);
  font-weight: 600;
}

.field-hint,
.quiet {
  color: var(--text-dim);
  font-size: 0.78rem;
  line-height: 1.5;
}

.quiet {
  margin: 10px 0 0;
}

.field-hint {
  margin-top: 4px;
}

.key-stored {
  width: fit-content;
  margin-top: 6px;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--green-soft);
  color: var(--green);
  font-size: 0.75rem;
}

.toolbar {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-top: 12px;
}

.attach-select {
  width: 220px;
  flex: 0 0 220px;
}

.model-card-body {
  padding-bottom: 8px;
}

.overrides {
  margin: 0 12px 8px;
}

.overrides summary {
  width: fit-content;
  color: var(--text-muted);
  font-size: 0.75rem;
  cursor: pointer;
}

.overrides .model-fields {
  grid-template-columns: repeat(3, minmax(0, 1fr));
  padding: 8px 0 0;
}

.sync-btn {
  margin-left: auto;
}

.group-label {
  margin: 16px 0 8px;
  color: var(--text-muted);
  font-size: 0.78rem;
  font-weight: 650;
}

.card-list {
  display: grid;
  gap: 8px;
}

.model-card {
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  background: var(--bg);
}

.model-card.dirty {
  border-color: color-mix(in srgb, var(--amber) 45%, var(--border));
}

.model-card-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 8px 12px;
}

.model-card-name {
  display: flex;
  align-items: center;
  gap: 8px;
  min-width: 0;
  color: var(--text);
  font-size: 0.86rem;
  font-weight: 600;
}

.model-card-name code,
.probe-table code {
  font-family: var(--mono);
  font-size: 0.75rem;
  font-weight: 500;
  color: var(--text-dim);
}

.model-card-actions {
  display: flex;
  align-items: center;
  gap: 4px;
  flex-shrink: 0;
}

.unsaved {
  color: var(--amber);
  font-size: 0.72rem;
  font-weight: 650;
}

.model-fields {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
  padding: 0 12px 12px;
}

.model-fields label {
  font-size: 0.75rem;
}

.btn-text {
  background: transparent;
  border-color: transparent;
  color: var(--text-muted);
  box-shadow: none;
}

.btn-text:hover:not(:disabled) {
  background: transparent;
  border-color: transparent;
  color: var(--accent);
  box-shadow: none;
}

.more-btn {
  min-width: 32px;
  padding-inline: 8px;
  color: var(--text-muted);
  letter-spacing: 0.08em;
}

.menu-root {
  position: relative;
}

.menu {
  position: absolute;
  top: calc(100% + 4px);
  right: 0;
  z-index: 30;
  min-width: 168px;
  padding: 4px 0;
  border: 1px solid var(--border);
  border-radius: var(--radius-sm);
  background: var(--bg-panel);
  box-shadow: var(--shadow);
}

.menu-left {
  right: auto;
  left: 0;
  min-width: 200px;
}

.menu-label {
  padding: 6px 12px 4px;
  color: var(--text-dim);
  font-size: 0.72rem;
}

.menu-divider {
  height: 1px;
  margin: 4px 0;
  background: var(--border-subtle);
}

.menu-item {
  display: block;
  width: 100%;
  padding: 7px 12px;
  border: none;
  background: none;
  color: var(--text);
  font-size: 0.82rem;
  text-align: left;
  cursor: pointer;
}

.menu-item:hover:not(:disabled) {
  background: var(--bg-hover);
}

.menu-item.danger {
  color: var(--rose);
}

.menu-item:disabled {
  opacity: 0.4;
  cursor: not-allowed;
}

.fold {
  margin-top: 12px;
}

.fold summary {
  width: fit-content;
  color: var(--text-muted);
  font-size: 0.82rem;
  font-weight: 650;
  cursor: pointer;
}

.probe-summary {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-bottom: 10px;
  color: var(--text-muted);
  font-size: 0.82rem;
  line-height: 1.45;
}

.probe-table {
  margin-bottom: 8px;
}

.probe-table .ok-text {
  color: var(--green);
  font-weight: 650;
}

.probe-table .err-text,
.probe-error {
  color: var(--rose);
}

.probe-error {
  max-width: 280px;
  white-space: normal;
}

@media (max-width: 860px) {
  .model-fields {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .sync-btn {
    margin-left: 0;
  }
}

@media (max-width: 700px) {
  .provider-edit :deep(.form-grid) {
    grid-template-columns: 1fr;
  }

  .provider-edit :deep(.span-2) {
    grid-column: auto;
  }

  .model-fields {
    grid-template-columns: 1fr;
  }

  .model-card-head {
    align-items: flex-start;
  }
}
</style>
