<script setup lang="ts">
import { computed, ref, watch } from "vue";
import { NSpin, NTag } from "naive-ui";
import { api } from "../../api";
import RequestWireView from "./RequestWireView.vue";
import LogContentTree from "../LogContentTree.vue";
import {
  conversationCostTotal,
  conversationDurationLabel,
  conversationTokenBreakdown,
  conversationTitle,
  type LogConversation,
} from "../../utils/logConversations";
import {
  extractAssistantPreview,
  extractLastUserMessage,
  truncateText,
} from "../../utils/logContentUtils";
import type { RequestLogDetailView, RequestLogEntry, RequestOutcome } from "../../types";
import {
  errorRequestId,
  formatErrorAttribution,
  humanErrorMessage,
  requestOutcomeLabel,
  requestOutcomeTagType,
} from "../../utils/errorLabels";

const props = defineProps<{
  conversation: LogConversation | null;
}>();

const selectedTurnId = defineModel<string | null>("selectedTurnId", { default: null });

const detail = ref<RequestLogDetailView | null>(null);
const detailTab = ref<"content" | "wire">("content");
let detailRequest = 0;
let previewRequest = 0;
const detailLoading = ref(false);
const detailError = ref("");
const previewCache = ref<Map<string, RequestLogDetailView>>(new Map());
const previewsLoading = ref(false);


const selectedTurn = computed(
  () => props.conversation?.turns.find((turn) => turn.id === selectedTurnId.value) ?? null,
);

const isMultiTurn = computed(() => props.conversation?.isMultiTurn ?? false);

interface TurnGroup {
  turnNumber: number;
  requests: RequestLogEntry[];
}

const turnGroups = computed<TurnGroup[]>(() => {
  if (!props.conversation) return [];
  const groups = new Map<number, RequestLogEntry[]>();
  for (const turn of props.conversation.turns) {
    const key = turn.turn_number || 1;
    const arr = groups.get(key) ?? [];
    arr.push(turn);
    groups.set(key, arr);
  }
  return Array.from(groups.entries())
    .sort(([a], [b]) => a - b)
    .map(([turnNumber, requests]) => ({ turnNumber, requests }));
});

const drawerTitle = computed(() => {
  if (!selectedTurn.value || !props.conversation) {
    return "轮次详情";
  }
  const index = props.conversation.turns.indexOf(selectedTurn.value);
  return `${turnLabel(selectedTurn.value, index, props.conversation.turns.length)} · 请求详情`;
});

watch(
  () => props.conversation?.id,
  async (conversationId) => {
    previewCache.value = new Map();
    closeDetailDrawer();
    if (!conversationId || !props.conversation) {
      return;
    }
    await loadTurnPreviews(props.conversation);
  },
  { immediate: true },
);

watch(selectedTurnId, async (turnId) => {
  if (!turnId) {
    detail.value = null;
    detailError.value = "";
    return;
  }
  await loadTurnDetail(turnId);
});

async function loadTurnPreviews(conversation: LogConversation) {
  const request = ++previewRequest;
  previewsLoading.value = true;
  try {
    const entries = await Promise.all(
      conversation.turns.map(async (turn) => {
        try {
          const detailView = await api.getRequestLogDetail(turn.id);
          return [turn.id, detailView] as const;
        } catch {
          return null;
        }
      }),
    );
    const next = new Map<string, RequestLogDetailView>();
    for (const entry of entries) {
      if (entry) {
        next.set(entry[0], entry[1]);
      }
    }
    if (request === previewRequest && props.conversation?.id === conversation.id) previewCache.value = next;
  } finally {
    if (request === previewRequest) previewsLoading.value = false;
  }
}

async function loadTurnDetail(turnId: string) {
  const request = ++detailRequest;
  const cached = previewCache.value.get(turnId);
  if (cached) {
    detail.value = cached;
    detailError.value = "";
    detailLoading.value = false;
    return;
  }

  detailLoading.value = true;
  detailError.value = "";
  detail.value = null;
  try {
    const result = await api.getRequestLogDetail(turnId);
    if (request === detailRequest && selectedTurnId.value === turnId) detail.value = result;
  } catch (err) {
    if (request === detailRequest) detailError.value = err instanceof Error ? err.message : String(err);
  } finally {
    if (request === detailRequest) detailLoading.value = false;
  }
}

