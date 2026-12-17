<script setup lang="ts">
import { computed, onBeforeUnmount, onMounted, ref, watch } from "vue";
import { api } from "../api";
import AppIcon from "./AppIcon.vue";
import type { AccountInfo, ChannelKind, QuotaPeriod, UpsertProviderPayload } from "../types";

const props = defineProps<{
  kind?: ChannelKind | null;
  source: string | UpsertProviderPayload;
  hasKey: boolean;
  compact?: boolean;
}>();
const quota = computed(() => props.kind === "opencode_go");
const supported = computed(() => quota.value || props.kind === "deep_seek");
const info = ref<AccountInfo | null>(null);
const loading = ref(false);
const error = ref("");
const updated = ref(0);
const now = ref(Date.now());
let revision = 0;
let timer: number | undefined;

function clearResult() {
  revision++;
  loading.value = false;
  error.value = "";
  info.value = null;
  updated.value = 0;
  window.clearInterval(timer);
  timer = undefined;
}

watch(() => [props.source, props.kind, props.hasKey], clearResult, { deep: true });
onBeforeUnmount(clearResult);

async function refresh() {
  const current = ++revision;
  loading.value = true;
  error.value = "";
  try {
    const result = await api.getProviderAccount(props.source);
    if (current !== revision) return;
    if (!result) {
      error.value = "该渠道暂不支持查询";
      return;
    }
    info.value = result;
    updated.value = now.value = Date.now();
    timer ??= window.setInterval(() => { now.value = Date.now(); }, 15000);
  } catch (err) {
    if (current === revision) error.value = err instanceof Error ? err.message : String(err);
  } finally {
    if (current === revision) loading.value = false;
  }
}

onMounted(() => {
  if (supported.value && props.hasKey && typeof props.source === "string") void refresh();
});

function periodLabel(period: QuotaPeriod) {
  if (period.unit === "rolling") return `${period.hours} 小时滚动`;
  return { daily: "每日额度", weekly: "每周额度", monthly: "每月额度" }[period.unit];
}

function duration(minutes: number) {
  const hours = Math.floor(minutes / 60);
  const days = Math.floor(hours / 24);
  if (days) return `${days} 天` + (hours % 24 ? ` ${hours % 24} 小时` : "");
  if (hours) return `${hours} 小时` + (minutes % 60 ? ` ${minutes % 60} 分` : "");
  return `${minutes} 分钟`;
}

function resetLabel(value: string) {
  const minutes = Math.ceil((Date.parse(value) - now.value) / 60000);
  return minutes > 0 ? `${duration(minutes)}后重置` : "已到重置时间，请刷新";
}
const age = computed(() => {
  const minutes = Math.floor((now.value - updated.value) / 60000);
  return minutes < 1 ? "刚刚更新" : `${duration(minutes)}前更新`;
});
</script>

