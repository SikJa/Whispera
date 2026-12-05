import type { ReactNode } from 'react';

export type IconSetId = 'sf-solid' | 'duotone' | 'craft-bold' | 'precision';
export type CaptureIconName =
  | 'pointer' | 'pen' | 'line' | 'arrow' | 'rectangle' | 'highlight'
  | 'text' | 'blur' | 'undo' | 'pause' | 'play' | 'stop' | 'restart'
  | 'camera' | 'copy' | 'check' | 'close';

export const ICON_SETS: readonly { id: IconSetId; name: string; desc: string }[] = [
  { id: 'sf-solid', name: '1. Apple SF Soft', desc: 'Sólidos suaves estilo macOS / visionOS' },
  { id: 'duotone', name: '2. Studio Duotone', desc: 'Doble capa translúcida con trazo fino' },
  { id: 'craft-bold', name: '3. Craft Bold', desc: 'Trazos gruesos estilo Freeform' },
  { id: 'precision', name: '4. Precision Mono', desc: 'Geométricos nítidos estilo Linear / Figma' },
];

/** Exact user-selected icon mix for Whispera capture & video dock. */
export const WHISPERA_ICONS: Record<CaptureIconName, IconSetId> = {
  pointer: 'sf-solid',
  pen: 'duotone',
  line: 'craft-bold',
  arrow: 'craft-bold',
  rectangle: 'craft-bold',
  highlight: 'craft-bold',
  text: 'sf-solid',
  blur: 'sf-solid',
  undo: 'craft-bold',
  pause: 'duotone',
  play: 'craft-bold',
  stop: 'sf-solid',
  restart: 'craft-bold',
  camera: 'sf-solid',
  copy: 'duotone',
  check: 'craft-bold',
  close: 'precision',
};

type Props = { set: IconSetId; name: CaptureIconName; size?: number };

