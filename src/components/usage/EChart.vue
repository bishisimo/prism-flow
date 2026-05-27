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

const mergedOption = computed(() => ({
  ...baseOption.value,
  ...props.option,
}));

const style = computed(() => ({
  height: `${props.height}px`,
  width: "100%",
}));
</script>

<template>
  <VChart :option="mergedOption" autoresize :style="style" />
</template>
