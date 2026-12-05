import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Check, Download, LoaderCircle, Trash2, X } from "lucide-react";
import { native, type Settings } from "./client";
import "./local-engine.css";

type LocalModel = { id: string; name: string; description: string; bytes: number; installed: boolean };
type Install = { phase: "" | "downloading" | "verifying" | "error"; model: string; downloaded: number; total: number; error: string };
type Status = { models: LocalModel[]; install: Install; device: string; loaded: string; error: string };

const size = (bytes: number) => bytes >= 1e9 ? `${(bytes / 1e9).toFixed(1)} GB` : `${Math.round(bytes / 1e6)} MB`;

/** Minimal monochrome Groq mark (clean geometry, no colored tile). */
export function GroqMark({ size: px = 15 }: { size?: number }) {
  return (
    <svg width={px} height={px} viewBox="0 0 24 24" fill="none" aria-hidden="true">
      <circle cx="12" cy="12" r="8.25" stroke="currentColor" strokeWidth="2.2" />
      <path d="M12 12h8.25" stroke="currentColor" strokeWidth="2.2" strokeLinecap="round" />
    </svg>
  );
}

// Apple SwiftUI segmented control (transitions.dev #16) + grouped local model catalog.
export function LocalEngine({
  settings,
  patch,
  onError,
  onReady,
  keyConfigured,
}: {
  settings: Settings;
  patch: (value: Partial<Settings>) => void;
  onError: (message: string) => void;
  onReady?: (ready: boolean) => void;
  keyConfigured?: boolean;
}) {
  const [status, setStatus] = useState<Status>();
  const engine = settings.transcriptionEngine ?? "groq";
  const selected = settings.localModel ?? "parakeet-v3";
  const busy = status?.install.phase === "downloading" || status?.install.phase === "verifying";
  const refresh = () => { if (native) void invoke<Status>("local_models").then(setStatus).catch(() => {}); };
  useEffect(refresh, []);

  // Poll only while a download runs or the model is still loading.
  useEffect(() => {
    if (!busy && !(engine === "local" && status && !status.loaded && !status.error && status.models.some(m => m.id === selected && m.installed))) return;
    const id = setInterval(refresh, 400);
    return () => clearInterval(id);
  }, [busy, engine, selected, status?.loaded]);

  const install = (id: string) => {
    void invoke("local_model_install", { id }).then(() => { refresh(); patch({ localModel: id }); }).catch(e => { refresh(); if (!String(e).includes("cancelada")) onError(String(e)); });
    setTimeout(refresh, 100);
  };
  const remove = (id: string) => void invoke("local_model_remove", { id }).then(refresh).catch(e => onError(String(e)));
  const ready = status?.models.find(m => m.id === selected)?.installed ?? false;
  useEffect(() => { onReady?.(ready); }, [ready]);

  // Sliding pill measurement (transitions.dev #16: snap on mount & resize, tween on click)
  const barRef = useRef<HTMLDivElement>(null);
  const pillRef = useRef<HTMLSpanElement>(null);
  const groqRef = useRef<HTMLButtonElement>(null);
  const localRef = useRef<HTMLButtonElement>(null);
  const mounted = useRef(false);

  useLayoutEffect(() => {
    const pill = pillRef.current;
    const tab = engine === "local" ? localRef.current : groqRef.current;
    if (!pill || !tab) return;
    const place = (instant: boolean) => {
      if (instant) {
        pill.style.transition = "none";
      }
      pill.style.transform = `translateX(${tab.offsetLeft}px)`;
      pill.style.width = `${tab.offsetWidth}px`;
      if (instant) {
        void pill.offsetWidth;
        pill.style.transition = "";
      }
    };
    place(!mounted.current);
    mounted.current = true;
    const onResize = () => place(true);
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, [engine]);

  return (
    <div className="local-engine">
      <div className="t-tabs" ref={barRef} role="tablist" aria-label="Motor de transcripción">
        <span className="t-tabs-pill" ref={pillRef} aria-hidden="true" />
        <button
          ref={groqRef}
          type="button"
          className="t-tab"
          role="tab"
          aria-selected={engine === "groq"}
          onClick={() => patch({ transcriptionEngine: "groq" })}
        >
          <GroqMark size={14} />
          <span>Groq en la nube</span>
        </button>
        <button
          ref={localRef}
          type="button"
          className="t-tab"
          role="tab"
          aria-selected={engine === "local"}
          onClick={() => patch({ transcriptionEngine: "local" })}
        >
          <span>Local en tu PC</span>
        </button>
      </div>

      <div className="engine-summary-line">
        {engine === "groq" ? (
          <>
            <span className="local-hint">Transcribe en la nube en milisegundos. Requiere clave API e internet.</span>
            {keyConfigured !== undefined && (
              <span className="swift-status" data-tone={keyConfigured ? "ok" : "warn"}>
                <i />{keyConfigured ? "Conectado" : "Sin clave"}
              </span>
            )}
          </>
        ) : (
          <>
            <span className="local-hint">
              {status?.loaded
                ? `Activo en ${status.device}. Libera RAM tras 10 min en reposo.`
                : "Privado y sin internet. Usa Vulkan si hay placa de video."}
            </span>
            {!status?.loaded && !status?.error && ready ? (
              <span className="swift-status"><LoaderCircle size={12} className="update-spinner" />Cargando…</span>
            ) : (
              <span className="swift-status" data-tone={ready ? "ok" : "warn"}>
                <i />{status?.loaded ? "En memoria" : ready ? "Instalado" : "Sin modelo"}
              </span>
            )}
          </>
        )}
      </div>

      {engine === "local" && (
        <>
          {status?.error && <p className="local-model-error">{status.error}</p>}
          <div className="swift-group">
            {(status?.models ?? []).map(model => {
              const current = status?.install.model === model.id ? status.install : undefined;
              const downloading = current && (current.phase === "downloading" || current.phase === "verifying");
              const percent = current && current.total ? Math.floor(current.downloaded / current.total * 100) : 0;
              return (
                <div className="local-model" key={model.id} data-selected={model.installed && selected === model.id}>
                  <button
                    className="local-model-pick"
                    disabled={!model.installed}
                    aria-pressed={selected === model.id}
                    onClick={() => patch({ localModel: model.id })}
                  >
                    <span className="local-model-radio">{model.installed && selected === model.id && <Check size={12} />}</span>
                    <span>
                      <strong>{model.name}</strong>
                      <small>{model.description}</small>
                    </span>
                  </button>
                  <span className="local-model-size">{size(model.bytes)}</span>
                  {downloading ? (
                    <button className="local-model-action" onClick={() => void invoke("local_model_cancel")} aria-label={`Cancelar descarga de ${model.name}`}>
                      <X size={14} />{current.phase === "verifying" ? "Verificando" : `${percent}%`}
                    </button>
                  ) : model.installed ? (
                    <button className="local-model-action" data-variant="ghost" disabled={busy} onClick={() => remove(model.id)} aria-label={`Borrar ${model.name}`}>
                      <Trash2 size={15} />
                    </button>
                  ) : (
                    <button className="local-model-action" disabled={busy || !native} onClick={() => install(model.id)}>
                      <Download size={14} />Instalar
                    </button>
                  )}
                  {downloading && <progress max={100} value={current.phase === "verifying" ? 100 : percent} aria-label={`Descarga de ${model.name}`} />}
                  {current?.phase === "error" && <p className="local-model-error">{current.error}</p>}
                </div>
              );
            })}
          </div>
        </>
      )}
    </div>
  );
}
