<script setup lang="ts">
import { computed } from "vue";
import type { DailyUsage } from "../../types";
import { formatTokens } from "./chartUtils";

const props = withDefaults(
  defineProps<{
    items: DailyUsage[];
    emptyText?: string;
  }>(),
  {
    emptyText: "暂无数据",
  },
);

const rows = computed(() => [...props.items].reverse());

const PAD = { top: 12, right: 48, bottom: 28, left: 48 };
const W = 600;
const H = 180;
const plotW = W - PAD.left - PAD.right;
const plotH = H - PAD.top - PAD.bottom;

const maxReq = computed(() =>
  rows.value.reduce((m, r) => Math.max(m, r.request_count), 0) || 1,
);

const maxTok = computed(() =>
  rows.value.reduce((m, r) => Math.max(m, r.total_tokens), 0) || 1,
);

function x(i: number) {
  return PAD.left + (i / Math.max(rows.value.length - 1, 1)) * plotW;
}

function yReq(v: number) {
  return PAD.top + plotH - (v / maxReq.value) * plotH;
}

function yTok(v: number) {
  return PAD.top + plotH - (v / maxTok.value) * plotH;
}

function buildCurve(
  values: number[],
  yFn: (v: number) => number,
): string {
  const pts: [number, number][] = values.map((v, i) => [x(i), yFn(v)]);
  if (!pts.length) return "";
  if (pts.length === 1) return `M ${pts[0][0]} ${pts[0][1]}`;

  let d = `M ${pts[0][0]} ${pts[0][1]}`;
  for (let i = 0; i < pts.length - 1; i++) {
    const [px, py] = pts[Math.max(0, i - 1)];
    const [cx, cy] = pts[i];
    const [nx, ny] = pts[i + 1];
    const [nnx, nny] = pts[Math.min(pts.length - 1, i + 2)];
    const t = 0.3;
    d += ` C ${cx + (nx - px) * t} ${cy + (ny - py) * t} ${nx - (nnx - cx) * t} ${ny - (nny - cy) * t} ${nx} ${ny}`;
  }
  return d;
}

const reqPath = computed(() =>
  buildCurve(rows.value.map((r) => r.request_count), yReq),
);
const tokPath = computed(() =>
  buildCurve(rows.value.map((r) => r.total_tokens), yTok),
);

const yTicksLeft = computed(() => {
  const m = maxReq.value;
  const step = m <= 4 ? 1 : Math.ceil(m / 4);
  const ticks: number[] = [];
  for (let v = 0; v <= m; v += step) ticks.push(v);
  if (ticks[ticks.length - 1] !== m) ticks.push(m);
  return ticks;
});

const yTicksRight = computed(() => {
  const m = maxTok.value;
  const step = m <= 4 ? 1 : Math.ceil(m / 4);
  const ticks: number[] = [];
  for (let v = 0; v <= m; v += step) ticks.push(v);
  if (ticks[ticks.length - 1] !== m) ticks.push(m);
  return ticks;
});

const xLabels = computed(() => {
  const len = rows.value.length;
  if (len <= 1) return [{ i: 0, label: rows.value[0]?.date ?? "" }];
  const step = len <= 12 ? 1 : len <= 24 ? 3 : 6;
  return rows.value
    .map((r, i) => (i % step === 0 ? { i, label: shortLabel(r.date) } : null))
    .filter((v): v is { i: number; label: string } => v !== null);
});

function shortLabel(date: string) {
  const spaceIdx = date.indexOf(" ");
  if (spaceIdx === -1) {
    const parts = date.split("-");
    return parts.length === 3 ? `${parts[1]}/${parts[2]}` : date;
  }
  return date.slice(spaceIdx + 1);
}

const dotPoints = computed(() =>
  rows.value.map((r, i) => ({
    cx: x(i),
    cyReq: yReq(r.request_count),
    cyTok: yTok(r.total_tokens),
    date: r.date,
    tokens: r.total_tokens,
    requests: r.request_count,
  })),
);
</script>

