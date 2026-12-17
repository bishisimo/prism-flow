import { onUnmounted, ref } from "vue";

type LeaveGuard = () => boolean;

const leaveGuard = ref<LeaveGuard | null>(null);

export function registerLeaveGuard(guard: LeaveGuard) {
  leaveGuard.value = guard;
  onUnmounted(() => {
    if (leaveGuard.value === guard) {
      leaveGuard.value = null;
    }
  });
}

export function canLeave(): boolean {
  return leaveGuard.value ? leaveGuard.value() : true;
}
