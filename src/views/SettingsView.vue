<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import { useMessage } from "naive-ui";
import SettingsAppearancePanel from "../components/settings/SettingsAppearancePanel.vue";
import SettingsGatewayPanel from "../components/settings/SettingsGatewayPanel.vue";
import SettingsStoragePanel from "../components/settings/SettingsStoragePanel.vue";
import SettingsVaultPanel from "../components/settings/SettingsVaultPanel.vue";
import { useAppearance } from "../composables/useAppearance";
import { api } from "../api";
import type { AppearanceMode, AppSettings, GatewayStatus, VaultStatus } from "../types";

type SettingsSection = "appearance" | "gateway" | "vault" | "storage";

const menuItems: {
  id: SettingsSection;
  label: string;
  desc: string;
}[] = [
  { id: "appearance", label: "外观", desc: "主题与配色" },
  { id: "gateway", label: "Gateway", desc: "地址与启动" },
  { id: "vault", label: "安全与凭证", desc: "API Key 加密" },
  { id: "storage", label: "数据存储", desc: "文件位置" },
];

const activeSection = ref<SettingsSection>("appearance");
const settings = reactive<AppSettings>({
  gateway_port: 8787,
  auto_start_gateway: true,
  bind_address: "127.0.0.1",
  appearance: "dark",
});
const gateway = ref<GatewayStatus | null>(null);
const vaultStatus = ref<VaultStatus>({
  locked: false,
  uses_master_password: false,
  ready: false,
});
const saving = ref(false);
const vaultPanelRef = ref<InstanceType<typeof SettingsVaultPanel> | null>(null);

const { appearance, setAppearance } = useAppearance();
const message = useMessage();

const appearanceOptions: { value: AppearanceMode; label: string }[] = [
  { value: "light", label: "浅色" },
  { value: "dark", label: "深色" },
  { value: "system", label: "跟随系统" },
];

function selectSection(id: SettingsSection) {
  activeSection.value = id;
}

async function refreshVaultStatus() {
  vaultStatus.value = await api.getVaultStatus();
}

async function refresh() {
  Object.assign(settings, await api.getSettings());
  appearance.value = settings.appearance;
  gateway.value = await api.getGatewayStatus();
  await refreshVaultStatus();
  await vaultPanelRef.value?.refresh();
}

async function saveGatewaySettings() {
  saving.value = true;
  try {
    await api.updateSettings({ ...settings });
    message.success("Gateway 设置已保存。若 Gateway 正在运行，请重启以应用新端口。");
    gateway.value = await api.getGatewayStatus();
  } catch (err) {
    message.error(String(err));
  } finally {
    saving.value = false;
  }
}

async function onAppearanceChange(mode: AppearanceMode) {
  try {
    settings.appearance = mode;
    await setAppearance(mode);
    message.success("外观已更新");
  } catch (err) {
    message.error(String(err));
    await refresh();
  }
}

function onVaultUpdated(status: VaultStatus) {
  vaultStatus.value = status;
}

onMounted(refresh);

defineExpose({ refresh });
</script>

<template>
  <div class="settings-layout">
    <nav class="settings-menu" aria-label="设置模块">
      <button
        v-for="item in menuItems"
        :key="item.id"
        type="button"
        class="settings-menu-item"
        :class="{ active: activeSection === item.id }"
        @click="selectSection(item.id)"
      >
        <span class="settings-menu-label">
          {{ item.label }}
          <span
            v-if="item.id === 'vault' && vaultStatus.locked"
            class="settings-menu-badge"
          >
            已锁定
          </span>
        </span>
        <span class="settings-menu-desc">{{ item.desc }}</span>
      </button>
    </nav>

    <div class="settings-content">
      <SettingsAppearancePanel
        v-if="activeSection === 'appearance'"
        :appearance="appearance"
        :options="appearanceOptions"
        @change="onAppearanceChange"
      />
      <SettingsGatewayPanel
        v-else-if="activeSection === 'gateway'"
        :settings="settings"
        :gateway="gateway"
        :saving="saving"
        @save="saveGatewaySettings"
      />
      <SettingsVaultPanel
        v-else-if="activeSection === 'vault'"
        ref="vaultPanelRef"
        @updated="onVaultUpdated"
      />
      <SettingsStoragePanel v-else-if="activeSection === 'storage'" />
    </div>
  </div>
</template>

<style scoped>
.settings-layout {
  display: grid;
  grid-template-columns: 200px minmax(0, 1fr);
  gap: 0;
  min-height: 360px;
  border: 1px solid var(--border-subtle);
  border-radius: var(--radius);
  background: var(--bg-panel);
  overflow: hidden;
}

.settings-menu {
  display: flex;
  flex-direction: column;
  gap: 4px;
  padding: 12px 10px;
  border-right: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
}

.settings-menu-item {
  display: flex;
  flex-direction: column;
  align-items: flex-start;
  gap: 2px;
  width: 100%;
  padding: 10px 12px;
  border: none;
  border-radius: 8px;
  background: transparent;
  color: var(--text-muted);
  text-align: left;
  transition: background 0.15s, color 0.15s;
}

.settings-menu-item:hover {
  background: var(--accent-soft);
  color: var(--text);
}

.settings-menu-item.active {
  background: var(--accent-soft);
  color: var(--text);
}

.settings-menu-item.active .settings-menu-label {
  color: var(--accent);
  font-weight: 600;
}

.settings-menu-label {
  font-size: 13px;
  line-height: 1.3;
  display: flex;
  align-items: center;
  gap: 6px;
}

.settings-menu-desc {
  font-size: 11px;
  opacity: 0.85;
  line-height: 1.3;
}

.settings-menu-badge {
  font-size: 10px;
  font-weight: 500;
  padding: 1px 6px;
  border-radius: 999px;
  background: var(--amber);
  color: #1a1200;
}

:root[data-theme="dark"] .settings-menu-badge {
  color: #1a1200;
}

.settings-content {
  padding: 24px 28px;
  overflow-y: auto;
  overscroll-behavior: contain;
}

@media (max-width: 720px) {
  .settings-layout {
    grid-template-columns: 1fr;
    grid-template-rows: auto 1fr;
  }

  .settings-menu {
    flex-direction: row;
    overflow-x: auto;
    border-right: none;
    border-bottom: 1px solid var(--border-subtle);
    padding: 8px;
  }

  .settings-menu-item {
    flex: 0 0 auto;
    min-width: 120px;
  }

  .settings-content {
    padding: 16px;
  }
}
</style>
