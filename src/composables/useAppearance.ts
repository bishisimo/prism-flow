import { computed, ref, watch } from "vue";
import { darkTheme, type GlobalTheme, type GlobalThemeOverrides } from "naive-ui";
import { api } from "../api";
import type { AppearanceMode } from "../types";

export const APPEARANCE_CACHE_KEY = "prism-flow:appearance";

function themeColors(isDark: boolean) {
  if (isDark) {
    return {
      bodyColor: "#09090b",
      cardColor: "#141519",
      modalColor: "#141519",
      popoverColor: "#141519",
      tableColor: "#141519",
      inputColor: "#09090b",
      borderColor: "#2a2b35",
      dividerColor: "#1e1f27",
      textColor1: "#f4f4f5",
      textColor2: "#a1a1aa",
      textColor3: "#71717a",
      primaryColor: "#818cf8",
      primaryColorHover: "#a5b4fc",
      primaryColorPressed: "#6366f1",
      primaryColorSuppl: "#6366f1",
      successColor: "#34d399",
      warningColor: "#fbbf24",
      errorColor: "#f87171",
      infoColor: "#818cf8",
    };
  }
  return {
    bodyColor: "#f4f5f8",
    cardColor: "#ffffff",
    modalColor: "#ffffff",
    popoverColor: "#ffffff",
    tableColor: "#ffffff",
    inputColor: "#ffffff",
    borderColor: "#e2e4ea",
    dividerColor: "#eceef3",
    textColor1: "#18181b",
    textColor2: "#52525b",
    textColor3: "#71717a",
    primaryColor: "#4f46e5",
    primaryColorHover: "#6366f1",
    primaryColorPressed: "#4338ca",
    primaryColorSuppl: "#4338ca",
    successColor: "#059669",
    warningColor: "#d97706",
    errorColor: "#dc2626",
    infoColor: "#4f46e5",
  };
}

/** 与 global.css 设计令牌对齐，避免 Naive 首次挂载时覆盖 body 字号。 */
export function buildNaiveThemeOverrides(isDark: boolean): GlobalThemeOverrides {
  const c = themeColors(isDark);
  return {
    common: {
      fontSize: "16px",
      fontSizeMini: "12px",
      fontSizeTiny: "12px",
      fontSizeSmall: "14px",
      fontSizeMedium: "16px",
      fontSizeLarge: "18px",
      fontSizeHuge: "20px",
      fontFamily: '"Inter", "PingFang SC", "Noto Sans SC", system-ui, sans-serif',
      fontFamilyMono: '"SF Mono", "JetBrains Mono", ui-monospace, monospace',
      borderRadius: "10px",
      borderRadiusSmall: "6px",
      bodyColor: c.bodyColor,
      cardColor: c.cardColor,
      modalColor: c.modalColor,
      popoverColor: c.popoverColor,
      tableColor: c.tableColor,
      inputColor: c.inputColor,
      borderColor: c.borderColor,
      dividerColor: c.dividerColor,
      textColor1: c.textColor1,
      textColor2: c.textColor2,
      textColor3: c.textColor3,
      primaryColor: c.primaryColor,
      primaryColorHover: c.primaryColorHover,
      primaryColorPressed: c.primaryColorPressed,
      primaryColorSuppl: c.primaryColorSuppl,
      successColor: c.successColor,
      warningColor: c.warningColor,
      errorColor: c.errorColor,
      infoColor: c.infoColor,
    },
    Button: {
      borderRadiusMedium: "6px",
      borderRadiusSmall: "6px",
    },
    Input: {
      borderRadius: "6px",
    },
    DatePicker: {
      borderRadius: "6px",
    },
    Radio: {
      buttonBorderRadius: "6px",
    },
  };
}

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

const naiveThemeOverrides = computed(() => buildNaiveThemeOverrides(isDark.value));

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
    naiveThemeOverrides,
    setAppearance,
  };
}
