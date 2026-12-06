import { type CSSProperties } from "react";
import { CaptureIcon, WHISPERA_ICONS } from "../capture-icons";
import { Icon } from "./whats-new-icon";
import { useWhatsNewMessages } from "./whats-new-messages";
import type { WhatsNewPageId } from "./whats-new-pages";

// Kevin's drawings from Syka Legacy adapted to Whispera's new release highlights.
// Keeps whats-new.css untouched and extends custom visuals via whispera-whats-new.css.

type Translate = ReturnType<typeof useWhatsNewMessages>;

const WAVE_LEVELS = [
  0.32, 0.58, 0.9, 0.62, 0.4, 0.74, 1, 0.66, 0.46, 0.82, 0.55, 0.36, 0.7,
  0.94, 0.5, 0.3,
];
const SCHEMES = ["light", "dark", "system"] as const;
const SCHEME_LABELS = { light: "art.tileGlass", dark: "art.tileCarbon", system: "art.tileSounds" } as const;
const SWATCHES = ["plain", "grain", "duo"] as const;

function cssVars(vars: Record<string, string | number>): CSSProperties {
  return vars as CSSProperties;
}

function ArtIcon({ name }: { name: string }) {
  return <Icon name={name} className="syka-wn-i" aria-hidden />;
}

/** Página 1 · Rendimiento y RAM: métricas reales medidas en reposo. */
function PerformanceArt({ t }: { t: Translate }) {
  return (
    <div className="syka-wn-activity syka-wn-glass">
      <div className="syka-wn-row">
        <ArtIcon name="Cpu" />
        <span className="syka-wn-shine">
          {t("art.cpuIdle")} <code>2,37 % → 0,05 %</code>
        </span>
        <span className="syka-wn-row-meta whispera-wn-good">{t("art.cpuDelta")}</span>
      </div>
      <div className="syka-wn-plan">
        <div className="syka-wn-row">
          <ArtIcon name="Gauge" />
          <span>{t("art.ramTitle")}</span>
          <span className="syka-wn-row-meta whispera-wn-good">{t("art.ramDelta")}</span>
        </div>
        <span className="syka-wn-progress">
          <span />
        </span>
      </div>
      <div className="syka-wn-row">
        <ArtIcon name="Layers" />
        <span>{t("art.wvProcs")}</span>
        <span className="syka-wn-row-meta">{t("art.wvDelta")}</span>
      </div>
      <div className="syka-wn-row" data-tone="quiet">
        <ArtIcon name="Check" />
        <span>{t("art.lowMem")}</span>
      </div>
    </div>
  );
}

/** Página 2 · ArchDock adaptativo en Carbón Mate con íconos reales de Whispera. */
function ArchDockArt({ t }: { t: Translate }) {
  return (
    <div className="whispera-wn-dock-scene">
      <div className="whispera-wn-edge-row" aria-hidden>
        <span className="whispera-wn-edge-pill" data-active="">{t("art.edgeBottom")}</span>
        <span className="whispera-wn-edge-pill">{t("art.edgeTop")}</span>
        <span className="whispera-wn-edge-pill">{t("art.edgeLeft")}</span>
        <span className="whispera-wn-edge-pill">{t("art.edgeRight")}</span>
      </div>
      <div className="whispera-wn-arch-mock" aria-hidden>
        <div className="whispera-wn-arch-top">
          <span className="whispera-wn-rec-dot" />
          <span className="whispera-wn-rec-time">01:24</span>
          <span className="whispera-wn-arch-btn"><CaptureIcon set={WHISPERA_ICONS.pause} name="pause" size={12} /></span>
          <span className="whispera-wn-arch-btn whispera-wn-arch-stop"><CaptureIcon set={WHISPERA_ICONS.stop} name="stop" size={12} /></span>
          <span className="whispera-wn-arch-btn"><CaptureIcon set={WHISPERA_ICONS.restart} name="restart" size={12} /></span>
          <span className="whispera-wn-arch-btn"><CaptureIcon set={WHISPERA_ICONS.camera} name="camera" size={12} /></span>
        </div>
        <div className="whispera-wn-arch-bar">
          <span className="whispera-wn-arch-btn"><CaptureIcon set={WHISPERA_ICONS.pointer} name="pointer" size={13} /></span>
          <span className="whispera-wn-arch-btn" data-active=""><CaptureIcon set={WHISPERA_ICONS.pen} name="pen" size={13} /></span>
          <span className="whispera-wn-arch-btn"><CaptureIcon set={WHISPERA_ICONS.arrow} name="arrow" size={13} /></span>
          <span className="whispera-wn-arch-btn"><CaptureIcon set={WHISPERA_ICONS.rectangle} name="rectangle" size={13} /></span>
          <span className="whispera-wn-arch-btn"><CaptureIcon set={WHISPERA_ICONS.text} name="text" size={13} /></span>
          <span className="whispera-wn-arch-btn"><CaptureIcon set={WHISPERA_ICONS.blur} name="blur" size={13} /></span>
          <span className="whispera-wn-arch-btn"><CaptureIcon set={WHISPERA_ICONS.undo} name="undo" size={13} /></span>
          <span className="whispera-wn-swatch-dot" />
          <span className="whispera-wn-arch-btn"><ArtIcon name="Minus" /></span>
        </div>
      </div>
      <div className="whispera-wn-caption">{t("art.dockHint")}</div>
    </div>
  );
}

