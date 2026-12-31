<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { engines, localKey, type ServerEngine } from "$lib/engines.svelte";
  import { settings } from "$lib/settings.svelte";
  import { Button } from "$lib/components/ui/button";
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";
  import { Badge } from "$lib/components/ui/badge";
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
  import {
    Select,
    SelectContent,
    SelectItem,
    SelectTrigger,
  } from "$lib/components/ui/select";
  import { toast } from "svelte-sonner";
  import {
    Plus,
    RotateCcw,
    Edit,
    WifiOff,
    Cpu,
    Zap,
    Loader2,
    Server,
    Unplug,
    ChevronDown,
    Check,
  } from "@lucide/svelte";
  import { cn } from "$lib/utils";
  import { engineLabel, engineTone } from "$lib/status";
  import PageHeader from "$lib/components/app/PageHeader.svelte";
  import Panel from "$lib/components/app/Panel.svelte";
  import StatusBadge from "$lib/components/app/StatusBadge.svelte";
  import Callout from "$lib/components/app/Callout.svelte";
  import EmptyState from "$lib/components/app/EmptyState.svelte";
  import SegmentedControl from "$lib/components/app/SegmentedControl.svelte";
  import SettingRow from "$lib/components/app/SettingRow.svelte";

  const empty = { name: "", url: "http://", apiKey: "", model: "", language: "", insecure: false };

  let form = $state({ ...empty });
  let editingId = $state<string | null>(null);
  let showForm = $state(false);
  let error = $state("");

  let importing = $state(false);
  let importMode = $state<"copy" | "link">("copy");
  let importError = $state("");

  // « Lier » (lien symbolique) n'est pas implémenté sous Windows.
  const canLink = $derived(engines.caps.platform !== "windows");

  const importOptions = $derived(
    canLink
      ? [
          { value: "copy", label: "Copier" },
          { value: "link", label: "Lier" },
        ]
      : [{ value: "copy", label: "Copier" }],
  );

  const deviceOptions = $derived([
    { value: "auto", label: "Auto", icon: Zap },
    ...(engines.caps.gpu ? [{ value: "gpu", label: "GPU", icon: Cpu }] : []),
    { value: "cpu", label: "CPU", icon: Cpu },
  ]);

  async function importModel() {
    importError = "";
    const dir = await open({
      directory: true,
      multiple: false,
      title: "Choisis le dossier du modèle local (Wav2Vec2, Zipformer ou Whisper)",
    });
    if (typeof dir !== "string") return;
    importing = true;
    try {
      // Sur Windows, le mode « lien » n'est pas proposé : on force la copie.
      await engines.importModel(dir, canLink ? importMode : "copy");
    } catch (e) {
      importError = String(e);
      toast.error("Erreur lors de l'import : " + String(e));
    } finally {
      importing = false;
    }
  }

  async function removeLocal(folder: string) {
    try {
      await engines.removeLocal(folder);
    } catch (e) {
      importError = String(e);
      toast.error("Erreur : " + String(e));
    }
  }

  function openAdd() {
    form = { ...empty };
    editingId = null;
    error = "";
    showForm = true;
  }

  function openEdit(s: ServerEngine) {
    form = {
      name: s.name,
      url: s.url,
      apiKey: s.apiKey,
      model: s.model,
      language: s.language,
      insecure: s.insecure,
    };
    editingId = s.id;
    error = "";
    showForm = true;
  }

  async function submit() {
    if (!form.name.trim()) return (error = "Donne un nom au serveur.");
    if (!/^https?:\/\/.+/.test(form.url.trim())) return (error = "L'URL doit commencer par http:// ou https://");
    const data = { ...form, name: form.name.trim(), url: form.url.trim() };
    if (editingId) await engines.update(editingId, data);
    else await engines.add(data);
    showForm = false;
  }

  function isLocal(url: string) {
    try {
      return ["localhost", "127.0.0.1", "[::1]"].includes(new URL(url).hostname);
    } catch {
      return false;
    }
  }
</script>

