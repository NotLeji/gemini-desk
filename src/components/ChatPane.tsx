import { useState, type KeyboardEvent } from "react";
import { AlertTriangle, ArrowUp, ChevronDown, ChevronRight, Eye, EyeOff, PanelLeft, Square, X } from "lucide-react";
import type { HudToolDiffPayload } from "../lib/ipc";
import { useAppStore } from "../stores/appStore";
import { ModelPicker } from "./ModelPicker";
import { PermissionCard } from "./PermissionCard";

const STARTER_CHIPS = [
  "Review git diff & tests",
  "Summarize AGENTS.md & skills",
  "Inspect workspace architecture",
];

function InlineDiffBlock({ diff }: { diff: HudToolDiffPayload }) {
  const [open, setOpen] = useState(true);
  const lines = diff.unified_diff.split("\n");
  const added = lines.filter((l) => l.startsWith("+") && !l.startsWith("+++")).length;
  const removed = lines.filter((l) => l.startsWith("-") && !l.startsWith("---")).length;

  return (
    <div className="rounded-[8px] bg-[var(--bg-chrome)] overflow-hidden">
      <button
        type="button"
        onClick={() => setOpen((v) => !v)}
        className="w-full px-3 py-2 flex items-center justify-between gap-3 text-left hover:bg-white/[0.04] relay-transition"
      >
        <span className="flex items-center gap-1.5 font-mono-tabular text-[12px] text-[var(--ink-primary)] truncate">
          {open ? <ChevronDown className="w-3.5 h-3.5 shrink-0" /> : <ChevronRight className="w-3.5 h-3.5 shrink-0" />}
          <span className="truncate">{diff.path}</span>
        </span>
        <span className="font-mono-tabular text-[11px] shrink-0">
          <span className="text-[var(--accent-signal)]">+{added}</span>{" "}
          <span className="text-[var(--danger-muted)]">-{removed}</span>
        </span>
      </button>
      {open && (
        <pre className="font-mono-tabular text-[11.5px] leading-[1.45] px-3 py-2.5 bg-[var(--bg-ground)] overflow-x-auto">
          {lines.map((line, i) => {
            let cls = "text-[var(--ink-muted)]";
            if (line.startsWith("+") && !line.startsWith("+++")) {
              cls = "text-[var(--accent-signal)]";
            } else if (line.startsWith("-") && !line.startsWith("---")) {
              cls = "text-[var(--danger-muted)]";
            }
            return (
              <div key={i} className={cls}>
                {line || " "}
              </div>
            );
          })}
        </pre>
      )}
    </div>
  );
}

