import { computed, ref, watch } from "vue";
import { darkTheme, type GlobalTheme } from "naive-ui";
import { api } from "../api";
import type { AppearanceMode } from "../types";

export const APPEARANCE_CACHE_KEY = "code-flow:appearance";

const appearance = ref<AppearanceMode>(readCachedAppearance());
const systemPrefersDark = ref(readSystemPrefersDark());

function readSystemPrefersDark(): boolean {
  return window.matchMedia("(prefers-color-scheme: dark)").matches;
}

export function readCachedAppearance(): AppearanceMode {
  const cached = localStorage.getItem(APPEARANCE_CACHE_KEY);
  if (cached === "light" || cached === "dark" || cached === "system") {
    return cached;
  }
  return "dark";
}

export function applyAppearanceMode(mode: AppearanceMode) {
  appearance.value = mode;
  localStorage.setItem(APPEARANCE_CACHE_KEY, mode);
}

function applyDocumentTheme(isDark: boolean) {
  document.documentElement.dataset.theme = isDark ? "dark" : "light";
}

const isDark = computed(() => {
  if (appearance.value === "system") {
    return systemPrefersDark.value;
  }
  return appearance.value === "dark";
});

const naiveTheme = computed<GlobalTheme | null>(() => (isDark.value ? darkTheme : null));

const mediaQuery = window.matchMedia("(prefers-color-scheme: dark)");
mediaQuery.addEventListener("change", (event) => {
  systemPrefersDark.value = event.matches;
});

watch(
  isDark,
  (dark) => {
    applyDocumentTheme(dark);
  },
  { immediate: true },
);

export function useAppearance() {
  async function setAppearance(mode: AppearanceMode) {
    applyAppearanceMode(mode);
    const settings = await api.getSettings();
    await api.updateSettings({ ...settings, appearance: mode });
  }

  return {
    appearance,
    isDark,
    naiveTheme,
    setAppearance,
  };
}
