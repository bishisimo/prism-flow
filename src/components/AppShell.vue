<script setup lang="ts">
import AppIcon from "./AppIcon.vue";
import { computed } from "vue";
import type { ViewId } from "../types";

const props = defineProps<{
  current: ViewId;
  pageTitle?: string;
  gatewayRunning: boolean;
  gatewayUrl: string;
  debugEnabled: boolean;
  ownsHeader?: boolean;
}>();

const emit = defineEmits<{
  navigate: [view: ViewId];
}>();

const items: { id: ViewId; label: string; icon: string }[] = [
  { id: "dashboard", label: "运行概览", icon: "grid" },
  { id: "providers", label: "上游渠道", icon: "layers" },
  { id: "model-registry", label: "模型目录", icon: "box" },
  { id: "model-proxies", label: "模型代理", icon: "route" },
  { id: "usage", label: "用量分析", icon: "chart" },
  { id: "sessions", label: "会话记录", icon: "sessions" },
  { id: "logs", label: "请求日志", icon: "logs" },
];

const title = computed(
  () => props.pageTitle ?? items.find((i) => i.id === props.current)?.label ?? (props.current === "settings" ? "设置" : "调试日志"),
);

function isNavActive(itemId: ViewId) {
  if (props.current === itemId) {
    return true;
  }
  if (itemId === "providers" && props.current === "provider-edit") {
    return true;
  }
  if (itemId === "model-proxies" && props.current === "model-proxy-edit") {
    return true;
  }
  return itemId === "model-registry" && props.current === "model-registry-edit";
}
</script>

<template>
  <div class="app-shell">
    <aside class="sidebar">
      <div class="brand">
        <AppIcon name="layers" :size="30" />
        <div class="brand-copy">
          <div class="brand-title">Prism Flow</div>
          <div class="brand-sub">AI GATEWAY</div>
        </div>
      </div>

      <template v-for="(item, index) in items" :key="item.id">
      <div v-if="[0, 1, 4].includes(index)" class="nav-group-label">{{ index === 0 ? '工作空间' : index === 1 ? '配置' : '观测' }}</div>
      <button
        :title="item.label"
        :aria-label="item.label"
        :aria-current="isNavActive(item.id) ? 'page' : undefined"
        class="nav-btn"
        :class="{ active: isNavActive(item.id) }"
        @click="emit('navigate', item.id)"
      >
        <AppIcon class="nav-icon" :name="item.icon" />
        <span class="nav-label">{{ item.label }}</span>
      </button>

      </template>

      <div v-if="props.debugEnabled" class="nav-divider" />
      <button
        v-if="props.debugEnabled"
        class="nav-btn" aria-label="调试日志" title="调试日志"
        :class="{ active: props.current === 'debug-logs' }"
        @click="emit('navigate', 'debug-logs')"
      >
        <AppIcon name="terminal" />
        <span class="nav-label">调试日志</span>
      </button>

      <div class="nav-spacer" />
      <button
        class="nav-btn" aria-label="设置" title="设置"
        :class="{ active: props.current === 'settings' }"
        @click="emit('navigate', 'settings')"
      >
        <AppIcon name="settings" />
        <span class="nav-label">设置</span>
      </button>
    </aside>

    <div class="main">
      <header class="topbar">
        <div class="topbar-main">
          <div v-show="!ownsHeader" class="topbar-title">{{ title }}</div>
          <div id="app-topbar-main" class="topbar-host"></div>
        </div>
        <div class="topbar-end">
          <div id="app-topbar-actions" class="topbar-host"></div>
          <div
            class="status-dot"
            :class="gatewayRunning ? 'running' : 'stopped'"
          >
            {{ gatewayRunning ? `网关运行中 · ${gatewayUrl}` : "网关已停止" }}
          </div>
        </div>
      </header>

      <section class="content">
        <slot />
      </section>
    </div>
  </div>
</template>

<style scoped>
.nav-group-label { font-size: 11px; color: var(--text-muted); padding: 16px 12px 8px; }

.nav-divider {
  height: 1px;
  margin: 6px 14px;
  background: var(--border-subtle, rgba(255,255,255,0.08));
}

.nav-spacer {
  flex: 1;
}
</style>
