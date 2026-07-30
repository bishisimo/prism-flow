<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { NSelect } from "naive-ui";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import LogConversationListItem from "../components/logs/LogConversationListItem.vue";
import LogConversationPanel from "../components/logs/LogConversationPanel.vue";
import {
  conversationMatchesClientSession,
  conversationMatchesConversationKey,
  groupLogsByConversation,
  latestTurn,
  type LogConversation,
} from "../utils/logConversations";
import type { LogsFilter, Provider, RequestLogEntry } from "../types";

type TurnTypeFilter = "all" | "multi" | "single";

const nav = useNavigation();
const logs = ref<RequestLogEntry[]>([]);
const providers = ref<Provider[]>([]);
const selectedConversationId = ref<string | null>(null);
const selectedTurnId = ref<string | null>(null);
const turnTypeFilter = ref<TurnTypeFilter>("all");
const selectedProviderId = ref<string | null>(null);
const selectedModel = ref<string | null>(null);

const page = ref(1);
const pageSize = ref(20);
const totalConversations = ref(0);

const pageSizeOptions = [10, 20, 50, 100].map((v) => ({ label: `${v} 个对话/页`, value: v }));

const totalPages = computed(() => Math.max(1, Math.ceil(totalConversations.value / pageSize.value)));
const pageStart = computed(() => (page.value - 1) * pageSize.value + 1);
const pageEnd = computed(() => Math.min(page.value * pageSize.value, totalConversations.value));

const conversations = computed(() => groupLogsByConversation(logs.value));

const providerNameById = computed(
  () => new Map(providers.value.map((provider) => [provider.id, provider.name])),
);

function providerLabel(id: string | null | undefined): string {
  if (!id) {
    return "—";
  }
  return providerNameById.value.get(id) ?? id;
}

const providerOptions = computed(() => {
  const counts = new Map<string, number>();
  for (const conversation of conversations.value) {
    const id = latestTurn(conversation).provider_id;
    if (!id) {
      continue;
    }
    counts.set(id, (counts.get(id) ?? 0) + 1);
  }

  const seen = new Set<string>();
  const options: { label: string; value: string }[] = [];

  for (const provider of providers.value) {
    seen.add(provider.id);
    const count = counts.get(provider.id) ?? 0;
    const label = count > 0 ? `${provider.name} (${count})` : provider.name;
    options.push({ label, value: provider.id });
  }

  for (const [id, count] of counts) {
    if (seen.has(id)) {
      continue;
    }
    options.push({ label: `${providerLabel(id)} (${count})`, value: id });
  }

  options.sort((a, b) => a.label.localeCompare(b.label, "zh-CN"));
  return options;
});

const modelOptions = computed(() => {
  const models = new Set<string>();
  for (const conversation of conversations.value) {
    const model = latestTurn(conversation).model?.trim();
    if (model) {
      models.add(model);
    }
  }
  return [...models].sort((a, b) => a.localeCompare(b)).map((value) => ({
    label: value,
    value,
  }));
});

const hasActiveFilters = computed(
  () =>
    turnTypeFilter.value !== "all" ||
    selectedProviderId.value !== null ||
    selectedModel.value !== null ||
    hasLogsScopeFilter.value,
);

const logsScopeFilter = computed(() => nav.logsFilter.value);

const hasLogsScopeFilter = computed(() => Boolean(logsScopeFilter.value));

const logsScopeFilterLabel = computed(() => {
  const filter = logsScopeFilter.value;
  if (!filter) {
    return "";
  }
  if (filter.label?.trim()) {
    return filter.label.trim();
  }
  if (filter.client_session_id) {
    return `Session ${filter.client_session_id}`;
  }
  if (filter.conversation_key) {
    return `Conversation ${filter.conversation_key}`;
  }
  return "已选范围";
});

const logsScopeSourceLabel = computed(() => {
  const source = logsScopeFilter.value?.source;
  if (source === "sessions") return "来自会话";
  if (source === "usage") return "来自用量统计";
  return "范围筛选";
});

const scopedSessionId = computed(
  () => logsScopeFilter.value?.client_session_id ?? null,
);

function conversationMatchesLogsScope(conversation: LogConversation, filter: LogsFilter) {
  if (filter.client_session_id) {
    return conversationMatchesClientSession(conversation, filter.client_session_id);
  }
  if (filter.conversation_key) {
    return conversationMatchesConversationKey(conversation, filter.conversation_key);
  }
  return true;
}

