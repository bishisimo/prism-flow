export interface ChartSeriesItem {
  key: string;
  label: string;
  input_tokens: number;
  output_tokens: number;
  total_tokens: number;
  request_count?: number;
  estimated_cost_usd?: number;
  priced_request_count?: number;
  unpriced_request_count?: number;
}

export interface DonutSegment {
  key: string;
  label: string;
  value: number;
  color: string;
  percent: number;
}

export const CHART_COLORS = [
  "var(--accent-muted)",
  "var(--violet)",
  "var(--cyan)",
  "var(--green)",
  "var(--amber)",
  "var(--rose)",
  "#f472b6",
  "#60a5fa",
];

export function formatTokens(value: number) {
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`;
  if (value >= 1_000) return `${(value / 1_000).toFixed(1)}K`;
  return value.toLocaleString();
}

export function formatCost(usd: number) {
  if (usd >= 100) return `$${usd.toFixed(2)}`;
  if (usd >= 1) return `$${usd.toFixed(2)}`;
  if (usd >= 0.01) return `$${usd.toFixed(3)}`;
  if (usd > 0) return `$${usd.toFixed(4)}`;
  return "$0.00";
}

export function maxTotal(items: ChartSeriesItem[]) {
  return items.reduce((max, item) => Math.max(max, item.total_tokens), 0) || 1;
}

export function maxCost(items: ChartSeriesItem[]) {
  return items.reduce((max, item) => Math.max(max, item.estimated_cost_usd ?? 0), 0) || 1;
}

export type DonutMetric = "total_tokens" | "request_count" | "estimated_cost_usd";

function metricValue(item: ChartSeriesItem, valueKey: DonutMetric): number {
  if (valueKey === "request_count") {
    return item.request_count ?? 0;
  }
  if (valueKey === "estimated_cost_usd") {
    return item.estimated_cost_usd ?? 0;
  }
  return item.total_tokens;
}

export function toDonutSegments(
  items: ChartSeriesItem[],
  valueKey: DonutMetric = "total_tokens",
): DonutSegment[] {
  const total = items.reduce((sum, item) => sum + metricValue(item, valueKey), 0);
  if (total <= 0) return [];

  return items
    .map((item, index) => {
      const value = metricValue(item, valueKey);
      if (value <= 0) {
        return null;
      }
      return {
        key: item.key,
        label: item.label,
        value,
        color: CHART_COLORS[index % CHART_COLORS.length],
        percent: value / total,
      };
    })
    .filter((segment): segment is DonutSegment => segment !== null);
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
