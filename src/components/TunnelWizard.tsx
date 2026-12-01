import { useEffect, useState } from "react";
import type { TunnelMode } from "../lib/ipc";
import { useAppStore } from "../stores/appStore";

type ModeChoice = "tailscale_funnel" | "cloudflare_named" | "cloudflare_quick";

export function TunnelWizard() {
  const activeOverlay = useAppStore((s) => s.activeOverlay);
  const config = useAppStore((s) => s.config);
  const tunnelStatus = useAppStore((s) => s.tunnelStatus);
  const tunnelAvailability = useAppStore((s) => s.tunnelAvailability);
  const ownerPassword = useAppStore((s) => s.ownerPassword);
  const setActiveOverlay = useAppStore((s) => s.setActiveOverlay);
  const startTunnel = useAppStore((s) => s.startTunnel);
  const stopTunnel = useAppStore((s) => s.stopTunnel);
  const openGeminiConnectors = useAppStore((s) => s.openGeminiConnectors);

  const resolvedMode =
    tunnelStatus.mode.type !== "disabled" ? tunnelStatus.mode : config.tunnel_mode;
  const initialMode: ModeChoice =
    resolvedMode.type === "disabled" ? "tailscale_funnel" : resolvedMode.type;

  const [selectedMode, setSelectedMode] = useState<ModeChoice>(initialMode);
  const [cfToken, setCfToken] = useState(
    resolvedMode.type === "cloudflare_named" ? resolvedMode.token : "",
  );
  const [cfHostname, setCfHostname] = useState(
    resolvedMode.type === "cloudflare_named" ? resolvedMode.hostname : "",
  );
  const [revealPw, setRevealPw] = useState(false);
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    const mode = tunnelStatus.mode.type !== "disabled" ? tunnelStatus.mode : config.tunnel_mode;
    if (mode.type !== "disabled") {
      setSelectedMode(mode.type);
    }
    if (mode.type === "cloudflare_named") {
      setCfToken(mode.token);
      setCfHostname(mode.hostname);
    }
  }, [activeOverlay, config.tunnel_mode, tunnelStatus.mode]);

  if (activeOverlay !== "tunnel") return null;

  const endpointUrl = tunnelStatus.public_url
    ? `${tunnelStatus.public_url.replace(/\/+$/, "")}/mcp`
    : "Start a tunnel above to generate https://.../mcp";

  const copyValue = async (key: string, value: string) => {
    await navigator.clipboard.writeText(value);
    setCopiedKey(key);
    setTimeout(() => setCopiedKey((cur) => (cur === key ? null : cur)), 1400);
  };

  const handleStart = async () => {
    if (busy) return;
    setBusy(true);
    let mode: TunnelMode = { type: "tailscale_funnel" };
    if (selectedMode === "cloudflare_quick") {
      mode = { type: "cloudflare_quick" };
    } else if (selectedMode === "cloudflare_named") {
      mode = { type: "cloudflare_named", token: cfToken.trim(), hostname: cfHostname.trim() };
    }
    await startTunnel(mode);
    setBusy(false);
  };

  const handleStop = async () => {
    if (busy) return;
    setBusy(true);
    await stopTunnel();
    setBusy(false);
  };

  const options: {
    id: ModeChoice;
    title: string;
    desc: string;
    detected: boolean;
  }[] = [
    {
      id: "tailscale_funnel",
      title: `Tailscale Funnel (${tunnelAvailability.tailscale ? "detected" : "missing"})`,
      desc: "Stable https://<machine>.ts.net hostname across restarts.",
      detected: tunnelAvailability.tailscale,
    },
    {
      id: "cloudflare_named",
      title: `Cloudflare Named Tunnel (${tunnelAvailability.cloudflared ? "detected" : "missing"})`,
      desc: "Tunnel token + fixed custom domain via cloudflared.",
      detected: tunnelAvailability.cloudflared,
    },
    {
      id: "cloudflare_quick",
      title: "Cloudflare Quick Tunnel",
      desc: "Zero-config *.trycloudflare.com URL (rotates on restart).",
      detected: tunnelAvailability.cloudflared,
    },
  ];

  return (
    <div
      className="fixed inset-0 z-40 bg-[#050506bf] flex items-center justify-center p-4"
      onClick={() => setActiveOverlay("none")}
    >
      <section
        role="dialog"
        aria-modal="true"
        aria-label="Tunnel and Gemini Connector Wizard"
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[580px] rounded-[12px] bg-[var(--bg-chrome)] border border-[var(--line-interactive)] p-6 space-y-4"
      >
        <header className="pb-3 border-b border-[var(--line-subtle)] flex items-center justify-between">
          <h2 className="text-[15px] font-semibold text-[var(--ink-primary)]">
            Tunnel & Gemini Connector Wizard
          </h2>
          <button
            type="button"
            onClick={() => setActiveOverlay("none")}
            className="relay-transition px-2.5 py-1 rounded-[6px] bg-[var(--bg-surface)] border border-[#27272D] font-mono-tabular text-[11.5px] text-[var(--ink-secondary)]"
          >
            Esc
          </button>
        </header>

        <div className="space-y-2">
          <p className="text-[12.5px] font-medium text-[var(--ink-secondary)]">
            1. Select tunnel mode
          </p>
          <div className="rounded-[8px] bg-[var(--bg-ground)] border border-[var(--line-subtle)] divide-y divide-[var(--line-subtle)]">
            {options.map((opt) => {
              const selected = selectedMode === opt.id;
              const isRunningThis = tunnelStatus.active && tunnelStatus.mode.type === opt.id;
              return (
                <div
                  key={opt.id}
                  onClick={() => setSelectedMode(opt.id)}
                  className={`px-3.5 py-2.5 flex items-center justify-between gap-3 cursor-pointer relay-transition ${
                    selected ? "bg-[var(--bg-surface)]" : "hover:bg-[var(--bg-surface)]/50"
                  }`}
                >
                  <div className="space-y-0.5 min-w-0">
                    <div
                      className={`text-[12.5px] font-medium ${
                        isRunningThis ? "text-[var(--accent-signal)]" : "text-[var(--ink-primary)]"
                      }`}
                    >
                      {isRunningThis ? "●" : selected ? "◉" : "○"} {opt.title}
                    </div>
                    <div className="text-[11.5px] text-[var(--ink-muted)]">{opt.desc}</div>
                  </div>
                  {selected && (
                    <button
                      type="button"
                      disabled={busy || (!tunnelStatus.active && !opt.detected)}
                      onClick={(e) => {
                        e.stopPropagation();
                        void (tunnelStatus.active ? handleStop() : handleStart());
                      }}
                      className={`relay-transition h-7 px-3 rounded-[6px] text-[12px] font-semibold shrink-0 ${
                        tunnelStatus.active
                          ? "bg-[var(--danger-bg)] border border-[var(--danger-border)] text-[var(--danger-ink)]"
                          : "bg-[var(--cta-bg)] text-[var(--cta-ink)] disabled:opacity-40"
                      }`}
                    >
                      {tunnelStatus.active ? "Stop Tunnel" : busy ? "Starting..." : "Start Tunnel"}
                    </button>
                  )}
                </div>
              );
            })}
          </div>

          {selectedMode === "cloudflare_named" && (
            <div className="grid grid-cols-2 gap-2 pt-1">
              <input
                type="password"
                value={cfToken}
                onChange={(e) => setCfToken(e.target.value)}
                placeholder="Cloudflare tunnel token"
                className="h-8 px-2.5 rounded-[6px] bg-[var(--bg-ground)] border border-[var(--line-interactive)] font-mono-tabular text-[11.5px] text-[var(--ink-primary)]"
              />
              <input
                type="text"
                value={cfHostname}
                onChange={(e) => setCfHostname(e.target.value)}
                placeholder="mcp.example.com"
                className="h-8 px-2.5 rounded-[6px] bg-[var(--bg-ground)] border border-[var(--line-interactive)] font-mono-tabular text-[11.5px] text-[var(--ink-primary)]"
              />
            </div>
          )}

          {tunnelStatus.last_error && (
            <p className="font-mono-tabular text-[11.5px] text-[var(--danger-muted)]">
              {tunnelStatus.last_error}
            </p>
          )}
        </div>

        <div className="space-y-2">
          <p className="text-[12.5px] font-medium text-[var(--ink-secondary)]">
            2. Copy endpoint and Owner Password
          </p>
          <div className="rounded-[8px] bg-[var(--bg-ground)] border border-[var(--line-subtle)] p-3.5 space-y-2.5">
            <div className="flex items-center justify-between gap-2">
              <span
                className={`font-mono-tabular text-[12px] truncate ${
                  tunnelStatus.public_url ? "text-[var(--accent-signal)]" : "text-[var(--ink-muted)]"
                }`}
              >
                {endpointUrl}
              </span>
              <button
                type="button"
                disabled={!tunnelStatus.public_url}
                onClick={() => void copyValue("url", endpointUrl)}
                className="relay-transition px-2.5 py-1 rounded-[6px] bg-[var(--bg-surface)] border border-[var(--line-interactive)] text-[11.5px] text-[var(--ink-primary)] disabled:opacity-40 shrink-0"
              >
                {copiedKey === "url" ? "Copied" : "Copy URL"}
              </button>
            </div>

            <div className="flex items-center justify-between gap-2">
              <span className="font-mono-tabular text-[12px] text-[var(--ink-primary)] truncate">
                Owner Password:{" "}
                {revealPw ? ownerPassword : "•".repeat(Math.min(ownerPassword.length || 20, 24))}
              </span>
              <div className="flex items-center gap-1.5 shrink-0">
                <button
                  type="button"
                  onClick={() => setRevealPw((v) => !v)}
                  className="relay-transition px-2.5 py-1 rounded-[6px] bg-[var(--bg-surface)] border border-[var(--line-interactive)] text-[11.5px] text-[var(--ink-secondary)]"
                >
                  {revealPw ? "Hide" : "Reveal"}
                </button>
                <button
                  type="button"
                  onClick={() => void copyValue("pw", ownerPassword)}
                  className="relay-transition px-2.5 py-1 rounded-[6px] bg-[var(--bg-surface)] border border-[var(--line-interactive)] text-[11.5px] text-[var(--ink-primary)]"
                >
                  {copiedKey === "pw" ? "Copied" : "Copy"}
                </button>
              </div>
            </div>
          </div>
        </div>

        <div className="space-y-2 pt-0.5">
          <div className="flex items-center justify-between gap-3">
            <div className="space-y-0.5">
              <p className="text-[12.5px] font-medium text-[var(--ink-secondary)]">
                3. Register in Gemini Web Custom Connectors
              </p>
              <p className="text-[11.5px] text-[var(--ink-muted)]">
                Paste the HTTPS endpoint and approve OAuth with your Owner Password.
              </p>
            </div>
            <button
              type="button"
              onClick={() => void openGeminiConnectors()}
              className="relay-transition relay-cta h-8 px-3.5 rounded-[6px] bg-[var(--cta-bg)] text-[var(--cta-ink)] text-[12px] font-semibold shrink-0"
            >
              Open Gemini Connectors
            </button>
          </div>
        </div>
      </section>
    </div>
  );
}
