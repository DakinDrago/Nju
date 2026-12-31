import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

import { engines, folderOf, type ActiveEngine } from "./engines.svelte";
import { stepIndex } from "./labo-nav";
import { settings } from "./settings.svelte";
import { nfc } from "./text";
import {
  SAMPLE_RATE,
  cancelTranscription,
  runTranscription,
  type TranscriptionResult,
} from "./transcribe";

/** Un lot, avec ses compteurs par statut (voir `batch_list_jobs`). */
export type JobSummary = {
  id: string;
  name: string;
  sourceDir: string;
  recursive: boolean;
  engineId: string;
  language: string;
  speaker: string;
  createdAt: string;
  total: number;
  pending: number;
  original: number;
  corrected: number;
  failed: number;
};

export type ItemStatus = "pending" | "original" | "corrected" | "failed";

/** Un fichier du lot (voir `batch_list_items`). */
export type BatchItem = {
  id: string;
  jobId: string;
  sourcePath: string;
  relativePath: string;
  fileName: string;
  sizeBytes: number;
  durationSec: number | null;
  sampleRate: number | null;
  originalText: string;
  correctedText: string;
  status: ItemStatus;
  error: string | null;
  updatedAt: string | null;
};

/** Compteurs par statut du périmètre courant (lot + recherche). */
export type StatusCounts = {
  pending: number;
  original: number;
  corrected: number;
  failed: number;
  total: number;
};

export type ItemPage = { items: BatchItem[]; total: number; counts: StatusCounts };
export type ScanSummary = { added: number; missing: number; total: number };
export type BatchExportOptions = {
  language: string;
  speaker: string;
  copyAudio: boolean;
  includeOriginal: boolean;
};
export type ExportSummary = {
  path: string;
  exported: number;
  skippedMissing: number;
  skippedEmpty: number;
};

/** Filtres de la file, alignés sur `filter_clause` côté Rust. */
export type BatchFilter = "all" | "pending" | "original" | "corrected" | "failed";

const sleep = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

/** Retrouve le moteur mémorisé dans un lot (modèle local ou serveur). */
export function resolveEngine(id: string): ActiveEngine | null {
  if (!id) return null;
  if (id.startsWith("local:")) {
    const folder = id.slice("local:".length);
    const model = engines.locals.find((m) => m.id === folder);
    return model ? { kind: "local", id, name: model.name } : null;
  }
  const server = engines.servers.find((s) => s.id === id);
  return server ? { kind: "server", ...server } : null;
}

class BatchStore {
  jobs = $state<JobSummary[]>([]);
  job = $state<JobSummary | null>(null);
  items = $state<BatchItem[]>([]);
  total = $state(0);
  /** Compteurs des onglets, calculés par le backend avec la recherche courante. */
  counts = $state<StatusCounts>({ pending: 0, original: 0, corrected: 0, failed: 0, total: 0 });
  filter = $state<BatchFilter>("all");
  search = $state("");
  offset = $state(0);
  readonly limit = 100;

  selectedId = $state<string | null>(null);
  selected = $derived(this.items.find((i) => i.id === this.selectedId) ?? null);
  /** Navigation : sauter les fichiers déjà corrigés (réglage de session). */
  skipCorrected = $state(false);

  running = $state(false);
  paused = $state(false);
  /** Arrêt demandé : la file s'arrête après le fichier courant. */
  stopping = $state(false);
  currentId = $state<string | null>(null);
  currentItem = $state<BatchItem | null>(null);
  processed = $state(0);
  /** Morceaux du fichier en cours (moteur local) : 0 tant que rien n'a commencé. */
  chunkDone = $state(0);
  chunkTotal = $state(0);
  lastError = $state<string | null>(null);
  /** Jeton d'ouverture : une réponse de lot périmée n'écrase pas la plus récente. */
  private openSeq = 0;

  /** Progression du lot (items terminés / total). */
  done = $derived(
    this.job ? this.job.total - this.job.pending - this.job.failed : 0,
  );
  /** Moteur du lot, s'il est toujours installé. */
  engine = $derived(this.job ? resolveEngine(this.job.engineId) : null);
  engineLabel = $derived(
    this.engine
      ? this.engine.kind === "local"
        ? `Local : ${this.engine.name}`
        : `Serveur : ${this.engine.name}`
      : "Moteur introuvable",
  );

