<script setup lang="ts">
import { computed, onMounted, ref, watch } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import { formatCost, formatTokens } from "../components/usage/chartUtils";
import { useNavigation } from "../composables/useNavigation";
import type { ClientSessionOverview, SessionActivityStatus } from "../types";

const nav = useNavigation();
const sessions = ref<ClientSessionOverview[]>([]);
const loading = ref(false);
const selectedId = ref<string | null>(null);

const selectedSession = computed(() =>
  sessions.value.find((session) => session.session_id === selectedId.value) ?? null,
);

async function refresh() {
  loading.value = true;
  try {
    sessions.value = await api.listClientSessionOverviews(200);
    if (selectedId.value && !sessions.value.some((s) => s.session_id === selectedId.value)) {
      selectedId.value = sessions.value[0]?.session_id ?? null;
    } else if (!selectedId.value && sessions.value.length) {
      selectedId.value = sessions.value[0].session_id;
    }
  } finally {
    loading.value = false;
  }
}

function selectSession(sessionId: string) {
  selectedId.value = sessionId;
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
    label: selectedSession.value.project_label ?? selectedSession.value.session_id,
  });
}

function openConversationLogs(conversationKey: string, summary: string) {
  nav.openLogs({
    conversation_key: conversationKey,
    label: summary,
  });
}

