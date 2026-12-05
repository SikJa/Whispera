import { useEffect } from "react";

export type MonitorInfo = { index: number; name: string | null; x?: number; y?: number; width: number; height: number; primary?: boolean };

const MAP_WIDTH = 440, MAP_HEIGHT = 176, GAP = 10;

// Centered proportional monitor picker with clear Primary/Secondary labels.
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
  const positioned = monitors.every(m => m.x !== undefined && m.y !== undefined);
  let cursor = 0;
  monitors = positioned ? monitors : monitors.map(m => { const next = { ...m, x: cursor, y: 0 }; cursor += m.width; return next; });
  const left = Math.min(...monitors.map(m => m.x ?? 0)), top = Math.min(...monitors.map(m => m.y ?? 0));
  const right = Math.max(...monitors.map(m => (m.x ?? 0) + m.width)), bottom = Math.max(...monitors.map(m => (m.y ?? 0) + m.height));
  const scale = Math.min(MAP_WIDTH / (right - left), MAP_HEIGHT / (bottom - top));
  const width = (right - left) * scale, height = (bottom - top) * scale;
  const roleLabel = (m: MonitorInfo) => {
    if (m.primary) return "Monitor Principal";
    if (monitors.length === 2) return "Monitor Secundario";
    return `Monitor ${m.index + 1}`;
  };
  return <div className="monitor-picker" role="group" aria-label="Elegir pantalla para grabar">
    <div className="monitor-picker-title">Elegí una pantalla o arrastrá un área</div>
    <div className="monitor-map" style={{ width, height }}>
      {monitors.map(m => {
        const tile = { left: ((m.x ?? 0) - left) * scale + GAP / 2, top: ((m.y ?? 0) - top) * scale + GAP / 2, width: m.width * scale - GAP, height: m.height * scale - GAP };
        const narrow = tile.width < 115;
        return <button key={m.index} disabled={busy} className="monitor-tile" data-index={m.index} data-current={m.index === current} data-narrow={narrow} style={tile}
          aria-label={`${roleLabel(m)}, ${m.width} × ${m.height}`} title={`${roleLabel(m)} (${m.width} × ${m.height})`} onClick={e => { if (e.detail === 0) onPick(m.index); }}>
          <b className="monitor-number">{m.index + 1}</b>
          <span className="monitor-label">{roleLabel(m)}</span>
          <small className="monitor-res">{m.width} × {m.height}</small>
          {m.index === current && <i className="monitor-current-dot" aria-hidden="true" />}
        </button>;
      })}
    </div>
  </div>;
}
