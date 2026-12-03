import { InputTelemetry, type TraceSample } from "../overlays/input-telemetry/InputTelemetry";

/**
 * Where an overlay sits. Position is the overlay's center as a fraction of the
 * monitor, so a preset survives a resolution change.
 */
type Placement = {
  readonly x: number;
  readonly y: number;
  readonly scale: number;
  readonly opacity: number;
};

const INPUT_TELEMETRY_PLACEMENT: Placement = { x: 0.5, y: 0.82, scale: 1, opacity: 1 };

// Sample data for the unit 2 probe. Unit 3 replaces it with live pedals.
const SAMPLE_TRACE: readonly TraceSample[] = [
  { throttle: 0.0, brake: 0.0 },
  { throttle: 0.1, brake: 0.0 },
  { throttle: 0.3, brake: 0.0 },
  { throttle: 0.55, brake: 0.0 },
  { throttle: 0.8, brake: 0.0 },
  { throttle: 1.0, brake: 0.0 },
  { throttle: 1.0, brake: 0.0 },
  { throttle: 1.0, brake: 0.0 },
  { throttle: 1.0, brake: 0.0 },
  { throttle: 0.9, brake: 0.0 },
  { throttle: 0.4, brake: 0.2 },
  { throttle: 0.0, brake: 0.7 },
  { throttle: 0.0, brake: 1.0 },
  { throttle: 0.0, brake: 0.95 },
  { throttle: 0.0, brake: 0.85 },
  { throttle: 0.0, brake: 0.7 },
  { throttle: 0.0, brake: 0.55 },
  { throttle: 0.05, brake: 0.4 },
  { throttle: 0.15, brake: 0.3 },
  { throttle: 0.3, brake: 0.2 },
  { throttle: 0.45, brake: 0.1 },
  { throttle: 0.6, brake: 0.05 },
  { throttle: 0.72, brake: 0.0 },
  { throttle: 0.85, brake: 0.0 },
  { throttle: 1.0, brake: 0.0 },
  { throttle: 1.0, brake: 0.0 },
  { throttle: 0.9, brake: 0.0 },
  { throttle: 0.8, brake: 0.0 },
  { throttle: 0.75, brake: 0.0 },
  { throttle: 0.72, brake: 0.0 },
];

export function Stage() {
  const placement = INPUT_TELEMETRY_PLACEMENT;
  return (
    <div style={{ position: "fixed", inset: 0, pointerEvents: "none" }}>
      <div
        style={{
          position: "absolute",
          left: `${placement.x * 100}%`,
          top: `${placement.y * 100}%`,
          transform: `translate(-50%, -50%) scale(${placement.scale})`,
          opacity: placement.opacity,
        }}
      >
        <InputTelemetry throttle={0.72} brake={0} clutch={0.18} steering={0.35} trace={SAMPLE_TRACE} />
      </div>
    </div>
  );
}
