<script setup lang="ts">
import { formatCost, formatTokens } from "./chartUtils";
import type { UsageBreakdown } from "../../types";

const { emptyText = "暂无数据", maxItems = 20 } = defineProps<{
  items: UsageBreakdown[];
  emptyText?: string;
  maxItems?: number;
}>();
</script>

<template>
  <div v-if="!items.length" class="model-table-empty">{{ emptyText }}</div>
  <div v-else class="model-table-wrap">
    <table class="model-table">
      <thead>
        <tr>
          <th>模型</th>
          <th class="num">读取</th>
          <th class="num">缓存读取</th>
          <th class="num">缓存写入</th>
          <th class="num">输出</th>
          <th class="num">总计 Token</th>
          <th class="num">预估花费</th>
        </tr>
      </thead>
      <tbody>
        <tr
          v-for="item in items.slice(0, maxItems)"
          :key="item.key"
          class="model-table-row"
        >
          <td class="model-name">{{ item.label }}</td>
          <td class="num">{{ formatTokens(item.input_tokens) }}</td>
          <td class="num">{{ formatTokens(item.cache_read_tokens ?? 0) }}</td>
          <td class="num">{{ formatTokens(item.cache_write_tokens ?? 0) }}</td>
          <td class="num">{{ formatTokens(item.output_tokens) }}</td>
          <td class="num total">{{ formatTokens(item.total_tokens) }}</td>
          <td class="num cost">{{ formatCost(item.estimated_cost_usd) }}</td>
        </tr>
      </tbody>
    </table>
  </div>
</template>

<style scoped>
.model-table-wrap {
  overflow-x: auto;
}

.model-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 0.84rem;
}

.model-table th,
.model-table td {
  padding: 8px 10px;
  border-bottom: 1px solid var(--border);
  text-align: left;
  vertical-align: middle;
  white-space: nowrap;
}

.model-table th {
  font-size: 0.72rem;
  font-weight: 500;
  letter-spacing: 0.04em;
  text-transform: uppercase;
  color: var(--text-dim);
}

.model-table td {
  color: var(--text-muted);
}

.model-table .num {
  text-align: right;
  font-family: var(--mono);
  font-size: 0.82rem;
}

.model-table .total {
  color: var(--text);
  font-weight: 500;
}

.model-table .cost {
  color: var(--text);
  font-weight: 600;
}

.model-name {
  color: var(--text);
  font-weight: 500;
  max-width: 200px;
  overflow: hidden;
  text-overflow: ellipsis;
}

.model-table-empty {
  padding: 24px 12px;
  text-align: center;
  color: var(--text-dim);
  font-size: 0.88rem;
}

.model-table tbody tr:hover td {
  background: color-mix(in srgb, var(--accent) 6%, transparent);
}
</style>
