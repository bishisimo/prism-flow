import { inject, provide, ref, type Ref } from "vue";
import type { ViewId } from "../types";

const NAV_KEY = Symbol("code-flow-navigation");

export interface Navigation {
  currentView: Ref<ViewId>;
  providerEditId: Ref<string | undefined>;
  projectEditId: Ref<string | undefined>;
  navigate: (view: ViewId) => void;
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

  function navigate(view: ViewId) {
    if (view !== "provider-edit") {
      providerEditId.value = undefined;
    }
    if (view !== "project-edit") {
      projectEditId.value = undefined;
    }
    currentView.value = view;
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
    navigate,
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
