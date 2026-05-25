<script setup lang="ts">
import { computed, onMounted } from "vue";
import { NConfigProvider, NMessageProvider } from "naive-ui";
import AppShell from "./components/AppShell.vue";
import SystemStatusBar from "./components/SystemStatusBar.vue";
import DashboardView from "./views/DashboardView.vue";
import ProviderEditView from "./views/ProviderEditView.vue";
import ProvidersView from "./views/ProvidersView.vue";
import ProjectsView from "./views/ProjectsView.vue";
import UsageView from "./views/UsageView.vue";
import LogsView from "./views/LogsView.vue";
import SettingsView from "./views/SettingsView.vue";
import { provideAppStore } from "./composables/useAppStore";
import { provideNavigation } from "./composables/useNavigation";
import { useAppearance } from "./composables/useAppearance";

const store = provideAppStore();
const nav = provideNavigation();
const { naiveTheme } = useAppearance();

const pageTitle = computed(() => {
  if (nav.currentView.value === "provider-edit") {
    return nav.providerEditId.value ? "编辑 Provider" : "新建 Provider";
  }
  return undefined;
});

onMounted(() => {
  void store.bootstrap();
});
</script>

<template>
  <NConfigProvider :theme="naiveTheme">
    <NMessageProvider>
      <div class="app-root">
        <AppShell
          :current="nav.currentView.value"
          :page-title="pageTitle"
          :gateway-running="store.gateway.value.running"
          :gateway-url="store.gateway.value.url"
          @navigate="nav.navigate"
        >
          <SystemStatusBar v-if="nav.currentView.value !== 'provider-edit'" />
          <DashboardView v-if="nav.currentView.value === 'dashboard'" />
          <ProvidersView v-else-if="nav.currentView.value === 'providers'" />
          <ProviderEditView v-else-if="nav.currentView.value === 'provider-edit'" />
          <ProjectsView v-else-if="nav.currentView.value === 'projects'" />
          <UsageView v-else-if="nav.currentView.value === 'usage'" />
          <LogsView v-else-if="nav.currentView.value === 'logs'" />
          <SettingsView v-else-if="nav.currentView.value === 'settings'" />
        </AppShell>
      </div>
    </NMessageProvider>
  </NConfigProvider>
</template>
