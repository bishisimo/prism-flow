<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import { formatCost, formatTokens } from "../components/usage/chartUtils";
import { useNavigation } from "../composables/useNavigation";
import type {
  ClientSessionOverview,
  SessionActivityStatus,
  SessionConversationOverview,
} from "../types";

type StatusFilter = "all" | SessionActivityStatus;

const nav = useNavigation();
const sessions = ref<ClientSessionOverview[]>([]);
const loading = ref(false);
const selectedId = ref<string | null>(null);
const statusFilter = ref<StatusFilter>("all");
const clientFilter = ref("");
const copied = ref(false);

const selectedSession = computed(
  () => sessions.value.find((session) => session.session_id === selectedId.value) ?? null,
);

const clientOptions = computed(() => {
  const set = new Set<string>();
  for (const session of sessions.value) {
    if (session.client?.trim()) set.add(session.client.trim());
  }
  return [...set].sort((a, b) => a.localeCompare(b, "zh-CN"));
});

const filteredSessions = computed(() =>
  sessions.value.filter((session) => {
    if (statusFilter.value !== "all" && session.status !== statusFilter.value) return false;
    if (clientFilter.value && session.client !== clientFilter.value) return false;
    return true;
  }),
);

async function refresh() {
  loading.value = true;
  try {
    sessions.value = await api.listClientSessionOverviews(200);
    const stillVisible = filteredSessions.value.some((s) => s.session_id === selectedId.value);
    if (!stillVisible) {
      selectedId.value = filteredSessions.value[0]?.session_id ?? null;
    } else if (!selectedId.value && filteredSessions.value.length) {
      selectedId.value = filteredSessions.value[0].session_id;
    }
  } catch (err) {
    console.error("Failed to load sessions:", err);
  } finally {
    loading.value = false;
  }
}

function selectSession(sessionId: string) {
  selectedId.value = sessionId;
}

function sessionTitle(session: ClientSessionOverview) {
  return session.project_label ?? `${session.client ?? "client"} · ${session.session_id.slice(0, 8)}`;
}

function shortSessionId(id: string) {
  if (id.length <= 14) return id;
  return `${id.slice(0, 8)}…${id.slice(-4)}`;
}

