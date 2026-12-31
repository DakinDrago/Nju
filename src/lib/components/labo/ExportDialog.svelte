<script lang="ts">
  import {
    Dialog,
    DialogContent,
    DialogDescription,
    DialogFooter,
    DialogHeader,
    DialogTitle,
  } from "$lib/components/ui/dialog";
  import { Button } from "$lib/components/ui/button";
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";
  import { Switch } from "$lib/components/ui/switch";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { revealItemInDir } from "@tauri-apps/plugin-opener";
  import { listen } from "@tauri-apps/api/event";
  import { batch, type ExportSummary } from "$lib/batch.svelte";
  import { settings } from "$lib/settings.svelte";
  import { toast } from "svelte-sonner";
  import { FolderOpen, Loader2 } from "@lucide/svelte";

  let { open = $bindable(false) } = $props();

  let outputDir = $state("");
  let language = $state(settings.data.language);
  let speaker = $state(settings.data.speaker);
  let copyAudio = $state(true);
  let includeOriginal = $state(false);
  let busy = $state(false);
  let summary = $state<ExportSummary | null>(null);
  /** Avancement de la copie des audios (événements du backend). */
  let progress = $state<{ done: number; total: number } | null>(null);

  $effect(() => {
    if (!open) return;
    summary = null;
    progress = null;
    language = batch.job?.language ?? settings.data.language;
    speaker = batch.job?.speaker ?? settings.data.speaker;
  });

  async function pickDir() {
    const dir = await openDialog({ directory: true, title: "Dossier de destination de l'export" });
    if (typeof dir === "string") outputDir = dir;
  }

  async function run() {
    if (!outputDir) {
      toast.error("Choisis un dossier de destination");
      return;
    }
    busy = true;
    progress = null;
    const stop = await listen<{ done: number; total: number }>("batch-export-progress", (e) => {
      progress = e.payload;
    });
    try {
      summary = await batch.exportTo(outputDir, { language, speaker, copyAudio, includeOriginal });
      toast.success(`Export terminé : ${summary.exported} entrée(s)`);
    } catch (e) {
      toast.error("Export impossible : " + String(e));
    } finally {
      stop();
      progress = null;
      busy = false;
    }
  }

  async function reveal() {
    if (!summary) return;
    try {
      await revealItemInDir(summary.path);
    } catch (e) {
      toast.error("Impossible d'ouvrir le dossier : " + String(e));
    }
  }
</script>

<Dialog bind:open>
  <DialogContent class="sm:max-w-lg">
    <DialogHeader>
      <DialogTitle>Exporter le lot</DialogTitle>
      <DialogDescription>
        Même format que l'historique : un dossier <code class="font-mono text-[11px]">export_&lt;date&gt;/</code>
        avec <code class="font-mono text-[11px]">dataset.tsv</code>, un
        <code class="font-mono text-[11px]">README.md</code> et les audios renommés
        <code class="font-mono text-[11px]">NNNNNN_nom.ext</code>.
      </DialogDescription>
    </DialogHeader>

    <div class="space-y-4">
      <div class="space-y-1.5">
        <Label for="export-dir" class="text-xs font-medium text-muted-foreground">
          Dossier de destination
        </Label>
        <div class="flex gap-2">
          <Input
            id="export-dir"
            readonly
            value={outputDir}
            placeholder="Aucun dossier choisi"
            class="flex-1 font-mono text-[12px]"
          />
          <Button variant="outline" onclick={pickDir} disabled={busy} class="shrink-0">
            <FolderOpen class="size-3.5" aria-hidden="true" /> Choisir
          </Button>
        </div>
      </div>

      <div class="grid gap-3 sm:grid-cols-2">
        <div class="space-y-1.5">
          <Label for="export-lang" class="text-xs font-medium text-muted-foreground">
            Langue (ISO 639-3)
          </Label>
          <Input id="export-lang" bind:value={language} maxlength={16} class="font-mono" />
        </div>
        <div class="space-y-1.5">
          <Label for="export-speaker" class="text-xs font-medium text-muted-foreground">
            Locuteur
          </Label>
          <Input id="export-speaker" bind:value={speaker} maxlength={64} class="font-mono" />
        </div>
      </div>

      <div class="divide-y divide-border rounded-lg border border-border bg-surface-2/60">
        <label for="export-copy-audio" class="flex items-center justify-between gap-4 px-3 py-2.5">
          <span class="min-w-0 text-[13px] text-foreground">
            Copier les audios dans le dossier d'export
          </span>
          <Switch id="export-copy-audio" bind:checked={copyAudio} />
        </label>
        <label for="export-original" class="flex items-center justify-between gap-4 px-3 py-2.5">
          <span class="min-w-0 text-[13px] text-foreground">
            Inclure les transcriptions non corrigées
          </span>
          <Switch id="export-original" bind:checked={includeOriginal} />
        </label>
      </div>

      {#if busy && progress && progress.total > 0}
        <div class="space-y-1.5">
          <div class="h-1.5 overflow-hidden rounded-full bg-surface-2" aria-hidden="true">
            <div
              class="h-full rounded-full bg-primary transition-all duration-200"
              style="width: {Math.round((progress.done / progress.total) * 100)}%"
            ></div>
          </div>
          <p class="font-mono text-[11px] text-muted-foreground">
            {progress.done} / {progress.total} fichier(s)
          </p>
        </div>
      {/if}

      {#if summary}
        <div class="rounded-lg border border-ok/30 bg-ok/[0.07] p-3 text-xs">
          <p class="break-all">
            <span class="text-muted-foreground">Dossier :</span>
            <span class="font-mono text-[11px] text-foreground">{summary.path}</span>
          </p>
          <p class="mt-1.5 text-foreground">
            <span class="font-mono font-medium tabular-nums">{summary.exported}</span> exporté(s)
            {#if summary.skippedEmpty > 0}
              · <span class="font-mono tabular-nums">{summary.skippedEmpty}</span> vide(s) ignoré(s)
            {/if}
            {#if summary.skippedMissing > 0}
              ·
              <span class="font-mono tabular-nums">{summary.skippedMissing}</span> audio(s) introuvable(s)
            {/if}
          </p>
          <Button variant="outline" size="sm" class="mt-2.5" onclick={reveal}>
            <FolderOpen class="size-3.5" aria-hidden="true" /> Ouvrir le dossier
          </Button>
        </div>
      {/if}
    </div>

    <DialogFooter>
      <Button variant="outline" onclick={() => (open = false)} disabled={busy}>Fermer</Button>
      <Button onclick={run} disabled={busy || !outputDir}>
        {#if busy}<Loader2 class="size-3.5 animate-spin" aria-hidden="true" />{/if}
        Exporter
      </Button>
    </DialogFooter>
  </DialogContent>
</Dialog>
