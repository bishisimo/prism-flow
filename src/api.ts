import { backendInvoke } from "./services/backend";
import type {
  AppSettings,
  BootstrapSnapshot,
  ClientSetup,
  ClientSessionOverview,
  SessionComposition,
  CostRecalcPreviewItem,
  GatewayStatus,
  ModelConnectivityResult,
  ModelDefinition,
  ModelProxy,
  ModelRegistry,
  Provider,
  ProviderTestResult,
  PagedRequestLogs,
  RequestLogDetailView,
  RequestLogEntry,
  SelfCheckCommand,
  SelfCheckReport,
  UsageSummary,
  UsageSummaryQuery,
  ProviderLatencyStat,
  DuplicateModelPayload,
  UpsertModelDefinitionPayload,
  UpsertModelProxyPayload,
  CcIntegrationResult,
  CodexIntegrationResult,
  UpsertProviderPayload,
  VaultStatus,
  ClientModelMap,
  ClientProxyAlias,
} from "./types";

// Serialize partial settings writes so independent modules cannot overwrite each other.
let settingsWrite: Promise<unknown> = Promise.resolve();
function patchSettings(patch: Partial<AppSettings>): Promise<AppSettings> {
  const result = settingsWrite.catch(() => undefined).then(async () => {
    const current = await backendInvoke<AppSettings>("get_settings");
    return backendInvoke<AppSettings>("update_settings", { settings: { ...current, ...patch } });
  });
  settingsWrite = result;
  return result;
}

