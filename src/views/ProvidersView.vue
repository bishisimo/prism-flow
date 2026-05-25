<script setup lang="ts">
import { onMounted, ref, watch } from "vue";
import { api } from "../api";
import { useNavigation } from "../composables/useNavigation";
import { providerModelDisplayItems } from "../providerPresets";
import type { Provider, ProviderProtocol, ProviderTestResult } from "../types";

const nav = useNavigation();
const providers = ref<Provider[]>([]);
const defaultId = ref<string | null>(null);
const testingId = ref<string | null>(null);
const testResults = ref<Record<string, ProviderTestResult>>({});

async function refresh() {
  providers.value = await api.listProviders();
  defaultId.value = await api.getDefaultProviderId();
}

async function removeProvider(id: string) {
  await api.deleteProvider(id);
  await refresh();
}

async function makeDefault(id: string) {
  await api.setDefaultProvider(id);
  defaultId.value = id;
}

function formatTestSummary(result: ProviderTestResult) {
  return `${result.latency_ms}ms · ${result.message}`;
}

async function testProvider(id: string) {
  testingId.value = id;
  try {
    const result = await api.testProvider(id);
    testResults.value = { ...testResults.value, [id]: result };
  } catch (err) {
    testResults.value = {
      ...testResults.value,
      [id]: {
        ok: false,
        latency_ms: 0,
        message: err instanceof Error ? err.message : String(err),
        models: [],
      },
    };
  } finally {
    testingId.value = null;
  }
}

function protocolLabel(protocol: ProviderProtocol) {
  return protocol === "open_ai_compatible" ? "OpenAI 兼容" : "Anthropic 兼容";
}

function configuredModels(provider: Provider) {
  return providerModelDisplayItems(provider).filter((item) => item.configured);
}

watch(
  () => nav.currentView.value,
  (view) => {
    if (view === "providers") {
      void refresh();
    }
  },
);

onMounted(refresh);

defineExpose({ refresh });
</script>

<template>
  <div class="btn-row" style="margin-bottom: 16px">
    <button class="btn btn-primary" @click="nav.openProviderCreate()">添加 Provider</button>
  </div>

  <div class="panel providers-panel">
    <div class="panel-title">已注册 Provider</div>
    <table v-if="providers.length">
      <thead>
        <tr>
          <th>名称</th>
          <th>协议</th>
          <th>Base URL</th>
          <th>模型</th>
          <th>操作</th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="provider in providers" :key="provider.id">
          <td>
            <strong style="color: var(--text)">{{ provider.name }}</strong>
            <span v-if="defaultId === provider.id" class="badge default" style="margin-left: 8px">默认</span>
            <span v-if="!provider.has_api_key" class="badge err" style="margin-left: 8px">无 Key</span>
          </td>
          <td>{{ protocolLabel(provider.protocol) }}</td>
          <td>{{ provider.base_url }}</td>
          <td class="provider-models-cell">
            <div
              v-if="configuredModels(provider).length"
              class="model-inline-wrap"
              :class="{ 'has-more': configuredModels(provider).length > 1 }"
            >
              <div class="model-inline-preview">
                <span
                  v-if="configuredModels(provider)[0].tierLabel"
                  class="model-chip-tier"
                >
                  {{ configuredModels(provider)[0].tierLabel }}
                </span>
                <code class="model-chip-id" :title="configuredModels(provider)[0].id">
                  {{ configuredModels(provider)[0].id }}
                </code>
                <span v-if="configuredModels(provider).length > 1" class="model-more-count">
                  +{{ configuredModels(provider).length - 1 }}
                </span>
              </div>
              <div v-if="configuredModels(provider).length > 1" class="model-popover">
                <div
                  v-for="item in configuredModels(provider)"
                  :key="item.key"
                  class="model-chip"
                >
                  <div class="model-chip-top">
                    <span v-if="item.tierLabel" class="model-chip-tier">{{ item.tierLabel }}</span>
                    <code class="model-chip-id">{{ item.id }}</code>
                  </div>
                  <div v-if="item.aliases.length" class="model-chip-aliases">
                    <span v-for="alias in item.aliases" :key="alias" class="alias-tag">{{ alias }}</span>
                  </div>
                </div>
              </div>
            </div>
            <span v-else class="model-empty">—</span>
          </td>
          <td class="provider-actions-cell">
            <div class="provider-actions">
              <button class="btn btn-sm" @click="nav.openProviderEdit(provider.id)">编辑</button>
              <button
                class="btn btn-sm"
                :disabled="testingId === provider.id"
                @click="testProvider(provider.id)"
              >
                {{ testingId === provider.id ? "测试中…" : "测试" }}
              </button>
              <button class="btn btn-sm" @click="makeDefault(provider.id)">设为默认</button>
              <button class="btn btn-sm btn-danger" @click="removeProvider(provider.id)">删除</button>
            </div>
            <div
              v-if="testResults[provider.id]"
              class="provider-test-result compact"
              :class="testResults[provider.id].ok ? 'ok' : 'err'"
            >
              <span class="provider-test-status">
                {{ testResults[provider.id].ok ? "成功" : "失败" }}
              </span>
              <span>{{ formatTestSummary(testResults[provider.id]) }}</span>
            </div>
          </td>
        </tr>
      </tbody>
    </table>
    <div v-else class="empty">还没有 Provider。添加一个上游 API 以开始代理。</div>
  </div>
</template>

<style scoped>
.providers-panel {
  overflow-x: auto;
}

.provider-actions {
  display: grid;
  grid-template-columns: repeat(2, minmax(5rem, 1fr));
  gap: 6px;
  width: 12.5rem;
}

.provider-actions .btn {
  text-align: center;
  padding-left: 6px;
  padding-right: 6px;
  white-space: nowrap;
  min-width: 0;
}

@media (min-width: 1200px) {
  .provider-actions {
    display: flex;
    flex-wrap: nowrap;
    gap: 6px;
    width: auto;
  }

  .provider-actions .btn {
    flex: 0 0 auto;
  }
}
</style>
