import { useEffect, useState } from "react";
import { type AppInfo, fetchAppInfo } from "./core";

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
        height: "100%",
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
    </main>
  );
}
