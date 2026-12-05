import { useEffect } from "react";
import { Monitor, Smartphone } from "lucide-react";

export type MonitorInfo = { index: number; name: string | null; x?: number; y?: number; width: number; height: number; primary?: boolean };

// Centered Carbon Matte symmetrical card picker (Opción A) with Principal/Secundario labels and orientation icons.
export default function MonitorPicker({ monitors, current, busy, onPick }: { monitors: MonitorInfo[]; current: number | null; busy: boolean; onPick: (index: number) => void }) {
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (busy || e.ctrlKey || e.metaKey || e.altKey) return;
      const index = Number(e.key) - 1;
      if (Number.isInteger(index) && monitors.some(m => m.index === index)) { e.preventDefault(); onPick(index); }
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  }, [busy, monitors, onPick]);

  if (!monitors.length) return null;

  const roleLabel = (m: MonitorInfo) => {
    if (m.primary) return "Monitor Principal";
    if (monitors.length === 2) return "Monitor Secundario";
    return `Monitor ${m.index + 1}`;
  };

  return (
    <div className="monitor-picker" role="group" aria-label="Elegir pantalla para grabar">
      <div className="monitor-grid" data-count={monitors.length}>
        {monitors.map(m => {
          const vertical = m.height > m.width;
          const Icon = vertical ? Smartphone : Monitor;
          const orient = vertical ? "Vertical" : "Horizontal";
          return (
            <button
              key={m.index}
              type="button"
              disabled={busy}
              className="monitor-tile"
              data-index={m.index}
              data-current={m.index === current}
              aria-label={`${roleLabel(m)}, ${m.width} × ${m.height}, ${orient}`}
              title={`${roleLabel(m)} (${m.width} × ${m.height} · ${orient})`}
              onClick={e => { if (e.detail === 0) onPick(m.index); }}
            >
              <div className="monitor-tile-head">
                <Icon className="monitor-tile-icon" size={20} strokeWidth={1.7} aria-hidden="true" />
                <span className="monitor-key">{m.index + 1}</span>
              </div>
              <div className="monitor-tile-meta">
                <span className="monitor-label">{roleLabel(m)}</span>
                <small className="monitor-res">{m.width} × {m.height} · {orient}</small>
              </div>
            </button>
          );
        })}
      </div>
      <div className="monitor-picker-foot">
        <span>O arrastrá en cualquier parte para área libre</span>
        <kbd>Esc</kbd>
      </div>
    </div>
  );
}
