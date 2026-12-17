<script setup lang="ts">
import WorkbenchSearch from "../components/WorkbenchSearch.vue";
import { computed, nextTick, onBeforeUnmount, ref, watch } from "vue";
import { NSelect } from "naive-ui";
import { api } from "../api";
import LogContentTree from "../components/LogContentTree.vue";
import { useNavigation } from "../composables/useNavigation";
import { logWorkspaceState as state } from "../composables/useWorkspaceState";
import { useDebouncedGatewayRefresh } from "../composables/useDebouncedGatewayRefresh";
import {
  groupLogsByConversation,
  conversationTitle,
  latestTurn,
} from "../utils/logConversations";
import { extractLastUserMessage } from "../utils/logContentUtils";
import {
  humanErrorMessage,
  formatErrorAttribution,
} from "../utils/errorLabels";
import { formatDurationMs } from "../utils/formatDuration";
import { formatCost, formatTokens } from "../components/usage/chartUtils";
import type {
  Provider,
  RequestLogEntry,
  RequestLogDetailView,
  RequestLogQuery,
} from "../types";
const nav = useNavigation(),
  records = ref<RequestLogEntry[]>([]),
  providers = ref<Provider[]>([]),
  clientIds = ref<string[]>(["codex", "claude-code"]);
const total = ref(0),
  loading = ref(false),
  error = ref(""),
  mobileDetail = ref(false),
  reader = ref<HTMLElement>();
const cache = ref<Record<string, RequestLogDetailView>>({}),
  detailErrors = ref<Record<string, string>>({}),
  pending = ref(new Set<string>());
const listScroll = ref<HTMLElement>();
const rawTab = ref<"request" | "response" | "headers">("request"),
  copied = ref(false),
  turnLimit = ref(20);
let sequence = 0,
  timer: ReturnType<typeof setTimeout> | undefined;
const scope = computed(() => nav.logsFilter.value);
const groups = computed(() => groupLogsByConversation(records.value));
const entries = computed(() =>
  state.mode === "conversations"
    ? groups.value.map((g) => ({
        id: g.id,
        rows: g.turns,
        latest: latestTurn(g),
        title: conversationTitle(g),
      }))
    : records.value.map((r) => ({
        id: r.id,
        rows: [r],
        latest: r,
        title: r.model || r.path,
      })),
);
const selected = computed(() =>
  records.value.find((r) => r.id === state.selected),
);
const conversation = computed(() =>
  groups.value.find((g) => g.turns.some((r) => r.id === state.selected)),
);
const turns = computed(() => conversation.value?.turns ?? []);
const visibleTurns = computed(() => turns.value.slice(-turnLimit.value));
const detail = computed(() =>
  state.selected ? cache.value[state.selected] : undefined,
);
const pages = computed(() => Math.max(1, Math.ceil(total.value / 20)));
const index = computed(() =>
  records.value.findIndex((r) => r.id === state.selected),
);
const providerName = (id: string | null | undefined) =>
  providers.value.find((p) => p.id === id)?.name ?? id ?? "—";
