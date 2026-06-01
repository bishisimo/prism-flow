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
  } catch (err) {
    console.error("Failed to load sessions:", err);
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
              <span :class="statusClass(session.status)">
                {{ statusLabel(session.status) }}
              </span>
            </div>
            <div class="session-item-bar">
              <div class="session-item-bar-fill" :style="{ width: (session.context_usage_percent ?? 0) + '%' }"></div>
            </div>
            <div class="session-item-meta">
              <span>{{ session.client ?? "—" }}</span>
              <span class="session-item-tokens">{{ session.request_count }} req · {{ formatTokens(session.total_tokens) }}</span>
            </div>
            <div class="session-item-foot">
              <span class="session-item-model">{{ session.model ?? "—" }}</span>
              <span class="muted">{{ formatSeenAt(session.last_seen_at) }}</span>
            </div>
          </button>
        </div>
      </aside>

      <section v-if="selectedSession" class="sessions-detail">
        <div class="panel detail-panel">
          <div class="detail-accent-bar"></div>
          <div class="detail-head">
            <div class="detail-head-left">
              <div class="detail-breadcrumb">
                <span class="detail-breadcrumb-icon">◎</span>
                <span>Session</span>
                <span class="detail-breadcrumb-sep">›</span>
                <span class="mono detail-breadcrumb-id">{{ selectedSession.session_id }}</span>
              </div>
              <h2 class="detail-title">
                {{ selectedSession.project_label ?? "未知项目" }}
              </h2>
              <div class="detail-meta-row">
                <span :class="statusClass(selectedSession.status)">
                  <span class="status-dot"></span>{{ statusLabel(selectedSession.status) }}
                </span>
                <span class="detail-meta-sep">·</span>
                <span class="detail-meta-text">{{ selectedSession.client ?? "—" }}</span>
                <span class="detail-meta-sep">·</span>
                <span class="detail-meta-text">{{ selectedSession.model ?? "—" }}</span>
              </div>
            </div>
            <button type="button" class="btn btn-sm session-logs-btn" @click="openSessionLogs">
              查看请求日志 →
            </button>
          </div>

          <div class="metrics-grid">
            <div class="metric-card metric-accent">
              <div class="metric-card-icon">◔</div>
              <div class="metric-card-body">
                <div class="metric-val">{{ formatContextPercent(selectedSession.context_usage_percent) }}</div>
                <div class="metric-label">上下文占用</div>
              </div>
            </div>
            <div class="metric-card">
              <div class="metric-card-icon">◈</div>
              <div class="metric-card-body">
                <div class="metric-val">{{ selectedSession.conversation_count }}</div>
                <div class="metric-label">对话数</div>
              </div>
            </div>
            <div class="metric-card">
              <div class="metric-card-icon">↗</div>
              <div class="metric-card-body">
                <div class="metric-val">{{ selectedSession.request_count }}</div>
                <div class="metric-label">请求数</div>
              </div>
            </div>
            <div class="metric-card metric-cost">
              <div class="metric-card-icon">$</div>
              <div class="metric-card-body">
                <div class="metric-val">{{ formatCost(selectedSession.estimated_cost_usd) }}</div>
                <div class="metric-label">预估花费</div>
              </div>
            </div>
            <div class="metric-card">
              <div class="metric-card-icon">↙</div>
              <div class="metric-card-body">
                <div class="metric-val">{{ formatTokens(selectedSession.input_tokens) }}</div>
                <div class="metric-label">输入 Token</div>
              </div>
            </div>
            <div class="metric-card">
              <div class="metric-card-icon">↗</div>
              <div class="metric-card-body">
                <div class="metric-val">{{ formatTokens(selectedSession.output_tokens) }}</div>
                <div class="metric-label">输出 Token</div>
              </div>
            </div>
            <div class="metric-card">
              <div class="metric-card-icon">↓</div>
              <div class="metric-card-body">
                <div class="metric-val">{{ formatTokens(selectedSession.cache_read_tokens) }}</div>
                <div class="metric-label">缓存读取</div>
              </div>
            </div>
            <div class="metric-card">
              <div class="metric-card-icon">↑</div>
              <div class="metric-card-body">
                <div class="metric-val">{{ formatTokens(selectedSession.cache_write_tokens) }}</div>
                <div class="metric-label">缓存写入</div>
              </div>
            </div>
          </div>

          <div class="detail-info-grid">
            <div class="detail-info-item">
              <span class="detail-info-label">项目路径</span>
              <span class="detail-info-value mono" :title="selectedSession.workspace ?? undefined">
                {{ selectedSession.workspace ?? "—" }}
              </span>
            </div>
            <div class="detail-info-item">
              <span class="detail-info-label">Provider</span>
              <span class="detail-info-value">
                {{ selectedSession.provider_name ?? selectedSession.provider_id ?? "—" }}
              </span>
            </div>
            <div class="detail-info-item">
              <span class="detail-info-label">Profile</span>
              <span class="detail-info-value">
                {{ selectedSession.profile_id ?? "全局默认" }}
                <button
                  v-if="selectedSession.profile_id"
                  class="btn btn-sm"
                  style="margin-left: 8px"
                  @click="nav.openProjectEdit(selectedSession.profile_id)"
                >编辑路由</button>
              </span>
            </div>
            <div class="detail-info-item">
              <span class="detail-info-label">总 Token</span>
              <span class="detail-info-value">{{ formatTokens(selectedSession.total_tokens) }}</span>
            </div>
            <div class="detail-info-item">
              <span class="detail-info-label">开始时间</span>
              <span class="detail-info-value">{{ formatSeenAt(selectedSession.started_at) }}</span>
            </div>
            <div class="detail-info-item">
              <span class="detail-info-label">最近活跃</span>
              <span class="detail-info-value">{{ formatSeenAt(selectedSession.last_seen_at) }}</span>
            </div>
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

.sessions-empty {
  color: var(--text-muted);
  font-size: 0.88rem;
  flex-shrink: 0;
}

.sessions-layout {
  display: grid;
  grid-template-columns: minmax(220px, 280px) minmax(0, 1fr);
  gap: 16px;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

/* ── Sidebar list ─────────────────────────────── */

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

.sessions-list-scroll::-webkit-scrollbar {
  width: 4px;
}
.sessions-list-scroll::-webkit-scrollbar-thumb {
  background: var(--border);
  border-radius: 4px;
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

.session-project {
  font-weight: 600;
  color: var(--text);
  font-size: 0.88rem;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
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

.session-item-tokens {
  display: inline-flex;
  align-items: center;
  gap: 3px;
  color: var(--text-dim);
}

.session-item-foot {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-top: 6px;
  font-size: 0.72rem;
  color: var(--text-dim);
}

.session-item-model {
  max-width: 140px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.muted {
  color: var(--text-dim);
}

/* ── Detail panel ─────────────────────────────── */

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

.sessions-detail::-webkit-scrollbar {
  width: 4px;
}
.sessions-detail::-webkit-scrollbar-thumb {
  background: var(--border);
  border-radius: 4px;
}

.detail-panel {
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
  border-radius: var(--radius) var(--radius) 0 0;
}

.detail-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
  margin-bottom: 20px;
}

.detail-breadcrumb {
  display: flex;
  align-items: center;
  gap: 6px;
  font-size: 0.74rem;
  color: var(--text-dim);
  margin-bottom: 6px;
}

.detail-breadcrumb-icon {
  color: var(--accent);
  font-size: 0.82rem;
}

.detail-breadcrumb-sep {
  opacity: 0.4;
}

.detail-breadcrumb-id {
  font-size: 0.68rem;
  opacity: 0.7;
  max-width: 200px;
  white-space: nowrap;
  overflow: hidden;
  text-overflow: ellipsis;
}

.detail-title {
  margin: 0;
  font-size: 1.3rem;
  font-weight: 700;
  letter-spacing: -0.02em;
  line-height: 1.3;
}

.detail-meta-row {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-top: 10px;
  font-size: 0.78rem;
}

.detail-meta-sep {
  color: var(--border);
  font-size: 0.6rem;
}

.detail-meta-text {
  color: var(--text-muted);
}

.session-logs-btn {
  flex-shrink: 0;
  border-color: color-mix(in srgb, var(--accent) 35%, var(--border));
  background: color-mix(in srgb, var(--accent) 8%, var(--bg-elevated));
  color: var(--accent);
  box-shadow: none;
  font-size: 0.78rem;
  transition:
    background var(--transition),
    border-color var(--transition),
    box-shadow var(--transition);
}

.session-logs-btn:hover:not(:disabled) {
  border-color: color-mix(in srgb, var(--accent) 55%, var(--border));
  background: color-mix(in srgb, var(--accent) 14%, var(--bg-elevated));
  color: var(--accent-hover);
  box-shadow: 0 1px 8px color-mix(in srgb, var(--accent) 15%, transparent);
}

/* ── Metric cards ─────────────────────────────── */

.metrics-grid {
  display: grid;
  grid-template-columns: repeat(auto-fill, minmax(140px, 1fr));
  gap: 10px;
  margin-bottom: 20px;
}

.metric-card {
  display: flex;
  align-items: center;
  gap: 12px;
  padding: 14px 16px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: var(--gradient-surface);
  transition: border-color var(--transition);
}

.metric-card:hover {
  border-color: var(--border);
}

.metric-card-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 32px;
  height: 32px;
  border-radius: 8px;
  background: color-mix(in srgb, var(--accent) 10%, transparent);
  color: var(--accent);
  font-size: 0.85rem;
  flex-shrink: 0;
}

.metric-accent .metric-card-icon {
  background: color-mix(in srgb, var(--accent) 16%, transparent);
  color: var(--accent);
}

.metric-cost .metric-card-icon {
  background: color-mix(in srgb, var(--amber) 14%, transparent);
  color: var(--amber);
}

.metric-card-body {
  min-width: 0;
}

.metric-val {
  font-size: 1.05rem;
  font-weight: 700;
  color: var(--text);
  letter-spacing: -0.01em;
  line-height: 1.2;
}

.metric-label {
  font-size: 0.68rem;
  color: var(--text-dim);
  text-transform: uppercase;
  letter-spacing: 0.04em;
  margin-top: 2px;
}

/* ── Detail info grid ─────────────────────────── */

.detail-info-grid {
  display: grid;
  grid-template-columns: repeat(2, 1fr);
  gap: 1px;
  border-radius: var(--radius-sm);
  overflow: hidden;
  border: 1px solid var(--border-subtle);
}

.detail-info-item {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 12px 16px;
  background: color-mix(in srgb, var(--bg-panel) 80%, var(--bg-elevated));
}

.detail-info-label {
  font-size: 0.68rem;
  font-weight: 500;
  text-transform: uppercase;
  letter-spacing: 0.05em;
  color: var(--text-dim);
}

.detail-info-value {
  font-size: 0.84rem;
  color: var(--text-muted);
  word-break: break-word;
  line-height: 1.4;
}

/* ── Status pills ─────────────────────────────── */

.status-pill {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  padding: 2px 10px 2px 8px;
  border-radius: 999px;
  font-size: 0.72rem;
  font-weight: 500;
  border: 1px solid var(--border);
  white-space: nowrap;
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
  font-family: var(--mono, ui-monospace, monospace);
}

/* ── Responsive ───────────────────────────────── */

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

  .metrics-grid {
    grid-template-columns: repeat(2, 1fr);
  }

  .detail-info-grid {
    grid-template-columns: 1fr;
  }
}
</style>
