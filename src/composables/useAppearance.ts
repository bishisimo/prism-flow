import { computed, ref, watch } from "vue";
import { darkTheme, type GlobalTheme, type GlobalThemeOverrides } from "naive-ui";
import { palettes } from "../design/palettes";
import { api } from "../api";
import type { AppearanceMode } from "../types";

export const APPEARANCE_CACHE_KEY = "prism-flow:appearance";

/** 与 global.css 设计令牌对齐，避免 Naive 首次挂载时覆盖 body 字号。 */
export function buildNaiveThemeOverrides(isDark: boolean): GlobalThemeOverrides {
  const p = activePalette.value[isDark ? "dark" : "light"];
  return {
    common: {
      fontSize: "13px",
      fontSizeMini: "12px",
      fontSizeTiny: "12px",
      fontSizeSmall: "14px",
      fontSizeMedium: "13px",
      fontSizeLarge: "18px",
      fontSizeHuge: "20px",
      fontFamily: '"Inter", "PingFang SC", "Noto Sans SC", system-ui, sans-serif',
      fontFamilyMono: '"SF Mono", "JetBrains Mono", ui-monospace, monospace',
      borderRadius: "6px",
      borderRadiusSmall: "6px",
      bodyColor: p.bg,
      cardColor: p["bg-panel"],
      modalColor: p["bg-panel"],
      popoverColor: p["bg-panel"],
      tableColor: p["bg-panel"],
      inputColor: p["bg-panel"],
      hoverColor: p["bg-hover"],
      actionColor: p["bg-elevated"],
      borderColor: p.border,
      dividerColor: p["border-subtle"],
      textColor1: p.text,
      textColor2: p["text-muted"],
      textColor3: p["text-dim"],
      placeholderColor: p["text-dim"],
      primaryColor: p.accent,
      primaryColorHover: p["accent-hover"],
      primaryColorPressed: p["accent-muted"],
      primaryColorSuppl: p.accent,
      successColor: p.green,
      warningColor: p.amber,
      errorColor: p.rose,
      infoColor: p.accent,
    },
    Button: {
      textColorPrimary: p["on-accent"],
      textColorHoverPrimary: p["on-accent"],
      textColorPressedPrimary: p["on-accent"],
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

const PALETTE_CACHE_KEY = "prism-flow:palette";
const paletteId = ref(localStorage.getItem(PALETTE_CACHE_KEY) ?? "tianqing");
const activePalette = computed(() => palettes.find(p => p.id === paletteId.value) ?? palettes[0]);
export function applyAppearancePalette(id?: string) {
  paletteId.value = palettes.find(p => p.id === id)?.id ?? "tianqing";
  localStorage.setItem(PALETTE_CACHE_KEY, paletteId.value);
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
  return "light";
}

export function applyAppearanceMode(mode: AppearanceMode) {
  appearance.value = mode;
  localStorage.setItem(APPEARANCE_CACHE_KEY, mode);
}

function applyDocumentTheme(isDark: boolean) {
  const root = document.documentElement;
  root.dataset.theme = isDark ? "dark" : "light";
  root.dataset.palette = activePalette.value.id;
  const colors = activePalette.value[isDark ? "dark" : "light"];
  for (const [key, value] of Object.entries(colors)) {
    root.style.setProperty(`--${key}`, value);
  }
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
  [isDark, activePalette],
  () => {
    applyDocumentTheme(isDark.value);
  },
  { immediate: true },
);

export function useAppearance() {
  async function setAppearance(mode: AppearanceMode) {
    const previous = appearance.value;
    applyAppearanceMode(mode);
    try { await api.patchSettings({ appearance: mode }); }
    catch (error) { applyAppearanceMode(previous); throw error; }
  }

  return {
    activePalette,
    appearance,
    isDark,
    naiveTheme,
    naiveThemeOverrides,
    setAppearance,
  };
}
