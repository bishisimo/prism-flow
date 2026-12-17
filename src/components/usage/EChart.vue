<script setup lang="ts">
import { computed } from "vue";
import "./echartsInit";
import VChart from "vue-echarts";
import { useChartTheme } from "../../composables/useChartTheme";

const props = withDefaults(
  defineProps<{
    option: Record<string, any>;
    height?: number;
  }>(),
  { height: 180 },
);

const { baseOption } = useChartTheme();

// Let ECharts merge axis and legend defaults with each chart's formatters.
const style = computed(() => ({
  height: `${props.height}px`,
  width: "100%",
}));
</script>

<template>
  <VChart :theme="baseOption" :option="option" autoresize :style="style" />
</template>
