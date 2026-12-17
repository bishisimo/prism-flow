<script setup lang="ts">
import { computed, onMounted, onBeforeUnmount, reactive, ref } from "vue";
import { useMessage } from "naive-ui";
import SettingsAppearancePanel from "../components/settings/SettingsAppearancePanel.vue";
import SettingsArchivePanel from "../components/settings/SettingsArchivePanel.vue";
import SettingsGatewayPanel from "../components/settings/SettingsGatewayPanel.vue";
import SettingsStoragePanel from "../components/settings/SettingsStoragePanel.vue";
import SettingsVaultPanel from "../components/settings/SettingsVaultPanel.vue";
import { registerLeaveGuard } from "../composables/useLeaveGuard";
import { useAppStore } from "../composables/useAppStore";
import { useAppearance, applyAppearancePalette } from "../composables/useAppearance";
import { api } from "../api";
import type { AppearanceMode, AppSettings, GatewayStatus, Provider, VaultStatus } from "../types";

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
  { id: "appearance", label: "外观配色", desc: "主题与配色" },
  { id: "gateway", label: "本地网关", desc: "地址与启动" },
  { id: "vault", label: "安全与凭证", desc: "API Key 加密" },
  { id: "archive", label: "日志与归档", desc: "清理过期请求详情" },
  { id: "storage", label: "数据存储", desc: "文件位置" },
];

const activeSection = ref<SettingsSection>("appearance");
const settings = reactive<AppSettings>({
  gateway_port: 8787,
  auto_start_gateway: true,
  bind_address: "127.0.0.1",
  appearance: "dark",
  archive_after_days: 0,
  gateway_debug_log: false,
  close_to_tray: true,
  passthrough_provider_id: null,
});
function gatewayDraft() {
  return { gateway_port: settings.gateway_port, bind_address: settings.bind_address, auto_start_gateway: settings.auto_start_gateway, close_to_tray: settings.close_to_tray, passthrough_provider_id: settings.passthrough_provider_id ?? null };
}
const savedGateway = ref("");
const gatewayDirty = computed(() => savedGateway.value !== "" && JSON.stringify(gatewayDraft()) !== savedGateway.value);
registerLeaveGuard(() => !gatewayDirty.value || window.confirm("网关设置尚未保存，放弃修改？"));
function beforeUnload(event: BeforeUnloadEvent) { if (gatewayDirty.value) { event.preventDefault(); event.returnValue = ""; } }
onMounted(() => window.addEventListener("beforeunload", beforeUnload));
onBeforeUnmount(() => window.removeEventListener("beforeunload", beforeUnload));
const gateway = ref<GatewayStatus | null>(null);
const vaultStatus = ref<VaultStatus>({
  locked: false,
  uses_master_password: false,
  ready: false,
});
const saving = ref(false);
const providers = ref<Provider[]>([]);
const vaultPanelRef = ref<InstanceType<typeof SettingsVaultPanel> | null>(null);

const store = useAppStore();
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
  const [nextSettings, nextProviders] = await Promise.all([
    api.getSettings(),
    api.listProviders(),
  ]);
  Object.assign(settings, nextSettings);
  savedGateway.value = JSON.stringify(gatewayDraft());
  providers.value = nextProviders;
  appearance.value = settings.appearance;
  applyAppearancePalette(settings.appearance_palette);
  gateway.value = await api.getGatewayStatus();
  await refreshVaultStatus();
  await vaultPanelRef.value?.refresh();
}

async function saveGatewaySettings() {
  saving.value = true;
  try {
    if (!Number.isInteger(settings.gateway_port) || settings.gateway_port < 1024 || settings.gateway_port > 65535 || !settings.bind_address.trim()) throw new Error("请填写有效地址和 1024–65535 的端口");
    const saved = await api.patchSettings({ gateway_port: settings.gateway_port, bind_address: settings.bind_address.trim(), auto_start_gateway: settings.auto_start_gateway, close_to_tray: settings.close_to_tray, passthrough_provider_id: settings.passthrough_provider_id });
    store.applySettings(saved);
    savedGateway.value = JSON.stringify(gatewayDraft());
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
  }
}

function onVaultUpdated(status: VaultStatus) {
  vaultStatus.value = status;
}

async function onArchiveUpdate(days: number) {
  const previous = settings.archive_after_days;
  settings.archive_after_days = days;
  try {
    store.applySettings(await api.patchSettings({ archive_after_days: days }));
    message.success(days === 0 ? "已关闭自动归档" : `已设置 ${days} 天后自动归档`);
  } catch (err) {
    message.error(String(err));
    settings.archive_after_days = previous;
  }
}

async function onDebugToggle(enabled: boolean) {
  settings.gateway_debug_log = enabled;
  try {
    store.applySettings(await api.patchSettings({ gateway_debug_log: enabled }));
    message.success(enabled ? "已启用调试日志" : "已关闭调试日志");
  } catch (err) {
    message.error(String(err));
    settings.gateway_debug_log = !enabled;
  }
}

onMounted(() => refresh().catch(err => message.error(String(err))));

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
        :aria-current="activeSection === item.id ? 'page' : undefined"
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
        :providers="providers"
        @save="saveGatewaySettings"
        @toggle-debug="onDebugToggle"
      />
      <SettingsVaultPanel
        v-else-if="activeSection === 'vault'"
        ref="vaultPanelRef"
        @updated="onVaultUpdated"
      />
      <div v-else-if="activeSection === 'archive'">
      <label class="debug-toggle"><input type="checkbox" :checked="settings.gateway_debug_log" @change="onDebugToggle(($event.target as HTMLInputElement).checked)" />启用调试日志</label>
      <SettingsArchivePanel
        :archive-after-days="settings.archive_after_days"
        @update="onArchiveUpdate"
      />
      </div>
      <SettingsStoragePanel v-else-if="activeSection === 'storage'" />
    </div>
  </div>
</template>

<style scoped>
.debug-toggle { display: flex; gap: 8px; align-items: center; font-size: 13px; margin-bottom: 20px; }

.settings-layout {
  display: grid;
  grid-template-columns: 170px minmax(0, 1fr);
  gap: 14px;
  width: 100%;
  max-width: 1180px;
  margin-inline: auto;
  flex: 1;
  min-height: 0;
  overflow: hidden;
}

.settings-menu {
  display: flex;
  flex-direction: column;
  gap: 2px;
  min-height: 0;
  padding: 10px;
  border: 1px solid var(--border);
  border-radius: 7px;
  background: var(--bg-panel);
  align-self: start;
  overflow-y: auto;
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
  align-self: start;
  max-height: 100%;
  min-width: 0;
  min-height: 0;
  padding: 20px;
  border: 1px solid var(--border);
  border-radius: 7px;
  background: var(--bg-panel);
  overflow-y: auto;
  overscroll-behavior: contain;
}

@media (max-width: 1080px) {
  .settings-layout {
    grid-template-columns: minmax(0, 1fr);
    grid-template-rows: auto minmax(0, 1fr);
  }

  .settings-menu {
    width: 100%;
    min-width: 0;
    flex-direction: row;
    flex-wrap: wrap;
    border-right: none;
    border-bottom: 1px solid var(--border-subtle);
    padding: 8px;
    gap: 4px;
  }


  .settings-menu-item {
    flex: 0 0 auto;
    width: auto;
    min-width: 0;
    padding: 8px 10px;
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
  align-self: start;
  max-height: 100%;
  min-width: 0;
    padding: 16px;
  }
}
</style>
