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

    "capture.title": "Instant screenshots",
    "capture.body":
      "Print Screen opens on the first press, even when your PC is busy, and handles repeated presses. Select an area to annotate or copy with Ctrl+C right away. Screenshots skip the monitor picker.",
    "video.title": "Record any monitor",
    "video.body":
      "You now choose which monitor to record from a dock at the bottom of the screen, and the dock opens much faster. It highlights the selected monitor and lets you record any screen with a click. The blue outline stays visible when you switch annotation tools.",
    "dictation.title": "Keep dictating",
    "dictation.body":
      "Press the shortcut while Whispera is transcribing and the next recording starts as soon as it finishes. Quick double taps are ignored. The recorder always appears with all its buttons visible, and pasting into the destination app is more reliable.",
    "dictation.link": "Open Transcription",
    "clipboard.title": "Instant clipboard",
    "clipboard.body":
      "The clipboard opens instantly and loads lighter thumbnails.",
    "performance.title": "Whispera runs lighter",
    "performance.body":
      "When idle, Whispera uses barely any CPU and much less RAM.",

    "art.printScreen": "Print Screen",
    "art.monitor": "Screen {number}",
    "art.monitorDragArea": "Drag an area",
    "art.dictated": "Ready for your next dictation",
    "art.clipboard": "Clipboard",
    "art.cpuIdle": "Idle CPU",
    "art.cpuStatus": "Minimal usage",
    "art.ramTitle": "RAM",
    "art.ramStatus": "Lower usage",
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

    "capture.title": "Capturas al instante",
    "capture.body":
      "Impr Pant abre a la primera, incluso con la PC cargada. Podés apretarla varias veces sin trabar la captura. Marcá el recuadro y anotá o copiá con Ctrl+C al instante. En capturas de imagen ya no aparece el selector de monitor.",
    "video.title": "Grabá cualquier monitor",
    "video.body":
      "Ahora elegís el monitor desde un dock abajo de la pantalla, y abre mucho más rápido. Marca qué monitor vas a grabar y te deja grabar cualquiera con un clic. El recuadro azul sigue visible al elegir la flecha u otra herramienta de anotación.",
    "dictation.title": "Seguí dictando",
    "dictation.body":
      "Si apretás el atajo mientras Whispera transcribe, la próxima toma arranca sola al terminar. Un doble toque rápido se ignora. La grabadora aparece siempre con todos sus botones visibles y el pegado en la app de destino es más confiable.",
    "dictation.link": "Abrir Transcripción",
    "clipboard.title": "Portapapeles al instante",
    "clipboard.body":
      "El portapapeles abre al instante y carga miniaturas más livianas.",
    "performance.title": "Whispera más liviana",
    "performance.body":
      "En reposo, Whispera casi no usa CPU y consume bastante menos RAM.",

    "art.printScreen": "Impr Pant",
    "art.monitor": "Pantalla {number}",
    "art.monitorDragArea": "Arrastrá un área",
    "art.dictated": "Todo listo para seguir dictando",
    "art.clipboard": "Portapapeles",
    "art.cpuIdle": "CPU en reposo",
    "art.cpuStatus": "Uso mínimo",
    "art.ramTitle": "RAM",
    "art.ramStatus": "Menor consumo",
  },
} as const satisfies MessageCatalog;

export type WhatsNewMessageKey = Extract<keyof (typeof WHATS_NEW_MESSAGES)["en"], string>;

export const useWhatsNewMessages = defineMessages(WHATS_NEW_MESSAGES);
