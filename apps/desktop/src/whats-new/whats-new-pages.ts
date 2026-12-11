import type { WhatsNewMessageKey } from "./whats-new-messages";

/** Partes de Configuración a las que lleva el enlace de una página. */
export type WhatsNewSection = "transcription" | "appearance";

export type WhatsNewPageId = "capture" | "video" | "dictation" | "clipboard" | "performance";

export interface WhatsNewPage {
  id: WhatsNewPageId;
  hues: readonly [number, number];
  link?: { label: WhatsNewMessageKey; section: WhatsNewSection };
}

/**
 * Las páginas de «Novedades» (la tarjeta de Kevin en Syka Legacy): un brillo
 * con su par de tonos y un dibujo por página. Se muestra una única vez al
 * actualizar a una versión nueva.
 */
export const WHATS_NEW_PAGES: readonly WhatsNewPage[] = [
  { id: "capture", hues: [216, 266] },
  { id: "video", hues: [36, 298] },
  {
    id: "dictation",
    hues: [14, 312],
    link: { label: "dictation.link", section: "transcription" },
  },
  { id: "clipboard", hues: [288, 232] },
  { id: "performance", hues: [156, 208] },
];
