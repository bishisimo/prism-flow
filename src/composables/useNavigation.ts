import { inject, provide, ref, type Ref } from "vue";
import type { LogsFilter, ViewId } from "../types";

const NAV_KEY = Symbol("code-flow-navigation");

export interface Navigation {
  currentView: Ref<ViewId>;
  providerEditId: Ref<string | undefined>;
  projectEditId: Ref<string | undefined>;
  logsFilter: Ref<LogsFilter | null>;
  sessionFocusId: Ref<string | null>;
  navigate: (view: ViewId) => void;
  openLogs: (filter?: LogsFilter | null) => void;
  openSessions: (sessionId?: string | null) => void;
  clearLogsFilter: () => void;
  openProviderCreate: () => void;
  openProviderEdit: (id: string) => void;
  closeProviderEdit: () => void;
  openProjectCreate: () => void;
  openProjectEdit: (id: string) => void;
  closeProjectEdit: () => void;
}

export function provideNavigation(): Navigation {
  const currentView = ref<ViewId>("dashboard");
  const providerEditId = ref<string | undefined>(undefined);
  const projectEditId = ref<string | undefined>(undefined);
  const logsFilter = ref<LogsFilter | null>(null);
  const sessionFocusId = ref<string | null>(null);

  function navigate(view: ViewId) {
    if (view !== "provider-edit") {
      providerEditId.value = undefined;
    }
    if (view !== "project-edit") {
      projectEditId.value = undefined;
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

  function openProviderCreate() {
    providerEditId.value = undefined;
    currentView.value = "provider-edit";
  }

  function openProviderEdit(id: string) {
    providerEditId.value = id;
    currentView.value = "provider-edit";
  }

  function closeProviderEdit() {
    providerEditId.value = undefined;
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

  const navigation: Navigation = {
    currentView,
    providerEditId,
    projectEditId,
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