watch(
  () => nav.sessionFocusId.value,
  (sessionId) => {
    if (sessionId) {
      selectedId.value = sessionId;
    }
  },
  { immediate: true },
);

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
      暂无 Session 记录。通过 Gateway 代理 Claude Code 或 Codex 发起请求后会自动采集。
    </div>

    <div v-else class="sessions-layout">
      <aside class="panel sessions-list">
        <div class="panel-title sessions-list-title">Session 列表 · {{ sessions.length }}</div>
        <div class="sessions-list-scroll">
          <button
            v-for="session in sessions"
            :key="session.session_id"
            type="button"
            class="session-item"
            :class="{ active: session.session_id === selectedId }"
            @click="selectSession(session.session_id)"
          >
            <div class="session-item-head">
              <span class="session-project">
                {{ session.project_label ?? "未知项目" }}
              </span>
              <span :class="statusClass(session.status)">{{ statusLabel(session.status) }}</span>
            </div>
            <div class="session-item-meta">
              <span>{{ session.client ?? "—" }}</span>
              <span>{{ formatContextPercent(session.context_usage_percent) }}</span>
            </div>
            <div class="session-item-sub">
              {{ session.model ?? "—" }} · {{ formatTokens(session.total_tokens) }} tokens
            </div>
            <div class="session-item-sub muted">{{ formatSeenAt(session.last_seen_at) }}</div>
          </button>
        </div>
      </aside>

      <section v-if="selectedSession" class="sessions-detail">
        <div class="panel">
          <div class="detail-head">
            <div>
              <div class="panel-title">Session 详情</div>
              <h2 class="detail-title">
                {{ selectedSession.project_label ?? "未知项目" }}
              </h2>
              <div class="detail-sub mono">{{ selectedSession.session_id }}</div>
            </div>
            <div class="detail-actions">
              <span :class="statusClass(selectedSession.status)">
                {{ statusLabel(selectedSession.status) }}
              </span>
              <button type="button" class="btn btn-sm session-logs-btn" @click="openSessionLogs">
                查看请求日志
              </button>
            </div>
          </div>

          <div class="grid-3 detail-metrics">
            <div class="metric">
              <div class="metric-val">{{ formatContextPercent(selectedSession.context_usage_percent) }}</div>
              <div class="metric-label">上下文占用（估算）</div>
            </div>
            <div class="metric">
              <div class="metric-val">{{ selectedSession.model ?? "—" }}</div>
              <div class="metric-label">最近模型</div>
            </div>
            <div class="metric">
              <div class="metric-val">{{ selectedSession.conversation_count }}</div>
              <div class="metric-label">对话数</div>
            </div>
            <div class="metric">
              <div class="metric-val">{{ selectedSession.request_count }}</div>
              <div class="metric-label">请求数</div>
            </div>
            <div class="metric">
              <div class="metric-val">{{ formatTokens(selectedSession.input_tokens) }}</div>
              <div class="metric-label">输入 Token</div>
            </div>
            <div class="metric">
              <div class="metric-val">{{ formatTokens(selectedSession.output_tokens) }}</div>
              <div class="metric-label">输出 Token</div>
            </div>
          </div>

          <dl class="detail-grid">
            <div>
              <dt>项目路径</dt>
              <dd :title="selectedSession.workspace ?? undefined">
                {{ selectedSession.workspace ?? "—" }}
              </dd>
            </div>
            <div>
              <dt>Client</dt>
              <dd>{{ selectedSession.client ?? "—" }}</dd>
            </div>
            <div>
              <dt>Provider</dt>
              <dd>{{ selectedSession.provider_name ?? selectedSession.provider_id ?? "—" }}</dd>
            </div>
            <div>
              <dt>Profile</dt>
              <dd>{{ selectedSession.profile_id ?? "—" }}</dd>
            </div>
            <div>
              <dt>开始时间</dt>
              <dd>{{ formatSeenAt(selectedSession.started_at) }}</dd>
            </div>
            <div>
              <dt>最近活跃</dt>
              <dd>{{ formatSeenAt(selectedSession.last_seen_at) }}</dd>
            </div>
            <div>
              <dt>总 Token</dt>
              <dd>{{ formatTokens(selectedSession.total_tokens) }}</dd>
            </div>
            <div>
              <dt>预估花费</dt>
              <dd>{{ formatCost(selectedSession.estimated_cost_usd) }}</dd>
            </div>
          </dl>
        </div>

        <div class="panel">
          <div class="panel-title">对话 · {{ selectedSession.conversations.length }}</div>
          <div v-if="!selectedSession.conversations.length" class="sessions-empty-inline">
            该 Session 下暂无对话记录。
          </div>
          <div v-else class="usage-table-wrap">
            <table class="usage-table">
              <thead>
                <tr>
                  <th>总结</th>
                  <th>轮次</th>
                  <th>模型</th>
                  <th>上下文</th>
                  <th>输入</th>
                  <th>输出</th>
                  <th>最近活跃</th>
                </tr>
              </thead>
              <tbody>
                <tr
                  v-for="conversation in selectedSession.conversations"
                  :key="conversation.conversation_key"
                  class="usage-table-row clickable"
                  @click="openConversationLogs(conversation.conversation_key, conversation.summary)"
                >
                  <td>
                    <div class="usage-table-primary">{{ conversation.summary }}</div>
                    <div class="usage-table-sub mono">{{ conversation.conversation_key }}</div>
                  </td>
                  <td>{{ conversation.turn_count }}</td>
                  <td>{{ conversation.model ?? "—" }}</td>
                  <td>{{ formatContextPercent(conversation.context_usage_percent) }}</td>
                  <td>{{ formatTokens(conversation.input_tokens) }}</td>
                  <td>{{ formatTokens(conversation.output_tokens) }}</td>
                  <td>{{ formatSeenAt(conversation.last_seen_at) }}</td>
                </tr>
              </tbody>
            </table>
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
.sessions-empty-inline {
  color: var(--text-muted);
  font-size: 0.88rem;
}

.sessions-empty {
  flex-shrink: 0;
}

.sessions-layout {
  display: grid;
  grid-template-columns: minmax(260px, 320px) minmax(0, 1fr);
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

.sessions-list-title {
  flex-shrink: 0;
  margin-bottom: 12px;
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
  margin-bottom: 8px;
  border: 1px solid var(--border-subtle);
  border-radius: calc(var(--radius) - 2px);
  background: transparent;
  cursor: pointer;
  transition:
    border-color var(--transition),
    background var(--transition);
}

.session-item:hover {
  border-color: color-mix(in srgb, var(--accent) 35%, var(--border));
  background: color-mix(in srgb, var(--accent) 6%, transparent);
}

.session-item.active {
  border-color: color-mix(in srgb, var(--accent) 55%, var(--border));
  background: color-mix(in srgb, var(--accent) 10%, transparent);
}

.session-item-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
}

