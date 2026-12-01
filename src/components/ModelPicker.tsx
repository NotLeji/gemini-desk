import { useEffect, useRef, useState } from "react";
import { ChevronDown, RefreshCw } from "lucide-react";
import { useAppStore } from "../stores/appStore";

export function ModelPicker() {
  const activeModel = useAppStore((s) => s.activeModel);
  const availableModels = useAppStore((s) => s.availableModels);
  const selectModel = useAppStore((s) => s.selectModel);
  const refreshModels = useAppStore((s) => s.refreshModels);

  const [open, setOpen] = useState(false);
  const [syncing, setSyncing] = useState(false);
  const wrapRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!open) return;
    const onPointerDown = (e: MouseEvent) => {
      if (wrapRef.current && !wrapRef.current.contains(e.target as Node)) {
        setOpen(false);
      }
    };
    window.addEventListener("mousedown", onPointerDown);
    return () => window.removeEventListener("mousedown", onPointerDown);
  }, [open]);

  const handleOpen = () => {
    const next = !open;
    setOpen(next);
    if (next && availableModels.length === 0) {
      void refreshModels();
    }
  };

  const handleSync = async () => {
    setSyncing(true);
    await refreshModels();
    setTimeout(() => setSyncing(false), 300);
  };

  return (
    <div ref={wrapRef} className="relative">
      <button
        type="button"
        onClick={handleOpen}
        className="relay-transition h-7 px-2 rounded-[6px] text-[12px] text-[var(--ink-secondary)] hover:text-[var(--ink-primary)] hover:bg-white/[0.06] flex items-center gap-1.5"
      >
        <span className="max-w-[160px] truncate">
          {activeModel || "Model (sync Gemini Web)"}
        </span>
        <ChevronDown className="w-3 h-3 text-[var(--ink-muted)] shrink-0" />
      </button>

      {open && (
        <div className="absolute left-0 bottom-9 z-30 min-w-[220px] max-w-[280px] rounded-[10px] bg-[#16161a] shadow-2xl ring-1 ring-white/[0.08] p-1.5 space-y-0.5">
          <div className="px-2 py-1 flex items-center justify-between text-[11px] text-[var(--ink-muted)]">
            <span>Gemini Web models</span>
            <button
              type="button"
              onClick={() => void handleSync()}
              aria-label="Sync models from Gemini Web"
              className="p-1 rounded hover:bg-white/[0.06] hover:text-[var(--ink-primary)]"
            >
              <RefreshCw className={`w-3 h-3 ${syncing ? "animate-spin" : ""}`} />
            </button>
          </div>

          {availableModels.length === 0 ? (
            <button
              type="button"
              onClick={() => void handleSync()}
              className="w-full text-left px-2.5 py-2 rounded-[6px] text-[12px] text-[var(--ink-muted)] hover:bg-white/[0.06] hover:text-[var(--ink-primary)]"
            >
              Open Gemini Web or click to sync models
            </button>
          ) : (
            availableModels.map((model) => {
              const selected = model === activeModel;
              return (
                <button
                  key={model}
                  type="button"
                  onClick={() => {
                    setOpen(false);
                    void selectModel(model);
                  }}
                  className={`relay-transition w-full text-left px-2.5 py-1.5 rounded-[6px] text-[12.5px] flex items-center justify-between gap-2 ${
                    selected
                      ? "bg-white/[0.08] text-[var(--ink-primary)] font-medium"
                      : "text-[var(--ink-secondary)] hover:bg-white/[0.05] hover:text-[var(--ink-primary)]"
                  }`}
                >
                  <span className="truncate">{model}</span>
                  {selected && (
                    <span className="w-1.5 h-1.5 rounded-full bg-[var(--accent-signal)] shrink-0" />
                  )}
                </button>
              );
            })
          )}
        </div>
      )}
    </div>
  );
}
