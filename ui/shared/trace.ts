import type { TraceSample } from "../overlays/input-telemetry/InputTelemetry";
import type { InputSample } from "./controls";

/** How much history the trace shows. */
export const TRACE_WINDOW_MICROS = 5_000_000;
/** How many evenly spaced points the trace is drawn with. */
export const TRACE_POINTS = 150;

type Point = {
  readonly atMicros: number;
  readonly throttle: number | null;
  readonly brake: number | null;
};

/**
 * The last few seconds of pedal values. View state only: it lives as long as the window and is
 * never saved. Samples arrive oldest first.
 */
export class TraceBuffer {
  private points: Point[] = [];

  push(sample: InputSample): void {
    this.points.push({ atMicros: sample.atMicros, throttle: sample.throttle, brake: sample.brake });
    const oldestKept = sample.atMicros - TRACE_WINDOW_MICROS;
    let drop = 0;
    while (drop < this.points.length - 1 && (this.points[drop]?.atMicros ?? 0) < oldestKept) {
      drop += 1;
    }
    if (drop > 0) this.points = this.points.slice(drop);
  }

  /**
   * `TRACE_POINTS` points evenly spaced over the window that ends at the newest sample. Each
   * point holds the latest value at or before its time. Before the first sample there is no value.
   */
  resample(): readonly TraceSample[] {
    const newest = this.points[this.points.length - 1];
    if (newest === undefined) return [];
    const start = newest.atMicros - TRACE_WINDOW_MICROS;
    const step = TRACE_WINDOW_MICROS / (TRACE_POINTS - 1);
    const out: TraceSample[] = [];
    let at = 0;
    for (let i = 0; i < TRACE_POINTS; i += 1) {
      const time = start + i * step;
      while (at + 1 < this.points.length && (this.points[at + 1]?.atMicros ?? Infinity) <= time) {
        at += 1;
      }
      const point = this.points[at];
      const known = point !== undefined && point.atMicros <= time;
      out.push({ throttle: known ? point.throttle : null, brake: known ? point.brake : null });
    }
    return out;
  }
}
