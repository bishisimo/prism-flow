<script setup lang="ts">
import { ref } from "vue";
import { useMessage } from "naive-ui";
import { api } from "../../api";

const message = useMessage();
const recalculating = ref(false);
const showRecalcConfirm = ref(false);

async function doRecalculate() {
  recalculating.value = true;
  try {
    const updated = await api.recalculateCosts();
    message.success(`已完成，共更新 ${updated} 条记录`);
  } catch (err) {
    message.error(String(err));
  } finally {
    recalculating.value = false;
    showRecalcConfirm.value = false;
  }
}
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

    <section class="recalc-section">
      <header class="settings-panel-header">
        <h2 class="settings-panel-title">数据校正</h2>
        <p class="settings-panel-desc">修正模型价格后，可使用当前定价重新计算全部历史请求的预估花费。</p>
      </header>
      <button class="btn btn-danger" @click="showRecalcConfirm = true">
        重算金额
      </button>
    </section>

    <!-- 确认弹窗 -->
    <div v-if="showRecalcConfirm" class="modal-overlay" @click.self="showRecalcConfirm = false">
      <div class="modal">
        <div class="modal-header">
          <h3>确认重算金额</h3>
          <button class="modal-close" @click="showRecalcConfirm = false">&times;</button>
        </div>
        <div class="modal-body">
          <p>
            将使用当前所有 Provider 的模型定价，重新计算全部请求日志中的预估花费，并重建会话与对话汇总数据。此操作不可撤销。
          </p>
        </div>
        <div class="modal-footer">
          <button class="btn" @click="showRecalcConfirm = false">取消</button>
          <button class="btn btn-primary" :disabled="recalculating" @click="doRecalculate">
            {{ recalculating ? "重算中…" : "确认重算" }}
          </button>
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

.recalc-section {
  margin-top: 32px;
  padding: 20px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
}

.btn-danger {
  background: transparent;
  border: 1px solid rgba(244, 63, 94, 0.4);
  color: #f43f5e;
  padding: 8px 18px;
  border-radius: var(--radius);
  font-size: 13px;
  cursor: pointer;
  transition:
    background var(--transition),
    border-color var(--transition);
}

.btn-danger:hover {
  background: rgba(244, 63, 94, 0.1);
  border-color: rgba(244, 63, 94, 0.6);
}

/* 弹窗样式 — 复用了 DashboardView 的 modal 模式 */
.modal-overlay {
  position: fixed;
  inset: 0;
  z-index: 1000;
  display: flex;
  align-items: center;
  justify-content: center;
  background: rgba(0, 0, 0, 0.5);
  backdrop-filter: blur(4px);
}

.modal {
  background: var(--bg-panel);
  border: 1px solid var(--border);
  border-radius: var(--radius-lg, 12px);
  width: 460px;
  max-width: 90vw;
  box-shadow: 0 20px 60px rgba(0, 0, 0, 0.3);
}

.modal-header {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 18px 22px 0;
}

.modal-header h3 {
  font-size: 1.05rem;
  font-weight: 600;
}

.modal-close {
  background: none;
  border: none;
  font-size: 22px;
  color: var(--text-muted);
  cursor: pointer;
  line-height: 1;
}

.modal-body {
  padding: 14px 22px;
  font-size: 14px;
  line-height: 1.6;
  color: var(--text-dim);
}

.modal-footer {
  display: flex;
  justify-content: flex-end;
  gap: 10px;
  padding: 0 22px 18px;
}

.btn {
  padding: 8px 18px;
  border-radius: var(--radius);
  font-size: 13px;
  cursor: pointer;
  border: 1px solid var(--border);
  background: var(--bg);
  color: var(--text);
  transition:
    background var(--transition),
    border-color var(--transition);
}

.btn:hover {
  background: var(--bg-hover);
}

.btn-primary {
  background: var(--accent);
  border-color: var(--accent);
  color: #fff;
}

.btn-primary:hover {
  filter: brightness(1.1);
}

.btn:disabled {
  opacity: 0.6;
  cursor: not-allowed;
}
</style>
