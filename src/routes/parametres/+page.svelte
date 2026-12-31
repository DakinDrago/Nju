<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { Button } from "$lib/components/ui/button";
  import { Card, CardHeader, CardTitle, CardDescription, CardContent } from "$lib/components/ui/card";
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";
  import { Switch } from "$lib/components/ui/switch";
  import { Separator } from "$lib/components/ui/separator";
  import {
    AlertDialog,
    AlertDialogAction,
    AlertDialogCancel,
    AlertDialogContent,
    AlertDialogDescription,
    AlertDialogFooter,
    AlertDialogHeader,
    AlertDialogTitle,
    AlertDialogTrigger,
  } from "$lib/components/ui/alert-dialog";
  import { Sun, Moon, Monitor, Keyboard, Mic, Database, SlidersHorizontal, RotateCcw, Save, RefreshCw, Download, Sparkles, ChevronRight, FlaskConical, Wrench, Trash2 } from "@lucide/svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getVersion } from "@tauri-apps/api/app";
  import { toast } from "svelte-sonner";
  import { theme, type Theme } from "$lib/theme.svelte";
  import { PALETTES } from "$lib/themes";
  import { settings } from "$lib/settings.svelte";
  import { batch } from "$lib/batch.svelte";
  import { labo } from "$lib/labo.svelte";
  import { updater } from "$lib/updater.svelte";
  import { whatsNew } from "$lib/whats-new.svelte";
  import pkg from "../../../package.json";

  let appVersion = $state(pkg.version);

  onMount(async () => {
    try {
      appVersion = await getVersion();
    } catch {
      appVersion = pkg.version;
    }
    // Vérification silencieuse : ne toast que si une MAJ est dispo.
    try {
      await updater.checkForUpdates(true);
    } catch {
      // Ignoré (hors Tauri / hors ligne)
    }
  });

  async function checkUpdatesManual() {
    const found = await updater.checkForUpdates(false);
    if (found) toast.success(`Mise à jour ${updater.availableVersion} disponible`);
    else if (updater.status === "up-to-date") toast.success("Déjà à jour");
    else if (updater.status === "error") toast.error("Échec de la vérification : " + (updater.error ?? ""));
  }

  async function installUpdate() {
    await updater.downloadAndInstall();
    if (updater.status === "error") toast.error("Échec de l'installation : " + (updater.error ?? ""));
  }

  /** Section « Avancé » repliée par défaut : rien ne change pour un utilisateur normal. */
  let advancedOpen = $state(false);

  const options: { value: Theme; label: string; icon: typeof Sun }[] = [
    { value: "light", label: "Clair", icon: Sun },
    { value: "dark", label: "Sombre", icon: Moon },
    { value: "system", label: "Système", icon: Monitor },
  ];

  let savingHotkey = $state(false);

  /**
   * Les champs numériques et textuels sont édités dans un brouillon local puis
   * validés au blur : sans cela, `settings.update()` applique `sanitize()` à
   * chaque frappe et réécrit la valeur en cours de saisie (impossible de taper
   * « 200 » ou « 0.3 »).
   */
  const numBounds = {
    minRecordSec: { min: 0.1, max: 5, step: 0.1 },
    maxFileMB: { min: 10, max: 512, step: 10 },
    chunkSecs: { min: 5, max: 120, step: 1 },
    lmWeight: { min: 0, max: 5, step: 0.05 },
    lmWordBonus: { min: -10, max: 10, step: 0.1 },
    lmBeamSize: { min: 1, max: 32, step: 1 },
    serverTestTimeout: { min: 1, max: 120, step: 1 },
    serverTranscribeTimeout: { min: 10, max: 1800, step: 10 },
    historyLimit: { min: 10, max: 1000, step: 10 },
  } as const;

  type NumField = keyof typeof numBounds;
  type TextField = "hotkey" | "language" | "speaker";

  let numDraft = $state<Record<NumField, string>>({
    minRecordSec: String(settings.data.minRecordSec),
    maxFileMB: String(settings.data.maxFileMB),
    chunkSecs: String(settings.data.chunkSecs),
    lmWeight: String(settings.data.lmWeight),
    lmWordBonus: String(settings.data.lmWordBonus),
    lmBeamSize: String(settings.data.lmBeamSize),
    serverTestTimeout: String(settings.data.serverTestTimeout),
    serverTranscribeTimeout: String(settings.data.serverTranscribeTimeout),
    historyLimit: String(settings.data.historyLimit),
  });

  let textDraft = $state<Record<TextField, string>>({
    hotkey: settings.data.hotkey,
    language: settings.data.language,
    speaker: settings.data.speaker,
  });

  // Reflète les valeurs réellement enregistrées (init, reset, clamp au commit).
  $effect(() => {
    numDraft.minRecordSec = String(settings.data.minRecordSec);
    numDraft.maxFileMB = String(settings.data.maxFileMB);
    numDraft.chunkSecs = String(settings.data.chunkSecs);
    numDraft.lmWeight = String(settings.data.lmWeight);
    numDraft.lmWordBonus = String(settings.data.lmWordBonus);
    numDraft.lmBeamSize = String(settings.data.lmBeamSize);
    numDraft.serverTestTimeout = String(settings.data.serverTestTimeout);
    numDraft.serverTranscribeTimeout = String(settings.data.serverTranscribeTimeout);
    numDraft.historyLimit = String(settings.data.historyLimit);
    textDraft.hotkey = settings.data.hotkey;
    textDraft.language = settings.data.language;
    textDraft.speaker = settings.data.speaker;
  });

  function commitNumber(field: NumField) {
    const raw = String(numDraft[field] ?? "").trim().replace(",", ".");
    const n = Number(raw);
    if (raw === "" || !Number.isFinite(n)) {
      numDraft[field] = String(settings.data[field]);
      return;
    }
    // `settings.update` reborne déjà, mais on applique les mêmes bornes ici
    // pour que le champ affiche immédiatement la valeur réellement retenue.
    const { min, max } = numBounds[field];
    settings.update({ [field]: Math.min(max, Math.max(min, n)) } as Partial<typeof settings.data>);
  }

  function commitText(field: TextField) {
    const value = textDraft[field].trim();
    if (!value) {
      textDraft[field] = settings.data[field];
      return;
    }
    settings.update({ [field]: value } as Partial<typeof settings.data>);
  }

  async function applyHotkey() {
    // L'utilisateur peut cliquer « Appliquer » sans quitter le champ (Entrée au
    // clavier) : on valide d'abord le brouillon pour appliquer la valeur saisie.
    commitText("hotkey");
    savingHotkey = true;
    try {
      await invoke("set_hotkey", { enabled: settings.data.hotkeyEnabled, shortcut: settings.data.hotkey });
      toast.success("Raccourci appliqué");
    } catch (e) {
      toast.error("Raccourci refusé : " + String(e));
    } finally {
      savingHotkey = false;
    }
  }

  async function toggleHotkey(enabled: boolean) {
    settings.update({ hotkeyEnabled: enabled });
    await applyHotkey();
  }

  async function toggleBackground(enabled: boolean) {
    settings.update({ runInBackground: enabled });
    try {
      await invoke("set_run_in_background", { enabled });
    } catch (e) {
      toast.error("Erreur : " + String(e));
    }
  }

  function resetAll() {
    settings.reset();
    toast.success("Réglages réinitialisés");
  }
