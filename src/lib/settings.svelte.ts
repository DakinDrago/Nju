import { invoke } from "@tauri-apps/api/core";
import { persistStorageSnapshot } from "./storage-snapshot";

export type Settings = {
  /** Copie auto de la transcription dans le presse-papiers */
  copyAuto: boolean;
  /** Taille max d'un fichier déposé (Mo) */
  maxFileMB: number;
  /** Durée min d'un enregistrement micro (s) */
  minRecordSec: number;
  /** Export : uniquement les transcriptions corrigées */
  correctedOnly: boolean;
  /** Langue ISO 639-3 pour l'export du dataset */
  language: string;
  /** Locuteur pour l'export du dataset */
  speaker: string;
  /** Découpage des longs audios : durée max par morceau (s) */
  chunkSecs: number;
  /** Poids du modèle de langue KenLM (0 = ignore le score de langue) */
  lmWeight: number;
  /** Bonus par mot complété avec le modèle de langue (log naturel) */
  lmWordBonus: number;
  /** Taille du faisceau CTC quand un modèle de langue est présent */
  lmBeamSize: number;
  /** Timeout du test de connexion serveur (s) */
  serverTestTimeout: number;
  /** Timeout de la transcription serveur (s) */
  serverTranscribeTimeout: number;
  /** Nombre d'entrées chargées dans l'historique */
  historyLimit: number;
  /** Fermer = masquer en fond (tray) au lieu de quitter */
  runInBackground: boolean;
  /** Raccourci global actif ou non */
  hotkeyEnabled: boolean;
  /** Raccourci global (ex. "Ctrl+Shift+Space") */
  hotkey: string;
  /**
   * Mode développeur (Labo) : débloque la page /labo et le thème « Night Lab ».
   * Défaut : false. Le Labo reste utilisable si le thème est désactivé plus tard.
   */
  devMode: boolean;
  /** Palette « Night Lab » appliquée tant que le mode développeur est actif */
  laboAmbiance: boolean;
};

const KEY = "nju-settings";

const defaults: Settings = {
  copyAuto: true,
  maxFileMB: 200,
  minRecordSec: 0.3,
  correctedOnly: true,
  language: "fmp",
  speaker: "speaker_001",
  chunkSecs: 25,
  lmWeight: 0.5,
  lmWordBonus: 0,
  lmBeamSize: 8,
  serverTestTimeout: 5,
  serverTranscribeTimeout: 120,
  historyLimit: 100,
  runInBackground: true,
  hotkeyEnabled: true,
  hotkey: "Ctrl+Shift+Space",
  devMode: false,
  laboAmbiance: true,
};

function sanitizeNumber(v: unknown, fallback: number, min: number, max: number): number {
  const n = typeof v === "number" ? v : Number(v);
  if (!Number.isFinite(n)) return fallback;
  return Math.min(max, Math.max(min, n));
}

function sanitize(saved: Partial<Settings>): Settings {
  return {
    copyAuto: typeof saved.copyAuto === "boolean" ? saved.copyAuto : defaults.copyAuto,
    maxFileMB: sanitizeNumber(saved.maxFileMB, defaults.maxFileMB, 10, 512),
    minRecordSec: sanitizeNumber(saved.minRecordSec, defaults.minRecordSec, 0.1, 5),
    correctedOnly: typeof saved.correctedOnly === "boolean" ? saved.correctedOnly : defaults.correctedOnly,
    language:
      typeof saved.language === "string" && saved.language.trim()
        ? saved.language.trim().slice(0, 16)
        : defaults.language,
    speaker:
      typeof saved.speaker === "string" && saved.speaker.trim()
        ? saved.speaker.trim().slice(0, 64)
        : defaults.speaker,
    chunkSecs: sanitizeNumber(saved.chunkSecs, defaults.chunkSecs, 5, 120),
    lmWeight: sanitizeNumber(saved.lmWeight, defaults.lmWeight, 0, 5),
    lmWordBonus: sanitizeNumber(saved.lmWordBonus, defaults.lmWordBonus, -10, 10),
    lmBeamSize: Math.round(sanitizeNumber(saved.lmBeamSize, defaults.lmBeamSize, 1, 32)),
    serverTestTimeout: Math.round(sanitizeNumber(saved.serverTestTimeout, defaults.serverTestTimeout, 1, 120)),
    serverTranscribeTimeout: Math.round(
      sanitizeNumber(saved.serverTranscribeTimeout, defaults.serverTranscribeTimeout, 10, 1800),
    ),
    historyLimit: Math.round(sanitizeNumber(saved.historyLimit, defaults.historyLimit, 10, 1000)),
    runInBackground: typeof saved.runInBackground === "boolean" ? saved.runInBackground : defaults.runInBackground,
    hotkeyEnabled: typeof saved.hotkeyEnabled === "boolean" ? saved.hotkeyEnabled : defaults.hotkeyEnabled,
    hotkey:
      typeof saved.hotkey === "string" && saved.hotkey.trim()
        ? saved.hotkey.trim().slice(0, 64)
        : defaults.hotkey,
    devMode: typeof saved.devMode === "boolean" ? saved.devMode : defaults.devMode,
    laboAmbiance:
      typeof saved.laboAmbiance === "boolean" ? saved.laboAmbiance : defaults.laboAmbiance,
  };
}

class SettingsStore {
  data = $state<Settings>({ ...defaults });
  /** false tant que localStorage n'a pas été lu (évite un flash de thème/route). */
  ready = $state(false);

  /** Charge depuis localStorage puis applique les réglages côté natif (hotkey, tray). */
  async init() {
    try {
      const raw = localStorage.getItem(KEY);
      if (raw) this.data = sanitize({ ...defaults, ...JSON.parse(raw) });
    } catch {
      this.data = { ...defaults };
    } finally {
      this.ready = true;
    }
    await this.applyNative();
  }

  /** Applique les réglages qui vivent côté natif (raccourci, comportement fermeture). */
  async applyNative() {
    try {
      await invoke("set_hotkey", { enabled: this.data.hotkeyEnabled, shortcut: this.data.hotkey });
    } catch (e) {
      console.error("Raccourci global non appliqué:", e);
    }
    try {
      await invoke("set_run_in_background", { enabled: this.data.runInBackground });
    } catch (e) {
      console.error("Comportement fermeture non appliqué:", e);
    }
    await this.applyLocalLm();
  }

  /** Applique les réglages de décodage KenLM au moteur local (sans recharger le modèle). */
  async applyLocalLm() {
    try {
      await invoke("set_local_lm_params", {
        lmWeight: this.data.lmWeight,
        lmWordBonus: this.data.lmWordBonus,
        lmBeamSize: this.data.lmBeamSize,
      });
    } catch (e) {
      console.error("Réglages KenLM non appliqués:", e);
    }
  }

  update(patch: Partial<Settings>) {
    this.data = sanitize({ ...this.data, ...patch });
    try {
      localStorage.setItem(KEY, JSON.stringify(this.data));
    } catch {}
    persistStorageSnapshot();
    void this.applyLocalLm();
  }

  reset() {
    this.data = { ...defaults };
    try {
      localStorage.setItem(KEY, JSON.stringify(this.data));
    } catch {}
    persistStorageSnapshot();
    void this.applyNative();
  }
}

export const settings = new SettingsStore();
export const SETTINGS_DEFAULTS = defaults;
