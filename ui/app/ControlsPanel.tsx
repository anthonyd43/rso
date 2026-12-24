import { type CSSProperties, type ReactNode, useState } from "react";
import {
  type AxisRef,
  type BackendView,
  cancelAxisCapture,
  clearBinding,
  type CaptureStatus,
  type Control,
  CONTROLS,
  type ControlBindings,
  type ControlsState,
  type DeviceView,
  type InputSample,
  setSteeringRange,
  startAxisCapture,
} from "../shared/controls";
import { type LiveInput, useControlsView, useLiveInput } from "../shared/liveInput";

const CONTROL_LABEL: Readonly<Record<Control, string>> = {
  throttle: "Throttle",
  brake: "Brake",
  clutch: "Clutch",
  steering: "Steering",
};

const CONTROL_COLOR: Readonly<Record<Control, string>> = {
  throttle: "var(--telemetry-throttle)",
  brake: "var(--telemetry-brake)",
  clutch: "var(--telemetry-clutch)",
  steering: "var(--accent-default)",
};

// What a row is bound to

type RowBinding =
  | { readonly kind: "unassigned" }
  | { readonly kind: "bound"; readonly device: string; readonly axis: string; readonly idTail: string | null }
  | { readonly kind: "missing"; readonly deviceId: string; readonly axis: string };

function sourceOf(bindings: ControlBindings, control: Control): AxisRef | null {
  switch (control) {
    case "throttle":
      return bindings.throttle?.source ?? null;
    case "brake":
      return bindings.brake?.source ?? null;
    case "clutch":
      return bindings.clutch?.source ?? null;
    case "steering":
      return bindings.steering?.source ?? null;
    default: {
      const _exhaustive: never = control;
      return _exhaustive;
    }
  }
}

/**
 * The last characters of a device id. Two controllers can share a name, never an id.
 * It keeps the last two groups, because the Fanatec base's two controllers differ only in
 * the second-to-last one: `…8001-444553540000` and `…8002-444553540000`.
 */
function idTail(id: string): string {
  return id.length > 17 ? `…${id.slice(-17)}` : id;
}

function bindingOf(control: Control, bindings: ControlBindings, devices: readonly DeviceView[]): RowBinding {
  const source = sourceOf(bindings, control);
  if (source === null) return { kind: "unassigned" };
  const device = devices.find((d) => d.id === source.device);
  if (device === undefined) return { kind: "missing", deviceId: source.device, axis: source.axis };
  const axisName = device.axes.find((a) => a.axis === source.axis)?.name ?? source.axis;
  const shared = devices.filter((d) => d.name === device.name).length > 1;
  return { kind: "bound", device: device.name, axis: axisName, idTail: shared ? idTail(device.id) : null };
}

function describeBinding(binding: RowBinding): string {
  switch (binding.kind) {
    case "unassigned":
      return "Not assigned";
    case "bound":
      return `${binding.device}${binding.idTail === null ? "" : ` (${binding.idTail})`} · ${binding.axis}`;
    case "missing":
      return `Controller not connected (${idTail(binding.deviceId)}) · ${binding.axis}`;
    default: {
      const _exhaustive: never = binding;
      return _exhaustive;
    }
  }
}

// What a row is doing

type RowMode =
  | { readonly kind: "idle" }
  | { readonly kind: "assigning"; readonly phase: "waiting" | "tracking" }
  /** Another control is being assigned, so this row's buttons are off. */
  | { readonly kind: "blocked" };

function modeOf(control: Control, capture: CaptureStatus): RowMode {
  switch (capture.kind) {
    case "idle":
      return { kind: "idle" };
    case "waiting":
    case "tracking":
      return capture.control === control ? { kind: "assigning", phase: capture.kind } : { kind: "blocked" };
    default: {
      const _exhaustive: never = capture;
      return _exhaustive;
    }
  }
}

function promptFor(control: Control, phase: "waiting" | "tracking"): string {
  switch (control) {
    case "steering":
      return "Turn the wheel to the left.";
    case "throttle":
    case "brake":
    case "clutch":
      return phase === "waiting" ? "Press the pedal fully, then release it." : "Now release the pedal.";
    default: {
      const _exhaustive: never = control;
      return _exhaustive;
    }
  }
}

