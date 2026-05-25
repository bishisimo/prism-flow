export type UsageRangePreset = "current" | "day" | "week" | "month" | "custom";

export interface UsageSummaryQuery {
  start?: string | null;
  end?: string | null;
}

export const USAGE_RANGE_PRESETS: { id: UsageRangePreset; label: string }[] = [
  { id: "current", label: "当前" },
  { id: "day", label: "近一天" },
  { id: "week", label: "近一周" },
  { id: "month", label: "近一月" },
  { id: "custom", label: "自定义" },
];

const DAY_MS = 24 * 60 * 60 * 1000;

export function resolveUsageRange(
  preset: UsageRangePreset,
  customRange: [number, number] | null,
): UsageSummaryQuery {
  const now = new Date();

  switch (preset) {
    case "current":
      return {};
    case "day":
      return {
        start: new Date(now.getTime() - DAY_MS).toISOString(),
        end: now.toISOString(),
      };
    case "week":
      return {
        start: new Date(now.getTime() - 7 * DAY_MS).toISOString(),
        end: now.toISOString(),
      };
    case "month":
      return {
        start: new Date(now.getTime() - 30 * DAY_MS).toISOString(),
        end: now.toISOString(),
      };
    case "custom": {
      if (!customRange) {
        return {};
      }
      const [startMs, endMs] = customRange;
      const start = new Date(startMs);
      start.setHours(0, 0, 0, 0);
      const end = new Date(endMs);
      end.setHours(23, 59, 59, 999);
      return {
        start: start.toISOString(),
        end: end.toISOString(),
      };
    }
  }
}

export function formatUsageRangeLabel(
  preset: UsageRangePreset,
  query: UsageSummaryQuery,
): string {
  const presetLabel = USAGE_RANGE_PRESETS.find((item) => item.id === preset)?.label ?? preset;

  if (preset === "current") {
    return "当前（全部已存日志）";
  }

  if (preset !== "custom") {
    return presetLabel;
  }

  if (!query.start || !query.end) {
    return "自定义（请选择日期范围）";
  }

  const start = new Date(query.start);
  const end = new Date(query.end);
  const fmt = new Intl.DateTimeFormat("zh-CN", {
    year: "numeric",
    month: "2-digit",
    day: "2-digit",
  });
  return `${fmt.format(start)} — ${fmt.format(end)}`;
}

export function defaultCustomRange(): [number, number] {
  const end = new Date();
  end.setHours(0, 0, 0, 0);
  const start = new Date(end);
  start.setDate(start.getDate() - 6);
  return [start.getTime(), end.getTime()];
}