</script>

<div class="mx-auto max-w-2xl px-4 py-8 space-y-8 md:px-8 md:py-12">
  <div class="flex items-center justify-between">
    <h1 class="text-2xl font-semibold tracking-tight">Paramètres</h1>
    <Button variant="ghost" size="sm" onclick={resetAll}>
      <RotateCcw class="mr-2 h-3 w-3" />
      Réinitialiser
    </Button>
  </div>

  <Card>
    <CardHeader>
      <CardTitle class="flex items-center gap-2"><Keyboard class="h-4 w-4" /> Raccourci global</CardTitle>
      <CardDescription class="text-xs">Démarrer / arrêter l'enregistrement depuis n'importe quelle application</CardDescription>
    </CardHeader>
    <CardContent class="space-y-4">
      <div class="flex items-center justify-between gap-4">
        <Label for="hotkey-enabled" class="text-sm">Raccourci actif</Label>
        <Switch
          id="hotkey-enabled"
          checked={settings.data.hotkeyEnabled}
          onCheckedChange={toggleHotkey}
        />
      </div>
      <div class="space-y-1.5">
        <Label for="hotkey" class="text-xs text-muted-foreground">Combinaison (ex. Ctrl+Shift+Space)</Label>
        <div class="flex gap-2">
          <Input
            id="hotkey"
            bind:value={textDraft.hotkey}
            onblur={() => commitText("hotkey")}
            onkeydown={(e) => e.key === "Enter" && applyHotkey()}
            placeholder="Ctrl+Shift+Space"
            class="font-mono"
          />
          <Button size="sm" onclick={applyHotkey} disabled={savingHotkey} class="shrink-0">
            <Save class="mr-1 h-3 w-3" />
            Appliquer
          </Button>
        </div>
      </div>
      <p class="text-xs text-muted-foreground">La transcription est copiée automatiquement : colle avec Ctrl+V dans l'appli active.</p>
    </CardContent>
  </Card>

  <Card>
    <CardHeader>
      <CardTitle class="flex items-center gap-2"><Mic class="h-4 w-4" /> Transcription</CardTitle>
      <CardDescription class="text-xs">Enregistrement et moteurs</CardDescription>
    </CardHeader>
    <CardContent class="space-y-4">
      <div class="grid grid-cols-2 gap-4">
        <div class="space-y-1.5">
          <Label for="min-record" class="text-xs text-muted-foreground">Durée min d'enregistrement (s)</Label>
          <Input
            id="min-record"
            type="text"
            inputmode="decimal"
            bind:value={numDraft.minRecordSec}
            onblur={() => commitNumber("minRecordSec")}
            onkeydown={(e) => e.key === "Enter" && commitNumber("minRecordSec")}
          />
        </div>
        <div class="space-y-1.5">
          <Label for="max-file" class="text-xs text-muted-foreground">Taille max fichier déposé (Mo)</Label>
          <Input
            id="max-file"
            type="text"
            inputmode="numeric"
            bind:value={numDraft.maxFileMB}
            onblur={() => commitNumber("maxFileMB")}
            onkeydown={(e) => e.key === "Enter" && commitNumber("maxFileMB")}
          />
        </div>
      </div>
      <div class="space-y-1.5">
        <Label for="chunk-secs" class="text-xs text-muted-foreground">Découpage des longs audios : durée max par morceau (s)</Label>
        <Input
          id="chunk-secs"
          type="text"
          inputmode="numeric"
          bind:value={numDraft.chunkSecs}
          onblur={() => commitNumber("chunkSecs")}
          onkeydown={(e) => e.key === "Enter" && commitNumber("chunkSecs")}
        />
      </div>
      <div class="space-y-3 rounded-lg border border-border p-3">
        <div>
          <p class="text-xs font-medium">Modèle de langue KenLM (Wav2Vec2 / Zipformer CTC)</p>
          <p class="mt-1 text-xs text-muted-foreground">
            Utilisé si le dossier du modèle contient <code class="rounded bg-secondary px-1 text-secondary-foreground">lm.bin</code>
            ou <code class="rounded bg-secondary px-1 text-secondary-foreground">lm.arpa</code>.
          </p>
        </div>
        <div class="grid grid-cols-3 gap-3">
          <div class="space-y-1.5">
            <Label for="lm-weight" class="text-xs text-muted-foreground">Poids LM</Label>
            <Input
              id="lm-weight"
              type="text"
              inputmode="decimal"
              bind:value={numDraft.lmWeight}
              onblur={() => commitNumber("lmWeight")}
              onkeydown={(e) => e.key === "Enter" && commitNumber("lmWeight")}
            />
          </div>
          <div class="space-y-1.5">
            <Label for="lm-word-bonus" class="text-xs text-muted-foreground">Bonus mot</Label>
            <Input
              id="lm-word-bonus"
              type="text"
              inputmode="decimal"
              bind:value={numDraft.lmWordBonus}
              onblur={() => commitNumber("lmWordBonus")}
              onkeydown={(e) => e.key === "Enter" && commitNumber("lmWordBonus")}
            />
          </div>
          <div class="space-y-1.5">
            <Label for="lm-beam-size" class="text-xs text-muted-foreground">Beam CTC</Label>
            <Input
              id="lm-beam-size"
              type="text"
              inputmode="numeric"
              bind:value={numDraft.lmBeamSize}
              onblur={() => commitNumber("lmBeamSize")}
              onkeydown={(e) => e.key === "Enter" && commitNumber("lmBeamSize")}
            />
          </div>
        </div>
      </div>
      <div class="grid grid-cols-2 gap-4">
        <div class="space-y-1.5">
          <Label for="timeout-test" class="text-xs text-muted-foreground">Timeout test serveur (s)</Label>
          <Input
            id="timeout-test"
            type="text"
            inputmode="numeric"
            bind:value={numDraft.serverTestTimeout}
            onblur={() => commitNumber("serverTestTimeout")}
            onkeydown={(e) => e.key === "Enter" && commitNumber("serverTestTimeout")}
          />
        </div>
        <div class="space-y-1.5">
          <Label for="timeout-transcribe" class="text-xs text-muted-foreground">Timeout transcription serveur (s)</Label>
          <Input
            id="timeout-transcribe"
            type="text"
            inputmode="numeric"
            bind:value={numDraft.serverTranscribeTimeout}
            onblur={() => commitNumber("serverTranscribeTimeout")}
            onkeydown={(e) => e.key === "Enter" && commitNumber("serverTranscribeTimeout")}
          />
        </div>
      </div>
    </CardContent>
  </Card>

  <Card>
    <CardHeader>
      <CardTitle class="flex items-center gap-2"><Database class="h-4 w-4" /> Données & export</CardTitle>
      <CardDescription class="text-xs">Historique et dataset d'entraînement</CardDescription>
    </CardHeader>
    <CardContent class="space-y-4">
      <div class="grid grid-cols-2 gap-4">
        <div class="space-y-1.5">
          <Label for="language" class="text-xs text-muted-foreground">Langue (ISO 639-3)</Label>
          <Input
            id="language"
            bind:value={textDraft.language}
            onblur={() => commitText("language")}
            placeholder="fmp"
            class="font-mono"
          />
        </div>
        <div class="space-y-1.5">
          <Label for="speaker" class="text-xs text-muted-foreground">Locuteur</Label>
          <Input
            id="speaker"
            bind:value={textDraft.speaker}
            onblur={() => commitText("speaker")}
            placeholder="speaker_001"
            class="font-mono"
          />
        </div>
      </div>
      <div class="flex items-center justify-between gap-4">
        <Label for="corrected-only" class="text-sm">Exporter uniquement les corrigées</Label>
        <Switch
          id="corrected-only"
          checked={settings.data.correctedOnly}
          onCheckedChange={(v) => settings.update({ correctedOnly: v })}
        />
      </div>
      <div class="space-y-1.5">
        <Label for="history-limit" class="text-xs text-muted-foreground">Entrées chargées dans l'historique</Label>
        <Input
          id="history-limit"
          type="text"
          inputmode="numeric"
          bind:value={numDraft.historyLimit}
          onblur={() => commitNumber("historyLimit")}
          onkeydown={(e) => e.key === "Enter" && commitNumber("historyLimit")}
        />
      </div>
    </CardContent>
  </Card>

  <Card>
    <CardHeader>
      <CardTitle class="flex items-center gap-2"><SlidersHorizontal class="h-4 w-4" /> Interface</CardTitle>
      <CardDescription class="text-xs">Apparence et comportement</CardDescription>
    </CardHeader>
    <CardContent class="space-y-4">
      <div>
        <Label class="text-xs text-muted-foreground">Thème</Label>
        <div class="mt-2 inline-flex gap-1 rounded-lg border border-border bg-card p-1" role="group" aria-label="Sélection du thème">
          {#each options as option}
            <Button
              variant={theme.mode === option.value ? "default" : "ghost"}
              size="sm"
              class="flex items-center gap-2 px-3 py-1.5"
              onclick={() => theme.set(option.value)}
            >
              <option.icon class="h-4 w-4" />
              {option.label}
            </Button>
          {/each}
        </div>
        <div class="mt-4">
          <Label class="text-xs text-muted-foreground">Couleur</Label>
          <div class="mt-2 flex flex-wrap gap-2" role="group" aria-label="Couleur du thème">
            {#each PALETTES as palette}
              <button
                type="button"
                class="flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-xs transition-colors {theme.palette === palette.id
                  ? 'border-primary/60 bg-primary/10 text-foreground'
                  : 'border-border text-muted-foreground hover:bg-muted hover:text-foreground'}"
                aria-pressed={theme.palette === palette.id}
                onclick={() => theme.setPalette(palette.id)}
              >
                <span class="size-3.5 rounded-full" style="background: {palette.swatch}"></span>
                {palette.label}
              </button>
            {/each}
          </div>
        </div>
        {#if settings.data.devMode}
          <div class="mt-3 flex items-center justify-between gap-4 rounded-lg border border-accent/30 bg-accent/10 px-3 py-2">
            <div>
              <Label for="labo-ambiance" class="text-sm">Ambiance Night Lab</Label>
              <p class="text-xs text-muted-foreground">
                Palette nocturne et transition d'iris pendant le mode Labo. Désactive-la pour
                garder ton thème ci-dessus.
              </p>
            </div>
            <Switch
              id="labo-ambiance"
              checked={settings.data.laboAmbiance}
              onCheckedChange={(v) => settings.update({ laboAmbiance: v })}
            />
          </div>
        {/if}
      </div>
      <div class="flex items-center justify-between gap-4">
        <div>
          <Label for="copy-auto" class="text-sm">Copie automatique</Label>
          <p class="text-xs text-muted-foreground">Copier chaque transcription dans le presse-papiers</p>
        </div>
        <Switch
          id="copy-auto"
          checked={settings.data.copyAuto}
          onCheckedChange={(v) => settings.update({ copyAuto: v })}
        />
      </div>
      <div class="flex items-center justify-between gap-4">
        <div>
          <Label for="background" class="text-sm">Rester en fond</Label>
          <p class="text-xs text-muted-foreground">Fermer la fenêtre la masque (icône de notification) au lieu de quitter</p>
        </div>
        <Switch
          id="background"
          checked={settings.data.runInBackground}
          onCheckedChange={toggleBackground}
        />
      </div>
    </CardContent>
  </Card>

  <Card>
    <CardHeader>
      <div class="flex items-start justify-between gap-2">
        <div>
          <CardTitle class="flex items-center gap-2"><Wrench class="h-4 w-4" /> Avancé</CardTitle>
          <CardDescription class="text-xs">Options de développement</CardDescription>
        </div>
        <Button
          variant="ghost"
          size="icon"
          class="h-7 w-7"
          onclick={() => (advancedOpen = !advancedOpen)}
          aria-expanded={advancedOpen}
          aria-controls="advanced-settings"
          aria-label="Afficher les options avancées"
        >
          <ChevronRight class="h-4 w-4 transition-transform {advancedOpen ? 'rotate-90' : ''}" />
        </Button>
      </div>
    </CardHeader>
    {#if advancedOpen}
      <CardContent id="advanced-settings" class="space-y-4">
        <div class="flex items-center justify-between gap-4">
          <div>
            <Label for="dev-mode" class="text-sm">Mode développeur</Label>
            <p class="text-xs text-muted-foreground">
              Débloque le Labo (transcription de dossiers entiers) dans le menu latéral
            </p>
            {#if batch.running}
              <p class="mt-1 text-xs text-danger">
                Un lot est en cours : arrête-le depuis le Labo avant de changer de mode.
              </p>
            {/if}
          </div>
          <Switch
            id="dev-mode"
            checked={settings.data.devMode}
            disabled={batch.running}
            onCheckedChange={(v) => {
              // L'iris de transition s'ouvre depuis l'interrupteur lui-même.
              const rect = document.getElementById("dev-mode")?.getBoundingClientRect();
              if (rect) labo.setOrigin(rect.left + rect.width / 2, rect.top + rect.height / 2);
              void settings.update({ devMode: v });
            }}
          />
        </div>
        {#if settings.data.devMode}
          <div class="flex items-center justify-between gap-4">
            <p class="text-xs text-muted-foreground">
              Le Labo garde ses lots dans une base séparée : rien n'entre dans l'historique.
            </p>
            <Button variant="outline" size="sm" onclick={() => goto("/labo")}>
              <FlaskConical class="mr-1 h-3 w-3" /> Ouvrir le Labo
            </Button>
          </div>
        {/if}
        <div class="flex items-center justify-between gap-4 border-t border-border pt-3">
          <div>
            <p class="text-sm">Données du Labo</p>
            <p class="text-xs text-muted-foreground">
              Supprime tous les lots, transcriptions et corrections enregistrés par le Labo
            </p>
          </div>
          <AlertDialog>
            <AlertDialogTrigger>
              <Button
                variant="outline"
                size="sm"
                class="text-danger"
                disabled={batch.running}
                title={batch.running ? "Un lot est en cours" : undefined}
              >
                <Trash2 class="mr-1 h-3 w-3" /> Supprimer
              </Button>
            </AlertDialogTrigger>
            <AlertDialogContent>
              <AlertDialogHeader>
                <AlertDialogTitle>Supprimer les données du Labo ?</AlertDialogTitle>
                <AlertDialogDescription>
                  Tous les lots et leurs transcriptions sont effacés de la base du Labo. Les
                  fichiers audio d'origine ne sont jamais touchés.
                </AlertDialogDescription>
              </AlertDialogHeader>
              <AlertDialogFooter>
                <AlertDialogCancel>Annuler</AlertDialogCancel>
                <AlertDialogAction
                  onclick={async () => {
                    try {
                      await batch.deleteAll();
                      toast.success("Données du Labo supprimées");
                    } catch (e) {
                      toast.error("Suppression impossible : " + String(e));
                    }
                  }}
                >
                  Supprimer
                </AlertDialogAction>
              </AlertDialogFooter>
            </AlertDialogContent>
          </AlertDialog>
        </div>

        <p class="text-[11px] text-muted-foreground">
          Ces options restent enregistrées localement et n'ont aucun effet tant que le mode
          développeur est désactivé.
        </p>
      </CardContent>
    {/if}
  </Card>

  <Card>
    <CardHeader>
      <CardTitle class="flex items-center gap-2"><RefreshCw class="h-4 w-4" /> Mises à jour</CardTitle>
      <CardDescription class="text-xs">Version {appVersion} — canal stable GitHub Releases</CardDescription>
    </CardHeader>
    <CardContent class="space-y-3 text-sm">
      {#if updater.status === "checking"}
        <p class="text-xs text-muted-foreground">Vérification en cours…</p>
      {:else if updater.status === "available" || updater.status === "downloading" || updater.status === "ready"}
        <div class="flex items-center justify-between gap-4">
          <p class="text-sm">Version {updater.availableVersion} disponible</p>
          <Button
            size="sm"
            onclick={installUpdate}
            disabled={updater.status === "downloading" || updater.status === "ready"}
          >
            <Download class="mr-1 h-3 w-3" />
            {updater.status === "downloading" ? `Installation… ${updater.progress}%` : updater.status === "ready" ? "Redémarrage…" : "Installer et relancer"}
          </Button>
        </div>
        {#if updater.status === "downloading"}
          <div class="h-1.5 w-full overflow-hidden rounded-full bg-muted">
            <div class="h-full rounded-full bg-primary transition-all" style="width: {updater.progress}%"></div>
          </div>
        {/if}
        {#if updater.notes}
          <p class="text-xs text-muted-foreground whitespace-pre-line">{updater.notes}</p>
        {/if}
      {:else if updater.status === "up-to-date"}
        <div class="flex items-center justify-between gap-4">
          <p class="text-xs text-muted-foreground">Tu es à jour.</p>
          <Button variant="ghost" size="sm" onclick={checkUpdatesManual}>Revérifier</Button>
        </div>
      {:else if updater.status === "error"}
        <div class="flex items-center justify-between gap-4">
          <p class="text-xs text-destructive">Échec : {updater.error}</p>
          <Button variant="ghost" size="sm" onclick={checkUpdatesManual}>Réessayer</Button>
        </div>
      {:else}
        <div class="flex items-center justify-between gap-4">
          <p class="text-xs text-muted-foreground">Vérifie si une nouvelle version est publiée.</p>
          <Button variant="outline" size="sm" onclick={checkUpdatesManual}>
            <RefreshCw class="mr-1 h-3 w-3" />
            Vérifier les mises à jour
          </Button>
        </div>
      {/if}

      <div class="flex items-center justify-between gap-4 border-t border-border pt-3">
        <p class="text-xs text-muted-foreground">Consulter les nouveautés de la version installée.</p>
        <Button variant="ghost" size="sm" onclick={() => whatsNew.showCurrent()}>
          <Sparkles class="mr-1 h-3 w-3" />
          Nouveautés
        </Button>
      </div>
    </CardContent>
  </Card>

  <Card>
    <CardHeader>
      <CardTitle>À propos</CardTitle>
      <CardDescription class="text-xs">Informations sur l'application</CardDescription>
    </CardHeader>
    <CardContent class="space-y-3 text-sm text-muted-foreground">
      <div class="flex justify-between">
        <span>Version</span>
        <span class="font-mono">{appVersion}</span>
      </div>
      <div class="flex justify-between">
        <span>Moteur</span>
        <span>Tauri + SvelteKit</span>
      </div>
      <Separator />
      <p class="text-xs">Njū' - Speech-to-text pour le fe'efe'e</p>
    </CardContent>
  </Card>
</div>