// The panel's top-level state

function describeBackend(backend: BackendView, devices: readonly DeviceView[]): string | null {
  switch (backend.kind) {
    case "starting":
      return "Starting input…";
    case "unavailable":
      return `Controllers cannot be read: ${backend.detail}`;
    case "simulated":
      return "Simulated input is on (RSO_SIMULATED_INPUT). No real controller is being read.";
    case "direct_input":
      return devices.length === 0
        ? "No game controllers found. Plug in your wheel and pedals. RSO looks again every second."
        : null;
    default: {
      const _exhaustive: never = backend;
      return _exhaustive;
    }
  }
}

function describeDevice(device: DeviceView): string {
  switch (device.data.kind) {
    case "live":
      return "Sending data";
    case "no_data":
      return "Waiting for its first report. Move something on it.";
    case "unavailable":
      return `Cannot be read: ${device.data.detail}`;
    default: {
      const _exhaustive: never = device.data;
      return _exhaustive;
    }
  }
}

const muted: CSSProperties = { color: "var(--text-muted)" };
const mono: CSSProperties = { fontFamily: "var(--font-mono)", fontSize: 12 };

function Heading({ children }: { readonly children: ReactNode }) {
  return (
    <h2 style={{ margin: 0, color: "var(--text-secondary)", fontSize: 12, fontWeight: 400, letterSpacing: "0.08em", textTransform: "uppercase" }}>
      {children}
    </h2>
  );
}

function PanelButton(props: {
  readonly testId: string;
  readonly label: string;
  readonly disabled: boolean;
  readonly onClick: () => void;
}) {
  return (
    <button
      type="button"
      data-testid={props.testId}
      disabled={props.disabled}
      onClick={props.onClick}
      style={{
        padding: "4px var(--space-12)",
        background: "var(--bg-raised)",
        color: "var(--text-primary)",
        border: "1px solid var(--border-strong)",
        borderRadius: "var(--radius-12)",
        font: "inherit",
        cursor: props.disabled ? "default" : "pointer",
        opacity: props.disabled ? 0.45 : 1,
      }}
    >
      {props.label}
    </button>
  );
}

function DeviceList({ devices }: { readonly devices: readonly DeviceView[] }) {
  if (devices.length === 0) return null;
  return (
    <ul data-testid="device-list" style={{ margin: 0, padding: 0, listStyle: "none", display: "flex", flexDirection: "column", gap: 4 }}>
      {devices.map((device) => (
        <li key={device.id} data-testid="device" data-state={device.data.kind} style={{ display: "flex", flexDirection: "column" }}>
          <span>
            {device.name} <span style={{ ...muted, ...mono }}>{idTail(device.id)}</span>
          </span>
          <span style={{ ...muted, fontSize: 12 }}>
            {describeDevice(device)}
            {device.axes.length === 0 ? "" : ` · ${device.axes.map((a) => a.name).join(", ")}`}
          </span>
        </li>
      ))}
    </ul>
  );
}

/** A live value bar. A control with no value shows "--" and an empty bar. */
function ValueBar({ control, sample, rangeDeg }: { readonly control: Control; readonly sample: InputSample | null; readonly rangeDeg: number }) {
  const value = sample === null ? null : sample[control];
  const isSteering = control === "steering";
  // A pedal fills from the left. The wheel fills from the middle toward the side it is turned.
  const fraction = value === null ? 0 : isSteering ? Math.abs(value) / 2 : value;
  const left = isSteering && value !== null && value < 0 ? 0.5 - fraction : isSteering ? 0.5 : 0;
  const text = value === null ? "--" : isSteering ? `${Math.round((value * rangeDeg) / 2)}°` : `${Math.round(value * 100)}%`;
  return (
    <div style={{ display: "flex", alignItems: "center", gap: "var(--space-8)" }}>
      <div style={{ position: "relative", flex: 1, height: 10, borderRadius: 5, background: "var(--bg-raised)", overflow: "hidden" }}>
        <div
          data-testid={`row-${control}-bar`}
          style={{
            position: "absolute",
            top: 0,
            bottom: 0,
            left: `${left * 100}%`,
            width: `${fraction * 100}%`,
            background: CONTROL_COLOR[control],
          }}
        />
      </div>
      <span data-testid={`row-${control}-value`} style={{ ...mono, width: 48, textAlign: "right" }}>
        {text}
      </span>
    </div>
  );
}

