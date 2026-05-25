<script setup lang="ts">
import { formatCost, formatTokens } from "./chartUtils";
import type { UsageBreakdown } from "../../types";

const props = withDefaults(
  defineProps<{
    items: UsageBreakdown[];
    mode: "session" | "conversation";
    emptyText?: string;
    clickable?: boolean;
  }>(),
  {
    emptyText: "暂无数据",
    clickable: false,
  },
);

const emit = defineEmits<{
  select: [item: UsageBreakdown];
}>();

function handleRowClick(item: UsageBreakdown) {
  if (!props.clickable) {
    return;
  }
  emit("select", item);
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

function workspaceLabel(item: UsageBreakdown) {
  if (!item.workspace) return "—";
  const parts = item.workspace.split(/[/\\]/);
  return parts[parts.length - 1] || item.workspace;
}
</script>

<template>
  <div v-if="!items.length" class="usage-table-empty">{{ emptyText }}</div>
  <div v-else class="usage-table-wrap">
    <table class="usage-table">
      <thead>
        <tr>
          <th>{{ mode === "session" ? "Client Session" : "Conversation" }}</th>
          <th>Client</th>
          <th>项目</th>
          <th v-if="mode === 'session'">对话数</th>
          <th>请求</th>
          <th>Token</th>
          <th>预估花费</th>
          <th>最近活跃</th>
        </tr>
      </thead>
      <tbody>
        <tr
          v-for="item in items"
          :key="item.key"
          class="usage-table-row"
          :class="{ clickable }"
          @click="handleRowClick(item)"
        >
          <td>
            <div class="usage-table-primary">
              {{ item.label }}
              <span
                v-if="mode === 'session' && item.partial_history"
                class="usage-table-badge"
                title="该 Session 的累计统计来自本地持久化；当前时间范围内的请求明细可能已被日志轮转裁掉"
              >
                累计
              </span>
              <span
                v-else-if="mode === 'conversation' && item.partial_history"
                class="usage-table-badge"
                title="该 Conversation 的累计统计来自本地持久化；当前时间范围内的请求明细可能已被日志轮转裁掉"
              >
                累计
              </span>
            </div>
            <div class="usage-table-sub">{{ item.key }}</div>
          </td>
          <td>{{ item.client ?? "—" }}</td>
          <td :title="item.workspace ?? undefined">{{ workspaceLabel(item) }}</td>
          <td v-if="mode === 'session'">{{ item.conversation_count ?? 0 }}</td>
          <td>{{ item.request_count }}</td>
          <td>{{ formatTokens(item.total_tokens) }}</td>
          <td>{{ formatCost(item.estimated_cost_usd) }}</td>
          <td>{{ formatSeenAt(item.last_seen_at) }}</td>
        </tr>
      </tbody>
    </table>
  </div>
</template>

<style scoped>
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
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 6px;
  color: var(--text);
  font-weight: 500;
}

.usage-table-badge {
  display: inline-flex;
  align-items: center;
  padding: 1px 6px;
  border-radius: 999px;
  border: 1px solid color-mix(in srgb, var(--accent) 35%, var(--border));
  background: color-mix(in srgb, var(--accent) 10%, transparent);
  color: var(--text-muted);
  font-size: 0.68rem;
  font-weight: 500;
  letter-spacing: 0.02em;
  text-transform: none;
}

.usage-table-sub {
  margin-top: 2px;
  font-family: var(--mono);
  font-size: 0.72rem;
  color: var(--text-dim);
  word-break: break-all;
}

.usage-table-empty {
  padding: 24px 12px;
  text-align: center;
  color: var(--text-dim);
  font-size: 0.88rem;
}

.usage-table-row.clickable {
  cursor: pointer;
}

.usage-table-row.clickable:hover td {
  background: color-mix(in srgb, var(--accent) 8%, transparent);
}
</style>
