<script setup lang="ts">
import { computed } from "vue";
import type { ViewId } from "../types";

const props = defineProps<{
  current: ViewId;
  pageTitle?: string;
  gatewayRunning: boolean;
  gatewayUrl: string;
}>();

const emit = defineEmits<{
  navigate: [view: ViewId];
}>();

const items: { id: ViewId; label: string; icon: string }[] = [
  { id: "dashboard", label: "控制台", icon: "◫" },
  { id: "providers", label: "Providers", icon: "⬡" },
  { id: "model-registry", label: "模型注册表", icon: "⊞" },
  { id: "projects", label: "项目路由", icon: "⎇" },
  { id: "usage", label: "用量统计", icon: "◔" },
  { id: "sessions", label: "Sessions", icon: "◎" },
  { id: "logs", label: "请求日志", icon: "≡" },
  { id: "settings", label: "设置", icon: "⚙" },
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
  if (itemId === "projects" && props.current === "project-edit") {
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
