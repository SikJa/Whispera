import SykaWhatsNew from "./SykaWhatsNew";
import { closeWhatsNew, useWhatsNew } from "./whats-new-store";
import type { WhatsNewSection } from "./whats-new-pages";

/**
 * «Novedades» solo se abre cuando el usuario la pide desde Actualizaciones › Ver novedades.
 */
export function WhatsNewHost({ onOpenSettings }: { version: string; onOpenSettings: (section: WhatsNewSection) => void }) {
  const { open, session } = useWhatsNew();
  return <SykaWhatsNew key={session} open={open} onClose={closeWhatsNew} onOpenSettings={onOpenSettings} />;
}
