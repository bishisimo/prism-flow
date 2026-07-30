import { inject, provide, ref, type Ref } from "vue";
import type { ProviderPresetId } from "../providerPresets";
import type { LogsFilter, ViewId } from "../types";

const NAV_KEY = Symbol("prism-flow-navigation");

export interface Navigation {
  currentView: Ref<ViewId>;
  providerEditId: Ref<string | undefined>;
  providerCreatePreset: Ref<ProviderPresetId | null>;
  projectEditId: Ref<string | undefined>;
  modelProxyEditId: Ref<string | undefined>;
  modelRegistryEditId: Ref<string | undefined>;
  logsFilter: Ref<LogsFilter | null>;
  sessionFocusId: Ref<string | null>;
  navigate: (view: ViewId) => void;
  openLogs: (filter?: LogsFilter | null) => void;
  openSessions: (sessionId?: string | null) => void;
  clearLogsFilter: () => void;
  openProviderCreate: (preset?: ProviderPresetId) => void;
  openProviderEdit: (id: string) => void;
  closeProviderEdit: () => void;
  openProjectCreate: () => void;
  openProjectEdit: (id: string) => void;
  closeProjectEdit: () => void;
  openModelProxyCreate: () => void;
  openModelProxyEdit: (id: string) => void;
  closeModelProxyEdit: () => void;
  openModelRegistryCreate: () => void;
  openModelRegistryEdit: (id: string) => void;
  closeModelRegistryEdit: () => void;
}

export function provideNavigation(): Navigation {
  const currentView = ref<ViewId>("dashboard");
  const providerEditId = ref<string | undefined>(undefined);
  const providerCreatePreset = ref<ProviderPresetId | null>(null);
  const projectEditId = ref<string | undefined>(undefined);
  const modelProxyEditId = ref<string | undefined>(undefined);
  const modelRegistryEditId = ref<string | undefined>(undefined);
  const logsFilter = ref<LogsFilter | null>(null);
  const sessionFocusId = ref<string | null>(null);

  function navigate(view: ViewId) {
    if (view !== "provider-edit") {
      providerEditId.value = undefined;
      providerCreatePreset.value = null;
    }
    if (view !== "project-edit") {
      projectEditId.value = undefined;
    }
    if (view !== "model-proxy-edit") {
      modelProxyEditId.value = undefined;
    }
    if (view !== "model-registry-edit") {
      modelRegistryEditId.value = undefined;
    }
    if (view !== "logs") {
      logsFilter.value = null;
    }
    if (view !== "sessions") {
      sessionFocusId.value = null;
    }
    currentView.value = view;
  }

  function openLogs(filter?: LogsFilter | null) {
    logsFilter.value = filter ?? null;
    currentView.value = "logs";
  }

  function openSessions(sessionId?: string | null) {
    sessionFocusId.value = sessionId ?? null;
    currentView.value = "sessions";
  }

  function clearLogsFilter() {
    logsFilter.value = null;
  }

  function openProviderCreate(preset?: ProviderPresetId) {
    providerEditId.value = undefined;
    providerCreatePreset.value = preset ?? null;
    currentView.value = "provider-edit";
  }

  function openProviderEdit(id: string) {
    providerEditId.value = id;
    providerCreatePreset.value = null;
    currentView.value = "provider-edit";
  }

  function closeProviderEdit() {
    providerEditId.value = undefined;
    providerCreatePreset.value = null;
    currentView.value = "providers";
  }

  function openProjectCreate() {
    projectEditId.value = undefined;
    currentView.value = "project-edit";
  }

  function openProjectEdit(id: string) {
    projectEditId.value = id;
    currentView.value = "project-edit";
  }

  function closeProjectEdit() {
    projectEditId.value = undefined;
    currentView.value = "projects";
  }

  function openModelProxyCreate() {
    modelProxyEditId.value = undefined;
    currentView.value = "model-proxy-edit";
  }

  function openModelProxyEdit(id: string) {
    modelProxyEditId.value = id;
    currentView.value = "model-proxy-edit";
  }

  function closeModelProxyEdit() {
    modelProxyEditId.value = undefined;
    currentView.value = "model-proxies";
  }

  function openModelRegistryCreate() {
    modelRegistryEditId.value = undefined;
    currentView.value = "model-registry-edit";
  }

  function openModelRegistryEdit(id: string) {
    modelRegistryEditId.value = id;
    currentView.value = "model-registry-edit";
  }

  function closeModelRegistryEdit() {
    modelRegistryEditId.value = undefined;
    currentView.value = "model-registry";
  }

  const navigation: Navigation = {
    currentView,
    providerEditId,
    providerCreatePreset,
    projectEditId,
    modelProxyEditId,
    modelRegistryEditId,
    logsFilter,
    sessionFocusId,
    navigate,
    openLogs,
    openSessions,
    clearLogsFilter,
    openProviderCreate,
    openProviderEdit,
    closeProviderEdit,
    openProjectCreate,
    openProjectEdit,
    closeProjectEdit,
    openModelProxyCreate,
    openModelProxyEdit,
    closeModelProxyEdit,
    openModelRegistryCreate,
    openModelRegistryEdit,
    closeModelRegistryEdit,
  };

  provide(NAV_KEY, navigation);
  return navigation;
}

export function useNavigation(): Navigation {
  const navigation = inject<Navigation>(NAV_KEY);
  if (!navigation) {
    throw new Error("useNavigation 必须在 provideNavigation 之后使用");
  }
  return navigation;
}
