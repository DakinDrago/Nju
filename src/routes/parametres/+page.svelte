<script lang="ts">
  import { onMount } from "svelte";
  import { slide } from "svelte/transition";
  import { goto } from "$app/navigation";
  import { Button } from "$lib/components/ui/button";
  import { Input } from "$lib/components/ui/input";
  import { Label } from "$lib/components/ui/label";
  import { Switch } from "$lib/components/ui/switch";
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
  import {
    Sun,
    Moon,
    Monitor,
    RotateCcw,
    Save,
    RefreshCw,
    Download,
    Sparkles,
    ChevronRight,
    FlaskConical,
    Trash2,
    Loader2,
  } from "@lucide/svelte";
  import { invoke } from "@tauri-apps/api/core";
  import { getVersion } from "@tauri-apps/api/app";
  import { toast } from "svelte-sonner";
  import { theme, type Theme } from "$lib/theme.svelte";
  import { PALETTES } from "$lib/themes";
  import { settings } from "$lib/settings.svelte";
  import { batch } from "$lib/batch.svelte";
  import { updater } from "$lib/updater.svelte";
  import { whatsNew } from "$lib/whats-new.svelte";
  import { cn } from "$lib/utils";
  import { motionMs } from "$lib/motion";
  import PageHeader from "$lib/components/app/PageHeader.svelte";
  import Panel from "$lib/components/app/Panel.svelte";
  import SettingRow from "$lib/components/app/SettingRow.svelte";
  import SegmentedControl from "$lib/components/app/SegmentedControl.svelte";
  import pkg from "../../../package.json";

  let appVersion = $state(pkg.version);

  const sections = [
    { id: "raccourci", label: "Raccourci global" },
    { id: "transcription", label: "Transcription" },
    { id: "corpus", label: "Données & export" },
    { id: "apparence", label: "Interface" },
    { id: "avance", label: "Avancé" },
    { id: "application", label: "Application" },
  ];

  let activeSection = $state("raccourci");

  onMount(() => {
    const observer = new IntersectionObserver(
      (entries) => {
        for (const entry of entries) {
          if (entry.isIntersecting) activeSection = entry.target.id;
        }
      },
      { rootMargin: "-8% 0px -72% 0px", threshold: 0 },
    );
    for (const s of sections) {
      const el = document.getElementById(s.id);
      if (el) observer.observe(el);
    }
    return () => observer.disconnect();
  });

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

