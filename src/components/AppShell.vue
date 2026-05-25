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

const items: { id: ViewId; label: string }[] = [
  { id: "dashboard", label: "概览" },
  { id: "providers", label: "Providers" },
  { id: "projects", label: "项目路由" },
  { id: "usage", label: "用量统计" },
  { id: "logs", label: "请求日志" },
  { id: "settings", label: "设置" },
];

const title = computed(
  () => props.pageTitle ?? items.find((i) => i.id === props.current)?.label ?? "Code Flow",
);

function isNavActive(itemId: ViewId) {
  if (props.current === itemId) {
    return true;
  }
  return itemId === "providers" && props.current === "provider-edit";
}
</script>

<template>
  <div class="app-shell">
    <aside class="sidebar">
      <div class="brand">
        <div class="brand-mark">CF</div>
        <div>
          <div class="brand-title">Code Flow</div>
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
