import { invoke } from "@tauri-apps/api/core";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";

// These mirror what the Rust core sends. Everything arrives as `unknown` and is narrowed by the
// guards below before any other code sees it.

export type Control = "throttle" | "brake" | "clutch" | "steering";
export const CONTROLS: readonly Control[] = ["throttle", "brake", "clutch", "steering"];

/** What the core assumes until the user enters their base's setting. */
export const DEFAULT_STEERING_RANGE_DEG = 900;

export type Axis = "x" | "y" | "z" | "rx" | "ry" | "rz" | "slider0" | "slider1";

export type AxisRef = { readonly device: string; readonly axis: Axis };
export type PedalBinding = { readonly source: AxisRef; readonly released: number; readonly pressed: number };
export type SteeringBinding = { readonly source: AxisRef; readonly fullLeft: number; readonly fullRight: number };

export type ControlBindings = {
  readonly throttle: PedalBinding | null;
  readonly brake: PedalBinding | null;
  readonly clutch: PedalBinding | null;
  readonly steering: SteeringBinding | null;
  /** Lock to lock, in degrees. Entered by the user. */
  readonly steeringRangeDeg: number;
};

export type AxisInfo = { readonly axis: Axis; readonly name: string; readonly min: number; readonly max: number };

export type DeviceData =
  | { readonly kind: "live" }
  /** The device has not sent its first report yet. */
  | { readonly kind: "no_data" }
  | { readonly kind: "unavailable"; readonly detail: string };

export type DeviceView = {
  readonly id: string;
  readonly name: string;
  readonly axes: readonly AxisInfo[];
  readonly data: DeviceData;
};

export type BackendView =
  | { readonly kind: "starting" }
  | { readonly kind: "direct_input" }
  | { readonly kind: "simulated" }
  | { readonly kind: "unavailable"; readonly detail: string };

export type CaptureStatus =
  | { readonly kind: "idle" }
  | { readonly kind: "waiting"; readonly control: Control }
  | { readonly kind: "tracking"; readonly control: Control };

export type CaptureResult =
  | { readonly kind: "none" }
  | { readonly kind: "bound"; readonly control: Control; readonly replaced: readonly Control[] }
  | { readonly kind: "timed_out"; readonly control: Control };

export type ConfigHealth = { readonly setAside: string | null; readonly saveError: string | null };

export type ControlsState = {
  readonly revision: number;
  readonly backend: BackendView;
  readonly devices: readonly DeviceView[];
  readonly bindings: ControlBindings;
  readonly capture: CaptureStatus;
  readonly lastCapture: CaptureResult;
  readonly config: ConfigHealth;
};

/** One moment of every control. `null` means no value: unbound, device gone, or no data yet. */
export type InputSample = {
  readonly atMicros: number;
  /** 0..1 */
  readonly throttle: number | null;
  /** 0..1 */
  readonly brake: number | null;
  /** 0..1 */
  readonly clutch: number | null;
  /** -1 (full left) .. 1 (full right) */
  readonly steering: number | null;
};

// Guards

type Json = Record<string, unknown>;

function isRecord(value: unknown): value is Json {
  return typeof value === "object" && value !== null;
}

function isString(value: unknown): value is string {
  return typeof value === "string";
}

function isNumber(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}

function isNullable<T>(guard: (value: unknown) => value is T): (value: unknown) => value is T | null {
  return (value: unknown): value is T | null => value === null || guard(value);
}

function isArrayOf<T>(value: unknown, guard: (item: unknown) => item is T): value is readonly T[] {
  return Array.isArray(value) && value.every(guard);
}

function isControl(value: unknown): value is Control {
  return value === "throttle" || value === "brake" || value === "clutch" || value === "steering";
}

function isAxis(value: unknown): value is Axis {
  return (
    value === "x" ||
    value === "y" ||
    value === "z" ||
    value === "rx" ||
    value === "ry" ||
    value === "rz" ||
    value === "slider0" ||
    value === "slider1"
  );
}

function isAxisRef(value: unknown): value is AxisRef {
  return isRecord(value) && isString(value.device) && isAxis(value.axis);
}

function isPedalBinding(value: unknown): value is PedalBinding {
  return isRecord(value) && isAxisRef(value.source) && isNumber(value.released) && isNumber(value.pressed);
}

function isSteeringBinding(value: unknown): value is SteeringBinding {
  return isRecord(value) && isAxisRef(value.source) && isNumber(value.fullLeft) && isNumber(value.fullRight);
}

