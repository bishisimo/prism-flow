<script setup lang="ts">
import { computed } from "vue";
import type { ViewId } from "../types";

const props = defineProps<{
  current: ViewId;
  pageTitle?: string;
  gatewayRunning: boolean;
  gatewayUrl: string;
  debugEnabled: boolean;
}>();

const emit = defineEmits<{
  navigate: [view: ViewId];
}>();

const items: { id: ViewId; label: string; icon: string }[] = [
  { id: "dashboard", label: "控制台", icon: "◫" },
  { id: "providers", label: "Providers", icon: "⬡" },
  { id: "model-proxies", label: "模型代理", icon: "⇄" },
  { id: "model-registry", label: "模型注册表", icon: "⊞" },
  { id: "usage", label: "用量统计", icon: "◔" },
  { id: "sessions", label: "Sessions", icon: "◎" },
  { id: "logs", label: "请求日志", icon: "≡" },
];

const title = computed(
  () => props.pageTitle ?? items.find((i) => i.id === props.current)?.label ?? "Prism Flow",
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
        <div class="brand-mark">PF</div>
        <div>
          <div class="brand-title">Prism Flow</div>
          <div class="brand-sub">AI 代理控制平面</div>
        </div>
      </div>

      <button
        v-for="item in items"
        :key="item.id"
        class="nav-btn"
        :class="{ active: isNavActive(item.id) }"
        @click="emit('navigate', item.id)"
      >
        <span class="nav-icon" aria-hidden="true">{{ item.icon }}</span>
        {{ item.label }}
      </button>

      <div v-if="props.debugEnabled" class="nav-divider" />
      <button
        v-if="props.debugEnabled"
        class="nav-btn"
        :class="{ active: props.current === 'debug-logs' }"
        @click="emit('navigate', 'debug-logs')"
      >
        <span class="nav-icon" aria-hidden="true">⚑</span>
        调试日志
      </button>

      <div class="nav-spacer" />
      <button
        class="nav-btn"
        :class="{ active: props.current === 'settings' }"
        @click="emit('navigate', 'settings')"
      >
        <span class="nav-icon" aria-hidden="true">⚙</span>
        设置
      </button>
    </aside>

    <div class="main">
      <header class="topbar">
        <div class="topbar-title">{{ title }}</div>
        <div
          class="status-dot"
          :class="gatewayRunning ? 'running' : 'stopped'"
        >
          {{ gatewayRunning ? `Gateway ${gatewayUrl}` : "Gateway 已停止" }}
        </div>
      </header>

      <section class="content">
        <slot />
      </section>
    </div>
  </div>
</template>

<style scoped>
.nav-divider {
  height: 1px;
  margin: 6px 14px;
  background: var(--border-subtle, rgba(255,255,255,0.08));
}

.nav-spacer {
  flex: 1;
}
</style>
