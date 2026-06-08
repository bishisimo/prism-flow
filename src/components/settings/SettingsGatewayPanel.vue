<script setup lang="ts">
import { NButton, NCheckbox, NForm, NFormItem, NInput, NInputNumber, NSelect, NText } from "naive-ui";
import type { AppSettings } from "../../types";

defineProps<{
  settings: AppSettings;
  saving: boolean;
}>();

const emit = defineEmits<{
  save: [];
  "toggle-debug": [enabled: boolean];
}>();
</script>

<template>
  <div class="settings-panel">
    <header class="settings-panel-header">
      <h2 class="settings-panel-title">Gateway</h2>
      <p class="settings-panel-desc">本地代理监听地址与启动行为。</p>
    </header>

    <div class="gateway-sections">
      <section class="gateway-section">
        <div class="section-header">
          <svg class="section-icon" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><circle cx="12" cy="12" r="10"/><line x1="2" y1="12" x2="22" y2="12"/><path d="M12 2a15.3 15.3 0 0 1 4 10 15.3 15.3 0 0 1-4 10 15.3 15.3 0 0 1-4-10 15.3 15.3 0 0 1 4-10z"/></svg>
          <span class="section-title">监听配置</span>
        </div>
        <NForm label-placement="top" class="gateway-form">
          <div class="settings-grid">
            <NFormItem label="绑定地址">
              <NInput
                v-model:value="settings.bind_address"
                placeholder="127.0.0.1"
              />
            </NFormItem>
            <NFormItem label="端口">
              <NInputNumber
                v-model:value="settings.gateway_port"
                :min="1024"
                :max="65535"
                :show-button="false"
                placeholder="8787"
                style="width: 100%"
              />
            </NFormItem>
          </div>
        </NForm>
      </section>

      <section class="gateway-section">
        <div class="section-header">
          <svg class="section-icon" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polygon points="13 2 3 14 12 14 11 22 21 10 12 10 13 2"/></svg>
          <span class="section-title">启动行为</span>
        </div>
        <label class="checkbox-card">
          <NCheckbox v-model:checked="settings.auto_start_gateway">
            应用启动时自动启动 Gateway
          </NCheckbox>
          <span class="checkbox-hint">开启后每次打开应用将自动启动代理服务</span>
        </label>
        <label class="checkbox-card">
          <NCheckbox v-model:checked="settings.close_to_tray">
            关闭窗口时保留在菜单栏
          </NCheckbox>
          <span class="checkbox-hint">
            开启后点击窗口关闭按钮会隐藏主窗口并从 Dock 移除，仅在菜单栏托盘保留；关闭此项则关闭窗口即退出应用
          </span>
        </label>
      </section>

      <section class="gateway-section">
        <div class="section-header">
          <svg class="section-icon" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M8 3H5a2 2 0 0 0-2 2v3"/><path d="M16 3h3a2 2 0 0 1 2 2v3"/><path d="M8 21H5a2 2 0 0 1-2-2v-3"/><path d="M16 21h3a2 2 0 0 0 2-2v-3"/><path d="M12 8v8"/><path d="m8 12 4 4 4-4"/><path d="m8 12 4-4 4 4"/></svg>
          <span class="section-title">Provider 切换模式</span>
        </div>
        <NForm label-placement="top" class="gateway-form">
          <NFormItem label="会话与默认 Provider 的关系">
            <NSelect
              v-model:value="settings.provider_switch_mode"
              :options="[
                { label: '跟随默认（立即生效）', value: 'follow_default' },
                { label: '会话绑定（推荐）', value: 'session_bind' },
              ]"
            />
          </NFormItem>
        </NForm>
        <NText depth="3" class="settings-hint">
          会话绑定模式下，同一 session_id 将固定使用首次命中的 Provider，不会因为默认 Provider 变更而切换。
        </NText>
      </section>

      <section class="gateway-section">
        <div class="section-header">
          <svg class="section-icon" xmlns="http://www.w3.org/2000/svg" width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z"/></svg>
          <span class="section-title">调试</span>
        </div>
        <label class="checkbox-card">
          <NCheckbox
            :checked="settings.gateway_debug_log"
            @update:checked="emit('toggle-debug', $event)"
          >
            启用 Gateway 调试日志
          </NCheckbox>
          <span class="checkbox-hint">
            开启后，左侧菜单会出现「调试日志」入口，实时查看请求路由决策。
          </span>
        </label>
      </section>

      <div class="gateway-actions">
        <NButton type="primary" :loading="saving" @click="emit('save')">
          保存设置
        </NButton>
        <NText depth="3" class="settings-hint">
          修改端口后若 Gateway 已在运行，需重启 Gateway 才能生效。
        </NText>
      </div>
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

.gateway-sections {
  display: flex;
  flex-direction: column;
  gap: 16px;
}

.gateway-section {
  padding: 16px 18px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg);
}

.section-header {
  display: flex;
  align-items: center;
  gap: 8px;
  margin-bottom: 14px;
}

.section-icon {
  color: var(--accent);
  opacity: 0.8;
}

.section-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
}

.gateway-form {
  margin: 0;
}

.settings-grid {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 0 16px;
}

.settings-grid .span-2 {
  grid-column: span 2;
}

.checkbox-card {
  display: flex;
  flex-direction: column;
  gap: 4px;
  cursor: pointer;
}

.checkbox-hint {
  font-size: 12px;
  color: var(--text-dim);
  padding-left: 24px;
  line-height: 1.4;
}

.gateway-actions {
  display: flex;
  flex-direction: column;
  gap: 8px;
  padding-top: 4px;
}

.settings-hint {
  font-size: 13px;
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
