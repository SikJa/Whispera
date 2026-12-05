import { useEffect } from "react";

export type MonitorInfo = { index: number; name: string | null; x?: number; y?: number; width: number; height: number; primary?: boolean };

// Centered Carbon Matte picker where each card reflects the monitor's real orientation (landscape / portrait)
// and left-to-right desk order, while keeping generous readable proportions.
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

  const ordered = [...monitors].sort((a, b) => (a.x ?? a.index) - (b.x ?? b.index) || (a.y ?? 0) - (b.y ?? 0));

  const roleLabel = (m: MonitorInfo) => {
    if (m.primary) return "Monitor Principal";
    if (monitors.length === 2) return "Monitor Secundario";
    return `Monitor ${m.index + 1}`;
  };

  return (
    <div className="monitor-picker" role="group" aria-label="Elegir pantalla para grabar">
      <div className="monitor-stage">
        {ordered.map(m => {
          const shape = m.height > m.width ? "portrait" : m.width / Math.max(1, m.height) >= 2.05 ? "ultrawide" : "landscape";
          const orient = shape === "portrait" ? "Vertical" : "Horizontal";
          return (
            <button
              key={m.index}
              type="button"
              disabled={busy}
              className="monitor-tile"
              data-index={m.index}
              data-current={m.index === current}
              data-shape={shape}
              aria-label={`${roleLabel(m)}, ${m.width} × ${m.height}, ${orient}`}
              title={`${roleLabel(m)} (${m.width} × ${m.height} · ${orient})`}
              onClick={e => { if (e.detail === 0) onPick(m.index); }}
            >
              <div className="monitor-tile-head">
                <span className="monitor-key">{m.index + 1}</span>
                {m.index === current && <i className="monitor-current-dot" aria-hidden="true" />}
              </div>
              <div className="monitor-tile-meta">
                <span className="monitor-label">{roleLabel(m)}</span>
                <small className="monitor-res">{m.width} × {m.height}</small>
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
