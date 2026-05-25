export interface ChartSeriesItem {
  key: string;
  label: string;
  input_tokens: number;
  output_tokens: number;
  total_tokens: number;
  request_count?: number;
}

export interface DonutSegment {
  key: string;
  label: string;
  value: number;
  color: string;
  percent: number;
}

export const CHART_COLORS = [
  "var(--accent)",
  "var(--green)",
  "var(--amber)",
  "#7c5cff",
  "#f07178",
  "#56cfe1",
  "#ff8fab",
  "#90be6d",
];

export function formatTokens(value: number) {
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`;
  if (value >= 1_000) return `${(value / 1_000).toFixed(1)}K`;
  return value.toLocaleString();
}

export function maxTotal(items: ChartSeriesItem[]) {
  return items.reduce((max, item) => Math.max(max, item.total_tokens), 0) || 1;
}

export function toDonutSegments(
  items: ChartSeriesItem[],
  valueKey: "total_tokens" | "request_count" = "total_tokens",
): DonutSegment[] {
  const total = items.reduce((sum, item) => sum + (item[valueKey] ?? item.total_tokens), 0);
  if (total <= 0) return [];

  return items.map((item, index) => {
    const value = valueKey === "request_count" ? (item.request_count ?? 0) : item.total_tokens;
    const percent = value / total;
    return {
      key: item.key,
      label: item.label,
      value,
      color: CHART_COLORS[index % CHART_COLORS.length],
      percent,
    };
  });
}

export function donutArcs(segments: DonutSegment[]) {
  const radius = 42;
  const circumference = 2 * Math.PI * radius;
  let offset = 0;

  return segments.map((segment) => {
    const length = segment.percent * circumference;
    const dasharray = `${length} ${circumference - length}`;
    const dashoffset = -offset;
    offset += length;
    return { ...segment, dasharray, dashoffset, radius, circumference };
  });
}