export const api = {
  queryRequestLogs: (query: import("./types").RequestLogQuery) => backendInvoke<PagedRequestLogs>("query_request_logs", { query }),
  saveClientRoute: (payload: import("./types").ClientRoutePayload) => backendInvoke<ClientModelMap>("save_client_route", { payload }),
  patchSettings,
  getBootstrap: () => backendInvoke<BootstrapSnapshot>("get_bootstrap", undefined, { timeoutMs: 8_000 }),
  getGatewayStatus: () => backendInvoke<GatewayStatus>("get_gateway_status"),
  startGateway: () => backendInvoke<GatewayStatus>("start_gateway"),
  stopGateway: () => backendInvoke<GatewayStatus>("stop_gateway"),
  getSettings: () => backendInvoke<AppSettings>("get_settings"),
  updateSettings: (settings: AppSettings) =>
    backendInvoke<AppSettings>("update_settings", { settings }),
  getDebugLogs: () => backendInvoke<import("./types").DebugLogEntry[]>("get_debug_logs"),
  clearDebugLogs: () => backendInvoke<void>("clear_debug_logs"),
  listProviders: () => backendInvoke<Provider[]>("list_providers"),
  upsertProvider: (payload: UpsertProviderPayload) =>
    backendInvoke<Provider>("upsert_provider", { payload }),
  deleteProvider: (id: string) => backendInvoke<void>("delete_provider", { id }),
  testProvider: (id: string, options?: { apiKey?: string; models?: string[] }) =>
    backendInvoke<ProviderTestResult>("test_provider", {
      id,
      apiKey: options?.apiKey ?? null,
      models: options?.models ?? null,
    }),
  testProviderDraft: (payload: UpsertProviderPayload, model?: string) =>
    backendInvoke<ProviderTestResult>("test_provider_draft", { payload, model }),
  syncProviderModels: (id: string) =>
    backendInvoke<import("./types").SyncModelsResult>("sync_provider_models", { id }),
  listProviderRemoteModelsDraft: (payload: UpsertProviderPayload) =>
    backendInvoke<import("./types").RemoteModel[]>("list_provider_remote_models_draft", {
      payload,
    }),
  getProviderAccount: (source: string | UpsertProviderPayload) =>
    backendInvoke<import("./types").AccountInfo | null>("get_provider_account",
      typeof source === "string" ? { id: source } : { payload: source }),
  getRequestLogs: (limit?: number, offset?: number) =>
    backendInvoke<PagedRequestLogs>("get_request_logs", { limit: limit ?? null, offset: offset ?? null }),
  getRecentFailures: (query?: {
    start?: string | null;
    end?: string | null;
    providerId?: string | null;
    limit?: number | null;
  }) =>
    backendInvoke<RequestLogEntry[]>("get_recent_failures", {
      start: query?.start ?? null,
      end: query?.end ?? null,
      providerId: query?.providerId ?? null,
      limit: query?.limit ?? null,
    }),
  getRequestLogsGrouped: (limit?: number, offset?: number) =>
    backendInvoke<PagedRequestLogs>("get_request_logs_grouped", { limit: limit ?? null, offset: offset ?? null }),
  getRequestLogDetail: (id: string) =>
    backendInvoke<RequestLogDetailView>("get_request_log_detail", { id }),
  getLatestTestLogs: () =>
    backendInvoke<RequestLogEntry[]>("get_latest_test_logs"),
  getClientSetup: () => backendInvoke<ClientSetup>("get_client_setup"),
  listModelProxies: () => backendInvoke<ModelProxy[]>("list_model_proxies"),
  listClientModelMaps: () => backendInvoke<ClientModelMap[]>("list_client_model_maps"),
  upsertClientModelMap: (map: ClientModelMap) =>
    backendInvoke<ClientModelMap>("upsert_client_model_map", { map }),
  deleteClientModelMap: (client: string) =>
    backendInvoke<void>("delete_client_model_map", { client }),
  upsertModelProxy: (payload: UpsertModelProxyPayload) =>
    backendInvoke<ModelProxy>("upsert_model_proxy", { payload }),
  deleteModelProxy: (id: string) => backendInvoke<void>("delete_model_proxy", { id }),
  getProxyClientAliases: (proxyId: string) =>
    backendInvoke<ClientProxyAlias[]>("get_proxy_client_aliases", { proxy_id: proxyId }),
  installClaudeCodeIntegration: () =>
    backendInvoke<CcIntegrationResult>("install_claude_code_integration"),
  confirmClaudeCodeIntegration: () =>
    backendInvoke<CcIntegrationResult>("confirm_claude_code_integration"),
  getClaudeCodeIntegrationInstalled: () =>
    backendInvoke<boolean>("get_claude_code_integration_installed"),
  installCodexIntegration: () =>
    backendInvoke<CodexIntegrationResult>("install_codex_integration"),
  confirmCodexIntegration: () =>
    backendInvoke<CodexIntegrationResult>("confirm_codex_integration"),
  getCodexIntegrationInstalled: () =>
    backendInvoke<boolean>("get_codex_integration_installed"),
  runGatewaySelfCheck: (includeUpstream?: boolean) =>
    backendInvoke<SelfCheckReport>("run_gateway_self_check", {
      includeUpstream: includeUpstream ?? false,
    }),
  getGatewaySelfCheckCommands: () =>
    backendInvoke<SelfCheckCommand[]>("get_gateway_self_check_commands"),
  getUsageSummary: (query?: UsageSummaryQuery) =>
    backendInvoke<UsageSummary>("get_usage_summary", { query: query ?? null }),
  getProviderLatencyStats: (start: string) =>
    backendInvoke<ProviderLatencyStat[]>("get_provider_latency_stats", { start }),
  listClientSessionOverviews: (limit?: number) =>
    backendInvoke<ClientSessionOverview[]>("list_client_session_overviews", {
      limit: limit ?? null,
    }),
  getSessionComposition: (sessionId: string) =>
    backendInvoke<SessionComposition>("get_session_composition", {
      session_id: sessionId,
    }),
  runLogArchive: () => backendInvoke<number>("run_log_archive"),
  runLogArchiveBefore: (before: string) =>
    backendInvoke<number>("run_log_archive_before", { before }),
  getDbSize: () => backendInvoke<number>("get_db_size"),
  getDbSizeBreakdown: () =>
    backendInvoke<{
      total: number;
      request_logs_bytes: number;
      detail_json_bytes: number;
      log_count: number;
      freelist_bytes: number;
      wal_bytes: number;
    }>("get_db_size_breakdown"),
  vacuumDb: () => backendInvoke<void>("vacuum_db"),
  recalculateCosts: () => backendInvoke<number>("recalculate_costs"),
  getRecalculatePreview: () =>
    backendInvoke<CostRecalcPreviewItem[]>("get_recalculate_preview"),
  getVaultStatus: () => backendInvoke<VaultStatus>("get_vault_status"),
  unlockVault: (password: string, rememberInKeychain = false) =>
    backendInvoke<VaultStatus>("unlock_vault", {
      payload: { password, remember_in_keychain: rememberInKeychain },
    }),
  lockVault: () => backendInvoke<VaultStatus>("lock_vault"),
  disableVaultMasterPassword: (currentPassword: string) =>
    backendInvoke<VaultStatus>("disable_vault_master_password", {
      payload: { current_password: currentPassword },
    }),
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
  getModelRegistry: () => backendInvoke<ModelRegistry>("get_model_registry"),
  listModelDefinitions: () => backendInvoke<ModelDefinition[]>("list_model_definitions"),
  upsertModelDefinition: (payload: UpsertModelDefinitionPayload) =>
    backendInvoke<ModelDefinition>("upsert_model_definition", { payload }),
  testModelDefinition: (payload: UpsertModelDefinitionPayload) =>
    backendInvoke<ModelConnectivityResult>("test_model_definition", { payload }),
  deleteModelDefinition: (id: string) =>
    backendInvoke<void>("delete_model_definition", { id }),
  duplicateModelDefinition: (payload: DuplicateModelPayload) =>
    backendInvoke<ModelDefinition>("duplicate_model_definition", { payload }),
  deleteOutdatedModels: (providerId?: string) =>
    backendInvoke<string[]>("delete_outdated_models", {
      providerId: providerId ?? null,
    }),
  autoGroupModels: () => backendInvoke<ModelDefinition[]>("auto_group_models"),
};