function ControlRow(props: {
  readonly control: Control;
  readonly state: ControlsState;
  readonly sample: InputSample | null;
  readonly onFailure: (reason: string) => void;
}) {
  const { control, state, sample, onFailure } = props;
  const binding = bindingOf(control, state.bindings, state.devices);
  const mode = modeOf(control, state.capture);
  const run = (request: Promise<void>) => {
    request.catch((error: unknown) => onFailure(String(error)));
  };
  const bound = binding.kind !== "unassigned";

  return (
    <div
      data-testid={`row-${control}`}
      style={{
        display: "grid",
        gridTemplateColumns: "80px minmax(0, 1fr) 190px 150px",
        alignItems: "center",
        columnGap: "var(--space-12)",
        padding: "var(--space-8) 0",
        borderTop: "1px solid var(--border-subtle)",
      }}
    >
      <span style={{ fontWeight: 600 }}>{CONTROL_LABEL[control]}</span>
      <span data-testid={`row-${control}-binding`} style={{ color: bound ? "var(--text-primary)" : "var(--text-muted)", overflowWrap: "anywhere" }}>
        {mode.kind === "assigning" ? (
          <span data-testid={`row-${control}-prompt`} style={{ color: "var(--text-accent)" }}>
            {promptFor(control, mode.phase)}
          </span>
        ) : (
          describeBinding(binding)
        )}
      </span>
      <ValueBar control={control} sample={sample} rangeDeg={state.bindings.steeringRangeDeg} />
      <span style={{ display: "flex", gap: "var(--space-8)", justifyContent: "flex-end" }}>
        {mode.kind === "assigning" ? (
          <PanelButton testId={`row-${control}-cancel`} label="Cancel" disabled={false} onClick={() => run(cancelAxisCapture())} />
        ) : (
          <>
            <PanelButton testId={`row-${control}-assign`} label="Assign" disabled={mode.kind === "blocked"} onClick={() => run(startAxisCapture(control))} />
            <PanelButton testId={`row-${control}-clear`} label="Clear" disabled={mode.kind === "blocked" || !bound} onClick={() => run(clearBinding(control))} />
          </>
        )}
      </span>
    </div>
  );
}

// The steering range field

type RangeField =
  | { readonly kind: "showing" }
  | { readonly kind: "editing"; readonly text: string }
  | { readonly kind: "rejected"; readonly text: string; readonly reason: string };

function SteeringRange({ degrees }: { readonly degrees: number }) {
  const [field, setField] = useState<RangeField>({ kind: "showing" });

  const commit = (text: string) => {
    const trimmed = text.trim();
    if (!/^\d+$/.test(trimmed)) {
      setField({ kind: "rejected", text, reason: "Enter a whole number of degrees." });
      return;
    }
    setSteeringRange(Number(trimmed))
      .then(() => setField({ kind: "showing" }))
      .catch((error: unknown) => setField({ kind: "rejected", text, reason: String(error) }));
  };

  const text = field.kind === "showing" ? String(degrees) : field.text;
  return (
    <div style={{ display: "flex", alignItems: "center", gap: "var(--space-12)", flexWrap: "wrap" }}>
      <label htmlFor="steering-range" style={{ fontWeight: 600 }}>
        Steering range
      </label>
      <input
        id="steering-range"
        data-testid="steering-range"
        inputMode="numeric"
        value={text}
        onChange={(event) => setField({ kind: "editing", text: event.target.value })}
        onBlur={() => {
          if (field.kind === "editing") commit(field.text);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") commit(text);
          if (event.key === "Escape") setField({ kind: "showing" });
        }}
        style={{
          width: 72,
          padding: "4px var(--space-8)",
          background: "var(--bg-raised)",
          color: "var(--text-primary)",
          border: "1px solid var(--border-strong)",
          borderRadius: 8,
          font: "inherit",
          fontFamily: "var(--font-mono)",
        }}
      />
      <span style={muted}>degrees, lock to lock. It is your base's own setting.</span>
      {field.kind === "rejected" ? (
        <span data-testid="steering-range-error" style={{ color: "var(--status-warning)" }}>
          {field.reason}
        </span>
      ) : null}
    </div>
  );
}