.session-project {
  font-weight: 600;
  color: var(--text);
  font-size: 0.9rem;
}

.session-item-meta,
.session-item-sub {
  display: flex;
  justify-content: space-between;
  gap: 8px;
  margin-top: 6px;
  font-size: 0.78rem;
  color: var(--text-muted);
}

.session-item-sub.muted {
  margin-top: 4px;
  font-size: 0.72rem;
  color: var(--text-dim);
}

.sessions-detail {
  display: flex;
  flex-direction: column;
  gap: 16px;
  min-width: 0;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding-right: 4px;
  margin-right: -4px;
}

.detail-head {
  display: flex;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 16px;
}

.detail-title {
  margin: 4px 0 0;
  font-size: 1.25rem;
  font-weight: 700;
  letter-spacing: -0.02em;
}

.detail-sub {
  margin-top: 6px;
  font-size: 0.76rem;
  color: var(--text-dim);
  word-break: break-all;
}

.detail-actions {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  gap: 10px;
  flex-shrink: 0;
}

.session-logs-btn {
  border-color: color-mix(in srgb, var(--accent) 38%, var(--border));
  background: color-mix(in srgb, var(--accent) 10%, var(--bg-elevated));
  color: var(--accent);
  box-shadow: none;
}

.session-logs-btn:hover:not(:disabled) {
  border-color: color-mix(in srgb, var(--accent) 58%, var(--border));
  background: color-mix(in srgb, var(--accent) 16%, var(--bg-elevated));
  color: var(--accent);
  box-shadow: 0 1px 6px color-mix(in srgb, var(--accent) 18%, transparent);
}

.detail-metrics {
  margin-bottom: 16px;
}

.detail-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 12px 20px;
  margin: 0;
}

.detail-grid dt {
  font-size: 0.72rem;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--text-dim);
}

.detail-grid dd {
  margin: 4px 0 0;
  font-size: 0.86rem;
  color: var(--text-muted);
  word-break: break-word;
}

.status-pill {
  display: inline-flex;
  align-items: center;
  padding: 2px 8px;
  border-radius: 999px;
  font-size: 0.72rem;
  font-weight: 500;
  border: 1px solid var(--border);
}

.status-active {
  color: var(--green);
  border-color: color-mix(in srgb, var(--green) 35%, var(--border));
  background: color-mix(in srgb, var(--green) 10%, transparent);
}

.status-idle {
  color: var(--amber);
  border-color: color-mix(in srgb, var(--amber) 35%, var(--border));
  background: color-mix(in srgb, var(--amber) 10%, transparent);
}

.status-archived {
  color: var(--text-dim);
}

.mono {
  font-family: var(--font-mono, ui-monospace, monospace);
}

.usage-table-wrap {
  overflow-x: auto;
}

.usage-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.84rem;
}

.usage-table th,
.usage-table td {
  padding: 10px 12px;
  border-bottom: 1px solid var(--border);
  text-align: left;
  vertical-align: top;
}

.usage-table th {
  font-size: 0.72rem;
  font-weight: 500;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--text-dim);
}

.usage-table td {
  color: var(--text-muted);
}

.usage-table-primary {
  color: var(--text);
  font-weight: 500;
}

.usage-table-sub {
  margin-top: 4px;
  font-size: 0.72rem;
  color: var(--text-dim);
  word-break: break-all;
}

.usage-table-row.clickable {
  cursor: pointer;
}

.usage-table-row.clickable:hover td {
  background: color-mix(in srgb, var(--accent) 5%, transparent);
}

@media (max-width: 960px) {
  .sessions-page {
    overflow: visible;
  }

  .sessions-layout {
    grid-template-columns: 1fr;
    overflow: visible;
  }

  .sessions-list {
    max-height: 280px;
  }

  .sessions-detail {
    overflow: visible;
  }

  .detail-grid {
    grid-template-columns: 1fr;
  }
}
</style>
