import { Check, Terminal, X } from "lucide-react";
import { useAppStore, type HudTab } from "../stores/appStore";

const TABS: { id: HudTab; label: string }[] = [
  { id: "timeline", label: "Timeline" },
  { id: "diffs", label: "Diffs" },
  { id: "terminal", label: "Terminal" },
  { id: "audit", label: "Audit" },
];

export function CodingHud() {
  const hudOpen = useAppStore((s) => s.hudOpen);
  const hudTab = useAppStore((s) => s.hudTab);
  const timeline = useAppStore((s) => s.timeline);
  const ptyStreams = useAppStore((s) => s.ptyStreams);
  const selectedTaskId = useAppStore((s) => s.selectedTaskId);
  const diffs = useAppStore((s) => s.diffs);
  const recentAuditLogs = useAppStore((s) => s.recentAuditLogs);
  const setHudTab = useAppStore((s) => s.setHudTab);
  const setHudOpen = useAppStore((s) => s.setHudOpen);
  const setSelectedTaskId = useAppStore((s) => s.setSelectedTaskId);
  const killTask = useAppStore((s) => s.killTask);

  if (!hudOpen) return null;

  const streamKeys = Object.keys(ptyStreams);
  const activeKey =
    selectedTaskId && ptyStreams[selectedTaskId]
      ? selectedTaskId
      : streamKeys[streamKeys.length - 1] ?? null;
  const activePty = activeKey ? ptyStreams[activeKey] : null;
  const runningTaskKey =
    streamKeys.find((k) => ptyStreams[k].status === "running") ?? null;
  const anyRunning = timeline.some((t) => t.status === "running") || Boolean(runningTaskKey);

  return (
    <aside className="w-[400px] shrink-0 h-full bg-[var(--bg-chrome)] flex flex-col max-lg:fixed max-lg:inset-y-0 max-lg:right-0 max-lg:z-30 max-lg:shadow-2xl relative">
      <div
        className={`absolute left-0 top-0 bottom-0 w-px ${
          anyRunning ? "airlock-line-active" : "bg-[var(--line-subtle)]"
        }`}
      />

      <header className="h-11 shrink-0 px-3.5 border-b border-[var(--line-subtle)] flex items-center justify-between gap-2">
        <nav className="flex items-center gap-1">
          {TABS.map((tab) => {
            const active = hudTab === tab.id;
            return (
              <button
                key={tab.id}
                type="button"
                onClick={() => setHudTab(tab.id)}
                className={`relay-transition px-2 py-1 rounded-[5px] text-[12px] font-medium ${
                  active
                    ? "bg-[var(--bg-surface-active)] text-[var(--ink-primary)]"
                    : "text-[var(--ink-muted)] hover:text-[var(--ink-primary)]"
                }`}
              >
                {tab.label}
              </button>
            );
          })}
        </nav>

        <div className="flex items-center gap-1.5">
          {runningTaskKey && (
            <button
              type="button"
              onClick={() => void killTask(runningTaskKey)}
              className="relay-transition h-6 px-2.5 rounded-[6px] bg-[var(--danger-bg)] border border-[var(--danger-border)] text-[var(--danger-ink)] text-[11px] font-semibold hover:brightness-110"
            >
              Kill task
            </button>
          )}
          <button
            type="button"
            onClick={() => setHudOpen(false)}
            aria-label="Close Inspector"
            className="lg:hidden p-1 text-[var(--ink-muted)] hover:text-[var(--ink-primary)]"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      </header>

      <div className="flex-1 overflow-y-auto p-3.5 space-y-3">
        {hudTab === "timeline" && (
          <>
            {timeline.length === 0 ? (
              <p className="text-[12px] text-[var(--ink-muted)]">
                No MCP tool activity recorded yet in this session.
              </p>
            ) : (
              <div className="space-y-1.5">
                {timeline.map((item) => (
                  <div
                    key={item.id}
                    className="flex items-center justify-between gap-2 font-mono-tabular text-[11.5px] py-0.5"
                  >
                    <span className="flex items-center gap-2 min-w-0">
                      {item.status === "running" && (
                        <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent-signal)] shrink-0" />
                      )}
                      {item.status === "ok" && (
                        <Check className="w-3 h-3 text-[var(--accent-signal)] shrink-0" />
                      )}
                      {item.status === "error" && (
                        <X className="w-3 h-3 text-[var(--danger-muted)] shrink-0" />
                      )}
                      <span className="text-[var(--ink-primary)] truncate">
                        {item.action}{" "}
                        <span className="text-[var(--ink-muted)]">{item.summary}</span>
                      </span>
                    </span>
                    <span className="text-[var(--ink-muted)] shrink-0">
                      {item.status === "running"
                        ? "running"
                        : item.durationMs !== undefined
                          ? `${item.durationMs}ms`
                          : "done"}
                    </span>
                  </div>
                ))}
              </div>
            )}

            {activePty && (
              <div className="rounded-[8px] bg-[var(--bg-ground)] border border-[var(--line-subtle)] p-3 space-y-2">
                <div className="flex items-center justify-between font-mono-tabular text-[11px] text-[var(--ink-muted)]">
                  <span>pty 80x24 · 45s hold</span>
                  <span>{activePty.status}</span>
                </div>
                <pre className="font-mono-tabular text-[11.5px] leading-[1.45] text-[var(--ink-primary)] whitespace-pre-wrap break-words max-h-72 overflow-y-auto">
                  {activePty.output || "(no output yet)"}
                </pre>
              </div>
            )}
          </>
        )}

        {hudTab === "diffs" && (
          <div className="space-y-3">
            {diffs.length === 0 ? (
              <p className="text-[12px] text-[var(--ink-muted)]">No file diffs in session.</p>
            ) : (
              diffs.map((d, idx) => (
                <div
                  key={`${d.path}-${idx}`}
                  className="rounded-[8px] bg-[var(--bg-ground)] border border-[var(--line-subtle)] overflow-hidden"
                >
                  <div className="px-3 py-1.5 border-b border-[var(--line-subtle)] font-mono-tabular text-[11.5px] text-[var(--ink-primary)] truncate">
                    {d.path}
                  </div>
                  <pre className="font-mono-tabular text-[11px] leading-[1.45] p-3 overflow-x-auto">
                    {d.unified_diff.split("\n").map((line, lineIdx) => {
                      let cls = "text-[var(--ink-muted)]";
                      if (line.startsWith("+") && !line.startsWith("+++")) {
                        cls = "text-[var(--accent-signal)]";
                      } else if (line.startsWith("-") && !line.startsWith("---")) {
                        cls = "text-[var(--danger-muted)]";
                      }
                      return (
                        <div key={lineIdx} className={cls}>
                          {line || " "}
                        </div>
                      );
                    })}
                  </pre>
                </div>
              ))
            )}
          </div>
        )}

        {hudTab === "terminal" && (
          <div className="space-y-2.5">
            {streamKeys.length === 0 ? (
              <div className="flex items-center gap-2 text-[12px] text-[var(--ink-muted)]">
                <Terminal className="w-3.5 h-3.5" />
                <span>No active or recent PTY streams.</span>
              </div>
            ) : (
              <>
                <div className="flex flex-wrap gap-1">
                  {streamKeys.map((id) => (
                    <button
                      key={id}
                      type="button"
                      onClick={() => setSelectedTaskId(id)}
                      className={`px-2 py-1 rounded-[5px] font-mono-tabular text-[11px] border ${
                        activeKey === id
                          ? "bg-[var(--bg-surface-active)] border-[var(--line-interactive)] text-[var(--ink-primary)]"
                          : "border-[var(--line-subtle)] text-[var(--ink-muted)]"
                      }`}
                    >
                      {id.slice(0, 8)} · {ptyStreams[id].status}
                    </button>
                  ))}
                </div>
                {activePty && (
                  <pre className="rounded-[8px] bg-[var(--bg-ground)] border border-[var(--line-subtle)] p-3 font-mono-tabular text-[11.5px] leading-[1.45] text-[var(--ink-primary)] whitespace-pre-wrap break-words max-h-[60vh] overflow-y-auto">
                    {activePty.output || "(empty output)"}
                  </pre>
                )}
              </>
            )}
          </div>
        )}

        {hudTab === "audit" && (
          <div className="space-y-2">
            {recentAuditLogs.length === 0 ? (
              <p className="text-[12px] text-[var(--ink-muted)]">No audit log rows yet.</p>
            ) : (
              recentAuditLogs.map((row) => (
                <div
                  key={row.id}
                  className="rounded-[6px] bg-[var(--bg-ground)] border border-[var(--line-subtle)] px-3 py-2 font-mono-tabular text-[11px] space-y-1"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="text-[var(--ink-primary)]">{row.action}</span>
                    <span
                      className={
                        row.status === "ok"
                          ? "text-[var(--accent-signal)]"
                          : "text-[var(--danger-muted)]"
                      }
                    >
                      {row.status} · {row.duration_ms}ms
                    </span>
                  </div>
                  <div className="text-[var(--ink-muted)] truncate">{row.args_json}</div>
                </div>
              ))
            )}
          </div>
        )}
      </div>
    </aside>
  );
}
