<script setup lang="ts">
import { onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type {
  ClientSetup,
  GatewayStatus,
  RequestLogEntry,
  SelfCheckCommand,
  SelfCheckReport,
} from "../types";

const gateway = ref<GatewayStatus | null>(null);
const clientSetup = ref<ClientSetup | null>(null);
const logs = ref<RequestLogEntry[]>([]);
const profileCount = ref(0);
const providerCount = ref(0);
const loading = ref(false);
const checking = ref(false);
const includeUpstream = ref(false);
const selfCheck = ref<SelfCheckReport | null>(null);
const shellCommands = ref<SelfCheckCommand[]>([]);
const message = ref("");

async function refresh() {
  gateway.value = await api.getGatewayStatus();
  clientSetup.value = await api.getClientSetup();
  logs.value = await api.getRequestLogs(8);
  const [profiles, providers] = await Promise.all([
    api.listProjectProfiles(),
    api.listProviders(),
  ]);
  profileCount.value = profiles.filter((p) => p.enabled).length;
  providerCount.value = providers.filter((p) => p.enabled).length;
  shellCommands.value = await api.getGatewaySelfCheckCommands();
}

async function runSelfCheck() {
  checking.value = true;
  message.value = "";
  try {
    selfCheck.value = await api.runGatewaySelfCheck(includeUpstream.value);
    message.value = selfCheck.value.ok ? "自检通过" : "自检发现问题，请查看详情";
  } catch (err) {
    message.value = String(err);
  } finally {
    checking.value = false;
  }
}

async function copyShellCommands() {
  const text = shellCommands.value.map((item) => `# ${item.name}\n${item.command}`).join("\n\n");
  await navigator.clipboard.writeText(text);
  message.value = "自检命令已复制到剪贴板";
}

async function toggleGateway() {
  loading.value = true;
  message.value = "";
  try {
    gateway.value = gateway.value?.running
      ? await api.stopGateway()
      : await api.startGateway();
    clientSetup.value = await api.getClientSetup();
  } catch (err) {
    message.value = String(err);
  } finally {
    loading.value = false;
  }
}

async function copyEnv() {
  if (!clientSetup.value) return;
  const headers = clientSetup.value.routing_headers ?? {};
  const workspace = headers["X-Code-Flow-Workspace"] ?? "/path/to/your/project";
  const text = `# Claude Code
export ANTHROPIC_BASE_URL="${clientSetup.value.anthropic.ANTHROPIC_BASE_URL}"
export ANTHROPIC_API_KEY="${clientSetup.value.anthropic.ANTHROPIC_API_KEY}"

# Codex / OpenAI 客户端
export OPENAI_BASE_URL="${clientSetup.value.openai.OPENAI_BASE_URL}"
export OPENAI_API_KEY="${clientSetup.value.openai.OPENAI_API_KEY}"

# 项目路由（HTTP Header，按需替换路径）
# X-Code-Flow-Workspace: ${workspace}
# X-Code-Flow-Client: codex | claude-code | default`;
  await navigator.clipboard.writeText(text);
  message.value = "环境变量已复制到剪贴板";
}

onMounted(async () => {
  await refresh();
  await listen<RequestLogEntry>("gateway:request_completed", () => {
    void refresh();
  });
});

defineExpose({ refresh });
</script>

<template>
  <div class="grid-3">
    <div class="metric">
      <div class="metric-val">{{ gateway?.running ? "运行中" : "已停止" }}</div>
      <div class="metric-label">Gateway 状态</div>
    </div>
    <div class="metric">
      <div class="metric-val">{{ providerCount }}</div>
      <div class="metric-label">已启用 Provider</div>
    </div>
    <div class="metric">
      <div class="metric-val">{{ profileCount }}</div>
      <div class="metric-label">项目路由 Profile</div>
    </div>
  </div>

  <div class="panel">
    <div class="panel-title">Gateway 控制</div>
    <div class="btn-row">
      <button class="btn btn-primary" :disabled="loading" @click="toggleGateway">
        {{ gateway?.running ? "停止 Gateway" : "启动 Gateway" }}
      </button>
      <button class="btn" :disabled="!clientSetup" @click="copyEnv">复制客户端环境变量</button>
    </div>
    <p v-if="message" style="margin-top: 12px; color: var(--text-muted); font-size: 0.88rem">
      {{ message }}
    </p>
  </div>

  <div class="panel">
    <div class="panel-title">Gateway 自检</div>
    <div class="btn-row">
      <button class="btn btn-primary" :disabled="checking" @click="runSelfCheck">
        {{ checking ? "自检中…" : "运行自检" }}
      </button>
      <button class="btn" :disabled="!shellCommands.length" @click="copyShellCommands">
        复制 curl 命令
      </button>
      <label class="checkbox-row">
        <input v-model="includeUpstream" type="checkbox" />
        包含上游 Provider 连通性测试
      </label>
    </div>

    <table v-if="selfCheck" style="margin-top: 14px">
      <thead>
        <tr>
          <th>检查项</th>
          <th>结果</th>
          <th>延迟</th>
          <th>说明</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="item in selfCheck.checks" :key="item.id">
          <td>{{ item.name }}</td>
          <td>
            <span class="badge" :class="item.ok ? 'ok' : 'err'">{{ item.ok ? "通过" : "失败" }}</span>
          </td>
          <td>{{ item.latency_ms }}ms</td>
          <td>{{ item.message }}</td>
        </tr>
      </tbody>
    </table>

    <div v-if="shellCommands.length" style="margin-top: 14px">
      <div class="panel-title" style="font-size: 0.92rem">终端自检命令</div>
      <div
        v-for="item in shellCommands"
        :key="item.name"
        class="code-block"
        style="margin-top: 8px"
      >
        # {{ item.name }}
        {{ item.command }}
      </div>
    </div>
  </div>

  <div class="grid-2">
    <div class="panel">
      <div class="panel-title">Claude Code 接入</div>
      <div class="code-block">{{ clientSetup?.claude_code_hint }}</div>
      <div class="code-block" style="margin-top: 10px">
        ANTHROPIC_BASE_URL={{ clientSetup?.anthropic.ANTHROPIC_BASE_URL }}
      </div>
    </div>
    <div class="panel">
      <div class="panel-title">Codex / OpenAI 接入</div>
      <div class="code-block">{{ clientSetup?.codex_hint }}</div>
      <div class="code-block" style="margin-top: 10px">
        OPENAI_BASE_URL={{ clientSetup?.openai.OPENAI_BASE_URL }}
      </div>
    </div>
  </div>

  <div class="panel">
    <div class="panel-title">项目路由 Header</div>
    <div class="code-block">
      X-Code-Flow-Workspace: {{ clientSetup?.routing_headers?.["X-Code-Flow-Workspace"] ?? "/path/to/project" }}
      X-Code-Flow-Client: {{ clientSetup?.routing_headers?.["X-Code-Flow-Client"] ?? "codex | claude-code | default" }}
    </div>
    <p style="margin-top: 10px; color: var(--text-dim); font-size: 0.82rem">
      在「项目路由」页配置匹配规则后，客户端发送上述 Header 即可按 workspace 分流。
    </p>
  </div>

  <div class="panel">
    <div class="panel-title">最近请求</div>
    <table v-if="logs.length">
      <thead>
        <tr>
          <th>时间</th>
          <th>路径</th>
          <th>Workspace</th>
          <th>模型</th>
          <th>状态</th>
          <th>延迟</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="log in logs" :key="log.id">
          <td>{{ new Date(log.timestamp).toLocaleTimeString() }}</td>
          <td>{{ log.path }}</td>
          <td>{{ log.workspace ?? "—" }}</td>
          <td>{{ log.model ?? "—" }}</td>
          <td>
            <span class="badge" :class="log.status < 400 ? 'ok' : 'err'">{{ log.status }}</span>
          </td>
          <td>{{ log.latency_ms }}ms</td>
        </tr>
      </tbody>
    </table>
    <div v-else class="empty">暂无请求记录。启动 Gateway 并配置 Provider 后开始代理。</div>
  </div>
</template>
