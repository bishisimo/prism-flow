<script setup lang="ts">
import LogContentTree from "./LogContentTree.vue";
import type { LogContentNode } from "../types";

defineProps<{
  nodes: LogContentNode[];
  depth?: number;
}>();

const kindLabels: Record<string, string> = {
  message: "消息",
  text: "文本",
  mixed: "混合内容",
  tool_use: "工具调用",
  tool_result: "工具结果",
  thinking: "思考",
  response: "回复",
  error: "错误",
};

function kindLabel(kind: string) {
  return kindLabels[kind] ?? kind;
}

function roleLabel(role: string | null | undefined) {
  switch (role) {
    case "user":
      return "用户";
    case "assistant":
      return "助手";
    case "system":
      return "系统";
    case "tool":
      return "工具";
    default:
      return role ?? "—";
  }
}
</script>

<template>
  <div class="log-tree" :class="{ nested: (depth ?? 0) > 0 }">
    <div v-for="(node, index) in nodes" :key="index" class="log-tree-node">
      <div class="log-tree-head">
        <span v-if="node.role" class="log-role" :data-role="node.role">{{ roleLabel(node.role) }}</span>
        <span class="log-kind">{{ kindLabel(node.kind) }}</span>
        <span v-if="node.label" class="log-label">{{ node.label }}</span>
      </div>
      <pre v-if="node.text" class="log-text">{{ node.text }}</pre>
      <LogContentTree
        v-if="node.children?.length"
        :nodes="node.children"
        :depth="(depth ?? 0) + 1"
      />
    </div>
  </div>
</template>

<style scoped>
.log-tree.nested {
  margin-left: 12px;
  padding-left: 12px;
  border-left: 1px solid var(--border-subtle);
}

.log-tree-node + .log-tree-node {
  margin-top: 12px;
}

.log-tree-head {
  display: flex;
  flex-wrap: wrap;
  align-items: center;
  gap: 8px;
  margin-bottom: 6px;
}

.log-role {
  font-size: 12px;
  font-weight: 600;
  padding: 2px 8px;
  border-radius: 999px;
  background: var(--accent-soft);
  color: var(--accent);
}

.log-role[data-role="user"] {
  background: var(--green-soft);
  color: var(--green);
}

.log-role[data-role="assistant"] {
  background: var(--accent-soft);
  color: var(--accent);
}

.log-role[data-role="system"] {
  background: var(--amber-soft);
  color: var(--amber);
}

.log-kind {
  font-size: 11px;
  color: var(--text-dim);
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.log-label {
  font-size: 12px;
  color: var(--text-muted);
  font-family: var(--mono);
}

.log-text {
  margin: 0;
  padding: 10px 12px;
  border-radius: 8px;
  background: var(--bg-elevated);
  border: 1px solid var(--border-subtle);
  white-space: pre-wrap;
  word-break: break-word;
  font-family: var(--mono);
  font-size: 12px;
  line-height: 1.55;
  color: var(--text);
  max-height: 320px;
  overflow: auto;
}
</style>
