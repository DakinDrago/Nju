import { get, writable } from "svelte/store";

/**
 * Demande de bascule d'enregistrement émise par le raccourci global.
 *
 * Le raccourci est écouté une seule fois dans le layout (`+layout.svelte`),
 * qui peut se trouver sur n'importe quelle page. La page d'accueil consomme la
 * demande (y compris si elle se monte après la navigation) : le compteur est
 * conservé au niveau du module, il survit donc au démontage de la page.
 */
export const toggleRequests = writable(0);

let handled = 0;

/** Émet une demande de bascule (raccourci global). */
export function requestRecordingToggle() {
  toggleRequests.update((n) => n + 1);
}

/** Vrai une seule fois par demande, quel que soit le moment du montage. */
export function consumeRecordingToggle(): boolean {
  const current = get(toggleRequests);
  if (current === handled) return false;
  handled = current;
  return true;
}
