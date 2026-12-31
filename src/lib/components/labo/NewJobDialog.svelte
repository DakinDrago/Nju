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
  import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
  } from "$lib/components/ui/select";
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { open as openDialog } from "@tauri-apps/plugin-dialog";
  import { engines, localKey } from "$lib/engines.svelte";
  import { settings } from "$lib/settings.svelte";
  import { batch } from "$lib/batch.svelte";
  import { toast } from "svelte-sonner";
  import { FolderOpen, Loader2 } from "@lucide/svelte";
  import Callout from "$lib/components/app/Callout.svelte";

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

  const selectedLabel = $derived(choices.find((c) => c.id === engineId)?.label);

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
      // Le lot créé devient le lot courant : on ouvre directement sa page
      // pour l'éditer (l'accueil du Labo reste la liste des lots).
      const target = `/labo/${job.id}`;
      if (page.url.pathname !== target) await goto(target);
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

    <div class="space-y-4">
      <div class="space-y-1.5">
        <Label for="labo-dir" class="text-xs font-medium text-muted-foreground">Dossier source</Label>
        <div class="flex gap-2">
          <Input
            id="labo-dir"
            readonly
            value={sourceDir}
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
          <Label for="labo-name" class="text-xs font-medium text-muted-foreground">Nom du lot</Label>
          <Input id="labo-name" bind:value={name} placeholder="Nom du dossier" />
        </div>
        <div class="space-y-1.5">
          <Label for="labo-engine" class="text-xs font-medium text-muted-foreground">Moteur</Label>
          <Select
            type="single"
            value={engineId}
            onValueChange={(v) => {
              if (typeof v === "string") engineId = v;
            }}
            disabled={choices.length === 0}
          >
            <SelectTrigger id="labo-engine" class="w-full" aria-label="Moteur du lot">
              <span class="truncate">{selectedLabel ?? "Aucun moteur disponible"}</span>
            </SelectTrigger>
            <SelectContent>
              {#each choices as choice (choice.id)}
                <SelectItem value={choice.id}>{choice.label}</SelectItem>
              {/each}
            </SelectContent>
          </Select>
        </div>
      </div>

      {#if choices.length === 0}
        <Callout tone="warn">
          Aucun moteur n'est disponible. Ajoute un modèle local ou un serveur depuis la page
          <a href="/modeles" class="font-medium text-primary underline underline-offset-2">Modèles</a>.
        </Callout>
      {/if}

      <div class="grid gap-3 sm:grid-cols-2">
        <div class="space-y-1.5">
          <Label for="labo-lang" class="text-xs font-medium text-muted-foreground">
            Langue (ISO 639-3)
          </Label>
          <Input id="labo-lang" bind:value={language} maxlength={16} class="font-mono" />
        </div>
        <div class="space-y-1.5">
          <Label for="labo-speaker" class="text-xs font-medium text-muted-foreground">Locuteur</Label>
          <Input id="labo-speaker" bind:value={speaker} maxlength={64} class="font-mono" />
        </div>
      </div>

      <label
        for="labo-recursive"
        class="flex items-start justify-between gap-4 rounded-lg border border-border bg-surface-2/60 px-3 py-2.5"
      >
        <span class="min-w-0">
          <span class="block text-[13px] font-medium text-foreground">Inclure les sous-dossiers</span>
          <span class="mt-0.5 block text-xs text-muted-foreground">32 niveaux maximum.</span>
        </span>
        <Switch id="labo-recursive" bind:checked={recursive} />
      </label>
    </div>

    <DialogFooter>
      <Button variant="outline" onclick={() => (open = false)} disabled={busy}>Annuler</Button>
      <Button onclick={create} disabled={busy || !sourceDir || !engineId}>
        {#if busy}<Loader2 class="size-3.5 animate-spin" aria-hidden="true" />{/if}
        Créer le lot
      </Button>
    </DialogFooter>
  </DialogContent>
</Dialog>
