import type { CSSProperties } from "react";

/** One moment of the pedal trace. Both values run 0..1, or are `null` when there is no value. */
export type TraceSample = {
  readonly throttle: number | null;
  readonly brake: number | null;
};

/** `null` means no value: the control is unbound, its device is gone, or it has sent nothing yet. */
export type InputTelemetryProps = {
  /** 0..1 */
  readonly throttle: number | null;
  /** 0..1 */
  readonly brake: number | null;
  /** 0..1 */
  readonly clutch: number | null;
  /** Wheel angle in degrees. Negative is left. Zero is straight ahead. */
  readonly steeringDeg: number | null;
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

const GRID_ROWS = 4;
const GRID_COLUMNS = 6;

function percent(value: number): number {
  return Math.round(value * 100);
}

/** An SVG path through the samples. A sample with no value breaks the line instead of dropping it to zero. */
function tracePath(samples: readonly TraceSample[], pick: (sample: TraceSample) => number | null): string {
  const lastIndex = Math.max(samples.length - 1, 1);
  let penDown = false;
  const commands: string[] = [];
  samples.forEach((sample, index) => {
    const value = pick(sample);
    if (value === null) {
      penDown = false;
      return;
    }
    const x = (index / lastIndex) * TRACE_WIDTH;
    const y = TRACE_HEIGHT - value * TRACE_HEIGHT;
    commands.push(`${penDown ? "L" : "M"}${x.toFixed(1)},${y.toFixed(1)}`);
    penDown = true;
  });
  return commands.join(" ");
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
      <path data-testid="trace-brake" d={tracePath(samples, (s) => s.brake)} fill="none" stroke="var(--telemetry-brake)" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
      <path data-testid="trace-throttle" d={tracePath(samples, (s) => s.throttle)} fill="none" stroke="var(--telemetry-throttle)" strokeWidth={2} strokeLinejoin="round" strokeLinecap="round" />
    </svg>
  );
}

function Bar({ id, label, value, color }: { readonly id: string; readonly label: string; readonly value: number | null; readonly color: string }) {
  const caption: CSSProperties = {
    height: 16,
    lineHeight: "16px",
    textAlign: "center",
  };
  return (
    <div style={{ width: BAR_WIDTH, display: "flex", flexDirection: "column", justifyContent: "space-between", alignItems: "stretch" }}>
      <span style={{ ...caption, fontFamily: "var(--font-condensed)", fontWeight: 600, fontSize: 13, letterSpacing: "0.08em", color: "var(--text-secondary)" }}>{label}</span>
      <div style={{ height: BAR_TRACK_HEIGHT, borderRadius: 6, background: "var(--bg-raised)", display: "flex", alignItems: "flex-end", overflow: "hidden" }}>
        <div data-testid={`${id}-fill`} style={{ width: "100%", height: value === null ? "0%" : `${percent(value)}%`, background: color }} />
      </div>
      <span data-testid={`${id}-value`} style={{ ...caption, fontFamily: "var(--font-mono)", fontSize: 12, color: "var(--text-primary)" }}>
        {value === null ? "--" : `${percent(value)}%`}
      </span>
    </div>
  );
}

function Steering({ degrees }: { readonly degrees: number | null }) {
  const center = STEERING_SIZE / 2;
  const radius = center - 8;
  return (
    <svg width={STEERING_SIZE} height={STEERING_SIZE} viewBox={`0 0 ${STEERING_SIZE} ${STEERING_SIZE}`} style={{ display: "block" }}>
      <circle cx={center} cy={center} r={radius} fill="none" stroke="var(--border-strong)" strokeWidth={4} />
      {degrees === null ? null : (
        <g data-testid="steering-marker" data-angle={degrees.toFixed(1)} transform={`rotate(${degrees} ${center} ${center})`}>
          <circle cx={center} cy={center - radius} r={6} fill="var(--accent-default)" />
        </g>
      )}
      <text
        data-testid="steering-value"
        x={center}
        y={center}
        textAnchor="middle"
        dominantBaseline="central"
        fontFamily="var(--font-mono)"
        fontSize={12}
        fill="var(--text-primary)"
      >
        {degrees === null ? "--" : `${Math.round(degrees)}°`}
      </text>
    </svg>
  );
}

/** The Input Telemetry overlay: a pedal trace, three pedal bars and a steering ring. Driven only by props. */
export function InputTelemetry({ throttle, brake, clutch, steeringDeg, trace }: InputTelemetryProps) {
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
        <Bar id="clt" label="CLT" value={clutch} color="var(--telemetry-clutch)" />
        <Bar id="brk" label="BRK" value={brake} color="var(--telemetry-brake)" />
        <Bar id="thr" label="THR" value={throttle} color="var(--telemetry-throttle)" />
      </div>
      <Steering degrees={steeringDeg} />
    </div>
  );
}
