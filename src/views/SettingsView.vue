<script setup lang="ts">
import { onMounted, reactive, ref } from "vue";
import { useMessage } from "naive-ui";
import SettingsAppearancePanel from "../components/settings/SettingsAppearancePanel.vue";
import SettingsArchivePanel from "../components/settings/SettingsArchivePanel.vue";
import SettingsGatewayPanel from "../components/settings/SettingsGatewayPanel.vue";
import SettingsStoragePanel from "../components/settings/SettingsStoragePanel.vue";
import SettingsVaultPanel from "../components/settings/SettingsVaultPanel.vue";
import { useAppearance } from "../composables/useAppearance";
import { api } from "../api";
import type { AppearanceMode, AppSettings, GatewayStatus, VaultStatus } from "../types";

type SettingsSection = "appearance" | "gateway" | "vault" | "archive" | "storage";

const iconMap: Record<SettingsSection, string> = {
  appearance: `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.22 2h-.44a2 2 0 0 0-2 2v.18a2 2 0 0 1-1 1.73l-.43.25a2 2 0 0 1-2 0l-.15-.08a2 2 0 0 0-2.73.73l-.22.38a2 2 0 0 0 .73 2.73l.15.1a2 2 0 0 1 1 1.72v.51a2 2 0 0 1-1 1.74l-.15.09a2 2 0 0 0-.73 2.73l.22.38a2 2 0 0 0 2.73.73l.15-.08a2 2 0 0 1 2 0l.43.25a2 2 0 0 1 1 1.73V20a2 2 0 0 0 2 2h.44a2 2 0 0 0 2-2v-.18a2 2 0 0 1 1-1.73l.43-.25a2 2 0 0 1 2 0l.15.08a2 2 0 0 0 2.73-.73l.22-.39a2 2 0 0 0-.73-2.73l-.15-.08a2 2 0 0 1-1-1.74v-.5a2 2 0 0 1 1-1.74l.15-.09a2 2 0 0 0 .73-2.73l-.22-.38a2 2 0 0 0-2.73-.73l-.15.08a2 2 0 0 1-2 0l-.43-.25a2 2 0 0 1-1-1.73V4a2 2 0 0 0-2-2z"/><circle cx="12" cy="12" r="3"/></svg>`,
  gateway: `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M15 3h4a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2h-4"/><polyline points="10 17 15 12 10 7"/><line x1="15" y1="12" x2="3" y2="12"/></svg>`,
  vault: `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect width="18" height="11" x="3" y="11" rx="2" ry="2"/><path d="M7 11V7a5 5 0 0 1 10 0v4"/></svg>`,
  storage: `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><ellipse cx="12" cy="5" rx="9" ry="3"/><path d="M3 5v14a9 3 0 0 0 18 0V5"/><path d="M3 12a9 3 0 0 0 18 0"/></svg>`,
  archive: `<svg xmlns="http://www.w3.org/2000/svg" width="16" height="16" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><polyline points="21 8 21 21 3 21 3 8"/><rect x="1" y="3" width="22" height="5"/><line x1="10" y1="12" x2="14" y2="12"/></svg>`,
};

const menuItems: {
  id: SettingsSection;
  label: string;
  desc: string;
}[] = [
  { id: "appearance", label: "外观", desc: "主题与配色" },
  { id: "gateway", label: "Gateway", desc: "地址与启动" },
  { id: "vault", label: "安全与凭证", desc: "API Key 加密" },
  { id: "archive", label: "日志归档", desc: "清理过期请求详情" },
  { id: "storage", label: "数据存储", desc: "文件位置" },
];

