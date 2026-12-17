<script setup lang="ts">
import { computed } from "vue";
import { NTag } from "naive-ui";
import {
  conversationCostTotal,
  conversationDurationLabel,
  conversationPreview,
  conversationTitle,
  conversationTokenBreakdown,
  type LogConversation,
} from "../../utils/logConversations";
import { requestOutcomeLabel, requestOutcomeTagType } from "../../utils/errorLabels";
import type { RequestOutcome } from "../../types";

const props = defineProps<{
  conversation: LogConversation;
  active: boolean;
  providerName?: string | null;
}>();

defineEmits<{
  click: [];
}>();

function turnOutcome(
  turn: LogConversation["turns"][number],
): RequestOutcome | undefined {
  return turn.outcome ?? (turn.error ? "failed" : turn.status >= 400 ? "failed" : "ok");
}

const worstOutcome = computed(() => {
  let result: RequestOutcome = "ok";
  for (const turn of props.conversation.turns) {
    const outcome = turnOutcome(turn) ?? "ok";
    if (outcome === "failed") {
      return "failed";
    }
    if (outcome === "partial") {
      result = "partial";
    }
  }
  return result;
});
</script>

<template>
  <button
    type="button"
    class="conversation-item"
    :class="{ active }"
    @click="$emit('click')"
  >
    <div class="conversation-head">
      <span class="conversation-count">{{ conversation.turns.length }} 次请求</span>
      <NTag v-if="worstOutcome !== 'ok'" :type="requestOutcomeTagType(worstOutcome)" size="tiny">
        {{ requestOutcomeLabel(worstOutcome) }}
      </NTag>
      <span class="conversation-time">{{ new Date(conversation.latestAt).toLocaleString() }}</span>
    </div>

    <div class="conversation-title">{{ conversationTitle(conversation) }}</div>
    <div class="conversation-preview">{{ conversationPreview(conversation, providerName) }}</div>
    <div
      class="conversation-tokens"
      :title="`输入: ${conversationTokenBreakdown(conversation).input.toLocaleString()} · 输出: ${conversationTokenBreakdown(conversation).output.toLocaleString()} · 缓存读: ${conversationTokenBreakdown(conversation).cacheRead.toLocaleString()} · 缓存写: ${conversationTokenBreakdown(conversation).cacheWrite.toLocaleString()}`"
    >
      {{ conversationTokenBreakdown(conversation).total.toLocaleString() }} token
      <span v-if="conversationCostTotal(conversation) > 0" class="token-cost">
        ${{ conversationCostTotal(conversation).toFixed(4) }}
      </span>
    </div>

    <div class="conversation-meta">
      <span>{{ conversationDurationLabel(conversation) }}</span>
    </div>
  </button>
</template>

<style scoped>
.conversation-item {
  position: relative;
  width: 100%;
  text-align: left;
  border: 1px solid var(--border);
  border-radius: 12px;
  padding: 12px 14px 12px 16px;
  background: var(--bg-panel);
  cursor: pointer;
  box-shadow: var(--shadow-sm);
  transition:
    border-color 0.15s ease,
    background 0.15s ease,
    box-shadow 0.15s ease;
}

.conversation-item:hover,
.conversation-item.active {
  border-color: color-mix(in srgb, var(--accent) 45%, var(--border));
  background: var(--bg-hover);
}

.conversation-item.active::before {
  content: "";
  position: absolute;
  left: 0;
  top: 10px;
  bottom: 10px;
  width: 3px;
  border-radius: 0 3px 3px 0;
  background: var(--accent);
}

.conversation-head {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 8px;
  margin-bottom: 6px;
}

.conversation-time {
  font-size: 11px;
  color: var(--text-dim);
}

.conversation-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  margin-bottom: 4px;
}

.conversation-preview {
  font-size: 12px;
  color: var(--text-muted);
  margin-bottom: 4px;
}

.conversation-tokens {
  font-size: 11px;
  color: var(--text-dim);
  margin-bottom: 8px;
  cursor: default;
}

.token-cost {
  margin-left: 6px;
  color: var(--text-muted);
}

.conversation-count {
  font-size: 0.72rem;
  color: var(--text-dim);
}

.conversation-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  font-size: 11px;
  color: var(--text-dim);
}

</style>
