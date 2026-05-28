<script setup lang="ts">
</script>

<template>
  <div class="settings-panel">
    <header class="settings-panel-header">
      <h2 class="settings-panel-title">数据存储</h2>
      <p class="settings-panel-desc">配置文件与密钥的本地存放位置。</p>
    </header>

    <div class="storage-cards">
      <div class="storage-card">
        <div class="storage-icon config">
          <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M14.5 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7.5L14.5 2z"/><polyline points="14 2 14 8 20 8"/></svg>
        </div>
        <div class="storage-info">
          <div class="storage-top">
            <span class="storage-name">Provider 配置</span>
            <code class="storage-filename">config.json</code>
          </div>
          <p class="storage-detail">Base URL、模型列表等（不含 API Key）</p>
        </div>
      </div>

      <div class="storage-card">
        <div class="storage-icon key">
          <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m21 2-2 2m-7.61 7.61a5.5 5.5 0 1 1-7.778 7.778 5.5 5.5 0 0 1 7.777-7.777zm0 0L15.5 7.5m0 0 3 3L22 7l-3-3m-3.5 3.5L19 4"/></svg>
        </div>
        <div class="storage-info">
          <div class="storage-top">
            <span class="storage-name">API Key</span>
            <code class="storage-filename">secrets.hold</code>
          </div>
          <p class="storage-detail">Stronghold 加密快照，不写入配置文件</p>
        </div>
      </div>

      <div class="storage-card">
        <div class="storage-icon log">
          <svg xmlns="http://www.w3.org/2000/svg" width="18" height="18" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12 20h9"/><path d="M16.5 3.5a2.121 2.121 0 0 1 3 3L7 19l-4 1 1-4L16.5 3.5z"/></svg>
        </div>
        <div class="storage-info">
          <div class="storage-top">
            <span class="storage-name">请求日志</span>
            <code class="storage-filename">prism-flow.db</code>
          </div>
          <p class="storage-detail">SQLite 数据库</p>
        </div>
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

.storage-cards {
  display: flex;
  flex-direction: column;
  gap: 10px;
}

.storage-card {
  display: flex;
  align-items: flex-start;
  gap: 14px;
  padding: 14px 18px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg);
  transition:
    border-color var(--transition),
    background var(--transition);
}

.storage-card:hover {
  border-color: var(--border);
  background: var(--bg-hover);
}

.storage-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 40px;
  height: 40px;
  border-radius: var(--radius-sm);
  flex-shrink: 0;
}

.storage-icon.config {
  background: rgba(59, 130, 246, 0.1);
  color: #3b82f6;
}

.storage-icon.key {
  background: rgba(234, 179, 8, 0.1);
  color: #eab308;
}

.storage-icon.log {
  background: rgba(34, 197, 94, 0.1);
  color: #22c55e;
}

.storage-info {
  display: flex;
  flex-direction: column;
  gap: 4px;
  min-width: 0;
}

.storage-top {
  display: flex;
  align-items: center;
  gap: 10px;
  flex-wrap: wrap;
}

.storage-name {
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
}

.storage-filename {
  font-family: var(--mono);
  font-size: 12px;
  padding: 2px 7px;
  border-radius: 4px;
  background: var(--bg-panel);
  border: 1px solid var(--border-subtle);
  color: var(--text-muted);
}

.storage-detail {
  font-size: 12px;
  color: var(--text-dim);
  line-height: 1.4;
}
</style>