const filteredConversations = computed(() => {
  const scopeFilter = logsScopeFilter.value;
  return conversations.value.filter((conversation) => {
    if (scopeFilter && !conversationMatchesLogsScope(conversation, scopeFilter)) {
      return false;
    }

    const latest = latestTurn(conversation);

    if (turnTypeFilter.value === "multi" && !conversation.isMultiTurn) {
      return false;
    }
    if (turnTypeFilter.value === "single" && conversation.isMultiTurn) {
      return false;
    }
    if (selectedProviderId.value && latest.provider_id !== selectedProviderId.value) {
      return false;
    }
    if (selectedModel.value && latest.model !== selectedModel.value) {
      return false;
    }
    return true;
  });
});

const selectedConversation = computed(
  () =>
    filteredConversations.value.find((item) => item.id === selectedConversationId.value) ??
    null,
);

watch(filteredConversations, (list) => {
  if (
    selectedConversationId.value &&
    !list.some((item) => item.id === selectedConversationId.value)
  ) {
    selectedConversationId.value = null;
    selectedTurnId.value = null;
  }
});

watch(providerOptions, (options) => {
  if (
    selectedProviderId.value &&
    !options.some((option) => option.value === selectedProviderId.value)
  ) {
    selectedProviderId.value = null;
  }
});

watch(modelOptions, (options) => {
  if (selectedModel.value && !options.some((option) => option.value === selectedModel.value)) {
    selectedModel.value = null;
  }
});

async function refresh() {
  const offset = (page.value - 1) * pageSize.value;
  const [result, providerList] = await Promise.all([
    api.getRequestLogsGrouped(pageSize.value, offset),
    api.listProviders(),
  ]);
  logs.value = result.data;
  totalConversations.value = result.total;
  providers.value = providerList;
  syncSelectionAfterRefresh();
}

function goToPage(target: number) {
  if (target < 1 || target > totalPages.value) return;
  page.value = target;
  selectedConversationId.value = null;
  selectedTurnId.value = null;
  void refresh();
}

function changePageSize(size: number) {
  pageSize.value = size;
  page.value = 1;
  void refresh();
}

function syncSelectionAfterRefresh() {
  if (
    selectedConversationId.value &&
    !conversations.value.some((item) => item.id === selectedConversationId.value)
  ) {
    selectedConversationId.value = null;
    selectedTurnId.value = null;
  }
}

function selectConversation(conversation: LogConversation) {
  selectedConversationId.value = conversation.id;
  selectedTurnId.value = null;
}

function clearLogsScopeFilter() {
  nav.clearLogsFilter();
}

function openScopedSession() {
  const sessionId = scopedSessionId.value;
  if (!sessionId) return;
  nav.openSessions(sessionId);
}

function syncSelectionToScopeFilter() {
  const filter = logsScopeFilter.value;
  if (!filter) {
    return;
  }
  const matches = filteredConversations.value;
  if (!matches.length) {
    selectedConversationId.value = null;
    selectedTurnId.value = null;
    return;
  }
  if (
    selectedConversationId.value &&
    matches.some((item) => item.id === selectedConversationId.value)
  ) {
    return;
  }
  selectedConversationId.value = matches[0].id;
  selectedTurnId.value = null;
}

watch(logsScopeFilter, () => {
  syncSelectionToScopeFilter();
});

watch(filteredConversations, () => {
  syncSelectionToScopeFilter();
});

onMounted(async () => {
  await refresh();
  await listen("gateway:request_completed", () => {
    void refresh();
  });
});

defineExpose({ refresh });
</script>

