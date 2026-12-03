import type { CSSProperties } from "react";

/** One moment of the pedal trace. Both values run 0..1. */
export type TraceSample = {
  readonly throttle: number;
  readonly brake: number;
};

export type InputTelemetryProps = {
  /** 0..1 */
  readonly throttle: number;
  /** 0..1 */
  readonly brake: number;
  /** 0..1 */
  readonly clutch: number;
  /** -1 (full left) .. 1 (full right) */
  readonly steering: number;
  /** Oldest first, evenly spaced in time. */
  readonly trace: readonly TraceSample[];
};

// Layout, in CSS pixels. The outer box is the Figma frame; the inner row is what is left
// after the 1px border and 12px padding.
export const INPUT_TELEMETRY_WIDTH = 582;
export const INPUT_TELEMETRY_HEIGHT = 138;
const PADDING = 12;
const TRACE_WIDTH = 288;
const TRACE_HEIGHT = 112;
const BAR_WIDTH = 44;
const BAR_TRACK_HEIGHT = 76;
const STEERING_SIZE = 84;
/** How far the steering marker swings from the top of the ring at full lock. */
const STEERING_SWEEP_DEG = 135;

const GRID_ROWS = 4;
const GRID_COLUMNS = 6;

function percent(value: number): number {
  return Math.round(value * 100);
}

function polyline(samples: readonly TraceSample[], pick: (sample: TraceSample) => number): string {
  const lastIndex = Math.max(samples.length - 1, 1);
  return samples
    .map((sample, index) => {
      const x = (index / lastIndex) * TRACE_WIDTH;
      const y = TRACE_HEIGHT - pick(sample) * TRACE_HEIGHT;
      return `${x.toFixed(1)},${y.toFixed(1)}`;
    })
    .join(" ");
}

function Trace({ samples }: { readonly samples: readonly TraceSample[] }) {
  const rows = Array.from({ length: GRID_ROWS + 1 }, (_, i) => (i / GRID_ROWS) * TRACE_HEIGHT);
  const columns = Array.from({ length: GRID_COLUMNS + 1 }, (_, i) => (i / GRID_COLUMNS) * TRACE_WIDTH);
  return (
    <svg width={TRACE_WIDTH} height={TRACE_HEIGHT} viewBox={`0 0 ${TRACE_WIDTH} ${TRACE_HEIGHT}`} style={{ display: "block", overflow: "visible" }}>
      <g stroke="var(--border-subtle)" strokeWidth={1} opacity={0.6}>
        {rows.map((y) => (
          <line key={`row-${y}`} x1={0} x2={TRACE_WIDTH} y1={y} y2={y} />
        ))}
        {columns.map((x) => (
          <line key={`column-${x}`} x1={x} x2={x} y1={0} y2={TRACE_HEIGHT} />
        ))}
      </g>
      <polyline points={polyline(samples, (s) => s.brake)} fill="none" stroke="var(--telemetry-brake)" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
      <polyline points={polyline(samples, (s) => s.throttle)} fill="none" stroke="var(--telemetry-throttle)" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
    </svg>
  );
}

function Bar({ label, value, color }: { readonly label: string; readonly value: number; readonly color: string }) {
  const caption: CSSProperties = {
    height: 16,
    lineHeight: "16px",
    textAlign: "center",
  };
  return (
    <div style={{ width: BAR_WIDTH, display: "flex", flexDirection: "column", justifyContent: "space-between", alignItems: "stretch" }}>
      <span style={{ ...caption, fontFamily: "var(--font-condensed)", fontWeight: 600, fontSize: 13, letterSpacing: "0.08em", color: "var(--text-secondary)" }}>{label}</span>
      <div style={{ height: BAR_TRACK_HEIGHT, borderRadius: 6, background: "var(--bg-raised)", display: "flex", alignItems: "flex-end", overflow: "hidden" }}>
        <div style={{ width: "100%", height: `${percent(value)}%`, background: color }} />
      </div>
      <span style={{ ...caption, fontFamily: "var(--font-mono)", fontSize: 12, color: "var(--text-primary)" }}>{percent(value)}%</span>
    </div>
  );
}

function Steering({ value }: { readonly value: number }) {
  const center = STEERING_SIZE / 2;
  const radius = center - 8;
  return (
    <svg width={STEERING_SIZE} height={STEERING_SIZE} viewBox={`0 0 ${STEERING_SIZE} ${STEERING_SIZE}`} style={{ display: "block" }}>
      <circle cx={center} cy={center} r={radius} fill="none" stroke="var(--border-strong)" strokeWidth={4} />
      <g transform={`rotate(${value * STEERING_SWEEP_DEG} ${center} ${center})`}>
        <circle cx={center} cy={center - radius} r={6} fill="var(--accent-default)" />
      </g>
    </svg>
  );
}

/** The Input Telemetry overlay: a pedal trace, three pedal bars and a steering ring. Static, driven only by props. */
export function InputTelemetry({ throttle, brake, clutch, steering, trace }: InputTelemetryProps) {
  return (
    <div
      data-testid="input-telemetry"
      style={{
        boxSizing: "border-box",
        width: INPUT_TELEMETRY_WIDTH,
        height: INPUT_TELEMETRY_HEIGHT,
        padding: PADDING,
        display: "flex",
        alignItems: "center",
        gap: 16,
        background: "color-mix(in srgb, var(--bg-surface) 85%, transparent)",
        border: "1px solid var(--border-subtle)",
        borderRadius: "var(--radius-12)",
        fontFamily: "var(--font-ui)",
        userSelect: "none",
      }}
    >
      <Trace samples={trace} />
      <div style={{ display: "flex", alignSelf: "stretch", gap: 10 }}>
        <Bar label="CLT" value={clutch} color="var(--telemetry-clutch)" />
        <Bar label="BRK" value={brake} color="var(--telemetry-brake)" />
        <Bar label="THR" value={throttle} color="var(--telemetry-throttle)" />
      </div>
      <Steering value={steering} />
    </div>
  );
}
