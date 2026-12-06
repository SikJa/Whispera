import type { WhatsNewMessageKey } from "./whats-new-messages";

/** Partes de Configuración a las que lleva el enlace de una página. */
export type WhatsNewSection = "transcription" | "appearance";

export type WhatsNewPageId = "performance" | "archdock" | "monitors" | "glass" | "dictation";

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
  { id: "performance", hues: [156, 208] },
  { id: "archdock", hues: [216, 266] },
  { id: "monitors", hues: [36, 298] },
  {
    id: "glass",
    hues: [288, 232],
    link: { label: "glass.link", section: "appearance" },
  },
  {
    id: "dictation",
    hues: [14, 312],
    link: { label: "dictation.link", section: "transcription" },
  },
];