<template>
  <div class="logs-page">
    <div v-if="hasLogsScopeFilter" class="panel logs-scope-banner">
      <div class="logs-scope-copy">
        <span class="logs-scope-label">{{ logsScopeSourceLabel }}</span>
        <span class="logs-scope-text">{{ logsScopeFilterLabel }}</span>
      </div>
      <div class="logs-scope-actions">
        <button
          v-if="scopedSessionId"
          type="button"
          class="btn btn-ghost btn-sm"
          @click="openScopedSession"
        >
          查看会话
        </button>
        <button type="button" class="btn btn-ghost btn-sm" @click="clearLogsScopeFilter">
          清除筛选
        </button>
      </div>
    </div>

    <div v-if="conversations.length" class="panel logs-toolbar">
      <div class="toolbar-row toolbar-row-type">
        <span class="toolbar-label">类型</span>
        <div class="toolbar-controls">
          <div class="filter-tabs">
            <button
              type="button"
              class="filter-tab"
              :class="{ active: turnTypeFilter === 'all' }"
              @click="turnTypeFilter = 'all'"
            >
              全部
            </button>
            <button
              type="button"
              class="filter-tab"
              :class="{ active: turnTypeFilter === 'multi' }"
              @click="turnTypeFilter = 'multi'"
            >
              多轮
            </button>
            <button
              type="button"
              class="filter-tab"
              :class="{ active: turnTypeFilter === 'single' }"
              @click="turnTypeFilter = 'single'"
            >
              单轮
            </button>
          </div>
        </div>
      </div>

      <div
        v-if="providerOptions.length || modelOptions.length"
        class="toolbar-row toolbar-divider toolbar-row-provider"
      >
        <span class="toolbar-label">{{ providerOptions.length ? "Provider" : "模型" }}</span>
        <div class="toolbar-controls">
          <NSelect
            v-if="providerOptions.length"
            v-model:value="selectedProviderId"
            :options="providerOptions"
            placeholder="全部 Provider"
            clearable
            filterable
            size="small"
            class="provider-select"
          />
          <NSelect
            v-if="modelOptions.length"
            v-model:value="selectedModel"
            :options="modelOptions"
            placeholder="全部模型"
            clearable
            filterable
            size="small"
            class="model-select"
          />
        </div>
      </div>
    </div>

    <div class="panel logs-shell">
      <div v-if="conversations.length" class="logs-layout">
        <aside class="logs-conversations">
          <div class="column-title">
            对话
            <span class="column-subtitle">
              {{ filteredConversations.length }}
              <template v-if="hasActiveFilters">/ {{ conversations.length }}</template>
            </span>
          </div>

          <div v-if="filteredConversations.length" class="conversation-list">
            <LogConversationListItem
              v-for="conversation in filteredConversations"
              :key="conversation.id"
              :conversation="conversation"
              :active="selectedConversationId === conversation.id"
              :provider-name="
                latestTurn(conversation).provider_id
                  ? providerLabel(latestTurn(conversation).provider_id)
                  : null
              "
              @click="selectConversation(conversation)"
            />
          </div>
          <div v-else class="filter-empty">无匹配</div>

          <div v-if="totalPages > 1" class="pagination-bar">
            <div class="pagination-info">
              对话 {{ pageStart }}–{{ pageEnd }} / {{ totalConversations }}
            </div>
            <div class="pagination-controls">
              <button
                type="button"
                class="page-btn"
                :disabled="page <= 1"
                @click="goToPage(page - 1)"
              >
                ‹
              </button>
              <span class="page-indicator">{{ page }} / {{ totalPages }}</span>
              <button
                type="button"
                class="page-btn"
                :disabled="page >= totalPages"
                @click="goToPage(page + 1)"
              >
                ›
              </button>
            </div>
            <NSelect
              :value="pageSize"
              :options="pageSizeOptions"
              size="tiny"
              class="page-size-select"
              @update:value="changePageSize"
            />
          </div>
        </aside>

        <section class="logs-main">
          <LogConversationPanel
            v-model:selected-turn-id="selectedTurnId"
            :conversation="selectedConversation"
          />
        </section>
      </div>

      <div v-else class="empty">暂无日志</div>
    </div>
  </div>
</template>

<style scoped>
.logs-page {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  gap: 0;
}

.logs-scope-banner {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 12px;
  padding: 10px 14px;
}

.logs-scope-copy {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.logs-scope-actions {
  display: flex;
  align-items: center;
  gap: 6px;
  flex-shrink: 0;
}

.logs-scope-label {
  font-size: 0.72rem;
  font-weight: 500;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--text-dim);
}

.logs-scope-text {
  font-size: 0.88rem;
  color: var(--text);
  word-break: break-all;
}

.logs-toolbar {
  flex-shrink: 0;
  display: flex;
  flex-direction: column;
  gap: 10px;
  margin-bottom: 16px;
  padding-top: 12px;
  padding-bottom: 12px;
}

.logs-shell {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.logs-layout {
  display: grid;
  grid-template-columns: minmax(200px, 30%) minmax(0, 1fr);
  gap: 16px;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.logs-conversations,
.logs-main {
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg-elevated);
  min-height: 0;
  display: flex;
  flex-direction: column;
  overflow: hidden;
}

.column-title {
  padding: 12px 14px;
  font-size: 0.78rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--text-dim);
  border-bottom: 1px solid var(--border-subtle);
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
}

.column-subtitle {
  font-size: 0.72rem;
  font-weight: 500;
  text-transform: none;
  letter-spacing: normal;
  color: var(--text-muted);
}

.toolbar-row {
  display: flex;
  flex-direction: row;
  flex-wrap: wrap;
  gap: 10px 12px;
  align-items: center;
}

