import { palettes } from "../design/palettes";
import { computed, ref, onMounted, onUnmounted } from "vue";

const categoryKeys = [
  "cyan", "ornament", "violet", "chart-sage",
  "chart-clay", "chart-slate", "green", "rose",
] as const;

function readVar(name: string): string {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim();
}

function chartColor(key: keyof typeof palettes[0]["light"]) {
  return readVar(`--${key}`) || palettes[0].light[key];
}

export function useChartTheme() {
  const tick = ref(0);

  function onThemeChange() {
    tick.value++;
  }

  const observer = new MutationObserver(onThemeChange);
  onUnmounted(() => observer.disconnect());
  onMounted(() => {
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["data-theme", "data-palette", "style"],
    });
  });

  const colors = computed(() => {
    void tick.value;
    return categoryKeys.map(chartColor);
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
      input: chartColor("cyan"),
      cache: chartColor("violet"),
      output: chartColor("amber"),
      cost: chartColor("ornament"),
      requests: chartColor("accent"),
      tokens: chartColor("chart-slate"),
      success: chartColor("green"),
      cacheHit: chartColor("cyan"),
      danger: chartColor("rose"),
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
