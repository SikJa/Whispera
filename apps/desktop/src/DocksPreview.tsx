import { useLayoutEffect, useRef, useState, type CSSProperties } from 'react';
import { GripVertical, Maximize2, Minus, Monitor, MoreHorizontal, Smartphone } from 'lucide-react';
import { CaptureIcon, ICON_SETS, WHISPERA_ICONS, type CaptureIconName, type IconSetId } from './capture-icons';
import ArchDock from './ArchDock';
import type { DockEdge } from './CaptureDock';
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

const allIconNames: readonly [CaptureIconName, string][] = [
  ...toolItems,
  ['undo', 'Deshacer'],
  ['pause', 'Pausar'],
  ['play', 'Reanudar'],
  ['stop', 'Parar'],
  ['restart', 'Regrabar'],
  ['camera', 'Foto'],
  ['copy', 'Copiar'],
  ['close', 'Cancelar'],
];

type SurfaceId = 'obsidian' | 'carbon' | 'liquid' | 'warm' | 'light';
const SURFACES: readonly {
  id: SurfaceId;
  name: string;
  desc: string;
  topFill: string;
  botFill: string;
  stroke: string;
  ink: string;
  muted: string;
  activeBg: string;
  copyBg: string;
  copyInk: string;
  miniBg: string;
}[] = [
  {
    id: 'obsidian',
    name: 'Obsidian Glass',
    desc: 'Negro satinado Apple con brillo especular sutil',
    topFill: 'rgba(34, 34, 42, 0.92)',
    botFill: 'rgba(18, 18, 24, 0.95)',
    stroke: 'rgba(255, 255, 255, 0.18)',
    ink: '#f5f5f7',
    muted: 'rgba(240, 240, 248, 0.74)',
    activeBg: 'rgba(255, 255, 255, 0.18)',
    copyBg: '#f5f5f7',
    copyInk: '#141416',
    miniBg: 'linear-gradient(180deg, rgba(34,34,42,0.92), rgba(18,18,24,0.95))',
  },
  {
    id: 'carbon',
    name: 'Carbon Matte',
    desc: 'Carbón mate neutro tipo Pro Display, cero tinte azul',
    topFill: 'rgba(22, 22, 24, 0.96)',
    botFill: 'rgba(16, 16, 18, 0.98)',
    stroke: 'rgba(255, 255, 255, 0.13)',
    ink: '#f4f4f5',
    muted: 'rgba(228, 228, 231, 0.68)',
    activeBg: 'rgba(255, 255, 255, 0.14)',
    copyBg: '#ffffff',
    copyInk: '#111113',
    miniBg: '#161618',
  },
  {
    id: 'liquid',
    name: 'Liquid Smoked',
    desc: 'Cristal ahumado translúcido con borde luminoso',
    topFill: 'rgba(24, 24, 32, 0.72)',
    botFill: 'rgba(14, 14, 20, 0.76)',
    stroke: 'rgba(255, 255, 255, 0.26)',
    ink: '#ffffff',
    muted: 'rgba(245, 245, 255, 0.78)',
    activeBg: 'rgba(255, 255, 255, 0.22)',
    copyBg: 'rgba(255, 255, 255, 0.92)',
    copyInk: '#121216',
    miniBg: 'rgba(20, 20, 28, 0.74)',
  },
  {
    id: 'warm',
    name: 'Warm Graphite',
    desc: 'Grafito cálido editorial con acento marfil suave',
    topFill: 'rgba(36, 33, 30, 0.94)',
    botFill: 'rgba(24, 22, 20, 0.96)',
    stroke: 'rgba(245, 236, 224, 0.16)',
    ink: '#f7f3ed',
    muted: 'rgba(232, 222, 210, 0.70)',
    activeBg: 'rgba(247, 243, 237, 0.16)',
    copyBg: '#f5efe6',
    copyInk: '#1c1a18',
    miniBg: 'linear-gradient(180deg, rgba(36,33,30,0.94), rgba(24,22,20,0.96))',
  },
  {
    id: 'light',
    name: 'Alabaster Light',
    desc: 'Vidrio claro macOS con tinta oscura de alto contraste',
    topFill: 'rgba(250, 250, 252, 0.92)',
    botFill: 'rgba(238, 238, 243, 0.95)',
    stroke: 'rgba(18, 18, 24, 0.14)',
    ink: '#141418',
    muted: 'rgba(24, 24, 32, 0.68)',
    activeBg: 'rgba(20, 20, 28, 0.11)',
    copyBg: '#16161a',
    copyInk: '#ffffff',
    miniBg: 'linear-gradient(180deg, rgba(250,250,252,0.92), rgba(238,238,243,0.95))',
  },
];

type BackdropId = 'nebula' | 'white-app' | 'code-ide' | 'warm-paper';
const BACKDROPS: readonly { id: BackdropId; name: string; bg: string; isLight: boolean }[] = [
  { id: 'nebula', name: 'Fondo Oscuro', bg: 'radial-gradient(circle at 25% 20%, #342554 0%, #171625 50%, #0d0f16 100%)', isLight: false },
  { id: 'white-app', name: 'Ventana Blanca', bg: 'linear-gradient(180deg, #f8f9fb 0%, #eef0f4 100%)', isLight: true },
  { id: 'code-ide', name: 'Editor Código', bg: 'linear-gradient(135deg, #12151e 0%, #191d29 55%, #11131a 100%)', isLight: false },
  { id: 'warm-paper', name: 'Papel Cálido', bg: 'linear-gradient(135deg, #f3ede4 0%, #e7dfd3 100%)', isLight: true },
];

