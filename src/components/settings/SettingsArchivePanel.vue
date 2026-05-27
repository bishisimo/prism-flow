<script setup lang="ts">
import { onMounted, ref } from "vue";
import { NInputNumber, NSelect, useMessage } from "naive-ui";
import { api } from "../../api";

const props = defineProps<{ archiveAfterDays: number }>();
const emit = defineEmits<{
  (e: "update", days: number): void;
}>();

const message = useMessage();
const archiving = ref(false);
const lastArchiveCount = ref(0);
const dbSizeBytes = ref(0);
const breakdown = ref<{
  total: number;
  request_logs_bytes: number;
  detail_json_bytes: number;
  log_count: number;
} | null>(null);

const presetOptions = [
  { label: "不归档", value: 0 },
  { label: "1 天", value: 1 },
  { label: "3 天", value: 3 },
  { label: "7 天", value: 7 },
  { label: "14 天", value: 14 },
  { label: "30 天", value: 30 },
];

const manualPresetDays = ref(30);
const manualCustomDays = ref<number | null>(null);
const manualPresetOptions = [
  { label: "1 天前", value: 1 },
  { label: "3 天前", value: 3 },
  { label: "7 天前", value: 7 },
  { label: "14 天前", value: 14 },
  { label: "30 天前", value: 30 },
];

function formatBytes(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  if (bytes < 1024 * 1024) return `${(bytes / 1024).toFixed(1)} KB`;
  return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
}

function onChange(days: number) {
  emit("update", days);
}

async function refreshDbSize() {
  dbSizeBytes.value = await api.getDbSize();
  try {
    breakdown.value = await api.getDbSizeBreakdown();
  } catch {
    breakdown.value = null;
  }
}

async function runArchiveNow() {
  archiving.value = true;
  try {
    lastArchiveCount.value = await api.runLogArchive();
    if (lastArchiveCount.value > 0) {
      message.success(`已归档 ${lastArchiveCount.value} 条过期日志`);
      await refreshDbSize();
    } else {
      message.info("没有需要归档的日志");
    }
  } catch (err) {
    message.error(String(err));
  } finally {
    archiving.value = false;
  }
}

async function runManualArchive() {
  archiving.value = true;
  try {
    const days = manualCustomDays.value && manualCustomDays.value > 0
      ? manualCustomDays.value
      : manualPresetDays.value;
    const cutoff = new Date(Date.now() - days * 86400_000).toISOString();
    lastArchiveCount.value = await api.runLogArchiveBefore(cutoff);
    if (lastArchiveCount.value > 0) {
      message.success(`已归档 ${lastArchiveCount.value} 条 ${days} 天前的日志`);
      await refreshDbSize();
    } else {
      message.info("没有需要归档的日志");
    }
  } catch (err) {
    message.error(String(err));
  } finally {
    archiving.value = false;
  }
}

onMounted(refreshDbSize);

defineExpose({ refresh: refreshDbSize });
</script>