  // --- Lots -------------------------------------------------------------

  async refreshJobs() {
    this.jobs = await invoke<JobSummary[]>("batch_list_jobs");
  }

  async createJob(input: {
    sourceDir: string;
    recursive: boolean;
    engineId: string;
    language: string;
    speaker: string;
    name: string;
  }) {
    const job = await invoke<JobSummary>("batch_create_job", input);
    await this.refreshJobs();
    await this.openJob(job.id);
    return job;
  }

  /** Affecte le lot courant et garde la liste latérale alignée sur ses compteurs. */
  private setJob(job: JobSummary) {
    this.job = job;
    const index = this.jobs.findIndex((j) => j.id === job.id);
    if (index >= 0) this.jobs[index] = job;
  }

  async openJob(id: string) {
    if (this.running) return;
    const seq = ++this.openSeq;
    const job = await invoke<JobSummary>("batch_get_job", { jobId: id });
    if (seq !== this.openSeq) return;
    this.setJob(job);
    this.filter = "all";
    this.search = "";
    this.offset = 0;
    this.selectedId = null;
    this.processed = 0;
    await this.refreshItems();
  }

  async refreshJob() {
    if (!this.job) return;
    this.setJob(await invoke<JobSummary>("batch_get_job", { jobId: this.job.id }));
  }

  async deleteJob(id: string) {
    if (this.running) return;
    await invoke("batch_delete_job", { jobId: id });
    if (this.job?.id === id) {
      this.job = null;
      this.items = [];
      this.total = 0;
      this.counts = { pending: 0, original: 0, corrected: 0, failed: 0, total: 0 };
      this.selectedId = null;
    }
    await this.refreshJobs();
  }

  /** Purge tous les lots du Labo (les fichiers source restent intacts). */
  async deleteAll() {
    if (this.running) return;
    this.openSeq++;
    await invoke("batch_delete_all");
    this.lastError = null;
    this.currentId = null;
    this.currentItem = null;
    this.jobs = [];
    this.job = null;
    this.items = [];
    this.total = 0;
    this.counts = { pending: 0, original: 0, corrected: 0, failed: 0, total: 0 };
    this.selectedId = null;
    this.processed = 0;
  }

  async rescan() {
    if (!this.job) return { added: 0, missing: 0 };
    const summary = await invoke<ScanSummary>("batch_rescan_job", { jobId: this.job.id });
    await this.refreshJob();
    await this.refreshItems();
    return { added: summary.added, missing: summary.missing };
  }

  // --- File -------------------------------------------------------------

  async refreshItems(): Promise<void> {
    if (!this.job) return;
    const jobId = this.job.id;
    const page = await invoke<ItemPage>("batch_list_items", {
      jobId,
      filter: this.filter,
      search: this.search.trim() || null,
      offset: this.offset,
      limit: this.limit,
    });
    // Le lot a changé (ou a été supprimé) pendant la requête : réponse périmée.
    if (this.job?.id !== jobId) return;
    // Après une suppression groupée, la page courante peut passer au-delà de la
    // fin : on revient sur la dernière page pleine au lieu d'afficher du vide.
    if (page.items.length === 0 && page.total > 0 && this.offset > 0) {
      this.offset = Math.floor((page.total - 1) / this.limit) * this.limit;
      await this.refreshItems();
      return;
    }
    this.items = page.items;
    this.total = page.total;
    this.counts = page.counts;
    if (this.selectedId && !this.items.some((i) => i.id === this.selectedId)) {
      this.selectedId = null;
    }
  }

  async setFilter(filter: BatchFilter) {
    this.filter = filter;
    this.offset = 0;
    await this.refreshItems();
  }

  async setSearch(search: string) {
    this.search = search;
    this.offset = 0;
    await this.refreshItems();
  }

  async setPage(offset: number) {
    this.offset = Math.max(0, offset);
    await this.refreshItems();
  }

