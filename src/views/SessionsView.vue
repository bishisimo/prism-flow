<script setup lang="ts">
import WorkbenchSearch from "../components/WorkbenchSearch.vue";
import { computed, ref, watch } from "vue";
import { NSelect } from "naive-ui";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import { sessionWorkspaceState as state } from "../composables/useWorkspaceState";
import { useDebouncedGatewayRefresh } from "../composables/useDebouncedGatewayRefresh";
import { formatCost, formatTokens } from "../components/usage/chartUtils";
import { formatDurationMs } from "../utils/formatDuration";
import type {
  ClientSessionOverview,
  SessionComposition,
  RequestLogEntry,
} from "../types";
const nav = useNavigation();
const sessions = ref<ClientSessionOverview[]>([]),
  composition = ref<SessionComposition | null>(null),
  requests = ref<RequestLogEntry[]>([]);
const loading = ref(false),
  detailLoading = ref(false),
  mobileDetail = ref(false),
  error = ref(""),
  detailError = ref("");
const requestTotal = ref(0);
let detailSequence = 0;
const projects = computed(() =>
  [
    ...new Set(
      sessions.value.map((s) => s.workspace).filter((v): v is string => !!v),
    ),
  ].map((v) => ({ label: v, value: v })),
);
const clients = computed(() =>
  [
    ...new Set(
      sessions.value.map((s) => s.client).filter((v): v is string => !!v),
    ),
  ].map((v) => ({ label: v, value: v })),
);
const filtered = computed(() =>
  sessions.value.filter(
    (s) =>
      (!state.client || state.client === s.client) &&
      (!state.project || state.project === s.workspace) &&
      (!state.status || state.status === s.status) &&
      [s.project_label, s.session_id, s.model, s.workspace]
        .join(" ")
        .toLowerCase()
        .includes(state.search.trim().toLowerCase()),
  ),
);
const current = computed(() =>
  filtered.value.find((s) => s.session_id === state.selected),
);
const failures = computed(() =>
  composition.value?.turns.reduce((n, t) => n + t.failed_count, 0),
);
const time = (value: string) =>
  new Date(value).toLocaleString(undefined, {
    month: "2-digit",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
  });
const title = (s: ClientSessionOverview) =>
  s.project_label || s.workspace?.split("/").pop() || s.session_id;
const status = (s: ClientSessionOverview) =>
  s.status === "active"
    ? "进行中"
    : s.status === "archived"
      ? "已归档"
      : "空闲";