<template>
  <div class="settings-panel">
    <header class="settings-panel-header">
      <h2 class="settings-panel-title">日志归档</h2>
      <p class="settings-panel-desc">
        管理请求日志存储，自动删除过期明细内容，保留汇总统计信息。
      </p>
    </header>

    <div class="archive-db-size">
      <span class="archive-db-label">数据库大小</span>
      <span class="archive-db-value">{{ formatBytes(dbSizeBytes) }}</span>
    </div>

    <div v-if="breakdown && breakdown.log_count > 0" class="archive-breakdown">
      <div class="archive-breakdown-row">
        <span class="archive-breakdown-label">明细数据 (detail_json)</span>
        <span class="archive-breakdown-value">{{ formatBytes(breakdown.detail_json_bytes) }}</span>
        <span class="archive-breakdown-pct">
          {{ (breakdown.detail_json_bytes / breakdown.total * 100).toFixed(1) }}%
        </span>
      </div>
      <div class="archive-breakdown-row">
        <span class="archive-breakdown-label">请求记录 (request_logs)</span>
        <span class="archive-breakdown-value">{{ formatBytes(breakdown.request_logs_bytes) }}</span>
        <span class="archive-breakdown-pct">
          {{ (breakdown.request_logs_bytes / breakdown.total * 100).toFixed(1) }}%
        </span>
      </div>
      <div class="archive-breakdown-row">
        <span class="archive-breakdown-label">记录数</span>
        <span class="archive-breakdown-value">{{ breakdown.log_count.toLocaleString() }} 条</span>
        <span class="archive-breakdown-pct"></span>
      </div>
    </div>

    <div class="archive-setting">
      <label class="archive-label">自动归档周期</label>
      <p class="archive-hint">
        超过指定天数的请求日志将在应用启动时自动清理。
        Session 和 Conversation 的汇总统计不受影响。
      </p>
      <NSelect
        :value="props.archiveAfterDays"
        :options="presetOptions"
        placeholder="选择归档周期"
        size="medium"
        class="archive-select"
        @update:value="onChange"
      />
    </div>

    <div class="archive-section">
      <label class="archive-label">手动归档</label>
      <p class="archive-hint">
        选择时间范围，立即清理指定日期之前的日志记录。
      </p>
      <div class="archive-manual-row">
        <NSelect
          v-model:value="manualPresetDays"
          :options="manualPresetOptions"
          size="medium"
          class="archive-select"
          :disabled="manualCustomDays !== null && manualCustomDays > 0"
        />
        <span class="archive-manual-or">或</span>
        <NInputNumber
          v-model:value="manualCustomDays"
          :min="1"
          :max="3650"
          placeholder="自定义天数"
          size="medium"
          class="archive-custom-input"
          clearable
        />
        <button
          class="btn btn-primary"
          :disabled="archiving"
          @click="runManualArchive"
        >
          {{ archiving ? "归档中…" : "清理" }}
        </button>
      </div>
      <div v-if="props.archiveAfterDays > 0" class="archive-actions">
        <button
          class="btn"
          :disabled="archiving"
          @click="runArchiveNow"
        >
          {{ archiving ? "归档中…" : "按自动规则立即归档" }}
        </button>
        <span v-if="lastArchiveCount > 0" class="archive-result">
          已清理 {{ lastArchiveCount }} 条记录
        </span>
      </div>
    </div>

    <div class="archive-info">
      <div class="archive-info-title">工作原理</div>
      <ul class="archive-info-list">
        <li>每次请求完成时，Token 用量等统计信息会自动累加到 Session 和 Conversation 聚合表中</li>
        <li>归档仅删除请求级别的明细数据（请求体、响应体等），不影响用量统计页面的数据展示</li>
        <li>设置为"不归档"时，所有请求日志将永久保留</li>
      </ul>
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

.archive-db-size {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 14px;
  margin-bottom: 20px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg);
}

.archive-db-label {
  font-size: 13px;
  color: var(--text-muted);
}

.archive-db-value {
  font-size: 14px;
  font-weight: 600;
  font-variant-numeric: tabular-nums;
  color: var(--text);
}

.archive-breakdown {
  margin-bottom: 20px;
  padding: 8px 14px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg);
}

.archive-breakdown-row {
  display: flex;
  align-items: center;
  padding: 4px 0;
  font-size: 12px;
}

.archive-breakdown-label {
  flex: 1;
  color: var(--text-dim);
}

.archive-breakdown-value {
  width: 80px;
  text-align: right;
  font-variant-numeric: tabular-nums;
  color: var(--text);
  margin-right: 8px;
}

.archive-breakdown-pct {
  width: 48px;
  text-align: right;
  font-variant-numeric: tabular-nums;
  color: var(--text-dim);
}

.archive-setting {
  margin-bottom: 24px;
}

.archive-label {
  display: block;
  font-size: 14px;
  font-weight: 600;
  color: var(--text);
  margin-bottom: 4px;
}

.archive-hint {
  font-size: 12px;
  color: var(--text-dim);
  line-height: 1.5;
  margin-bottom: 10px;
}

.archive-select {
  max-width: 200px;
}

.archive-section {
  margin-bottom: 24px;
}

.archive-manual-row {
  display: flex;
  align-items: center;
  gap: 10px;
  margin-bottom: 12px;
}

.archive-manual-or {
  font-size: 12px;
  color: var(--text-dim);
}

.archive-custom-input {
  width: 120px;
}

.archive-actions {
  display: flex;
  align-items: center;
  gap: 12px;
  margin-top: 8px;
}

.archive-result {
  font-size: 13px;
  color: var(--text-muted);
}

.archive-info {
  padding: 14px 16px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg);
}

.archive-info-title {
  font-size: 13px;
  font-weight: 600;
  color: var(--text);
  margin-bottom: 8px;
}

.archive-info-list {
  margin: 0;
  padding-left: 18px;
  font-size: 12px;
  color: var(--text-dim);
  line-height: 1.7;
}

.archive-info-list li {
  margin-bottom: 2px;
}
</style>