  select(id: string | null) {
    this.selectedId = id;
  }

  /**
   * Élément suivant/précédent dans la page affichée (navigation de l'éditeur).
   * Avec `skipCorrected`, les fichiers déjà corrigés sont ignorés ; sans candidat
   * dans cette direction, la sélection ne bouge pas.
   */
  step(delta: number) {
    if (!this.selectedId) return;
    const index = this.items.findIndex((i) => i.id === this.selectedId);
    const next = stepIndex(this.items, index, delta, this.skipCorrected);
    if (next !== null) this.selectedId = this.items[next].id;
  }

  private replaceItem(item: BatchItem) {
    const index = this.items.findIndex((i) => i.id === item.id);
    if (index >= 0) {
      this.items[index] = item;
    }
  }

  /** `jobId` : lot d'origine (une correction peut arriver après un changement de lot). */
  async saveCorrection(itemId: string, text: string, jobId = this.job?.id) {
    if (!jobId) return null;
    const item = await invoke<BatchItem>("batch_set_correction", {
      jobId,
      itemId,
      correctedText: text,
    });
    this.replaceItem(item);
    await this.refreshJob();
    return item;
  }

  // --- Boucle de transcription -----------------------------------------

  /**
   * Transcrit un fichier : décodage natif (Rust) pour les moteurs locaux, Web
   * Audio pour les serveurs. Repli Web Audio si le format n'est pas décodable
   * en Rust (Opus, WebM…).
   */
  private async transcribeItem(
    jobId: string,
    item: BatchItem,
    engine: ActiveEngine,
  ): Promise<TranscriptionResult> {
    if (engine.kind !== "local") return this.transcribeWebAudio(jobId, item, engine);
    try {
      const native = await this.transcribeNative(jobId, item, engine);
      return {
        text: nfc(native.text),
        durationSec: native.durationSec,
        engineLabel: "local:" + folderOf(engine.id),
      };
    } catch (e) {
      if (!String(e).startsWith("AUDIO_DECODE:")) throw e;
      console.warn("Décodage natif impossible, repli Web Audio :", e);
      return this.transcribeWebAudio(jobId, item, engine);
    }
  }

  /** Décodage côté Rust : l'audio ne traverse plus l'IPC (pic mémoire borné). */
  private async transcribeNative(jobId: string, item: BatchItem, engine: ActiveEngine) {
    const unlisten = await listen<{ done: number; total: number }>("transcribe-progress", (e) => {
      this.chunkDone = e.payload.done;
      this.chunkTotal = e.payload.total;
    });
    try {
      return await invoke<{ text: string; durationSec: number }>("batch_transcribe_local", {
        jobId,
        itemId: item.id,
        model: folderOf(engine.id),
        chunkSecs: settings.data.chunkSecs,
      });
    } finally {
      unlisten();
    }
  }

  /** Chemin historique : Web Audio + IPC (serveurs, et repli des formats exotiques). */
  private async transcribeWebAudio(
    jobId: string,
    item: BatchItem,
    engine: ActiveEngine,
  ): Promise<TranscriptionResult> {
    let buffer: ArrayBuffer;
    try {
      // Réduction native d'abord (16 kHz mono) : le serveur rééchantillonne de
      // toute façon, et le fichier traverse l'IPC bien plus petit.
      buffer = await invoke<ArrayBuffer>("batch_read_item_wav16k", {
        jobId,
        itemId: item.id,
      });
    } catch (e) {
      console.warn("Réduction native impossible, audio d'origine envoyé :", e);
      buffer = await invoke<ArrayBuffer>("batch_read_item_audio", {
        jobId,
        itemId: item.id,
      });
    }
    // Le blob garde le format d'origine : la conversion WAV vit dans runTranscription.
    const blob = new Blob([buffer]);
    return runTranscription(blob, {
      engine,
      chunkSecs: settings.data.chunkSecs,
      timeoutSecs: settings.data.serverTranscribeTimeout,
      onProgress: (done, total) => {
        this.chunkDone = done;
        this.chunkTotal = total;
      },
    });
  }

