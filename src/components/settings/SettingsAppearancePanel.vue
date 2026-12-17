<script setup lang="ts">
import { useAppearance } from "../../composables/useAppearance";
import type { AppearanceMode } from "../../types";
const { activePalette } = useAppearance();
defineProps<{ appearance: AppearanceMode; options: { value: AppearanceMode; label: string }[] }>();
const emit = defineEmits<{ change: [mode: AppearanceMode] }>();
</script>
<template>
  <section class="settings-panel">
    <header class="appearance-header">
      <h2>{{ activePalette.name }}</h2>
      <div class="swatches" aria-hidden="true">
        <i v-for="key in (['bg', 'accent-soft', 'accent', 'ornament', 'text'] as const)" :key="key" :style="{ background: 'var(--' + key + ')' }" />
      </div>
    </header>
    <div class="modes" :style="{
      '--light-bg': activePalette.light.border, '--dark-bg': activePalette.dark.bg,
      '--light-pane': activePalette.light['bg-panel'], '--dark-pane': activePalette.dark.border,
    }" aria-label="明暗模式">
      <button v-for="option in options" :key="option.value" :class="{ active: appearance === option.value }" :aria-pressed="appearance === option.value" @click="emit('change', option.value)"><span class="preview" :class="option.value" aria-hidden="true"><i/><i/><i/></span>
        <span class="choice">{{ option.label }}</span>
      </button>
    </div>
    <p class="appearance-note">跟随系统时，界面会随系统自动切换浅色与深色。</p>
  </section>
</template>
<style scoped>
 .modes { display: grid; grid-template-columns: repeat(3, minmax(0, 1fr)); gap: 12px; max-width: 540px; }
.modes button { padding: 6px; background: var(--bg-panel); color: var(--text-muted); border: 1px solid var(--border); border-radius: 8px; }
.modes button.active, .modes button:hover { border-color: var(--accent); color: var(--accent); }
.modes button.active { background: var(--accent-soft); }
.preview { display: grid; grid-template-columns: 25% 1fr; grid-template-rows: 22% 1fr; gap: 4px; background: var(--light-bg); border-radius: 5px; aspect-ratio: 1.8; padding: 6%; }
.preview i { background: var(--light-pane); border-radius: 2px; }
.preview i:first-child { grid-row: span 2; background: var(--light-pane); }
.preview.dark { background: var(--dark-bg); }
.preview.dark i { background: var(--dark-pane); }
.preview.system { background: linear-gradient(90deg, var(--light-bg) 50%, var(--dark-bg) 50%); }
.preview.system i:not(:first-child) { background: linear-gradient(90deg, var(--light-pane) 31%, var(--dark-pane) 31%); }
.choice { display: block; font-size: 13px; margin: 8px 0 2px; }
@media (max-width: 520px) { .modes { gap: 6px; } .choice { font-size: 12px; } }
.appearance-header { display: flex; justify-content: space-between; align-items: center; gap: 12px; margin-bottom: 18px; }
.appearance-header h2 { font-size: 15px; }
.swatches { display: flex; gap: 5px; }
.swatches i { width: 16px; height: 16px; border: 1px solid var(--border-subtle); border-radius: 50%; }
.appearance-note { font-size: 12px; color: var(--text-muted); }
.appearance-note { margin-top: 16px; line-height: 1.6; }
</style>
