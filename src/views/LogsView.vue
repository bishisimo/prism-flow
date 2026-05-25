<script setup lang="ts">
import { onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import { NDrawer, NDrawerContent, NSpin, NTag } from "naive-ui";
import { api } from "../api";
import LogContentTree from "../components/LogContentTree.vue";
import type { RequestLogDetailView, RequestLogEntry } from "../types";

const logs = ref<RequestLogEntry[]>([]);
const selectedId = ref<string | null>(null);
const detail = ref<RequestLogDetailView | null>(null);
const detailLoading = ref(false);
const detailError = ref("");

async function refresh() {
  logs.value = await api.getRequestLogs(200);
}

async function openDetail(id: string) {
  selectedId.value = id;
  detailLoading.value = true;
  detailError.value = "";
  detail.value = null;
  try {
    detail.value = await api.getRequestLogDetail(id);
  } catch (err) {
    detailError.value = err instanceof Error ? err.message : String(err);
  } finally {
    detailLoading.value = false;
  }
}

function closeDetail() {
  selectedId.value = null;
  detail.value = null;
  detailError.value = "";
}

function conversationLabel(log: RequestLogEntry) {
  if (!log.is_multi_turn) {
    return "单轮";
  }
  return `多轮 · ${log.message_count} 条 · 第 ${log.turn_number} 轮`;
}

function formatTime(timestamp: string) {
  return new Date(timestamp).toLocaleString();
}

onMounted(async () => {
  await refresh();
  await listen("gateway:request_completed", () => {
    void refresh();
  });
});

defineExpose({ refresh });
</script>

<template>
  <div class="panel">
    <div class="panel-title">请求日志</div>
    <p class="panel-hint">点击行查看对话层次、工具调用与助手回复。多轮请求会按会话分组标识。</p>

    <table v-if="logs.length" class="logs-table">
      <thead>
        <tr>
          <th>时间</th>
          <th>对话</th>
          <th>路径</th>
          <th>Client</th>
          <th>模型</th>
          <th>Token</th>
          <th>状态</th>
          <th>延迟</th>
        </tr>
      </thead>
      <tbody>
        <tr
          v-for="log in logs"
          :key="log.id"
          class="log-row"
          :class="{ active: selectedId === log.id }"
          tabindex="0"
          @click="openDetail(log.id)"
          @keyup.enter="openDetail(log.id)"
        >
          <td>{{ formatTime(log.timestamp) }}</td>
          <td>
            <span class="conv-badge" :class="log.is_multi_turn ? 'multi' : 'single'">
              {{ conversationLabel(log) }}
            </span>
          </td>
          <td class="mono">{{ log.path }}</td>
          <td>{{ log.client ?? "—" }}</td>
          <td>{{ log.model ?? "—" }}</td>
          <td>{{ log.total_tokens?.toLocaleString() ?? "—" }}</td>
          <td>
            <span class="badge" :class="log.status < 400 ? 'ok' : 'err'">{{ log.status }}</span>
          </td>
          <td>{{ log.latency_ms }}ms</td>
        </tr>
      </tbody>
    </table>
    <div v-else class="empty">暂无日志。</div>
  </div>

  <NDrawer
    :show="selectedId !== null"
    :width="640"
    placement="right"
    @update:show="(show) => !show && closeDetail()"
  >
    <NDrawerContent closable title="请求详情">
      <NSpin :show="detailLoading">
        <div v-if="detailError" class="detail-error">{{ detailError }}</div>
        <template v-else-if="detail">
          <section class="detail-section">
            <div class="detail-meta">
              <div><span class="meta-label">时间</span>{{ formatTime(detail.log.timestamp) }}</div>
              <div><span class="meta-label">路径</span><code>{{ detail.log.path }}</code></div>
              <div><span class="meta-label">Provider</span>{{ detail.log.provider_id ?? "—" }}</div>
              <div><span class="meta-label">模型</span>{{ detail.log.model ?? "—" }}</div>
              <div>
                <span class="meta-label">Token</span>
                {{ detail.log.input_tokens ?? "—" }} / {{ detail.log.output_tokens ?? "—" }}
              </div>
            </div>

            <div class="analysis-row">
              <NTag :type="detail.analysis.is_multi_turn ? 'info' : 'default'" size="small">
                {{ detail.analysis.is_multi_turn ? "多轮对话请求" : "单轮对话请求" }}
              </NTag>
              <NTag size="small">消息 {{ detail.analysis.message_count }}</NTag>
              <NTag size="small">用户轮次 {{ detail.analysis.turn_number }}</NTag>
              <NTag v-if="detail.analysis.has_system" size="small" type="warning">含 System</NTag>
              <NTag v-if="detail.analysis.has_tool_use" size="small" type="success">含工具</NTag>
            </div>

            <p v-if="detail.analysis.conversation_key" class="conversation-key">
              会话标识：<code>{{ detail.analysis.conversation_key }}</code>
            </p>
          </section>

          <section class="detail-section">
            <h3 class="detail-heading">请求对话</h3>
            <LogContentTree
              v-if="detail.request_messages.length"
              :nodes="detail.request_messages"
            />
            <div v-else class="empty-inline">未解析到 messages / input 内容</div>
          </section>

          <section class="detail-section">
            <h3 class="detail-heading">助手回复</h3>
            <LogContentTree v-if="detail.response" :nodes="[detail.response]" />
            <div v-else class="empty-inline">无回复内容（可能为流式未捕获或请求失败）</div>
          </section>

          <section v-if="detail.related_requests.length" class="detail-section">
            <h3 class="detail-heading">同会话其他请求</h3>
            <div class="related-list">
              <button
                v-for="item in detail.related_requests"
                :key="item.id"
                type="button"
                class="related-item"
                @click="openDetail(item.id)"
              >
                <span>{{ formatTime(item.timestamp) }}</span>
                <span>{{ item.path }}</span>
                <span>第 {{ item.turn_number }} 轮 · {{ item.status }}</span>
              </button>
            </div>
          </section>

          <section v-if="detail.log.error" class="detail-section">
            <h3 class="detail-heading">错误</h3>
            <pre class="log-text error">{{ detail.log.error }}</pre>
          </section>
        </template>
      </NSpin>
    </NDrawerContent>
  </NDrawer>
</template>

<style scoped>
.panel-hint {
  margin: -4px 0 16px;
  color: var(--text-muted);
  font-size: 13px;
}

.logs-table {
  width: 100%;
}

.log-row {
  cursor: pointer;
  transition: background 0.15s ease;
}

.log-row:hover,
.log-row.active {
  background: var(--accent-soft);
}

.log-row:focus-visible {
  outline: 2px solid var(--accent);
  outline-offset: -2px;
}

.mono {
  font-family: var(--mono);
  font-size: 12px;
}

.conv-badge {
  display: inline-block;
  font-size: 12px;
  padding: 2px 8px;
  border-radius: 999px;
}

.conv-badge.single {
  background: var(--bg-elevated);
  color: var(--text-muted);
}

.conv-badge.multi {
  background: var(--accent-soft);
  color: var(--accent);
}

.detail-section + .detail-section {
  margin-top: 24px;
  padding-top: 20px;
  border-top: 1px solid var(--border-subtle);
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
  margin-top: 14px;
}

.conversation-key {
  margin-top: 12px;
  font-size: 12px;
  color: var(--text-muted);
  word-break: break-all;
}

.detail-heading {
  margin-bottom: 12px;
  font-size: 14px;
  font-weight: 600;
}

.detail-error {
  color: var(--rose);
  font-size: 13px;
}

.empty-inline {
  color: var(--text-dim);
  font-size: 13px;
}

.related-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.related-item {
  display: grid;
  grid-template-columns: 1.2fr 1fr auto;
  gap: 8px;
  text-align: left;
  padding: 10px 12px;
  border-radius: 8px;
  border: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
  color: var(--text);
  font-size: 12px;
}

.related-item:hover {
  border-color: var(--accent);
  background: var(--accent-soft);
}

.log-text.error {
  color: var(--rose);
  border-color: var(--rose-soft);
  background: var(--rose-soft);
}
</style>
