<script setup lang="ts">
import AppIcon from "./AppIcon.vue";

defineProps<{ label: string; placeholder: string }>();
const model = defineModel<string>({ required: true });
</script>

<template>
  <div class="workbench-search">
    <AppIcon name="search" :size="16" />
    <input v-model="model" type="search" class="catalog-search" :aria-label="label" :placeholder="placeholder" />
  </div>
</template>

<style scoped>
.workbench-search { position: relative; display: flex; align-items: center; min-width: 0; }
svg { position: absolute; left: 11px; pointer-events: none; color: var(--text-muted); }
.catalog-search { width: 100%; min-width: 0; padding-left: 34px; background: var(--bg-panel); height: 36px; }
</style>