function selectTurn(turnId: string) {
  selectedTurnId.value = turnId;
}

function closeDetailDrawer() {
  detailRequest++;
  selectedTurnId.value = null;
  detail.value = null;
  detailError.value = "";
}

function formatTime(timestamp: string) {
  return new Date(timestamp).toLocaleString();
}

function formatLogCost(log: RequestLogEntry) {
  if (log.estimated_cost_usd != null) {
    return new Intl.NumberFormat("en-US", {
      style: "currency",
      currency: "USD",
      minimumFractionDigits: 2,
      maximumFractionDigits: 4,
    }).format(log.estimated_cost_usd);
  }
  if (log.total_tokens != null) {
    return "未配置单价";
  }
  return "—";
}

function formatCostTotal(value: number) {
  if (value <= 0) {
    return "—";
  }
  return new Intl.NumberFormat("en-US", {
    style: "currency",
    currency: "USD",
    minimumFractionDigits: 2,
    maximumFractionDigits: 4,
  }).format(value);
}

function turnLabel(_turn: RequestLogEntry, index: number, total: number) {
  if (total > 1) return `请求 ${index + 1}`;
  return "请求";
}

function turnUserPreview(turnId: string): string | null {
  const cached = previewCache.value.get(turnId);
  if (!cached) {
    return null;
  }
  return extractLastUserMessage(cached.request_messages);
}

function turnOutcome(turn: RequestLogEntry): RequestOutcome | undefined {
  return turn.outcome ?? (turn.error ? "failed" : turn.status >= 400 ? "failed" : "ok");
}

function turnOutcomeTagType(turn: RequestLogEntry) {
  return requestOutcomeTagType(turnOutcome(turn));
}

function turnAssistantPreview(turnId: string): string | null {
  const cached = previewCache.value.get(turnId);
  if (!cached || cached.response?.kind === "error") {
    return null;
  }
  return extractAssistantPreview(cached.response);
}

function turnErrorPreview(turn: RequestLogEntry): string | null {
  const message = humanErrorMessage(turn.error, turn.error_detail);
  if (!message) {
    return null;
  }
  return truncateText(message, 240);
}

const detailErrorMessage = computed(() => {
  if (!detail.value) return "";
  return humanErrorMessage(detail.value.log.error, detail.value.log.error_detail);
});

const detailRequestId = computed(() => {
  if (!detail.value) return null;
  return errorRequestId(detail.value.log.error, detail.value.log.error_detail);
});
</script>

