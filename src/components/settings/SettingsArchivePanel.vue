<script setup lang="ts">
import { onMounted, ref } from "vue";
import { NInputNumber, NSwitch, NSelect, NTabs, NTabPane, NTooltip, useMessage } from "naive-ui";
import { api } from "../../api";

const props = defineProps<{
  archiveAfterDays: number;
  compressDetails: boolean;
}>();
const emit = defineEmits<{
  (e: "update", days: number): void;
  (e: "toggle-compress", enabled: boolean): void;
}>();

const message = useMessage();
const activeTab = ref("auto");
const dbSizeBytes = ref(0);
const breakdown = ref<{
  total: number;
  request_logs_bytes: number;
  detail_json_bytes: number;
  log_count: number;
} | null>(null);
const compressing = ref(false);
const compressProgress = ref(0);
const archiving = ref(false);
const lastArchiveCount = ref(0);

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

async function onCompressToggle(enabled: boolean) {
  emit("toggle-compress", enabled);
  if (enabled) {
    compressing.value = true;
    compressProgress.value = 0;
    try {
      let total = 0;
      while (true) {
        const count = await api.compressExistingDetailsBatch(200);
        if (count === 0) break;
        total += count;
        compressProgress.value = total;
        await new Promise(r => setTimeout(r, 0));
      }
      if (total > 0) {
        await api.vacuumDb();
        message.success(`已压缩 ${total} 条未压缩的日志明细`);
        await refreshDbSize();
      }
    } catch (err) {
      message.error(String(err));
    } finally {
      compressing.value = false;
      compressProgress.value = 0;
    }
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
      await api.vacuumDb();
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
      <h2 class="settings-panel-title">
        日志归档
        <NTooltip trigger="hover" placement="top" :style="{ maxWidth: '320px' }">
          <template #trigger>
            <span class="archive-help-icon">?</span>
          </template>
          <ul class="archive-tooltip-list">
            <li>每次请求完成时，Token 用量等统计信息会自动累加到 Session 和 Conversation 聚合表中</li>
            <li>归档仅删除请求级别的明细数据（请求体、响应体等），不影响用量统计页面的数据展示</li>
            <li>设置为"不归档"时，所有请求日志将永久保留</li>
          </ul>
        </NTooltip>
      </h2>
    </header>

    <div class="archive-overview">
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
    </div>

    <NTabs v-model:value="activeTab" type="line" animated class="archive-tabs">
      <NTabPane name="auto" tab="自动归档">
        <div class="archive-setting">
          <label class="archive-label">归档周期</label>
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

        <div class="archive-setting">
          <label class="archive-label">日志压缩存储</label>
          <p class="archive-hint">
            启用后，新的请求日志明细将以 zstd 格式压缩存储（约节省 75% 空间）。
            开启时会自动压缩已有数据。
          </p>
          <div class="archive-compress-row">
            <NSwitch
              :value="props.compressDetails"
              :loading="compressing"
              @update:value="onCompressToggle"
            />
            <span class="archive-compress-label">
              {{ compressing ? (compressProgress > 0 ? `压缩中… (${compressProgress} 条)` : "压缩中…") : props.compressDetails ? "已启用" : "未启用" }}
            </span>
          </div>
        </div>
      </NTabPane>

      <NTabPane name="manual" tab="手动归档">
        <div class="archive-setting">
          <label class="archive-label">选择时间范围</label>
          <p class="archive-hint">
            立即归档指定日期之前的日志明细，汇总统计不受影响。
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
          </div>
          <div class="archive-actions">
            <button
              class="btn btn-primary"
              :disabled="archiving"
              @click="runManualArchive"
            >
              {{ archiving ? "归档中…" : "立即归档" }}
            </button>
            <span v-if="lastArchiveCount > 0" class="archive-result">
              已清理 {{ lastArchiveCount }} 条记录
            </span>
          </div>
        </div>
      </NTabPane>
    </NTabs>
  </div>
</template>

<style scoped>
.settings-panel-header {
  margin-bottom: 16px;
}

.settings-panel-title {
  font-size: 1.15rem;
  font-weight: 600;
  display: flex;
  align-items: center;
  gap: 6px;
}

.archive-help-icon {
  display: inline-flex;
  align-items: center;
  justify-content: center;
  width: 16px;
  height: 16px;
  border-radius: 50%;
  background: var(--border-subtle);
  color: var(--text-dim);
  font-size: 11px;
  font-weight: 600;
  cursor: help;
  flex-shrink: 0;
  line-height: 1;
}

.archive-overview {
  margin-bottom: 16px;
}

.archive-db-size {
  display: flex;
  align-items: center;
  justify-content: space-between;
  padding: 10px 14px;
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
  margin-top: 8px;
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

.archive-tabs {
  margin-top: 4px;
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

.archive-compress-row {
  display: flex;
  align-items: center;
  gap: 10px;
}

.archive-compress-label {
  font-size: 13px;
  color: var(--text-muted);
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
}

.archive-result {
  font-size: 13px;
  color: var(--text-muted);
}

.archive-tooltip-list {
  margin: 0;
  padding-left: 16px;
  font-size: 12px;
  line-height: 1.7;
  text-align: left;
}

.archive-tooltip-list li {
  margin-bottom: 2px;
}
</style>