export function CaptureIcon({ set, name, size = 16 }: Props): ReactNode {
  const common = { width: size, height: size, viewBox: '0 0 24 24', fill: 'none', 'aria-hidden': true as const };

  if (set === 'sf-solid') {
    switch (name) {
      case 'pointer':
        return <svg {...common}><path d="M5.5 3.6c0-.9 1.05-1.4 1.75-.84l11.6 9.3c.72.58.38 1.74-.54 1.84l-5.05.54-2.55 4.42c-.46.8-1.66.6-1.84-.3L5.5 3.6Z" fill="currentColor"/></svg>;
      case 'pen':
        return <svg {...common}><path d="M16.7 3.8a2.3 2.3 0 0 1 3.25 3.25L9.4 17.6a3 3 0 0 1-1.38.78l-3.4.85a.75.75 0 0 1-.91-.91l.85-3.4a3 3 0 0 1 .78-1.38L16.7 3.8Z" fill="currentColor"/><path d="M14.3 6.2l3.5 3.5" stroke="#141418" strokeWidth="1.5" strokeLinecap="round"/></svg>;
      case 'line':
        return <svg {...common}><path d="M5.5 18.5L18.5 5.5" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round"/><circle cx="5.5" cy="18.5" r="2.1" fill="currentColor"/><circle cx="18.5" cy="5.5" r="2.1" fill="currentColor"/></svg>;
      case 'arrow':
        return <svg {...common}><path d="M6 18L17.5 6.5" stroke="currentColor" strokeWidth="2.5" strokeLinecap="round"/><path d="M10.5 5.5h7.2a.8.8 0 0 1 .8.8v7.2a.8.8 0 0 1-1.36.57l-7.2-7.2A.8.8 0 0 1 10.5 5.5Z" fill="currentColor"/></svg>;
      case 'rectangle':
        return <svg {...common}><rect x="4" y="5.5" width="16" height="13" rx="3.5" fill="currentColor" fillOpacity="0.22" stroke="currentColor" strokeWidth="2.1"/></svg>;
      case 'highlight':
        return <svg {...common}><path d="M14.6 4.4a2 2 0 0 1 2.83 0l2.17 2.17a2 2 0 0 1 0 2.83l-7.3 7.3-5-5 7.3-7.3Z" fill="currentColor"/><path d="M6.4 13.6l4 4-2.9 1.6a1.1 1.1 0 0 1-1.5-.4l-.9-1.5a1.1 1.1 0 0 1 .2-1.4l1.1-2.3Z" fill="currentColor" fillOpacity="0.55"/><rect x="4" y="19.2" width="16" height="2" rx="1" fill="currentColor" fillOpacity="0.4"/></svg>;
      case 'text':
        return <svg {...common}><path d="M5 6.2C5 5.54 5.54 5 6.2 5h11.6c.66 0 1.2.54 1.2 1.2v1.3a1.1 1.1 0 1 1-2.2 0V7.2h-3.6v10.6h1.5a1.1 1.1 0 1 1 0 2.2H9.3a1.1 1.1 0 1 1 0-2.2h1.5V7.2H7.2v.3a1.1 1.1 0 1 1-2.2 0V6.2Z" fill="currentColor"/></svg>;
      case 'blur':
        return <svg {...common}>{[[6,6],[12,6],[18,6],[6,12],[12,12],[18,12],[6,18],[12,18],[18,18]].map(([cx,cy],i)=><circle key={i} cx={cx} cy={cy} r={i===4?2.5:i%2?1.9:1.4} fill="currentColor" fillOpacity={i===4?1:i%2?0.72:0.42}/>)}</svg>;
      case 'undo':
        return <svg {...common}><path d="M8.8 5.4a1 1 0 0 1 0 1.42L6.6 9H14a5.5 5.5 0 1 1 0 11h-3a1.1 1.1 0 1 1 0-2.2h3a3.3 3.3 0 1 0 0-6.6H6.6l2.2 2.18a1 1 0 0 1-1.42 1.42L3.6 11a1.2 1.2 0 0 1 0-1.7l3.78-3.9a1 1 0 0 1 1.42 0Z" fill="currentColor"/></svg>;
      case 'pause':
        return <svg {...common}><rect x="6" y="4.5" width="4.4" height="15" rx="2" fill="currentColor"/><rect x="13.6" y="4.5" width="4.4" height="15" rx="2" fill="currentColor"/></svg>;
      case 'play':
        return <svg {...common}><path d="M7.2 5.4c0-1.08 1.18-1.74 2.1-1.18l10.2 6.6c.84.54.84 1.82 0 2.36l-10.2 6.6c-.92.56-2.1-.1-2.1-1.18V5.4Z" fill="currentColor"/></svg>;
      case 'stop':
        return <svg {...common}><rect x="3.5" y="3.5" width="17" height="17" rx="4.2" fill="currentColor"/></svg>;
      case 'restart':
        return <svg {...common}><path d="M5.2 12a6.8 6.8 0 1 0 2-4.8" stroke="currentColor" strokeWidth="2.3" strokeLinecap="round"/><path d="M4.2 4.5v4.3c0 .44.36.8.8.8h4.3a.6.6 0 0 0 .42-1.02L5.22 4.08a.6.6 0 0 0-1.02.42Z" fill="currentColor"/></svg>;
      case 'camera':
        return <svg {...common}><path d="M8.6 5.5c.38-.62 1.05-1 1.78-1h3.24c.73 0 1.4.38 1.78 1l.7 1.15h2.2A2.7 2.7 0 0 1 21 9.35v7.95A2.7 2.7 0 0 1 18.3 20H5.7A2.7 2.7 0 0 1 3 17.3V9.35a2.7 2.7 0 0 1 2.7-2.7h2.2l.7-1.15Z" fill="currentColor"/><circle cx="12" cy="13.2" r="3.4" fill="#141418"/><circle cx="12" cy="13.2" r="1.6" fill="currentColor"/></svg>;
      case 'copy':
        return <svg {...common}><rect x="8.5" y="7.5" width="11" height="13" rx="2.8" fill="currentColor"/><path d="M6.2 15.5H5.8A2.3 2.3 0 0 1 3.5 13.2V5.8A2.3 2.3 0 0 1 5.8 3.5h7.4a2.3 2.3 0 0 1 2.3 2.3v.4" stroke="currentColor" strokeWidth="2" strokeLinecap="round" opacity="0.55"/></svg>;
      case 'check':
        return <svg {...common}><path d="M5.2 12.6l4.2 4.2 9.4-9.6" stroke="currentColor" strokeWidth="2.8" strokeLinecap="round" strokeLinejoin="round"/></svg>;
      case 'close':
        return <svg {...common}><path d="M6.5 6.5l11 11M17.5 6.5l-11 11" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round"/></svg>;
    }
  }

  if (set === 'duotone') {
    switch (name) {
      case 'pointer':
        return <svg {...common}><path d="M6 4l12 8.2-5.6 1.2L9.8 19 6 4Z" fill="currentColor" fillOpacity="0.22" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round"/></svg>;
      case 'pen':
        return <svg {...common}><path d="M16.5 4.2l3.3 3.3L9.6 17.7 5 19l1.3-4.6L16.5 4.2Z" fill="currentColor" fillOpacity="0.2" stroke="currentColor" strokeWidth="1.75" strokeLinejoin="round"/><path d="M14 6.7l3.3 3.3" stroke="currentColor" strokeWidth="1.75"/></svg>;
      case 'line':
        return <svg {...common}><circle cx="5.5" cy="18.5" r="2.5" fill="currentColor" fillOpacity="0.25" stroke="currentColor" strokeWidth="1.6"/><circle cx="18.5" cy="5.5" r="2.5" fill="currentColor" fillOpacity="0.25" stroke="currentColor" strokeWidth="1.6"/><path d="M7.5 16.5l9-9" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round"/></svg>;
      case 'arrow':
        return <svg {...common}><path d="M6 18L17.5 6.5" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round"/><path d="M11 6h7v7" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round"/><circle cx="6" cy="18" r="2" fill="currentColor" fillOpacity="0.35"/></svg>;
      case 'rectangle':
        return <svg {...common}><rect x="4" y="5.5" width="16" height="13" rx="3" fill="currentColor" fillOpacity="0.16" stroke="currentColor" strokeWidth="1.8"/><rect x="8" y="9" width="8" height="6" rx="1.2" fill="currentColor" fillOpacity="0.24"/></svg>;
      case 'highlight':
        return <svg {...common}><path d="M15 4l5 5-8.5 8.5-5-5L15 4Z" fill="currentColor" fillOpacity="0.22" stroke="currentColor" strokeWidth="1.75" strokeLinejoin="round"/><path d="M6.5 12.5l5 5-4.5 1.5-1.5-1.5 1-5Z" fill="currentColor" fillOpacity="0.55"/><path d="M4 20h16" stroke="currentColor" strokeWidth="2" strokeLinecap="round" opacity="0.45"/></svg>;
      case 'text':
        return <svg {...common}><rect x="4.5" y="4.5" width="15" height="15" rx="3.5" fill="currentColor" fillOpacity="0.14"/><path d="M7.5 8.2h9M12 8.2v8.6M9.5 16.8h5" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round"/></svg>;
      case 'blur':
        return <svg {...common}><rect x="4" y="4" width="16" height="16" rx="4" fill="currentColor" fillOpacity="0.14" stroke="currentColor" strokeWidth="1.5" strokeDasharray="3 2.5"/><circle cx="9.5" cy="9.5" r="1.5" fill="currentColor"/><circle cx="14.5" cy="9.5" r="1.5" fill="currentColor" fillOpacity="0.55"/><circle cx="9.5" cy="14.5" r="1.5" fill="currentColor" fillOpacity="0.55"/><circle cx="14.5" cy="14.5" r="1.5" fill="currentColor"/></svg>;
      case 'undo':
        return <svg {...common}><path d="M9 6L4.5 10.5 9 15" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round"/><path d="M5 10.5h9a5 5 0 1 1 0 10h-2.5" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round"/></svg>;
      case 'pause':
        return <svg {...common}><rect x="6" y="5" width="4" height="14" rx="1.6" fill="currentColor" fillOpacity="0.28" stroke="currentColor" strokeWidth="1.8"/><rect x="14" y="5" width="4" height="14" rx="1.6" fill="currentColor" fillOpacity="0.28" stroke="currentColor" strokeWidth="1.8"/></svg>;
      case 'play':
        return <svg {...common}><path d="M7.5 5.8l11 6.2-11 6.2V5.8Z" fill="currentColor" fillOpacity="0.28" stroke="currentColor" strokeWidth="1.8" strokeLinejoin="round"/></svg>;
      case 'stop':
        return <svg {...common}><rect x="3.5" y="3.5" width="17" height="17" rx="4.2" fill="currentColor"/></svg>;
      case 'restart':
        return <svg {...common}><path d="M4.8 12a7.2 7.2 0 1 0 2.1-5.1" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round"/><path d="M4.5 4.8v4.2h4.2" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round"/></svg>;
      case 'camera':
        return <svg {...common}><rect x="3.5" y="7" width="17" height="12.5" rx="3.2" fill="currentColor" fillOpacity="0.18" stroke="currentColor" strokeWidth="1.75"/><circle cx="12" cy="13.2" r="3" fill="currentColor" fillOpacity="0.3" stroke="currentColor" strokeWidth="1.75"/><path d="M9 7l1.2-2h3.6L15 7" stroke="currentColor" strokeWidth="1.75" strokeLinejoin="round"/></svg>;
      case 'copy':
        return <svg {...common}><rect x="8.5" y="8" width="11" height="12" rx="2.5" fill="currentColor" fillOpacity="0.22" stroke="currentColor" strokeWidth="1.8"/><path d="M6 15.5H5.5a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h7a2 2 0 0 1 2 2v.5" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round"/></svg>;
      case 'check':
        return <svg {...common}><circle cx="12" cy="12" r="9" fill="currentColor" fillOpacity="0.2"/><path d="M7.8 12.4l2.8 2.8 5.8-6" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" strokeLinejoin="round"/></svg>;
      case 'close':
        return <svg {...common}><circle cx="12" cy="12" r="8.5" fill="currentColor" fillOpacity="0.12"/><path d="M8.5 8.5l7 7M15.5 8.5l-7 7" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round"/></svg>;
    }
  }

  if (set === 'precision') {
    switch (name) {
      case 'pointer':
        return <svg {...common}><path d="M5.5 4.2l11.8 6.8-5.2 1.5-2.3 5.3-4.3-13.6Z" stroke="currentColor" strokeWidth="1.65" strokeLinejoin="round"/></svg>;
      case 'pen':
        return <svg {...common}><path d="M17.2 3.8l3 3L8.8 18.2 4.5 19.5l1.3-4.3L17.2 3.8Z" stroke="currentColor" strokeWidth="1.65" strokeLinejoin="round"/><path d="M14.6 6.4l3 3" stroke="currentColor" strokeWidth="1.65"/></svg>;
      case 'line':
        return <svg {...common}><path d="M5 19L19 5" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round"/><rect x="3.8" y="17.2" width="3" height="3" rx="0.8" fill="currentColor"/><rect x="17.2" y="3.8" width="3" height="3" rx="0.8" fill="currentColor"/></svg>;
      case 'arrow':
        return <svg {...common}><path d="M5.5 18.5L18 6M11 6h7v7" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round" strokeLinejoin="round"/></svg>;
      case 'rectangle':
        return <svg {...common}><rect x="4.5" y="6" width="15" height="12" rx="2.2" stroke="currentColor" strokeWidth="1.7"/></svg>;
      case 'highlight':
        return <svg {...common}><path d="M14.5 4.5l5 5-8 8-4.5-1-1-4.5 8.5-7.5Z" stroke="currentColor" strokeWidth="1.65" strokeLinejoin="round"/><path d="M4.5 19.5h15" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round"/></svg>;
      case 'text':
        return <svg {...common}><path d="M6 6.5h12M12 6.5v11.5M9 18h6" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round"/></svg>;
      case 'blur':
        return <svg {...common}><rect x="4.5" y="4.5" width="15" height="15" rx="3" stroke="currentColor" strokeWidth="1.5" strokeDasharray="2.5 2.5"/><path d="M9.5 4.5v15M14.5 4.5v15M4.5 9.5h15M4.5 14.5h15" stroke="currentColor" strokeWidth="1.1" opacity="0.55"/></svg>;
      case 'undo':
        return <svg {...common}><path d="M8.5 6.5L4.5 10.5l4 4M5 10.5h9.5a4.5 4.5 0 1 1 0 9H12" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round"/></svg>;
      case 'pause':
        return <svg {...common}><rect x="6.5" y="5.5" width="3.5" height="13" rx="1.2" stroke="currentColor" strokeWidth="1.65"/><rect x="14" y="5.5" width="3.5" height="13" rx="1.2" stroke="currentColor" strokeWidth="1.65"/></svg>;
      case 'play':
        return <svg {...common}><path d="M8 5.8l10.5 6.2L8 18.2V5.8Z" stroke="currentColor" strokeWidth="1.7" strokeLinejoin="round"/></svg>;
      case 'stop':
        return <svg {...common}><rect x="3.5" y="3.5" width="17" height="17" rx="4.2" fill="currentColor"/></svg>;
      case 'restart':
        return <svg {...common}><path d="M5 12a7 7 0 1 0 2-5M4.8 4.8v4h4" stroke="currentColor" strokeWidth="1.7" strokeLinecap="round" strokeLinejoin="round"/></svg>;
      case 'camera':
        return <svg {...common}><rect x="3.8" y="7.2" width="16.4" height="12" rx="2.8" stroke="currentColor" strokeWidth="1.65"/><circle cx="12" cy="13.2" r="2.8" stroke="currentColor" strokeWidth="1.65"/><path d="M9 7.2l1.1-2h3.8l1.1 2" stroke="currentColor" strokeWidth="1.65" strokeLinejoin="round"/></svg>;
      case 'copy':
        return <svg {...common}><rect x="8.8" y="8.2" width="10.5" height="11.5" rx="2" stroke="currentColor" strokeWidth="1.65"/><path d="M6.2 15.2H5.5a1.8 1.8 0 0 1-1.8-1.8v-8A1.8 1.8 0 0 1 5.5 3.6h7a1.8 1.8 0 0 1 1.8 1.8v.6" stroke="currentColor" strokeWidth="1.65" strokeLinecap="round"/></svg>;
      case 'check':
        return <svg {...common}><path d="M5.5 12.5l4.2 4.2 8.8-9.2" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round"/></svg>;
      case 'close':
        return <svg {...common}><path d="M6.8 6.8l10.4 10.4M17.2 6.8L6.8 17.2" stroke="currentColor" strokeWidth="1.75" strokeLinecap="round"/></svg>;
    }
  }

  // craft-bold
  switch (name) {
    case 'pointer':
      return <svg {...common}><path d="M5.5 4l13 7.5-5.8 1.8-2.6 5.7L5.5 4Z" stroke="currentColor" strokeWidth="2.2" strokeLinejoin="round"/></svg>;
    case 'pen':
      return <svg {...common}><path d="M4.5 19.5c2.5-.5 4.2-1.8 6-3.6l8.3-8.3a2.1 2.1 0 0 0-3-3l-8.3 8.3c-1.8 1.8-2.8 3.6-3 6.6Z" stroke="currentColor" strokeWidth="2.1" strokeLinejoin="round"/><path d="M13.8 6.8l3.4 3.4" stroke="currentColor" strokeWidth="2.1" strokeLinecap="round"/></svg>;
    case 'line':
      return <svg {...common}><path d="M5 19L19 5" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round"/></svg>;
    case 'arrow':
      return <svg {...common}><path d="M5.5 18.5L18.5 5.5M10.5 5.5h8v8" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round" strokeLinejoin="round"/></svg>;
    case 'rectangle':
      return <svg {...common}><rect x="4" y="5.5" width="16" height="13" rx="4" stroke="currentColor" strokeWidth="2.3"/></svg>;
    case 'highlight':
      return <svg {...common}><path d="M15.5 4.5l4 4-8.8 8.8-5.2 1.2 1.2-5.2 8.8-8.8Z" stroke="currentColor" strokeWidth="2.1" strokeLinejoin="round"/><path d="M4 20h16" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round"/></svg>;
    case 'text':
      return <svg {...common}><path d="M5.5 6.5h13M12 6.5v12M8.5 18.5h7" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round"/></svg>;
    case 'blur':
      return <svg {...common}><path d="M4.5 9.5C7 7 9.5 7 12 9.5s5 2.5 7.5 0M4.5 14.5c2.5-2.5 5-2.5 7.5 0s5 2.5 7.5 0" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round"/></svg>;
    case 'undo':
      return <svg {...common}><path d="M8.5 6L4 10.5 8.5 15M4.5 10.5h10a4.8 4.8 0 1 1 0 9.5H12" stroke="currentColor" strokeWidth="2.3" strokeLinecap="round" strokeLinejoin="round"/></svg>;
    case 'pause':
      return <svg {...common}><path d="M8.5 5.5v13M15.5 5.5v13" stroke="currentColor" strokeWidth="3" strokeLinecap="round"/></svg>;
    case 'play':
      return <svg {...common}><path d="M7.5 5.5l11 6.5-11 6.5V5.5Z" stroke="currentColor" strokeWidth="2.2" strokeLinejoin="round"/></svg>;
    case 'stop':
      return <svg {...common}><rect x="3.5" y="3.5" width="17" height="17" rx="4.2" fill="currentColor"/></svg>;
    case 'restart':
      return <svg {...common}><path d="M4.8 12a7.2 7.2 0 1 0 2.2-5.2M4.5 4.8v4.2h4.2" stroke="currentColor" strokeWidth="2.3" strokeLinecap="round" strokeLinejoin="round"/></svg>;
    case 'camera':
      return <svg {...common}><rect x="3.5" y="7" width="17" height="12.5" rx="3.5" stroke="currentColor" strokeWidth="2.2"/><circle cx="12" cy="13.2" r="3" stroke="currentColor" strokeWidth="2.2"/><path d="M9 7l1.2-2h3.6L15 7" stroke="currentColor" strokeWidth="2.2" strokeLinejoin="round"/></svg>;
    case 'copy':
      return <svg {...common}><rect x="8.5" y="8" width="11" height="12" rx="3" stroke="currentColor" strokeWidth="2.2"/><path d="M6 15.5H5.5a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2h7a2 2 0 0 1 2 2v.5" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round"/></svg>;
    case 'check':
      return <svg {...common}><path d="M5.5 12.5l4.2 4.2 8.8-9.2" stroke="currentColor" strokeWidth="2.6" strokeLinecap="round" strokeLinejoin="round"/></svg>;
    case 'close':
      return <svg {...common}><path d="M6.5 6.5l11 11M17.5 6.5l-11 11" stroke="currentColor" strokeWidth="2.4" strokeLinecap="round"/></svg>;
  }
}