/** Página 3 · Selector de monitor con forma real (horizontal + vertical) y contador rápido. */
function MonitorsArt({ t }: { t: Translate }) {
  return (
    <div className="whispera-wn-monitors syka-wn-glass" aria-hidden>
      <div className="whispera-wn-mon-stage">
        <div className="whispera-wn-mon-card" data-shape="landscape" data-active="">
          <div className="whispera-wn-mon-head">
            <span className="whispera-wn-mon-key">1</span>
            <i className="whispera-wn-mon-dot" />
          </div>
          <div className="whispera-wn-mon-meta">
            <b>{t("art.monPrimary")}</b>
            <small>2560 × 1440</small>
          </div>
        </div>
        <div className="whispera-wn-mon-card" data-shape="portrait">
          <div className="whispera-wn-mon-head">
            <span className="whispera-wn-mon-key">2</span>
          </div>
          <div className="whispera-wn-mon-meta">
            <b>{t("art.monSecondary")}</b>
            <small>1080 × 1920</small>
          </div>
        </div>
      </div>
      <div className="whispera-wn-mon-foot">
        <span>{t("art.freeArea")}</span>
        <span className="whispera-wn-count-chip">{t("art.countdown")}</span>
      </div>
    </div>
  );
}

/** Página 4 · Ajustes Liquid Glass, Carbón Mate y Sonidos renovados. */
function GlassArt({ t }: { t: Translate }) {
  return (
    <div className="syka-wn-look">
      <div className="syka-wn-tiles">
        {SCHEMES.map((scheme) => (
          <span key={scheme} className="syka-wn-tile" data-scheme={scheme}>
            <span className="syka-wn-window">
              <span className="syka-wn-window-side" />
              <span className="syka-wn-window-main">
                <span className="syka-wn-window-bar" />
              </span>
            </span>
            <span className="syka-wn-tile-label">{t(SCHEME_LABELS[scheme])}</span>
          </span>
        ))}
      </div>
      <div className="syka-wn-panel syka-wn-glass">
        <div className="syka-wn-row">
          <span>{t("art.acrylic")}</span>
          <span className="syka-wn-swatches">
            {SWATCHES.map((swatch) => (
              <span
                key={swatch}
                data-swatch={swatch}
                data-active={swatch === "grain" ? "" : undefined}
              />
            ))}
          </span>
        </div>
        <div className="syka-wn-row">
          <span>{t("art.scale")}</span>
          <span className="syka-wn-slider">
            <span />
          </span>
        </div>
        <div className="syka-wn-row">
          <span>{t("art.animations")}</span>
          <span className="syka-wn-switch" />
        </div>
      </div>
    </div>
  );
}

/** Página 5 · Dictado instantáneo con FLAC en Rust puro y cierre limpio. */
function DictationFastArt({ t }: { t: Translate }) {
  return (
    <div className="syka-wn-composer syka-wn-glass">
      <div className="syka-wn-input">
        <span className="syka-wn-typed">{t("art.dictated")}</span>
        <span className="syka-wn-caret" />
      </div>
      <div className="syka-wn-actions">
        <span className="syka-wn-wave">
          {WAVE_LEVELS.map((level, index) => (
            <span
              key={index}
              style={cssVars({ "--i": index, "--level": level })}
            />
          ))}
        </span>
        <span className="syka-wn-chip" data-quiet="">
          {t("art.engineChip")}
        </span>
        <span className="syka-wn-send">
          <span className="syka-wn-stop" />
        </span>
      </div>
    </div>
  );
}

export function WhatsNewArt({ page }: { page: WhatsNewPageId }) {
  const t = useWhatsNewMessages();
  switch (page) {
    case "performance":
      return <PerformanceArt t={t} />;
    case "archdock":
      return <ArchDockArt t={t} />;
    case "monitors":
      return <MonitorsArt t={t} />;
    case "glass":
      return <GlassArt t={t} />;
    case "dictation":
      return <DictationFastArt t={t} />;
  }
}
