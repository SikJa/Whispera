import { useId, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode, type RefObject } from 'react';

/**
 * Single continuous sculpted silhouette ("arco / oreja"):
 * - Horizontal: raised top arch seamlessly joined with concave fillets into a wider bottom tools bar.
 * - Vertical: side arch ("oreja") seamlessly joined with concave fillets into a tall vertical tools bar.
 */
export default function ArchDock({
  top,
  bottom,
  vertical = false,
  zoom = 1,
  dockRef,
  className = '',
  ariaLabel,
  style,
}: {
  top: ReactNode;
  bottom: ReactNode;
  vertical?: boolean;
  zoom?: number;
  dockRef?: RefObject<HTMLDivElement | null>;
  className?: string;
  ariaLabel?: string;
  style?: CSSProperties;
}) {
  const gradId = 'arch-glass-' + useId().replace(/:/g, '');
  const topRef = useRef<HTMLDivElement>(null);
  const botRef = useRef<HTMLDivElement>(null);
  const [dims, setDims] = useState({ tw: 180, th: 36, bw: 420, bh: 44 });

  useLayoutEffect(() => {
    const measure = () => {
      const t = topRef.current;
      const b = botRef.current;
      if (!t || !b) return;
      const next = {
        tw: Math.ceil(t.offsetWidth),
        th: Math.ceil(t.offsetHeight),
        bw: Math.ceil(b.offsetWidth),
        bh: Math.ceil(b.offsetHeight),
      };
      setDims(prev =>
        prev.tw === next.tw && prev.th === next.th && prev.bw === next.bw && prev.bh === next.bh ? prev : next
      );
    };
    measure();
    const ro = new ResizeObserver(measure);
    if (topRef.current) ro.observe(topRef.current);
    if (botRef.current) ro.observe(botRef.current);
    return () => ro.disconnect();
  }, [vertical]);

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
    W = bw + tw;
    H = Math.max(bh, th + 48);
    const y0 = (H - th) / 2;
    const y1 = y0 + th;
    const rSide = 12;
    const rFillet = 11;
    const rMain = 14;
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
    <div
      ref={dockRef}
      className={`arch-dock ${className}`}
      aria-label={ariaLabel}
      data-vertical={vertical}
      style={{ position: 'relative', width: W, height: H, zoom, '--dock-zoom': zoom, userSelect: 'none', ...style } as CSSProperties}
    >
      <svg
        width={W}
        height={H}
        viewBox={`0 0 ${W} ${H}`}
        style={{
          position: 'absolute',
          inset: 0,
          filter: 'drop-shadow(0 2px 5px rgba(0, 0, 0, 0.36))',
          pointerEvents: 'none',
        }}
      >
        <defs>
          <linearGradient id={gradId} x1="0" y1="0" x2="0" y2="1">
            <stop offset="0%" stopColor="rgba(32, 32, 40, 0.92)" />
            <stop offset="100%" stopColor="rgba(18, 18, 24, 0.94)" />
          </linearGradient>
        </defs>
        <path
          d={d}
          fill={`url(#${gradId})`}
          stroke="rgba(255, 255, 255, 0.18)"
          strokeWidth="1.2"
        />
      </svg>

      <div
        ref={topRef}
        className="arch-dock-top"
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

      <div
        ref={botRef}
        className="arch-dock-bottom"
        style={
          !vertical
            ? {
                position: 'absolute',
                bottom: 0,
                left: '50%',
                transform: 'translateX(-50%)',
                display: 'inline-flex',
                alignItems: 'center',
                gap: 2,
                padding: '5px 7px',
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
                gap: 2,
                padding: '7px 5px',
                whiteSpace: 'nowrap',
              }
        }
      >
        {bottom}
      </div>
    </div>
  );
}