<div class="nju-page max-w-[1040px]">
  <PageHeader
    title="Paramètres"
    description="Raccourci, transcription, corpus, apparence et mises à jour."
  >
    <AlertDialog>
      <AlertDialogTrigger>
        {#snippet child({ props })}
          <Button {...props} variant="ghost" size="sm" class="text-muted-foreground hover:text-danger">
            <RotateCcw class="size-3.5" aria-hidden="true" />
            Réinitialiser
          </Button>
        {/snippet}
      </AlertDialogTrigger>
      <AlertDialogContent>
        <AlertDialogHeader>
          <AlertDialogTitle>Réinitialiser tous les réglages ?</AlertDialogTitle>
          <AlertDialogDescription>
            Les préférences de l'application reviennent aux valeurs par défaut. L'historique, les
            modèles, les serveurs et les données du Labo ne sont pas touchés.
          </AlertDialogDescription>
        </AlertDialogHeader>
        <AlertDialogFooter>
          <AlertDialogCancel>Annuler</AlertDialogCancel>
          <AlertDialogAction variant="destructive" size="sm" onclick={resetAll}>
            Réinitialiser
          </AlertDialogAction>
        </AlertDialogFooter>
      </AlertDialogContent>
    </AlertDialog>
  </PageHeader>

  <div class="@container">
    <div class="grid gap-6 @3xl:grid-cols-[184px_minmax(0,1fr)] @3xl:items-start">
      <!-- Index des sections (large) -->
      <nav class="hidden @3xl:sticky @3xl:top-4 @3xl:block" aria-label="Sections des paramètres">
        <ul class="border-l border-border">
          {#each sections as s (s.id)}
            <li>
              <a
                href="#{s.id}"
                class={cn(
                  "-ml-px block border-l-2 py-1.5 pl-3 text-[13px] transition-colors duration-150 outline-none",
                  "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background",
                  activeSection === s.id
                    ? "border-primary font-medium text-primary"
                    : "border-transparent text-muted-foreground hover:text-foreground",
                )}
                aria-current={activeSection === s.id ? "location" : undefined}
                onclick={() => (activeSection = s.id)}
              >
                {s.label}
              </a>
            </li>
          {/each}
        </ul>
      </nav>

      <div class="min-w-0 space-y-5">
        <!-- Raccourci global -->
        <Panel
          id="raccourci"
          title="Raccourci global"
          description="Démarrer / arrêter l'enregistrement depuis n'importe quelle application."
          flush
          class="scroll-mt-4"
        >
          <SettingRow
            label="Raccourci actif"
            for="hotkey-enabled"
            description="La transcription est copiée automatiquement : colle avec Ctrl+V dans l'appli active."
          >
            <Switch
              id="hotkey-enabled"
              checked={settings.data.hotkeyEnabled}
              onCheckedChange={toggleHotkey}
            />
          </SettingRow>
          <SettingRow
            label="Combinaison"
            for="hotkey"
            description="Ex. Ctrl+Shift+Space — la touche est enregistrée telle quelle."
          >
            <div class="flex items-center gap-2">
              <Input
                id="hotkey"
                bind:value={textDraft.hotkey}
                onblur={() => commitText("hotkey")}
                onkeydown={(e) => e.key === "Enter" && applyHotkey()}
                placeholder="Ctrl+Shift+Space"
                class="w-[184px] font-mono"
              />
              <Button size="sm" onclick={applyHotkey} disabled={savingHotkey} class="shrink-0">
                {#if savingHotkey}
                  <Loader2 class="size-3.5 animate-spin" aria-hidden="true" />
                {:else}
                  <Save class="size-3.5" aria-hidden="true" />
                {/if}
                Appliquer
              </Button>
            </div>
          </SettingRow>
        </Panel>

        <!-- Transcription -->
        <Panel
          id="transcription"
          title="Transcription"
          description="Enregistrement, découpage et modèle de langue."
          flush
          class="scroll-mt-4"
        >
          <SettingRow
            label="Durée min d'enregistrement"
            for="min-record"
            description="Un relâchement plus précoce est ignoré (« Trop court, maintiens plus longtemps »)."
          >
            {@render numberControl("min-record", "minRecordSec", "decimal", "s")}
          </SettingRow>
          <SettingRow
            label="Taille max fichier déposé"
            for="max-file"
            description="Au-delà, le fichier est refusé avant transcription."
          >
            {@render numberControl("max-file", "maxFileMB", "numeric", "Mo")}
          </SettingRow>
          <SettingRow
            label="Découpage des longs audios"
            for="chunk-secs"
            description="Durée maximale par morceau envoyé au moteur."
          >
            {@render numberControl("chunk-secs", "chunkSecs", "numeric", "s")}
          </SettingRow>
          <SettingRow
            label="Timeout test serveur"
            for="timeout-test"
            description="Délai avant d'abandonner le test de connexion."
          >
            {@render numberControl("timeout-test", "serverTestTimeout", "numeric", "s")}
          </SettingRow>
          <SettingRow
            label="Timeout transcription serveur"
            for="timeout-transcribe"
            description="Délai avant d'abandonner une requête de transcription distante."
          >
            {@render numberControl("timeout-transcribe", "serverTranscribeTimeout", "numeric", "s")}
          </SettingRow>

          <div class="border-t border-border bg-surface-2/40 px-4 py-3.5">
            <p class="text-[13px] leading-snug font-medium text-foreground">
              Modèle de langue KenLM
              <span class="ml-1 font-mono text-[11px] font-normal text-muted-foreground">
                Wav2Vec2 / Zipformer CTC
              </span>
            </p>
            <p class="mt-0.5 text-xs text-muted-foreground">
              Utilisé si le dossier du modèle contient
              <code class="rounded bg-surface-3 px-1 py-0.5 font-mono text-[11px] text-foreground">lm.bin</code>
              ou
              <code class="rounded bg-surface-3 px-1 py-0.5 font-mono text-[11px] text-foreground">lm.arpa</code>.
            </p>
            <div class="mt-3 grid grid-cols-1 gap-x-4 gap-y-3 sm:grid-cols-3">
              <div class="space-y-1.5">
                <Label for="lm-weight" class="text-xs font-medium text-muted-foreground">Poids LM</Label>
                <Input
                  id="lm-weight"
                  type="text"
                  inputmode="decimal"
                  bind:value={numDraft.lmWeight}
                  onblur={() => commitNumber("lmWeight")}
                  onkeydown={(e) => e.key === "Enter" && commitNumber("lmWeight")}
                  class="font-mono tabular-nums"
                />
              </div>
              <div class="space-y-1.5">
                <Label for="lm-word-bonus" class="text-xs font-medium text-muted-foreground">Bonus mot</Label>
                <Input
                  id="lm-word-bonus"
                  type="text"
                  inputmode="decimal"
                  bind:value={numDraft.lmWordBonus}
                  onblur={() => commitNumber("lmWordBonus")}
                  onkeydown={(e) => e.key === "Enter" && commitNumber("lmWordBonus")}
                  class="font-mono tabular-nums"
                />
              </div>
              <div class="space-y-1.5">
                <Label for="lm-beam-size" class="text-xs font-medium text-muted-foreground">Beam CTC</Label>
                <Input
                  id="lm-beam-size"
                  type="text"
                  inputmode="numeric"
                  bind:value={numDraft.lmBeamSize}
                  onblur={() => commitNumber("lmBeamSize")}
                  onkeydown={(e) => e.key === "Enter" && commitNumber("lmBeamSize")}
                  class="font-mono tabular-nums"
                />
              </div>
            </div>
          </div>
        </Panel>

        <!-- Données & export -->
        <Panel
          id="corpus"
          title="Données & export"
          description="Historique et dataset d'entraînement."
          flush
          class="scroll-mt-4"
        >
          <SettingRow
            label="Langue (ISO 639-3)"
            for="language"
            description="Code inscrit dans l'en-tête du dataset exporté."
          >
            <Input
              id="language"
              bind:value={textDraft.language}
              onblur={() => commitText("language")}
              onkeydown={(e) => e.key === "Enter" && commitText("language")}
              placeholder="fmp"
              class="w-[112px] font-mono"
            />
          </SettingRow>
          <SettingRow
            label="Locuteur"
            for="speaker"
            description="Identifiant du locuteur dans le dataset exporté."
          >
            <Input
              id="speaker"
              bind:value={textDraft.speaker}
              onblur={() => commitText("speaker")}
              onkeydown={(e) => e.key === "Enter" && commitText("speaker")}
              placeholder="speaker_001"
              class="w-[164px] font-mono"
            />
          </SettingRow>
          <SettingRow
            label="Exporter uniquement les corrigées"
            for="corrected-only"
            description="Les transcriptions non corrigées sont ignorées lors de l'export .tsv."
          >
            <Switch
              id="corrected-only"
              checked={settings.data.correctedOnly}
              onCheckedChange={(v) => settings.update({ correctedOnly: v })}
            />
          </SettingRow>
          <SettingRow
            label="Entrées chargées dans l'historique"
            for="history-limit"
            description="Nombre maximal de transcriptions lues au chargement de l'historique."
          >
            {@render numberControl("history-limit", "historyLimit", "numeric")}
          </SettingRow>
        </Panel>

        <!-- Interface -->
        <Panel
          id="apparence"
          title="Interface"
          description="Apparence et comportement de la fenêtre."
          flush
          class="scroll-mt-4"
        >
          <SettingRow label="Thème" description="Clair, sombre ou selon le réglage du système.">
            <SegmentedControl
              ariaLabel="Sélection du thème"
              options={options}
              value={theme.mode}
              onValueChange={(v) => theme.set(v as Theme)}
            />
          </SettingRow>
          <SettingRow
            label="Couleur d'accent"
            description="Change la teinte des actions et des états actifs ; les contrastes restent ceux du thème."
            stack
          >
            <div class="flex flex-wrap gap-1.5" role="group" aria-label="Couleur du thème">
              {#each PALETTES as palette}
                {@const active = theme.palette === palette.id}
                <button
                  type="button"
                  class={cn(
                    "flex items-center gap-2 rounded-lg border px-2.5 py-1.5 text-xs font-medium transition-colors duration-150 outline-none",
                    "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-card",
                    active
                      ? "border-primary/50 bg-primary/[0.09] text-foreground"
                      : "border-border text-muted-foreground hover:bg-surface-2 hover:text-foreground",
                  )}
                  aria-pressed={active}
                  onclick={() => theme.setPalette(palette.id)}
                >
                  <span class="size-3.5 rounded-full" style="background: {palette.swatch}"></span>
                  {palette.label}
                </button>
              {/each}
            </div>
          </SettingRow>
          {#if settings.data.devMode}
            <div transition:slide={{ duration: motionMs(160) }}>
              <SettingRow
                label="Ambiance Night Lab"
                for="labo-ambiance"
                description="Palette nocturne et fondu de transition pendant le mode Labo. Désactive-la pour garder ton thème ci-dessus."
              >
                <Switch
                  id="labo-ambiance"
                  checked={settings.data.laboAmbiance}
                  onCheckedChange={(v) => settings.update({ laboAmbiance: v })}
                />
              </SettingRow>
            </div>
          {/if}
          <SettingRow
            label="Copie automatique"
            for="copy-auto"
            description="Copier chaque transcription dans le presse-papiers dès qu'elle est prête."
          >
            <Switch
              id="copy-auto"
              checked={settings.data.copyAuto}
              onCheckedChange={(v) => settings.update({ copyAuto: v })}
            />
          </SettingRow>
          <SettingRow
            label="Rester en fond"
            for="background"
            description="Fermer la fenêtre la masque (icône de notification) au lieu de quitter."
          >
            <Switch
              id="background"
              checked={settings.data.runInBackground}
              onCheckedChange={toggleBackground}
            />
          </SettingRow>
        </Panel>

        <!-- Avancé -->
        <Panel
          id="avance"
          title="Avancé"
          description="Options de développement."
          flush
          class="scroll-mt-4"
        >
          {#snippet actions()}
            <Button
              variant="ghost"
              size="sm"
              class="self-center"
              onclick={() => (advancedOpen = !advancedOpen)}
              aria-expanded={advancedOpen}
              aria-controls="advanced-settings"
            >
              {advancedOpen ? "Masquer" : "Afficher"}
              <ChevronRight
                class={cn("size-3.5 transition-transform duration-150", advancedOpen && "rotate-90")}
                aria-hidden="true"
              />
            </Button>
          {/snippet}

          {#if advancedOpen}
            <div id="advanced-settings" transition:slide={{ duration: motionMs(160) }}>
              <SettingRow
                label="Mode développeur"
                for="dev-mode"
                description="Débloque le Labo (transcription de dossiers entiers) dans le menu latéral."
                danger={batch.running
                  ? "Un lot est en cours : arrête-le depuis le Labo avant de changer de mode."
                  : undefined}
              >
                <Switch
                  id="dev-mode"
                  checked={settings.data.devMode}
                  disabled={batch.running}
                  onCheckedChange={(v) => void settings.update({ devMode: v })}
                />
              </SettingRow>
              {#if settings.data.devMode}
                <div transition:slide={{ duration: motionMs(160) }}>
                  <SettingRow
                    label="Ouvrir le Labo"
                    description="Le Labo garde ses lots dans une base séparée : rien n'entre dans l'historique."
                  >
                    <Button variant="outline" size="sm" onclick={() => goto("/labo")}>
                      <FlaskConical class="size-3.5" aria-hidden="true" />
                      Ouvrir le Labo
                    </Button>
                  </SettingRow>
                </div>
              {/if}
              <SettingRow
                label="Données du Labo"
                description="Supprime tous les lots, transcriptions et corrections enregistrés par le Labo."
              >
                <AlertDialog>
                  <AlertDialogTrigger>
                    {#snippet child({ props })}
                      <Button
                        {...props}
                        variant="outline"
                        size="sm"
                        class="text-danger hover:text-danger"
                        disabled={batch.running}
                        title={batch.running ? "Un lot est en cours" : undefined}
                      >
                        <Trash2 class="size-3.5" aria-hidden="true" />
                        Supprimer
                      </Button>
                    {/snippet}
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
                        variant="destructive"
                        size="sm"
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
              </SettingRow>
              <p class="border-t border-border px-4 py-3 text-xs leading-relaxed text-muted-foreground">
                Ces options restent enregistrées localement et n'ont aucun effet tant que le mode
                développeur est désactivé.
              </p>
            </div>
          {/if}
        </Panel>

        <!-- Mises à jour & à propos -->
        <Panel
          id="application"
          title="Application"
          description={`Mises à jour et informations — version ${appVersion}, canal stable GitHub Releases.`}
          flush
          class="scroll-mt-4"
        >
          <div class="border-b border-border px-4 py-3.5">
            {#if updater.status === "checking"}
              <div class="flex items-center justify-between gap-4">
                <p class="flex items-center gap-2 text-xs text-muted-foreground">
                  <Loader2 class="size-3.5 animate-spin" aria-hidden="true" />
                  Vérification en cours…
                </p>
              </div>
            {:else if updater.status === "available" || updater.status === "downloading" || updater.status === "ready"}
              <div class="flex flex-wrap items-center justify-between gap-3">
                <div class="min-w-0">
                  <p class="text-[13px] font-medium text-foreground">
                    Version {updater.availableVersion} disponible
                  </p>
                  <p class="mt-0.5 text-xs text-muted-foreground">
                    {updater.status === "downloading"
                      ? `Téléchargement et installation… ${updater.progress}%`
                      : updater.status === "ready"
                        ? "Installation prête, redémarrage en cours…"
                        : "Une nouvelle version est publiée sur GitHub Releases."}
                  </p>
                </div>
                <Button
                  size="sm"
                  onclick={installUpdate}
                  disabled={updater.status === "downloading" || updater.status === "ready"}
                >
                  <Download class="size-3.5" aria-hidden="true" />
                  {updater.status === "downloading"
                    ? "Installation…"
                    : updater.status === "ready"
                      ? "Redémarrage…"
                      : "Installer et relancer"}
                </Button>
              </div>
              {#if updater.status === "downloading"}
                <div class="mt-3 h-1.5 w-full overflow-hidden rounded-full bg-surface-2" aria-hidden="true">
                  <div
                    class="h-full rounded-full bg-primary transition-[width] duration-300"
                    style="width: {updater.progress}%"
                  ></div>
                </div>
              {/if}
              {#if updater.notes}
                <p class="mt-2.5 text-xs leading-relaxed whitespace-pre-line text-muted-foreground">
                  {updater.notes}
                </p>
              {/if}
            {:else if updater.status === "up-to-date"}
              <div class="flex flex-wrap items-center justify-between gap-3">
                <p class="text-xs text-muted-foreground">Tu es à jour.</p>
                <Button variant="ghost" size="sm" onclick={checkUpdatesManual}>
                  <RefreshCw class="size-3.5" aria-hidden="true" />
                  Revérifier
                </Button>
              </div>
            {:else if updater.status === "error"}
              <div class="flex flex-wrap items-center justify-between gap-3">
                <p class="text-xs text-danger">Échec : {updater.error}</p>
                <Button variant="ghost" size="sm" onclick={checkUpdatesManual}>Réessayer</Button>
              </div>
            {:else}
              <div class="flex flex-wrap items-center justify-between gap-3">
                <p class="text-xs text-muted-foreground">
                  Vérifie si une nouvelle version est publiée.
                </p>
                <Button variant="outline" size="sm" onclick={checkUpdatesManual}>
                  <RefreshCw class="size-3.5" aria-hidden="true" />
                  Vérifier les mises à jour
                </Button>
              </div>
            {/if}
          </div>

          <SettingRow
            label="Nouveautés"
            description="Consulter les nouveautés de la version installée."
          >
            <Button variant="ghost" size="sm" onclick={() => whatsNew.showCurrent()}>
              <Sparkles class="size-3.5" aria-hidden="true" />
              Nouveautés
            </Button>
          </SettingRow>

          <div class="flex flex-wrap items-center justify-between gap-x-4 gap-y-1 border-t border-border bg-surface-2/40 px-4 py-3 text-xs text-muted-foreground">
            <p>Njū' — transcription de la parole pour le fe'efe'e</p>
            <p class="font-mono text-[11px]">v{appVersion} · Tauri + SvelteKit</p>
          </div>
        </Panel>
      </div>
    </div>
  </div>
</div>

{#snippet numberControl(
  id: string,
  field: NumField,
  inputmode: "numeric" | "decimal",
  unit?: string,
)}
  <div class="relative w-[132px]">
    <Input
      {id}
      type="text"
      {inputmode}
      bind:value={numDraft[field]}
      onblur={() => commitNumber(field)}
      onkeydown={(e) => e.key === "Enter" && commitNumber(field)}
      class={cn("text-right font-mono tabular-nums", unit && "pr-9")}
    />
    {#if unit}
      <span
        class="pointer-events-none absolute top-1/2 right-2.5 -translate-y-1/2 font-mono text-[11px] text-muted-foreground"
        aria-hidden="true">{unit}</span
      >
    {/if}
  </div>
{/snippet}
