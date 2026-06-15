/**
 * Parse a human-friendly token count string into a number.
 * Supports: "1M", "200K", "1.5M", "128000", "1,000,000", etc.
 * Returns undefined for empty or invalid input.
 */
export function parseTokenInput(raw: string): number | undefined {
  const trimmed = raw.trim();
  if (!trimmed) return undefined;

  const normalized = trimmed.replace(/,/g, "");
  const match = /^(\d+(?:\.\d+)?)\s*([kKmM])?$/.exec(normalized);
  if (!match) return undefined;

  const num = parseFloat(match[1]);
  if (isNaN(num)) return undefined;

  const unit = (match[2] ?? "").toUpperCase();
  if (unit === "M") return Math.round(num * 1_000_000);
  if (unit === "K") return Math.round(num * 1_000);
  return Math.round(num);
}

/**
 * Format a token count number for display in an input field.
 * Uses K/M suffixes for round values, raw number otherwise.
 */
export function formatTokenDisplay(value: number | undefined | null): string {
  if (value == null) return "";
  if (value >= 1_000_000 && value % 1_000_000 === 0) return `${value / 1_000_000}M`;
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1)}M`;
  if (value >= 1_000 && value % 1_000 === 0) return `${value / 1_000}K`;
  if (value >= 1_000) return `${(value / 1_000).toFixed(1)}K`;
  return String(value);
}
