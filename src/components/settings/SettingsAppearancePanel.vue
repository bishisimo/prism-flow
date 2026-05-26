<script setup lang="ts">
import type { AppearanceMode } from "../../types";

defineProps<{
  appearance: AppearanceMode;
  options: { value: AppearanceMode; label: string }[];
}>();

const emit = defineEmits<{
  change: [mode: AppearanceMode];
}>();

const previewColors: Record<AppearanceMode, { bg: string; surface: string; text: string; accent: string; muted: string }> = {
  light: { bg: "#f4f5f8", surface: "#ffffff", text: "#18181b", accent: "#4f46e5", muted: "#a1a1aa" },
  dark: { bg: "#09090b", surface: "#141519", text: "#f4f4f5", accent: "#818cf8", muted: "#a1a1aa" },
  system: { bg: "#09090b", surface: "#141519", text: "#f4f4f5", accent: "#818cf8", muted: "#a1a1aa" },
};
</script>

<template>
  <div class="settings-panel">
    <header class="settings-panel-header">
      <h2 class="settings-panel-title">外观</h2>
      <p class="settings-panel-desc">主题与界面配色，变更后立即生效。</p>
    </header>

    <div class="theme-cards">
      <button
        v-for="option in options"
        :key="option.value"
        type="button"
        class="theme-card"
        :class="{ active: appearance === option.value }"
        @click="emit('change', option.value)"
      >
        <div
          class="theme-preview"
          :style="{
            '--pv-bg': previewColors[option.value].bg,
            '--pv-surface': previewColors[option.value].surface,
            '--pv-text': previewColors[option.value].text,
            '--pv-accent': previewColors[option.value].accent,
            '--pv-muted': previewColors[option.value].muted,
          }"
        >
          <div class="pv-sidebar">
            <div class="pv-dot" />
            <div class="pv-line short" />
            <div class="pv-line short" />
          </div>
          <div class="pv-main">
            <div class="pv-topbar" />
            <div class="pv-content">
              <div class="pv-card" />
              <div class="pv-row">
                <div class="pv-card sm" />
                <div class="pv-card sm" />
              </div>
            </div>
          </div>
        </div>
        <span class="theme-label">{{ option.label }}</span>
      </button>
    </div>
  </div>
</template>

<style scoped>
.settings-panel-header {
  margin-bottom: 20px;
}

.settings-panel-title {
  font-size: 1.15rem;
  font-weight: 600;
  margin-bottom: 6px;
}

.settings-panel-desc {
  font-size: 13px;
  color: var(--text-muted);
  line-height: 1.5;
}

.theme-cards {
  display: flex;
  gap: 14px;
}

.theme-card {
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 10px;
  padding: 14px;
  border: 2px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg-panel);
  cursor: pointer;
  transition:
    border-color var(--transition),
    box-shadow var(--transition),
    background var(--transition);
  min-width: 140px;
}

.theme-card:hover {
  border-color: var(--border);
  background: var(--bg-hover);
}

.theme-card.active {
  border-color: var(--accent);
  box-shadow: 0 0 0 3px var(--accent-soft), var(--shadow-sm);
}

.theme-preview {
  width: 120px;
  height: 80px;
  border-radius: 6px;
  background: var(--pv-bg);
  border: 1px solid rgba(128, 128, 128, 0.2);
  display: grid;
  grid-template-columns: 28px 1fr;
  overflow: hidden;
  position: relative;
}

.pv-sidebar {
  background: var(--pv-surface);
  padding: 6px 4px;
  display: flex;
  flex-direction: column;
  align-items: center;
  gap: 5px;
  border-right: 1px solid rgba(128, 128, 128, 0.15);
}

.pv-dot {
  width: 8px;
  height: 8px;
  border-radius: 50%;
  background: var(--pv-accent);
  opacity: 0.8;
}

.pv-line {
  height: 3px;
  border-radius: 2px;
  background: var(--pv-muted);
  opacity: 0.3;
}

.pv-line.short {
  width: 14px;
}

.pv-main {
  display: flex;
  flex-direction: column;
}

.pv-topbar {
  height: 10px;
  background: var(--pv-surface);
  border-bottom: 1px solid rgba(128, 128, 128, 0.15);
}

.pv-content {
  padding: 5px 5px;
  display: flex;
  flex-direction: column;
  gap: 4px;
  flex: 1;
}

.pv-card {
  height: 18px;
  border-radius: 3px;
  background: var(--pv-surface);
  border: 1px solid rgba(128, 128, 128, 0.12);
}

.pv-card.sm {
  height: 14px;
  flex: 1;
}

.pv-row {
  display: flex;
  gap: 4px;
}

.theme-label {
  font-size: 13px;
  font-weight: 500;
  color: var(--text-muted);
  transition: color var(--transition);
}

.theme-card.active .theme-label {
  color: var(--accent);
  font-weight: 600;
}

@media (max-width: 520px) {
  .theme-cards {
    flex-direction: column;
  }

  .theme-card {
    flex-direction: row;
    min-width: auto;
  }
}
</style>
