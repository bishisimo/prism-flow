<script setup lang="ts">
import { computed } from "vue";
import { NTag } from "naive-ui";
import {
  conversationCostTotal,
  conversationDurationLabel,
  conversationPreview,
  conversationTitle,
  conversationTokenBreakdown,
  maxTurnNumber,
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
    :class="{ active, multi: conversation.isMultiTurn, single: !conversation.isMultiTurn }"
    @click="$emit('click')"
  >
    <div class="conversation-head">
      <span class="conv-badge" :class="conversation.isMultiTurn ? 'multi' : 'single'">
        {{ conversation.isMultiTurn ? `${maxTurnNumber(conversation)} 轮` : "单轮" }}
      </span>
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

    <div v-if="conversation.isMultiTurn" class="turn-track" aria-hidden="true">
      <span
        v-for="(turn, index) in conversation.turns"
        :key="turn.id"
        class="turn-dot"
        :class="{ latest: index === conversation.turns.length - 1 }"
        :title="`请求 ${index + 1}`"
      />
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
  cursor: pointer;
  box-shadow: var(--shadow-sm);
  transition:
    border-color 0.15s ease,
    background 0.15s ease,
    box-shadow 0.15s ease;
}

.conversation-item::before {
  content: "";
  position: absolute;
  left: 0;
  top: 10px;
  bottom: 10px;
  width: 3px;
  border-radius: 0 3px 3px 0;
}

.conversation-item.single {
  background: color-mix(in srgb, var(--cyan) 7%, var(--bg-panel));
  border-color: color-mix(in srgb, var(--cyan) 42%, var(--border));
}

.conversation-item.single::before {
  background: var(--cyan);
}

.conversation-item.single:hover,
.conversation-item.single.active {
  border-color: color-mix(in srgb, var(--cyan) 62%, var(--border));
  background: color-mix(in srgb, var(--cyan) 14%, var(--bg-panel));
  box-shadow:
    var(--shadow-sm),
    0 0 0 1px color-mix(in srgb, var(--cyan) 28%, transparent);
}

.conversation-item.multi {
  background: color-mix(in srgb, var(--accent) 9%, var(--bg-panel));
  border-color: color-mix(in srgb, var(--accent) 44%, var(--border));
}

.conversation-item.multi::before {
  background: var(--accent);
}

.conversation-item.multi:hover,
.conversation-item.multi.active {
  border-color: color-mix(in srgb, var(--accent) 58%, var(--border));
  background: var(--accent-soft);
  box-shadow:
    var(--shadow-sm),
    0 0 0 1px var(--accent-glow);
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

.turn-track {
  display: flex;
  align-items: center;
  gap: 4px;
  margin-bottom: 10px;
  padding: 6px 0;
}

.turn-dot {
  width: 8px;
  height: 8px;
  border-radius: 999px;
  background: color-mix(in srgb, var(--accent) 25%, var(--border));
}

.turn-dot.latest {
  background: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft);
}

.conversation-meta {
  display: flex;
  flex-wrap: wrap;
  gap: 8px;
  font-size: 11px;
  color: var(--text-dim);
}

.conv-badge {
  display: inline-block;
  font-size: 11px;
  font-weight: 600;
  padding: 2px 8px;
  border-radius: 999px;
}

.conv-badge.single {
  background: color-mix(in srgb, var(--cyan) 18%, var(--bg-elevated));
  color: var(--cyan);
  border: 1px solid color-mix(in srgb, var(--cyan) 35%, transparent);
}

.conv-badge.multi {
  background: var(--accent-soft);
  color: var(--accent);
  border: 1px solid color-mix(in srgb, var(--accent) 35%, transparent);
}
</style>