function formatSeenAt(value: string | null | undefined) {
  if (!value) return "—";
  const date = new Date(value);
  if (Number.isNaN(date.getTime())) return value;
  return date.toLocaleString(undefined, {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function formatContextPercent(value: number | null | undefined) {
  if (value == null) return "—";
  return `${value.toFixed(1)}%`;
}

function statusLabel(status: SessionActivityStatus) {
  if (status === "active") return "活跃";
  if (status === "idle") return "空闲";
  return "归档";
}

function statusClass(status: SessionActivityStatus) {
  return `status-pill status-${status}`;
}

function openSessionLogs() {
  if (!selectedSession.value) return;
  nav.openLogs({
    client_session_id: selectedSession.value.session_id,
    label: sessionTitle(selectedSession.value),
    source: "sessions",
  });
}

function openConversationLogs(conversation: SessionConversationOverview) {
  if (!selectedSession.value) return;
  nav.openLogs({
    conversation_key: conversation.conversation_key,
    label: conversation.summary || conversation.model || conversation.conversation_key,
    source: "sessions",
  });
}

async function copySessionId() {
  if (!selectedSession.value) return;
  try {
    await navigator.clipboard.writeText(selectedSession.value.session_id);
    copied.value = true;
    window.setTimeout(() => {
      copied.value = false;
    }, 1200);
  } catch {
    // ignore
  }
}

watch(
  () => nav.sessionFocusId.value,
  (sessionId) => {
    if (sessionId) selectedId.value = sessionId;
  },
  { immediate: true },
);

watch([statusFilter, clientFilter], () => {
  if (
    selectedId.value &&
    !filteredSessions.value.some((s) => s.session_id === selectedId.value)
  ) {
    selectedId.value = filteredSessions.value[0]?.session_id ?? null;
  }
});

onMounted(async () => {
  await refresh();
  if (nav.sessionFocusId.value) {
    selectedId.value = nav.sessionFocusId.value;
  }
  await listen("gateway:request_completed", () => {
    void refresh();
  });
});
</script>

<template>
  <div class="sessions-page">
    <div v-if="loading && !sessions.length" class="panel sessions-empty">加载中…</div>
    <div v-else-if="!sessions.length" class="panel sessions-empty">
      暂无会话记录。通过 Gateway 代理 Claude Code 或 Codex 发起请求后会自动采集。
    </div>

    <div v-else class="sessions-layout">
      <aside class="panel sessions-list">
        <div class="sessions-list-head">
          <div class="panel-title sessions-list-title">会话 · {{ filteredSessions.length }}</div>
          <div class="sessions-filters">
            <select v-model="statusFilter" class="filter-select">
              <option value="all">全部状态</option>
              <option value="active">活跃</option>
              <option value="idle">空闲</option>
              <option value="archived">归档</option>
            </select>
            <select v-model="clientFilter" class="filter-select">
              <option value="">全部 Client</option>
              <option v-for="client in clientOptions" :key="client" :value="client">
                {{ client }}
              </option>
            </select>
          </div>
        </div>

        <div v-if="!filteredSessions.length" class="sessions-filter-empty">当前筛选无匹配会话</div>
        <div v-else class="sessions-list-scroll">
          <button
            v-for="session in filteredSessions"
            :key="session.session_id"
            type="button"
            class="session-item"
            :class="{ active: session.session_id === selectedId }"
            @click="selectSession(session.session_id)"
          >
            <div class="session-item-head">
              <span class="session-title">{{ sessionTitle(session) }}</span>
              <span :class="statusClass(session.status)">{{ statusLabel(session.status) }}</span>
            </div>
            <div class="session-item-sub">
              <span class="mono">{{ shortSessionId(session.session_id) }}</span>
              <span>{{ session.model ?? "—" }}</span>
            </div>
            <div class="session-item-bar">
              <div
                class="session-item-bar-fill"
                :style="{ width: (session.context_usage_percent ?? 0) + '%' }"
              />
            </div>
            <div class="session-item-meta">
              <span>{{ session.request_count }} 请求 · {{ formatTokens(session.total_tokens) }}</span>
              <span class="muted">{{ formatSeenAt(session.last_seen_at) }}</span>
            </div>
          </button>
        </div>
      </aside>

      <section v-if="selectedSession" class="sessions-detail">
        <div class="panel detail-panel">
          <div class="detail-accent-bar" />
          <div class="detail-head">
            <div class="detail-head-left">
              <div class="detail-eyebrow">
                <span :class="statusClass(selectedSession.status)">
                  <span class="status-dot" />{{ statusLabel(selectedSession.status) }}
                </span>
                <span class="detail-eyebrow-sep">·</span>
                <span>{{ selectedSession.client ?? "—" }}</span>
              </div>
              <h2 class="detail-title">{{ sessionTitle(selectedSession) }}</h2>
              <div class="detail-id-row">
                <code class="mono detail-id">{{ selectedSession.session_id }}</code>
                <button type="button" class="btn btn-sm btn-ghost" @click="copySessionId">
                  {{ copied ? "已复制" : "复制 ID" }}
                </button>
              </div>
              <div class="detail-meta-row">
                <span>{{ selectedSession.provider_name ?? selectedSession.provider_id ?? "—" }}</span>
                <span class="detail-meta-sep">·</span>
                <span>{{ selectedSession.model ?? "—" }}</span>
                <span class="detail-meta-sep">·</span>
                <span>最近 {{ formatSeenAt(selectedSession.last_seen_at) }}</span>
              </div>
            </div>
            <button type="button" class="btn btn-sm btn-primary session-logs-btn" @click="openSessionLogs">
              查看全部请求 →
            </button>
          </div>

          <div class="metrics-grid">
            <div class="metric-card metric-accent">
              <div class="metric-card-body">
                <div class="metric-val">{{ formatContextPercent(selectedSession.context_usage_percent) }}</div>
                <div class="metric-label">上下文占用</div>
              </div>
            </div>
            <div class="metric-card">
              <div class="metric-card-body">
                <div class="metric-val">{{ selectedSession.conversation_count }}</div>
                <div class="metric-label">对话</div>
              </div>
            </div>
            <div class="metric-card">
              <div class="metric-card-body">
                <div class="metric-val">{{ selectedSession.request_count }}</div>
                <div class="metric-label">请求</div>
              </div>
            </div>
            <div class="metric-card metric-cost">
              <div class="metric-card-body">
                <div class="metric-val">{{ formatCost(selectedSession.estimated_cost_usd) }}</div>
                <div class="metric-label">预估花费</div>
              </div>
            </div>
            <div class="metric-card">
              <div class="metric-card-body">
                <div class="metric-val">{{ formatTokens(selectedSession.total_tokens) }}</div>
                <div class="metric-label">总 Token</div>
              </div>
            </div>
            <div class="metric-card">
              <div class="metric-card-body">
                <div class="metric-val">{{ formatTokens(selectedSession.cache_read_tokens) }}</div>
                <div class="metric-label">缓存读取</div>
              </div>
            </div>
          </div>
        </div>

        <div class="panel conversations-panel">
          <div class="panel-title conversations-title">
            对话
            <span class="conversations-count">{{ selectedSession.conversations.length }}</span>
          </div>
          <div v-if="!selectedSession.conversations.length" class="conversations-empty">
            暂无对话记录
          </div>
          <div v-else class="conversation-list">
            <button
              v-for="conversation in selectedSession.conversations"
              :key="conversation.conversation_key"
              type="button"
              class="conversation-row"
              @click="openConversationLogs(conversation)"
            >
              <div class="conversation-row-main">
                <div class="conversation-summary">
                  {{ conversation.summary || conversation.model || "未命名对话" }}
                </div>
                <div class="conversation-row-meta">
                  <span>{{ conversation.model ?? "—" }}</span>
                  <span>·</span>
                  <span>{{ conversation.turn_count }} 轮</span>
                  <span>·</span>
                  <span>{{ formatTokens(conversation.total_tokens) }}</span>
                </div>
              </div>
              <div class="conversation-row-aside">
                <span class="muted">{{ formatSeenAt(conversation.last_seen_at) }}</span>
                <span class="conversation-arrow">→</span>
              </div>
            </button>
          </div>
        </div>
      </section>
    </div>
  </div>
</template>

<style scoped>
.sessions-page {
  display: flex;
  flex: 1;
  flex-direction: column;
  gap: 16px;
  min-height: 0;
  overflow: hidden;
}

.sessions-empty,
.sessions-filter-empty,
.conversations-empty {
  color: var(--text-muted);
  font-size: 0.88rem;
}

.sessions-filter-empty,
.conversations-empty {
  padding: 16px 4px;
}

.sessions-layout {
  display: grid;
  grid-template-columns: minmax(240px, 300px) minmax(0, 1fr);
  gap: 16px;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.sessions-list {
  display: flex;
  flex-direction: column;
  min-height: 0;
  overflow: hidden;
  margin-bottom: 0;
}

.sessions-list-head {
  flex-shrink: 0;
  margin-bottom: 12px;
}

.sessions-list-title {
  margin-bottom: 10px;
}

.sessions-filters {
  display: grid;
  grid-template-columns: 1fr 1fr;
  gap: 8px;
}

.filter-select {
  width: 100%;
  min-width: 0;
  font-size: 0.78rem;
}

.sessions-list-scroll {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding-right: 4px;
  margin-right: -4px;
}

.session-item {
  width: 100%;
  text-align: left;
  padding: 12px 14px;
  margin-bottom: 6px;
  border: 1px solid var(--border-subtle);
  border-left: 3px solid transparent;
  border-radius: var(--radius-sm);
  background: transparent;
  cursor: pointer;
  transition:
    border-color var(--transition),
    background var(--transition),
    box-shadow var(--transition);
}

.session-item:hover {
  border-color: color-mix(in srgb, var(--accent) 30%, var(--border));
  border-left-color: color-mix(in srgb, var(--accent) 30%, var(--border));
  background: color-mix(in srgb, var(--accent) 4%, transparent);
}

.session-item.active {
  border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  border-left-color: var(--accent);
  background: color-mix(in srgb, var(--accent) 8%, transparent);
  box-shadow: 0 0 0 1px color-mix(in srgb, var(--accent) 12%, transparent);
}

.session-item-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.session-title {
  font-weight: 600;
  color: var(--text);
  font-size: 0.88rem;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.session-item-sub {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: 6px;
  font-size: 0.72rem;
  color: var(--text-dim);
}

.session-item-bar {
  height: 3px;
  margin-top: 10px;
  border-radius: 2px;
  background: color-mix(in srgb, var(--accent) 10%, var(--border-subtle));
  overflow: hidden;
}

.session-item-bar-fill {
  height: 100%;
  border-radius: 2px;
  background: linear-gradient(90deg, var(--accent-muted), var(--accent));
  transition: width 0.4s ease;
}

.session-item-meta {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: 8px;
  font-size: 0.76rem;
  color: var(--text-muted);
}

.muted {
  color: var(--text-dim);
}

.mono {
  font-family: var(--mono);
}

.sessions-detail {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
}

.detail-panel,
.conversations-panel {
  position: relative;
  overflow: hidden;
}

.detail-accent-bar {
  position: absolute;
  top: 0;
  left: 0;
  right: 0;
  height: 3px;
  background: var(--gradient-brand);
}

.detail-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 18px;
}

.detail-eyebrow {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 8px;
  font-size: 0.78rem;
  color: var(--text-muted);
}

.detail-eyebrow-sep,
.detail-meta-sep {
  color: var(--border);
}

.detail-title {
  margin: 0;
  font-size: 1.25rem;
  font-weight: 700;
  letter-spacing: -0.02em;
  line-height: 1.3;
}

.detail-id-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 8px;
}

.detail-id {
  font-size: 0.72rem;
  color: var(--text-dim);
  max-width: min(420px, 60vw);
  overflow: hidden;
  text-overflow: ellipsis;
  white-space: nowrap;
}

.detail-meta-row {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-top: 10px;
  font-size: 0.78rem;
  color: var(--text-muted);
}

.session-logs-btn {
  flex-shrink: 0;
}

.metrics-grid {
  display: grid;
  grid-template-columns: repeat(3, minmax(0, 1fr));
  gap: 10px;
}

.metric-card {
  padding: 12px 14px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: var(--bg);
}

.metric-card.metric-accent {
  border-color: color-mix(in srgb, var(--accent) 28%, var(--border));
  background: color-mix(in srgb, var(--accent) 6%, var(--bg));
}

.metric-card.metric-cost {
  border-color: color-mix(in srgb, var(--amber) 28%, var(--border));
  background: color-mix(in srgb, var(--amber) 6%, var(--bg));
}

.metric-val {
  font-size: 1.05rem;
  font-weight: 700;
  color: var(--text);
  letter-spacing: -0.02em;
}

.metric-label {
  margin-top: 4px;
  font-size: 0.72rem;
  color: var(--text-dim);
}

.conversations-title {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 12px;
}

.conversations-count {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  min-width: 22px;
  height: 22px;
  padding: 0 6px;
  border-radius: 999px;
  font-size: 0.72rem;
  color: var(--accent);
  background: var(--accent-soft);
}

.conversation-list {
  display: grid;
  gap: 8px;
}

.conversation-row {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  width: 100%;
  text-align: left;
  padding: 12px 14px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  background: var(--bg);
  cursor: pointer;
  transition:
    border-color var(--transition),
    background var(--transition);
}

.conversation-row:hover {
  border-color: color-mix(in srgb, var(--accent) 35%, var(--border));
  background: color-mix(in srgb, var(--accent) 5%, var(--bg));
}

.conversation-summary {
  font-size: 0.88rem;
  font-weight: 550;
  color: var(--text);
  line-height: 1.4;
  display: -webkit-box;
  -webkit-line-clamp: 2;
  -webkit-box-orient: vertical;
  overflow: hidden;
}

.conversation-row-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
  margin-top: 6px;
  font-size: 0.74rem;
  color: var(--text-dim);
}

.conversation-row-aside {
  display: flex;
  align-items: center;
  gap: 8px;
  flex-shrink: 0;
  font-size: 0.74rem;
}

.conversation-arrow {
  color: var(--accent);
}

.status-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 0.72rem;
  font-weight: 600;
}

.status-dot {
  width: 6px;
  height: 6px;
  border-radius: 50%;
  background: currentColor;
}

.status-active {
  color: var(--green);
  background: var(--green-soft);
}

.status-idle {
  color: var(--amber);
  background: var(--amber-soft);
}

.status-archived {
  color: var(--text-dim);
  background: color-mix(in srgb, var(--text-dim) 12%, transparent);
}

@media (max-width: 900px) {
  .sessions-layout {
    grid-template-columns: 1fr;
  }

  .sessions-list {
    max-height: 320px;
  }

  .metrics-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>