export function ChatPane() {
  const config = useAppStore((s) => s.config);
  const accounts = useAppStore((s) => s.accounts);
  const conversations = useAppStore((s) => s.conversations);
  const activeConversationId = useAppStore((s) => s.activeConversationId);
  const turns = useAppStore((s) => s.turns);
  const streamingText = useAppStore((s) => s.streamingText);
  const isStreaming = useAppStore((s) => s.isStreaming);
  const activeTurnDiffs = useAppStore((s) => s.activeTurnDiffs);
  const attention = useAppStore((s) => s.attention);
  const errorBanner = useAppStore((s) => s.errorBanner);
  const geminiVisible = useAppStore((s) => s.geminiVisible);
  const sidebarOpen = useAppStore((s) => s.sidebarOpen);
  const hudOpen = useAppStore((s) => s.hudOpen);
  const timeline = useAppStore((s) => s.timeline);
  const sendPrompt = useAppStore((s) => s.sendPrompt);
  const stopGeneration = useAppStore((s) => s.stopGeneration);
  const toggleGeminiWebview = useAppStore((s) => s.toggleGeminiWebview);
  const setSidebarOpen = useAppStore((s) => s.setSidebarOpen);
  const setHudOpen = useAppStore((s) => s.setHudOpen);
  const clearError = useAppStore((s) => s.clearError);
  const dismissAttention = useAppStore((s) => s.dismissAttention);

  const [draft, setDraft] = useState("");

  const activeAccount =
    accounts.accounts.find((a) => a.id === accounts.active_id) ?? accounts.accounts[0];
  const activeThread = conversations.find((c) => c.id === activeConversationId);
  const wsFolder =
    config.active_workspace?.replace(/\/+$/, "").split("/").filter(Boolean).pop() ?? "workspace";
  const isEmpty = turns.length === 0 && !isStreaming && !streamingText;
  const hasRunningTool = timeline.some((t) => t.status === "running");

  const handleSubmit = () => {
    const clean = draft.trim();
    if (!clean || isStreaming) return;
    setDraft("");
    void sendPrompt(clean);
  };

  const handleKeyDown = (e: KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.key === "Enter" && !e.shiftKey) {
      e.preventDefault();
      handleSubmit();
    }
  };

  const composerBox = (
    <div className="w-full rounded-[14px] bg-[var(--bg-surface)] ring-1 ring-white/[0.08] px-4 pt-3.5 pb-2.5 space-y-2.5 focus-within:ring-white/[0.16] relay-transition">
      <textarea
        rows={isEmpty ? 2 : 1}
        value={draft}
        onChange={(e) => setDraft(e.target.value)}
        onKeyDown={handleKeyDown}
        placeholder="Ask anything. @ files, $ skills, / commands"
        className="w-full resize-none bg-transparent text-[14px] text-[var(--ink-primary)] placeholder:text-[var(--ink-muted)] focus:outline-none leading-relaxed"
      />
      <div className="flex items-center justify-between gap-2">
        <ModelPicker />

        {isStreaming ? (
          <button
            type="button"
            onClick={() => void stopGeneration()}
            className="relay-transition h-7 px-3 rounded-[6px] bg-white/[0.08] text-[12px] font-medium text-[var(--ink-primary)] hover:bg-[var(--danger-bg)] flex items-center gap-1.5"
          >
            <Square className="w-2.5 h-2.5 fill-current" />
            <span>Stop</span>
          </button>
        ) : (
          <button
            type="button"
            disabled={!draft.trim()}
            onClick={handleSubmit}
            aria-label="Send prompt"
            className="relay-transition relay-cta w-7 h-7 rounded-full bg-[var(--cta-bg)] text-[var(--cta-ink)] disabled:opacity-35 disabled:cursor-not-allowed flex items-center justify-center"
          >
            <ArrowUp className="w-3.5 h-3.5 stroke-[2.2]" />
          </button>
        )}
      </div>
    </div>
  );

  const metaBar = (
    <div className="px-4 sm:px-5 pb-3 pt-1 flex flex-wrap items-center justify-between gap-x-4 gap-y-1 font-mono-tabular text-[11px] text-[var(--ink-muted)]">
      <span className="truncate min-w-0">{config.active_workspace ?? "No active workspace"}</span>
      <span className="shrink-0">
        {config.unrestricted_access ? "Unrestricted" : "Workspace-scoped"} ·{" "}
        <span className="text-[var(--accent-signal)]">
          gemini-desk {hasRunningTool ? "relay active" : "connected"}
        </span>
      </span>
    </div>
  );

  return (
    <main className="flex-1 min-w-0 h-full bg-[var(--bg-ground)] flex flex-col">
      <header className="h-11 shrink-0 px-3.5 sm:px-5 border-b border-white/[0.06] flex items-center justify-between gap-2">
        <div className="flex items-center gap-2 min-w-0">
          <button
            type="button"
            onClick={() => setSidebarOpen(!sidebarOpen)}
            aria-label={sidebarOpen ? "Hide sidebar" : "Show sidebar"}
            className="relay-transition p-1.5 rounded-[6px] text-[var(--ink-muted)] hover:bg-white/[0.06] hover:text-[var(--ink-primary)] shrink-0"
          >
            <PanelLeft className="w-3.5 h-3.5" />
          </button>
          <div className="text-[12.5px] font-medium text-[var(--ink-primary)] truncate">
            <span className="text-[var(--ink-secondary)]">{wsFolder}</span>
            <span className="mx-1.5 text-[var(--ink-muted)]">/</span>
            <span>{activeThread?.title ?? "New thread"}</span>
          </div>
        </div>

        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={() => void toggleGeminiWebview()}
            className="relay-transition h-7 px-2.5 rounded-[6px] text-[11.5px] text-[var(--ink-secondary)] hover:bg-white/[0.06] hover:text-[var(--ink-primary)] flex items-center gap-1.5"
          >
            {geminiVisible ? <EyeOff className="w-3.5 h-3.5" /> : <Eye className="w-3.5 h-3.5" />}
            <span className="hidden sm:inline">
              {geminiVisible ? "Hide Gemini Web" : "Show Gemini Web"}
            </span>
          </button>
          <button
            type="button"
            onClick={() => setHudOpen(!hudOpen)}
            className={`relay-transition h-7 px-2.5 rounded-[6px] text-[11.5px] flex items-center gap-1.5 ${
              hudOpen
                ? "bg-[var(--accent-signal-tint)] text-[var(--ink-primary)]"
                : "text-[var(--ink-muted)] hover:bg-white/[0.06] hover:text-[var(--ink-primary)]"
            }`}
          >
            <span
              className={`w-1.5 h-1.5 rounded-full ${
                hudOpen ? "bg-[var(--accent-signal)]" : "bg-[var(--ink-muted)]"
              }`}
            />
            <span>Inspector</span>
          </button>
        </div>
      </header>

      {attention && (
        <div className="mx-4 sm:mx-5 mt-3 px-3.5 py-2.5 rounded-[8px] bg-[var(--amber-tint)] flex items-center justify-between gap-3">
          <div className="flex items-center gap-2 text-[12px] text-[var(--amber-warn)] min-w-0">
            <AlertTriangle className="w-4 h-4 shrink-0" />
            <span className="truncate">{attention.detail}</span>
          </div>
          <div className="flex items-center gap-1.5 shrink-0">
            <button
              type="button"
              onClick={() => void toggleGeminiWebview(true)}
              className="relay-transition h-6 px-2.5 rounded-[6px] bg-[var(--cta-bg)] text-[var(--cta-ink)] text-[11.5px] font-semibold"
            >
              Show Gemini Web
            </button>
            <button
              type="button"
              aria-label="Dismiss attention notice"
              onClick={dismissAttention}
              className="p-1 text-[var(--amber-warn)] hover:opacity-80"
            >
              <X className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      )}

      {errorBanner && (
        <div className="mx-4 sm:mx-5 mt-3 px-3.5 py-2 rounded-[8px] bg-[var(--danger-bg)] flex items-center justify-between gap-3 text-[12px] text-[var(--danger-ink)]">
          <span className="truncate">{errorBanner}</span>
          <button type="button" onClick={clearError} className="text-[11px] underline shrink-0">
            Dismiss
          </button>
        </div>
      )}

      {isEmpty ? (
        <>
          <div className="flex-1 flex flex-col items-center justify-center px-4 sm:px-6 overflow-y-auto gpu-layer">
            <div className="w-full max-w-[660px] flex flex-col items-center gap-4">
              <h1 className="text-[22px] sm:text-[26px] leading-[1.2] tracking-[-0.025em] font-semibold text-[var(--ink-primary)] text-center">
                What should we build in {wsFolder}?
              </h1>

              <div className="px-3 py-1 rounded-[6px] bg-white/[0.03] font-mono-tabular text-[11px] text-[var(--ink-muted)] flex flex-wrap items-center justify-center gap-2">
                <span>Gemini Web ({activeAccount?.label ?? "Default"})</span>
                <span className="text-[var(--accent-signal)]">&lt;--&gt;</span>
                <span>MCP 127.0.0.1:{config.port}</span>
              </div>

              {composerBox}

              <div className="flex flex-wrap items-center justify-center gap-1.5 pt-0.5">
                {STARTER_CHIPS.map((chip) => (
                  <button
                    key={chip}
                    type="button"
                    onClick={() => void sendPrompt(chip)}
                    className="relay-transition px-3 py-1.5 rounded-[6px] bg-white/[0.04] text-[12px] text-[var(--ink-secondary)] hover:bg-white/[0.08] hover:text-[var(--ink-primary)]"
                  >
                    {chip}
                  </button>
                ))}
              </div>
            </div>
          </div>
          {metaBar}
        </>
      ) : (
        <>
          <div className="flex-1 overflow-y-auto px-4 sm:px-6 py-5 gpu-layer">
            <div className="max-w-[740px] mx-auto space-y-5">
              {turns.map((turn) => (
                <div key={turn.id} className="space-y-3">
                  {turn.role === "user" ? (
                    <div className="px-3.5 py-2.5 rounded-[8px] bg-[var(--bg-surface)] text-[14px] text-[var(--ink-primary)] leading-relaxed whitespace-pre-wrap">
                      {turn.text}
                    </div>
                  ) : (
                    <div className="space-y-3">
                      {turn.diffs.map((d, idx) => (
                        <InlineDiffBlock key={`${turn.id}-d-${idx}`} diff={d} />
                      ))}
                      {turn.text && (
                        <div className="text-[14px] text-[var(--ink-primary)] leading-[1.6] whitespace-pre-wrap">
                          {turn.text}
                        </div>
                      )}
                    </div>
                  )}
                </div>
              ))}

              {(isStreaming || Boolean(streamingText)) && (
                <div className="space-y-3">
                  {activeTurnDiffs.map((d, idx) => (
                    <InlineDiffBlock key={`live-d-${idx}`} diff={d} />
                  ))}
                  <div className="text-[14px] text-[var(--ink-primary)] leading-[1.6] whitespace-pre-wrap">
                    {streamingText || (
                      <span className="text-[var(--ink-muted)] font-mono-tabular text-[12px]">
                        Waiting for Gemini Web response...
                      </span>
                    )}
                  </div>
                </div>
              )}

              <PermissionCard />
            </div>
          </div>
          <div className="px-4 sm:px-6 pt-2 max-w-[740px] w-full mx-auto">{composerBox}</div>
          {metaBar}
        </>
      )}
    </main>
  );
}
