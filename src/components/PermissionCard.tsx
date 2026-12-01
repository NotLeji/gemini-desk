import { useAppStore } from "../stores/appStore";

export function PermissionCard() {
  const prompt = useAppStore((s) => s.permissionPrompt);
  const respondPermission = useAppStore((s) => s.respondPermission);

  if (!prompt) return null;

  return (
    <div className="rounded-[8px] bg-[var(--bg-surface)] border border-[var(--line-interactive)] p-4 space-y-3">
      <div className="flex items-center justify-between gap-2">
        <span className="text-[13px] font-medium text-[var(--ink-primary)]">
          Connector approval required: {prompt.connector_name}
        </span>
        <span className="font-mono-tabular text-[11px] text-[var(--amber-warn)]">
          pending
        </span>
      </div>

      <p className="font-mono-tabular text-[12px] text-[var(--ink-secondary)] whitespace-pre-wrap break-words leading-relaxed bg-[var(--bg-ground)] border border-[var(--line-subtle)] rounded-[6px] px-3 py-2">
        {prompt.summary}
      </p>

      <div className="flex items-center gap-2 pt-0.5">
        <button
          type="button"
          onClick={() => void respondPermission("allow")}
          className="relay-transition relay-cta h-[29px] px-3 rounded-[6px] bg-[var(--cta-bg)] text-[var(--cta-ink)] text-[12px] font-semibold"
        >
          Allow Once
        </button>
        <button
          type="button"
          onClick={() => void respondPermission("always_allow")}
          className="relay-transition h-[29px] px-3 rounded-[6px] bg-[var(--bg-surface-active)] border border-[var(--line-interactive)] text-[var(--ink-primary)] text-[12px] font-medium hover:border-[var(--ink-muted)]"
        >
          Always Allow
        </button>
        <button
          type="button"
          onClick={() => void respondPermission("deny")}
          className="relay-transition h-[29px] px-3 rounded-[6px] bg-[var(--danger-bg)] border border-[var(--danger-border)] text-[var(--danger-ink)] text-[12px] font-semibold hover:brightness-110"
        >
          Deny
        </button>
      </div>
    </div>
  );
}