const time = (value: string) =>
  new Date(value).toLocaleString(undefined, {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
const failed = (r: RequestLogEntry) =>
  r.status >= 400 || (r.outcome && r.outcome !== "ok");
const tokens = (rows: RequestLogEntry[]) =>
  rows.reduce((s, r) => s + (r.total_tokens ?? 0), 0);
const cost = (rows: RequestLogEntry[]) =>
  rows.reduce((s, r) => s + (r.estimated_cost_usd ?? 0), 0);
const query = computed<RequestLogQuery>(() => {
  const since =
    state.period === "today"
      ? new Date(new Date().setHours(0, 0, 0, 0)).toISOString()
      : state.period === "week"
        ? new Date(Date.now() - 7 * 86400000).toISOString()
        : null;
  return {
    ...scope.value,
    search: state.search.trim() || null,
    provider_id: state.provider,
    client: state.client,
    outcome: state.outcome,
    start: scope.value?.start ?? since,
    end: scope.value?.end ?? null,
    grouped: state.mode === "conversations",
    limit: 20,
    offset: (state.page - 1) * 20,
  };
});
const raw = computed(() => {
  const d = detail.value;
  if (!d) return "";
  if (rawTab.value === "headers")
    return JSON.stringify(
      { request: d.request_headers ?? [], response: d.response_headers ?? [] },
      null,
      2,
    );
  return (rawTab.value === "request" ? d.request_body : d.response_body) ?? "";
});
async function loadDetail(id: string) {
  if (cache.value[id] || pending.value.has(id)) return;
  pending.value.add(id);
  delete detailErrors.value[id];
  try {
    cache.value[id] = await api.getRequestLogDetail(id);
  } catch (e) {
    detailErrors.value[id] = String(e);
  } finally {
    pending.value.delete(id);
  }
}
async function loadVisible() {
  const ids =
    state.tab === "conversation"
      ? visibleTurns.value.map((r) => r.id)
      : state.selected
        ? [state.selected]
        : [];
  for (let i = 0; i < ids.length; i += 4)
    await Promise.all(ids.slice(i, i + 4).map(loadDetail));
}
function revealSelection() {
  void nextTick(() =>
    listScroll.value
      ?.querySelector<HTMLElement>(".log-entry.active")
      ?.scrollIntoView({ block: "nearest" }),
  );
}
function resetReader() {
  void nextTick(() => reader.value?.scrollTo({ top: 0 }));
}
function choose(
  r: RequestLogEntry,
  tab = state.mode === "requests" ? "detail" : "conversation",
) {
  state.selected = r.id;
  state.tab = tab as typeof state.tab;
  mobileDetail.value = true;
  turnLimit.value = 20;
  resetReader();
  void loadVisible();
}
function move(delta: number) {
  const r = records.value[index.value + delta];
  if (r) {
    state.selected = r.id;
    resetReader();
    void loadVisible();
  }
}
async function refresh() {
  const seq = ++sequence;
  loading.value = true;
  error.value = "";
  try {
    const result = await api.queryRequestLogs(query.value);
    if (seq !== sequence) return;
    records.value = result.data;
    total.value = result.total;
    if (state.page > pages.value) {
      state.page = pages.value;
      return;
    }
    if (!records.value.some((r) => r.id === state.selected))
      state.selected =
        records.value.find((r) => r.id === scope.value?.focus_request_id)?.id ??
        records.value[0]?.id ??
        null;
    void loadVisible();
    revealSelection();
  } catch (e) {
    if (seq === sequence) error.value = String(e);
  } finally {
    if (seq === sequence) loading.value = false;
  }
}
function changePage(delta: number) {
  state.page = Math.min(pages.value, Math.max(1, state.page + delta));
  mobileDetail.value = false;
}
function clearScope() {
  nav.clearLogsFilter();
  state.search = "";
  state.provider = null;
  state.client = null;
  state.outcome = null;
  state.page = 1;
}
async function copyRaw() {
  try {
    await navigator.clipboard.writeText(raw.value);
    copied.value = true;
    setTimeout(() => (copied.value = false), 1500);
  } catch (e) {
    error.value = String(e);
  }
}
watch(
  () => nav.logsFilter.value,
  (filter) => {
    if (filter) {
      state.search = filter.search ?? "";
      state.provider = filter.provider_id ?? null;
      state.client = filter.client ?? null;
      state.outcome = filter.outcome ?? null;
      state.period = "all";
      state.page = 1;
      if (filter.focus_request_id || filter.request_id) {
        state.selected = filter.focus_request_id ?? filter.request_id ?? null;
        state.mode = "requests";
        state.tab = "detail";
        mobileDetail.value = true;
      }
    }
  },
  { immediate: true },
);
watch(
  () => [
    state.search,
    state.provider,
    state.client,
    state.outcome,
    state.period,
    state.mode,
  ],
  () => {
    state.page = 1;
  },
);
watch(
  () => state.mode,
  (mode) => {
    state.tab = mode === "requests" ? "detail" : "conversation";
  },
);
watch(query, () => {
  clearTimeout(timer);
  sequence++;
  timer = setTimeout(refresh, 180);
});
watch(
  () => [state.selected, state.tab, turnLimit.value],
  () => {
    revealSelection();
    resetReader();
    void loadVisible();
  },
);
onBeforeUnmount(() => {
  sequence++;
  clearTimeout(timer);
});
useDebouncedGatewayRefresh(async () => {
  await refresh();
  try {
    const [channels, maps] = await Promise.all([
      api.listProviders(),
      api.listClientModelMaps(),
    ]);
    providers.value = channels;
    clientIds.value = [
      ...new Set(["codex", "claude-code", ...maps.map((m) => m.client)]),
    ];
  } catch (e) {
    error.value = String(e);
  }
});
</script>
<template>
  <div class="workbench-page logs-page">
    <div v-if="scope" class="logs-scope">
      <span
        >{{ scope.source === "sessions" ? "会话" : "用量范围" }}：{{
          scope.label || scope.client_session_id || scope.conversation_key
        }}</span
      >
      <div>
        <button
          v-if="scope.client_session_id"
          class="workbench-link"
          @click="nav.openSessions(scope.client_session_id)"
        >
          返回会话</button
        ><button
          v-if="scope.request_id"
          class="workbench-link"
          @click="
            nav.openLogs({ ...scope, request_id: null, focus_request_id: null })
          "
        >
          显示范围内全部请求</button
        ><button class="workbench-link" @click="clearScope">清除范围</button>
      </div>
    </div>
    <div class="workbench-toolbar">
      <WorkbenchSearch v-model="state.search" label="搜索请求" placeholder="搜索模型、项目或请求 ID" /><NSelect
        v-model:value="state.period"
        :disabled="!!scope?.start || !!scope?.end"
        aria-label="日志时间范围"
        :options="[
          { label: '全部时间', value: 'all' },
          { label: '今日', value: 'today' },
          { label: '最近七天', value: 'week' },
        ]"
      /><NSelect
        v-model:value="state.provider"
        :options="providers.map((p) => ({ label: p.name, value: p.id }))"
        clearable
        filterable
        placeholder="全部渠道"
        aria-label="日志渠道"
      /><NSelect
        v-model:value="state.client"
        :options="clientIds.map((c) => ({ label: c, value: c }))"
        clearable
        placeholder="全部客户端"
        aria-label="日志客户端"
      /><NSelect
        v-model:value="state.outcome"
        :options="[
          { label: '成功', value: 'ok' },
          { label: '异常', value: 'failed' },
        ]"
        clearable
        placeholder="全部状态"
        aria-label="日志状态"
      />
    </div>
    <div v-if="error" class="workbench-error" role="alert">
      {{ error }}<button class="btn btn-sm" @click="refresh">重试</button>
    </div>
    <section
      class="workbench-surface workbench-split log-workspace"
      :class="{ 'detail-open': mobileDetail }"
    >
      <aside class="workbench-list">
        <div class="log-list-heading">
          <div class="category-tabs">
            <button
              :class="{ active: state.mode === 'conversations' }"
              :aria-pressed="state.mode === 'conversations'"
              @click="state.mode = 'conversations'"
            >
              按对话</button
            ><button
              :class="{ active: state.mode === 'requests' }"
              :aria-pressed="state.mode === 'requests'"
              @click="state.mode = 'requests'"
            >
              按请求
            </button>
          </div>
          <span class="workbench-muted"
            >{{ total }}
            {{ state.mode === "conversations" ? "个对话" : "条请求" }}</span
          >
        </div>
        <div ref="listScroll" class="workbench-list-scroll">
          <button
            v-for="entry in entries"
            :key="entry.id"
            class="workbench-entry log-entry"
            :class="{ active: entry.rows.some((r) => r.id === state.selected) }"
            @click="choose(entry.latest)"
          >
            <span class="entry-line"
              ><span>{{ entry.latest.client || "未知客户端" }}</span
              ><time>{{ time(entry.latest.timestamp) }}</time></span
            ><strong>{{ entry.title }}</strong
            ><small>{{ entry.latest.workspace || entry.latest.path }}</small
            ><span class="entry-line"
              ><span
                >{{
                  state.mode === "conversations"
                    ? `${entry.rows.length} 次请求`
                    : formatDurationMs(entry.latest.latency_ms)
                }}
                · {{ formatTokens(tokens(entry.rows)) }} Token</span
              ><span
                class="badge"
                :class="entry.rows.some(failed) ? 'err' : 'ok'"
                >{{ entry.rows.some(failed) ? "异常" : "成功" }}</span
              ></span
            >
          </button>
          <div v-if="!entries.length" class="workbench-empty">
            {{ loading ? "加载中…" : "没有匹配的日志" }}
          </div>
        </div>
        <div class="workbench-pagination">
          <span>{{ loading ? "更新中…" : `本页 ${entries.length} 项` }}</span>
          <div>
            <button
              class="btn btn-sm"
              aria-label="上一页日志"
              :disabled="state.page === 1 || loading"
              @click="changePage(-1)"
            >
              ‹</button
            ><span>{{ state.page }} / {{ pages }}</span
            ><button
              class="btn btn-sm"
              aria-label="下一页日志"
              :disabled="state.page === pages || loading"
              @click="changePage(1)"
            >
              ›
            </button>
          </div>
        </div>
      </aside>
      <section class="workbench-reader">
        <template v-if="selected"
          ><header class="workbench-reader-head">
            <button
              class="workbench-link workbench-back"
              @click="mobileDetail = false"
            >
              ‹ 返回日志列表
            </button>
            <div class="workbench-heading">
              <span class="workbench-muted">{{
                selected.workspace || selected.client || "请求记录"
              }}</span
              ><button
                v-if="selected.client_session_id"
                class="workbench-link"
                @click="nav.openSessions(selected.client_session_id)"
              >
                查看会话 →
              </button>
            </div>
            <h2 class="log-title">
              {{
                conversation ? conversationTitle(conversation) : selected.model
              }}
            </h2>
            <p class="workbench-muted">
              {{ selected.client }} · 当前范围 {{ turns.length }} 次请求 ·
              {{ formatTokens(tokens(turns)) }} Token ·
              {{ formatCost(cost(turns)) }}
            </p>
          </header>
          <div class="workbench-tabs" role="tablist" aria-label="日志内容">
            <button
              v-for="t in [
                { id: 'conversation', label: '对话内容' },
                { id: 'detail', label: '请求详情' },
                { id: 'raw', label: '原始数据' },
              ] as const"
              :key="t.id"
              role="tab"
              :aria-selected="state.tab === t.id"
              :class="{ active: state.tab === t.id }"
              @click="state.tab = t.id"
            >
              {{ t.label }}
            </button>
            <div v-if="state.tab !== 'conversation'" class="request-pager">
              <button
                class="btn btn-sm"
                :disabled="index <= 0"
                aria-label="上一条请求"
                @click="move(-1)"
              >
                ‹</button
              ><span>{{ index + 1 }} / {{ records.length }}</span
              ><button
                class="btn btn-sm"
                :disabled="index >= records.length - 1"
                aria-label="下一条请求"
                @click="move(1)"
              >
                ›
              </button>
            </div>
          </div>
          <div ref="reader" class="workbench-reader-body" role="tabpanel">
            <template v-if="state.tab === 'conversation'"
              ><p v-if="state.mode === 'requests'" class="workbench-muted">
                当前按请求分页，对话内容仅包含本页记录。
              </p>
              <button
                v-if="turnLimit < turns.length"
                class="btn btn-sm"
                @click="turnLimit += 20"
              >
                加载更早的请求
              </button>
              <article
                v-for="(r, i) in visibleTurns"
                :key="r.id"
                class="log-turn"
              >
                <div class="workbench-heading">
                  <strong
                    >第 {{ r.turn_number || i + 1 }} 轮
                    <time>{{ time(r.timestamp) }}</time></strong
                  ><button
                    class="workbench-link"
                    :aria-label="`查看请求 ${r.id}`"
                    @click="choose(r, 'detail')"
                  >
                    请求详情 ↗
                  </button>
                </div>
                <div v-if="detailErrors[r.id]" class="workbench-error">
                  {{ detailErrors[r.id]
                  }}<button class="btn btn-sm" @click="loadDetail(r.id)">
                    重试
                  </button>
                </div>
                <template v-else-if="cache[r.id]"
                  ><p v-if="r.detail_present === false" class="workbench-muted">
                    内容已归档，统计信息保留。
                  </p>
                  <template v-else
                    ><div class="message-label">用户</div>
                    <p class="user-message">
                      {{
                        extractLastUserMessage(cache[r.id].request_messages) ||
                        "未解析到本轮用户输入"
                      }}
                    </p>
                    <div class="message-label">助手</div>
                    <LogContentTree
                      v-if="cache[r.id].response"
                      :nodes="[cache[r.id].response!]"
                    />
                    <p v-else class="workbench-muted">
                      未记录回复内容
                    </p></template
                  ></template
                >
                <p v-else class="workbench-muted">加载内容中…</p>
                <p v-if="failed(r)" class="request-error">
                  {{
                    humanErrorMessage(r.error, r.error_detail) ||
                    `HTTP ${r.status}`
                  }}
                </p>
                <footer>
                  {{ r.model }} · {{ formatDurationMs(r.latency_ms) }} ·
                  {{ formatTokens(r.total_tokens ?? 0) }} Token ·
                  {{ formatCost(r.estimated_cost_usd ?? 0) }}
                </footer>
              </article></template
            >
            <template v-else
              ><div
                v-if="state.selected && detailErrors[state.selected]"
                class="workbench-error"
                role="alert"
              >
                {{ detailErrors[state.selected]
                }}<button
                  class="btn btn-sm"
                  @click="loadDetail(state.selected!)"
                >
                  重试
                </button>
              </div>
              <p v-else-if="!detail" class="workbench-muted">加载详情中…</p>
              <template v-else-if="state.tab === 'detail'"
                ><div class="request-result">
                  <span class="badge" :class="failed(selected) ? 'err' : 'ok'"
                    >{{ failed(selected) ? "异常" : "成功" }}
                    {{ selected.status }}</span
                  ><code>{{ selected.method }} {{ selected.path }}</code>
                </div>
                <h3 class="workbench-subtitle">路由信息</h3>
                <dl class="request-facts">
                  <div>
                    <dt>客户端请求模型</dt>
                    <dd>{{ selected.requested_model || "—" }}</dd>
                  </div>
                  <div>
                    <dt>实际模型</dt>
                    <dd>{{ selected.model || "—" }}</dd>
                  </div>
                  <div>
                    <dt>上游渠道</dt>
                    <dd>{{ providerName(selected.provider_id) }}</dd>
                  </div>
                  <div>
                    <dt>客户端</dt>
                    <dd>{{ selected.client || "—" }}</dd>
                  </div>
                </dl>
                <button
                  class="workbench-link"
                  @click="nav.navigate('model-proxies')"
                >
                  查看客户端与路由 →
                </button>
                <h3 class="workbench-subtitle">耗时与用量</h3>
                <dl class="request-facts">
                  <div>
                    <dt>总耗时</dt>
                    <dd>{{ formatDurationMs(selected.latency_ms) }}</dd>
                  </div>
                  <div>
                    <dt>首 Token</dt>
                    <dd>{{ formatDurationMs(selected.ttft_ms) }}</dd>
                  </div>
                  <div>
                    <dt>上游连接</dt>
                    <dd>
                      {{ formatDurationMs(selected.upstream_connect_ms) }}
                    </dd>
                  </div>
                  <div>
                    <dt>输入 / 输出</dt>
                    <dd>
                      {{ formatTokens(selected.input_tokens ?? 0) }} /
                      {{ formatTokens(selected.output_tokens ?? 0) }}
                    </dd>
                  </div>
                  <div>
                    <dt>缓存读取 / 写入</dt>
                    <dd>
                      {{ formatTokens(selected.cache_read_tokens ?? 0) }} /
                      {{ formatTokens(selected.cache_write_tokens ?? 0) }}
                    </dd>
                  </div>
                  <div>
                    <dt>预估费用</dt>
                    <dd>
                      {{
                        selected.estimated_cost_usd == null
                          ? "未计价"
                          : formatCost(selected.estimated_cost_usd)
                      }}
                    </dd>
                  </div>
                </dl>
                <div v-if="failed(selected)" class="request-error">
                  <strong>{{
                    selected.error_detail
                      ? formatErrorAttribution(selected.error_detail)
                      : "请求异常"
                  }}</strong>
                  <p>
                    {{
                      humanErrorMessage(
                        selected.error,
                        selected.error_detail,
                      ) || `HTTP ${selected.status}`
                    }}
                  </p>
                </div>
                <h3 class="workbench-subtitle">请求标识</h3>
                <dl class="request-facts identifiers">
                  <div>
                    <dt>Request ID</dt>
                    <dd>{{ selected.id }}</dd>
                  </div>
                  <div>
                    <dt>Conversation</dt>
                    <dd>{{ selected.conversation_key || "—" }}</dd>
                  </div>
                  <div>
                    <dt>Session</dt>
                    <dd>{{ selected.client_session_id || "—" }}</dd>
                  </div>
                  <div>
                    <dt>发生时间</dt>
                    <dd>{{ time(selected.timestamp) }}</dd>
                  </div>
                </dl>
                <details class="full-context">
                  <summary>完整请求上下文</summary>
                  <LogContentTree :nodes="detail.request_messages" /></details
              ></template>
              <template v-else
                ><div class="workbench-heading">
                  <div class="category-tabs">
                    <button
                      v-for="r in [
                        { id: 'request', label: '请求体' },
                        { id: 'response', label: '响应体' },
                        { id: 'headers', label: '请求 / 响应头' },
                      ] as const"
                      :key="r.id"
                      :class="{ active: rawTab === r.id }"
                      @click="
                        rawTab = r.id;
                        copied = false;
                      "
                    >
                      {{ r.label }}
                    </button>
                  </div>
                  <button class="btn btn-sm" :disabled="!raw" @click="copyRaw">
                    {{ copied ? "已复制" : "复制" }}
                  </button>
                </div>
                <p
                  v-if="detail.log.detail_present === false"
                  class="workbench-muted"
                >
                  报文已归档，统计信息保留。
                </p>
                <pre v-if="raw" class="raw-data">{{ raw }}</pre>
                <p v-else class="workbench-empty">未保留此原始数据</p></template
              ></template
            >
          </div></template
        >
        <div v-else class="workbench-empty">选择日志查看内容</div>
      </section>
    </section>
  </div>
