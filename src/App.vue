<script setup lang="ts">
import { computed, onMounted, onUnmounted } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { NConfigProvider, NMessageProvider } from "naive-ui";
import AppShell from "./components/AppShell.vue";
import SystemStatusBar from "./components/SystemStatusBar.vue";
import DashboardView from "./views/DashboardView.vue";
import ModelProxiesView from "./views/ModelProxiesView.vue";
import ModelProxyEditView from "./views/ModelProxyEditView.vue";
import ModelRegistryView from "./views/ModelRegistryView.vue";
import ModelRegistryEditView from "./views/ModelRegistryEditView.vue";
import ProviderEditView from "./views/ProviderEditView.vue";
import ProvidersView from "./views/ProvidersView.vue";
import UsageView from "./views/UsageView.vue";
import SessionsView from "./views/SessionsView.vue";
import LogsView from "./views/LogsView.vue";
import DebugLogView from "./views/DebugLogView.vue";
import SettingsView from "./views/SettingsView.vue";
import { provideAppStore } from "./composables/useAppStore";
import { provideNavigation } from "./composables/useNavigation";
import { useAppearance } from "./composables/useAppearance";
import { runningInTauri } from "./services/backend";
import type { GatewayStatus } from "./types";

const store = provideAppStore();
const nav = provideNavigation();
const { naiveTheme, naiveThemeOverrides } = useAppearance();

const pageTitle = computed(() => {
  if (nav.currentView.value === "provider-edit") {
    return nav.providerEditId.value ? "编辑渠道" : "新建渠道";
  }
  if (nav.currentView.value === "model-proxy-edit") {
    return nav.modelProxyEditId.value ? "编辑混合组" : "新建混合组";
  }
  if (nav.currentView.value === "model-registry-edit") {
    return nav.modelRegistryEditId.value ? "编辑模型定义" : "添加模型定义";
  }
  return undefined;
});

const teardown: UnlistenFn[] = [];

onMounted(async () => {
  await store.bootstrap();
  if (!runningInTauri()) {
    return;
  }
  teardown.push(
    await listen<GatewayStatus>("gateway:status_changed", (event) => {
      store.applyGatewayStatus(event.payload);
    }),
  );
  teardown.push(
    await getCurrentWindow().onFocusChanged(({ payload: focused }) => {
      if (focused) {
        void store.refreshGateway();
      }
    }),
  );
});

onUnmounted(() => {
  for (const unlisten of teardown) {
    unlisten();
  }
});
</script>

<template>
  <NConfigProvider
    :theme="naiveTheme"
    :theme-overrides="naiveThemeOverrides"
    preflight-style-disabled
  >
    <NMessageProvider>
      <div class="app-root">
        <AppShell
          :current="nav.currentView.value"
          :page-title="pageTitle"
          :owns-header="nav.currentView.value === 'provider-edit'"
          :gateway-running="store.gateway.value.running"
          :gateway-url="store.gateway.value.url"
          :debug-enabled="store.settings.value.gateway_debug_log"
          @navigate="nav.navigate"
        >
          <SystemStatusBar
            v-if="nav.currentView.value !== 'provider-edit' && nav.currentView.value !== 'model-proxy-edit' && nav.currentView.value !== 'model-registry-edit'"
          />
          <DashboardView v-if="nav.currentView.value === 'dashboard'" />
          <ProvidersView v-else-if="nav.currentView.value === 'providers'" />
          <ProviderEditView v-else-if="nav.currentView.value === 'provider-edit'" />
          <ModelProxiesView v-else-if="nav.currentView.value === 'model-proxies'" />
          <ModelProxyEditView v-else-if="nav.currentView.value === 'model-proxy-edit'" />
          <ModelRegistryView v-else-if="nav.currentView.value === 'model-registry'" />
          <ModelRegistryEditView v-else-if="nav.currentView.value === 'model-registry-edit'" />
          <UsageView v-else-if="nav.currentView.value === 'usage'" />
          <SessionsView v-else-if="nav.currentView.value === 'sessions'" />
          <LogsView v-else-if="nav.currentView.value === 'logs'" />
          <DebugLogView v-else-if="nav.currentView.value === 'debug-logs'" />
          <SettingsView v-else-if="nav.currentView.value === 'settings'" />
        </AppShell>
      </div>
    </NMessageProvider>
  </NConfigProvider>
</template>
