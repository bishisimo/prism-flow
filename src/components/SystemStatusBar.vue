<script setup lang="ts">
import { computed } from "vue";
import { useAppStore } from "../composables/useAppStore";

const store = useAppStore();

const tone = computed(() => {
  if (store.phase.value === "connecting") return "info";
  if (store.phase.value === "degraded") return "warn";
  return "info";
});

const message = computed(() => {
  if (store.phase.value === "connecting") {
    return "正在连接本地服务…";
  }
  if (store.phase.value === "degraded" && store.bootError.value) {
    return store.bootError.value;
  }
  return "";
});

async function retry() {
  await store.bootstrap();
}
</script>

<template>
  <div v-if="message" class="system-status" :class="tone">
    <span>{{ message }}</span>
    <button v-if="store.phase.value === 'degraded'" class="status-retry" @click="retry">
      重试
    </button>
  </div>
</template>