</template>
<style scoped>
.logs-scope {
  display: flex;
  align-items: center;
  justify-content: space-between;
  gap: 12px;
  padding: 10px 14px;
  background: var(--accent-soft);
  border: 1px solid var(--border);
  border-radius: 6px;
  font-size: 12px;
}
.logs-scope > div {
  display: flex;
  gap: 12px;
  flex-wrap: wrap;
}
.log-list-heading {
  display: flex;
  justify-content: space-between;
  align-items: center;
  gap: 8px;
  padding: 12px;
  border-bottom: 1px solid var(--border);
  flex-wrap: wrap;
}
.category-tabs {
  margin: 0;
}
.category-tabs button {
  padding: 5px 9px;
  font-size: 12px;
}
.log-title {
  font-size: 18px;
  margin-top: 10px;
  overflow-wrap: anywhere;
}
.request-pager {
  margin-left: auto;
  display: flex;
  gap: 8px;
  align-items: center;
  font-size: 11px;
  color: var(--text-muted);
}
.request-pager button {
  border: 1px solid var(--border);
  padding: 3px 8px;
  border-radius: 4px;
}
.log-turn {
  padding: 0 0 20px;
  margin-bottom: 20px;
  border-bottom: 1px solid var(--border);
}
.log-turn > .workbench-heading strong {
  font-size: 12px;
}
.log-turn time {
  margin-left: 10px;
  font-weight: 400;
  color: var(--text-muted);
  font-size: 11px;
}
.message-label {
  font-size: 11px;
  font-weight: 600;
  color: var(--text-muted);
  margin: 18px 0 8px;
}
.user-message {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--bg-elevated);
  padding: 12px 14px;
  border-radius: 6px;
  font-size: 13px;
  line-height: 1.7;
}
.log-turn footer {
  color: var(--text-muted);
  font-size: 11px;
  margin-top: 18px;
}
.request-result {
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.request-result code {
  font-size: 12px;
  overflow-wrap: anywhere;
}
.request-facts {
  display: grid;
  grid-template-columns: repeat(2, minmax(0, 1fr));
  gap: 16px;
  padding: 16px;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: 6px;
  margin-bottom: 14px;
}
.request-facts dt {
  font-size: 11px;
  color: var(--text-muted);
  margin-bottom: 5px;
}
.request-facts dd {
  font-size: 13px;
  overflow-wrap: anywhere;
}
.request-error {
  background: var(--rose-soft);
  color: var(--rose);
  padding: 12px;
  border-radius: 6px;
  font-size: 12px;
  margin-top: 12px;
  overflow-wrap: anywhere;
}
.raw-data {
  white-space: pre-wrap;
  overflow-wrap: anywhere;
  background: var(--bg-elevated);
  border: 1px solid var(--border);
  border-radius: 6px;
  padding: 16px;
  margin-top: 16px;
  font: 12px/1.7 var(--mono);
}
.full-context {
  margin-top: 20px;
  font-size: 12px;
}
.full-context summary {
  cursor: pointer;
  margin-bottom: 12px;
}
.logs-page .workbench-toolbar > .n-select {
  width: 140px;
}
@media (max-width: 800px) {
  .logs-scope {
    flex-wrap: wrap;
  }
  .workbench-tabs {
    flex-wrap: wrap;
    gap: 10px;
  }
  .request-pager {
    padding-bottom: 6px;
  }
  .workbench-tabs button {
    font-size: 12px;
  }
  .log-turn time {
    display: block;
    margin: 4px 0 0;
  }
}
</style>
