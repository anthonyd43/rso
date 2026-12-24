import { InputTelemetry } from "../overlays/input-telemetry/InputTelemetry";
import { DEFAULT_STEERING_RANGE_DEG } from "../shared/controls";
import { useControlsView, useLiveInput } from "../shared/liveInput";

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

export function Stage() {
  const placement = INPUT_TELEMETRY_PLACEMENT;
  const controls = useControlsView();
  const { latest, trace } = useLiveInput();

  const rangeDeg = controls.kind === "ready" ? controls.state.bindings.steeringRangeDeg : DEFAULT_STEERING_RANGE_DEG;
  // The sample says where the wheel is as a fraction of lock to lock. Half the range is each side.
  const steeringDeg = latest?.steering == null ? null : (latest.steering * rangeDeg) / 2;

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
        <InputTelemetry
          throttle={latest?.throttle ?? null}
          brake={latest?.brake ?? null}
          clutch={latest?.clutch ?? null}
          steeringDeg={steeringDeg}
          trace={trace}
        />
      </div>
    </div>
  );
}
