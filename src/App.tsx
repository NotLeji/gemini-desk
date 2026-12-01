import { useEffect } from "react";
import { ChatPane } from "./components/ChatPane";
import { CodingHud } from "./components/CodingHud";
import { McpDrawer } from "./components/McpDrawer";
import { SettingsModal } from "./components/SettingsModal";
import { Sidebar } from "./components/Sidebar";
import { TunnelWizard } from "./components/TunnelWizard";
import { useAppStore } from "./stores/appStore";

export function App() {
  const init = useAppStore((s) => s.init);
  const activeOverlay = useAppStore((s) => s.activeOverlay);
  const setActiveOverlay = useAppStore((s) => s.setActiveOverlay);
  const hudOpen = useAppStore((s) => s.hudOpen);
  const setHudOpen = useAppStore((s) => s.setHudOpen);

  useEffect(() => {
    let cleanup: (() => void) | undefined;
    let cancelled = false;
    void init().then((fn) => {
      if (cancelled) {
        fn();
      } else {
        cleanup = fn;
      }
    });
    return () => {
      cancelled = true;
      cleanup?.();
    };
  }, [init]);

  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape" && activeOverlay !== "none") {
        setActiveOverlay("none");
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "i") {
        e.preventDefault();
        setHudOpen(!hudOpen);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeOverlay, hudOpen, setActiveOverlay, setHudOpen]);

  return (
    <div className="h-screen w-screen overflow-hidden flex bg-[var(--bg-ground)] text-[var(--ink-primary)]">
      <Sidebar />
      <ChatPane />
      <CodingHud />
      <McpDrawer />
      <TunnelWizard />
      <SettingsModal />
    </div>
  );
}

export default App;
