<script lang="ts">
  import { onMount } from "svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { open } from "@tauri-apps/plugin-dialog";
  import { Button } from "$lib/components/ui/button";
  import { Textarea } from "$lib/components/ui/textarea";
  import { ScrollArea } from "$lib/components/ui/scroll-area";
  import {
    AlertDialog,
    AlertDialogTrigger,
    AlertDialogContent,
    AlertDialogHeader,
    AlertDialogTitle,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogCancel,
    AlertDialogAction,
  } from "$lib/components/ui/alert-dialog";
  import { toast } from "svelte-sonner";
  import {
    History,
    Save,
    Trash2,
    Download,
    FileText,
    Loader2,
    RotateCcw,
    Mic,
    Search,
    CheckCircle2,
    PencilLine,
  } from "@lucide/svelte";
  import { cn } from "$lib/utils";
  import { settings } from "$lib/settings.svelte";
  import { nfc } from "$lib/text";
  import PageHeader from "$lib/components/app/PageHeader.svelte";
  import Panel from "$lib/components/app/Panel.svelte";
  import StatusBadge from "$lib/components/app/StatusBadge.svelte";
  import EmptyState from "$lib/components/app/EmptyState.svelte";
  import AudioScrubber from "$lib/components/app/AudioScrubber.svelte";
  import {
    HISTORY_STATUS_LABEL,
    HISTORY_STATUS_TONE,
    type HistoryStatus,
  } from "$lib/status";

  type TranscriptionStatus = HistoryStatus;

  interface Transcription {
    id: string;
    timestamp: string;
    engine: string;
    audio_file: string;
    original_text: string;
    corrected_text: string;
    duration_sec: number;
    sample_rate: number;
    status: TranscriptionStatus;
  }

  type Filter = "all" | HistoryStatus;

  let history = $state<Transcription[]>([]);
  let loading = $state(false);
  let selectedId = $state<string | null>(null);
  let detail = $state<Transcription | null>(null);
  let editedText = $state("");
  let saving = $state(false);
  let exporting = $state(false);
  /** Brouillons non enregistrés, conservés quand on change de ligne. */
  let drafts = $state<Record<string, string>>({});
  let query = $state("");
  let filter = $state<Filter>("all");

  const counts = $derived.by(() => {
    const c = { all: history.length, corrected: 0, pending: 0, original: 0 };
    for (const h of history) c[h.status] += 1;
    return c;
  });

  const filtered = $derived.by(() => {
    const q = query.trim().toLowerCase();
    return history.filter((h) => {
      if (filter !== "all" && h.status !== filter) return false;
      if (!q) return true;
      return (
        h.original_text.toLowerCase().includes(q) ||
        h.corrected_text.toLowerCase().includes(q) ||
        h.engine.toLowerCase().includes(q)
      );
    });
  });

  const filters: { value: Filter; label: string }[] = [
    { value: "all", label: "Toutes" },
    { value: "corrected", label: "Corrigées" },
    { value: "pending", label: "À corriger" },
    { value: "original", label: "Originales" },
  ];

  const exportSummary = $derived(
    `.tsv · ${settings.data.correctedOnly ? "corrigées uniquement" : "toutes"} · ${settings.data.language}` +
      (settings.data.speaker ? ` · ${settings.data.speaker}` : ""),
  );

  const initialText = (t: Transcription) => t.corrected_text || t.original_text;
  const unsaved = $derived(!!detail && editedText !== initialText(detail));
  const canSave = $derived(!!detail && !saving && editedText.trim() !== detail.corrected_text.trim());

  async function loadHistory() {
    loading = true;
    try {
      history = await invoke<Transcription[]>("list_history", { limit: settings.data.historyLimit });
    } catch (e) {
      toast.error("Erreur chargement historique: " + String(e));
    } finally {
      loading = false;
    }
  }

  function rememberDraft() {
    if (!detail) return;
    if (editedText !== initialText(detail)) drafts[detail.id] = editedText;
    else delete drafts[detail.id];
  }

  async function selectItem(id: string) {
    if (detail && detail.id !== id) rememberDraft();
    if (selectedId === id) {
      selectedId = null;
      detail = null;
      return;
    }
    selectedId = id;
    try {
      const t = await invoke<Transcription | null>("get_transcription", { id });
      if (t && selectedId === id) {
        detail = t;
        editedText = drafts[t.id] ?? initialText(t);
      }
    } catch (e) {
      toast.error("Erreur: " + String(e));
    }
  }

  function clearFilters() {
    query = "";
    filter = "all";
  }

  function formatDate(iso: string): string {
    const d = new Date(iso);
    return d.toLocaleString("fr-FR", { day: "2-digit", month: "2-digit", year: "numeric", hour: "2-digit", minute: "2-digit" });
  }

  function formatDuration(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s.toString().padStart(2, "0")}`;
  }

  function mimeForFile(audioFile: string): string {
    const ext = audioFile.split(".").pop()?.toLowerCase() ?? "";
    switch (ext) {
      case "wav": return "audio/wav";
      case "mp3": return "audio/mpeg";
      case "ogg":
      case "opus": return "audio/ogg";
      case "webm": return "audio/webm";
      case "m4a": return "audio/mp4";
      case "flac": return "audio/flac";
      default: return "audio/wav";
    }
  }

  /** Charge l'audio à la demande (base64 → data URL) pour le lecteur. */
  async function loadAudio(audioFile: string): Promise<string> {
    const base64 = await invoke<string>("read_audio_file", { audioFile });
    return `data:${mimeForFile(audioFile)};base64,${base64}`;
  }

  async function saveCorrection() {
    if (!detail || saving) return;
    saving = true;
    // Normalise en NFC avant l'enregistrement : la correction reste un seul
    // point de code par caractère, comme le texte du moteur.
    const value = nfc(editedText);
    try {
      await invoke("update_transcription", { id: detail.id, correctedText: value });
      detail = { ...detail, corrected_text: value, status: value.trim() ? "corrected" : "pending" };
      editedText = value;
      delete drafts[detail.id];
      const idx = history.findIndex(h => h.id === detail!.id);
      if (idx >= 0) history[idx] = detail;
      toast.success("Correction sauvegardée");
    } catch (e) {
      toast.error("Erreur: " + String(e));
    } finally {
      saving = false;
    }
  }

  async function deleteItem(id: string) {
    try {
      await invoke("delete_transcription", { id });
      history = history.filter(h => h.id !== id);
      delete drafts[id];
      if (selectedId === id) {
        selectedId = null;
        detail = null;
      }
      toast.success("Supprimé");
    } catch (e) {
      toast.error("Erreur: " + String(e));
    }
  }

  async function exportDataset() {
    const dir = await open({ directory: true, title: "Choisis le dossier de sortie de l'export" });
    if (!dir || typeof dir !== "string") return;

    exporting = true;
    try {
      const summary = await invoke<{
        path: string;
        exported: number;
        skippedMissing: number;
        skippedEmpty: number;
      }>("export_dataset_tsv", {
        outputDir: dir,
        correctedOnly: settings.data.correctedOnly,
        language: settings.data.language,
        speaker: settings.data.speaker,
      });
      const skipped = summary.skippedMissing + summary.skippedEmpty;
      toast.success(
        `${summary.exported} entrée(s) exportée(s) dans ${summary.path}` +
          (skipped > 0 ? ` — ${skipped} ignorée(s)` : ""),
      );
    } catch (e) {
      toast.error("Erreur export: " + String(e));
    } finally {
      exporting = false;
    }
  }

  onMount(() => {
    void loadHistory();
  });
</script>

<div class="nju-page max-w-[1120px]">
  <PageHeader
    title="Historique & correction"
    description={loading
      ? "Chargement de l'historique…"
      : `${counts.all} transcription${counts.all > 1 ? "s" : ""} — ${counts.corrected} corrigée${counts.corrected > 1 ? "s" : ""} prête${counts.corrected > 1 ? "s" : ""} pour l'export.`}
  >
    <div class="flex flex-col items-end gap-1.5">
      <Button
        variant="outline"
        size="sm"
        onclick={exportDataset}
        disabled={exporting || history.length === 0}
      >
        {#if exporting}
          <Loader2 class="size-3.5 animate-spin" aria-hidden="true" />
          Export en cours…
        {:else}
          <Download class="size-3.5" aria-hidden="true" />
          Exporter le dataset (.tsv)
        {/if}
      </Button>
      <span class="font-mono text-[11px] text-muted-foreground">{exportSummary}</span>
    </div>
  </PageHeader>

  <div class="@container">
    <div class="grid gap-5 @2xl:grid-cols-[268px_minmax(0,1fr)] @2xl:items-start">
      <!-- Index -->
      <Panel flush class="@2xl:sticky @2xl:top-4">
        <div class="space-y-2.5 border-b border-border p-3">
          <div class="relative">
            <Search
              class="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground"
              aria-hidden="true"
            />
            <input
              type="search"
              bind:value={query}
              placeholder="Rechercher un texte, un moteur…"
              aria-label="Rechercher dans l'historique"
              class="h-8 w-full rounded-lg border border-input bg-background pr-2.5 pl-8 text-[13px] text-foreground transition-[border-color,box-shadow] duration-150 outline-none placeholder:text-muted-foreground/75 focus-visible:border-primary focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-background"
            />
          </div>
          <div class="flex flex-wrap gap-1" role="group" aria-label="Filtrer par statut">
            {#each filters as f (f.value)}
              {@const active = filter === f.value}
              <button
                type="button"
                class={cn(
                  "inline-flex h-6 items-center gap-1.5 rounded-md border px-2 text-[11px] font-medium transition-colors duration-150 outline-none",
                  "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-surface",
                  active
                    ? "border-primary/30 bg-primary/[0.09] text-primary"
                    : "border-border text-muted-foreground hover:bg-surface-2 hover:text-foreground",
                )}
                aria-pressed={active}
                onclick={() => (filter = f.value)}
              >
                {f.label}
                <span class="font-mono text-[10px] tabular-nums opacity-70">{counts[f.value]}</span>
              </button>
            {/each}
          </div>
        </div>

        <ScrollArea class="h-[calc(100vh-330px)] min-h-[260px]">
          {#if loading}
            <div class="flex items-center justify-center py-10">
              <Loader2 class="size-5 animate-spin text-muted-foreground" aria-label="Chargement…" />
            </div>
          {:else if history.length === 0}
            <EmptyState
              icon={History}
              title="Aucune transcription"
              description="Enregistre ta première transcription depuis Nouvelle transcription."
              class="py-8"
            >
              {#snippet action()}
                <Button size="sm" variant="outline" href="/">
                  <Mic class="size-3.5" aria-hidden="true" />
                  Nouvelle transcription
                </Button>
              {/snippet}
            </EmptyState>
          {:else if filtered.length === 0}
            <EmptyState
              icon={Search}
              title="Aucun résultat"
              description="Essaie un autre terme ou retire le filtre de statut."
              class="py-8"
            >
              {#snippet action()}
                <Button size="sm" variant="outline" onclick={clearFilters}>Effacer les filtres</Button>
              {/snippet}
            </EmptyState>
          {:else}
            <ul class="divide-y divide-border" aria-label="Transcriptions">
              {#each filtered as t (t.id)}
                {@const active = selectedId === t.id}
                {@const draft = drafts[t.id] !== undefined && drafts[t.id] !== initialText(t)}
                <li>
                  <button
                    type="button"
                    class={cn(
                      "relative block w-full px-3.5 py-3 text-left transition-colors duration-150 outline-none",
                      "focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring",
                      active ? "bg-primary/[0.06]" : "hover:bg-surface-2",
                    )}
                    aria-current={active ? "true" : undefined}
                    onclick={() => selectItem(t.id)}
                  >
                    {#if active}
                      <span class="absolute top-2 bottom-2 left-0 w-[2px] rounded-full bg-primary" aria-hidden="true"></span>
                    {/if}
                    <span class="flex items-center justify-between gap-2">
                      <span class="flex items-center gap-1.5">
                        <StatusBadge
                          tone={HISTORY_STATUS_TONE[t.status]}
                          label={HISTORY_STATUS_LABEL[t.status]}
                        />
                        {#if draft}
                          <span class="size-1.5 rounded-full bg-warn" title="Brouillon non enregistré"></span>
                        {/if}
                      </span>
                      <span class="font-mono text-[11px] tabular-nums text-muted-foreground">
                        {formatDuration(t.duration_sec)}
                      </span>
                    </span>
                    <span class="mt-1.5 line-clamp-2 font-serif text-[15px] leading-snug text-foreground">
                      {t.corrected_text || t.original_text || "—"}
                    </span>
                    <span class="mt-1.5 flex items-center justify-between gap-2 font-mono text-[10px] text-muted-foreground">
                      <span class="truncate">{t.engine}</span>
                      <span class="shrink-0">{formatDate(t.timestamp)}</span>
                    </span>
                  </button>
                </li>
              {/each}
            </ul>
          {/if}
        </ScrollArea>
      </Panel>

      <!-- Détail / édition -->
      <div class="min-w-0">
        {#if detail}
          <Panel flush class="overflow-hidden">
            <div class="flex items-start justify-between gap-3 border-b border-border px-4 py-3.5">
              <div class="min-w-0">
                <div class="flex flex-wrap items-center gap-2">
                  <h2 class="text-[15px] font-semibold tracking-[-0.005em] text-foreground">Correction</h2>
                  <StatusBadge
                    tone={HISTORY_STATUS_TONE[detail.status]}
                    label={HISTORY_STATUS_LABEL[detail.status]}
                  />
                </div>
                <p class="mt-1 truncate font-mono text-[11px] text-muted-foreground">
                  {detail.engine} · {formatDate(detail.timestamp)} · {formatDuration(detail.duration_sec)}
                </p>
              </div>
              <AlertDialog>
                <AlertDialogTrigger>
                  {#snippet child({ props })}
                    <Button
                      {...props}
                      variant="ghost"
                      size="icon"
                      class="size-8 shrink-0 text-muted-foreground hover:text-danger"
                      aria-label="Supprimer cette transcription"
                      title="Supprimer"
                    >
                      <Trash2 class="size-4" />
                    </Button>
                  {/snippet}
                </AlertDialogTrigger>
                <AlertDialogContent>
                  <AlertDialogHeader>
                    <AlertDialogTitle>Supprimer cette transcription ?</AlertDialogTitle>
                    <AlertDialogDescription>
                      L'audio et le texte seront supprimés définitivement.
                    </AlertDialogDescription>
                  </AlertDialogHeader>
                  <AlertDialogFooter>
                    <AlertDialogCancel>Annuler</AlertDialogCancel>
                    <AlertDialogAction
                      variant="destructive"
                      size="sm"
                      onclick={() => deleteItem(detail!.id)}
                    >
                      Supprimer
                    </AlertDialogAction>
                  </AlertDialogFooter>
                </AlertDialogContent>
              </AlertDialog>
            </div>

            <div class="space-y-5 p-4">
              <!-- Lecteur audio -->
              <div>
                {#key detail.id}
                  <AudioScrubber
                    label="Audio original"
                    load={() => loadAudio(detail!.audio_file)}
                  />
                {/key}
                <p class="mt-2 flex items-center gap-1.5 truncate font-mono text-[11px] text-muted-foreground">
                  <Mic class="size-3 shrink-0" aria-hidden="true" />
                  <span class="truncate">{detail.audio_file}</span>
                </p>
              </div>

              <!-- Sortie brute du modèle (lecture seule, repliable) -->
              <details class="group rounded-lg border border-border bg-surface-2/60" open>
                <summary
                  class="flex cursor-pointer list-none items-center justify-between gap-2 rounded-lg px-3 py-2 text-xs font-medium text-muted-foreground outline-none select-none hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring"
                >
                  <span class="flex items-center gap-1.5">
                    <FileText class="size-3.5" aria-hidden="true" />
                    Sortie brute du modèle
                  </span>
                  <span class="font-mono text-[10px] font-normal text-muted-foreground">
                    {detail.original_text
                      ? `${detail.original_text.trim().split(/\s+/).filter(Boolean).length} mots`
                      : "vide"}
                  </span>
                </summary>
                <div class="border-t border-border px-3 py-2.5">
                  <p class="font-mono text-xs leading-relaxed whitespace-pre-wrap text-muted-foreground">
                    {detail.original_text || "—"}
                  </p>
                </div>
              </details>

              <!-- Texte corrigé (éditable) -->
              <div>
                <div class="mb-1.5 flex items-center justify-between gap-2">
                  <label for="correction-editor" class="flex items-center gap-1.5 text-[13px] font-medium text-foreground">
                    <PencilLine class="size-3.5 text-muted-foreground" aria-hidden="true" />
                    Texte corrigé
                  </label>
                  <span class="font-mono text-[10px] text-muted-foreground">
                    {editedText.trim() ? `${editedText.trim().split(/\s+/).filter(Boolean).length} mots` : "0 mot"} · NFC à l'enregistrement
                  </span>
                </div>
                <Textarea
                  id="correction-editor"
                  bind:value={editedText}
                  placeholder="Corrige la transcription ici…"
                  class="min-h-[160px] rounded-lg bg-background px-3.5 py-3 font-serif text-[17px] leading-[1.6]"
                  rows={6}
                />
              </div>
            </div>

            <!-- Barre d'enregistrement -->
            <div class="sticky bottom-0 flex flex-wrap items-center justify-between gap-2 border-t border-border bg-card/95 px-4 py-3 backdrop-blur-sm">
              <div class="flex min-w-0 items-center gap-2 text-xs" aria-live="polite">
                {#if unsaved}
                  <span class="inline-flex items-center gap-1.5 font-medium text-warn">
                    <span class="size-1.5 rounded-full bg-warn" aria-hidden="true"></span>
                    Modifications non enregistrées
                  </span>
                {:else if detail.status === "corrected"}
                  <span class="inline-flex items-center gap-1.5 font-medium text-ok">
                    <CheckCircle2 class="size-3.5" aria-hidden="true" />
                    Corrigé et prêt pour l'export
                  </span>
                {:else if detail.status === "pending"}
                  <span class="text-muted-foreground">En attente de correction — non exporté</span>
                {:else}
                  <span class="text-muted-foreground">Non corrigé — ne sera pas exporté</span>
                {/if}
              </div>
              <div class="flex items-center gap-2">
                <Button
                  variant="ghost"
                  size="sm"
                  onclick={() => {
                    editedText = detail!.original_text;
                    delete drafts[detail!.id];
                  }}
                  disabled={saving || editedText === detail.original_text}
                >
                  <RotateCcw class="size-3.5" aria-hidden="true" />
                  Réinitialiser
                </Button>
                <Button size="sm" onclick={saveCorrection} disabled={!canSave}>
                  {#if saving}
                    <Loader2 class="size-3.5 animate-spin" aria-hidden="true" />
                    Sauvegarde…
                  {:else}
                    <Save class="size-3.5" aria-hidden="true" />
                    Sauvegarder
                  {/if}
                </Button>
              </div>
            </div>
          </Panel>
        {:else}
          <Panel flush class="min-h-[360px]">
            <EmptyState
              icon={FileText}
              title="Sélectionne une transcription"
              description="Choisis une entrée dans la liste pour l'écouter, comparer la sortie du modèle et corriger le texte."
              class="py-16"
            />
          </Panel>
        {/if}
      </div>
    </div>
  </div>
</div>
