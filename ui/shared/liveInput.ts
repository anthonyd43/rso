import { useEffect, useState } from "react";
import type { TraceSample } from "../overlays/input-telemetry/InputTelemetry";
import {
  type ControlsState,
  fetchControlsState,
  type InputSample,
  listenControls,
  listenInputs,
} from "./controls";
import { TraceBuffer } from "./trace";

export type LiveInput = {
  /** The newest sample, or `null` before the first one arrives. */
  readonly latest: InputSample | null;
  /** The last few seconds of pedal values. */
  readonly trace: readonly TraceSample[];
};

/**
 * The live stream of samples. Events can come faster than frames, so they only fill the buffer
 * and the view updates at most once per animation frame.
 */
export function useLiveInput(): LiveInput {
  const [live, setLive] = useState<LiveInput>({ latest: null, trace: [] });

  useEffect(() => {
    const buffer = new TraceBuffer();
    let latest: InputSample | null = null;
    let frame: number | null = null;
    let stopped = false;
    let unlisten: (() => void) | null = null;

    const draw = () => {
      frame = null;
      setLive({ latest, trace: buffer.resample() });
    };

    listenInputs((batch) => {
      for (const sample of batch) {
        buffer.push(sample);
        latest = sample;
      }
      if (frame === null && !stopped) frame = requestAnimationFrame(draw);
    })
      .then((stop) => {
        if (stopped) stop();
        else unlisten = stop;
      })
      .catch(() => {
        // Without the stream the view keeps showing "no value", which is the truth.
      });

    return () => {
      stopped = true;
      if (frame !== null) cancelAnimationFrame(frame);
      unlisten?.();
    };
  }, []);

  return live;
}

export type ControlsView =
  | { readonly kind: "connecting" }
  | { readonly kind: "ready"; readonly state: ControlsState }
  | { readonly kind: "failed"; readonly reason: string };

/** The core's controls state: asked for once, then kept current by events. */
export function useControlsView(): ControlsView {
  const [view, setView] = useState<ControlsView>({ kind: "connecting" });

  useEffect(() => {
    let stopped = false;
    let unlisten: (() => void) | null = null;

    // The asked-for copy and the events can arrive in either order. The higher revision wins.
    const accept = (state: ControlsState) => {
      if (stopped) return;
      setView((current) =>
        current.kind === "ready" && current.state.revision >= state.revision ? current : { kind: "ready", state },
      );
    };

    listenControls(accept)
      .then((stop) => {
        if (stopped) stop();
        else unlisten = stop;
        return fetchControlsState();
      })
      .then(accept)
      .catch((error: unknown) => {
        if (stopped) return;
        setView((current) => (current.kind === "connecting" ? { kind: "failed", reason: String(error) } : current));
      });

    return () => {
      stopped = true;
      unlisten?.();
    };
  }, []);

  return view;
}
