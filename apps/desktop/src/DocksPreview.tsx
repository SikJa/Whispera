import { useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { CaptureIcon, ICON_SETS, type CaptureIconName, type IconSetId } from './capture-icons';
import './screen-recorder.css';
import './capture-line.css';

const toolItems: readonly [CaptureIconName, string][] = [
  ['pointer', 'Puntero'],
  ['pen', 'Lápiz'],
  ['line', 'Línea'],
  ['arrow', 'Flecha'],
  ['rectangle', 'Rectángulo'],
  ['highlight', 'Resaltador'],
  ['text', 'Texto'],
  ['blur', 'Difuminar'],
];

const swatchColors = ['#ff453a', '#ffd60a', '#30d158', '#0a84ff', '#ffffff'];

/**
 * Single continuous sculpted silhouette ("arco / oreja"):
 * - Horizontal: raised top arch seamlessly joined with concave fillets into a wider bottom tools bar.
 * - Vertical: side ear/arch seamlessly joined with concave fillets into a tall vertical tools bar.
 */
function ArchDock({
  top,
  bottom,
  vertical = false,
  zoom = 1,
}: {
  top: ReactNode;
  bottom: ReactNode;
  vertical?: boolean;
  zoom?: number;
}) {
  const topRef = useRef<HTMLDivElement>(null);
  const botRef = useRef<HTMLDivElement>(null);
  const [dims, setDims] = useState({ tw: 180, th: 36, bw: 420, bh: 44 });

  useLayoutEffect(() => {
    const measure = () => {
      const t = topRef.current;
      const b = botRef.current;
      if (!t || !b) return;
      setDims({
        tw: Math.ceil(t.offsetWidth),
        th: Math.ceil(t.offsetHeight),
        bw: Math.ceil(b.offsetWidth),
        bh: Math.ceil(b.offsetHeight),
      });
    };
    measure();
    const ro = new ResizeObserver(measure);
    if (topRef.current) ro.observe(topRef.current);
    if (botRef.current) ro.observe(botRef.current);
    return () => ro.disconnect();
  }, [top, bottom, vertical]);

  const { tw, th, bw, bh } = dims;
  const p = 1;
  let W: number;
  let H: number;
  let d: string;

  if (!vertical) {
    W = Math.max(bw, tw + 44);
    H = th + bh;
    const x0 = (W - tw) / 2;
    const x1 = x0 + tw;
    const rTop = 14;
    const rFillet = 13;
    const rBot = 15;
    d = [
      `M ${x0 + rTop} ${p}`,
      `L ${x1 - rTop} ${p}`,
      `Q ${x1} ${p} ${x1} ${rTop}`,
      `L ${x1} ${th - rFillet}`,
      `Q ${x1} ${th} ${x1 + rFillet} ${th}`,
      `L ${W - rBot} ${th}`,
      `Q ${W - p} ${th} ${W - p} ${th + rBot}`,
      `L ${W - p} ${H - rBot}`,
      `Q ${W - p} ${H - p} ${W - rBot} ${H - p}`,
      `L ${rBot} ${H - p}`,
      `Q ${p} ${H - p} ${p} ${H - rBot}`,
      `L ${p} ${th + rBot}`,
      `Q ${p} ${th} ${rBot} ${th}`,
      `L ${x0 - rFillet} ${th}`,
      `Q ${x0} ${th} ${x0} ${th - rFillet}`,
      `L ${x0} ${rTop}`,
      `Q ${x0} ${p} ${x0 + rTop} ${p}`,
      'Z',
    ].join(' ');
  } else {
    // Vertical: tall tools bar on the left, side arch ("oreja") protruding to the right
    W = bw + tw;
    H = Math.max(bh, th + 48);
    const y0 = (H - th) / 2;
    const y1 = y0 + th;
    const rSide = 14;
    const rFillet = 13;
    const rMain = 15;
    d = [
      `M ${rMain} ${p}`,
      `L ${bw - rMain} ${p}`,
      `Q ${bw} ${p} ${bw} ${rMain}`,
      `L ${bw} ${y0 - rFillet}`,
      `Q ${bw} ${y0} ${bw + rFillet} ${y0}`,
      `L ${W - rSide} ${y0}`,
      `Q ${W - p} ${y0} ${W - p} ${y0 + rSide}`,
      `L ${W - p} ${y1 - rSide}`,
      `Q ${W - p} ${y1} ${W - rSide} ${y1}`,
      `L ${bw + rFillet} ${y1}`,
      `Q ${bw} ${y1} ${bw} ${y1 + rFillet}`,
      `L ${bw} ${H - rMain}`,
      `Q ${bw} ${H - p} ${bw - rMain} ${H - p}`,
      `L ${rMain} ${H - p}`,
      `Q ${p} ${H - p} ${p} ${H - rMain}`,
      `L ${p} ${rMain}`,
      `Q ${p} ${p} ${rMain} ${p}`,
      'Z',
    ].join(' ');
  }

  return (
    <div style={{ position: 'relative', width: W, height: H, zoom, userSelect: 'none' }}>
      <svg
        width={W}
        height={H}
        viewBox={`0 0 ${W} ${H}`}
        style={{
          position: 'absolute',
          inset: 0,
          filter: 'drop-shadow(0 14px 28px rgba(0, 0, 0, 0.52))',
          pointerEvents: 'none',
        }}
      >
        <defs>
          <linearGradient id="arch-glass-fill" x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="rgba(34, 34, 42, 0.90)" />
            <stop offset="100%" stopColor="rgba(18, 18, 24, 0.92)" />
          </linearGradient>
        </defs>
        <path
          d={d}
          fill="url(#arch-glass-fill)"
          stroke="rgba(255, 255, 255, 0.18)"
          strokeWidth="1.2"
        />
      </svg>

      {/* Arch / Ear (top in horizontal, right side in vertical) */}
      <div
        ref={topRef}
        style={
          !vertical
            ? {
                position: 'absolute',
                top: 0,
                left: '50%',
                transform: 'translateX(-50%)',
                display: 'inline-flex',
                alignItems: 'center',
                gap: 4,
                padding: '5px 9px 3px',
                whiteSpace: 'nowrap',
              }
            : {
                position: 'absolute',
                right: 0,
                top: '50%',
                transform: 'translateY(-50%)',
                display: 'inline-flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: 4,
                padding: '9px 6px 9px 3px',
                whiteSpace: 'nowrap',
              }
        }
      >
        {top}
      </div>

      {/* Main tools bar (bottom in horizontal, left in vertical) */}
      <div
        ref={botRef}
        style={
          !vertical
            ? {
                position: 'absolute',
                bottom: 0,
                left: '50%',
                transform: 'translateX(-50%)',
                display: 'inline-flex',
                alignItems: 'center',
                gap: 3,
                padding: '6px 8px',
                whiteSpace: 'nowrap',
              }
            : {
                position: 'absolute',
                left: 0,
                top: '50%',
                transform: 'translateY(-50%)',
                display: 'inline-flex',
                flexDirection: 'column',
                alignItems: 'center',
                gap: 3,
                padding: '8px 6px',
                whiteSpace: 'nowrap',
              }
        }
      >
        {bottom}
      </div>
    </div>
  );
}

export default function DocksPreview() {
  const [iconSet, setIconSet] = useState<IconSetId>('duotone');
  const [vertical, setVertical] = useState(false);
  const [tool, setTool] = useState<CaptureIconName>('pen');
  const [paused, setPaused] = useState(false);
  const [copied, setCopied] = useState(false);
  const [color, setColor] = useState('#ff453a');
  const [width, setWidth] = useState(3);
  const [zoom, setZoom] = useState(1);

  const cycleColor = () => setColor(swatchColors[(swatchColors.indexOf(color) + 1) % swatchColors.length]);
  const cycleWidth = () => {
    const widths = [2, 3, 5, 8];
    setWidth(widths[(widths.indexOf(width) + 1) % widths.length]);
  };
  const triggerCopy = () => {
    setCopied(true);
    setTimeout(() => setCopied(false), 1200);
  };

  const btnStyle = (active = false): React.CSSProperties => ({
    width: 32,
    height: 32,
    border: 0,
    borderRadius: 10,
    display: 'inline-flex',
    alignItems: 'center',
    justifyContent: 'center',
    background: active ? 'rgba(255, 255, 255, 0.20)' : 'transparent',
    color: active ? '#ffffff' : 'rgba(240, 240, 248, 0.78)',
    cursor: 'pointer',
    transition: 'background-color 140ms ease, color 140ms ease, transform 120ms ease',
  });

  // Refined Studio Duotone Stop button (no harsh neon brick)
  const stopBtnStyle: React.CSSProperties = {
    width: 26,
    height: 26,
    borderRadius: 8,
    border: '1px solid rgba(255, 69, 58, 0.52)',
    background: 'rgba(255, 69, 58, 0.22)',
    color: '#ff5b52',
    display: 'inline-flex',
    alignItems: 'center',
    justifyContent: 'center',
    cursor: 'pointer',
    boxShadow: 'inset 0 1px 0 rgba(255, 160, 150, 0.18)',
  };

  const toolsRow = (
    <>
      {toolItems.map(([name, label]) => (
        <button key={name} title={label} aria-label={label} style={btnStyle(tool === name)} onClick={() => setTool(name)}>
          <CaptureIcon set={iconSet} name={name} size={17} />
        </button>
      ))}
      <button title="Deshacer" aria-label="Deshacer" style={btnStyle()}>
        <CaptureIcon set={iconSet} name="undo" size={16} />
      </button>
      <button title="Color (clic para probar)" aria-label="Color" style={btnStyle()} onClick={cycleColor}>
        <i className="capture-line-swatch" style={{ background: color }} />
      </button>
      <button title={`Grosor ${width}px (clic para probar)`} aria-label="Grosor" style={btnStyle()} onClick={cycleWidth}>
        <i className="capture-line-width-dot" style={{ width: 4 + width, height: 4 + width }} />
      </button>
    </>
  );

  const videoArchContent = (
    <>
      <span
        style={{
          display: 'inline-flex',
          flexDirection: vertical ? 'column' : 'row',
          alignItems: 'center',
          gap: vertical ? 4 : 6,
          padding: vertical ? '4px 2px' : '0 6px 0 4px',
          fontSize: vertical ? 10.5 : 12.5,
          fontWeight: 600,
          fontVariantNumeric: 'tabular-nums',
        }}
      >
        <i style={{ width: 7, height: 7, borderRadius: 2, background: paused ? '#ffd60a' : '#ff453a', display: 'block' }} />
        01:34
      </span>
      <button title={paused ? 'Reanudar' : 'Pausar'} style={{ ...btnStyle(), width: 26, height: 26 }} onClick={() => setPaused(p => !p)}>
        <span className="t-icon-swap" data-state={paused ? 'b' : 'a'}>
          <span className="t-icon" data-icon="a"><CaptureIcon set={iconSet} name="pause" size={15} /></span>
          <span className="t-icon" data-icon="b"><CaptureIcon set={iconSet} name="play" size={15} /></span>
        </span>
      </button>
      <button title="Parar y guardar" style={stopBtnStyle}>
        <CaptureIcon set={iconSet} name="stop" size={11} />
      </button>
      <button title="Reiniciar / Regrabar" style={{ ...btnStyle(), width: 26, height: 26 }}>
        <CaptureIcon set={iconSet} name="restart" size={15} />
      </button>
      <button title="Capturar foto" style={{ ...btnStyle(), width: 26, height: 26 }}>
        <CaptureIcon set={iconSet} name="camera" size={15} />
      </button>
      <button title="Cancelar" style={{ ...btnStyle(), width: 26, height: 26 }}>
        <CaptureIcon set={iconSet} name="close" size={15} />
      </button>
    </>
  );

  const captureArchContent = (
    <button
      onClick={triggerCopy}
      title="Copiar captura"
      style={{
        height: vertical ? 34 : 28,
        padding: vertical ? '0 8px' : '0 16px',
        borderRadius: 9,
        border: 0,
        display: 'inline-flex',
        alignItems: 'center',
        gap: 6,
        fontSize: 12.5,
        fontWeight: 600,
        cursor: 'pointer',
        background: copied ? '#30d158' : 'rgba(255,255,255,0.94)',
        color: copied ? '#08180c' : '#141416',
        transition: 'background-color 160ms ease, transform 140ms ease',
        transform: copied ? 'scale(1.04)' : 'scale(1)',
      }}
    >
      <span className="t-icon-swap" data-state={copied ? 'b' : 'a'}>
        <span className="t-icon" data-icon="a"><CaptureIcon set={iconSet} name="copy" size={14} /></span>
        <span className="t-icon" data-icon="b"><CaptureIcon set={iconSet} name="check" size={14} /></span>
      </span>
      {!vertical && <span>{copied ? 'Copiado' : 'Copiar'}</span>}
    </button>
  );

  return (
    <div style={{
      minHeight: '100dvh',
      padding: '28px 32px 48px',
      color: '#f5f5f7',
      fontFamily: '"Instrument Sans Variable", "Segoe UI", sans-serif',
      background: 'radial-gradient(circle at 20% 15%, #2f234a 0%, #161522 50%, #0d0e13 100%)',
      display: 'flex',
      flexDirection: 'column',
      gap: 24,
    }}>
      <header style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 14 }}>
        <div>
          <h1 style={{ margin: 0, fontSize: 20, fontWeight: 600 }}>Dock con arco ("oreja") · Studio Duotone</h1>
          <p style={{ margin: '4px 0 0', fontSize: 12.5, color: 'rgba(235,235,245,0.62)' }}>
            Botón de Stop en estilo Duotone refinado + vista Horizontal y Vertical.
          </p>
        </div>
        <div style={{ display: 'flex', alignItems: 'center', gap: 10, flexWrap: 'wrap' }}>
          <button
            onClick={() => setVertical(false)}
            style={{
              padding: '7px 14px', borderRadius: 10, cursor: 'pointer', fontSize: 12.5, fontWeight: 550,
              border: !vertical ? '1px solid #0a84ff' : '1px solid rgba(255,255,255,0.14)',
              background: !vertical ? 'rgba(10,132,255,0.22)' : 'rgba(255,255,255,0.06)',
              color: '#fff',
            }}
          >
            Horizontal
          </button>
          <button
            onClick={() => setVertical(true)}
            style={{
              padding: '7px 14px', borderRadius: 10, cursor: 'pointer', fontSize: 12.5, fontWeight: 550,
              border: vertical ? '1px solid #0a84ff' : '1px solid rgba(255,255,255,0.14)',
              background: vertical ? 'rgba(10,132,255,0.22)' : 'rgba(255,255,255,0.06)',
              color: '#fff',
            }}
          >
            Vertical
          </button>
          <label style={{ display: 'inline-flex', alignItems: 'center', gap: 8, fontSize: 12, color: 'rgba(235,235,245,0.72)' }}>
            {Math.round(zoom * 100)}%
            <input type="range" min="0.85" max="1.25" step="0.05" value={zoom} onChange={e => setZoom(Number(e.target.value))} />
          </label>
        </div>
      </header>

      {/* Compact icon set bar */}
      <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap' }}>
        {ICON_SETS.map(s => (
          <button
            key={s.id}
            onClick={() => setIconSet(s.id)}
            style={{
              padding: '6px 12px', borderRadius: 9, cursor: 'pointer', fontSize: 12, fontWeight: 550,
              border: iconSet === s.id ? '1px solid #0a84ff' : '1px solid rgba(255,255,255,0.12)',
              background: iconSet === s.id ? 'rgba(10,132,255,0.18)' : 'rgba(255,255,255,0.04)',
              color: '#f5f5f7',
            }}
          >
            {s.name}
          </button>
        ))}
      </div>

      <div style={{ display: 'grid', gridTemplateColumns: vertical ? 'repeat(auto-fit, minmax(260px, 1fr))' : '1fr', gap: 22 }}>
        <section style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <strong style={{ fontSize: 13.5 }}>1. Modo Grabar Video ({vertical ? 'Vertical' : 'Horizontal'})</strong>
          <div style={{
            padding: '28px 20px',
            borderRadius: 18,
            background: 'linear-gradient(135deg, rgba(255,255,255,0.05), rgba(255,255,255,0.015))',
            border: '1px solid rgba(255,255,255,0.09)',
            display: 'flex',
            justifyContent: 'center',
            alignItems: 'center',
          }}>
            <ArchDock zoom={zoom} vertical={vertical} top={videoArchContent} bottom={toolsRow} />
          </div>
        </section>

        <section style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
          <strong style={{ fontSize: 13.5 }}>2. Modo Captura de Imagen ({vertical ? 'Vertical' : 'Horizontal'})</strong>
          <div style={{
            padding: '28px 20px',
            borderRadius: 18,
            background: 'linear-gradient(135deg, rgba(255,255,255,0.05), rgba(255,255,255,0.015))',
            border: '1px solid rgba(255,255,255,0.09)',
            display: 'flex',
            justifyContent: 'center',
            alignItems: 'center',
          }}>
            <ArchDock zoom={zoom} vertical={vertical} top={captureArchContent} bottom={toolsRow} />
          </div>
        </section>
      </div>
    </div>
  );
}
