<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type { DebugLogEntry } from "../types";

const logEntries = ref<DebugLogEntry[]>([]);
const logContainer = ref<HTMLDivElement | null>(null);
let unlisten: (() => void) | null = null;

async function loadLogs() {
  try {
    logEntries.value = await api.getDebugLogs();
    await nextTick();
    scrollToBottom();
  } catch {
    // ignore
  }
}

async function clearLogs() {
  await api.clearDebugLogs();
  logEntries.value = [];
}

function scrollToBottom() {
  if (logContainer.value) {
    logContainer.value.scrollTop = logContainer.value.scrollHeight;
  }
}

function levelClass(level: string): string {
  switch (level) {
    case "ERROR": return "level-error";
    case "WARN": return "level-warn";
    case "INFO": return "level-info";
    case "DEBUG": return "level-debug";
    default: return "level-trace";
  }
}

onMounted(async () => {
  await loadLogs();
  unlisten = await listen<DebugLogEntry>("gateway:debug_log", (event) => {
    logEntries.value.push(event.payload);
    if (logEntries.value.length > 500) {
      logEntries.value = logEntries.value.slice(-500);
    }
    nextTick(scrollToBottom);
  });
});

onBeforeUnmount(() => {
  unlisten?.();
});
</script>

<template>
  <div class="debug-view">
    <div class="debug-toolbar">
      <span class="debug-count">{{ logEntries.length }} 条日志</span>
      <div class="debug-actions">
        <button class="btn btn-sm" type="button" @click="loadLogs">刷新</button>
        <button class="btn btn-sm btn-ghost" type="button" @click="clearLogs">清空</button>
      </div>
    </div>
    <div ref="logContainer" class="debug-log-container">
      <div v-if="logEntries.length === 0" class="debug-log-empty">
        暂无日志。发送一个请求后，路由决策将在此实时显示。
      </div>
      <div
        v-for="(entry, i) in logEntries"
        :key="i"
        class="log-row"
      >
        <span class="log-time">{{ entry.timestamp }}</span>
        <span class="log-level" :class="levelClass(entry.level)">{{ entry.level }}</span>
        <span class="log-msg">{{ entry.message }}</span>
      </div>
    </div>
  </div>
</template>

<style scoped>
.debug-view {
  display: flex;
  flex-direction: column;
  flex: 1;
  min-height: 0;
  gap: 12px;
}

.debug-toolbar {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 0;
  flex-shrink: 0;
}

.debug-count {
  font-size: 12px;
  color: var(--text-dim);
  font-variant-numeric: tabular-nums;
}

.debug-actions {
  display: flex;
  gap: 6px;
}

.debug-log-container {
  flex: 1;
  min-height: 0;
  overflow-y: auto;
  font-family: var(--mono, monospace);
  font-size: 12.5px;
  line-height: 1.75;
  background: var(--bg-elevated, #0d1117);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  padding: 10px 14px;
}

.debug-log-empty {
  color: var(--text-dim);
  text-align: center;
  padding: 48px 0;
}

.log-row {
  display: flex;
  align-items: baseline;
  gap: 10px;
  padding: 1px 0;
}

.log-time {
  color: var(--text-dim);
  flex-shrink: 0;
  font-variant-numeric: tabular-nums;
  font-size: 11px;
}

.log-level {
  flex-shrink: 0;
  font-weight: 700;
  font-size: 10px;
  padding: 1px 6px;
  border-radius: 3px;
  text-transform: uppercase;
  letter-spacing: 0.04em;
}

.level-error { color: var(--rose); background: color-mix(in srgb, currentColor 10%, transparent); }
.level-warn { color: var(--amber); background: color-mix(in srgb, currentColor 10%, transparent); }
.level-info { color: var(--accent); background: color-mix(in srgb, currentColor 10%, transparent); }
.level-debug { color: var(--violet); background: color-mix(in srgb, currentColor 10%, transparent); }
.level-trace { color: var(--text-dim); background: rgba(128, 128, 128, 0.08); }

.log-msg {
  color: var(--text);
  flex: 1;
  min-width: 0;
  word-break: break-all;
}
@media (max-width: 680px) {
  .log-row { flex-wrap: wrap; gap: 4px 10px; padding: 8px 0; border-bottom: 1px solid var(--border); }
  .log-msg { flex-basis: 100%; }
}
</style>