  /**
   * Traite les fichiers en attente jusqu'à épuisement, pause ou arrêt. Ne
   * touche jamais à l'historique : `runTranscription` n'enregistre rien.
   * Une erreur par fichier est enregistrée dans l'item (statut `failed`) et
   * n'interrompt pas le lot.
   */
  async start() {
    if (this.running || !this.job) return;
    const job = this.job;
    const engine = resolveEngine(job.engineId);
    if (!engine) {
      this.lastError = "Moteur du lot introuvable — réinstalle-le dans Modèles.";
      return;
    }

    this.running = true;
    this.paused = false;
    this.stopping = false;
    this.lastError = null;
    try {
      // Une file interrompue (arrêt, plantage) a pu laisser un fichier
      // réservé : on libère avant de reprendre, sinon il attendrait 15 min.
      await invoke("batch_release_claims", { jobId: job.id }).catch(() => {});
      for (;;) {
        if (this.stopping) break;
        if (this.paused) {
          await sleep(200);
          continue;
        }
        const item = await invoke<BatchItem | null>("batch_next_pending", { jobId: job.id });
        if (!item) break;
        this.currentId = item.id;
        this.currentItem = item;
        this.chunkDone = 0;
        this.chunkTotal = 0;
        try {
          const result = await this.transcribeItem(job.id, item, engine);
          const updated = await invoke<BatchItem>("batch_set_result", {
            jobId: job.id,
            itemId: item.id,
            originalText: result.text,
            durationSec: result.durationSec,
            sampleRate: SAMPLE_RATE,
            error: null,
          });
          this.replaceItem(updated);
        } catch (e) {
          // Arrêt demandé : l'item reste en attente, il sera repris tel quel.
          if (this.stopping) break;
          console.warn("Échec de transcription du lot:", e);
          const updated = await invoke<BatchItem>("batch_set_result", {
            jobId: job.id,
            itemId: item.id,
            originalText: item.originalText,
            durationSec: item.durationSec ?? 0,
            sampleRate: item.sampleRate ?? 0,
            error: String(e),
          });
          this.replaceItem(updated);
        }
        this.processed += 1;
        await this.refreshJob();
        // Sous filtre/recherche, l'item quitte la vue : on recharge la page.
        if (this.filter !== "all" || this.search) await this.refreshItems();
      }
    } catch (e) {
      this.lastError = String(e);
    } finally {
      this.running = false;
      this.currentId = null;
      this.currentItem = null;
      this.chunkDone = 0;
      this.chunkTotal = 0;
      this.stopping = false;
      this.paused = false;
      await this.refreshJob().catch(() => {});
      await this.refreshItems().catch(() => {});
    }
  }

  pause() {
    if (this.running) this.paused = true;
  }

  resume() {
    this.paused = false;
  }

  /** Arrête après le fichier courant (et interrompt la transcription locale). */
  async stop() {
    if (!this.running) return;
    this.stopping = true;
    this.paused = false;
    await cancelTranscription();
  }

  // --- Actions groupées -------------------------------------------------

  /** `retry` : échecs remis en attente ; `accept` : valider l'original. */
  async bulkUpdate(action: "retry" | "accept") {
    if (!this.job) return 0;
    const count = await invoke<number>("batch_bulk_update", {
      jobId: this.job.id,
      filter: this.filter,
      action,
    });
    await this.refreshJob();
    await this.refreshItems();
    return count;
  }

  async bulkDelete() {
    if (!this.job) return 0;
    const count = await invoke<number>("batch_bulk_delete", {
      jobId: this.job.id,
      filter: this.filter,
    });
    await this.refreshJob();
    await this.refreshItems();
    return count;
  }

  async clearResults() {
    if (!this.job) return 0;
    const count = await invoke<number>("batch_clear_results", {
      jobId: this.job.id,
      filter: this.filter,
    });
    await this.refreshJob();
    await this.refreshItems();
    return count;
  }

  async exportTo(outputDir: string, options: BatchExportOptions) {
    if (!this.job) throw new Error("Aucun lot sélectionné");
    return invoke<ExportSummary>("batch_export", {
      jobId: this.job.id,
      outputDir,
      options,
    });
  }
}

export const batch = new BatchStore();
