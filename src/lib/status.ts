import type { EngineState } from "./engines.svelte";

/** Tons sémantiques partagés par les badges, pastilles et encarts. */
export type Tone = "ok" | "warn" | "danger" | "info" | "neutral" | "busy";

export const TONE_DOT: Record<Tone, string> = {
  ok: "bg-ok",
  warn: "bg-warn",
  danger: "bg-danger",
  info: "bg-info",
  neutral: "bg-border-strong",
  busy: "bg-warn",
};

/** Pastille de statut d'un moteur (local ou serveur). */
export function engineTone(state: EngineState): Tone {
  switch (state) {
    case "online":
      return "ok";
    case "checking":
      return "busy";
    case "offline":
      return "danger";
    default:
      return "neutral";
  }
}

/**
 * Libellé lisible d'un état moteur. Un modèle local se « charge » et est
 * « prêt » ; un serveur se « teste » et est « en ligne ».
 */
export function engineLabel(state: EngineState, kind: "local" | "server"): string {
  switch (state) {
    case "online":
      return kind === "local" ? "Prêt" : "En ligne";
    case "checking":
      return kind === "local" ? "Chargement…" : "Test en cours…";
    case "offline":
      return kind === "local" ? "Échec du chargement" : "Hors ligne";
    default:
      return kind === "local" ? "Non chargé" : "Non testé";
  }
}

/** Statut d'une transcription de l'historique. */
export type HistoryStatus = "original" | "pending" | "corrected";

export const HISTORY_STATUS_LABEL: Record<HistoryStatus, string> = {
  corrected: "Corrigé",
  pending: "À corriger",
  original: "Original",
};

export const HISTORY_STATUS_TONE: Record<HistoryStatus, Tone> = {
  corrected: "ok",
  pending: "warn",
  original: "neutral",
};