const activeSection = ref<SettingsSection>("appearance");
const settings = reactive<AppSettings>({
  gateway_port: 8787,
  auto_start_gateway: true,
  bind_address: "127.0.0.1",
  appearance: "dark",
  archive_after_days: 0,
  compress_details: false,
  gateway_debug_log: false,
  close_to_tray: true,
  provider_switch_mode: "follow_default",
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

async function onArchiveUpdate(days: number) {
  settings.archive_after_days = days;
  try {
    await api.updateSettings({ ...settings });
    message.success(days === 0 ? "已关闭自动归档" : `已设置 ${days} 天后自动归档`);
  } catch (err) {
    message.error(String(err));
    await refresh();
  }
}

async function onCompressToggle(enabled: boolean) {
  settings.compress_details = enabled;
  try {
    await api.updateSettings({ ...settings });
  } catch (err) {
    message.error(String(err));
    settings.compress_details = !enabled;
  }
}

async function onDebugToggle(enabled: boolean) {
  settings.gateway_debug_log = enabled;
  try {
    await api.updateSettings({ ...settings });
    message.success(enabled ? "已启用调试日志" : "已关闭调试日志");
  } catch (err) {
    message.error(String(err));
    settings.gateway_debug_log = !enabled;
  }
}

onMounted(refresh);

defineExpose({ refresh });
</script>

<template>
  <div class="settings-layout">
    <nav class="settings-menu" aria-label="设置模块">
      <div class="settings-menu-header">设置</div>
      <button
        v-for="item in menuItems"
        :key="item.id"
        type="button"
        class="settings-menu-item"
        :class="{ active: activeSection === item.id }"
        @click="selectSection(item.id)"
      >
        <span class="settings-menu-icon" v-html="iconMap[item.id]" />
        <span class="settings-menu-text">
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
        </span>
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
        :saving="saving"
        @save="saveGatewaySettings"
        @toggle-debug="onDebugToggle"
      />
      <SettingsVaultPanel
        v-else-if="activeSection === 'vault'"
        ref="vaultPanelRef"
        @updated="onVaultUpdated"
      />
      <SettingsArchivePanel
        v-else-if="activeSection === 'archive'"
        :archive-after-days="settings.archive_after_days"
        :compress-details="settings.compress_details"
        @update="onArchiveUpdate"
        @toggle-compress="onCompressToggle"
      />
      <SettingsStoragePanel v-else-if="activeSection === 'storage'" />
    </div>
  </div>
</template>

<style scoped>
.settings-layout {
  display: grid;
  grid-template-columns: 220px minmax(0, 1fr);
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
  gap: 2px;
  padding: 14px 10px;
  border-right: 1px solid var(--border-subtle);
  background: var(--bg-elevated);
}

.settings-menu-header {
  font-size: 0.72rem;
  font-weight: 600;
  text-transform: uppercase;
  letter-spacing: 0.08em;
  color: var(--text-dim);
  padding: 4px 14px 10px;
}

.settings-menu-item {
  display: flex;
  align-items: flex-start;
  gap: 10px;
  width: 100%;
  padding: 10px 12px;
  border: none;
  border-radius: var(--radius-sm);
  background: transparent;
  color: var(--text-muted);
  text-align: left;
  transition:
    background var(--transition),
    color var(--transition);
  position: relative;
}

.settings-menu-item:hover {
  background: var(--bg-hover);
  color: var(--text);
}

.settings-menu-item.active {
  background: var(--accent-soft);
  color: var(--text);
}

.settings-menu-item.active::before {
  content: "";
  position: absolute;
  inset: 6px auto 6px 0;
  width: 3px;
  border-radius: 0 3px 3px 0;
  background: var(--accent);
}

.settings-menu-icon {
  display: flex;
  align-items: center;
  justify-content: center;
  width: 18px;
  height: 18px;
  flex-shrink: 0;
  margin-top: 1px;
  opacity: 0.6;
  transition: opacity var(--transition), color var(--transition);
}

.settings-menu-item:hover .settings-menu-icon,
.settings-menu-item.active .settings-menu-icon {
  opacity: 1;
}

.settings-menu-item.active .settings-menu-icon {
  color: var(--accent);
}

.settings-menu-text {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-width: 0;
}

.settings-menu-label {
  font-size: 13px;
  font-weight: 500;
  line-height: 1.3;
  display: flex;
  align-items: center;
  gap: 6px;
}

.settings-menu-item.active .settings-menu-label {
  color: var(--accent);
  font-weight: 600;
}

.settings-menu-desc {
  font-size: 11px;
  color: var(--text-dim);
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

@media (max-width: 1080px) {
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
    gap: 4px;
  }

  .settings-menu-header {
    display: none;
  }

  .settings-menu-item {
    flex: 0 0 auto;
    min-width: 100px;
    padding: 8px 12px;
  }

  .settings-menu-item.active::before {
    inset: auto auto 0 6px;
    right: 6px;
    width: auto;
    height: 3px;
    border-radius: 3px 3px 0 0;
  }

  .settings-menu-icon {
    display: none;
  }

  .settings-content {
    padding: 16px;
  }
}
</style>
