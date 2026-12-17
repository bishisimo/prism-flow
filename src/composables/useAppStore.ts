import { computed, inject, provide, readonly, ref } from "vue";
import { api } from "../api";
import { formatBackendError, runningInTauri } from "../services/backend";
import { applyAppearanceMode, applyAppearancePalette, readCachedAppearance } from "./useAppearance";
import type {
  AppSettings,
  BootstrapSnapshot,
  GatewayStatus,
  VaultStatus,
} from "../types";

export type BootPhase = "shell" | "connecting" | "ready" | "degraded";

const APP_STORE_KEY = Symbol("prism-flow-app-store");

const DEFAULT_SETTINGS: AppSettings = {
  gateway_port: 8787,
  auto_start_gateway: true,
  bind_address: "127.0.0.1",
  appearance: readCachedAppearance(),
  archive_after_days: 0,
  gateway_debug_log: false,
  close_to_tray: true,
};

const DEFAULT_GATEWAY = (settings: AppSettings): GatewayStatus => ({
  running: false,
  port: settings.gateway_port,
  bind_address: settings.bind_address,
  url: `http://${settings.bind_address}:${settings.gateway_port}`,
});

const DEFAULT_VAULT: VaultStatus = {
  locked: false,
  uses_master_password: false,
  ready: false,
};

function createAppStore() {
  const phase = ref<BootPhase>("shell");
  const bootError = ref<string | null>(null);
  const settings = ref<AppSettings>({ ...DEFAULT_SETTINGS });
  const gateway = ref<GatewayStatus>(DEFAULT_GATEWAY(settings.value));
  const vault = ref<VaultStatus>({ ...DEFAULT_VAULT });

  const isReady = computed(() => phase.value === "ready" || phase.value === "degraded");
  const isConnecting = computed(() => phase.value === "connecting");

  function applySnapshot(snapshot: BootstrapSnapshot) {
    settings.value = snapshot.settings;
    gateway.value = snapshot.gateway;
    vault.value = snapshot.vault;
    applyAppearancePalette(snapshot.settings.appearance_palette);
    applyAppearanceMode(snapshot.settings.appearance ?? readCachedAppearance());
  }

  function applyOfflineDefaults(message: string) {
    bootError.value = message;
    settings.value = { ...DEFAULT_SETTINGS };
    gateway.value = DEFAULT_GATEWAY(settings.value);
    vault.value = { ...DEFAULT_VAULT };
    applyAppearanceMode(settings.value.appearance);
    phase.value = "degraded";
  }

  async function bootstrap() {
    if (phase.value === "connecting" || phase.value === "ready") {
      return;
    }

    phase.value = "connecting";
    bootError.value = null;

    if (!runningInTauri()) {
      applyOfflineDefaults("浏览器预览模式：本地后端不可用，界面以降级状态展示。");
      return;
    }

    try {
      const snapshot = await api.getBootstrap();
      applySnapshot(snapshot);
      phase.value = "ready";

      if (snapshot.settings.auto_start_gateway && !snapshot.gateway.running) {
        setTimeout(() => {
          void refreshGateway();
        }, 1500);
      }
    } catch (error) {
      applyOfflineDefaults(formatBackendError(error));
    }
  }

  function applyGatewayStatus(status: GatewayStatus) {
    gateway.value = status;
    if (phase.value === "degraded" && runningInTauri()) {
      bootError.value = null;
      phase.value = "ready";
    }
  }

  async function refreshGateway() {
    if (!runningInTauri()) {
      return;
    }
    try {
      applyGatewayStatus(await api.getGatewayStatus());
    } catch (error) {
      bootError.value = formatBackendError(error);
      phase.value = "degraded";
    }
  }

  async function refreshVault() {
    if (!runningInTauri()) {
      return;
    }
    try {
      vault.value = await api.getVaultStatus();
    } catch (error) {
      bootError.value = formatBackendError(error);
      phase.value = "degraded";
    }
  }

  return {
    phase: readonly(phase),
    bootError: readonly(bootError),
    settings: readonly(settings),
    gateway: readonly(gateway),
    vault: readonly(vault),
    isReady,
    isConnecting,
    bootstrap,
    applySettings: (next: AppSettings) => { settings.value = next; },
    applyGatewayStatus,
    refreshGateway,
    refreshVault,
  };
}

export type AppStore = ReturnType<typeof createAppStore>;

export function provideAppStore(): AppStore {
  const store = createAppStore();
  provide(APP_STORE_KEY, store);
  return store;
}

export function useAppStore(): AppStore {
  const store = inject<AppStore>(APP_STORE_KEY);
  if (!store) {
    throw new Error("useAppStore 必须在 provideAppStore 之后使用");
  }
  return store;
}