async function loadDetail(more = false) {
  if (!state.selected) return;
  const id = state.selected,
    seq = ++detailSequence;
  detailLoading.value = true;
  detailError.value = "";
  if (!more) {
    requests.value = [];
    composition.value = null;
    requestTotal.value = 0;
  }
  try {
    const [stats, result] = await Promise.all([
      more ? Promise.resolve(composition.value) : api.getSessionComposition(id),
      api.queryRequestLogs({
        client_session_id: id,
        limit: 50,
        offset: more ? requests.value.length : 0,
      }),
    ]);
    if (seq !== detailSequence || state.selected !== id) return;
    composition.value = stats;
    requests.value = more ? [...requests.value, ...result.data] : result.data;
    requestTotal.value = result.total;
  } catch (e) {
    if (seq === detailSequence) detailError.value = String(e);
  } finally {
    if (seq === detailSequence) detailLoading.value = false;
  }
}
async function refresh() {
  loading.value = true;
  error.value = "";
  try {
    sessions.value = await api.listClientSessionOverviews(200);
    const previousSelection = state.selected;
    const focus = nav.sessionFocusId.value;
    if (focus && sessions.value.some((s) => s.session_id === focus)) {
      if (!filtered.value.some((s) => s.session_id === focus)) {
        state.search = "";
        state.client = null;
        state.project = null;
        state.status = null;
      }
      state.selected = focus;
      mobileDetail.value = true;
      nav.sessionFocusId.value = null;
    }
    if (!filtered.value.some((s) => s.session_id === state.selected))
      state.selected = filtered.value[0]?.session_id ?? null;
    // Selection changes load through the watcher. Keep the session list usable
    // while an already-selected session's heavier detail query is running.
    if (state.selected === previousSelection && state.selected) {
      void loadDetail();
    }
  } catch (e) {
    error.value = String(e);
  } finally {
    loading.value = false;
  }
}
function choose(id: string) {
  state.selected = id;
  mobileDetail.value = true;
}
function openLogs(request?: RequestLogEntry) {
  if (!current.value) return;
  nav.openLogs({
    client_session_id: current.value.session_id,
    focus_request_id: request?.id,
    request_id: request?.id,
    label: title(current.value),
    source: "sessions",
  });
}
watch(
  () => state.selected,
  () => {
    requests.value = [];
    composition.value = null;
    if (state.selected) void loadDetail();
    else detailSequence++;
  },
);
watch(filtered, (rows) => {
  if (!rows.some((s) => s.session_id === state.selected)) {
    state.selected = rows[0]?.session_id ?? null;
    mobileDetail.value = false;
  }
});
useDebouncedGatewayRefresh(refresh);
</script>
<template>
  <div class="workbench-page sessions-page">
    <div class="workbench-toolbar">
      <WorkbenchSearch v-model="state.search" label="搜索会话" placeholder="搜索会话、项目或 ID" /><NSelect
        v-model:value="state.project"
        :options="projects"
        clearable
        filterable
        aria-label="会话项目"
        placeholder="全部项目"
      /><NSelect
        v-model:value="state.client"
        :options="clients"
        clearable
        aria-label="会话客户端"
        placeholder="全部客户端"
      /><NSelect
        v-model:value="state.status"
        :options="[
          { label: '进行中', value: 'active' },
          { label: '空闲', value: 'idle' },
          { label: '已归档', value: 'archived' },
        ]"
        clearable
        aria-label="会话状态"
        placeholder="全部状态"
      /><span class="workbench-muted">{{ filtered.length }} 个会话</span>
    </div>
    <div v-if="error" class="workbench-error" role="alert">
      {{ error }}<button class="btn btn-sm" @click="refresh">重试</button>
    </div>
    <div
      class="workbench-surface workbench-split session-split"
      :class="{ 'detail-open': mobileDetail }"
    >
      <aside class="workbench-list">
        <div class="workbench-list-scroll">
          <button
            v-for="s in filtered"
            :key="s.session_id"
            class="workbench-entry session-item"
            :class="{ active: state.selected === s.session_id }"
            @click="choose(s.session_id)"
          >
            <span class="entry-line"
              ><span>{{ s.client || "未知客户端" }}</span
              ><time>{{ time(s.last_seen_at) }}</time></span
            ><strong>{{ title(s) }}</strong
            ><small
              >{{ s.workspace || "未记录项目" }} · {{ s.session_id }}</small
            ><span class="entry-line"
              ><span
                >{{ s.request_count }} 次请求 ·
                {{ formatCost(s.estimated_cost_usd) }}</span
              ><span class="badge" :class="s.status === 'active' ? 'ok' : ''">{{
                status(s)
              }}</span></span
            >
          </button>
          <div v-if="!filtered.length" class="workbench-empty">
            {{ loading ? "加载中…" : "没有匹配的会话" }}
          </div>
        </div>
        <div v-if="sessions.length === 200" class="workbench-pagination">
          最近 200 个会话
        </div>
      </aside>
      <section class="workbench-reader">
        <template v-if="current"
          ><header class="workbench-reader-head">
            <button
              class="workbench-link workbench-back"
              @click="mobileDetail = false"
            >
              ‹ 返回会话列表
            </button>
            <div class="workbench-heading">
              <h2>{{ title(current) }}</h2>
              <button class="btn btn-sm" @click="openLogs()">
                查看会话日志 →
              </button>
            </div>
            <p class="workbench-muted">
              {{ current.client }} · {{ current.workspace || "未记录项目" }} ·
              {{ current.session_id }}
            </p>
          </header>
          <div class="workbench-reader-body">
            <div class="workbench-summary">
              <div>
                <small>请求 / 失败</small
                ><strong
                  >{{ current.request_count }}
                  <span>/ {{ failures ?? "—" }}</span></strong
                >
              </div>
              <div>
                <small>Token 用量</small
                ><strong>{{ formatTokens(current.total_tokens) }}</strong>
              </div>
              <div>
                <small>累计费用</small
                ><strong>{{ formatCost(current.estimated_cost_usd) }}</strong>
              </div>
            </div>
            <div v-if="detailError" class="workbench-error" role="alert">
              {{ detailError
              }}<button class="btn btn-sm" @click="loadDetail()">重试</button>
            </div>
            <h3 class="workbench-subtitle">模型费用构成</h3>
            <div
              v-for="m in composition?.models ?? []"
              :key="m.model"
              class="session-cost"
            >
              <span>{{ m.model }}</span
              ><span>{{ m.request_count }} 次</span
              ><strong>{{ formatCost(m.estimated_cost_usd) }}</strong>
            </div>
            <p v-if="!composition?.models.length" class="workbench-muted">
              {{ detailLoading ? "加载中…" : "暂无模型费用记录" }}
            </p>
            <div class="workbench-heading session-timeline-heading">
              <h3>调用时间线</h3>
              <span class="workbench-muted"
                >最近发生在前 · {{ requests.length }} / {{ requestTotal }}</span
              >
            </div>
            <button
              v-for="r in requests"
              :key="r.id"
              class="session-event"
              @click="openLogs(r)"
            >
              <time>{{ time(r.timestamp) }}</time
              ><span
                ><strong>{{ r.model || "未识别模型" }}</strong
                ><small
                  >{{ r.conversation_key || r.id }} ·
                  {{ formatDurationMs(r.latency_ms) }} ·
                  {{ formatTokens(r.total_tokens ?? 0) }} Token</small
                ></span
              ><span
                class="badge"
                :class="
                  r.status < 400 && (!r.outcome || r.outcome === 'ok')
                    ? 'ok'
                    : 'err'
                "
                >{{
                  r.status < 400 && (!r.outcome || r.outcome === "ok")
                    ? "成功"
                    : "异常"
                }}
                {{ r.status }}</span
              ><span>›</span>
            </button>
            <p
              v-if="!requests.length && !detailLoading"
              class="workbench-muted"
            >
              暂无保留的请求记录
            </p>
            <button
              v-if="requests.length < requestTotal"
              class="btn btn-sm timeline-more"
              :disabled="detailLoading"
              @click="loadDetail(true)"
            >
              {{ detailLoading ? "加载中…" : "加载更多请求" }}
            </button>
            <details class="session-extra">
              <summary>会话统计与对话索引</summary>
              <p class="workbench-muted">
                上下文占用
                {{
                  current.context_usage_percent == null
                    ? "—"
                    : current.context_usage_percent.toFixed(1) + "%"
                }}
                · 缓存读取 {{ formatTokens(current.cache_read_tokens) }} ·
                {{ current.conversation_count }} 个对话
              </p>
              <button
                v-for="c in current.conversations"
                :key="c.conversation_key"
                class="session-event"
                @click="
                  nav.openLogs({
                    conversation_key: c.conversation_key,
                    label: c.summary || c.model || c.conversation_key,
                    source: 'sessions',
                    client_session_id: current.session_id,
                  })
                "
              >
                <span>{{ c.summary || c.model || c.conversation_key }}</span
                ><span>{{ c.turn_count }} 轮 →</span>
              </button>
            </details>
          </div></template
        >
        <div v-else class="workbench-empty">选择会话查看详情</div>
      </section>
    </div>
  </div>
