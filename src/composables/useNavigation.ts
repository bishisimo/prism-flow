import { inject, provide, ref, type Ref } from "vue";
import type { ViewId } from "../types";

const NAV_KEY = Symbol("code-flow-navigation");

export interface Navigation {
  currentView: Ref<ViewId>;
  providerEditId: Ref<string | undefined>;
  navigate: (view: ViewId) => void;
  openProviderCreate: () => void;
  openProviderEdit: (id: string) => void;
  closeProviderEdit: () => void;
}

export function provideNavigation(): Navigation {
  const currentView = ref<ViewId>("dashboard");
  const providerEditId = ref<string | undefined>(undefined);

  function navigate(view: ViewId) {
    if (view !== "provider-edit") {
      providerEditId.value = undefined;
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

  const navigation: Navigation = {
    currentView,
    providerEditId,
    navigate,
    openProviderCreate,
    openProviderEdit,
    closeProviderEdit,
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
