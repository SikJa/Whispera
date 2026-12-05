import { useEffect, useRef, useState } from 'react';
import {
  ArrowUpRight, Camera, Check, ChevronLeft, ChevronRight, Copy, GripVertical,
  Highlighter, Minus, MoreHorizontal, MousePointer2, Pause, Pencil, Play,
  Redo2, RotateCcw, Square, SquareDashed, Type, Undo2, X,
} from 'lucide-react';
import MonitorPicker, { type MonitorInfo } from './MonitorPicker';
import CaptureFrame from './CaptureFrame';
import { TEXT_FONTS, fontSpec, type FontId } from './screen-annotations';
import './screen-recorder.css';
import './capture-line.css';

const demoTools = [
  ['pointer', MousePointer2, 'Puntero'],
  ['pen', Pencil, 'Lápiz'],
  ['line', Minus, 'Línea'],
  ['arrow', ArrowUpRight, 'Flecha'],
  ['rectangle', Square, 'Formas'],
  ['highlight', Highlighter, 'Resaltador'],
  ['text', Type, 'Texto'],
  ['blur', SquareDashed, 'Difuminar'],
] as const;

const demoMonitors: MonitorInfo[] = [
  { index: 0, name: 'Monitor Principal', x: 0, y: 0, width: 2560, height: 1440, primary: true },
  { index: 1, name: 'Monitor Vertical', x: 2560, y: -320, width: 1080, height: 1920, primary: false },
];

