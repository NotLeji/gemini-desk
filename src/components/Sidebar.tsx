import { useState } from "react";
import { ChevronDown, Plus, Search, Shield, ShieldAlert } from "lucide-react";
import { useAppStore } from "../stores/appStore";

function splitWorkspace(workspace: string | null): { name: string; parent: string } {
  if (!workspace) return { name: "No workspace", parent: "Select path" };
  const parts = workspace.replace(/\/+$/, "").split("/").filter(Boolean);
  const name = parts[parts.length - 1] ?? workspace;
  const parent = parts.length > 1 ? `/${parts.slice(0, -1).join("/")}` : "/";
  return { name, parent };
}

export function Sidebar() {
  const config = useAppStore((s) => s.config);
  const accounts = useAppStore((s) => s.accounts);
  const conversations = useAppStore((s) => s.conversations);
  const activeConversationId = useAppStore((s) => s.activeConversationId);
  const tunnelStatus = useAppStore((s) => s.tunnelStatus);
  const mcpServers = useAppStore((s) => s.mcpServers);
  const timeline = useAppStore((s) => s.timeline);
  const newChat = useAppStore((s) => s.newChat);
  const selectConversation = useAppStore((s) => s.selectConversation);
  const switchAccount = useAppStore((s) => s.switchAccount);
  const setHudTab = useAppStore((s) => s.setHudTab);
  const setActiveOverlay = useAppStore((s) => s.setActiveOverlay);

  const [query, setQuery] = useState("");
  const [accountMenuOpen, setAccountMenuOpen] = useState(false);

  const activeAccount =
    accounts.accounts.find((a) => a.id === accounts.active_id) ?? accounts.accounts[0];
  const { name: wsName, parent: wsParent } = splitWorkspace(config.active_workspace);
  const runningTasks = timeline.filter((t) => t.status === "running").length;
  const connectedMcpCount = mcpServers.filter((m) => m.status === "connected").length;
  const filtered = conversations.filter((c) =>
    c.title.toLowerCase().includes(query.trim().toLowerCase()),
  );

  return (
    <aside className="w-[256px] shrink-0 h-full bg-[var(--bg-chrome)] border-r border-[var(--line-subtle)] flex flex-col select-none">
      <div className="px-3.5 pt-3.5 pb-2.5 flex items-center justify-between gap-2 relative">
        <span className="text-[14px] font-semibold tracking-[-0.02em] text-[var(--ink-primary)]">
          gemini-desk
        </span>
        <button
          type="button"
          onClick={() => setAccountMenuOpen((v) => !v)}
          className="relay-transition flex items-center gap-1 px-2 py-1 rounded-[6px] bg-[var(--bg-surface)] border border-[var(--line-interactive)] text-[11.5px] text-[var(--ink-secondary)] hover:border-[var(--ink-muted)]"
        >
          <span className="max-w-[92px] truncate">{activeAccount?.label ?? "Default"}</span>
          <ChevronDown className="w-3 h-3 text-[var(--ink-muted)]" />
        </button>

        {accountMenuOpen && (
          <div className="absolute right-3.5 top-11 z-30 w-48 rounded-[8px] bg-[var(--bg-surface)] border border-[var(--line-interactive)] p-1 shadow-xl">
            {accounts.accounts.map((acc) => {
              const isActive = acc.id === accounts.active_id;
              return (
                <button
                  key={acc.id}
                  type="button"
                  onClick={() => {
                    setAccountMenuOpen(false);
                    if (!isActive) void switchAccount(acc.id);
                  }}
                  className={`relay-transition w-full text-left px-2.5 py-1.5 rounded-[6px] text-[12px] flex items-center justify-between ${
                    isActive
                      ? "bg-[var(--bg-surface-active)] text-[var(--ink-primary)]"
                      : "text-[var(--ink-secondary)] hover:bg-[var(--bg-surface-active)]"
                  }`}
                >
                  <span className="truncate">{acc.label}</span>
                  {isActive && (
                    <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent-signal)]" />
                  )}
                </button>
              );
            })}
            <div className="my-1 border-t border-[var(--line-subtle)]" />
            <button
              type="button"
              onClick={() => {
                setAccountMenuOpen(false);
                setActiveOverlay("settings", "accounts");
              }}
              className="relay-transition w-full text-left px-2.5 py-1.5 rounded-[6px] text-[12px] text-[var(--accent-signal)] hover:bg-[var(--bg-surface-active)]"
            >
              Manage accounts...
            </button>
          </div>
        )}
      </div>

      <div className="px-3.5 pb-2.5 flex items-center gap-1.5">
        <label className="flex-1 flex items-center gap-1.5 px-2.5 h-7 rounded-[6px] bg-[var(--bg-ground)] border border-[var(--line-subtle)] focus-within:border-[var(--line-interactive)]">
          <Search className="w-3 h-3 text-[var(--ink-muted)] shrink-0" />
          <input
            type="text"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder="Search threads..."
            className="w-full bg-transparent text-[12px] text-[var(--ink-primary)] placeholder:text-[var(--ink-muted)] focus:outline-none"
          />
        </label>
        <button
          type="button"
          onClick={() => void newChat()}
          className="relay-transition h-7 px-2.5 rounded-[6px] bg-[var(--bg-surface)] border border-[var(--line-interactive)] text-[12px] font-medium text-[var(--ink-primary)] hover:border-[var(--ink-muted)] flex items-center gap-1 shrink-0"
        >
          <Plus className="w-3 h-3" />
          <span>New</span>
        </button>
      </div>

      <button
        type="button"
        onClick={() => setActiveOverlay("settings", "workspace")}
        className="relay-transition mx-3.5 mb-2 px-2 py-1.5 rounded-[6px] flex items-center justify-between gap-2 text-left hover:bg-[var(--bg-surface)]"
      >
        <span className="text-[12px] font-medium text-[var(--ink-primary)] truncate">
          {wsName}
        </span>
        <span className="font-mono-tabular text-[11px] text-[var(--ink-muted)] truncate max-w-[110px]">
          {wsParent}
        </span>
      </button>

      <div className="flex-1 overflow-y-auto px-2.5 space-y-0.5">
        {filtered.length === 0 ? (
          <p className="px-2 py-4 text-[12px] text-[var(--ink-muted)]">
            {conversations.length === 0
              ? "Threads sync when Gemini Web loads."
              : "No matching threads."}
          </p>
        ) : (
          filtered.map((item) => {
            const active = activeConversationId === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => void selectConversation(item)}
                className={`relay-transition w-full text-left px-2.5 py-2 rounded-[8px] border ${
                  active
                    ? "bg-[var(--bg-surface-active)] border-[#27272D]"
                    : "border-transparent hover:bg-[var(--bg-surface)]"
                }`}
              >
                <div className="text-[12.5px] font-medium text-[var(--ink-primary)] truncate">
                  {item.title}
                </div>
                <div className="text-[11px] text-[var(--ink-muted)] truncate mt-0.5">
                  {activeAccount?.label ?? "Default"}
                </div>
              </button>
            );
          })
        )}
      </div>

      <div className="px-3.5 py-3 border-t border-[var(--line-subtle)] space-y-2.5">
        <button
          type="button"
          onClick={() => setActiveOverlay("settings", "workspace")}
          className="relay-transition w-full flex items-center justify-between text-[11.5px] text-[var(--ink-muted)] hover:text-[var(--ink-primary)]"
        >
          <span className="flex items-center gap-1.5">
            {config.unrestricted_access ? (
              <ShieldAlert className="w-3.5 h-3.5 text-[var(--amber-warn)]" />
            ) : (
              <Shield className="w-3.5 h-3.5 text-[var(--accent-signal)]" />
            )}
            <span>
              {config.unrestricted_access ? "Unrestricted host" : "Workspace-scoped"}
            </span>
          </span>
          <span className="font-mono-tabular text-[11px]">
            {config.auto_approve_connector ? "Auto" : "Prompt"}
          </span>
        </button>

        <button
          type="button"
          onClick={() => setHudTab("terminal")}
          className="relay-transition w-full flex items-center justify-between text-[11.5px] hover:opacity-90"
        >
          <span className="text-[var(--ink-muted)]">Background tasks</span>
          <span
            className={`font-mono-tabular ${
              runningTasks > 0 ? "text-[var(--accent-signal)]" : "text-[var(--ink-muted)]"
            }`}
          >
            {runningTasks > 0 ? `${runningTasks} running` : "0 idle"}
          </span>
        </button>

        <div className="grid grid-cols-3 gap-1.5">
          <button
            type="button"
            onClick={() => setActiveOverlay("settings")}
            className="relay-transition h-7 rounded-[6px] bg-[var(--bg-surface)] border border-[var(--line-subtle)] text-[11.5px] text-[var(--ink-secondary)] hover:border-[var(--line-interactive)] hover:text-[var(--ink-primary)]"
          >
            Settings
          </button>
          <button
            type="button"
            onClick={() => setActiveOverlay("tunnel")}
            className={`relay-transition h-7 rounded-[6px] border text-[11.5px] flex items-center justify-center gap-1 ${
              tunnelStatus.active
                ? "bg-[var(--accent-signal-tint)] border-[var(--accent-signal-border)] text-[var(--accent-signal)]"
                : "bg-[var(--bg-surface)] border-[var(--line-subtle)] text-[var(--ink-secondary)] hover:border-[var(--line-interactive)]"
            }`}
          >
            {tunnelStatus.active && (
              <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent-signal)]" />
            )}
            <span>Tunnel</span>
          </button>
          <button
            type="button"
            onClick={() => setActiveOverlay("mcp")}
            className="relay-transition h-7 rounded-[6px] bg-[var(--bg-surface)] border border-[var(--line-subtle)] text-[11.5px] text-[var(--ink-secondary)] hover:border-[var(--line-interactive)] hover:text-[var(--ink-primary)] font-mono-tabular"
          >
            MCP {connectedMcpCount}
          </button>
        </div>
      </div>
    </aside>
  );
}
