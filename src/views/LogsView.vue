<script setup lang="ts">
import { onMounted, ref } from "vue";
import { listen } from "@tauri-apps/api/event";
import { api } from "../api";
import type { RequestLogEntry } from "../types";

const logs = ref<RequestLogEntry[]>([]);

async function refresh() {
  logs.value = await api.getRequestLogs(200);
}

onMounted(async () => {
  await refresh();
  await listen("gateway:request_completed", () => {
    void refresh();
  });
});

defineExpose({ refresh });
</script>

<template>
  <div class="panel">
    <div class="panel-title">请求日志</div>
    <table v-if="logs.length">
      <thead>
        <tr>
          <th>时间</th>
          <th>方法</th>
          <th>路径</th>
          <th>Workspace</th>
          <th>Profile</th>
          <th>Provider</th>
          <th>模型</th>
          <th>Token</th>
          <th>状态</th>
          <th>延迟</th>
          <th>错误</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="log in logs" :key="log.id">
          <td>{{ new Date(log.timestamp).toLocaleString() }}</td>
          <td>{{ log.method }}</td>
          <td>{{ log.path }}</td>
          <td>{{ log.workspace ?? "—" }}</td>
          <td>{{ log.profile_id ?? "—" }}</td>
          <td>{{ log.provider_id ?? "—" }}</td>
          <td>{{ log.model ?? "—" }}</td>
          <td>{{ log.total_tokens?.toLocaleString() ?? "—" }}</td>
          <td>
            <span class="badge" :class="log.status < 400 ? 'ok' : 'err'">{{ log.status }}</span>
          </td>
          <td>{{ log.latency_ms }}ms</td>
          <td>{{ log.error ?? "—" }}</td>
        </tr>
      </tbody>
    </table>
    <div v-else class="empty">暂无日志。</div>
  </div>
</template>
