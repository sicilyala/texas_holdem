import { StrictMode, useEffect, useState } from "react";
import { createRoot } from "react-dom/client";

interface HealthResponse {
  protocol_version: number;
}

function App() {
  const [protocolVersion, setProtocolVersion] = useState<number | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    let active = true;
    fetch("/api/health")
      .then((res) => {
        if (!res.ok) {
          throw new Error(`HTTP ${res.status}`);
        }
        return res.json() as Promise<HealthResponse>;
      })
      .then((data) => {
        if (active) {
          setProtocolVersion(data.protocol_version);
        }
      })
      .catch((err: unknown) => {
        if (active) {
          setError(err instanceof Error ? err.message : String(err));
        }
      });

    return () => {
      active = false;
    };
  }, []);

  return (
    <main style={{ fontFamily: "system-ui, sans-serif", padding: "2rem" }}>
      <h1>Texas Hold&apos;em</h1>
      {error ? (
        <p>Failed to reach backend: {error}</p>
      ) : protocolVersion === null ? (
        <p>Checking Rust server...</p>
      ) : (
        <p>Rust protocol version: {protocolVersion}</p>
      )}
    </main>
  );
}

const rootElement = document.getElementById("root");
if (!rootElement) {
  throw new Error("Root element #root not found");
}

createRoot(rootElement).render(
  <StrictMode>
    <App />
  </StrictMode>,
);