</template>
<style scoped>
.session-cost {
  display: grid;
  grid-template-columns: minmax(0, 1fr) 70px 100px;
  gap: 16px;
  padding: 12px 0;
  border-bottom: 1px solid var(--border);
  font-size: 13px;
}
.session-cost > span:first-child {
  overflow-wrap: anywhere;
}
.session-cost > span:nth-child(2) {
  color: var(--text-muted);
}
.session-cost strong {
  text-align: right;
}
.session-timeline-heading {
  margin: 26px 0 12px;
}
.session-event {
  display: flex;
  align-items: center;
  width: 100%;
  gap: 14px;
  padding: 15px 0;
  border: 0;
  border-bottom: 1px solid var(--border);
  background: none;
  text-align: left;
  color: var(--text);
  font-size: 12px;
}
.session-event:hover {
  background: var(--bg-hover);
}
.session-event time {
  width: 110px;
  color: var(--text-muted);
  font-size: 11px;
  flex-shrink: 0;
}
.session-event > span:nth-child(2) {
  flex: 1;
  min-width: 0;
}
.session-event strong {
  font-size: 13px;
  overflow-wrap: anywhere;
}
.session-event small {
  display: block;
  color: var(--text-muted);
  margin-top: 5px;
  overflow-wrap: anywhere;
}
.session-event .badge {
  flex-shrink: 0;
}
.session-extra {
  margin-top: 24px;
  border-top: 1px solid var(--border);
  padding-top: 16px;
}
.session-extra summary {
  font-size: 12px;
  cursor: pointer;
  color: var(--text-muted);
  margin-bottom: 12px;
}
.timeline-more {
  margin-top: 12px;
}
@media (max-width: 600px) {
  .session-event {
    flex-wrap: wrap;
    gap: 8px;
  }
  .session-event time {
    width: 100%;
  }
  .session-cost {
    grid-template-columns: minmax(0, 1fr) auto auto;
    gap: 8px;
  }
}
</style>
