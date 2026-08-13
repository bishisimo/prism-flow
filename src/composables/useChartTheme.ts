import { computed, ref, onMounted } from "vue";

/**
 * 分类色板：冷暖交替、相邻色相尽量拉开，供饼图/多系列默认取色。
 * 顺序约为 cyan → amber → violet → green → rose → sky → pink → indigo。
 */
const CATEGORICAL_VARS = [
  "--cyan",
  "--amber",
  "--violet",
  "--green",
  "--rose",
  "#60a5fa",
  "#f472b6",
  "--accent",
] as const;

function readVar(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

function resolveColor(token: string, fallback: string): string {
  if (token.startsWith("--")) return readVar(token) || fallback;
  return token;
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
    const fallbacks = [
      "#22d3ee",
      "#fbbf24",
      "#a78bfa",
      "#34d399",
      "#f87171",
      "#60a5fa",
      "#f472b6",
      "#818cf8",
    ];
    return CATEGORICAL_VARS.map((token, i) => resolveColor(token, fallbacks[i]));
  });

  /**
   * 具名系列色：按数据语义绑定，避免相邻系列落在相近色相。
   * - input / output：冷青 vs 暖琥珀（构成对比）
   * - cache：紫，介于二者之间又易辨认
   * - cost / requests / success / cacheHit：费用、体量、健康、效率
   */
  const series = computed(() => {
    void tick.value;
    return {
      input: readVar("--cyan") || "#22d3ee",
      cache: readVar("--violet") || "#a78bfa",
      output: readVar("--amber") || "#fbbf24",
      cost: readVar("--amber") || "#fbbf24",
      requests: readVar("--cyan") || "#22d3ee",
      tokens: readVar("--accent") || "#818cf8",
      success: readVar("--green") || "#34d399",
      cacheHit: readVar("--cyan") || "#22d3ee",
      danger: readVar("--rose") || "#f87171",
    };
  });

  /** 双线对比：冷色（体量）与暖色（费用/第二度量）。 */
  const dualLinePair = computed(() => ({
    cool: series.value.requests,
    warm: series.value.cost,
  }));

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
      // 默认不展示图例；需要时由各图表自行配置 legend。
      legend: {
        show: false,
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

  return { colors, series, dualLinePair, baseOption };
}