const swatchColors = ['#ff453a', '#ffd60a', '#30d158', '#0a84ff', '#ffffff'];

export default function DocksPreview() {
  const [studioTab, setStudioTab] = useState<'monitor' | 'dock'>('monitor');
  const [monitorVariant, setMonitorVariant] = useState<'pill' | 'cards' | 'direct'>('cards');
  const [hoveredMonitor, setHoveredMonitor] = useState<number | null>(null);
  const [pickedMonitorMsg, setPickedMonitorMsg] = useState('');
  const [baseSet, setBaseSet] = useState<IconSetId>('craft-bold');
  const [customIcons, setCustomIcons] = useState<Partial<Record<CaptureIconName, IconSetId>>>(WHISPERA_ICONS);
  const [surfaceId, setSurfaceId] = useState<SurfaceId>('carbon');
  const [backdropId, setBackdropId] = useState<BackdropId>('nebula');
  const [mode, setMode] = useState<'video' | 'image'>('video');
  const [edge, setEdge] = useState<DockEdge>('bottom');
  const [minimized, setMinimized] = useState(false);
  const [tool, setTool] = useState<CaptureIconName>('pen');
  const [paused, setPaused] = useState(false);
  const [copied, setCopied] = useState(false);
  const [color, setColor] = useState('#ff453a');
  const [width, setWidth] = useState(3);
  const [edgePulse, setEdgePulse] = useState(false);

  // Sliding active tool pill (transitions-dev #16)
  const toolBarRef = useRef<HTMLDivElement>(null);
  const [pill, setPill] = useState<{ x: number; y: number; w: number; h: number }>({ x: 0, y: 0, w: 30, h: 30 });

  // Interactive drag inside simulated monitor
  const stageRef = useRef<HTMLDivElement>(null);
  const [draggingPos, setDraggingPos] = useState<{ x: number; y: number } | null>(null);
  const [previewEdge, setPreviewEdge] = useState<DockEdge | null>(null);

  const surface = SURFACES.find(s => s.id === surfaceId)!;
  const backdrop = BACKDROPS.find(b => b.id === backdropId)!;
  const activeEdge = previewEdge ?? edge;
  const vertical = activeEdge === 'left' || activeEdge === 'right';

  const iconFor = (name: CaptureIconName): IconSetId => customIcons[name] ?? baseSet;

  const selectEdge = (next: DockEdge) => {
    if (next === edge) return;
    setEdge(next);
    setEdgePulse(true);
    setTimeout(() => setEdgePulse(false), 260);
  };

  useLayoutEffect(() => {
    const bar = toolBarRef.current;
    if (!bar || minimized) return;
    const activeBtn = bar.querySelector<HTMLButtonElement>(`button[data-tool="${tool}"]`);
    if (!activeBtn) return;
    setPill({
      x: activeBtn.offsetLeft,
      y: activeBtn.offsetTop,
      w: activeBtn.offsetWidth,
      h: activeBtn.offsetHeight,
    });
  }, [tool, activeEdge, minimized]);

  const detectStageEdge = (clientX: number, clientY: number): { x: number; y: number; edge: DockEdge } => {
    const r = stageRef.current!.getBoundingClientRect();
    const x = Math.max(24, Math.min(r.width - 24, clientX - r.left));
    const y = Math.max(24, Math.min(r.height - 24, clientY - r.top));
    const dl = x;
    const dr = r.width - x;
    const dt = y;
    const db = r.height - y;
    const min = Math.min(dl, dr, dt, db);
    let next: DockEdge = 'bottom';
    if (min <= 140) {
      if (dl <= dr && dl <= dt && dl <= db) next = 'left';
      else if (dr <= dt && dr <= db) next = 'right';
      else if (dt <= db) next = 'top';
      else next = 'bottom';
    }
    return { x, y, edge: next };
  };

  const triggerCopy = () => {
    setCopied(true);
    setTimeout(() => setCopied(false), 1200);
  };
  const cycleColor = () => setColor(swatchColors[(swatchColors.indexOf(color) + 1) % swatchColors.length]);
  const cycleWidth = () => {
    const ws = [2, 3, 5, 8];
    setWidth(ws[(ws.indexOf(width) + 1) % ws.length]);
  };

  // Dock anchor position inside simulated monitor with smooth transitions-dev motion
  const dockAnchorStyle: CSSProperties = draggingPos
    ? {
        position: 'absolute',
        left: draggingPos.x,
        top: draggingPos.y,
        transform: 'translate(-50%, -50%) scale(1.02)',
        transition: 'transform 160ms cubic-bezier(0.22, 1, 0.36, 1)',
        zIndex: 5,
      }
    : {
        position: 'absolute',
        left: activeEdge === 'left' ? 18 : activeEdge === 'right' ? 'calc(100% - 18px)' : '50%',
        top: activeEdge === 'top' ? 18 : activeEdge === 'bottom' ? 'calc(100% - 18px)' : '50%',
        transform:
          activeEdge === 'left'
            ? 'translate(0, -50%)'
            : activeEdge === 'right'
              ? 'translate(-100%, -50%)'
              : activeEdge === 'top'
                ? 'translate(-50%, 0)'
                : 'translate(-50%, -100%)',
        transition:
          'left 340ms cubic-bezier(0.22, 1, 0.36, 1), top 340ms cubic-bezier(0.22, 1, 0.36, 1), transform 340ms cubic-bezier(0.34, 1.25, 0.64, 1)',
        zIndex: 5,
      };

  const btnStyle = (active = false): CSSProperties => ({
    position: 'relative',
    zIndex: 1,
    width: 30,
    height: 30,
    border: 0,
    borderRadius: 10,
    display: 'inline-flex',
    alignItems: 'center',
    justifyContent: 'center',
    background: 'transparent',
    color: active ? surface.ink : surface.muted,
    cursor: 'pointer',
    transition: 'color 180ms cubic-bezier(0.22, 1, 0.36, 1), transform 120ms cubic-bezier(0.22, 1, 0.36, 1)',
  });

  const stopStyle: CSSProperties = {
    width: 26,
    height: 26,
    borderRadius: 8,
    border: '1px solid rgba(255, 69, 58, 0.52)',
    background: 'rgba(255, 69, 58, 0.20)',
    color: '#ff453a',
    display: 'inline-flex',
    alignItems: 'center',
    justifyContent: 'center',
    cursor: 'pointer',
  };

  const gripButton = (
    <button
      title="Arrastrá hacia cualquier borde del monitor"
      style={{ ...btnStyle(), width: 22, height: 26, cursor: draggingPos ? 'grabbing' : 'grab', opacity: 0.55 }}
      onPointerDown={e => {
        e.preventDefault();
        (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
        const info = detectStageEdge(e.clientX, e.clientY);
        setDraggingPos({ x: info.x, y: info.y });
        setPreviewEdge(info.edge);
      }}
      onPointerMove={e => {
        if (!draggingPos) return;
        const info = detectStageEdge(e.clientX, e.clientY);
        setDraggingPos({ x: info.x, y: info.y });
        setPreviewEdge(info.edge);
      }}
      onPointerUp={e => {
        if (!draggingPos) return;
        const info = detectStageEdge(e.clientX, e.clientY);
        setDraggingPos(null);
        setPreviewEdge(null);
        selectEdge(info.edge);
      }}
    >
      <GripVertical size={14} />
    </button>
  );

  const archTop =
    mode === 'video' ? (
      <>
        <span
          className="arch-video-time"
          data-paused={paused}
          data-vertical={vertical}
          style={{ color: surface.ink }}
        >
          <i />
          <output>01:34</output>
        </span>
        <button title={paused ? 'Reanudar' : 'Pausar'} style={{ ...btnStyle(), width: 26, height: 26 }} onClick={() => setPaused(p => !p)}>
          <span className="t-icon-swap" data-state={paused ? 'b' : 'a'}>
            <span className="t-icon" data-icon="a"><CaptureIcon set={iconFor('pause')} name="pause" size={15} /></span>
            <span className="t-icon" data-icon="b"><CaptureIcon set={iconFor('play')} name="play" size={15} /></span>
          </span>
        </button>
        <button title="Parar" style={stopStyle}>
          <CaptureIcon set={iconFor('stop')} name="stop" size={15} />
        </button>
        <button title="Regrabar" style={{ ...btnStyle(), width: 26, height: 26 }}>
          <CaptureIcon set={iconFor('restart')} name="restart" size={15} />
        </button>
        <button title="Foto" style={{ ...btnStyle(), width: 26, height: 26 }}>
          <CaptureIcon set={iconFor('camera')} name="camera" size={15} />
        </button>
        <button title="Cancelar" style={{ ...btnStyle(), width: 26, height: 26 }}>
          <CaptureIcon set={iconFor('close')} name="close" size={15} />
        </button>
      </>
    ) : (
      <button
        className="arch-copy-btn"
        onClick={triggerCopy}
        style={{
          width: 'auto',
          height: vertical ? 32 : 28,
          padding: vertical ? '0 8px' : '0 15px',
          borderRadius: 9,
          border: 0,
          display: 'inline-flex',
          alignItems: 'center',
          gap: 6,
          fontSize: 12.5,
          fontWeight: 600,
          whiteSpace: 'nowrap',
          cursor: 'pointer',
          background: copied ? '#30d158' : surface.copyBg,
          color: copied ? '#08180c' : surface.copyInk,
          transition: 'background-color 180ms ease, transform 220ms cubic-bezier(0.34, 1.36, 0.64, 1)',
          transform: copied ? 'scale(1.05)' : 'scale(1)',
        }}
      >
        <span className="t-icon-swap" data-state={copied ? 'b' : 'a'}>
          <span className="t-icon" data-icon="a"><CaptureIcon set={iconFor('copy')} name="copy" size={14} /></span>
          <span className="t-icon" data-icon="b"><CaptureIcon set={iconFor('check')} name="check" size={14} /></span>
        </span>
        {!vertical && <span>{copied ? 'Copiado' : 'Copiar'}</span>}
      </button>
    );

  const archBottom = (
    <>
      {gripButton}
      <div
        ref={toolBarRef}
        style={{
          position: 'relative',
          display: 'inline-flex',
          flexDirection: vertical ? 'column' : 'row',
          alignItems: 'center',
          gap: 2,
        }}
      >
        {/* transitions-dev #16 sliding active pill */}
        <span
          aria-hidden="true"
          style={{
            position: 'absolute',
            left: pill.x,
            top: pill.y,
            width: pill.w,
            height: pill.h,
            borderRadius: 10,
            background: surface.activeBg,
            transition: 'left 240ms cubic-bezier(0.22, 1, 0.36, 1), top 240ms cubic-bezier(0.22, 1, 0.36, 1)',
            pointerEvents: 'none',
          }}
        />
        {toolItems.map(([name, label]) => (
          <button key={name} data-tool={name} title={label} style={btnStyle(tool === name)} onClick={() => setTool(name)}>
            <CaptureIcon set={iconFor(name)} name={name} size={16} />
          </button>
        ))}
      </div>
      <button title="Deshacer" style={btnStyle()}>
        <CaptureIcon set={iconFor('undo')} name="undo" size={15} />
      </button>
      <button title="Color" style={btnStyle()} onClick={cycleColor}>
        <i className="capture-line-swatch" style={{ background: color }} />
      </button>
      <button title={`Grosor ${width}px`} style={btnStyle()} onClick={cycleWidth}>
        <i className="capture-line-width-dot" style={{ width: 4 + width, height: 4 + width, background: surface.ink }} />
      </button>
      <button title="Más" style={btnStyle()}>
        <MoreHorizontal size={15} />
      </button>
      <button title="Minimizar barra" style={btnStyle()} onClick={() => setMinimized(true)}>
        <Minus size={14} />
      </button>
    </>
  );

  const customCount = Object.keys(customIcons).length;

  return (
    <div style={{
      minHeight: '100dvh',
      padding: '22px 26px 48px',
      color: '#f5f5f7',
      fontFamily: '"Instrument Sans Variable", "Segoe UI", sans-serif',
      background: '#0e0f13',
      display: 'flex',
      flexDirection: 'column',
      gap: 22,
    }}>
      <header style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'flex-start', flexWrap: 'wrap', gap: 12 }}>
        <div>
          <h1 style={{ margin: 0, fontSize: 19, fontWeight: 600, letterSpacing: '-0.02em' }}>
            {studioTab === 'monitor' ? 'Selector de monitor · 3 propuestas Carbon Matte' : 'Laboratorio · ArchDock, Fondos e Íconos'}
          </h1>
          <p style={{ margin: '3px 0 0', fontSize: 12.5, color: 'rgba(235,235,245,0.58)' }}>
            {studioTab === 'monitor'
              ? 'Elegí cuál de los 3 diseños te gusta más para reemplazar el selector de pantalla actual.'
              : 'Arrastrá la barra desde el grip a los 4 bordes del monitor, probá minimizar, cambiá el material y combiná íconos.'}
          </p>
        </div>
        <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
          <button
            onClick={() => setStudioTab('monitor')}
            style={{
              padding: '6px 12px', borderRadius: 9, cursor: 'pointer', fontSize: 12, fontWeight: 550,
              border: studioTab === 'monitor' ? '1px solid #0a84ff' : '1px solid rgba(255,255,255,0.12)',
              background: studioTab === 'monitor' ? 'rgba(10,132,255,0.22)' : 'rgba(255,255,255,0.04)', color: '#fff',
            }}
          >
            Selector de monitor (3 diseños)
          </button>
          <button
            onClick={() => setStudioTab('dock')}
            style={{
              padding: '6px 12px', borderRadius: 9, cursor: 'pointer', fontSize: 12, fontWeight: 550,
              border: studioTab === 'dock' ? '1px solid #0a84ff' : '1px solid rgba(255,255,255,0.12)',
              background: studioTab === 'dock' ? 'rgba(10,132,255,0.22)' : 'rgba(255,255,255,0.04)', color: '#fff',
            }}
          >
            ArchDock e íconos
          </button>
        </div>
      </header>

      {studioTab === 'monitor' ? (
        <section style={{ display: 'flex', flexDirection: 'column', gap: 16 }}>
          <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(210px, 1fr))', gap: 10 }}>
            {([
              ['cards', 'Opción A · Tarjetas simétricas', 'Dos tarjetas limpias del mismo alto (horizontal + vertical con ícono, sin rectángulos deformados)'],
              ['pill', 'Opción B · Píldora rápida', 'Una sola barra horizontal ultra-compacta de 44 px de alto: 1 clic y arrancás'],
              ['direct', 'Opción C · Directo en pantalla', 'Sin modal en el medio: píldora arriba con borde azul en toda la pantalla (estilo Syka)'],
            ] as const).map(([id, title, desc]) => (
              <button
                key={id}
                onClick={() => { setMonitorVariant(id); setPickedMonitorMsg(''); }}
                style={{
                  padding: '12px 14px', borderRadius: 13, textAlign: 'left', cursor: 'pointer',
                  border: monitorVariant === id ? '1.5px solid #0a84ff' : '1px solid rgba(255,255,255,0.11)',
                  background: monitorVariant === id ? 'rgba(10,132,255,0.14)' : 'rgba(255,255,255,0.03)',
                  color: '#f5f5f7',
                }}
              >
                <div style={{ fontSize: 13, fontWeight: 600 }}>{title}</div>
                <div style={{ fontSize: 11.5, color: 'rgba(235,235,245,0.58)', marginTop: 4, lineHeight: 1.4 }}>{desc}</div>
              </button>
            ))}
          </div>

          <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
            <span style={{ fontSize: 12, color: 'rgba(235,235,245,0.68)' }}>
              {pickedMonitorMsg || 'Pasá el mouse y hacé clic en un monitor para probar la interacción.'}
            </span>
            <div style={{ display: 'flex', gap: 6 }}>
              {BACKDROPS.map(b => (
                <button
                  key={b.id}
                  onClick={() => setBackdropId(b.id)}
                  style={{
                    padding: '4px 9px', borderRadius: 8, cursor: 'pointer', fontSize: 11,
                    border: backdropId === b.id ? '1px solid rgba(255,255,255,0.45)' : '1px solid rgba(255,255,255,0.12)',
                    background: backdropId === b.id ? 'rgba(255,255,255,0.14)' : 'rgba(255,255,255,0.04)', color: '#fff',
                  }}
                >
                  {b.name}
                </button>
              ))}
            </div>
          </div>

          {/* Simulated monitor screen */}
          <div style={{
            position: 'relative',
            height: 430,
            borderRadius: 18,
            overflow: 'hidden',
            background: backdrop.bg,
            border: monitorVariant === 'direct' && hoveredMonitor === 0 ? '2px solid #0a84ff' : '1px solid rgba(255,255,255,0.12)',
            boxShadow: monitorVariant === 'direct' && hoveredMonitor === 0 ? 'inset 0 0 0 999px rgba(10,132,255,0.07)' : undefined,
            transition: 'border-color 180ms ease, box-shadow 180ms ease',
            display: 'flex',
            alignItems: monitorVariant === 'direct' ? 'flex-start' : 'center',
            justifyContent: 'center',
            padding: monitorVariant === 'direct' ? '28px 20px' : '24px',
          }}>
            {monitorVariant === 'cards' && (
              <div style={{
                padding: 12,
                borderRadius: 18,
                background: '#161618',
                border: '1px solid rgba(255,255,255,0.13)',
                boxShadow: '0 22px 56px rgba(0,0,0,0.52)',
                display: 'flex',
                flexDirection: 'column',
                gap: 10,
                width: 'min(430px, 100%)',
              }}>
                <div style={{ display: 'grid', gridTemplateColumns: '1fr 1fr', gap: 8 }}>
                  {[
                    { idx: 0, title: 'Monitor Principal', res: '2560 × 1440', orient: 'Horizontal', Icon: Monitor, current: true },
                    { idx: 1, title: 'Monitor Secundario', res: '1080 × 1920', orient: 'Vertical', Icon: Smartphone, current: false },
                  ].map(m => {
                    const hot = hoveredMonitor === m.idx;
                    return (
                      <button
                        key={m.idx}
                        onMouseEnter={() => setHoveredMonitor(m.idx)}
                        onMouseLeave={() => setHoveredMonitor(null)}
                        onClick={() => setPickedMonitorMsg(`Seleccionado: ${m.title} (${m.res}) → arranca contador 3·2·1`)}
                        style={{
                          position: 'relative',
                          padding: '16px 14px',
                          borderRadius: 13,
                          textAlign: 'left',
                          cursor: 'pointer',
                          border: hot ? '1.5px solid #0a84ff' : '1px solid rgba(255,255,255,0.10)',
                          background: hot ? 'rgba(10,132,255,0.16)' : 'rgba(255,255,255,0.04)',
                          color: '#f5f5f7',
                          display: 'flex',
                          flexDirection: 'column',
                          gap: 10,
                          transition: 'background-color 150ms ease, border-color 150ms ease, transform 140ms ease',
                          transform: hot ? 'translateY(-1px)' : 'none',
                        }}
                      >
                        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center' }}>
                          <m.Icon size={20} strokeWidth={1.7} style={{ color: hot ? '#64b5ff' : 'rgba(240,240,248,0.78)' }} />
                          <span style={{
                            fontSize: 10.5, fontWeight: 600, padding: '2px 7px', borderRadius: 6,
                            background: 'rgba(255,255,255,0.09)', color: 'rgba(240,240,248,0.75)',
                          }}>
                            {m.idx + 1}
                          </span>
                        </div>
                        <div>
                          <div style={{ fontSize: 13.5, fontWeight: 600 }}>{m.title}</div>
                          <div style={{ fontSize: 11.5, color: 'rgba(235,235,245,0.55)', marginTop: 2, fontVariantNumeric: 'tabular-nums' }}>
                            {m.res} · {m.orient}
                          </div>
                        </div>
                      </button>
                    );
                  })}
                </div>
                <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', padding: '2px 4px 0', fontSize: 11.5, color: 'rgba(235,235,245,0.52)' }}>
                  <span>O arrastrá en cualquier parte para área libre</span>
                  <span><kbd style={{ padding: '1px 6px', borderRadius: 5, background: 'rgba(255,255,255,0.09)', color: '#e4e4e7' }}>Esc</kbd></span>
                </div>
              </div>
            )}

            {monitorVariant === 'pill' && (
              <div style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 4,
                padding: 5,
                borderRadius: 15,
                background: '#161618',
                border: '1px solid rgba(255,255,255,0.14)',
                boxShadow: '0 20px 50px rgba(0,0,0,0.52)',
              }}>
                {[
                  { idx: 0, title: 'Monitor Principal', res: '2560×1440', Icon: Monitor },
                  { idx: 1, title: 'Monitor Secundario', res: '1080×1920', Icon: Smartphone },
                ].map(m => {
                  const hot = hoveredMonitor === m.idx;
                  return (
                    <button
                      key={m.idx}
                      onMouseEnter={() => setHoveredMonitor(m.idx)}
                      onMouseLeave={() => setHoveredMonitor(null)}
                      onClick={() => setPickedMonitorMsg(`Seleccionado: ${m.title} → arranca contador 3·2·1`)}
                      style={{
                        display: 'inline-flex', alignItems: 'center', gap: 9,
                        padding: '9px 14px', borderRadius: 11, border: 0, cursor: 'pointer',
                        background: hot ? 'rgba(10,132,255,0.22)' : 'rgba(255,255,255,0.04)',
                        color: '#f5f5f7', transition: 'background-color 140ms ease',
                      }}
                    >
                      <m.Icon size={16} style={{ color: hot ? '#64b5ff' : 'rgba(240,240,248,0.72)' }} />
                      <span style={{ fontSize: 13, fontWeight: 600 }}>{m.title}</span>
                      <span style={{ fontSize: 11, color: 'rgba(235,235,245,0.5)', fontVariantNumeric: 'tabular-nums' }}>{m.res}</span>
                    </button>
                  );
                })}
                <span style={{ padding: '0 10px', fontSize: 11.5, color: 'rgba(235,235,245,0.48)' }}>o arrastrá área</span>
              </div>
            )}

            {monitorVariant === 'direct' && (
              <div style={{
                display: 'inline-flex',
                alignItems: 'center',
                gap: 10,
                padding: '7px 8px 7px 14px',
                borderRadius: 14,
                background: '#161618',
                border: '1px solid rgba(255,255,255,0.14)',
                boxShadow: '0 16px 40px rgba(0,0,0,0.48)',
              }}>
                <Monitor size={15} style={{ color: '#64b5ff' }} />
                <span style={{ fontSize: 13, fontWeight: 600 }}>Monitor Principal</span>
                <span style={{ fontSize: 11.5, color: 'rgba(235,235,245,0.5)', fontVariantNumeric: 'tabular-nums' }}>2560 × 1440</span>
                <button
                  onMouseEnter={() => setHoveredMonitor(0)}
                  onMouseLeave={() => setHoveredMonitor(null)}
                  onClick={() => setPickedMonitorMsg('Grabando Monitor Principal completo → contador 3·2·1')}
                  style={{
                    padding: '6px 12px', borderRadius: 9, border: 0, cursor: 'pointer',
                    background: '#0a84ff', color: '#fff', fontSize: 12, fontWeight: 600,
                  }}
                >
                  Grabar esta pantalla
                </button>
                <span style={{ fontSize: 11.5, color: 'rgba(235,235,245,0.5)', paddingRight: 6 }}>o arrastrá un área</span>
              </div>
            )}
          </div>
        </section>
      ) : (
        <>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            <button
              onClick={() => setMode('video')}
              style={{
                padding: '6px 12px', borderRadius: 9, cursor: 'pointer', fontSize: 12, fontWeight: 550,
                border: mode === 'video' ? '1px solid #0a84ff' : '1px solid rgba(255,255,255,0.12)',
                background: mode === 'video' ? 'rgba(10,132,255,0.2)' : 'rgba(255,255,255,0.04)', color: '#fff',
              }}
            >
              Modo Video
            </button>
            <button
              onClick={() => setMode('image')}
              style={{
                padding: '6px 12px', borderRadius: 9, cursor: 'pointer', fontSize: 12, fontWeight: 550,
                border: mode === 'image' ? '1px solid #0a84ff' : '1px solid rgba(255,255,255,0.12)',
                background: mode === 'image' ? 'rgba(10,132,255,0.2)' : 'rgba(255,255,255,0.04)', color: '#fff',
              }}
            >
              Modo Captura
            </button>
            <button
              onClick={() => setMinimized(m => !m)}
              style={{
                padding: '6px 12px', borderRadius: 9, cursor: 'pointer', fontSize: 12, fontWeight: 550,
                border: '1px solid rgba(255,255,255,0.14)',
                background: 'rgba(255,255,255,0.06)', color: '#fff',
              }}
            >
              {minimized ? 'Expandir barra' : 'Minimizar barra'}
            </button>
          </div>

      {/* Live Monitor Sandbox */}
      <section style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
          <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
            <span style={{ fontSize: 11.5, color: 'rgba(235,235,245,0.55)', marginRight: 2 }}>Borde:</span>
            {([['bottom', 'Abajo'], ['top', 'Arriba (espejo)'], ['left', 'Izquierda'], ['right', 'Derecha (espejo)']] as const).map(([id, label]) => (
              <button
                key={id}
                onClick={() => selectEdge(id)}
                style={{
                  padding: '5px 10px', borderRadius: 8, cursor: 'pointer', fontSize: 11.5,
                  border: activeEdge === id ? '1px solid #0a84ff' : '1px solid rgba(255,255,255,0.12)',
                  background: activeEdge === id ? 'rgba(10,132,255,0.2)' : 'rgba(255,255,255,0.04)', color: '#fff',
                }}
              >
                {label}
              </button>
            ))}
          </div>
          <div style={{ display: 'flex', gap: 6, alignItems: 'center', flexWrap: 'wrap' }}>
            <span style={{ fontSize: 11.5, color: 'rgba(235,235,245,0.55)', marginRight: 2 }}>Fondo atrás:</span>
            {BACKDROPS.map(b => (
              <button
                key={b.id}
                onClick={() => setBackdropId(b.id)}
                style={{
                  padding: '5px 10px', borderRadius: 8, cursor: 'pointer', fontSize: 11.5,
                  border: backdropId === b.id ? '1px solid rgba(255,255,255,0.45)' : '1px solid rgba(255,255,255,0.12)',
                  background: backdropId === b.id ? 'rgba(255,255,255,0.14)' : 'rgba(255,255,255,0.04)', color: '#fff',
                }}
              >
                {b.name}
              </button>
            ))}
          </div>
        </div>

        <div
          ref={stageRef}
          style={{
            position: 'relative',
            height: 440,
            borderRadius: 18,
            overflow: 'hidden',
            border: '1px solid rgba(255,255,255,0.12)',
            background: backdrop.bg,
            transition: 'background 260ms ease',
          }}
        >
          {/* Subtle simulated app content so translucency & contrast are easy to judge */}
          <div style={{
            position: 'absolute', inset: 28, borderRadius: 14, pointerEvents: 'none',
            border: backdrop.isLight ? '1px solid rgba(0,0,0,0.08)' : '1px solid rgba(255,255,255,0.07)',
            background: backdrop.isLight ? 'rgba(255,255,255,0.65)' : 'rgba(255,255,255,0.03)',
            padding: 20, display: 'flex', flexDirection: 'column', gap: 10,
          }}>
            <div style={{ width: '32%', height: 12, borderRadius: 6, background: backdrop.isLight ? 'rgba(0,0,0,0.12)' : 'rgba(255,255,255,0.10)' }} />
            <div style={{ width: '62%', height: 9, borderRadius: 5, background: backdrop.isLight ? 'rgba(0,0,0,0.07)' : 'rgba(255,255,255,0.06)' }} />
            <div style={{ width: '48%', height: 9, borderRadius: 5, background: backdrop.isLight ? 'rgba(0,0,0,0.07)' : 'rgba(255,255,255,0.06)' }} />
          </div>

          <div style={dockAnchorStyle}>
            <div style={{
              transform: edgePulse ? 'scale(0.96)' : 'scale(1)',
              filter: edgePulse ? 'blur(1.5px)' : 'blur(0)',
              transition: 'transform 260ms cubic-bezier(0.34, 1.25, 0.64, 1), filter 200ms ease',
            }}>
              {minimized ? (
                <div
                  className="arch-dock arch-dock-mini"
                  data-vertical={vertical}
                  style={{
                    background: surface.miniBg,
                    borderColor: surface.stroke,
                    color: surface.ink,
                    backdropFilter: surface.id === 'liquid' ? 'blur(30px) saturate(185%)' : undefined,
                  }}
                >
                  {gripButton}
                  {mode === 'video' ? (
                    <>
                      <span className="arch-video-time" data-paused={paused} data-vertical={vertical} style={{ color: surface.ink }}>
                        <i /><output>01:34</output>
                      </span>
                      <button style={{ ...btnStyle(), width: 26, height: 26 }} onClick={() => setPaused(p => !p)}>
                        <span className="t-icon-swap" data-state={paused ? 'b' : 'a'}>
                          <span className="t-icon" data-icon="a"><CaptureIcon set={iconFor('pause')} name="pause" size={15} /></span>
                          <span className="t-icon" data-icon="b"><CaptureIcon set={iconFor('play')} name="play" size={15} /></span>
                        </span>
                      </button>
                      <button style={stopStyle}><CaptureIcon set={iconFor('stop')} name="stop" size={11} /></button>
                    </>
                  ) : (
                    archTop
                  )}
                  <button title="Expandir herramientas" style={{ ...btnStyle(), width: 26, height: 26 }} onClick={() => setMinimized(false)}>
                    <Maximize2 size={13} />
                  </button>
                </div>
              ) : (
                <ArchDock
                  edge={activeEdge}
                  top={archTop}
                  bottom={archBottom}
                  style={{
                    color: surface.ink,
                    '--arch-fill-top': surface.topFill,
                    '--arch-fill-bot': surface.botFill,
                    '--arch-stroke': surface.stroke,
                  } as CSSProperties}
                />
              )}
            </div>
          </div>
        </div>
      </section>

      {/* 5 Dock Card Surfaces */}
      <section style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <strong style={{ fontSize: 13.5 }}>1. Estilo / fondo de la tarjeta del dock</strong>
        <div style={{ display: 'grid', gridTemplateColumns: 'repeat(auto-fit, minmax(185px, 1fr))', gap: 8 }}>
          {SURFACES.map(s => (
            <button
              key={s.id}
              onClick={() => setSurfaceId(s.id)}
              style={{
                padding: '10px 12px',
                borderRadius: 12,
                textAlign: 'left',
                cursor: 'pointer',
                border: surfaceId === s.id ? '1.5px solid #0a84ff' : '1px solid rgba(255,255,255,0.11)',
                background: surfaceId === s.id ? 'rgba(10,132,255,0.14)' : 'rgba(255,255,255,0.03)',
                color: '#f5f5f7',
                display: 'flex',
                alignItems: 'center',
                gap: 10,
              }}
            >
              <span style={{
                width: 26, height: 26, borderRadius: 8, flexShrink: 0,
                background: `linear-gradient(180deg, ${s.topFill}, ${s.botFill})`,
                border: `1px solid ${s.stroke}`,
              }} />
              <div style={{ minWidth: 0 }}>
                <div style={{ fontSize: 12.5, fontWeight: 600 }}>{s.name}</div>
                <div style={{ fontSize: 11, color: 'rgba(235,235,245,0.55)', marginTop: 1 }}>{s.desc}</div>
              </div>
            </button>
          ))}
        </div>
      </section>

      {/* 4 Icon Sets + Mix & Match Matrix */}
      <section style={{ display: 'flex', flexDirection: 'column', gap: 10 }}>
        <div style={{ display: 'flex', justifyContent: 'space-between', alignItems: 'center', flexWrap: 'wrap', gap: 8 }}>
          <strong style={{ fontSize: 13.5 }}>
            2. Íconos · Elegí un set base o mezclá íconos individuales ({customCount ? `${customCount} personalizados` : 'sin mezclas'})
          </strong>
          <div style={{ display: 'flex', gap: 6, flexWrap: 'wrap' }}>
            {ICON_SETS.map(s => (
              <button
                key={s.id}
                onClick={() => { setBaseSet(s.id); setCustomIcons({}); }}
                style={{
                  padding: '5px 10px', borderRadius: 8, cursor: 'pointer', fontSize: 11.5, fontWeight: 550,
                  border: baseSet === s.id && !customCount ? '1px solid #0a84ff' : '1px solid rgba(255,255,255,0.12)',
                  background: baseSet === s.id && !customCount ? 'rgba(10,132,255,0.2)' : 'rgba(255,255,255,0.04)',
                  color: '#fff',
                }}
              >
                Todo {s.name}
              </button>
            ))}
          </div>
        </div>

        <div style={{
          borderRadius: 14,
          border: '1px solid rgba(255,255,255,0.10)',
          background: 'rgba(255,255,255,0.025)',
          overflow: 'hidden',
        }}>
          <div style={{
            display: 'grid',
            gridTemplateColumns: '120px repeat(4, 1fr)',
            padding: '8px 12px',
            fontSize: 11,
            fontWeight: 600,
            color: 'rgba(235,235,245,0.55)',
            borderBottom: '1px solid rgba(255,255,255,0.08)',
          }}>
            <span>Acción</span>
            {ICON_SETS.map(s => <span key={s.id} style={{ textAlign: 'center' }}>{s.name}</span>)}
          </div>
          {allIconNames.map(([name, label]) => (
            <div
              key={name}
              style={{
                display: 'grid',
                gridTemplateColumns: '120px repeat(4, 1fr)',
                alignItems: 'center',
                padding: '5px 12px',
                borderBottom: '1px solid rgba(255,255,255,0.05)',
              }}
            >
              <span style={{ fontSize: 12, color: 'rgba(235,235,245,0.76)' }}>{label}</span>
              {ICON_SETS.map(s => {
                const picked = iconFor(name) === s.id;
                return (
                  <div key={s.id} style={{ display: 'flex', justifyContent: 'center' }}>
                    <button
                      onClick={() => setCustomIcons(prev => ({ ...prev, [name]: s.id }))}
                      title={`Usar ${s.name} para ${label}`}
                      style={{
                        width: 34, height: 30, borderRadius: 9, cursor: 'pointer',
                        display: 'inline-flex', alignItems: 'center', justifyContent: 'center',
                        border: picked ? '1px solid #0a84ff' : '1px solid transparent',
                        background: picked ? 'rgba(10,132,255,0.22)' : 'transparent',
                        color: picked ? '#ffffff' : 'rgba(235,235,245,0.68)',
                      }}
                    >
                      <CaptureIcon set={s.id} name={name} size={17} />
                    </button>
                  </div>
                );
              })}
            </div>
          ))}
        </div>
      </section>
        </>
      )}
    </div>
  );
}
