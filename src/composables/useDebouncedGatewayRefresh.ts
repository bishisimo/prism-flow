import { onMounted, onUnmounted } from "vue";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import { runningInTauri } from "../services/backend";

/**
 * 在页面挂载时刷新，并在网关请求完成时合并触发 refresh。
 * 连续完成的请求在 waitMs 内只刷新一次；离开页面时取消监听。
 */
export function useDebouncedGatewayRefresh(
  refresh: () => void | Promise<void>,
  waitMs = 400,
  options: { immediate?: boolean } = {},
) {
  const immediate = options.immediate ?? true;
  let timer: ReturnType<typeof window.setTimeout> | null = null;
  let unlisten: UnlistenFn | null = null;

  function schedule() {
    if (timer != null) {
      window.clearTimeout(timer);
    }
    timer = window.setTimeout(() => {
      timer = null;
      void refresh();
    }, waitMs);
  }

  onMounted(async () => {
    if (immediate) {
      await refresh();
    }
    if (!runningInTauri()) {
      return;
    }
    unlisten = await listen("gateway:request_completed", schedule);
  });

  onUnmounted(() => {
    if (timer != null) {
      window.clearTimeout(timer);
      timer = null;
    }
    if (unlisten) {
      unlisten();
      unlisten = null;
    }
  });
}
