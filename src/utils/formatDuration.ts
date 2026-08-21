/**
 * 把毫秒耗时格式化为可读时长：不足 1 秒为 ms，不足 1 分钟为 s，更长为 m+s。
 * 空值显示为 "—"。
 */
export function formatDurationMs(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms)) return "—";
  const n = Math.max(0, Math.round(ms));
  if (n < 1000) return `${n}ms`;
  if (n < 10_000) {
    const s = (n / 1000).toFixed(1).replace(/\.0$/, "");
    return `${s}s`;
  }
  if (n < 60_000) return `${Math.round(n / 1000)}s`;
  const m = Math.floor(n / 60_000);
  const s = Math.round((n % 60_000) / 1000);
  return s === 0 ? `${m}m` : `${m}m ${s}s`;
}
