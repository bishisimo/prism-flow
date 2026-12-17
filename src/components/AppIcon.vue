<script setup lang="ts">
withDefaults(defineProps<{ name: string; size?: number }>(), { size: 18 });
const paths: Record<string, string> = {
  gauge: "M3 19a10 10 0 1 1 18 0 M12 14l5-5 M12 14h.01",
  wallet: "M20 8H5a2 2 0 0 1 0-4h13v4 M3 6v12a2 2 0 0 0 2 2h15V8 M21 12h-5a2 2 0 1 0 0 4h5z",
  grid: "M3 3h7v7H3z M14 3h7v7h-7z M3 14h7v7H3z M14 14h7v7h-7z",
  layers: "m12 3 10 5-10 5L2 8z M2 12l10 5 10-5 M2 16l10 5 10-5",
  route: "M5 4v12a4 4 0 0 0 4 4h10 M15 16l4 4-4 4 M5 8h10a4 4 0 0 0 4-4 M2 4h6",
  box: "m12 3 9 5v9l-9 5-9-5V8z m0 10 9-5 M12 13 3 8 M12 13v9 M7 5l9 5",
  chart: "M4 3v17h17 M8 15v-4 M13 15V7 M18 15V4",
  sessions: "M4 4h16v12H9l-5 4z M8 8h8 M8 12h5",
  logs: "M8 5h12 M8 12h12 M8 19h12 M3 5h.01 M3 12h.01 M3 19h.01",
  settings:
    "M12 8a4 4 0 1 0 0 8 4 4 0 0 0 0-8 M9 3h6l1 3 3 1 2 5-2 5-3 1-1 3H9l-1-3-3-1-2-5 2-5 3-1z",
  arrow: "M5 12h14 M14 7l5 5-5 5",
  chevron: "m9 5 7 7-7 7",
  trash: "M3 6h18 M9 6V3h6v3 M5 6l1 15h12l1-15 M10 10v7 M14 10v7",
  plus: "M12 5v14 M5 12h14",
  search: "M10 3a7 7 0 1 0 0 14 7 7 0 0 0 0-14 M15 15l6 6",
  check: "m5 12 4 4L19 6",
  close: "m6 6 12 12 M6 18 18 6",
  copy: "M8 8h12v12H8z M16 4H4v12",
  refresh: "M20 7a9 9 0 1 0 1 8 M20 2v6h-6",
  shield: "M12 3 3 6v6c0 5 9 10 9 10s9-5 9-10V6z m-4 9 3 3 5-6",
  terminal: "m5 6 5 6-5 6 M13 18h6",
  pulse: "M2 12h5l3-8 4 16 3-8h5",
  clock: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18 M12 7v5l3 2",
  download: "M12 3v12 m-5-5 5 5 5-5 M4 16v5h16v-5",
  info: "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18 M12 11v6 M12 7h.01",
  link: "m10 8 3-3a4 4 0 0 1 6 6l-3 3 M14 16l-3 3a4 4 0 0 1-6-6l3-3 M8 16l8-8",
  menu: "M4 6h16 M4 12h16 M4 18h16",
};
</script>
<template>
  <svg
    :width="size"
    :height="size"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.65"
    stroke-linecap="round"
    stroke-linejoin="round"
    aria-hidden="true"
  >
    <path :d="paths[name] || paths.box" />
  </svg>
</template>
