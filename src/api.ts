import { backendInvoke } from "./services/backend";
import type {
  AppSettings,
  BootstrapSnapshot,
  ClientSetup,
  ClientSessionOverview,
  CostRecalcPreviewItem,
  GatewayStatus,
  ModelDefinition,
  ModelProxy,
  ModelRegistry,
  ProjectProfile,
  Provider,
  ProviderTestResult,
  PagedRequestLogs,
  RequestLogDetailView,
  RequestLogEntry,
  ResolvedRoute,
  SelfCheckCommand,
  SelfCheckReport,
  UsageSummary,
  UsageSummaryQuery,
  UpsertModelDefinitionPayload,
  UpsertModelProxyPayload,
  UpsertProjectProfilePayload,
  CcIntegrationResult,
  CodexIntegrationResult,
  UpsertProviderPayload,
  VaultStatus,
  ClientModelMap,
  ClientProxyAlias,
} from "./types";

export const api = {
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
  setDefaultProvider: (id: string) =>
    backendInvoke<void>("set_default_provider", { id }),
  testProvider: (id: string, apiKey?: string) =>
    backendInvoke<ProviderTestResult>("test_provider", { id, apiKey: apiKey || null }),
  testProviderDraft: (payload: UpsertProviderPayload) =>
    backendInvoke<ProviderTestResult>("test_provider_draft", { payload }),
  syncProviderModels: (id: string, publishAll?: boolean) =>
    backendInvoke<import("./types").SyncModelsResult>("sync_provider_models", {
      id,
      publishAll: publishAll ?? null,
    }),
  listProviderRemoteModelsDraft: (payload: UpsertProviderPayload) =>
    backendInvoke<import("./types").RemoteModel[]>("list_provider_remote_models_draft", {
      payload,
    }),
  getProviderBalance: (id: string) =>
    backendInvoke<import("./types").BalanceInfo | null>("get_provider_balance", { id }),
  getProviderBalanceDraft: (payload: UpsertProviderPayload) =>
    backendInvoke<import("./types").BalanceInfo | null>("get_provider_balance_draft", {
      payload,
    }),
  providerSupportsBalance: (id: string) =>
    backendInvoke<boolean>("provider_supports_balance", { id }),
  getRequestLogs: (limit?: number, offset?: number) =>
    backendInvoke<PagedRequestLogs>("get_request_logs", { limit: limit ?? null, offset: offset ?? null }),
  getRequestLogsGrouped: (limit?: number, offset?: number) =>
    backendInvoke<PagedRequestLogs>("get_request_logs_grouped", { limit: limit ?? null, offset: offset ?? null }),
  getRequestLogDetail: (id: string) =>
    backendInvoke<RequestLogDetailView>("get_request_log_detail", { id }),
  getLatestTestLogs: () =>
    backendInvoke<RequestLogEntry[]>("get_latest_test_logs"),
  getClientSetup: () => backendInvoke<ClientSetup>("get_client_setup"),
  getDefaultProviderId: () => backendInvoke<string | null>("get_default_provider_id"),
  listProjectProfiles: () => backendInvoke<ProjectProfile[]>("list_project_profiles"),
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
  upsertProjectProfile: (payload: UpsertProjectProfilePayload) =>
    backendInvoke<ProjectProfile>("upsert_project_profile", { payload }),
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
  deleteProjectProfile: (id: string) =>
    backendInvoke<void>("delete_project_profile", { id }),
  setManualProfile: (id: string | null) =>
    backendInvoke<void>("set_manual_profile", { id }),
  getManualProfileId: () => backendInvoke<string | null>("get_manual_profile_id"),
  resolveRoutePreview: (args: {
    profile?: string;
    workspace?: string;
    sessionId?: string;
    client?: string;
    model?: string;
  }) =>
    backendInvoke<ResolvedRoute>("resolve_route_preview", {
      args: {
        profile: args.profile ?? null,
        session_id: args.sessionId ?? null,
        workspace: args.workspace ?? null,
        client: args.client ?? null,
        model: args.model ?? null,
      },
    }),
  runGatewaySelfCheck: (includeUpstream?: boolean) =>
    backendInvoke<SelfCheckReport>("run_gateway_self_check", {
      includeUpstream: includeUpstream ?? false,
    }),
  getGatewaySelfCheckCommands: () =>
    backendInvoke<SelfCheckCommand[]>("get_gateway_self_check_commands"),
  getUsageSummary: (query?: UsageSummaryQuery) =>
    backendInvoke<UsageSummary>("get_usage_summary", { query: query ?? null }),
  listClientSessionOverviews: (limit?: number) =>
    backendInvoke<ClientSessionOverview[]>("list_client_session_overviews", {
      limit: limit ?? null,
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
    }>("get_db_size_breakdown"),
  compressExistingDetails: () =>
    backendInvoke<number>("compress_existing_details"),
  compressExistingDetailsBatch: (batchSize?: number) =>
    backendInvoke<number>("compress_existing_details_batch", { batchSize }),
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
  deleteModelDefinition: (id: string) =>
    backendInvoke<void>("delete_model_definition", { id }),
  autoGroupModels: () => backendInvoke<ModelDefinition[]>("auto_group_models"),
};
