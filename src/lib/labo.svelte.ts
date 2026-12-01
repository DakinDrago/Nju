import { getCurrentWindow } from "@tauri-apps/api/window";
import { toast } from "svelte-sonner";

import { settings } from "./settings.svelte";

const TITLE_BASE = "Njū'";
const TITLE_LABO = "Njū' — Labo";

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/**
 * Habillage « Night Lab » du mode développeur.
 *
 * Le mode développeur est fonctionnel (lots, base SQLite) ; Night Lab n'est que
 * son ambiance : toute l'application bascule sur la palette nocturne, un voile
 * à iris + lattes accompagne l'entrée/sortie, et le titre de la fenêtre devient
 * « Njū' — Labo ».
 *
 * Au démarrage, `app.html` peint déjà l'ambiance (`data-mode="labo"` + rideau
 * `data-boot`) : `init()` la confirme sans animation puis retire le rideau.
 */
class LaboStore {
  /** Le mode développeur est-il actif (page Labo, lots, badge) ? */
  engaged = $state(false);
  /** La palette Night Lab est-elle appliquée (mode dev + ambiance cochée) ? */
  ambiance = $state(false);
  /** Phase du voile de transition (`idle` = aucun voile). */
  phase = $state<"idle" | "closing" | "opening">("idle");
  /** Sens de la transition en cours (iris qui s'ouvre ou se referme). */
  direction = $state<"in" | "out">("in");
  private booted = false;
  private busy = false;

  /** À appeler une fois les réglages chargés (layout racine). */
  init() {
    this.engaged = settings.data.devMode;
    this.applyPalette();
    this.booted = true;
    // Le rideau de démarrage a rempli son rôle : on le retire à la première frame.
    requestAnimationFrame(() => {
      document.documentElement.removeAttribute("data-boot");
      const boot = document.getElementById("nju-boot");
      if (!boot) return;
      boot.classList.add("is-leaving");
      setTimeout(() => boot.remove(), 300);
    });
    void this.syncTitle();
  }

  /** Origine de l'iris : position du clic sur l'interrupteur (coordonnées vue). */
  setOrigin(x: number, y: number) {
    const root = document.documentElement;
    root.style.setProperty("--labo-x", `${Math.round(x)}px`);
    root.style.setProperty("--labo-y", `${Math.round(y)}px`);
  }

  /** Réagit à un changement de mode développeur (idempotent). */
  sync(on: boolean) {
    if (!this.booted || on === this.engaged) return;
    // Sans ambiance Night Lab, il n'y a aucune palette à animer : on bascule
    // directement (l'iris n'aurait rien à révéler).
    if (!settings.data.laboAmbiance) {
      this.engaged = on;
      this.applyPalette();
      void this.syncTitle();
      toast.success(on ? "Mode Labo activé" : "Retour au mode normal");
      return;
    }
    void this.transition(on);
  }

  /** Réagit à l'interrupteur « Ambiance Night Lab » (bascule immédiate). */
  syncAmbiance() {
    if (!this.booted) return;
    this.applyPalette();
  }

  private async transition(on: boolean) {
    // Changement pendant une transition : on applique sans rejouer le voile.
    if (this.busy) {
      this.swap(on);
      return;
    }
    this.busy = true;
    this.direction = on ? "in" : "out";
    const motion = !matchMedia("(prefers-reduced-motion: reduce)").matches;
    try {
      if (motion) {
        // 0-300 ms : iris + lattes recouvrent l'écran ;
        this.phase = "closing";
        await wait(300);
        // 300 ms : bascule de la palette et du titre SOUS le voile ;
        this.swap(on);
        await wait(360);
        // 660-1080 ms : le voile se dissout, la cascade de la sidebar démarre.
        this.phase = "opening";
        await wait(420);
      } else {
        this.swap(on);
      }
    } finally {
      this.phase = "idle";
      this.busy = false;
      toast.success(on ? "Mode Labo activé" : "Retour au mode normal");
    }
  }

  private swap(on: boolean) {
    this.engaged = on;
    this.applyPalette();
    void this.syncTitle();
  }

  /// La palette ne dépend pas que du mode : elle peut être coupée (l'utilisateur
  /// garde alors son thème clair/sombre habituel, même dans le Labo).
  private applyPalette() {
    const on = this.engaged && settings.data.laboAmbiance;
    this.ambiance = on;
    const root = document.documentElement;
    if (on) root.dataset.mode = "labo";
    else delete root.dataset.mode;
  }

  /** Titre natif et titre du document (hors Tauri : seul le document change). */
  private async syncTitle() {
    const title = this.engaged ? TITLE_LABO : TITLE_BASE;
    document.title = title;
    try {
      await getCurrentWindow().setTitle(title);
    } catch {
      // Navigateur ou permissions absentes : le titre du document suffit.
    }
  }
}

export const labo = new LaboStore();
