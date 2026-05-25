<script setup lang="ts">
import { NForm, NFormItem, NRadioButton, NRadioGroup, NText } from "naive-ui";
import type { AppearanceMode } from "../../types";

defineProps<{
  appearance: AppearanceMode;
  options: { value: AppearanceMode; label: string }[];
}>();

const emit = defineEmits<{
  change: [mode: AppearanceMode];
}>();
</script>

<template>
  <div class="settings-panel">
    <header class="settings-panel-header">
      <h2 class="settings-panel-title">外观</h2>
      <p class="settings-panel-desc">主题与界面配色，变更后立即生效。</p>
    </header>

    <NForm label-placement="left" label-width="72">
      <NFormItem label="主题">
        <NRadioGroup
          :value="appearance"
          name="appearance"
          @update:value="emit('change', $event)"
        >
          <NRadioButton
            v-for="option in options"
            :key="option.value"
            :value="option.value"
          >
            {{ option.label }}
          </NRadioButton>
        </NRadioGroup>
      </NFormItem>
    </NForm>
    <NText depth="3" class="settings-hint">
      外观设置会保存在应用配置中，下次启动时自动恢复。
    </NText>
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

.settings-hint {
  display: block;
  font-size: 13px;
  margin-top: 12px;
}
</style>