// Messages

function describeResult(state: ControlsState): string | null {
  const result = state.lastCapture;
  switch (result.kind) {
    case "none":
      return null;
    case "bound": {
      const replaced = result.replaced.map((c) => CONTROL_LABEL[c]);
      const tail = replaced.length === 0 ? "" : ` ${replaced.join(" and ")} used the same axis and ${replaced.length === 1 ? "was" : "were"} cleared.`;
      return `${CONTROL_LABEL[result.control]} assigned.${tail}`;
    }
    case "timed_out":
      return `${CONTROL_LABEL[result.control]} was not assigned: nothing moved in time. Nothing changed.`;
    default: {
      const _exhaustive: never = result;
      return _exhaustive;
    }
  }
}

function Messages(props: { readonly state: ControlsState; readonly commandError: string | null }) {
  const lines: { readonly testId: string; readonly text: string; readonly warning: boolean }[] = [];
  const backend = describeBackend(props.state.backend, props.state.devices);
  if (backend !== null) lines.push({ testId: "backend-message", text: backend, warning: props.state.backend.kind === "unavailable" });
  const result = describeResult(props.state);
  if (result !== null) lines.push({ testId: "capture-message", text: result, warning: props.state.lastCapture.kind === "timed_out" });
  const { setAside, saveError } = props.state.config;
  if (setAside !== null) {
    lines.push({ testId: "config-set-aside", text: `The saved settings could not be read. They were kept as ${setAside} and RSO started fresh.`, warning: true });
  }
  if (saveError !== null) lines.push({ testId: "config-save-error", text: saveError, warning: true });
  if (props.commandError !== null) lines.push({ testId: "command-error", text: props.commandError, warning: true });
  if (lines.length === 0) return null;
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
      {lines.map((line) => (
        <span key={line.testId} data-testid={line.testId} style={{ color: line.warning ? "var(--status-warning)" : "var(--text-secondary)" }}>
          {line.text}
        </span>
      ))}
    </div>
  );
}

function Ready({ state, live }: { readonly state: ControlsState; readonly live: LiveInput }) {
  const [commandError, setCommandError] = useState<string | null>(null);
  return (
    <>
      <DeviceList devices={state.devices} />
      <div style={{ display: "flex", flexDirection: "column" }}>
        {CONTROLS.map((control) => (
          <ControlRow key={control} control={control} state={state} sample={live.latest} onFailure={setCommandError} />
        ))}
      </div>
      <SteeringRange degrees={state.bindings.steeringRangeDeg} />
      <Messages state={state} commandError={commandError} />
    </>
  );
}

/** Press-to-assign for the pedals and the wheel, with a live bar per control. */
export function ControlsPanel() {
  const view = useControlsView();
  const live = useLiveInput();

  let body: ReactNode;
  switch (view.kind) {
    case "connecting":
      body = <span style={muted}>Connecting to the core{"…"}</span>;
      break;
    case "failed":
      body = <span style={{ color: "var(--status-warning)" }}>Controls are not reachable: {view.reason}</span>;
      break;
    case "ready":
      body = <Ready state={view.state} live={live} />;
      break;
    default: {
      const _exhaustive: never = view;
      body = _exhaustive;
    }
  }

  return (
    <section
      data-testid="controls-panel"
      style={{
        width: "min(760px, calc(100% - 2 * var(--space-16)))",
        boxSizing: "border-box",
        display: "flex",
        flexDirection: "column",
        gap: "var(--space-12)",
        padding: "var(--space-16)",
        background: "var(--bg-surface)",
        border: "1px solid var(--border-subtle)",
        borderRadius: "var(--radius-12)",
        marginTop: "var(--space-24)",
      }}
    >
      <Heading>Controls</Heading>
      {body}
    </section>
  );
}