<div class="nju-page max-w-[920px]">
  <PageHeader
    title="Modèles"
    description="Moteurs de transcription : modèles ONNX exécutés sur cet ordinateur, ou serveurs compatibles OpenAI. La langue de travail est le fe'efe'e (fmp)."
  />

  <!-- Moteur local -->
  <Panel
    title="Moteur local"
    description="Modèles ONNX exécutés directement dans l'appli, sans serveur. L'audio reste sur cet ordinateur."
    flush
    class="mb-5"
  >
    {#snippet actions()}
      <Button variant="outline" size="sm" onclick={() => engines.refreshLocals()}>
        <RotateCcw class="size-3.5" aria-hidden="true" />
        Rafraîchir
      </Button>
    {/snippet}

    {#if engines.locals.length > 0}
      <ul class="divide-y divide-border" aria-label="Modèles locaux">
        {#each engines.locals as m (m.id)}
          {@const key = localKey(m.id)}
          {@const st = engines.status[key] ?? { state: "unknown", message: "Non chargé" }}
          {@const active = engines.activeId === key}
          <li class="relative flex flex-col gap-3 px-4 py-3.5 sm:flex-row sm:items-start sm:justify-between">
            {#if active}
              <span class="absolute top-3 bottom-3 left-0 w-[2px] rounded-full bg-primary" aria-hidden="true"></span>
            {/if}
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap items-center gap-2">
                <span class="truncate text-[13px] font-medium text-foreground">{m.name}</span>
                {#if active}
                  <Badge variant="active" class="gap-1">
                    <Check class="size-3" aria-hidden="true" />
                    Actif
                  </Badge>
                {/if}
                <StatusBadge
                  tone={engineTone(st.state)}
                  label={engineLabel(st.state, "local")}
                  pulse={st.state === "checking"}
                />
              </div>
              <p class="mt-1 font-mono text-[11px] text-muted-foreground">
                {m.architectureLabel} · {m.sizeMb} Mo{#if m.lm} · LM {m.lm}{/if} · hors ligne
              </p>
              <p class="mt-1 text-xs text-muted-foreground">{st.message}</p>
              {#if st.state === "unknown" && engines.lastError[key]}
                <p class="mt-1 text-xs text-danger">Dernier échec : {engines.lastError[key]}</p>
              {/if}
            </div>
            <div class="flex shrink-0 flex-wrap items-center gap-1.5">
              {#if !active}
                <Button
                  variant="outline"
                  size="sm"
                  onclick={() => engines.setActive(key)}
                >
                  Utiliser
                </Button>
              {:else if st.state === "offline" || st.state === "unknown"}
                <Button variant="outline" size="sm" onclick={() => engines.check(key)}>
                  <RotateCcw class="size-3.5" aria-hidden="true" />
                  {st.state === "offline" ? "Réessayer" : "Charger"}
                </Button>
              {/if}
              {#if active && st.state === "online"}
                <Button variant="ghost" size="sm" onclick={() => engines.unmount(key)}>
                  <Unplug class="size-3.5" aria-hidden="true" />
                  Décharger
                </Button>
              {/if}
              <AlertDialog>
                <AlertDialogTrigger>
                  {#snippet child({ props })}
                    <Button {...props} variant="ghost" size="sm" class="text-muted-foreground hover:text-danger">
                      Retirer
                    </Button>
                  {/snippet}
                </AlertDialogTrigger>
                <AlertDialogContent>
                  <AlertDialogHeader>
                    <AlertDialogTitle>Retirer le modèle ?</AlertDialogTitle>
                    <AlertDialogDescription>
                      Cette action va supprimer le modèle <strong>{m.name}</strong> de l'application.
                      {#if canLink}
                        Si le modèle a été lié, le dossier d'origine n'est pas affecté ; sinon seule la copie interne est supprimée.
                      {/if}
                    </AlertDialogDescription>
                  </AlertDialogHeader>
                  <AlertDialogFooter>
                    <AlertDialogCancel>Annuler</AlertDialogCancel>
                    <AlertDialogAction variant="destructive" size="sm" onclick={() => removeLocal(m.id)}>
                      Retirer
                    </AlertDialogAction>
                  </AlertDialogFooter>
                </AlertDialogContent>
              </AlertDialog>
            </div>
          </li>
        {/each}
      </ul>
    {:else}
      <EmptyState
        icon={Cpu}
        title="Aucun modèle local installé"
        description={`Importe un dossier Wav2Vec2 CTC (exporté avec export_onnx.py), Zipformer CTC ou Whisper (export ONNX Optimum), puis clique sur « Importer un modèle ».`}
        class="py-8"
      >
        {#snippet action()}
          <p class="break-all font-mono text-[11px] text-muted-foreground">
            Dossier des modèles : {engines.modelsDir || "…"}
          </p>
        {/snippet}
      </EmptyState>
    {/if}
  </Panel>

  <!-- Import & calcul -->
  <Panel title="Import & calcul" flush class="mb-5">
    <SettingRow
      label="Importer un modèle"
      description={importMode === "copy" || !canLink
        ? "Copier : le modèle est copié dans l'appli (plusieurs Go, patiente pendant l'import)."
        : "Lier : aucune copie, mais le dossier d'origine doit rester en place (disque monté)."}
    >
      <div class="flex flex-wrap items-center gap-2">
        {#if canLink}
          <SegmentedControl
            ariaLabel="Mode d'import"
            options={importOptions}
            value={importMode}
            onValueChange={(v) => (importMode = v as "copy" | "link")}
          />
        {/if}
        <Button onclick={importModel} disabled={importing}>
          {#if importing}
            <Loader2 class="size-3.5 animate-spin" aria-hidden="true" />
            Import en cours…
          {:else}
            <Plus class="size-3.5" aria-hidden="true" />
            Importer un modèle
          {/if}
        </Button>
      </div>
    </SettingRow>

    <SettingRow
      label="Calcul"
      description="Auto : utilise le GPU quand il est disponible, sinon le processeur. Le CPU fonctionne sur tous les ordinateurs."
    >
      <div class="flex flex-wrap items-center gap-3">
        <SegmentedControl
          ariaLabel="Périphérique de calcul"
          options={deviceOptions}
          value={engines.device}
          onValueChange={(v) => engines.setDevice(v as "auto" | "gpu" | "cpu")}
        />
        <div class="flex items-center gap-2">
          <span class="text-xs text-muted-foreground">Threads</span>
          <Select
            type="single"
            value={String(engines.cpuThreads)}
            onValueChange={(v) => {
              if (typeof v === "string") engines.setCpuThreads(Number(v));
            }}
          >
            <SelectTrigger class="h-8 w-[84px] text-[13px]" aria-label="Threads CPU">
              <span>{engines.cpuThreads === 0 ? "Auto" : engines.cpuThreads}</span>
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="0">Auto</SelectItem>
              <SelectItem value="2">2</SelectItem>
              <SelectItem value="4">4</SelectItem>
              <SelectItem value="8">8</SelectItem>
            </SelectContent>
          </Select>
        </div>
      </div>
    </SettingRow>

    <div class="space-y-2.5 border-t border-border px-4 py-3.5">
      <p class="font-mono text-[11px] text-muted-foreground">
        Morceau : {settings.data.chunkSecs} s (réglable dans Paramètres)
      </p>
      {#if engines.deviceNotice}
        <Callout tone="warn">{engines.deviceNotice}</Callout>
      {:else if !engines.caps.gpu}
        <p class="text-xs text-muted-foreground">
          Pas d'accélération graphique sur cet ordinateur : la transcription utilise le processeur.
        </p>
        <details class="text-xs text-muted-foreground">
          <summary class="cursor-pointer select-none">Détails techniques</summary>
          <p class="mt-1 break-words opacity-80">
            {engines.caps.gpuReason ?? "aucun GPU compatible détecté."}
          </p>
        </details>
      {/if}
      {#if importError}
        <Callout tone="danger">{importError}</Callout>
      {/if}
    </div>
  </Panel>

  <!-- Serveurs -->
  <Panel
    title="Serveurs"
    description="Transcription via une API compatible OpenAI (/v1/audio/transcriptions)."
    flush
  >
    {#snippet actions()}
      <Button size="sm" onclick={openAdd}>
        <Plus class="size-3.5" aria-hidden="true" />
        Ajouter un serveur
      </Button>
    {/snippet}

    {#if engines.secretsNotice}
      <div class="px-4 pt-3.5">
        <Callout tone="warn">{engines.secretsNotice}</Callout>
      </div>
    {/if}

    {#if showForm}
      <div class="border-b border-border bg-surface-2/50 px-4 py-4">
        <form
          onsubmit={(e) => {
            e.preventDefault();
            submit();
          }}
        >
          <div class="mb-4 flex items-center justify-between gap-2">
            <h3 class="text-[13px] font-semibold text-foreground">
              {editingId ? "Modifier le serveur" : "Nouveau serveur"}
            </h3>
          </div>
          <div class="grid gap-3.5 sm:grid-cols-2">
            <div class="space-y-1.5">
              <Label for="name" class="text-xs font-medium text-muted-foreground">Nom</Label>
              <Input id="name" bind:value={form.name} placeholder="Mon serveur" />
            </div>
            <div class="space-y-1.5">
              <Label for="url" class="text-xs font-medium text-muted-foreground">URL</Label>
              <Input id="url" type="url" bind:value={form.url} placeholder="http://127.0.0.1:8000" />
            </div>
            <div class="space-y-1.5 sm:col-span-2">
              <Label for="apiKey" class="text-xs font-medium text-muted-foreground">Clé API (optionnelle)</Label>
              <Input id="apiKey" type="password" bind:value={form.apiKey} autocomplete="off" />
            </div>
            <div class="space-y-1.5">
              <Label for="model" class="text-xs font-medium text-muted-foreground">Modèle (optionnel)</Label>
              <Input id="model" bind:value={form.model} placeholder="default" />
            </div>
            <div class="space-y-1.5">
              <Label for="language" class="text-xs font-medium text-muted-foreground">Langue (optionnelle)</Label>
              <Input id="language" bind:value={form.language} placeholder="fmp" />
            </div>
          </div>

          <details class="mt-4 text-xs text-muted-foreground">
            <summary class="flex cursor-pointer items-center gap-1 select-none">
              Avancé <ChevronDown class="size-3" aria-hidden="true" />
            </summary>
            <div class="mt-2.5 flex items-start gap-2">
              <input type="checkbox" bind:checked={form.insecure} id="insecure" class="mt-0.5 accent-[var(--primary)]" />
              <div>
                <label for="insecure" class="text-xs text-foreground">
                  Accepter les certificats auto-signés (déconseillé hors réseau de confiance)
                </label>
                <p class="mt-1 text-xs text-muted-foreground">
                  Valable uniquement pour cette session : jamais mémorisé.
                </p>
              </div>
            </div>
          </details>

          {#if error}
            <p class="mt-3 text-xs text-danger" role="alert">{error}</p>
          {/if}

          <div class="mt-4 flex justify-end gap-2 border-t border-border pt-3.5">
            <Button type="button" variant="ghost" size="sm" onclick={() => (showForm = false)}>Annuler</Button>
            <Button type="submit" size="sm">Enregistrer</Button>
          </div>
        </form>
      </div>
    {/if}

    {#if engines.servers.length > 0}
      <ul class="divide-y divide-border" aria-label="Serveurs configurés">
        {#each engines.servers as s (s.id)}
          {@const st = engines.status[s.id] ?? { state: "unknown", message: "Non testé" }}
          {@const active = engines.activeId === s.id}
          <li class="relative px-4 py-3.5">
            {#if active}
              <span class="absolute top-3 bottom-3 left-0 w-[2px] rounded-full bg-primary" aria-hidden="true"></span>
            {/if}
            <div class="flex flex-col gap-3 sm:flex-row sm:items-start sm:justify-between">
              <div class="min-w-0 flex-1">
                <div class="flex flex-wrap items-center gap-2">
                  <span class="truncate text-[13px] font-medium text-foreground">{s.name}</span>
                  {#if active}
                    <Badge variant="active" class="gap-1">
                      <Check class="size-3" aria-hidden="true" />
                      Actif
                    </Badge>
                  {/if}
                  <StatusBadge
                    tone={engineTone(st.state)}
                    label={engineLabel(st.state, "server")}
                    pulse={st.state === "checking"}
                  />
                </div>
                <p class="mt-1 truncate font-mono text-[11px] text-muted-foreground">{s.url}</p>
                <p class="mt-1 text-xs text-muted-foreground">{st.message}</p>
              </div>

              <div class="flex shrink-0 flex-wrap items-center gap-1.5">
                {#if !active}
                  <Button variant="outline" size="sm" onclick={() => engines.setActive(s.id)}>
                    Utiliser
                  </Button>
                {/if}
                <Button variant="outline" size="sm" onclick={() => engines.test(s.id)}>
                  <RotateCcw class="size-3.5" aria-hidden="true" />
                  Tester
                </Button>
                <Button variant="ghost" size="sm" onclick={() => openEdit(s)}>
                  <Edit class="size-3.5" aria-hidden="true" />
                  Modifier
                </Button>
                <AlertDialog>
                  <AlertDialogTrigger>
                    {#snippet child({ props })}
                      <Button {...props} variant="ghost" size="sm" class="text-muted-foreground hover:text-danger">
                        Supprimer
                      </Button>
                    {/snippet}
                  </AlertDialogTrigger>
                  <AlertDialogContent>
                    <AlertDialogHeader>
                      <AlertDialogTitle>Supprimer le serveur ?</AlertDialogTitle>
                      <AlertDialogDescription>
                        Cette action va supprimer définitivement le serveur <strong>{s.name}</strong>.
                      </AlertDialogDescription>
                    </AlertDialogHeader>
                    <AlertDialogFooter>
                      <AlertDialogCancel>Annuler</AlertDialogCancel>
                      <AlertDialogAction variant="destructive" size="sm" onclick={() => void engines.remove(s.id)}>
                        Supprimer
                      </AlertDialogAction>
                    </AlertDialogFooter>
                  </AlertDialogContent>
                </AlertDialog>
              </div>
            </div>

            {#if !isLocal(s.url)}
              <div class="mt-3">
                <Callout tone="warn">
                  {#snippet icon()}
                    <WifiOff class="size-4" aria-hidden="true" />
                  {/snippet}
                  <p>Serveur distant : l'audio enregistré lui est envoyé.</p>
                  {#if s.url.trim().startsWith("http://")}
                    <p class="mt-1 font-medium">Connexion non chiffrée (http).</p>
                  {/if}
                </Callout>
              </div>
            {/if}
          </li>
        {/each}
      </ul>
    {:else}
      <EmptyState
        icon={Server}
        title="Aucun serveur configuré"
        description="Ajoute un serveur compatible OpenAI pour transcrire à distance, ou utilise un modèle local."
        class="py-8"
      />
    {/if}
  </Panel>
</div>
