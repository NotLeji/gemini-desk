import { useEffect, useState } from "react";
import { useAppStore } from "../stores/appStore";

function PillSwitch({
  checked,
  amber,
  label,
  onToggle,
}: {
  checked: boolean;
  amber?: boolean;
  label: string;
  onToggle: () => void;
}) {
  const trackStyle = !checked
    ? "bg-[#27272D] border-transparent justify-start"
    : amber
      ? "bg-[#3F3F46] border-[#D97706] justify-end"
      : "bg-[var(--accent-signal)] border-transparent justify-end";

  const knobStyle = !checked
    ? "bg-[var(--ink-muted)]"
    : amber
      ? "bg-[var(--amber-warn)]"
      : "bg-[var(--bg-ground)]";

  return (
    <button
      type="button"
      role="switch"
      aria-checked={checked}
      aria-label={label}
      onClick={onToggle}
      className={`relay-transition w-8 h-[18px] p-[2px] rounded-full border flex items-center shrink-0 ${trackStyle}`}
    >
      <span className={`w-3.5 h-3.5 rounded-full relay-transition ${knobStyle}`} />
    </button>
  );
}

export function McpDrawer() {
  const activeOverlay = useAppStore((s) => s.activeOverlay);
  const mcpServers = useAppStore((s) => s.mcpServers);
  const mcpRawConfig = useAppStore((s) => s.mcpRawConfig);
  const setActiveOverlay = useAppStore((s) => s.setActiveOverlay);
  const connectMcpServer = useAppStore((s) => s.connectMcpServer);
  const toggleMcpServer = useAppStore((s) => s.toggleMcpServer);
  const saveMcpConfig = useAppStore((s) => s.saveMcpConfig);

  const [draftJson, setDraftJson] = useState(mcpRawConfig);
  const [expandedServer, setExpandedServer] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  useEffect(() => {
    setDraftJson(mcpRawConfig);
  }, [mcpRawConfig, activeOverlay]);

  if (activeOverlay !== "mcp") return null;

  let jsonValid = true;
  try {
    JSON.parse(draftJson);
  } catch {
    jsonValid = false;
  }

  const handleSave = async () => {
    if (!jsonValid || busy) return;
    setBusy(true);
    await saveMcpConfig(draftJson);
    setBusy(false);
  };

  return (
    <div
      className="fixed inset-0 z-40 bg-[#050506bf] flex justify-end"
      onClick={() => setActiveOverlay("none")}
    >
      <section
        role="dialog"
        aria-modal="true"
        aria-label="MCP Servers"
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[560px] h-full bg-[var(--bg-chrome)] border-l border-[var(--line-subtle)] flex flex-col"
      >
        <header className="px-5 py-3.5 border-b border-[var(--line-subtle)] flex items-center justify-between gap-3">
          <div className="min-w-0">
            <h2 className="text-[14px] font-semibold text-[var(--ink-primary)] truncate">
              MCP Servers · ~/.config/gemini-desk/mcp.json
            </h2>
          </div>
          <button
            type="button"
            onClick={() => setActiveOverlay("none")}
            className="relay-transition px-2.5 py-1 rounded-[6px] bg-[var(--bg-surface)] border border-[#27272D] font-mono-tabular text-[11.5px] text-[var(--ink-secondary)] hover:text-[var(--ink-primary)]"
          >
            Esc
          </button>
        </header>

        <div className="flex-1 overflow-y-auto p-5 space-y-4">
          <div className="rounded-[8px] bg-[var(--bg-ground)] border border-[var(--line-subtle)] divide-y divide-[var(--line-subtle)]">
            {mcpServers.length === 0 ? (
              <p className="p-4 text-[12px] text-[var(--ink-muted)]">
                No external MCP servers configured in mcp.json.
              </p>
            ) : (
              mcpServers.map((srv) => {
                const isConnected = srv.status === "connected";
                const isIdle = srv.enabled && srv.status === "idle";
                const hasErr = Boolean(srv.last_error || srv.stderr_tail.length > 0);
                const statusLabel = isConnected
                  ? "connected"
                  : !srv.enabled
                    ? hasErr
                      ? "crashed (disabled)"
                      : "disabled"
                    : isIdle
                      ? "enabled (idle)"
                      : srv.status;
                const glyph = isConnected ? "●" : !srv.enabled || hasErr ? "✕" : "○";
                const titleColor = isConnected
                  ? "text-[var(--accent-signal)]"
                  : !srv.enabled
                    ? "text-[var(--danger-muted)]"
                    : "text-[var(--ink-primary)]";
                const expanded = expandedServer === srv.name;

                return (
                  <div key={srv.name} className="p-3.5 space-y-2">
                    <div className="flex items-center justify-between gap-3">
                      <button
                        type="button"
                        onClick={() =>
                          setExpandedServer(expanded ? null : srv.name)
                        }
                        className={`text-left text-[12.5px] font-medium ${titleColor} truncate`}
                      >
                        {glyph} {srv.name} ({srv.transport}) · {statusLabel}
                      </button>

                      <div className="flex items-center gap-2 shrink-0">
                        <PillSwitch
                          checked={srv.enabled}
                          amber={isIdle}
                          label={`Toggle ${srv.name}`}
                          onToggle={() => void toggleMcpServer(srv.name, !srv.enabled)}
                        />
                        {srv.enabled && (
                          <button
                            type="button"
                            onClick={() => void connectMcpServer(srv.name)}
                            className="relay-transition px-2.5 py-1 rounded-[6px] bg-[var(--bg-surface-active)] border border-[var(--line-interactive)] text-[11.5px] text-[var(--ink-primary)] hover:border-[var(--ink-muted)]"
                          >
                            {isConnected ? "Reconnect" : "Connect"}
                          </button>
                        )}
                      </div>
                    </div>

                    {srv.tools.length > 0 && (
                      <p className="font-mono-tabular text-[11px] text-[var(--ink-muted)] truncate">
                        {expanded
                          ? srv.tools.map((t) => t.name).join(", ")
                          : `${srv.tool_count} tools: ${srv.tools
                              .slice(0, 4)
                              .map((t) => t.name)
                              .join(", ")}`}
                      </p>
                    )}

                    {(srv.last_error || srv.stderr_tail.length > 0) && (
                      <p className="font-mono-tabular text-[11px] text-[var(--danger-muted)] break-words">
                        stderr: {srv.last_error ?? srv.stderr_tail[srv.stderr_tail.length - 1]}
                      </p>
                    )}
                  </div>
                );
              })
            )}
          </div>

          <div className="space-y-2">
            <div className="flex items-center justify-between">
              <label
                htmlFor="mcp-json-editor"
                className="text-[12px] font-medium text-[var(--ink-secondary)]"
              >
                mcp.json configuration
              </label>
              <span
                className={`font-mono-tabular text-[11px] ${
                  jsonValid ? "text-[var(--accent-signal)]" : "text-[var(--danger-muted)]"
                }`}
              >
                {jsonValid ? "valid JSON" : "invalid JSON"}
              </span>
            </div>
            <textarea
              id="mcp-json-editor"
              value={draftJson}
              onChange={(e) => setDraftJson(e.target.value)}
              spellCheck={false}
              rows={14}
              className="w-full rounded-[8px] bg-[var(--bg-ground)] border border-[var(--line-subtle)] p-3.5 font-mono-tabular text-[12px] leading-[1.55] text-[var(--ink-primary)] focus:border-[var(--line-interactive)] focus:outline-none"
            />
          </div>
        </div>

        <footer className="px-5 py-3.5 border-t border-[var(--line-subtle)] flex items-center justify-end gap-2">
          <button
            type="button"
            onClick={() => setActiveOverlay("none")}
            className="relay-transition h-8 px-3 rounded-[6px] bg-[var(--bg-surface)] border border-[var(--line-interactive)] text-[12px] text-[var(--ink-secondary)] hover:text-[var(--ink-primary)]"
          >
            Cancel
          </button>
          <button
            type="button"
            disabled={!jsonValid || busy}
            onClick={() => void handleSave()}
            className="relay-transition relay-cta h-8 px-3.5 rounded-[6px] bg-[var(--cta-bg)] text-[var(--cta-ink)] text-[12px] font-semibold disabled:opacity-40"
          >
            {busy ? "Saving..." : "Save & Reload"}
          </button>
        </footer>
      </section>
    </div>
  );
}
