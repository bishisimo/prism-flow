<script setup lang="ts">
import { NButton, NCheckbox, NForm, NFormItem, NInput, NInputNumber, NSpace, NText } from "naive-ui";
import type { AppSettings, GatewayStatus } from "../../types";

defineProps<{
  settings: AppSettings;
  gateway: GatewayStatus | null;
  saving: boolean;
}>();

const emit = defineEmits<{
  save: [];
}>();
</script>

<template>
  <div class="settings-panel">
    <header class="settings-panel-header">
      <h2 class="settings-panel-title">Gateway</h2>
      <p class="settings-panel-desc">本地代理监听地址与启动行为。</p>
    </header>

    <NForm label-placement="top">
      <div class="settings-grid">
        <NFormItem label="绑定地址">
          <NInput v-model:value="settings.bind_address" />
        </NFormItem>
        <NFormItem label="端口">
          <NInputNumber
            v-model:value="settings.gateway_port"
            :min="1024"
            :max="65535"
            :show-button="false"
            style="width: 100%"
          />
        </NFormItem>
        <NFormItem label="启动选项" class="span-2">
          <NCheckbox v-model:checked="settings.auto_start_gateway">
            应用启动时自动启动 Gateway
          </NCheckbox>
        </NFormItem>
      </div>
      <NSpace vertical :size="8" style="margin-top: 4px">
        <NButton type="primary" :loading="saving" @click="emit('save')">
          保存设置
        </NButton>
        <NText depth="3" class="settings-hint">
          当前 Gateway URL：{{ gateway?.url ?? "—" }}
        </NText>
        <NText depth="3" class="settings-hint">
          修改端口后若 Gateway 已在运行，需重启 Gateway 才能生效。
        </NText>
      </NSpace>
    </NForm>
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
  font-size: 13px;
}

.settings-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0 16px;
}

.settings-grid .span-2 {
  grid-column: span 2;
}

@media (max-width: 720px) {
  .settings-grid {
    grid-template-columns: 1fr;
  }

  .settings-grid .span-2 {
    grid-column: span 1;
  }
}
</style>
