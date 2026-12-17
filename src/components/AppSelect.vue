<script setup lang="ts">
import { NSelect, type SelectOption } from "naive-ui";

withDefaults(
  defineProps<{
    modelValue: string | number | null;
    options: SelectOption[];
    placeholder?: string;
    disabled?: boolean;
    size?: "tiny" | "small" | "medium" | "large";
    clearable?: boolean;
  }>(),
  {
    placeholder: undefined,
    disabled: false,
    size: "medium",
    clearable: false,
  },
);

const emit = defineEmits<{
  "update:modelValue": [value: string | number | null];
}>();

function onUpdate(value: unknown) {
  if (typeof value === "string" || typeof value === "number" || value === null) {
    emit("update:modelValue", value);
  }
}
</script>

<template>
  <NSelect
    class="app-select"
    :value="modelValue"
    :options="options"
    :placeholder="placeholder"
    :disabled="disabled"
    :size="size"
    :clearable="clearable"
    :consistent-menu-width="false"
    @update:value="onUpdate"
  />
</template>

<style scoped>
.app-select {
  min-width: 0;
  width: 100%;
}
</style>
