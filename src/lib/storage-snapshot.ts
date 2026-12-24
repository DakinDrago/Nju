import { invoke } from "@tauri-apps/api/core";

/**
 * Instantané du `localStorage` — préparation à une migration d'`identifier`.
 *
 * Le profil WebView (et donc le `localStorage`) suit l'`identifier` Tauri :
 * si l'`identifier` change un jour, la nouvelle version démarrerait sans
 * réglages. Pour éviter cette perte, l'interface écrit régulièrement, dans
 * le dossier de données (`storage-snapshot.json`), une copie des clés
 * `nju-*` et `selected-microphone`.
 *
 * Rien ne lit ce fichier pour l'instant : la restauration appartient à la
 * version qui changera l'`identifier`. Échec silencieux : hors Tauri
 * (navigateur dev) ou en cas d'erreur disque, l'application reste utilisable
 * telle quelle.
 */

/** Clés reprises dans l'instantané (toutes celles écrites par l'app). */
export const SNAPSHOT_KEYS = [
  "nju-engines",
  "nju-settings",
  "nju-theme",
  "nju-palette",
  "nju-window-geometry",
  "nju-last-seen-version",
  "selected-microphone",
] as const;

let timer: ReturnType<typeof setTimeout> | null = null;

/** Copie le `localStorage` courant vers le dossier de données du backend. */
export function buildSnapshot(): string {
  const entries: Record<string, string> = {};
  try {
    for (const key of SNAPSHOT_KEYS) {
      const value = localStorage.getItem(key);
      if (value !== null) entries[key] = value;
    }
  } catch {
    // Stockage indisponible : on écrit ce qu'on a pu lire (souvent rien).
  }
  return JSON.stringify(entries);
}

/** Écrit l'instantané (débounce : les sauvegardes sont fréquentes). */
export function persistStorageSnapshot(): void {
  if (timer !== null) clearTimeout(timer);
  timer = setTimeout(() => {
    timer = null;
    void invoke("save_storage_snapshot", { snapshot: buildSnapshot() }).catch(() => {});
  }, 300);
}

/** Écrit l'instantané immédiatement (avant fermeture de la fenêtre). */
export function flushStorageSnapshot(): void {
  if (timer !== null) {
    clearTimeout(timer);
    timer = null;
  }
  void invoke("save_storage_snapshot", { snapshot: buildSnapshot() }).catch(() => {});
}