<template>
  <div class="request-workspace" :class="{ inspecting: selectedTurnId !== null }">
  <div v-if="!conversation" class="empty-column">请选择左侧对话。</div>
  <div v-else class="conversation-panel">
    <header class="conversation-header">
      <div class="header-main">
        <div class="header-title">{{ conversationTitle(conversation) }}</div>
        <div class="header-subtitle">
          {{ conversationDurationLabel(conversation) }}
          <span v-if="conversation.conversationKey" class="header-key">
            · {{ conversation.conversationKey }}
          </span>
        </div>
      </div>
      <div class="header-stats">
        <div class="stat">
          <span class="stat-val">{{ conversation.turns.length }}</span>
          <span class="stat-label">请求</span>
        </div>
        <div class="stat">
          <span class="stat-val">{{ conversationTokenBreakdown(conversation).total.toLocaleString() }}</span>
          <span class="stat-label">Token</span>
        </div>
        <div class="stat">
          <span class="stat-val">{{ formatCostTotal(conversationCostTotal(conversation)) }}</span>
          <span class="stat-label">花费</span>
        </div>
      </div>
    </header>

    <section class="timeline-pane">
      <div class="pane-title">
        请求
        <span class="pane-subtitle">
          {{ conversation.turns.length }} 次 · 点击查看详情
        </span>
      </div>
      <NSpin :show="previewsLoading">
        <div class="timeline">
          <template v-for="group in turnGroups" :key="group.turnNumber">
            <button
              v-for="(turn, reqIndex) in group.requests"
              :key="turn.id"
              type="button"
              class="timeline-item"
              :class="{
                active: selectedTurnId === turn.id,
                'grouped': isMultiTurn && group.requests.length > 1,
              }"
              @click="selectTurn(turn.id)"
            >
              <div v-if="isMultiTurn" class="timeline-rail">
                <span class="timeline-dot" />
                <span v-if="reqIndex < group.requests.length - 1" class="timeline-line" />
              </div>
              <div class="timeline-card">
                <div class="timeline-head">
                  <span class="turn-badge">{{ turnLabel(turn, reqIndex, group.requests.length) }}</span>
                  <span
                    v-if="turn.detail_present === false"
                    class="timeline-archived"
                    title="请求详情已归档，统计元数据仍保留"
                  >详情已归档</span>
                  <span class="timeline-time">{{ formatTime(turn.timestamp) }}</span>
                </div>
                <div v-if="turnUserPreview(turn.id)" class="timeline-user">
                  {{ turnUserPreview(turn.id) }}
                </div>
                <div v-if="turnAssistantPreview(turn.id)" class="timeline-assistant">
                  {{ turnAssistantPreview(turn.id) }}
                </div>
                <div v-if="turnErrorPreview(turn)" class="timeline-error">
                  {{ turnErrorPreview(turn) }}
                </div>
                <div class="timeline-meta">
                  <span>{{ turn.model ?? "—" }}</span>
                  <span>{{ turn.total_tokens?.toLocaleString() ?? "—" }} tok</span>
                  <span>{{ formatLogCost(turn) }}</span>
                  <NTag v-if="turnOutcome(turn) !== 'ok'" :type="turnOutcomeTagType(turn)" size="tiny">
                    {{ requestOutcomeLabel(turnOutcome(turn)) }}
                  </NTag>
                  <span class="badge" :class="turn.status < 400 ? 'ok' : 'err'">{{ turn.status }}</span>
                </div>
              </div>
            </button>
          </template>
        </div>
      </NSpin>
    </section>
  </div>

  <section v-if="selectedTurnId !== null" class="request-inspector" aria-label="请求详情">
    <header class="inspector-header"><strong>{{ drawerTitle }}</strong><button class="btn btn-sm" @click="closeDetailDrawer">收起详情</button></header>
      <NSpin :show="detailLoading">
        <div v-if="detailError" class="detail-error" role="alert">{{ detailError }}<button v-if="selectedTurnId" class="btn btn-sm" @click="loadTurnDetail(selectedTurnId)">重试</button></div>
        <template v-else-if="detail">
          <div class="category-tabs" aria-label="请求详情视图"><button :class="{ active: detailTab === 'content' }" @click="detailTab = 'content'">内容与统计</button><button :class="{ active: detailTab === 'wire' }" @click="detailTab = 'wire'">原始报文</button></div>
          <RequestWireView v-if="detailTab === 'wire'" :detail="detail" />
          <div v-else>
          <div class="detail-meta">
            <div><span class="meta-label">时间</span>{{ formatTime(detail.log.timestamp) }}</div>
            <div><span class="meta-label">路径</span><code>{{ detail.log.path }}</code></div>
            <div><span class="meta-label">Client</span>{{ detail.log.client ?? "—" }}</div>
            <div><span class="meta-label">Provider</span>{{ detail.log.provider_id ?? "—" }}</div>
            <div><span class="meta-label">模型</span>{{ detail.log.model ?? "—" }}</div>
            <div>
              <span class="meta-label">Token</span>
              {{ detail.log.input_tokens ?? "—" }} / {{ detail.log.output_tokens ?? "—" }}
            </div>
            <div>
              <span class="meta-label">预估花费</span>{{ formatLogCost(detail.log) }}
            </div>
            <div><span class="meta-label">状态</span>{{ detail.log.status }}</div>
            <div><span class="meta-label">延迟</span>{{ detail.log.latency_ms }}ms</div>
            <div v-if="detail.log.outcome && detail.log.outcome !== 'ok'">
              <span class="meta-label">结果</span>
              <NTag :type="requestOutcomeTagType(detail.log.outcome)" size="small">
                {{ requestOutcomeLabel(detail.log.outcome) }}
              </NTag>
            </div>
          </div>

          <div v-if="detailErrorMessage || detail.log.error_detail" class="error-card">
            <div class="error-card-top">
              <span class="error-kicker">
                {{ detail.log.error_detail ? formatErrorAttribution(detail.log.error_detail) : "错误" }}
              </span>
              <span v-if="detail.log.error_detail?.upstream_status" class="error-status">
                HTTP {{ detail.log.error_detail.upstream_status }}
              </span>
              <span v-else-if="detail.log.status >= 400" class="error-status">
                HTTP {{ detail.log.status }}
              </span>
            </div>
            <p v-if="detailErrorMessage" class="error-card-message">{{ detailErrorMessage }}</p>
            <p v-if="detailRequestId" class="error-card-id">
              <span>Request ID</span>
              <code>{{ detailRequestId }}</code>
            </p>
            <p v-if="detail.log.error_detail?.upstream_url" class="error-card-id">
              <span>上游</span>
              <code>{{ detail.log.error_detail.upstream_url }}</code>
            </p>
            <p
              v-if="detail.log.error_detail?.bytes_sent_to_client != null"
              class="error-card-note"
            >
              已向客户端发送 {{ detail.log.error_detail.bytes_sent_to_client.toLocaleString() }} 字节后中断
            </p>
          </div>

          <div class="analysis-row">
            <NTag size="small">消息 {{ detail.analysis.message_count }}</NTag>
            <NTag size="small">用户轮次 {{ detail.analysis.turn_number }}</NTag>
            <NTag v-if="detail.analysis.has_tool_use" size="small" type="success">含工具</NTag>
            <NTag v-if="detail.log.detail_present === false" size="small" type="warning">详情已归档</NTag>
          </div>

          <div class="debug-meta">
            <div class="debug-row">
              <span class="meta-label">Conversation Key</span>
              <code>{{ detail.log.conversation_key ?? detail.analysis.conversation_key ?? "—" }}</code>
            </div>
            <div class="debug-row">
              <span class="meta-label">Client Session</span>
              <code>{{ detail.analysis.debug_client_session_id ?? detail.log.client_session_id ?? "—" }}</code>
            </div>
          </div>

          <template v-if="detail.log.detail_present === false">
            <section class="detail-section">
              <div class="archived-notice">
                该请求的消息体详情已归档清理。Token、费用等统计元数据仍保留，用量统计不受影响。
              </div>
            </section>
          </template>
          <template v-else>
            <section class="detail-section">
              <h3 class="detail-heading">本轮用户输入</h3>
              <div v-if="extractLastUserMessage(detail.request_messages)" class="message-preview user">
                {{ extractLastUserMessage(detail.request_messages) }}
              </div>
              <div v-else class="empty-inline">未解析到用户消息</div>
            </section>

            <section class="detail-section">
              <h3 class="detail-heading">完整请求上下文</h3>
              <LogContentTree
                v-if="detail.request_messages.length"
                :nodes="detail.request_messages"
              />
              <div v-else class="empty-inline">未解析到 messages / input 内容</div>
            </section>

            <section class="detail-section">
              <h3 class="detail-heading">
                {{ detail.response?.kind === "error" ? "上游错误响应" : "助手回复" }}
              </h3>
              <LogContentTree v-if="detail.response" :nodes="[detail.response]" />
              <div v-else class="empty-inline">无回复内容</div>
            </section>
          </template>

          </div>
        </template>
      </NSpin>
  </section>
  </div>
