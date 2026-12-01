import { useEffect } from "react";
import { ChatPane } from "./components/ChatPane";
import { CodingHud } from "./components/CodingHud";
import { McpDrawer } from "./components/McpDrawer";
import { ResizeHandle } from "./components/ResizeHandle";
import { SettingsModal } from "./components/SettingsModal";
import { Sidebar } from "./components/Sidebar";
import { TunnelWizard } from "./components/TunnelWizard";
import { useAppStore } from "./stores/appStore";

export function App() {
  const init = useAppStore((s) => s.init);
  const activeOverlay = useAppStore((s) => s.activeOverlay);
  const setActiveOverlay = useAppStore((s) => s.setActiveOverlay);
  const sidebarOpen = useAppStore((s) => s.sidebarOpen);
  const sidebarWidth = useAppStore((s) => s.sidebarWidth);
  const setSidebarOpen = useAppStore((s) => s.setSidebarOpen);
  const setSidebarWidth = useAppStore((s) => s.setSidebarWidth);
  const hudOpen = useAppStore((s) => s.hudOpen);
  const hudWidth = useAppStore((s) => s.hudWidth);
  const setHudOpen = useAppStore((s) => s.setHudOpen);
  const setHudWidth = useAppStore((s) => s.setHudWidth);
  const timeline = useAppStore((s) => s.timeline);
  const ptyStreams = useAppStore((s) => s.ptyStreams);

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
      } else if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "b") {
        e.preventDefault();
        setSidebarOpen(!sidebarOpen);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [activeOverlay, hudOpen, sidebarOpen, setActiveOverlay, setHudOpen, setSidebarOpen]);

  const anyRunning =
    timeline.some((t) => t.status === "running") ||
    Object.values(ptyStreams).some((p) => p.status === "running");

  return (
    <div className="h-screen w-screen overflow-hidden flex bg-[var(--bg-ground)] text-[var(--ink-primary)] relative">
      {sidebarOpen && (
        <div
          onClick={() => setSidebarOpen(false)}
          className="md:hidden fixed inset-0 z-20 bg-[#05050699]"
        />
      )}
      <Sidebar />
      {sidebarOpen && (
        <ResizeHandle
          className="hidden md:flex"
          onResize={(dx) => setSidebarWidth(sidebarWidth + dx)}
          onReset={() => setSidebarWidth(248)}
        />
      )}

      <ChatPane />

      {hudOpen && (
        <div
          onClick={() => setHudOpen(false)}
          className="lg:hidden fixed inset-0 z-20 bg-[#05050699]"
        />
      )}
      {hudOpen && (
        <ResizeHandle
          className="hidden lg:flex"
          accentActive={anyRunning}
          onResize={(dx) => setHudWidth(hudWidth - dx)}
          onReset={() => setHudWidth(380)}
        />
      )}
      <CodingHud />

      <McpDrawer />
      <TunnelWizard />
      <SettingsModal />
    </div>
  );
}

export default App;
