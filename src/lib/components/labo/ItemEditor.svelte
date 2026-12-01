<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { untrack } from "svelte";
  import { batch } from "$lib/batch.svelte";
  import { nfc } from "$lib/text";
  import { Button } from "$lib/components/ui/button";
  import { Textarea } from "$lib/components/ui/textarea";
  import { Switch } from "$lib/components/ui/switch";
  import { formatBytes, formatDuration } from "$lib/labo-format";
  import { toast } from "svelte-sonner";
  import {
    FastForward,
    Loader2,
    Rewind,
    RotateCcw,
    Save,
    SkipBack,
    SkipForward,
  } from "@lucide/svelte";

  let edited = $state("");
  let editingId: string | null = null;
  /** Lot de l'item en cours d'édition (une correction en attente y appartient). */
  let editingJobId: string | null = null;
  /** Texte réellement enregistré pour `editingId` (détecte une correction non sauvegardée). */
  let savedText = "";
  let saving = $state(false);
  let audioUrl = $state<string | null>(null);
  let audioLoading = $state(false);
  let audioError = $state<string | null>(null);
  let textareaEl = $state<HTMLTextAreaElement | null>(null);
  let audioEl = $state<HTMLAudioElement | null>(null);
  /** Vitesse de lecture, conservée d'un fichier à l'autre pendant la session. */
  let rate = $state(1);
  /** Jeton de chargement : une réponse périmée ne doit pas écraser la sélection courante. */
  let token = 0;

  const RATES = [1, 0.75, 1.25, 1.5, 0.5];

  /** Type MIME déduit de l'extension : un blob sans type n'est pas toujours lisible par <audio>. */
  const MIME: Record<string, string> = {
    wav: "audio/wav",
    mp3: "audio/mpeg",
    ogg: "audio/ogg",
    opus: "audio/ogg",
    webm: "audio/webm",
    m4a: "audio/mp4",
    mp4: "audio/mp4",
    flac: "audio/flac",
    aiff: "audio/aiff",
    aif: "audio/aiff",
  };

  function mimeFor(name: string): string {
    const ext = name.split(".").pop()?.toLowerCase() ?? "";
    return MIME[ext] ?? "";
  }

  // Le champ suit la sélection. En quittant un fichier dont la correction a été
  // modifiée sans être enregistrée, on l'écrit d'abord : changer de fichier (ou
  // de lot, ou de filtre) ne doit jamais faire perdre une frappe.
  $effect(() => {
    const selected = batch.selected;
    const jobId = batch.job?.id ?? null;
    if (!selected) {
      const left = untrack(() => ({ id: editingId, text: edited, saved: savedText, job: editingJobId }));
      editingId = null;
      savedText = "";
      editingJobId = null;
      edited = "";
      maybeFlush(left);
      return;
    }
    const id = selected.id;
    if (id === editingId) return;
    const left = untrack(() => ({ id: editingId, text: edited, saved: savedText, job: editingJobId }));
    editingId = id;
    editingJobId = jobId;
    savedText = selected.correctedText;
    edited = selected.correctedText;
    // Le curseur saute dans la correction : on enchaîne les fichiers au clavier.
    textareaEl?.focus();
    maybeFlush(left);
  });

  /** Écrit la correction abandonnée, si le lot d'origine existe encore. */
  function maybeFlush(left: { id: string | null; text: string; saved: string; job: string | null }) {
    if (!left.id || left.id === editingId) return;
    if (left.text === left.saved) return;
    // Lot supprimé ou remplacé entre-temps : l'item n'existe plus côté base.
    if (!left.job || left.job !== batch.job?.id) return;
    void flush(left.job, left.id, left.text);
  }

  /** Enregistre une correction abandonnée au moment du changement de fichier. */
  async function flush(jobId: string, id: string, text: string) {
    try {
      const item = await batch.saveCorrection(id, nfc(text), jobId);
      if (item) {
        toast.success("Correction enregistrée", { id: "labo-autosave", duration: 1400 });
      }
    } catch (e) {
      toast.error("Correction non enregistrée : " + String(e));
    }
  }

  // L'audio de l'item sélectionné. `untrack` est indispensable : sans lui, la
  // lecture de `audioUrl` dans `release()` rendait l'effet dépendant de sa
  // propre écriture, et le fichier était rechargé en boucle (spinner infini).
  $effect(() => {
    const id = batch.selected?.id ?? null;
    untrack(() => {
      if (!id) {
        release();
        audioLoading = false;
        audioError = null;
        return;
      }
      void loadAudio(id);
    });
  });

  function release() {
    if (audioEl) {
      audioEl.pause();
      audioEl.removeAttribute("src");
    }
    if (audioUrl) {
      URL.revokeObjectURL(audioUrl);
      audioUrl = null;
    }
  }

  /**
   * La lecture se fait sur un WAV 16 kHz mono produit par Rust quand c'est
   * possible : quelques mégaoctets au lieu du fichier d'origine entier, sans
   * changer ce que l'on entend pour corriger.
   */
  async function loadAudio(id: string) {
    const current = ++token;
    release();
    audioError = null;
    audioLoading = true;
    try {
      let buffer: ArrayBuffer;
      let type = "audio/wav";
      try {
        buffer = await invoke<ArrayBuffer>("batch_read_item_wav16k", {
          jobId: batch.job?.id,
          itemId: id,
        });
      } catch {
        if (current !== token) return;
        buffer = await invoke<ArrayBuffer>("batch_read_item_audio", {
          jobId: batch.job?.id,
          itemId: id,
        });
        const item = batch.items.find((i) => i.id === id);
        type = mimeFor(item?.fileName ?? "");
      }
      if (current !== token) return;
      audioUrl = URL.createObjectURL(new Blob([buffer], type ? { type } : undefined));
    } catch (e) {
      if (current === token) audioError = String(e);
    } finally {
      if (current === token) audioLoading = false;
    }
  }

  const dirty = $derived(!!batch.selected && edited !== batch.selected.correctedText);

  async function save(next = false) {
    const item = batch.selected;
    if (!item || saving) return;
    // Rien n'a changé : écrire marquerait l'item « corrigé » alors que
    // l'utilisateur n'a rien validé. On passe simplement au suivant.
    if (!dirty) {
      if (next) batch.step(1);
      return;
    }
    saving = true;
    try {
      const updated = await batch.saveCorrection(item.id, nfc(edited));
      if (updated) {
        edited = updated.correctedText;
        savedText = updated.correctedText;
      }
      if (next) batch.step(1);
    } catch (e) {
      toast.error("Enregistrement impossible : " + String(e));
    } finally {
      saving = false;
    }
  }

  // --- Lecture audio ----------------------------------------------------

  async function togglePlay() {
    const el = audioEl;
    if (!el) return;
    if (el.paused) {
      try {
        await el.play();
      } catch (e) {
        toast.error("Lecture impossible : " + String(e));
      }
    } else {
      el.pause();
    }
  }

  function seek(delta: number) {
    const el = audioEl;
    if (!el || !Number.isFinite(el.duration)) return;
    el.currentTime = Math.max(0, Math.min(el.duration, el.currentTime + delta));
  }

  function cycleRate() {
    const index = RATES.indexOf(rate);
    rate = RATES[(index + 1) % RATES.length];
  }

  // `src` change → le navigateur remet la vitesse à 1 : on la réapplique.
  $effect(() => {
    if (audioEl) audioEl.playbackRate = rate;
  });

  // --- Clavier ----------------------------------------------------------

  function isField(target: EventTarget | null): boolean {
    const el = target as HTMLElement | null;
    if (!el) return false;
    return el.tagName === "TEXTAREA" || el.tagName === "INPUT" || el.isContentEditable === true;
  }

  /** Dans le champ : les raccourcis qui ne gênent pas la saisie. */
  function onKeydown(event: KeyboardEvent) {
    if ((event.ctrlKey || event.metaKey) && event.key === "Enter") {
      event.preventDefault();
      void save(true);
      return;
    }
    if ((event.ctrlKey || event.metaKey) && event.key.toLowerCase() === "s") {
      event.preventDefault();
      void save(false);
      return;
    }
    // Alt + flèches : les flèches simples restent au curseur du texte.
    if (event.altKey && event.key === "ArrowDown") {
      event.preventDefault();
      batch.step(1);
      return;
    }
    if (event.altKey && event.key === "ArrowUp") {
      event.preventDefault();
      batch.step(-1);
    }
  }

  /** Hors champ de saisie : navigation et lecture sans quitter le clavier. */
  function onWindowKeydown(event: KeyboardEvent) {
    if (event.defaultPrevented || event.altKey || event.ctrlKey || event.metaKey) return;
    if (isField(event.target)) return;
    const tag = (event.target as HTMLElement | null)?.tagName ?? "";
    if (event.key === "ArrowDown" || event.key.toLowerCase() === "j") {
      event.preventDefault();
      batch.step(1);
    } else if (event.key === "ArrowUp" || event.key.toLowerCase() === "k") {
      event.preventDefault();
      batch.step(-1);
    } else if (event.key === "Escape") {
      audioEl?.pause();
    } else if (event.key === " " || event.key === "p") {
      // Sur un contrôle natif, Espace a déjà un sens (lecture, bouton, lien) :
      // on ne détourne la touche que sur le fond de page.
      if (["AUDIO", "BUTTON", "A", "SELECT", "SUMMARY"].includes(tag)) return;
      event.preventDefault();
      void togglePlay();
    }
  }
