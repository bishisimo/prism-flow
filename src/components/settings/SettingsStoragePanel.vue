<script setup lang="ts">
</script>

<template>
  <div class="settings-panel">
    <header class="settings-panel-header">
      <h2 class="settings-panel-title">数据存储</h2>
      <p class="settings-panel-desc">配置文件与密钥的本地存放位置。</p>
    </header>

    <table class="storage-table">
      <thead>
        <tr>
          <th>数据类型</th>
          <th>存储位置</th>
          <th>说明</th>
        </tr>
      </thead>
      <tbody>
        <tr>
          <td><span class="storage-tag config">Provider 配置</span></td>
          <td><code>config.json</code></td>
          <td>Base URL、模型列表等（不含 API Key）</td>
        </tr>
        <tr>
          <td><span class="storage-tag key">API Key</span></td>
          <td><code>secrets.hold</code></td>
          <td>Stronghold 加密快照，不写入配置文件</td>
        </tr>
        <tr>
          <td><span class="storage-tag log">请求日志</span></td>
          <td><code>code-flow.db</code></td>
          <td>SQLite 数据库</td>
        </tr>
      </tbody>
    </table>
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

.storage-table {
  width: 100%;
  border-collapse: collapse;
  font-size: 13px;
}

.storage-table th {
  text-align: left;
  padding: 8px 12px;
  font-weight: 600;
  font-size: 12px;
  color: var(--text-muted);
  border-bottom: 1px solid var(--border-subtle);
  white-space: nowrap;
}

.storage-table td {
  padding: 10px 12px;
  border-bottom: 1px solid var(--border-subtle);
  vertical-align: middle;
}

.storage-table tr:last-child td {
  border-bottom: none;
}

.storage-tag {
  display: inline-block;
  padding: 2px 8px;
  border-radius: 4px;
  font-size: 12px;
  font-weight: 500;
  white-space: nowrap;
}

.storage-tag.config {
  background: rgba(59, 130, 246, 0.1);
  color: #3b82f6;
}

.storage-tag.key {
  background: rgba(234, 179, 8, 0.1);
  color: #eab308;
}

.storage-tag.log {
  background: rgba(34, 197, 94, 0.1);
  color: #22c55e;
}

.storage-table code {
  font-family: var(--mono);
  font-size: 12px;
  padding: 1px 5px;
  border-radius: 3px;
  background: var(--bg-panel);
}

.storage-table td:last-child {
  color: var(--text-muted);
}
</style>
