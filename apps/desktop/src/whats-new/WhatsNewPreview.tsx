import { useState } from "react";
import SykaWhatsNew from "./SykaWhatsNew";
import type { WhatsNewSection } from "./whats-new-pages";

/**
 * Vista previa aislada de la tarjeta «Novedades» para revisar cada página
 * directamente en el navegador interno antes de publicar el release.
 */
export default function WhatsNewPreview() {
  const [open, setOpen] = useState(true);
  const [session, setSession] = useState(1);
  const [notice, setNotice] = useState("Usá Siguiente/Atrás, flechas del teclado o los puntitos para recorrer las 5 páginas.");

  const reopen = () => {
    setSession((s) => s + 1);
    setOpen(true);
  };

  const handleLink = (section: WhatsNewSection) => {
    setNotice(`Enlace activado: abriría Ajustes › ${section === "appearance" ? "Apariencia" : "Transcripción"}.`);
    setOpen(false);
  };

  return (
    <div
      style={{
        minHeight: "100vh",
        display: "flex",
        flexDirection: "column",
        alignItems: "center",
        justifyContent: "center",
        gap: 16,
        padding: 24,
        background:
          "radial-gradient(circle at 22% 18%, #2e2038 0%, #16141d 48%, #0d0d11 100%)",
        color: "#f5f5f7",
        fontFamily: "'Instrument Sans Variable', 'Segoe UI', sans-serif",
      }}
    >
      <div
        style={{
          position: "fixed",
          top: 16,
          left: "50%",
          transform: "translateX(-50%)",
          zIndex: 120,
          display: "inline-flex",
          alignItems: "center",
          gap: 10,
          padding: "7px 12px",
          borderRadius: 12,
          background: "rgba(22, 22, 24, 0.92)",
          border: "1px solid rgba(255, 255, 255, 0.14)",
          fontSize: 12,
          color: "rgba(245, 245, 247, 0.82)",
        }}
      >
        <span>{notice}</span>
        {!open && (
          <button
            type="button"
            onClick={reopen}
            style={{
              padding: "4px 10px",
              borderRadius: 8,
              border: "1px solid #0a84ff",
              background: "rgba(10, 132, 255, 0.22)",
              color: "#fff",
              fontSize: 12,
              fontWeight: 600,
              cursor: "pointer",
            }}
          >
            Volver a abrir tarjeta
          </button>
        )}
      </div>

      <SykaWhatsNew
        key={session}
        open={open}
        onClose={() => {
          setOpen(false);
          setNotice("Tarjeta cerrada (se marcaría vista para esta versión y no vuelve a salir sola).");
        }}
        onOpenSettings={handleLink}
      />
    </div>
  );
}
