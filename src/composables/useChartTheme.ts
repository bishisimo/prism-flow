import { computed, ref, onMounted } from "vue";

const CHART_COLOR_VARS = [
  "--accent-muted",
  "--violet",
  "--cyan",
  "--green",
  "--amber",
  "--rose",
  "#f472b6",
  "#60a5fa",
];

function readVar(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

export function useChartTheme() {
  const tick = ref(0);

  function onThemeChange() {
    tick.value++;
  }

  onMounted(() => {
    new MutationObserver(onThemeChange).observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme"],
    });
  });

  const colors = computed(() => {
    void tick.value;
    return CHART_COLOR_VARS.map((v) => (v.startsWith("--") ? readVar(v) : v));
  });

  const baseOption = computed(() => {
    void tick.value;
    return {
      color: colors.value,
      backgroundColor: "transparent",
      textStyle: {
        fontFamily: readVar("--mono") || "monospace",
        color: readVar("--text-dim"),
        fontSize: 10,
      },
      title: {
        textStyle: { color: readVar("--text"), fontSize: 13, fontWeight: 500 },
      },
      legend: {
        textStyle: { color: readVar("--text-dim"), fontSize: 12 },
      },
      tooltip: {
        backgroundColor: readVar("--bg-panel"),
        borderColor: readVar("--border"),
        borderWidth: 1,
        textStyle: {
          color: readVar("--text-muted"),
          fontSize: 12,
          fontFamily: readVar("--mono") || "monospace",
        },
      },
      categoryAxis: {
        axisLine: { lineStyle: { color: readVar("--border-subtle") } },
        axisTick: { lineStyle: { color: readVar("--border-subtle") } },
        axisLabel: { color: readVar("--text-dim"), fontSize: 10 },
        splitLine: {
          lineStyle: { color: readVar("--border-subtle"), type: "dashed" },
        },
      },
      valueAxis: {
        axisLine: { show: false },
        axisTick: { show: false },
        axisLabel: { color: readVar("--text-dim"), fontSize: 10 },
        splitLine: {
          lineStyle: { color: readVar("--border-subtle"), type: "dashed" },
        },
      },
    };
  });

  return { colors, baseOption };
}
