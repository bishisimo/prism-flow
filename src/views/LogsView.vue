<script setup lang="ts">
import { computed, onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import LogConversationListItem from "../components/logs/LogConversationListItem.vue";
import LogConversationPanel from "../components/logs/LogConversationPanel.vue";
import { groupLogsByConversation, type LogConversation } from "../utils/logConversations";
import type { RequestLogEntry } from "../types";

const logs = ref<RequestLogEntry[]>([]);
const selectedConversationId = ref<string | null>(null);
const selectedTurnId = ref<string | null>(null);

const conversations = computed(() => groupLogsByConversation(logs.value));

const multiTurnConversations = computed(() =>
  conversations.value.filter((conversation) => conversation.isMultiTurn),
);

const singleTurnConversations = computed(() =>
  conversations.value.filter((conversation) => !conversation.isMultiTurn),
);

const selectedConversation = computed(
  () => conversations.value.find((item) => item.id === selectedConversationId.value) ?? null,
);

async function refresh() {
  logs.value = await api.getRequestLogs(200);
  syncSelectionAfterRefresh();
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
    <div class="panel logs-shell">
    <div class="panel-title">请求日志</div>
    <p class="panel-hint">
      多轮对话在左侧合并为一条会话；选中后在右侧通过时间线浏览各轮并查看详情。
    </p>

    <div v-if="conversations.length" class="logs-layout">
      <aside class="logs-conversations">
        <div class="column-title">
          对话
          <span class="column-subtitle">{{ conversations.length }} 组</span>
        </div>

        <div class="conversation-list">
          <section v-if="multiTurnConversations.length" class="conversation-section">
            <div class="section-label">多轮对话 · {{ multiTurnConversations.length }}</div>
            <LogConversationListItem
              v-for="conversation in multiTurnConversations"
              :key="conversation.id"
              :conversation="conversation"
              :active="selectedConversationId === conversation.id"
              @click="selectConversation(conversation)"
            />
          </section>

          <section v-if="singleTurnConversations.length" class="conversation-section">
            <div class="section-label">单轮请求 · {{ singleTurnConversations.length }}</div>
            <LogConversationListItem
              v-for="conversation in singleTurnConversations"
              :key="conversation.id"
              :conversation="conversation"
              :active="selectedConversationId === conversation.id"
              @click="selectConversation(conversation)"
            />
          </section>
        </div>
      </aside>

      <section class="logs-main">
        <LogConversationPanel
          v-model:selected-turn-id="selectedTurnId"
          :conversation="selectedConversation"
        />
      </section>
    </div>

    <div v-else class="empty">暂无日志。</div>
    </div>
  </div>
</template>

<style scoped>
.logs-page {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
}

.logs-shell {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.logs-shell > .panel-title,
.panel-hint {
  flex-shrink: 0;
}

.panel-hint {
  margin: -4px 0 16px;
  color: var(--text-muted);
  font-size: 13px;
}

.logs-layout {
  display: grid;
  grid-template-columns: minmax(260px, 32%) minmax(0, 1fr);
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

.conversation-list {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  overscroll-behavior: contain;
  padding: 10px;
  display: flex;
  flex-direction: column;
  gap: 14px;
}

.conversation-section {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.section-label {
  font-size: 11px;
  font-weight: 600;
  letter-spacing: 0.04em;
  color: var(--text-dim);
  padding: 0 4px;
}

.logs-main :deep(.conversation-panel),
.logs-main :deep(.empty-column) {
  flex: 1;
  min-height: 0;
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
    max-height: 320px;
  }
}
</style>