export default function DocksPreview() {
  const [tab, setTab] = useState<'docks' | 'selector'>('docks');
  const [tool, setTool] = useState<string>('pen');
  const [horizontal, setHorizontal] = useState(false);
  const [paused, setPaused] = useState(false);
  const [compactHud, setCompactHud] = useState(false);
  const [copied, setCopied] = useState(false);
  const [zoom, setZoom] = useState(1);
  const [font, setFont] = useState<FontId>('sans');
  const [sampleText, setSampleText] = useState('Whispera Texto');

  // Interactive selector + 1.5s countdown sandbox
  const [selKind, setSelKind] = useState<'video' | 'image'>('video');
  const [selOrigin, setSelOrigin] = useState<{ x: number; y: number }>();
  const [selEnd, setSelEnd] = useState<{ x: number; y: number }>();
  const [pickedMsg, setPickedMsg] = useState('');
  const [countdown, setCountdown] = useState<number | null>(null);
  const countdownTimer = useRef<ReturnType<typeof setTimeout> | undefined>(undefined);
  const anchorRef = useRef<{ x: number; y: number } | undefined>(undefined);
  const stageRef = useRef<HTMLDivElement>(null);

  useEffect(() => () => clearTimeout(countdownTimer.current), []);

  const triggerCountdown = (doneMsg: string) => {
    clearTimeout(countdownTimer.current);
    setCountdown(3);
    let step = 3;
    const tick = () => {
      step -= 1;
      if (step > 0) {
        setCountdown(step);
        countdownTimer.current = setTimeout(tick, 500);
      } else {
        setCountdown(null);
        setPickedMsg(doneMsg);
      }
    };
    countdownTimer.current = setTimeout(tick, 500);
  };

  const triggerCopy = () => {
    setCopied(true);
    setTimeout(() => setCopied(false), 1200);
  };

  const selRect = selOrigin && selEnd ? {
    x: Math.min(selOrigin.x, selEnd.x),
    y: Math.min(selOrigin.y, selEnd.y),
    width: Math.abs(selEnd.x - selOrigin.x),
    height: Math.abs(selEnd.y - selOrigin.y),
  } : undefined;
  const draggingArea = !!(selRect && (selRect.width > 5 || selRect.height > 5));

  const relPoint = (e: React.PointerEvent<HTMLDivElement>) => {
    const b = stageRef.current!.getBoundingClientRect();
    return {
      x: Math.max(0, Math.min(b.width, e.clientX - b.left)),
      y: Math.max(0, Math.min(b.height, e.clientY - b.top)),
    };
  };

  return (
    <div style={{
      minHeight: '100dvh',
      padding: '28px 36px',
      color: '#f5f5f7',
      fontFamily: '"Instrument Sans Variable", "Segoe UI", sans-serif',
      background: 'radial-gradient(circle at 20% 20%, #3a2354 0%, #1b1625 45%, #0e1014 100%)',
      display: 'flex',
      flexDirection: 'column',
      gap: 24,
    }}>
      <header style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 16 }}>
        <div>
          <h1 style={{ margin: 0, fontSize: 20, fontWeight: 600 }}>Vista previa · Whispera Liquid Glass</h1>
          <p style={{ margin: '4px 0 0', fontSize: 12.5, color: 'rgba(235,235,245,0.62)' }}>
            Docks compactos sin separadores, radios concéntricos, ícono generado, selector minimalista y contador 3·2·1 en 1.5s.
          </p>
        </div>
        <div style={{ display: 'flex', gap: 8 }}>
          <button
            onClick={() => setTab('docks')}
            style={{
              padding: '7px 14px', borderRadius: 10, cursor: 'pointer', fontSize: 12.5, fontWeight: 550,
              border: tab === 'docks' ? '1px solid rgba(10,132,255,0.8)' : '1px solid rgba(255,255,255,0.14)',
              background: tab === 'docks' ? 'rgba(10,132,255,0.24)' : 'rgba(255,255,255,0.06)',
              color: '#fff',
            }}
          >
            Docks e ícono
          </button>
          <button
            onClick={() => setTab('selector')}
            style={{
              padding: '7px 14px', borderRadius: 10, cursor: 'pointer', fontSize: 12.5, fontWeight: 550,
              border: tab === 'selector' ? '1px solid rgba(10,132,255,0.8)' : '1px solid rgba(255,255,255,0.14)',
              background: tab === 'selector' ? 'rgba(10,132,255,0.24)' : 'rgba(255,255,255,0.06)',
              color: '#fff',
            }}
          >
            Selector y contador
          </button>
        </div>
      </header>

      {tab === 'selector' ? (
        <section style={{ display: 'flex', flexDirection: 'column', gap: 12, flex: 1 }}>
          <div style={{ display: 'flex', alignItems: 'center', justifyContent: 'space-between', flexWrap: 'wrap', gap: 10 }}>
            <div style={{ display: 'flex', gap: 8 }}>
              <button
                onClick={() => { setSelKind('video'); setSelOrigin(undefined); setSelEnd(undefined); setPickedMsg(''); }}
                style={{
                  padding: '6px 12px', borderRadius: 8, cursor: 'pointer', fontSize: 12,
                  border: selKind === 'video' ? '1px solid rgba(255,255,255,0.35)' : '1px solid rgba(255,255,255,0.12)',
                  background: selKind === 'video' ? 'rgba(255,255,255,0.16)' : 'rgba(255,255,255,0.05)', color: '#fff',
                }}
              >
                Modo Video
              </button>
              <button
                onClick={() => { setSelKind('image'); setSelOrigin(undefined); setSelEnd(undefined); setPickedMsg(''); }}
                style={{
                  padding: '6px 12px', borderRadius: 8, cursor: 'pointer', fontSize: 12,
                  border: selKind === 'image' ? '1px solid rgba(255,255,255,0.35)' : '1px solid rgba(255,255,255,0.12)',
                  background: selKind === 'image' ? 'rgba(255,255,255,0.16)' : 'rgba(255,255,255,0.05)', color: '#fff',
                }}
              >
                Modo Captura
              </button>
              <button
                onClick={() => triggerCountdown('Grabación iniciada (3·2·1 en 1.5s).')}
                style={{
                  padding: '6px 12px', borderRadius: 8, cursor: 'pointer', fontSize: 12,
                  border: '1px solid rgba(10,132,255,0.5)',
                  background: 'rgba(10,132,255,0.18)', color: '#fff',
                }}
              >
                Probar contador (1.5s)
              </button>
            </div>
            <span style={{ fontSize: 12, color: 'rgba(235,235,245,0.68)' }}>
              {pickedMsg || 'Hacé clic en una pantalla (1 o 2) o arrastrá un área para ver el contador.'}
            </span>
          </div>

          <div
            ref={stageRef}
            style={{
              position: 'relative',
              height: 520,
              borderRadius: 18,
              overflow: 'hidden',
              cursor: 'crosshair',
              userSelect: 'none',
              border: '1px solid rgba(255,255,255,0.14)',
              background: 'linear-gradient(135deg, #1b2845 0%, #274060 35%, #3b2667 70%, #161822 100%)',
              boxShadow: '0 24px 60px rgba(0,0,0,0.45)',
            }}
            onPointerDown={(e) => {
              if (e.button !== 0 || countdown !== null) return;
              const target = e.target as HTMLElement;
              const tile = target.closest<HTMLElement>('.monitor-tile');
              if (tile) {
                triggerCountdown(`Grabando pantalla ${Number(tile.dataset.index) + 1}.`);
                return;
              }
              e.currentTarget.setPointerCapture(e.pointerId);
              const pt = relPoint(e);
              anchorRef.current = pt;
              setSelOrigin(pt);
              setSelEnd(pt);
              setPickedMsg('');
            }}
            onPointerMove={(e) => {
              if (!anchorRef.current) return;
              setSelEnd(relPoint(e));
            }}
            onPointerUp={(e) => {
              if (!anchorRef.current) return;
              const endPt = relPoint(e);
              const startPt = anchorRef.current;
              anchorRef.current = undefined;
              const w = Math.round(Math.abs(endPt.x - startPt.x));
              const h = Math.round(Math.abs(endPt.y - startPt.y));
              if (w >= 16 && h >= 16) {
                if (selKind === 'video') {
                  triggerCountdown(`Grabando área ${w} × ${h} px.`);
                } else {
                  setPickedMsg(`Captura lista: ${w} × ${h} px`);
                }
              } else {
                setSelOrigin(undefined);
                setSelEnd(undefined);
              }
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              clearTimeout(countdownTimer.current);
              setCountdown(null);
              anchorRef.current = undefined;
              setSelOrigin(undefined);
              setSelEnd(undefined);
              setPickedMsg('Cancelado.');
            }}
          >
            <div style={{ position: 'absolute', inset: 28, display: 'grid', gridTemplateColumns: '1.2fr 1fr', gap: 20, opacity: 0.55, pointerEvents: 'none' }}>
              <div style={{ borderRadius: 14, background: 'rgba(15,17,24,0.85)', border: '1px solid rgba(255,255,255,0.1)', padding: 18 }}>
                <div style={{ display: 'flex', gap: 6, marginBottom: 14 }}>
                  <span style={{ width: 10, height: 10, borderRadius: '50%', background: '#ff5f56' }} />
                  <span style={{ width: 10, height: 10, borderRadius: '50%', background: '#ffbd2e' }} />
                  <span style={{ width: 10, height: 10, borderRadius: '50%', background: '#27c93f' }} />
                </div>
                <div style={{ height: 12, width: '48%', borderRadius: 6, background: 'rgba(255,255,255,0.14)', marginBottom: 10 }} />
                <div style={{ height: 10, width: '78%', borderRadius: 6, background: 'rgba(255,255,255,0.08)', marginBottom: 8 }} />
                <div style={{ height: 10, width: '64%', borderRadius: 6, background: 'rgba(255,255,255,0.08)' }} />
              </div>
              <div style={{ borderRadius: 14, background: 'rgba(24,20,38,0.82)', border: '1px solid rgba(255,255,255,0.1)', padding: 18 }}>
                <div style={{ height: 12, width: '40%', borderRadius: 6, background: 'rgba(10,132,255,0.35)', marginBottom: 12 }} />
                <div style={{ height: 90, borderRadius: 10, background: 'rgba(255,255,255,0.06)' }} />
              </div>
            </div>

            {countdown !== null && (
              <div className="screen-countdown-backdrop" onClick={() => { clearTimeout(countdownTimer.current); setCountdown(null); setPickedMsg('Contador cancelado.'); }}>
                <div className="screen-countdown-card" aria-live="assertive">
                  <span key={countdown} className="screen-countdown-num">{countdown}</span>
                  <small>Esc</small>
                </div>
              </div>
            )}

            {countdown === null && selKind === 'video' && !draggingArea && (
              <MonitorPicker
                monitors={demoMonitors}
                current={0}
                busy={false}
                onPick={(idx) => triggerCountdown(`Grabando pantalla ${idx + 1}.`)}
              />
            )}

            {selRect && (
              <CaptureFrame
                className="screen-selection-rect"
                image={selKind === 'image'}
                dragging={true}
                width={selRect.width}
                height={selRect.height}
                color="#0a84ff"
                style={{ left: selRect.x, top: selRect.y }}
              >
                {selRect.width >= 8 && selRect.height >= 8 && (
                  <div className="screen-selection-badge" style={{ top: selRect.y >= 34 ? -32 : 8, left: 8 }}>
                    {selKind === 'image' ? 'Captura' : 'Área'} · {Math.round(selRect.width)} × {Math.round(selRect.height)}
                  </div>
                )}
              </CaptureFrame>
            )}

            {countdown === null && (
              <div className="screen-selection-help" data-dragging={draggingArea} role="status">
                <span>{selKind === 'image' ? 'Arrastrá para capturar' : 'Arrastrá para área'}</span>
                <kbd>Ctrl+A</kbd>
                <kbd>Esc</kbd>
              </div>
            )}
          </div>
        </section>
      ) : (
        <>
          <div style={{ display: 'flex', gap: 8, flexWrap: 'wrap', alignItems: 'center' }}>
            <button
              onClick={() => setHorizontal(h => !h)}
              style={{ padding: '6px 12px', borderRadius: 9, border: '1px solid rgba(255,255,255,0.16)', background: 'rgba(255,255,255,0.08)', color: '#fff', cursor: 'pointer', fontSize: 12 }}
            >
              Toolbar: {horizontal ? 'Horizontal' : 'Vertical'}
            </button>
            <button
              onClick={() => setPaused(p => !p)}
              style={{ padding: '6px 12px', borderRadius: 9, border: '1px solid rgba(255,255,255,0.16)', background: 'rgba(255,255,255,0.08)', color: '#fff', cursor: 'pointer', fontSize: 12 }}
            >
              Video: {paused ? 'En pausa' : 'Grabando'}
            </button>
            <label style={{ display: 'inline-flex', alignItems: 'center', gap: 8, fontSize: 12, color: 'rgba(235,235,245,0.72)', marginLeft: 8 }}>
              Escala: {Math.round(zoom * 100)}%
              <input type="range" min="0.8" max="1.3" step="0.05" value={zoom} onChange={e => setZoom(Number(e.target.value))} />
            </label>
          </div>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(300px, 1fr))', gap: 32, alignItems: 'start' }}>
            <section style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
              <span style={{ fontSize: 12, color: 'rgba(235,235,245,0.6)', fontWeight: 550 }}>1. Barra de herramientas (compacta, sin rayas, Liquid Glass)</span>
              <div style={{ position: 'relative', minHeight: horizontal ? 72 : 420, padding: 8 }}>
                <div className="capture-dock-origin" data-settled="true" style={{ position: 'relative', left: 0, top: 0 }}>
                  <div className="capture-toolbar capture-line" style={{ zoom }} data-horizontal={horizontal} data-compact={false}>
                    <button className="capture-dock-grip" aria-label="Mover"><GripVertical size={13} /></button>
                    <div className="capture-tool-list" role="toolbar">
                      {demoTools.map(([id, Icon, label]) => (
                        <button key={id} title={label} aria-label={label} aria-pressed={tool === id} onClick={() => setTool(id)}>
                          <Icon size={15} strokeWidth={1.75} />
                        </button>
                      ))}
                    </div>
                    <div className="capture-line-history">
                      <button aria-label="Deshacer"><Undo2 size={15} strokeWidth={1.75} /></button>
                      <button aria-label="Rehacer" disabled><Redo2 size={15} strokeWidth={1.75} /></button>
                    </div>
                    <div className="capture-line-style">
                      <button aria-label="Color"><i className="capture-line-swatch" style={{ background: '#ff453a' }} /></button>
                      <button aria-label="Grosor"><i className="capture-line-width-dot" style={{ width: 7, height: 7 }} /></button>
                      <button aria-label="Más"><MoreHorizontal size={15} strokeWidth={1.75} /></button>
                    </div>
                  </div>
                </div>
              </div>
            </section>

            <section style={{ display: 'flex', flexDirection: 'column', gap: 26 }}>
              <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                <span style={{ fontSize: 12, color: 'rgba(235,235,245,0.6)', fontWeight: 550 }}>2. Controles de video (estilo Syka Recorder, compacto)</span>
                <div className="capture-hud capture-line-hud" data-compact="true" data-paused={paused} style={{ position: 'relative', inset: 'auto' }}>
                  <div className="capture-dock-origin" data-settled="true" style={{ position: 'relative', left: 0, top: 0 }}>
                    <div className="capture-hud-controls" style={{ zoom }}>
                      <button className="capture-dock-grip" aria-label="Mover"><GripVertical size={13} /></button>
                      <span className="capture-hud-time"><i /><output>01:34</output></span>
                      {!compactHud && (
                        <>
                          <button aria-label="Capturar imagen"><Camera size={14} /></button>
                          <button aria-label={paused ? 'Reanudar' : 'Pausar'} onClick={() => setPaused(p => !p)}>
                            <span className="t-icon-swap" data-state={paused ? 'b' : 'a'}>
                              <span className="t-icon" data-icon="a"><Pause size={14} /></span>
                              <span className="t-icon" data-icon="b"><Play size={14} /></span>
                            </span>
                          </button>
                        </>
                      )}
                      <button className="capture-stop" aria-label="Detener"><span className="capture-stop-glyph" /></button>
                      {!compactHud && (
                        <>
                          <button aria-label="Regrabar" title="Regrabar desde cero"><RotateCcw size={14} /></button>
                          <button aria-label="Cancelar" title="Cancelar"><X size={14} /></button>
                        </>
                      )}
                      <button aria-label="Contraer" onClick={() => setCompactHud(c => !c)}>
                        {compactHud ? <ChevronRight size={13} /> : <ChevronLeft size={13} />}
                      </button>
                    </div>
                  </div>
                </div>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 12 }}>
                <span style={{ fontSize: 12, color: 'rgba(235,235,245,0.6)', fontWeight: 550 }}>3. Acciones de captura (solo Copiar con animación — probá hacer clic)</span>
                <div className="capture-dock-origin" data-settled="true" style={{ position: 'relative', left: 0, top: 0 }}>
                  <div className="capture-image-actions" style={{ zoom }}>
                    <button className="capture-copy" data-copied={copied} onClick={triggerCopy}>
                      <span className="t-icon-swap" data-state={copied ? 'b' : 'a'}>
                        <span className="t-icon" data-icon="a"><Copy size={14} /></span>
                        <span className="t-icon" data-icon="b"><Check size={14} strokeWidth={2.4} /></span>
                      </span>
                      <span>{copied ? 'Copiado' : 'Copiar'}</span>
                    </button>
                  </div>
                </div>
              </div>

              <div style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
                <span style={{ fontSize: 12, color: 'rgba(235,235,245,0.6)', fontWeight: 550 }}>4. Texto con 5 tipografías (probá escribir y cambiar fuente)</span>
                <div className="screen-text-wrap" style={{ position: 'relative', left: 0, top: 0 }}>
                  <div className="screen-text-fonts" role="group" aria-label="Tipografía">
                    {TEXT_FONTS.map(f => (
                      <button
                        key={f.id}
                        type="button"
                        aria-pressed={font === f.id}
                        style={{ fontFamily: f.family }}
                        onClick={() => setFont(f.id)}
                      >
                        {f.label}
                      </button>
                    ))}
                  </div>
                  <input
                    className="screen-text-entry"
                    value={sampleText}
                    onChange={e => setSampleText(e.target.value)}
                    style={{ color: '#f5f5f7', fontSize: 22, fontFamily: fontSpec(font).family, fontWeight: fontSpec(font).weight }}
                  />
                </div>
              </div>
            </section>
          </div>
        </>
      )}
    </div>
  );
}
