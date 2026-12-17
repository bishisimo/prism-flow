<script setup lang="ts">
import { computed } from "vue";
import LogContentTree from "../LogContentTree.vue";
import type { CapturedHeader, RequestLogDetailView } from "../../types";

const props = defineProps<{
  detail: RequestLogDetailView;
}>();

const requestHeaders = computed(() => props.detail.request_headers ?? []);
const responseHeaders = computed(() => props.detail.response_headers ?? []);
const hasWire = computed(
  () =>
    requestHeaders.value.length > 0 ||
    Boolean(props.detail.request_body) ||
    responseHeaders.value.length > 0 ||
    Boolean(props.detail.response_body),
);

function headerRows(headers: CapturedHeader[]) {
  return headers;
}
</script>

<template>
  <p v-if="!hasWire && detail.log.detail_present === false" class="wire-note">
    这条记录的报文已经归档，只保留了统计信息。
  </p>
  <p
    v-else-if="!requestHeaders.length && !responseHeaders.length && (detail.request_body || detail.response_body)"
    class="wire-note"
  >
    请求头只留在内存里，最近 10 条。这条已经不在缓冲中，或应用重启后已清空。
  </p>
  <p v-else-if="!hasWire" class="wire-note">
    这条记录没有原始报文。下面是当时解析出的消息。
  </p>

  <section v-if="requestHeaders.length" class="wire-section">
    <h3>请求头</h3>
    <dl class="header-list">
      <div v-for="header in headerRows(requestHeaders)" :key="`req-${header.name}`">
        <dt>{{ header.name }}</dt>
        <dd>{{ header.value || "—" }}</dd>
      </div>
    </dl>
  </section>

  <section v-if="detail.request_body" class="wire-section">
    <h3>请求体</h3>
    <pre class="wire-body">{{ detail.request_body }}</pre>
  </section>

  <section v-if="responseHeaders.length" class="wire-section">
    <h3>响应头</h3>
    <dl class="header-list">
      <div v-for="header in headerRows(responseHeaders)" :key="`res-${header.name}`">
        <dt>{{ header.name }}</dt>
        <dd>{{ header.value || "—" }}</dd>
      </div>
    </dl>
  </section>

  <section v-if="detail.response_body" class="wire-section">
    <h3>响应</h3>
    <pre class="wire-body">{{ detail.response_body }}</pre>
  </section>

  <section v-if="!hasWire && detail.request_messages.length" class="wire-section">
    <h3>请求消息</h3>
    <LogContentTree :nodes="detail.request_messages" />
  </section>
  <section v-if="!hasWire && detail.response" class="wire-section">
    <h3>{{ detail.response.kind === "error" ? "错误响应" : "响应" }}</h3>
    <LogContentTree :nodes="[detail.response]" />
  </section>
</template>

<style scoped>
.wire-note {
  margin: 0 0 12px;
  color: var(--text-muted);
  font-size: 0.82rem;
  line-height: 1.5;
}

.wire-section {
  margin-top: 16px;
}

.wire-section h3 {
  margin: 0 0 8px;
  font-size: 0.78rem;
  font-weight: 650;
  color: var(--text-dim);
}

.header-list {
  margin: 0;
  display: grid;
  gap: 6px;
}

.header-list div {
  display: grid;
  grid-template-columns: minmax(8rem, 14rem) minmax(0, 1fr);
  gap: 8px 12px;
  font-size: 0.78rem;
}

.header-list dt {
  margin: 0;
  color: var(--text-dim);
  font-family: var(--mono);
  word-break: break-all;
}

.header-list dd {
  margin: 0;
  color: var(--text);
  font-family: var(--mono);
  word-break: break-all;
}

.wire-body {
  margin: 0;
  max-height: 360px;
  overflow: auto;
  padding: 10px 12px;
  border-radius: var(--radius-sm);
  border: 1px solid var(--border-subtle);
  background: var(--bg);
  color: var(--text);
  font-family: var(--mono);
  font-size: 0.75rem;
  line-height: 1.45;
  white-space: pre-wrap;
  word-break: break-word;
}
</style>
