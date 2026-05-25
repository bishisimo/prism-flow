import { backendInvoke } from "./services/backend";
import type {
  AppSettings,
  BootstrapSnapshot,
  ClientSetup,
  GatewayStatus,
  ProjectProfile,
  Provider,
  ProviderTestResult,
  RequestLogEntry,
  ResolvedRoute,
  SelfCheckCommand,
  SelfCheckReport,
  UsageSummary,
  UpsertProjectProfilePayload,
  UpsertProviderPayload,
  VaultStatus,
} from "./types";

export const api = {
  getBootstrap: () => backendInvoke<BootstrapSnapshot>("get_bootstrap", undefined, { timeoutMs: 8_000 }),
  getGatewayStatus: () => backendInvoke<GatewayStatus>("get_gateway_status"),
  startGateway: () => backendInvoke<GatewayStatus>("start_gateway"),
  stopGateway: () => backendInvoke<GatewayStatus>("stop_gateway"),
  getSettings: () => backendInvoke<AppSettings>("get_settings"),
  updateSettings: (settings: AppSettings) =>
    backendInvoke<AppSettings>("update_settings", { settings }),
  listProviders: () => backendInvoke<Provider[]>("list_providers"),
  upsertProvider: (payload: UpsertProviderPayload) =>
    backendInvoke<Provider>("upsert_provider", { payload }),
  deleteProvider: (id: string) => backendInvoke<void>("delete_provider", { id }),
  setDefaultProvider: (id: string) =>
    backendInvoke<void>("set_default_provider", { id }),
  testProvider: (id: string, apiKey?: string) =>
    backendInvoke<ProviderTestResult>("test_provider", { id, apiKey: apiKey || null }),
  testProviderDraft: (payload: UpsertProviderPayload) =>
    backendInvoke<ProviderTestResult>("test_provider_draft", { payload }),
  getRequestLogs: (limit?: number) =>
    backendInvoke<RequestLogEntry[]>("get_request_logs", { limit }),
  getClientSetup: () => backendInvoke<ClientSetup>("get_client_setup"),
  getDefaultProviderId: () => backendInvoke<string | null>("get_default_provider_id"),
  listProjectProfiles: () => backendInvoke<ProjectProfile[]>("list_project_profiles"),
  upsertProjectProfile: (payload: UpsertProjectProfilePayload) =>
    backendInvoke<ProjectProfile>("upsert_project_profile", { payload }),
  deleteProjectProfile: (id: string) =>
    backendInvoke<void>("delete_project_profile", { id }),
  setManualProfile: (id: string | null) =>
    backendInvoke<void>("set_manual_profile", { id }),
  getManualProfileId: () => backendInvoke<string | null>("get_manual_profile_id"),
  resolveRoutePreview: (args: {
    workspace?: string;
    client?: string;
    model?: string;
  }) => backendInvoke<ResolvedRoute>("resolve_route_preview", args),
  runGatewaySelfCheck: (includeUpstream?: boolean) =>
    backendInvoke<SelfCheckReport>("run_gateway_self_check", {
      includeUpstream: includeUpstream ?? false,
    }),
  getGatewaySelfCheckCommands: () =>
    backendInvoke<SelfCheckCommand[]>("get_gateway_self_check_commands"),
  getUsageSummary: () => backendInvoke<UsageSummary>("get_usage_summary"),
  getVaultStatus: () => backendInvoke<VaultStatus>("get_vault_status"),
  unlockVault: (password: string) =>
    backendInvoke<VaultStatus>("unlock_vault", { payload: { password } }),
  lockVault: () => backendInvoke<VaultStatus>("lock_vault"),
  setVaultMasterPassword: (newPassword: string) =>
    backendInvoke<VaultStatus>("set_vault_master_password", {
      payload: { new_password: newPassword },
    }),
  changeVaultMasterPassword: (currentPassword: string, newPassword: string) =>
    backendInvoke<VaultStatus>("change_vault_master_password", {
      payload: {
        current_password: currentPassword,
        new_password: newPassword,
      },
    }),
};