</script>

<svelte:window onkeydown={onWindowKeydown} />

{#if batch.selected}
  {@const item = batch.selected}
  <div class="flex min-w-0 flex-col gap-2 rounded-lg border p-3">
    <div class="flex flex-wrap items-center justify-between gap-2">
      <div class="min-w-0">
        <p class="truncate text-sm font-medium" title={item.relativePath}>{item.relativePath}</p>
        <p class="text-[11px] text-muted-foreground">
          {formatDuration(item.durationSec)} · {formatBytes(item.sizeBytes)}
          {#if item.status === "corrected"} · <span class="text-emerald-600 dark:text-emerald-400">corrigé</span>{/if}
          {#if item.status === "failed"} · <span class="text-danger">échec</span>{/if}
        </p>
      </div>
      <div class="flex gap-1">
        <Button size="sm" variant="outline" class="h-7 w-7 p-0" onclick={() => batch.step(-1)} aria-label="Fichier précédent">
          <SkipBack class="h-3 w-3" />
        </Button>
        <Button size="sm" variant="outline" class="h-7 w-7 p-0" onclick={() => batch.step(1)} aria-label="Fichier suivant">
          <SkipForward class="h-3 w-3" />
        </Button>
      </div>
    </div>

    <div class="min-h-10">
      {#if audioLoading}
        <p class="flex items-center gap-2 text-xs text-muted-foreground">
          <Loader2 class="h-3 w-3 animate-spin" /> Chargement de l'audio…
        </p>
      {:else if audioUrl}
        <!-- eslint-disable-next-line svelte/no-navigation-without-resolve -->
        <audio
          bind:this={audioEl}
          controls
          src={audioUrl}
          class="h-9 w-full"
          preload="metadata"
        ></audio>
        <div class="mt-1 flex items-center gap-1">
          <Button
            variant="ghost"
            size="sm"
            class="h-6 px-1.5"
            onclick={() => seek(-3)}
            aria-label="Reculer de 3 secondes"
            title="Reculer de 3 s"
          >
            <Rewind class="h-3 w-3" />
          </Button>
          <Button
            variant="ghost"
            size="sm"
            class="h-6 px-1.5"
            onclick={() => seek(3)}
            aria-label="Avancer de 3 secondes"
            title="Avancer de 3 s"
          >
            <FastForward class="h-3 w-3" />
          </Button>
          <Button
            variant="ghost"
            size="sm"
            class="h-6 px-1.5 font-mono text-[11px]"
            onclick={cycleRate}
            title="Vitesse de lecture"
            aria-label={`Vitesse de lecture ${rate} fois`}
          >
            {rate}×
          </Button>
        </div>
      {:else if audioError}
        <p class="text-xs text-danger">{audioError}</p>
      {/if}
    </div>

    {#if item.error}
      <p class="rounded-md bg-danger/10 px-2 py-1 text-xs text-danger">{item.error}</p>
    {/if}

    {#if item.originalText}
      <div>
        <p class="text-[11px] font-medium text-muted-foreground">Transcription automatique</p>
        <p class="max-h-40 overflow-y-auto whitespace-pre-wrap rounded-md bg-muted/60 px-2 py-1 text-xs">
          {item.originalText}
        </p>
      </div>
    {/if}

    <div>
      <p class="mb-1 text-[11px] font-medium text-muted-foreground">Correction</p>
      <Textarea
        bind:ref={textareaEl}
        bind:value={edited}
        onkeydown={onKeydown}
        placeholder="Saisir la correction (vide = transcription d'origine)"
        class="min-h-32 resize-y text-sm"
      />
    </div>

    <div class="flex flex-wrap items-center gap-x-3 gap-y-1 text-[11px] text-muted-foreground">
      <span>Ctrl+Entrée : enregistrer et suivre</span>
      <span>Alt+↑/↓ : changer de fichier</span>
      <span>Espace : lecture</span>
      <label class="flex items-center gap-1.5">
        <Switch
          id="skip-corrected"
          checked={batch.skipCorrected}
          onCheckedChange={(v) => (batch.skipCorrected = v)}
        />
        Sauter les corrigés
      </label>
    </div>

    <div class="flex flex-wrap items-center justify-between gap-2">
      <Button
        size="sm"
        variant="ghost"
        class="text-muted-foreground"
        onclick={() => (edited = "")}
        disabled={saving || !edited}
        title="Vide le champ ; Enregistrer applique le retour à la transcription automatique"
      >
        <RotateCcw class="mr-1 h-3 w-3" /> Réinitialiser
      </Button>
      <div class="flex flex-wrap gap-2">
        <Button size="sm" variant="outline" onclick={() => save(false)} disabled={saving || !dirty}>
          {#if saving}<Loader2 class="mr-1 h-3 w-3 animate-spin" />{:else}<Save class="mr-1 h-3 w-3" />{/if}
          Enregistrer
        </Button>
        <Button size="sm" onclick={() => save(true)} disabled={saving}>
          Enregistrer et suivant
        </Button>
      </div>
    </div>
  </div>
{/if}
