import { useRef, type PointerEvent as ReactPointerEvent } from "react";

interface ResizeHandleProps {
  onResize: (deltaX: number) => void;
  onReset: () => void;
  accentActive?: boolean;
  className?: string;
}

export function ResizeHandle({
  onResize,
  onReset,
  accentActive = false,
  className = "",
}: ResizeHandleProps) {
  const lastXRef = useRef(0);

  const handlePointerDown = (e: ReactPointerEvent<HTMLDivElement>) => {
    e.preventDefault();
    lastXRef.current = e.clientX;
    document.body.style.userSelect = "none";
    document.body.style.cursor = "col-resize";

    const onMove = (ev: PointerEvent) => {
      const dx = ev.clientX - lastXRef.current;
      lastXRef.current = ev.clientX;
      if (dx !== 0) onResize(dx);
    };

    const onUp = () => {
      document.body.style.userSelect = "";
      document.body.style.cursor = "";
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onUp);
    };

    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onUp);
  };

  return (
    <div
      role="separator"
      aria-orientation="vertical"
      onPointerDown={handlePointerDown}
      onDoubleClick={onReset}
      title="Drag to resize · Double-click to reset"
      className={`group w-1.5 shrink-0 h-full cursor-col-resize flex justify-center select-none z-10 ${className}`}
    >
      <div
        className={`w-px h-full transition-colors ${
          accentActive
            ? "airlock-line-active"
            : "bg-white/[0.06] group-hover:bg-white/30"
        }`}
      />
    </div>
  );
}