<template>
  <section v-if="supported" class="account" :class="{ compact }">
    <header class="line">
      <h3>
        <AppIcon :name="quota ? 'gauge' : 'wallet'" :size="17" />
        {{ quota ? "当前配额" : "账户余额" }}
        <span class="plan">{{ quota ? "Go" : "DeepSeek" }}</span>
      </h3>
      <div class="actions">
        <span v-if="!hasKey">填写 API Key 后可查询</span>
        <template v-else>
          <time v-if="updated" :title="new Date(updated).toLocaleString()">{{ age }}</time>
          <button class="btn btn-sm" type="button" :disabled="loading" @click="refresh">
            <AppIcon name="refresh" :size="15" />
            {{ loading ? "查询中…" : info ? "刷新" : quota ? "查询配额" : "查询余额" }}
          </button>
        </template>
      </div>
    </header>
    <p v-if="error" class="warn" role="alert">{{ error }}</p>
    <div v-if="info?.kind === 'quota'" class="tiles">
      <div v-for="meter in info.meters" :key="periodLabel(meter.period)" class="tile" :class="{ limited: meter.limited }">
        <div class="line">
          <span>{{ periodLabel(meter.period) }}</span>
          <strong>剩余 {{ 100 - meter.used_percent }}%</strong>
        </div>
        <progress :aria-label="periodLabel(meter.period) + '已用'" :value="meter.used_percent" max="100" />
        <div class="line meta">
          <span>{{ meter.limited ? "已限流 · " : "" }}已用 {{ meter.used_percent }}%</span>
          <time :datetime="meter.resets_at" :title="new Date(meter.resets_at).toLocaleString()">{{ resetLabel(meter.resets_at) }}</time>
        </div>
      </div>
    </div>
    <div v-else-if="info?.kind === 'balance'" class="balances">
      <div v-for="entry in info.balances" :key="entry.currency" class="tiles">
        <div class="tile">
          <div class="line">
            <span>总余额 · {{ entry.currency }}</span>
            <span class="status" :class="{ warn: !info.is_available }">{{ info.is_available ? "可用" : "不可用" }}</span>
          </div>
          <strong>{{ entry.total_balance }}</strong>
        </div>
        <div v-if="entry.topped_up_balance != null" class="tile">
          <span>充值余额 · {{ entry.currency }}</span>
          <strong>{{ entry.topped_up_balance }}</strong>
        </div>
        <div v-if="entry.granted_balance != null" class="tile">
          <span>赠送余额 · {{ entry.currency }}</span>
          <strong>{{ entry.granted_balance }}</strong>
        </div>
      </div>
      <p v-if="!info.balances.length">账户{{ info.is_available ? "可用" : "不可用" }}，上游未返回余额明细。</p>
    </div>
  </section>
</template>

<style scoped>
.account {
  container-type: inline-size;
  padding: 16px;
  background: var(--bg-panel);
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius-lg);
  color: var(--text-muted);
  font-size: 13px;
  font-variant-numeric: tabular-nums;
  overflow-wrap: anywhere;
}
.compact { padding: 2px 0; border: none; }
.line, h3, .actions, button { display: flex; align-items: center; gap: 8px; }
.line { justify-content: space-between; flex-wrap: wrap; }
h3 { font-size: 14px; font-weight: 600; color: var(--text); }
h3 svg { color: var(--accent); }
.plan {
  font-size: 12px;
  color: var(--accent);
  border: 1px solid color-mix(in srgb, var(--accent) 32%, var(--border));
  background: var(--accent-soft);
  padding: 2px 8px;
  border-radius: 999px;
}
.actions, .meta { font-size: 12px; color: var(--text-dim); }
.actions { gap: 12px; }
button { gap: 5px; font-weight: 550; }
header + * { margin-top: 12px; }
.tiles, .balances { display: grid; gap: 10px; }
.tiles { grid-auto-flow: column; grid-auto-columns: minmax(0, 1fr); }
.tile {
  display: grid;
  gap: 10px;
  padding: 13px 14px;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: 12px;
  align-content: space-between;
}
strong { font-size: 15px; color: var(--text); font-weight: 600; }
.balances strong { font-size: 20px; }
.status { color: var(--green); font-size: 12px; }
progress {
  appearance: none;
  display: block;
  width: 100%;
  height: 6px;
  border: none;
  border-radius: 6px;
  overflow: hidden;
}
progress::-webkit-progress-bar { background: var(--border-subtle); }
progress::-webkit-progress-value { background: var(--accent); border-radius: 6px; }
.limited progress::-webkit-progress-value { background: var(--rose); }
.limited strong, .limited .meta span, .warn { color: var(--rose); }
@container (max-width: 715px) {
  .tiles { grid-auto-flow: row; grid-template-columns: minmax(0, 1fr); }
  .balances .tile { display: flex; align-items: center; flex-wrap: wrap; justify-content: space-between; }
  .balances strong { font-size: 16px; }
}
@container (max-width: 350px) {
  .tile { padding: 11px; }
  .actions { width: 100%; justify-content: space-between; }
  .actions button { margin-left: auto; }
}
</style>