</template>

<style scoped>
.request-workspace { display: grid; grid-template-columns: minmax(0, 1fr); flex: 1; min-width: 0; min-height: 0; overflow: hidden; }
.request-workspace.inspecting { grid-template-columns: minmax(220px, .8fr) minmax(320px, 1.2fr); }
.request-inspector { min-width: 0; overflow-y: auto; border-left: 1px solid var(--border); padding: 16px; }
.inspector-header { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-bottom: 16px; font-size: 13px; }
@media(max-width: 1200px) { .request-workspace.inspecting { grid-template-columns: minmax(0, 1fr); overflow-y: auto; }.inspecting .conversation-panel { max-height: 280px; flex: none; }.request-inspector { border-left: none; border-top: 1px solid var(--border); overflow: visible; } }

.conversation-panel {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.empty-column {
  flex: 1;
  min-height: 0;
  display: flex;
  align-items: center;
  justify-content: center;
  color: var(--text-dim);
  font-size: 13px;
  padding: 24px;
}

.conversation-header {
  display: flex;
  flex-wrap: wrap;
  gap: 16px;
  justify-content: space-between;
  padding: 16px 18px;
  border-bottom: 1px solid var(--border-subtle);
  background: color-mix(in srgb, var(--accent) 6%, var(--bg-panel));
  flex-shrink: 0;
}

.header-title {
  font-size: 16px;
  font-weight: 700;
  color: var(--text);
}

.header-subtitle {
  margin-top: 4px;
  font-size: 12px;
  color: var(--text-muted);
}

.header-key {
  font-family: var(--mono);
  font-size: 11px;
}

.header-stats {
  display: flex;
  gap: 18px;
}

.stat {
  display: flex;
  flex-direction: column;
  align-items: flex-end;
  min-width: 56px;
}

.stat-val {
  font-family: var(--mono);
  font-size: 14px;
  font-weight: 600;
}

.stat-label {
  font-size: 11px;
  color: var(--text-dim);
}

.timeline-pane {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 14px 16px;
}

.pane-title {
  font-size: 0.78rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.06em;
  color: var(--text-dim);
  margin-bottom: 12px;
  display: flex;
  align-items: center;
  gap: 8px;
}

.pane-subtitle {
  font-size: 0.72rem;
  font-weight: 500;
  text-transform: none;
  letter-spacing: normal;
  color: var(--text-muted);
}

.timeline {
  display: flex;
  flex-direction: column;
  gap: 0;
  max-width: 920px;
}

.turn-group-header {
  display: flex;
  align-items: center;
  gap: 8px;
  padding: 10px 0 6px;
  margin-top: 6px;
}

.turn-group-header:first-child {
  margin-top: 0;
}

.turn-group-label {
  font-size: 12px;
  font-weight: 600;
  color: var(--accent);
  letter-spacing: 0.02em;
}

.turn-group-count {
  font-size: 11px;
  color: var(--text-dim);
}

.timeline-item {
  display: grid;
  grid-template-columns: 24px 1fr;
  gap: 10px;
  text-align: left;
  border: none;
  background: transparent;
  padding: 0 0 14px;
  cursor: pointer;
  width: 100%;
}

.timeline-item:not(:has(.timeline-rail)) {
  grid-template-columns: 1fr;
}

.timeline-rail {
  position: relative;
  display: flex;
  justify-content: center;
}

.timeline-dot {
  width: 10px;
  height: 10px;
  margin-top: 8px;
  border-radius: 50%;
  background: var(--border);
  border: 2px solid var(--bg-elevated);
  z-index: 1;
}

.timeline-item.active .timeline-dot {
  background: var(--accent);
  box-shadow: 0 0 0 4px var(--accent-soft);
}

.timeline-line {
  position: absolute;
  top: 16px;
  bottom: -6px;
  width: 2px;
  background: var(--border-subtle);
}

.timeline-card {
  border: 1px solid var(--border-subtle);
  border-radius: 12px;
  background: var(--bg-panel);
  padding: 10px 12px;
  transition:
    border-color 0.15s ease,
    background 0.15s ease;
}

.timeline-item:hover .timeline-card,
.timeline-item.active .timeline-card {
  border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  background: var(--accent-soft);
}

.timeline-head {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}

.turn-badge {
  font-size: 11px;
  font-weight: 600;
  color: var(--accent);
}

.timeline-archived {
  padding: 1px 6px;
  border-radius: 4px;
  border: 1px solid color-mix(in srgb, var(--warning, #c4a35a) 40%, var(--border));
  background: color-mix(in srgb, var(--warning, #c4a35a) 12%, transparent);
  color: var(--text-muted);
  font-size: 10px;
  font-weight: 500;
}

.timeline-time {
  margin-left: auto;
  font-size: 11px;
  color: var(--text-dim);
}

.timeline-user {
  font-size: 13px;
  color: var(--text);
  line-height: 1.45;
  margin-bottom: 4px;
}

.timeline-assistant {
  font-size: 12px;
  color: var(--text-muted);
  line-height: 1.45;
  margin-bottom: 8px;
}

.timeline-error {
  font-size: 12px;
  color: var(--text-muted);
  line-height: 1.45;
  margin-bottom: 8px;
  word-break: break-word;
}

.timeline-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  font-size: 11px;
  color: var(--text-dim);
}

.detail-meta {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 10px 16px;
  font-size: 13px;
}

.meta-label {
  display: inline-block;
  min-width: 64px;
  margin-right: 8px;
  color: var(--text-dim);
}

.analysis-row {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin: 14px 0 16px;
}

.debug-meta {
  display: flex;
  flex-direction: column;
  gap: 6px;
  padding: 10px 12px;
  border-radius: 8px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-subtle);
  margin-bottom: 16px;
  font-size: 12px;
}

.debug-row {
  display: flex;
  align-items: center;
  gap: 8px;
}

.debug-row code {
  font-family: var(--mono);
  font-size: 11px;
  color: var(--text-muted);
  word-break: break-all;
}

.detail-section + .detail-section {
  margin-top: 20px;
  padding-top: 18px;
  border-top: 1px solid var(--border-subtle);
}

.detail-heading {
  margin-bottom: 10px;
  font-size: 14px;
  font-weight: 600;
}

.archived-notice {
  padding: 14px 16px;
  border-radius: 10px;
  border: 1px solid color-mix(in srgb, var(--warning, #c4a35a) 35%, var(--border));
  background: color-mix(in srgb, var(--warning, #c4a35a) 10%, var(--bg-elevated));
  color: var(--text-muted);
  font-size: 13px;
  line-height: 1.5;
}

.message-preview {
  padding: 12px 14px;
  border-radius: 10px;
  font-size: 13px;
  line-height: 1.5;
}

.message-preview.user {
  background: color-mix(in srgb, var(--accent) 10%, var(--bg-elevated));
  border: 1px solid color-mix(in srgb, var(--accent) 25%, var(--border-subtle));
}

.detail-error {
  color: var(--rose);
  font-size: 13px;
}

.empty-inline {
  color: var(--text-dim);
  font-size: 13px;
}

.error-card {
  margin: 14px 0 16px;
  padding: 12px 14px;
  border-radius: 10px;
  border: 1px solid color-mix(in srgb, var(--rose) 28%, var(--border-subtle));
  background: color-mix(in srgb, var(--rose) 6%, var(--bg-elevated));
}

.error-card-top {
  display: flex;
  align-items: baseline;
  justify-content: space-between;
  gap: 12px;
  margin-bottom: 6px;
}

.error-kicker {
  font-size: 12px;
  font-weight: 600;
  color: var(--rose);
}

.error-status {
  flex-shrink: 0;
  font-family: var(--mono);
  font-size: 12px;
  color: var(--text-muted);
}

.error-card-message {
  margin: 0;
  font-size: 13px;
  line-height: 1.55;
  color: var(--text);
  word-break: break-word;
}

.error-card-id,
.error-card-note {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  margin: 8px 0 0;
  font-size: 12px;
  line-height: 1.45;
  color: var(--text-muted);
}

.error-card-id code {
  font-family: var(--mono);
  font-size: 11px;
  color: var(--text);
  word-break: break-all;
}
</style>
