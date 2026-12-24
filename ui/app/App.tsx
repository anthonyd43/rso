import { useEffect, useState } from "react";
import { ControlsPanel } from "./ControlsPanel";
import { type AppInfo, fetchAppInfo, fetchStageStatus, setStageVisible, type StageStatus } from "./core";

type CoreLink =
  | { readonly kind: "connecting" }
  | { readonly kind: "connected"; readonly info: AppInfo }
  | { readonly kind: "failed"; readonly reason: string };

function describe(link: CoreLink): string {
  switch (link.kind) {
    case "connecting":
      return "Connecting to the core…";
    case "connected":
      return `Core connected: ${link.info.name} ${link.info.version}`;
    case "failed":
      return `Core not reachable: ${link.reason}`;
    default: {
      const _exhaustive: never = link;
      return _exhaustive;
    }
  }
}

type StageProbeState =
  | { readonly kind: "checking" }
  | { readonly kind: "ready"; readonly status: StageStatus }
  | { readonly kind: "switching"; readonly status: StageStatus }
  | { readonly kind: "failed"; readonly reason: string };

function describeStage(probe: StageProbeState): string {
  switch (probe.kind) {
    case "checking":
      return "Checking the stage…";
    case "switching":
      return "Switching the stage…";
    case "failed":
      return `Stage error: ${probe.reason}`;
    case "ready":
      switch (probe.status.kind) {
        case "hidden":
          return "Stage off";
        case "locked": {
          const { name, width, height } = probe.status.monitor;
          return `Stage on, locked: ${name}, ${width}×${height}`;
        }
        default: {
          const _exhaustive: never = probe.status;
          return _exhaustive;
        }
      }
    default: {
      const _exhaustive: never = probe;
      return _exhaustive;
    }
  }
}

function StageProbe() {
  const [probe, setProbe] = useState<StageProbeState>({ kind: "checking" });

  const run = (request: () => Promise<StageStatus>) => {
    request()
      .then((status) => setProbe({ kind: "ready", status }))
      .catch((error: unknown) => setProbe({ kind: "failed", reason: String(error) }));
  };

  useEffect(() => {
    let cancelled = false;
    fetchStageStatus()
      .then((status) => {
        if (!cancelled) setProbe({ kind: "ready", status });
      })
      .catch((error: unknown) => {
        if (!cancelled) setProbe({ kind: "failed", reason: String(error) });
      });
    return () => {
      cancelled = true;
    };
  }, []);

  const toggle = () => {
    switch (probe.kind) {
      case "ready":
        setProbe({ kind: "switching", status: probe.status });
        run(() => setStageVisible(probe.status.kind === "hidden"));
        return;
      case "failed":
        setProbe({ kind: "checking" });
        run(fetchStageStatus);
        return;
      case "checking":
      case "switching":
        return;
      default: {
        const _exhaustive: never = probe;
        return _exhaustive;
      }
    }
  };

  const busy = probe.kind === "checking" || probe.kind === "switching";
  const label =
    probe.kind === "failed" ? "Check again" : probe.kind === "ready" && probe.status.kind === "locked" ? "Turn stage off" : "Turn stage on";

  return (
    <section style={{ display: "flex", flexDirection: "column", alignItems: "center", gap: "var(--space-8)", marginTop: "var(--space-16)" }}>
      <span style={{ color: "var(--text-secondary)", fontSize: 12, letterSpacing: "0.08em", textTransform: "uppercase" }}>Stage probe</span>
      <button
        type="button"
        data-testid="stage-toggle"
        disabled={busy}
        onClick={toggle}
        style={{
          padding: "var(--space-8) var(--space-16)",
          background: "var(--bg-raised)",
          color: "var(--text-primary)",
          border: "1px solid var(--border-strong)",
          borderRadius: "var(--radius-12)",
          font: "inherit",
          cursor: busy ? "default" : "pointer",
          opacity: busy ? 0.6 : 1,
        }}
      >
        {label}
      </button>
      <span data-testid="stage-status" style={{ color: "var(--text-muted)", fontFamily: "var(--font-mono)", fontSize: 12 }}>
        {describeStage(probe)}
      </span>
    </section>
  );
}

export function App() {
  const [link, setLink] = useState<CoreLink>({ kind: "connecting" });

  useEffect(() => {
    let cancelled = false;
    fetchAppInfo()
      .then((info) => {
        if (!cancelled) setLink({ kind: "connected", info });
      })
      .catch((error: unknown) => {
        if (!cancelled) setLink({ kind: "failed", reason: String(error) });
      });
    return () => {
      cancelled = true;
    };
  }, []);

  return (
    <main
      style={{
        // Grows with its content, so the window scrolls when the controls panel does not fit.
        minHeight: "100%",
        boxSizing: "border-box",
        padding: "var(--space-24) 0",
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        gap: "var(--space-12)",
      }}
    >
      <span
        style={{
          fontFamily: "var(--font-condensed)",
          fontStyle: "italic",
          fontWeight: 700,
          fontSize: 56,
          lineHeight: "56px",
          letterSpacing: "0.04em",
          color: "var(--text-accent)",
        }}
      >
        RSO
      </span>
      <span style={{ color: "var(--text-secondary)" }}>Racing Sim Overlays</span>
      <span data-testid="core-link" style={{ color: "var(--text-muted)", fontFamily: "var(--font-mono)", fontSize: 12 }}>
        {describe(link)}
      </span>
      <StageProbe />
      <ControlsPanel />
    </main>
  );
}
