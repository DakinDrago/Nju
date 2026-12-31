import { getCurrentWindow } from "@tauri-apps/api/window";
import { toast } from "svelte-sonner";

import { settings } from "./settings.svelte";

const TITLE_BASE = "Njū'";
const TITLE_LABO = "Njū' — Labo";

/**
 * Durées de la transition Night Lab, en millisecondes. Elles sont publiées en
 * variables CSS (`--labo-cover`, `--labo-hold`, `--labo-reveal`) pour que le
 * store et l'animation restent strictement synchronisés : le changement de
 * palette n'a lieu que lorsque le voile couvre déjà tout l'écran, et le voile
 * n'est retiré qu'une fois le fondu terminé.
 */
const TIMING = { cover: 140, hold: 60, reveal: 220 } as const;

const wait = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

/**
 * Habillage « Night Lab » du mode développeur.
 *
 * Le mode développeur est fonctionnel (lots, base SQLite) ; Night Lab n'est que
 * son ambiance : toute l'application bascule sur la palette nocturne, un voile
 * en fondu accompagne l'entrée/sortie, et le titre de la fenêtre devient
 * « Njū' — Labo ». Sans ambiance, la bascule reste immédiate côté palette et
 * seules les zones qui apparaissent (Labo, Lots, badge) s'animent.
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
  phase = $state<"idle" | "closing" | "holding" | "opening">("idle");
  private booted = false;
  private busy = false;

  /** À appeler une fois les réglages chargés (layout racine). */
  init() {
    this.publishTiming();
    this.applyWanted();
    this.booted = true;
    // Le rideau de démarrage a rempli son rôle : on le retire à la première frame.
    requestAnimationFrame(() => {
      document.documentElement.removeAttribute("data-boot");
      const boot = document.getElementById("nju-boot");
      if (!boot) return;
      boot.classList.add("is-leaving");
      setTimeout(() => boot.remove(), 300);
    });
  }

  /**
   * Réconcilie l'affichage avec les réglages courants (idempotent). Appelé dès
   * que `devMode` ou `laboAmbiance` change.
   */
  reconcile() {
    if (!this.booted || this.busy) return;
    if (!this.hasPending()) return;
    if (this.needsVeil() && this.motionAllowed()) {
      void this.runVeil();
      return;
    }
    const wasEngaged = this.engaged;
    this.applyWanted();
    if (this.engaged !== wasEngaged) this.announce();
  }

  /** Conservé pour le layout : un changement de `devMode` déclenche la réconciliation. */
  sync(_on?: boolean) {
    this.reconcile();
  }

  /** Conservé pour le layout : un changement d'ambiance déclenche la réconciliation. */
  syncAmbiance() {
    this.reconcile();
  }

  private wantedEngaged() {
    return settings.data.devMode;
  }

  private wantedAmbiance() {
    return settings.data.devMode && settings.data.laboAmbiance;
  }

  private hasPending() {
    return this.wantedEngaged() !== this.engaged || this.wantedAmbiance() !== this.ambiance;
  }

  /** Seul un changement de palette mérite le voile plein écran. */
  private needsVeil() {
    return this.wantedAmbiance() !== this.ambiance;
  }

  private motionAllowed() {
    return (
      typeof matchMedia !== "function" || !matchMedia("(prefers-reduced-motion: reduce)").matches
    );
  }

  private publishTiming() {
    const style = document.documentElement.style;
    style.setProperty("--labo-cover", `${TIMING.cover}ms`);
    style.setProperty("--labo-hold", `${TIMING.hold}ms`);
    style.setProperty("--labo-reveal", `${TIMING.reveal}ms`);
  }

  /** Applique l'état le plus récent des réglages (palette, data-mode, titre). */
  private applyWanted() {
    this.engaged = this.wantedEngaged();
    this.ambiance = this.wantedAmbiance();
    const root = document.documentElement;
    if (this.ambiance) root.dataset.mode = "labo";
    else delete root.dataset.mode;
    void this.syncTitle();
  }

  private announce() {
    toast.success(this.engaged ? "Mode Labo activé" : "Retour au mode normal");
  }

  /**
   * Voile Night Lab : fondu court vers un scrim graphite, bascule de la palette
   * sous le voile opaque, puis fondu de retour. Les réglages sont relus à chaque
   * étape : si l'utilisateur rebascule pendant la transition, la cible la plus
   * récente gagne, sans voile bloqué ni toast obsolète.
   */
  private async runVeil() {
    this.busy = true;
    const engagedAtStart = this.engaged;
    try {
      while (this.hasPending()) {
        // Pendant la transition, un réglage peut n'avoir modifié que le mode
        // développeur (sans palette) : on applique directement.
        if (!this.needsVeil()) {
          this.applyWanted();
          break;
        }
        this.phase = "closing";
        await wait(TIMING.cover);

        // Le voile est entièrement opaque : on bascule la palette et le titre.
        this.applyWanted();
        this.phase = "holding";
        await wait(TIMING.hold);

        this.phase = "opening";
        await wait(TIMING.reveal);
        this.phase = "idle";
      }
    } finally {
      this.phase = "idle";
      this.busy = false;
      if (this.hasPending()) {
        // Dernier changement arrivé pendant la frame de sortie : on enchaîne.
        this.reconcile();
        return;
      }
      if (this.engaged !== engagedAtStart) this.announce();
    }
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
