<script setup lang="ts">
import AppIcon from "./AppIcon.vue";
import type { ChannelKind } from "../types";

defineProps<{ kind?: ChannelKind | null; size?: number }>();

const icons: Record<ChannelKind, string> = {
  deep_seek: "deepseek-color",
  minimax: "minimax-color",
  kimi: "kimi",
  mimo: "xiaomimimo",
  bailian: "bailian-color",
  siliconflow: "siliconcloud-color",
  opencode_go: "opencode",
  opencode_zen: "opencode",
  open_ai: "openai",
  anthropic: "anthropic",
  open_router: "openrouter",
};
</script>

<template>
  <img
    v-if="kind && icons[kind]"
    :src="`/channel-icons/${icons[kind]}.svg`"
    class="channel-logo"
    :class="{ monochrome: !icons[kind].endsWith('-color') }"
    :width="size ?? 20"
    :height="size ?? 20"
    alt=""
  />
  <AppIcon v-else name="link" :size="size ?? 20" />
</template>

<style scoped>
:global(:root[data-theme="dark"] .channel-logo.monochrome) { filter: invert(1); }
</style>
