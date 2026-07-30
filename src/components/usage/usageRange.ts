export type UsageRangePreset =
  | "today"
  | "day"
  | "week"
  | "week-7"
  | "month"
  | "month-30"
  | "custom";

export interface UsageSummaryQuery {
  start?: string | null;
  end?: string | null;
}

export const USAGE_RANGE_PRESETS: { id: UsageRangePreset; label: string }[] = [
  { id: "today", label: "今天" },
  { id: "day", label: "昨天" },
  { id: "week", label: "本周" },
  { id: "week-7", label: "上周" },
  { id: "month", label: "本月" },
  { id: "month-30", label: "上个月" },
  { id: "custom", label: "自定义" },
];

export function isCalendarPreset(preset: UsageRangePreset): boolean {
  return (
    preset === "today" ||
    preset === "day" ||
    preset === "week" ||
    preset === "week-7" ||
    preset === "month" ||
    preset === "month-30"
  );
}

export function resolveUsageRange(
  preset: UsageRangePreset,
  customRange: [number, number] | null,
): UsageSummaryQuery {
  const now = new Date();

  switch (preset) {
    case "today": {
      const start = new Date(now);
      start.setHours(0, 0, 0, 0);
      const end = new Date(now);
      end.setHours(23, 59, 59, 999);
      return { start: start.toISOString(), end: end.toISOString() };
    }
    case "day": {
      const start = new Date(now);
      start.setDate(start.getDate() - 1);
      start.setHours(0, 0, 0, 0);
      const end = new Date(start);
      end.setHours(23, 59, 59, 999);
      return { start: start.toISOString(), end: end.toISOString() };
    }
    case "week": {
      const start = new Date(now);
      const day = start.getDay();
      const diff = day === 0 ? 6 : day - 1;
      start.setDate(start.getDate() - diff);
      start.setHours(0, 0, 0, 0);
      const end = new Date(now);
      end.setHours(23, 59, 59, 999);
      return { start: start.toISOString(), end: end.toISOString() };
    }
    case "week-7": {
      // 上周：上一个完整周一至周日
      const start = new Date(now);
      const day = start.getDay();
      const diff = day === 0 ? 6 : day - 1;
      start.setDate(start.getDate() - diff - 7);
      start.setHours(0, 0, 0, 0);
      const end = new Date(start);
      end.setDate(end.getDate() + 6);
      end.setHours(23, 59, 59, 999);
      return { start: start.toISOString(), end: end.toISOString() };
    }
    case "month": {
      const start = new Date(now.getFullYear(), now.getMonth(), 1);
      start.setHours(0, 0, 0, 0);
      const end = new Date(now);
      end.setHours(23, 59, 59, 999);
      return { start: start.toISOString(), end: end.toISOString() };
    }
    case "month-30": {
      const start = new Date(now.getFullYear(), now.getMonth() - 1, 1);
      start.setHours(0, 0, 0, 0);
      const end = new Date(now.getFullYear(), now.getMonth(), 0);
      end.setHours(23, 59, 59, 999);
      return { start: start.toISOString(), end: end.toISOString() };
    }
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
  const presetLabel =
    USAGE_RANGE_PRESETS.find((item) => item.id === preset)?.label ?? preset;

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
