import { type CSSProperties } from "react";
import { CaptureIcon, WHISPERA_ICONS } from "../capture-icons";
import { Icon } from "./whats-new-icon";
import { useWhatsNewMessages } from "./whats-new-messages";
import type { WhatsNewPageId } from "./whats-new-pages";

type Translate = ReturnType<typeof useWhatsNewMessages>;

const WAVE_LEVELS = [
  0.32, 0.58, 0.9, 0.62, 0.4, 0.74, 1, 0.66, 0.46, 0.82, 0.55, 0.36, 0.7,
  0.94, 0.5, 0.3,
];

function ArtIcon({ name }: { name: string }) {
  return <Icon name={name} className="syka-wn-i" aria-hidden />;
}

function CaptureArt({ t }: { t: Translate }) {
  return (
    <div className="whispera-wn-capture">
      <div className="whispera-wn-capture-area">
        <CaptureIcon set={WHISPERA_ICONS.arrow} name="arrow" size={40} />
      </div>
      <div className="whispera-wn-capture-controls syka-wn-glass">
        <kbd>{t("art.printScreen")}</kbd>
        <ArtIcon name="ArrowRight" />
        <kbd>Ctrl+C</kbd>
      </div>
    </div>
  );
}

function VideoArt({ t }: { t: Translate }) {
  return (
    <div className="whispera-wn-video">
      <div className="whispera-wn-monitor-dock">
        <span className="whispera-wn-monitor-option">
          <span className="whispera-wn-monitor-glyph">
            <span className="whispera-wn-monitor-current" />
          </span>
          {t("art.monitor", { number: 1 })}
        </span>
        <span className="whispera-wn-monitor-option">
          <span className="whispera-wn-monitor-glyph" data-portrait="" />
          {t("art.monitor", { number: 2 })}
        </span>
        <span className="whispera-wn-monitor-hint">
          <span>{t("art.monitorDragArea")}</span>
          <kbd>Esc</kbd>
        </span>
      </div>
    </div>
  );
}

function DictationArt({ t }: { t: Translate }) {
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
              style={{ "--i": index, "--level": level } as CSSProperties}
            />
          ))}
        </span>
        <span className="syka-wn-chip" data-quiet="">
          <ArtIcon name="Mic" />
        </span>
        <span className="syka-wn-send">
          <span className="syka-wn-stop" />
        </span>
      </div>
    </div>
  );
}

function ClipboardArt({ t }: { t: Translate }) {
  return (
    <div className="whispera-wn-clipboard syka-wn-glass">
      <div className="syka-wn-row">
        <ArtIcon name="ListView" />
        <span>{t("art.clipboard")}</span>
      </div>
      <div className="whispera-wn-thumbnails">
        <span />
        <span />
        <span />
      </div>
    </div>
  );
}

function PerformanceArt({ t }: { t: Translate }) {
  return (
    <div className="syka-wn-activity syka-wn-glass">
      <div className="syka-wn-row">
        <ArtIcon name="Cpu" />
        <span className="syka-wn-shine">{t("art.cpuIdle")}</span>
        <span className="syka-wn-row-meta whispera-wn-good">{t("art.cpuStatus")}</span>
      </div>
      <div className="syka-wn-row">
        <ArtIcon name="Gauge" />
        <span>{t("art.ramTitle")}</span>
        <span className="syka-wn-row-meta whispera-wn-good">{t("art.ramStatus")}</span>
      </div>
    </div>
  );
}

export function WhatsNewArt({ page }: { page: WhatsNewPageId }) {
  const t = useWhatsNewMessages();
  switch (page) {
    case "capture":
      return <CaptureArt t={t} />;
    case "video":
      return <VideoArt t={t} />;
    case "dictation":
      return <DictationArt t={t} />;
    case "clipboard":
      return <ClipboardArt t={t} />;
    case "performance":
      return <PerformanceArt t={t} />;
  }
}
