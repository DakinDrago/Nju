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
        Même format que l'historique : un dossier <code>export_&lt;date&gt;/</code> avec
        <code>dataset.tsv</code>, un <code>README.md</code> et les audios renommés
        <code>NNNNNN_nom.ext</code>.
      </DialogDescription>
    </DialogHeader>

    <div class="space-y-3">
      <div class="space-y-1">
        <Label for="export-dir">Dossier de destination</Label>
        <div class="flex gap-2">
          <Input id="export-dir" readonly value={outputDir} placeholder="Aucun dossier choisi" class="flex-1" />
          <Button variant="outline" onclick={pickDir} disabled={busy}>
            <FolderOpen class="mr-1 h-3 w-3" /> Choisir
          </Button>
        </div>
      </div>

      <div class="grid grid-cols-2 gap-3">
        <div class="space-y-1">
          <Label for="export-lang">Langue (ISO 639-3)</Label>
          <Input id="export-lang" bind:value={language} maxlength={16} />
        </div>
        <div class="space-y-1">
          <Label for="export-speaker">Locuteur</Label>
          <Input id="export-speaker" bind:value={speaker} maxlength={64} />
        </div>
      </div>

      <label class="flex items-center gap-2 text-sm">
        <Switch bind:checked={copyAudio} />
        Copier les audios dans le dossier d'export
      </label>
      <label class="flex items-center gap-2 text-sm">
        <Switch bind:checked={includeOriginal} />
        Inclure les transcriptions non corrigées
      </label>

      {#if busy && progress && progress.total > 0}
        <div class="space-y-1">
          <div class="h-1.5 overflow-hidden rounded-full bg-muted">
            <div
              class="h-full bg-primary transition-all duration-200"
              style="width: {Math.round((progress.done / progress.total) * 100)}%"
            ></div>
          </div>
          <p class="text-[11px] text-muted-foreground">
            {progress.done} / {progress.total} fichier(s)
          </p>
        </div>
      {/if}

      {#if summary}
        <div class="rounded-lg border bg-muted/40 p-2 text-xs">
          <p class="break-all"><span class="text-muted-foreground">Dossier :</span> {summary.path}</p>
          <p class="mt-1">
            {summary.exported} exporté(s)
            {#if summary.skippedEmpty > 0} · {summary.skippedEmpty} vide(s) ignoré(s){/if}
            {#if summary.skippedMissing > 0} · {summary.skippedMissing} audio(s) introuvable(s){/if}
          </p>
          <Button variant="outline" size="sm" class="mt-2 h-7" onclick={reveal}>
            <FolderOpen class="mr-1 h-3 w-3" /> Ouvrir le dossier
          </Button>
        </div>
      {/if}
    </div>

    <DialogFooter>
      <Button variant="outline" onclick={() => (open = false)} disabled={busy}>Fermer</Button>
      <Button onclick={run} disabled={busy || !outputDir}>
        {#if busy}<Loader2 class="mr-2 h-3 w-3 animate-spin" />{/if}
        Exporter
      </Button>
    </DialogFooter>
  </DialogContent>
</Dialog>
