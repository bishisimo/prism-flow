<script setup lang="ts">
import { onBeforeUnmount, onMounted } from "vue";
import { formatDurationMs } from "../utils/formatDuration";
import type { ProbeTarget } from "../utils/probeTargets";
import type { ModelTestResult } from "../types";

defineProps<{
  title: string;
  targets: ProbeTarget[];
  results: Record<string, ModelTestResult>;
  testingKey: string | null;
  notice: string;
  allLabel: string;
}>();

const emit = defineEmits<{
  close: [];
  testOne: [target: ProbeTarget];
  testAll: [];
}>();

function onKeydown(event: KeyboardEvent) {
  if (event.key === "Escape") emit("close");
}

onMounted(() => document.addEventListener("keydown", onKeydown));
onBeforeUnmount(() => document.removeEventListener("keydown", onKeydown));
</script>

<template>
  <Teleport to="body">
    <div class="probe-backdrop" @click.self="emit('close')">
      <section
        class="probe-dialog"
        role="dialog"
        aria-modal="true"
        :aria-label="title"
      >
        <header class="probe-head">
          <div>
            <h3>{{ title }}</h3>
            <p>
              测试当前绑定的上游渠道。延迟、连接、首 Token
              和错误会记录在对应模型上。
            </p>
          </div>
          <button class="btn btn-sm" type="button" @click="emit('close')">
            关闭
          </button>
        </header>

        <p v-if="notice" class="probe-notice">{{ notice }}</p>

        <div v-if="!targets.length" class="probe-empty">没有可测试的模型。</div>
        <div v-else class="probe-list">
          <article
            v-for="target in targets"
            :key="target.key"
            class="probe-row"
          >
            <div class="probe-row-main">
              <div class="probe-row-title">
                <span>{{ target.title }}</span>
                <span v-if="!target.active" class="probe-tag">过时</span>
              </div>
              <div class="probe-row-sub">{{ target.subtitle }}</div>
              <div
                v-if="results[target.key]"
                class="probe-metrics"
                :class="results[target.key].ok ? 'ok' : 'err'"
              >
                <span>{{ results[target.key].ok ? "成功" : "失败" }}</span>
                <span>{{
                  formatDurationMs(results[target.key].latency_ms)
                }}</span>
                <span v-if="results[target.key].status"
                  >HTTP {{ results[target.key].status }}</span
                >
                <span v-if="results[target.key].upstream_connect_ms != null">
                  连接
                  {{
                    formatDurationMs(results[target.key].upstream_connect_ms)
                  }}
                </span>
                <span v-if="results[target.key].ttft_ms != null">
                  首 Token {{ formatDurationMs(results[target.key].ttft_ms) }}
                </span>
                <span v-if="results[target.key].probe_kind">{{
                  results[target.key].probe_kind
                }}</span>
                <span v-if="results[target.key].error" class="probe-error">{{
                  results[target.key].error
                }}</span>
                <code v-if="results[target.key].probe_url" class="probe-url">{{
                  results[target.key].probe_url
                }}</code>
              </div>
              <div v-else class="probe-metrics idle">未测</div>
            </div>
            <button
              class="btn btn-sm"
              type="button"
              :disabled="testingKey !== null"
              @click="emit('testOne', target)"
            >
              {{ testingKey === target.key ? "测试中…" : "测试" }}
            </button>
          </article>
        </div>

        <footer class="probe-foot">
          <button
            class="btn btn-primary btn-sm"
            type="button"
            :disabled="
              testingKey !== null || !targets.some((target) => target.active)
            "
            @click="emit('testAll')"
          >
            {{ testingKey === "all" ? "测试中…" : allLabel }}
          </button>
        </footer>
      </section>
    </div>
  </Teleport>
</template>

<style scoped>
.probe-backdrop {
  position: fixed;
  inset: 0;
  z-index: 1000;
  display: flex;
  align-items: center;
  justify-content: center;
  padding: 24px;
  background: rgba(0, 0, 0, 0.45);
}

.probe-dialog {
  width: min(720px, 100%);
  max-height: min(80vh, 760px);
  display: flex;
  flex-direction: column;
  gap: 12px;
  padding: 16px 18px;
  border: 1px solid var(--border);
  border-radius: var(--radius);
  background: var(--bg-panel);
  box-shadow: var(--shadow-lg);
  color: var(--text);
}

.probe-head {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 16px;
}

.probe-head h3 {
  margin: 0 0 4px;
  font-size: 1rem;
}

.probe-head p,
.probe-notice,
.probe-empty {
  margin: 0;
  color: var(--text-muted);
  font-size: 0.82rem;
  line-height: 1.45;
}

.probe-list {
  display: flex;
  flex-direction: column;
  gap: 8px;
  min-height: 0;
  overflow: auto;
}

.probe-row {
  display: flex;
  align-items: flex-start;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 12px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-sm);
  background: var(--bg);
}

.probe-row-title {
  display: flex;
  align-items: center;
  gap: 8px;
  font-weight: 600;
}

.probe-row-sub,
.probe-url {
  margin-top: 2px;
  color: var(--text-dim);
  font-size: 0.75rem;
}

.probe-tag {
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--bg-hover);
  color: var(--text-dim);
  font-size: 0.7rem;
  font-weight: 600;
}

.probe-metrics {
  display: flex;
  flex-wrap: wrap;
  gap: 6px 10px;
  margin-top: 6px;
  font-size: 0.78rem;
}

.probe-metrics.ok {
  color: var(--green);
}
.probe-metrics.err {
  color: var(--rose);
}
.probe-metrics.idle {
  color: var(--text-dim);
}

.probe-error,
.probe-url {
  flex-basis: 100%;
  color: var(--text-muted);
  word-break: break-all;
}

.probe-foot {
  display: flex;
  justify-content: flex-end;
}
</style>
