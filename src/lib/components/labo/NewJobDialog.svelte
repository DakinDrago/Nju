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
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { engines, localKey } from "$lib/engines.svelte";
  import { settings } from "$lib/settings.svelte";
  import { batch } from "$lib/batch.svelte";
  import { toast } from "svelte-sonner";
  import { FolderOpen, Loader2 } from "@lucide/svelte";

  let { open = $bindable(false) } = $props();

  let sourceDir = $state("");
  let name = $state("");
  let recursive = $state(true);
  let engineId = $state("");
  let language = $state(settings.data.language);
  let speaker = $state(settings.data.speaker);
  let busy = $state(false);

  const choices = $derived([
    ...engines.locals.map((m) => ({ id: localKey(m.id), label: `Local : ${m.name}` })),
    ...engines.servers.map((s) => ({ id: s.id, label: `Serveur : ${s.name}` })),
  ]);

  // À l'ouverture : proposer le moteur actif et les valeurs d'export courantes.
  $effect(() => {
    if (!open) return;
    if (!engineId) engineId = engines.active?.id ?? choices[0]?.id ?? "";
    language = settings.data.language;
    speaker = settings.data.speaker;
  });

  async function pickDir() {
    const dir = await openDialog({ directory: true, title: "Dossier des audios du lot" });
    if (typeof dir === "string") {
      sourceDir = dir;
      if (!name) name = dir.split(/[\\/]/).filter(Boolean).pop() ?? "";
    }
  }

  async function create() {
    if (!sourceDir || !engineId) {
      toast.error("Choisis un dossier source et un moteur");
      return;
    }
    busy = true;
    try {
      const job = await batch.createJob({ sourceDir, recursive, engineId, language, speaker, name });
      toast.success(`Lot créé : ${job.total} fichier(s)`);
      open = false;
      // Le lot créé devient le lot courant : on ouvre le Labo pour l'éditer
      // (sans effet si on y est déjà).
      if (page.url.pathname !== "/labo") await goto("/labo");
      sourceDir = "";
      name = "";
    } catch (e) {
      toast.error("Création du lot impossible : " + String(e));
    } finally {
      busy = false;
    }
  }
</script>

<Dialog bind:open>
  <DialogContent class="sm:max-w-lg">
    <DialogHeader>
      <DialogTitle>Nouveau lot</DialogTitle>
      <DialogDescription>
        Les fichiers du dossier seront transcrits un par un. Rien n'est copié : les audios restent
        où ils sont.
      </DialogDescription>
    </DialogHeader>

    <div class="space-y-3">
      <div class="space-y-1">
        <Label for="labo-dir">Dossier source</Label>
        <div class="flex gap-2">
          <Input id="labo-dir" readonly value={sourceDir} placeholder="Aucun dossier choisi" class="flex-1" />
          <Button variant="outline" onclick={pickDir} disabled={busy}>
            <FolderOpen class="mr-1 h-3 w-3" /> Choisir
          </Button>
        </div>
      </div>

      <div class="grid grid-cols-2 gap-3">
        <div class="space-y-1">
          <Label for="labo-name">Nom du lot</Label>
          <Input id="labo-name" bind:value={name} placeholder="Nom du dossier" />
        </div>
        <div class="space-y-1">
          <Label for="labo-engine">Moteur</Label>
          <select
            id="labo-engine"
            class="h-9 w-full rounded-md border border-border bg-card px-2 text-sm"
            bind:value={engineId}
          >
            {#each choices as choice (choice.id)}
              <option value={choice.id}>{choice.label}</option>
            {/each}
          </select>
        </div>
      </div>

      <div class="grid grid-cols-2 gap-3">
        <div class="space-y-1">
          <Label for="labo-lang">Langue (ISO 639-3)</Label>
          <Input id="labo-lang" bind:value={language} maxlength={16} />
        </div>
        <div class="space-y-1">
          <Label for="labo-speaker">Locuteur</Label>
          <Input id="labo-speaker" bind:value={speaker} maxlength={64} />
        </div>
      </div>

      <label class="flex items-center gap-2 text-sm">
        <Switch bind:checked={recursive} />
        Inclure les sous-dossiers (32 niveaux max)
      </label>
    </div>

    <DialogFooter>
      <Button variant="outline" onclick={() => (open = false)} disabled={busy}>Annuler</Button>
      <Button onclick={create} disabled={busy || !sourceDir || !engineId}>
        {#if busy}<Loader2 class="mr-2 h-3 w-3 animate-spin" />{/if}
        Créer le lot
      </Button>
    </DialogFooter>
  </DialogContent>
</Dialog>