<template>
  <div v-if="!rows.length" class="line-chart-empty">{{ emptyText }}</div>
  <div v-else class="line-chart-wrap">
    <div class="line-chart-legend">
      <span><i class="dot requests" />请求数</span>
      <span><i class="dot tokens" />Token</span>
    </div>
    <svg :viewBox="`0 0 ${W} ${H}`" class="line-chart" preserveAspectRatio="xMidYMid meet">
      <!-- grid -->
      <g class="grid-lines">
        <line
          v-for="tick in yTicksLeft"
          :key="tick"
          :x1="PAD.left"
          :x2="PAD.left + plotW"
          :y1="yReq(tick)"
          :y2="yReq(tick)"
        />
      </g>

      <!-- left y-axis (requests) -->
      <g class="axis-labels">
        <text
          v-for="tick in yTicksLeft"
          :key="'l' + tick"
          :x="PAD.left - 6"
          :y="yReq(tick) + 3"
          text-anchor="end"
        >{{ tick }}</text>
      </g>

      <!-- right y-axis (tokens) -->
      <g class="axis-labels">
        <text
          v-for="tick in yTicksRight"
          :key="'r' + tick"
          :x="PAD.left + plotW + 6"
          :y="yTok(tick) + 3"
          text-anchor="start"
        >{{ formatTokens(tick) }}</text>
      </g>

      <!-- x-axis labels -->
      <g class="axis-labels">
        <text
          v-for="lbl in xLabels"
          :key="'x' + lbl.i"
          :x="x(lbl.i)"
          :y="H - 4"
          text-anchor="middle"
        >{{ lbl.label }}</text>
      </g>

      <!-- curves -->
      <path :d="tokPath" class="line-curve tokens" />
      <path :d="reqPath" class="line-curve requests" />

      <!-- dots -->
      <g v-for="(pt, idx) in dotPoints" :key="idx" class="dot-group">
        <circle :cx="pt.cx" :cy="pt.cyReq" r="3" class="line-dot requests" />
        <circle :cx="pt.cx" :cy="pt.cyTok" r="3" class="line-dot tokens" />
        <rect
          :x="Math.min(pt.cx - 58, W - 120)"
          :y="Math.min(pt.cyReq, pt.cyTok) - 54"
          width="116"
          height="42"
          rx="4"
          class="tooltip-bg"
        />
        <text
          :x="Math.min(pt.cx, W - 62)"
          :y="Math.min(pt.cyReq, pt.cyTok) - 38"
          text-anchor="middle"
          class="tooltip-text"
        >{{ shortLabel(pt.date) }} · {{ pt.requests }} 次</text>
        <text
          :x="Math.min(pt.cx, W - 62)"
          :y="Math.min(pt.cyReq, pt.cyTok) - 24"
          text-anchor="middle"
          class="tooltip-text"
        >{{ formatTokens(pt.tokens) }} token</text>
      </g>
    </svg>
  </div>
</template>

<style scoped>
.line-chart-empty {
  color: var(--text-dim);
  font-size: 13px;
  padding: 24px 0;
  text-align: center;
}

.line-chart-wrap {
  display: flex;
  flex-direction: column;
  gap: 8px;
}

.line-chart-legend {
  display: flex;
  gap: 16px;
  font-size: 12px;
  color: var(--text-dim);
}

.line-chart-legend .dot {
  display: inline-block;
  width: 8px;
  height: 8px;
  border-radius: 2px;
  margin-right: 6px;
  vertical-align: middle;
}

.line-chart-legend .dot.requests {
  background: var(--cyan);
}

.line-chart-legend .dot.tokens {
  background: var(--accent);
}

.line-chart {
  width: 100%;
  height: auto;
  overflow: visible;
}

.grid-lines line {
  stroke: var(--border-subtle);
  stroke-width: 0.5;
  stroke-dasharray: 3 3;
}

.axis-labels text {
  fill: var(--text-dim);
  font-size: 10px;
  font-family: var(--mono);
}

.line-curve {
  fill: none;
  stroke-width: 2;
  stroke-linecap: round;
  stroke-linejoin: round;
}

.line-curve.requests {
  stroke: var(--cyan);
}

.line-curve.tokens {
  stroke: var(--accent);
}

.line-dot {
  stroke: var(--bg-panel);
  stroke-width: 2;
}

.line-dot.requests {
  fill: var(--cyan);
}

.line-dot.tokens {
  fill: var(--accent);
}

.dot-group .tooltip-bg {
  fill: var(--bg-panel);
  stroke: var(--border);
  stroke-width: 0.5;
  opacity: 0;
  transition: opacity 0.15s;
  pointer-events: none;
}

.dot-group .tooltip-text {
  fill: var(--text-muted);
  font-size: 9px;
  font-family: var(--mono);
  opacity: 0;
  transition: opacity 0.15s;
  pointer-events: none;
}

.dot-group:hover .tooltip-bg,
.dot-group:hover .tooltip-text {
  opacity: 1;
}
</style>
