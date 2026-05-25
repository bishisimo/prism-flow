<script setup lang="ts">
import { NText } from "naive-ui";
</script>

<template>
  <div class="settings-panel">
    <header class="settings-panel-header">
      <h2 class="settings-panel-title">数据存储</h2>
      <p class="settings-panel-desc">配置文件与密钥的本地存放位置。</p>
    </header>

    <div class="storage-block">
      <h3 class="storage-label">Provider 配置</h3>
      <NText depth="3" class="storage-text">
        保存在系统应用配置目录的 <code>config.json</code>，包含 Base URL、模型列表等（不含 API Key）。
      </NText>
    </div>

    <div class="storage-block">
      <h3 class="storage-label">API Key</h3>
      <NText depth="3" class="storage-text">
        单独保存在 Stronghold 加密快照 <code>secrets.hold</code>，不会写入配置文件。
      </NText>
    </div>

    <div class="storage-block">
      <h3 class="storage-label">请求日志</h3>
      <NText depth="3" class="storage-text">
        保存在应用数据目录的 <code>code-flow.db</code>。
      </NText>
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

.storage-block {
  padding: 14px 16px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg-panel);
  margin-bottom: 12px;
}

.storage-block:last-child {
  margin-bottom: 0;
}

.storage-label {
  font-size: 13px;
  font-weight: 600;
  margin-bottom: 8px;
}

.storage-text {
  font-size: 13px;
  line-height: 1.6;
}

.storage-text code {
  font-family: var(--mono);
  font-size: 12px;
}
</style>
