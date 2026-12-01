import { useEffect, useState } from "react";
import { useAppStore, type SettingsCategory } from "../stores/appStore";

function ToggleRow({
  title,
  subtitle,
  checked,
  onToggle,
}: {
  title: string;
  subtitle: string;
  checked: boolean;
  onToggle: () => void;
}) {
  return (
    <div className="px-4 py-3 flex items-center justify-between gap-4">
      <div className="space-y-0.5">
        <div className="text-[12.5px] font-medium text-[var(--ink-primary)]">{title}</div>
        <div className="text-[11.5px] text-[var(--ink-muted)]">{subtitle}</div>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={checked}
        aria-label={title}
        onClick={onToggle}
        className={`relay-transition w-8 h-[18px] p-[2px] rounded-full flex items-center shrink-0 ${
          checked
            ? "bg-[var(--accent-signal)] justify-end"
            : "bg-[#27272D] justify-start"
        }`}
      >
        <span
          className={`w-3.5 h-3.5 rounded-full ${
            checked ? "bg-[var(--bg-ground)]" : "bg-[var(--ink-muted)]"
          }`}
        />
      </button>
    </div>
  );
}

export function SettingsModal() {
  const activeOverlay = useAppStore((s) => s.activeOverlay);
  const settingsCategory = useAppStore((s) => s.settingsCategory);
  const config = useAppStore((s) => s.config);
  const accounts = useAppStore((s) => s.accounts);
  const setActiveOverlay = useAppStore((s) => s.setActiveOverlay);
  const setWorkspace = useAppStore((s) => s.setWorkspace);
  const setUnrestrictedAccess = useAppStore((s) => s.setUnrestrictedAccess);
  const setAutoApproveConnector = useAppStore((s) => s.setAutoApproveConnector);
  const addAccount = useAppStore((s) => s.addAccount);
  const switchAccount = useAppStore((s) => s.switchAccount);

  const [wsDraft, setWsDraft] = useState(config.active_workspace ?? "");
  const [newLabel, setNewLabel] = useState("");
  const [copiedLocal, setCopiedLocal] = useState(false);

  useEffect(() => {
    setWsDraft(config.active_workspace ?? "");
  }, [config.active_workspace, activeOverlay]);

  if (activeOverlay !== "settings") return null;

  const localUrl = `http://127.0.0.1:${config.port}/mcp`;
  const navItems: { id: SettingsCategory; label: string }[] = [
    { id: "workspace", label: "Workspace & Security" },
    { id: "accounts", label: `Google Accounts (${accounts.accounts.length})` },
    { id: "bridge", label: "Local MCP & Selectors" },
  ];

  const handleCopyLocal = async () => {
    await navigator.clipboard.writeText(localUrl);
    setCopiedLocal(true);
    setTimeout(() => setCopiedLocal(false), 1400);
  };

  const handleAddAccount = async () => {
    const clean = newLabel.trim();
    if (!clean) return;
    setNewLabel("");
    await addAccount(clean);
  };

  return (
    <div
      className="fixed inset-0 z-40 bg-[#050506bf] flex items-center justify-center p-4"
      onClick={() => setActiveOverlay("none")}
    >
      <section
        role="dialog"
        aria-modal="true"
        aria-label="Settings"
        onClick={(e) => e.stopPropagation()}
        className="w-full max-w-[740px] max-h-[90vh] overflow-y-auto rounded-[12px] bg-[var(--bg-chrome)] ring-1 ring-white/[0.08] overflow-hidden flex flex-col sm:flex-row min-h-[340px]"
      >
        <nav className="sm:w-[200px] shrink-0 bg-[var(--bg-nav)] border-b sm:border-b-0 sm:border-r border-white/[0.06] p-3 sm:p-4 flex sm:flex-col gap-1 overflow-x-auto">
          <div className="hidden sm:block px-2 pb-2 text-[14px] font-semibold text-[var(--ink-primary)]">
            Settings
          </div>
          {navItems.map((item) => {
            const active = settingsCategory === item.id;
            return (
              <button
                key={item.id}
                type="button"
                onClick={() => setActiveOverlay("settings", item.id)}
                className={`relay-transition text-left px-2.5 py-2 rounded-[6px] text-[12.5px] shrink-0 ${
                  active
                    ? "bg-white/[0.08] text-[var(--ink-primary)] font-medium"
                    : "text-[var(--ink-muted)] hover:text-[var(--ink-primary)] hover:bg-white/[0.04]"
                }`}
              >
                {item.label}
              </button>
            );
          })}
        </nav>

        <div className="flex-1 p-5 space-y-4 min-w-0">
          <header className="pb-3 border-b border-white/[0.06] flex items-center justify-between gap-2">
            <h2 className="text-[14px] font-semibold text-[var(--ink-primary)] truncate">
              {navItems.find((i) => i.id === settingsCategory)?.label}
            </h2>
            <button
              type="button"
              onClick={() => setActiveOverlay("none")}
              className="relay-transition px-2.5 py-1 rounded-[6px] bg-white/[0.05] font-mono-tabular text-[11.5px] text-[var(--ink-secondary)]"
            >
              Esc
            </button>
          </header>

          {settingsCategory === "workspace" && (
            <div className="space-y-4">
              <div className="space-y-1.5">
                <label
                  htmlFor="ws-path-input"
                  className="text-[12px] font-medium text-[var(--ink-secondary)]"
                >
                  Workspace path
                </label>
                <div className="flex items-center gap-2">
                  <input
                    id="ws-path-input"
                    type="text"
                    value={wsDraft}
                    onChange={(e) => setWsDraft(e.target.value)}
                    placeholder="/home/user/project"
                    className="flex-1 min-w-0 h-8 px-3 rounded-[6px] bg-[var(--bg-ground)] font-mono-tabular text-[12px] text-[var(--ink-primary)]"
                  />
                  <button
                    type="button"
                    onClick={() => void setWorkspace(wsDraft)}
                    className="relay-transition relay-cta h-8 px-3.5 rounded-[6px] bg-[var(--cta-bg)] text-[var(--cta-ink)] text-[12px] font-semibold shrink-0"
                  >
                    Apply
                  </button>
                </div>
              </div>

              <div className="rounded-[8px] bg-[var(--bg-surface)] divide-y divide-white/[0.05]">
                <ToggleRow
                  title="Unrestricted home access"
                  subtitle="Allow file I/O and commands outside active workspace"
                  checked={config.unrestricted_access}
                  onToggle={() => void setUnrestrictedAccess(!config.unrestricted_access)}
                />
                <ToggleRow
                  title="Auto-approve gemini-desk connector"
                  subtitle="Automatically accept prompts matching gemini-desk"
                  checked={config.auto_approve_connector}
                  onToggle={() =>
                    void setAutoApproveConnector(!config.auto_approve_connector)
                  }
                />
              </div>

              <div className="rounded-[8px] bg-[var(--bg-ground)] px-3.5 py-2.5 flex items-center justify-between gap-2">
                <span className="font-mono-tabular text-[12px] text-[var(--accent-signal)] truncate">
                  ● Local MCP listening: {localUrl}
                </span>
                <button
                  type="button"
                  onClick={() => void handleCopyLocal()}
                  className="relay-transition px-2.5 py-1 rounded-[6px] bg-white/[0.06] text-[11.5px] text-[var(--ink-primary)] shrink-0"
                >
                  {copiedLocal ? "Copied" : "Copy"}
                </button>
              </div>
            </div>
          )}

          {settingsCategory === "accounts" && (
            <div className="space-y-4">
              <div className="rounded-[8px] bg-[var(--bg-surface)] divide-y divide-white/[0.05]">
                {accounts.accounts.map((acc) => {
                  const active = acc.id === accounts.active_id;
                  return (
                    <div
                      key={acc.id}
                      className="px-4 py-2.5 flex items-center justify-between gap-3"
                    >
                      <div className="min-w-0">
                        <div className="text-[12.5px] font-medium text-[var(--ink-primary)] truncate">
                          {acc.label}
                        </div>
                        <div className="font-mono-tabular text-[11px] text-[var(--ink-muted)] truncate">
                          {acc.data_dir}
                        </div>
                      </div>
                      <button
                        type="button"
                        disabled={active}
                        onClick={() => void switchAccount(acc.id)}
                        className="relay-transition px-2.5 py-1 rounded-[6px] bg-white/[0.06] text-[11.5px] text-[var(--ink-primary)] disabled:text-[var(--accent-signal)] shrink-0"
                      >
                        {active ? "Active" : "Switch"}
                      </button>
                    </div>
                  );
                })}
              </div>

              <div className="flex items-center gap-2">
                <input
                  type="text"
                  value={newLabel}
                  onChange={(e) => setNewLabel(e.target.value)}
                  placeholder="New profile label (e.g. Work)"
                  className="flex-1 min-w-0 h-8 px-3 rounded-[6px] bg-[var(--bg-ground)] text-[12px] text-[var(--ink-primary)]"
                />
                <button
                  type="button"
                  disabled={!newLabel.trim()}
                  onClick={() => void handleAddAccount()}
                  className="relay-transition relay-cta h-8 px-3.5 rounded-[6px] bg-[var(--cta-bg)] text-[var(--cta-ink)] text-[12px] font-semibold disabled:opacity-40 shrink-0"
                >
                  Add Profile
                </button>
              </div>
            </div>
          )}

          {settingsCategory === "bridge" && (
            <div className="space-y-3 text-[12px] text-[var(--ink-secondary)]">
              <div className="rounded-[8px] bg-[var(--bg-surface)] p-3.5 space-y-1.5">
                <div className="font-medium text-[var(--ink-primary)]">
                  Externalized DOM Selectors
                </div>
                <p className="text-[var(--ink-muted)]">
                  Selectors live in <span className="font-mono-tabular">~/.config/gemini-desk/selectors.json</span> so Gemini Web DOM updates can be patched without recompiling.
                </p>
              </div>
              <div className="rounded-[8px] bg-[var(--bg-ground)] p-3.5 flex items-center justify-between gap-2">
                <span className="font-mono-tabular text-[var(--ink-primary)] truncate">{localUrl}</span>
                <button
                  type="button"
                  onClick={() => setActiveOverlay("tunnel")}
                  className="relay-transition px-2.5 py-1 rounded-[6px] bg-white/[0.06] text-[11.5px] text-[var(--ink-primary)] shrink-0"
                >
                  Open Tunnel Wizard
                </button>
              </div>
            </div>
          )}
        </div>
      </section>
    </div>
  );
}