const isNullablePedal = isNullable(isPedalBinding);
const isNullableSteering = isNullable(isSteeringBinding);

function isControlBindings(value: unknown): value is ControlBindings {
  return (
    isRecord(value) &&
    isNullablePedal(value.throttle) &&
    isNullablePedal(value.brake) &&
    isNullablePedal(value.clutch) &&
    isNullableSteering(value.steering) &&
    isNumber(value.steeringRangeDeg)
  );
}

function isAxisInfo(value: unknown): value is AxisInfo {
  return isRecord(value) && isAxis(value.axis) && isString(value.name) && isNumber(value.min) && isNumber(value.max);
}

function isDeviceData(value: unknown): value is DeviceData {
  if (!isRecord(value)) return false;
  switch (value.kind) {
    case "live":
    case "no_data":
      return true;
    case "unavailable":
      return isString(value.detail);
    default:
      return false;
  }
}

function isDeviceView(value: unknown): value is DeviceView {
  return (
    isRecord(value) &&
    isString(value.id) &&
    isString(value.name) &&
    isArrayOf(value.axes, isAxisInfo) &&
    isDeviceData(value.data)
  );
}

function isBackendView(value: unknown): value is BackendView {
  if (!isRecord(value)) return false;
  switch (value.kind) {
    case "starting":
    case "direct_input":
    case "simulated":
      return true;
    case "unavailable":
      return isString(value.detail);
    default:
      return false;
  }
}

function isCaptureStatus(value: unknown): value is CaptureStatus {
  if (!isRecord(value)) return false;
  switch (value.kind) {
    case "idle":
      return true;
    case "waiting":
    case "tracking":
      return isControl(value.control);
    default:
      return false;
  }
}

function isCaptureResult(value: unknown): value is CaptureResult {
  if (!isRecord(value)) return false;
  switch (value.kind) {
    case "none":
      return true;
    case "bound":
      return isControl(value.control) && isArrayOf(value.replaced, isControl);
    case "timed_out":
      return isControl(value.control);
    default:
      return false;
  }
}

function isConfigHealth(value: unknown): value is ConfigHealth {
  return isRecord(value) && isNullable(isString)(value.setAside) && isNullable(isString)(value.saveError);
}

export function isControlsState(value: unknown): value is ControlsState {
  return (
    isRecord(value) &&
    isNumber(value.revision) &&
    isBackendView(value.backend) &&
    isArrayOf(value.devices, isDeviceView) &&
    isControlBindings(value.bindings) &&
    isCaptureStatus(value.capture) &&
    isCaptureResult(value.lastCapture) &&
    isConfigHealth(value.config)
  );
}

const isNullableNumber = isNullable(isNumber);

function isInputSample(value: unknown): value is InputSample {
  return (
    isRecord(value) &&
    isNumber(value.atMicros) &&
    isNullableNumber(value.throttle) &&
    isNullableNumber(value.brake) &&
    isNullableNumber(value.clutch) &&
    isNullableNumber(value.steering)
  );
}

// Commands and events

export async function fetchControlsState(): Promise<ControlsState> {
  const reply: unknown = await invoke("controls_state");
  if (!isControlsState(reply)) {
    throw new Error("controls_state returned an unexpected shape");
  }
  return reply;
}

/** Starts press-to-assign for one control. The core picks whichever axis moves. */
export async function startAxisCapture(control: Control): Promise<void> {
  await invoke("start_axis_capture", { control });
}

export async function cancelAxisCapture(): Promise<void> {
  await invoke("cancel_axis_capture");
}

export async function clearBinding(control: Control): Promise<void> {
  await invoke("clear_binding", { control });
}

/** Rejects with the core's message when the value is outside the allowed range. */
export async function setSteeringRange(degrees: number): Promise<void> {
  await invoke("set_steering_range", { degrees });
}

/** Calls `onState` for every `controls` event. Events with an unexpected shape are dropped. */
export function listenControls(onState: (state: ControlsState) => void): Promise<UnlistenFn> {
  return listen<unknown>("controls", (event) => {
    if (isControlsState(event.payload)) onState(event.payload);
  });
}

/** Calls `onBatch` for every `inputs` event, with the samples oldest first. */
export function listenInputs(onBatch: (samples: readonly InputSample[]) => void): Promise<UnlistenFn> {
  return listen<unknown>("inputs", (event) => {
    if (isArrayOf(event.payload, isInputSample)) onBatch(event.payload);
  });
}