.toolbar-row-type {
  flex-direction: row;
  align-items: center;
}

.toolbar-row-type .toolbar-controls {
  flex-wrap: nowrap;
}

.toolbar-row-type .filter-tabs {
  flex-wrap: nowrap;
}

.toolbar-divider {
  padding-top: 10px;
  border-top: 1px solid var(--border);
}

.logs-toolbar .toolbar-label {
  flex: 0 0 auto;
  width: auto;
  min-width: max-content;
  padding-top: 0;
  font-size: 0.78rem;
  font-weight: 500;
  letter-spacing: 0.02em;
  color: var(--text-dim);
  white-space: nowrap;
  line-height: 1.2;
  writing-mode: horizontal-tb;
}

.toolbar-controls {
  display: flex;
  flex: 1;
  flex-wrap: wrap;
  gap: 10px 12px;
  align-items: center;
  min-width: 0;
}

.filter-tabs {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}

.filter-tab {
  display: inline-flex;
  align-items: center;
  gap: 6px;
  border: 1px solid var(--border);
  background: var(--bg-elevated);
  color: var(--text-muted);
  border-radius: 999px;
  padding: 5px 12px;
  font-size: 0.82rem;
  cursor: pointer;
  transition:
    background 0.15s ease,
    color 0.15s ease,
    border-color 0.15s ease;
}

.filter-tab:hover {
  color: var(--text);
  border-color: color-mix(in srgb, var(--accent) 35%, var(--border));
}

.filter-tab.active {
  background: color-mix(in srgb, var(--accent) 16%, var(--bg-elevated));
  border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  color: var(--text);
}

.provider-select,
.model-select {
  flex: 1 1 150px;
  min-width: 120px;
  max-width: 240px;
}

.conversation-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.filter-empty {
  flex: 1;
  min-height: 0;
  display: grid;
  place-items: center;
  padding: 24px 16px;
  text-align: center;
  font-size: 13px;
  color: var(--text-muted);
}

.logs-main :deep(.conversation-panel),
.logs-main :deep(.empty-column) {
  flex: 1;
  min-height: 0;
}

@media (min-width: 900px) {
  .logs-toolbar {
    flex-direction: row;
    align-items: center;
    flex-wrap: nowrap;
    gap: 0;
  }

  .toolbar-row {
    flex-direction: row;
    flex-wrap: nowrap;
    align-items: center;
  }

  .logs-toolbar .toolbar-label {
    padding-top: 0;
  }

  .toolbar-row-type {
    flex: 0 0 auto;
  }

  .toolbar-row-provider {
    flex: 1;
    min-width: 0;
  }

  .toolbar-row-provider .toolbar-controls {
    flex-wrap: wrap;
    align-items: center;
  }

  .toolbar-divider {
    padding-top: 0;
    padding-left: 16px;
    border-top: none;
    border-left: 1px solid var(--border);
  }
}

@media (max-width: 899px) {
  .toolbar-row-type .toolbar-controls,
  .toolbar-row-type .filter-tabs {
    flex-wrap: wrap;
  }
}

.pagination-bar {
  flex-shrink: 0;
  display: flex;
  align-items: center;
  gap: 10px;
  padding: 8px 10px;
  border-top: 1px solid var(--border-subtle);
  font-size: 0.72rem;
  color: var(--text-muted);
}

.pagination-info {
  flex: 1;
  white-space: nowrap;
}

.pagination-controls {
  display: flex;
  align-items: center;
  gap: 4px;
}

.page-btn {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 24px;
  height: 24px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--bg-elevated);
  color: var(--text-muted);
  font-size: 0.82rem;
  cursor: pointer;
  transition: background 0.15s ease, color 0.15s ease;
}

.page-btn:hover:not(:disabled) {
  background: color-mix(in srgb, var(--accent) 12%, var(--bg-elevated));
  color: var(--text);
}

.page-btn:disabled {
  opacity: 0.35;
  cursor: not-allowed;
}

.page-indicator {
  min-width: 36px;
  text-align: center;
  font-variant-numeric: tabular-nums;
}

.page-size-select {
  flex: 0 0 90px;
  width: 90px;
}

@media (max-width: 960px) {
  .logs-page {
    flex: none;
  }

  .logs-shell {
    overflow: visible;
  }

  .logs-layout {
    grid-template-columns: 1fr;
    overflow: visible;
  }

  .logs-conversations {
    max-height: 420px;
  }

  .provider-select,
  .model-select {
    flex: 1 1 100%;
    width: 100%;
    max-width: none;
  }

  .page-size-select {
    flex: 1;
    width: 100%;
  }
}
</style>
