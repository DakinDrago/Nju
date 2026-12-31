<script lang="ts">
  import { open } from "@tauri-apps/plugin-dialog";
  import { engines, dotClass, localKey, type EngineState, type ServerEngine } from "$lib/engines.svelte";
  import { settings } from "$lib/settings.svelte";
  import { Button } from "$lib/components/ui/button";
  import { Card, CardHeader, CardTitle, CardDescription, CardContent } from "$lib/components/ui/card";
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";
  import { Badge } from "$lib/components/ui/badge";
  import { AlertDialog, AlertDialogTrigger, AlertDialogContent, AlertDialogHeader, AlertDialogTitle, AlertDialogDescription, AlertDialogFooter, AlertDialogCancel, AlertDialogAction } from "$lib/components/ui/alert-dialog";
  import { Separator } from "$lib/components/ui/separator";
  import { toast } from "svelte-sonner";
  import { ChevronDown, Plus, RotateCcw, Edit, WifiOff, Cpu, Zap, Loader2 } from "@lucide/svelte";
  import { cn } from "$lib/utils";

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

  const statusLabels: Record<EngineState, string> = {
    unknown: "Non chargé",
    checking: "Chargement…",
    online: "En ligne",
    offline: "Hors ligne",
  };
</script>

<div class="mx-auto max-w-2xl px-4 py-8 md:px-8 md:py-12">
  <h1 class="text-2xl font-semibold tracking-tight">Modèles</h1>

  <section class="mt-8 space-y-6">
    <div class="flex items-center justify-between gap-4">
      <div>
        <h2 class="text-sm font-medium">Moteur local</h2>
        <p class="mt-1 text-xs text-muted-foreground">Modèles ONNX exécutés directement dans l'appli, sans serveur.</p>
      </div>
      <Button variant="outline" size="sm" onclick={() => engines.refreshLocals()}>
        <RotateCcw class="mr-2 h-3 w-3" />
        Rafraîchir
      </Button>
    </div>

    <div class="flex flex-wrap items-center gap-3">
      <Button onclick={importModel} disabled={importing}>
        {#if importing}
          <span class="flex items-center gap-2"><Loader2 class="h-3 w-3 animate-spin" />Import en cours...</span>
        {:else}
          <span class="flex items-center gap-2"><Plus class="h-3 w-3" />Importer un modèle</span>
        {/if}
      </Button>

      <div class="inline-flex gap-1 rounded-lg border border-border bg-card p-0.5 text-xs" role="group" aria-label="Mode d'import">
        <Button
          variant={importMode === "copy" ? "default" : "ghost"}
          size="sm"
          onclick={() => (importMode = "copy")}
        >
          Copier
        </Button>
        {#if canLink}
          <Button
            variant={importMode === "link" ? "default" : "ghost"}
            size="sm"
            onclick={() => (importMode = "link")}
          >
            Lier
          </Button>
        {/if}
      </div>
    </div>
    <p class="mt-2 text-xs text-muted-foreground">
      {importMode === "copy" || !canLink
        ? "Copier : le modèle est copié dans l'appli (plusieurs Go, patiente pendant l'import)."
        : "Lier : aucune copie, mais le dossier d'origine doit rester en place (disque monté)."}
    </p>
    {#if importError}<p class="mt-2 text-sm text-destructive">{importError}</p>{/if}

    <div class="flex flex-wrap items-center gap-3">
      <span class="text-xs text-muted-foreground">Calcul</span>
      <div class="inline-flex items-center gap-2 rounded-lg border border-border bg-card p-0.5">
        <Button
          variant={engines.device === "auto" ? "default" : "ghost"}
          size="sm"
          onclick={() => engines.setDevice("auto")}
        >
          <Zap class="mr-1 h-3 w-3" />
          Auto
        </Button>
        {#if engines.caps.gpu}
          <Button
            variant={engines.device === "gpu" ? "default" : "ghost"}
            size="sm"
            onclick={() => engines.setDevice("gpu")}
          >
            <Cpu class="mr-1 h-3 w-3" />
            GPU
          </Button>
        {/if}
        <Button
          variant={engines.device === "cpu" ? "default" : "ghost"}
          size="sm"
          onclick={() => engines.setDevice("cpu")}
        >
          <Cpu class="mr-1 h-3 w-3" />
          CPU
        </Button>
      </div>
      <label class="inline-flex items-center gap-2 text-xs text-muted-foreground">
        Threads
        <select
          class="h-8 rounded-md border border-border bg-card px-2 text-xs"
          value={engines.cpuThreads}
          onchange={(e) => engines.setCpuThreads(Number((e.target as HTMLSelectElement).value))}
          aria-label="Threads CPU"
        >
          <option value={0}>Auto</option>
          <option value={2}>2</option>
          <option value={4}>4</option>
          <option value={8}>8</option>
        </select>
      </label>
    </div>
    <p class="mt-2 text-xs text-muted-foreground">
      Auto : utilise le GPU quand il est disponible, sinon le processeur. Le CPU fonctionne sur tous les ordinateurs.
    </p>
    <p class="mt-1 text-xs text-muted-foreground">
      Morceau : {settings.data.chunkSecs} s (réglable dans Paramètres).
    </p>
    {#if engines.deviceNotice}
      <p class="mt-1 text-xs text-amber-600 dark:text-amber-400">{engines.deviceNotice}</p>
    {:else if !engines.caps.gpu}
      <p class="mt-1 text-xs text-muted-foreground">
        Pas d'accélération graphique sur cet ordinateur : la transcription utilise le processeur.
      </p>
      <details class="mt-1 text-xs text-muted-foreground">
        <summary class="cursor-pointer select-none">Détails techniques</summary>
        <p class="mt-1 break-words opacity-80">
          {engines.caps.gpuReason ?? "aucun GPU compatible détecté."}
        </p>
      </details>
    {/if}

    <div class="space-y-3">
      {#each engines.locals as m (m.id)}
        {@const key = localKey(m.id)}
        {@const st = engines.status[key] ?? { state: "unknown", message: "Non chargé" }}
        {@const active = engines.activeId === key}
        <Card class={cn(active ? "border-primary" : "border-border", "bg-card")}>
          <CardContent class="p-4">
            <div class="flex items-start justify-between gap-3">
              <div class="min-w-0">
                <div class="flex items-center gap-2 flex-wrap">
                  <Badge variant="outline" class="gap-1.5 px-2 py-0.5">
                    <span class={`size-1.5 shrink-0 rounded-full ${dotClass[st.state]}`}></span>
                    <span class="text-xs">{statusLabels[st.state]}</span>
                  </Badge>
                  <span class="truncate text-sm font-medium">{m.name}</span>
                  {#if active}
                    <Badge variant="secondary" class="text-xs">Actif</Badge>
                  {/if}
                </div>
                <div class="mt-1 text-xs text-muted-foreground">
                  {m.architectureLabel} · {m.sizeMb} Mo
                  {#if m.lm} · LM : {m.lm}{/if}
                  · hors ligne, l'audio reste sur cet ordinateur
                </div>
                <div class="mt-1 text-xs text-muted-foreground">{st.message}</div>
                {#if st.state === "unknown" && engines.lastError[key]}
                  <div class="mt-1 text-xs text-destructive">Dernier échec : {engines.lastError[key]}</div>
                {/if}
              </div>
              <div class="flex shrink-0 items-center gap-2">
                {#if !active}
                  <Button
                    variant="outline"
                    size="sm"
                    onclick={() => engines.setActive(key)}
                    class="h-7 px-2.5"
                  >
                    Utiliser
                  </Button>
                {:else if st.state === "offline" || (active && st.state === "unknown")}
                  <Button variant="outline" size="sm" onclick={() => engines.check(key)} class="h-7 px-2.5">
                    <RotateCcw class="mr-1 h-3 w-3" />
                    {st.state === "offline" ? "Réessayer" : "Charger"}
                  </Button>
                {/if}
                {#if active && st.state === "online"}
                  <Button
                    variant="ghost"
                    size="sm"
                    onclick={() => engines.unmount(key)}
                    class="h-7 px-2.5"
                  >
                    Décharger
                  </Button>
                {/if}
                <AlertDialog>
                  <AlertDialogTrigger>
                    {#snippet child({ props })}
                      <Button {...props} variant="ghost" size="sm" class="h-7 px-2.5">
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
                      <AlertDialogAction onclick={() => removeLocal(m.id)}>Retirer</AlertDialogAction>
                    </AlertDialogFooter>
                  </AlertDialogContent>
                </AlertDialog>
              </div>
            </div>
          </CardContent>
        </Card>
      {:else}
        <Card class="border-dashed border-border bg-card/50">
          <CardContent class="p-6 text-center">
            <p class="text-sm text-muted-foreground">Aucun modèle local installé.</p>
            <p class="mt-2 text-sm text-muted-foreground">
              Importe un dossier Wav2Vec2 CTC (exporté avec <code class="bg-secondary text-secondary-foreground px-1 rounded">export_onnx.py</code>),
              Zipformer CTC ou Whisper (export ONNX Optimum), puis clique sur « Importer un modèle ».
            </p>
            <p class="mt-2 break-all text-xs text-muted-foreground">Dossier des modèles : {engines.modelsDir || "…"}</p>
          </CardContent>
        </Card>
      {/each}
    </div>
  </section>

  <Separator class="my-8" />

  <div class="flex items-start justify-between gap-4">
    <div>
      <h2 class="text-sm font-medium">Serveurs</h2>
      <p class="mt-1 text-xs text-muted-foreground">
        Transcription via une API compatible OpenAI (<code class="bg-secondary text-secondary-foreground px-1 rounded">/v1/audio/transcriptions</code>).
      </p>
    </div>
    <Button onclick={openAdd}>
      <Plus class="mr-2 h-3 w-3" />
      Ajouter un serveur
    </Button>
  </div>

  {#if engines.secretsNotice}
    <p class="mt-4 rounded-lg border border-amber-500/40 bg-amber-500/10 p-3 text-xs text-amber-700 dark:text-amber-300">
      {engines.secretsNotice}
    </p>
  {/if}

  {#if showForm}
    <Card class="mt-6">
      <CardHeader>
        <CardTitle>{editingId ? "Modifier le serveur" : "Nouveau serveur"}</CardTitle>
      </CardHeader>
      <CardContent class="space-y-4">
        <form onsubmit={(e) => { e.preventDefault(); submit(); }}>
          <div class="space-y-4">
            <div class="space-y-1.5">
              <Label for="name" class="text-xs text-muted-foreground">Nom</Label>
              <Input id="name" bind:value={form.name} placeholder="Mon serveur" class="mt-1" />
            </div>

            <div class="space-y-1.5">
              <Label for="url" class="text-xs text-muted-foreground">URL</Label>
              <Input id="url" type="url" bind:value={form.url} placeholder="http://127.0.0.1:8000" class="mt-1" />
            </div>

            <div class="space-y-1.5">
              <Label for="apiKey" class="text-xs text-muted-foreground">Clé API (optionnelle)</Label>
              <Input id="apiKey" type="password" bind:value={form.apiKey} autocomplete="off" class="mt-1" />
            </div>

            <div class="grid grid-cols-2 gap-4">
              <div class="space-y-1.5">
                <Label for="model" class="text-xs text-muted-foreground">Modèle (optionnel)</Label>
                <Input id="model" bind:value={form.model} placeholder="default" class="mt-1" />
              </div>
              <div class="space-y-1.5">
                <Label for="language" class="text-xs text-muted-foreground">Langue (optionnelle)</Label>
                <Input id="language" bind:value={form.language} placeholder="fmp" class="mt-1" />
              </div>
            </div>

            <details class="text-xs text-muted-foreground">
              <summary class="cursor-pointer select-none flex items-center gap-1">
                Avancé <ChevronDown class="h-3 w-3" />
              </summary>
              <div class="mt-3 flex items-start gap-2">
                <input type="checkbox" bind:checked={form.insecure} id="insecure" class="mt-0.5" />
                <div>
                  <label for="insecure" class="text-xs">Accepter les certificats auto-signés (déconseillé hors réseau de confiance)</label>
                  <p class="mt-1 text-xs text-muted-foreground">Valable uniquement pour cette session : jamais mémorisé.</p>
                </div>
              </div>
            </details>

            {#if error}<p class="text-sm text-destructive">{error}</p>{/if}

            <div class="flex justify-end gap-2 pt-2 border-t">
              <Button type="button" variant="ghost" onclick={() => (showForm = false)}>Annuler</Button>
              <Button type="submit">Enregistrer</Button>
            </div>
          </div>
        </form>
      </CardContent>
    </Card>
  {/if}

  <div class="mt-8 space-y-3">
    {#each engines.servers as s (s.id)}
      {@const st = engines.status[s.id] ?? { state: "unknown", message: "Non testé" }}
      {@const active = engines.activeId === s.id}
      <Card class={cn(active ? "border-primary" : "border-border", "bg-card")}>
        <CardContent class="p-4">
          <div class="flex items-start justify-between gap-3">
            <div class="min-w-0">
              <div class="flex items-center gap-2 flex-wrap">
                <Badge variant="outline" class="gap-1.5 px-2 py-0.5">
                  <span class={`size-1.5 shrink-0 rounded-full ${dotClass[st.state]}`}></span>
                  <span class="text-xs">{statusLabels[st.state]}</span>
                </Badge>
                <span class="truncate text-sm font-medium">{s.name}</span>
                {#if active}
                  <Badge variant="secondary" class="text-xs">Actif</Badge>
                {/if}
              </div>
              <div class="mt-1 truncate text-xs text-muted-foreground">{s.url}</div>
              <div class="mt-1 text-xs text-muted-foreground">{st.message}</div>
            </div>

            {#if !active}
              <Button variant="outline" size="sm" onclick={() => engines.setActive(s.id)} class="shrink-0 h-7 px-2.5">
                Utiliser
              </Button>
            {/if}
          </div>

          {#if !isLocal(s.url)}
            <div class="mt-3 rounded-lg bg-amber-500/10 border border-amber-500/20 p-3">
              <div class="flex items-start gap-2">
                <WifiOff class="h-4 w-4 text-amber-600 dark:text-amber-400 shrink-0 mt-0.5" />
                <div class="text-xs text-amber-600 dark:text-amber-400">
                  <p>Serveur distant : l'audio enregistré lui est envoyé.</p>
                  {#if s.url.trim().startsWith("http://")}
                    <p class="mt-1">⚠ Connexion non chiffrée (http).</p>
                  {/if}
                </div>
              </div>
            </div>
          {/if}

          <div class="mt-3 flex items-center gap-2">
            <Button variant="outline" size="sm" onclick={() => engines.test(s.id)} class="h-7 px-2.5">
              <RotateCcw class="mr-1 h-3 w-3" />
              Tester
            </Button>
            <Button variant="outline" size="sm" onclick={() => openEdit(s)} class="h-7 px-2.5">
              <Edit class="mr-1 h-3 w-3" />
              Modifier
            </Button>
            <AlertDialog>
              <AlertDialogTrigger>
                {#snippet child({ props })}
                  <Button {...props} variant="ghost" size="sm" class="h-7 px-2.5">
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
                  <AlertDialogAction onclick={() => void engines.remove(s.id)}>Supprimer</AlertDialogAction>
                </AlertDialogFooter>
              </AlertDialogContent>
            </AlertDialog>
          </div>
        </CardContent>
      </Card>
    {:else}
      <Card class="border-dashed border-border bg-card/50">
        <CardContent class="p-10 text-center">
          <p class="text-sm text-muted-foreground">Aucun serveur configuré.</p>
        </CardContent>
      </Card>
    {/each}
  </div>
</div>
