import {
  defineMessages,
  type MessageCatalog,
} from "./whats-new-i18n";

const WHATS_NEW_MESSAGES = {
  en: {
    title: "What's new in Whispera",
    next: "Next",
    back: "Back",
    notNow: "Not now",
    start: "Get started",
    close: "Close",
    pages: "Highlights",
    goTo: "Go to {title}",
    progress: "{current} of {total}",

    "performance.title": "Much lighter and quieter",
    "performance.body":
      "We cut idle CPU by 97%, Working Set by 91%, and over 530 MB of private RAM. Hidden windows shift into low-memory mode and release idle overlays automatically.",
    "archdock.title": "New adaptive ArchDock",
    "archdock.body":
      "Video controls and annotation tools now share one Carbon Matte sculpted bar that folds across all 4 monitor edges, with a compact pill mode, new icons, and snug 6 px popovers.",
    "monitors.title": "Real monitor shapes & faster captures",
    "monitors.body":
      "When recording video each screen shows its real landscape or portrait shape in desk order, with a fast 1.5 s countdown, one-click Re-record, and 5 text fonts.",
    "glass.title": "Liquid Glass settings & Sound grid",
    "glass.body":
      "Settings introduces native Windows 11 Acrylic translucency, refreshed Groq and local-model cards, and an interactive grid to preview every start and finish sound.",
    "glass.link": "Open Appearance",
    "dictation.title": "Instant, interruption-free dictation",
    "dictation.body":
      "Pure-Rust FLAC encoding, parallel focus capture, automatic clipboard retries, zero invisible windows blocking clicks, and a clean close when dictating without a text field.",
    "dictation.link": "Open Transcription",

    "art.cpuIdle": "Idle CPU",
    "art.cpuDelta": "-97.8%",
    "art.ramTitle": "Memory (Working Set)",
    "art.ramDelta": "120 MB · -91%",
    "art.wvProcs": "WebView2 processes",
    "art.wvDelta": "19 → 7",
    "art.lowMem": "Low-memory suspend active in background",

    "art.edgeBottom": "Bottom",
    "art.edgeTop": "Top",
    "art.edgeLeft": "Left",
    "art.edgeRight": "Right",
    "art.dockHint": "Folds on all 4 edges · Minimizable",

    "art.monPrimary": "Primary",
    "art.monSecondary": "Secondary",
    "art.countdown": "3 · 2 · 1  (1.5 s)",
    "art.freeArea": "Or drag anywhere for area",

    "art.tileGlass": "Liquid Glass",
    "art.tileCarbon": "Carbon Matte",
    "art.tileSounds": "Sounds",
    "art.acrylic": "Windows 11 Acrylic",
    "art.scale": "Scale",
    "art.animations": "Snug popovers",

    "art.dictated": "Faster dictation with zero click blocking",
    "art.engineChip": "FLAC · pure Rust",
  },
  es: {
    title: "Novedades de Whispera",
    next: "Siguiente",
    back: "Atrás",
    notNow: "Ahora no",
    start: "Empezar",
    close: "Cerrar",
    pages: "Novedades",
    goTo: "Ir a {title}",
    progress: "{current} de {total}",

    "performance.title": "Mucho más liviana y silenciosa",
    "performance.body":
      "Redujimos un 97 % el CPU en reposo, un 91 % el Working Set y más de 530 MB de RAM privada. Al cerrar las ventanas, pasan a modo bajo consumo y liberan memoria solas.",
    "archdock.title": "Nueva barra ArchDock adaptativa",
    "archdock.body":
      "Controles de video y herramientas ahora viven en una sola barra Carbón Mate que se dobla y refleja en los 4 bordes del monitor, con modo píldora, íconos nuevos y tarjetas a 6 px.",
    "monitors.title": "Selector de monitor real y capturas veloces",
    "monitors.body":
      "Al grabar video ves cada pantalla con su forma física real (horizontal o vertical) y su orden en el escritorio. Cuenta regresiva de 1,5 s, botón Regrabar y texto con 5 tipografías.",
    "glass.title": "Ajustes Liquid Glass y Sonidos renovados",
    "glass.body":
      "Configuración estrena vidrio traslúcido Acrylic de Windows 11, tarjetas remodeladas para Groq y modelos locales, y una grilla interactiva para probar cada sonido de inicio y fin.",
    "glass.link": "Abrir Apariencia",
    "dictation.title": "Dictado instantáneo y sin interrupciones",
    "dictation.body":
      "FLAC en Rust puro, foco en paralelo, reintentos automáticos del portapapeles, cero ventanas invisibles bloqueando clics y cierre limpio cuando dictás sin campo de texto.",
    "dictation.link": "Abrir Transcripción",

    "art.cpuIdle": "CPU en reposo",
    "art.cpuDelta": "-97,8 %",
    "art.ramTitle": "Memoria RAM (Working Set)",
    "art.ramDelta": "120 MB · -91 %",
    "art.wvProcs": "Procesos WebView2",
    "art.wvDelta": "19 → 7",
    "art.lowMem": "Modo bajo consumo activo en segundo plano",

    "art.edgeBottom": "Abajo",
    "art.edgeTop": "Arriba",
    "art.edgeLeft": "Izq.",
    "art.edgeRight": "Der.",
    "art.dockHint": "Se adapta a los 4 bordes · Minimizable",

    "art.monPrimary": "Principal",
    "art.monSecondary": "Secundario",
    "art.countdown": "3 · 2 · 1  (1,5 s)",
    "art.freeArea": "O arrastrá en cualquier parte",

    "art.tileGlass": "Liquid Glass",
    "art.tileCarbon": "Carbón Mate",
    "art.tileSounds": "Sonidos",
    "art.acrylic": "Acrylic Windows 11",
    "art.scale": "Escala",
    "art.animations": "Tarjetas pegadas",

    "art.dictated": "Dictado más rápido y sin clics bloqueados",
    "art.engineChip": "FLAC · Rust puro",
  },
} as const satisfies MessageCatalog;

export type WhatsNewMessageKey = Extract<keyof (typeof WHATS_NEW_MESSAGES)["en"], string>;

export const useWhatsNewMessages = defineMessages(WHATS_NEW_MESSAGES);
