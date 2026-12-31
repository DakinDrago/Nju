<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { engines, localKey } from "$lib/engines.svelte";
  import { transcribe, cancelTranscription } from "$lib/transcribe";
  import { Button } from "$lib/components/ui/button";
  import {
    DropdownMenu,
    DropdownMenuTrigger,
    DropdownMenuContent,
    DropdownMenuItem,
    DropdownMenuLabel,
    DropdownMenuSeparator,
  } from "$lib/components/ui/dropdown-menu";
  import { microphone } from "$lib/stores";
  import { settings } from "$lib/settings.svelte";
  import {
    Mic,
    Copy,
    Check,
    FileUp,
    Loader2,
    ChevronDown,
    AudioLines,
    Square,
    ArrowRight,
  } from "@lucide/svelte";
  import { toast } from "svelte-sonner";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { toggleRequests, consumeRecordingToggle } from "$lib/recording";
  import { nfc } from "$lib/text";
  import { engineTone, engineLabel, TONE_DOT } from "$lib/status";
  import { cn } from "$lib/utils";
  import PageHeader from "$lib/components/app/PageHeader.svelte";
  import Panel from "$lib/components/app/Panel.svelte";
  import StatusBadge from "$lib/components/app/StatusBadge.svelte";
  import Callout from "$lib/components/app/Callout.svelte";
  import Kbd from "$lib/components/app/Kbd.svelte";
  import EmptyState from "$lib/components/app/EmptyState.svelte";
  import AudioLevel from "$lib/components/app/AudioLevel.svelte";

  const engineState = $derived(
    engines.active ? (engines.status[engines.active.id]?.state ?? "unknown") : "unknown",
  );
  const activeKind = $derived(engines.active?.kind === "server" ? "server" : "local");

  // L'annulation n'existe que pour le moteur local : une requête serveur ne
  // peut pas être interrompue proprement côté Rust.
  const canCancel = $derived(engines.active?.kind === "local");

  // Tous les moteurs (modèles locaux + serveurs) pour le sélecteur rapide
  const allEngines = $derived([
    ...engines.locals.map((m) => ({ id: localKey(m.id), name: m.name })),
    ...engines.servers.map((s) => ({ id: s.id, name: s.name })),
  ]);

  let status = $state("Prêt");
  let result = $state("");
  let recording = $state(false);
  let transcribing = $state(false);
  let progress = $state<{ done: number; total: number } | null>(null);
  let copied = $state(false);
  let processingFile = $state(false);
  let dragOver = $state(false);
  let elapsedSec = $state(0);

  let fileInput: HTMLInputElement | null = null;
  let elapsedTimer: ReturnType<typeof setInterval> | null = null;

  let stream = $state.raw<MediaStream | null>(null);
  let mediaRecorder: MediaRecorder | null = null;
  let recordStartTime = 0;
  let startToken = 0;
  let acquireToken = 0;

  // Check if model is loaded
  const modelLoaded = $derived(engines.active && engines.status[engines.active.id]?.state === "online");
  const modelStatus = $derived(engines.active ? engines.status[engines.active.id]?.state : "unknown");
  const busy = $derived(transcribing || processingFile);
  const isError = $derived(result.startsWith("Erreur : "));
  const errorText = $derived(isError ? result.slice("Erreur : ".length) : "");
  const progressPct = $derived(
    progress && progress.total > 0 ? Math.min(100, Math.round((progress.done / progress.total) * 100)) : 0,
  );

  /**
   * Ouvre (ou rouvre) le flux du micro demandé, avec repli sur le micro par
   * défaut. Les libellés n'étant exposés qu'après autorisation, réénumère les
   * périphériques en silence après un succès.
   */
  async function acquireStream(deviceId?: string | null): Promise<MediaStream | null> {
    const token = ++acquireToken;
    try {
      stream?.getTracks().forEach((t) => t.stop());
    } catch { /* ignore */ }
    stream = null;

    const constraints: MediaStreamConstraints = deviceId
      ? { audio: { deviceId: { exact: deviceId } } }
      : { audio: true };

    let acquired: MediaStream | null = null;
    try {
      acquired = await navigator.mediaDevices.getUserMedia(constraints);
    } catch (e) {
      console.warn("Micro sélectionné indisponible, utilisation du micro par défaut:", e);
      try {
        acquired = await navigator.mediaDevices.getUserMedia({ audio: true });
      } catch (err) {
        console.error(err);
        if (token === acquireToken) {
          stream = null;
          status = "Impossible d'accéder au microphone";
        }
        return null;
      }
    }

    if (!acquired) return null;

    // Une acquisition plus récente a pris le relais : libère ce flux orphelin.
    if (token !== acquireToken) {
      acquired.getTracks().forEach((t) => t.stop());
      return null;
    }

    stream = acquired;
    // L'autorisation débloque les libellés des périphériques.
    void microphone.loadDevices(true);
    if (status === "Impossible d'accéder au microphone") status = "Prêt";
    return acquired;
  }

  /**
   * Demande une fois l'autorisation micro puis referme immédiatement le flux :
   * les libellés des périphériques deviennent disponibles sans laisser le micro
   * ouvert en permanence.
   */
  let micPrimed = false;
  async function primeMicPermission() {
    if (micPrimed || recording || stream) return;
    micPrimed = true;
    try {
      const primed = await navigator.mediaDevices.getUserMedia({ audio: true });
      // Un enregistrement a pu démarrer entre-temps : on ne vole pas son flux.
      if (recording || stream) {
        primed.getTracks().forEach((t) => t.stop());
        return;
      }
      primed.getTracks().forEach((t) => t.stop());
      void microphone.loadDevices(true);
    } catch {
      // Refus ou absence de micro : l'utilisateur sera averti au démarrage.
    }
  }

  /** Message d'erreur : une annulation n'est pas une erreur. */
  function handleTranscribeError(err: unknown) {
    const message = String(err);
    if (/annul/i.test(message)) {
      status = "Transcription annulée";
      return;
    }
    result = "Erreur : " + message;
    status = "Erreur";
    console.error(err);
  }

  onMount(() => {
    let cancelled = false;

    // Changement de micro : on ne rouvre le flux que s'il était déjà ouvert.
    // (Le micro n'est plus acquis au démarrage, seulement à la demande.)
    const unsubMic = microphone.subscribe((id) => {
      if (cancelled || recording || !stream) return;
      void acquireStream(id || undefined);
    });

    // Raccourci global (Ctrl+Maj+Espace), relayé par le layout pour fonctionner
    // depuis n'importe quelle page.
    const unsubToggle = toggleRequests.subscribe(() => {
      if (cancelled || !consumeRecordingToggle()) return;
      if (recording) void stop();
      else void start();
    });

    void primeMicPermission();

    return () => {
      cancelled = true;
      unsubMic();
      unsubToggle();
      stopElapsedTimer();
      stream?.getTracks().forEach((t) => t.stop());
    };
  });

  async function start() {
    if (recording || transcribing || processingFile) return;

    const token = ++startToken;

    if (!modelLoaded) {
      status = "Aucun modèle chargé. Allez dans Modèles pour en sélectionner un.";
      toast.error("Aucun modèle chargé. Allez dans Modèles pour en sélectionner un.");
      return;
    }

    // Micro débranché ou flux interrompu (veille, changement de périphérique) :
    // réacquérir avant d'enregistrer, sans redémarrer l'application.
    const hasLiveAudio = !!stream?.getAudioTracks().some((t) => t.readyState === "live");
    if (!hasLiveAudio) {
      await acquireStream($microphone || undefined);
      // Relâchement du bouton ou nouvel essai pendant l'acquisition : abandon.
      if (token !== startToken) return;
    }

    // Aucun flux (échec d'acquisition, message déjà affiché) : ne pas démarrer.
    if (!stream) return;
    const activeStream = stream;

    const chunks: Blob[] = [];

    const mimeType = MediaRecorder.isTypeSupported("audio/webm;codecs=opus")
      ? "audio/webm;codecs=opus"
      : MediaRecorder.isTypeSupported("audio/webm")
        ? "audio/webm"
        : "";

    let recorder: MediaRecorder;
    try {
      recorder = new MediaRecorder(activeStream, mimeType ? { mimeType } : undefined);
    } catch (e) {
      console.warn("MediaRecorder fallback:", e);
      recorder = new MediaRecorder(activeStream);
    }
    mediaRecorder = recorder;

    recorder.ondataavailable = (e) => {
      if (e.data.size > 0) chunks.push(e.data);
    };

    recorder.onstop = async () => {
      const blob = new Blob(chunks, { type: recorder.mimeType || "audio/webm" });
      stopElapsedTimer();

      // Durée mesurée au chrono (fiable, indépendante du codec ; seuil réglable dans Paramètres)
      const recordedSec = (Date.now() - recordStartTime) / 1000;
      if (recordedSec < settings.data.minRecordSec) {
        status = "Trop court, maintiens plus longtemps";
        return;
      }

      status = "Transcription en cours...";
      transcribing = true;
      progress = null;
      try {
        result = await transcribe(blob, {
          chunkSecs: settings.data.chunkSecs,
          timeoutSecs: settings.data.serverTranscribeTimeout,
          onProgress: (done, total) => {
            progress = { done, total };
            status = total > 1 ? `Transcription ${done}/${total}…` : "Transcription en cours...";
          },
        });
        status = "Terminé";
        copied = false;
        // Copie auto (réglable dans Paramètres) pour coller ensuite dans l'appli active (Ctrl+V).
        if (settings.data.copyAuto) {
          try {
            await writeText(nfc(result));
            toast.success("Transcription copiée — colle avec Ctrl+V");
          } catch (e) {
            console.warn("Copie presse-papiers impossible:", e);
          }
        }
      } catch (err) {
        handleTranscribeError(err);
      } finally {
        transcribing = false;
        progress = null;
      }
    };

    recorder.start(100);
    recordStartTime = Date.now();
    startElapsedTimer();
    recording = true;
    status = "Enregistrement...";
  }

  async function stop() {
    // Annule aussi un démarrage encore en cours (acquisition asynchrone du
    // micro) : relâcher le bouton avant la fin ne doit pas lancer un
    // enregistrement.
    startToken++;
    if (!recording || !mediaRecorder) return;
    recording = false;
    stopElapsedTimer();
    mediaRecorder.stop();
    // Libère le micro dès la fin de l'enregistrement : l'indicateur système
    // s'éteint et le flux ne reste pas ouvert entre deux utilisations.
    stream?.getTracks().forEach((t) => t.stop());
    stream = null;
  }

  async function cancel() {
    if (!canCancel) return;
    status = "Annulation…";
    await cancelTranscription();
  }

  async function copyToClipboard() {
    if (!result) return;
    try {
      // Même API que la copie automatique : `navigator.clipboard` n'est pas
      // garanti dans toutes les WebView (contexte non sécurisé sous Linux).
      await writeText(nfc(result));
      copied = true;
      toast.success("Copié dans le presse-papiers");
      setTimeout(() => (copied = false), 2000);
    } catch {
      toast.error("Impossible de copier");
    }
  }

  function formatElapsed(sec: number): string {
    const m = Math.floor(sec / 60);
    const s = Math.floor(sec % 60);
    return `${m}:${s.toString().padStart(2, "0")}`;
  }

  function startElapsedTimer() {
    stopElapsedTimer();
    elapsedSec = 0;
    elapsedTimer = setInterval(() => {
      elapsedSec += 1;
    }, 1000);
  }

  function stopElapsedTimer() {
    if (elapsedTimer) {
      clearInterval(elapsedTimer);
      elapsedTimer = null;
    }
  }

  // Transcrit un fichier audio déposé ou choisi (réutilise le pipeline de transcription)
  async function transcribeFile(file: File) {
    if (processingFile || recording) return;

    if (!modelLoaded) {
      status = "Aucun modèle chargé. Allez dans Modèles pour en sélectionner un.";
      toast.error("Aucun modèle chargé. Allez dans Modèles pour en sélectionner un.");
      return;
    }

    if (!file.type.startsWith("audio/")) {
      status = "Fichier non supporté : dépose un fichier audio.";
      toast.error("Fichier non supporté : dépose un fichier audio.");
      return;
    }

    if (file.size > settings.data.maxFileMB * 1024 * 1024) {
      status = `Fichier trop volumineux (max ${settings.data.maxFileMB} Mo, réglable dans Paramètres).`;
      toast.error(`Fichier trop volumineux (max ${settings.data.maxFileMB} Mo).`);
      return;
    }

    processingFile = true;
    startElapsedTimer();
    status = `Transcription de ${file.name} en cours...`;
    transcribing = true;
    progress = null;
    try {
      result = await transcribe(file, {
        // L'extension réelle guide le décodage natif (le type MIME est parfois vide).
        extension: file.name.split(".").pop()?.toLowerCase(),
        chunkSecs: settings.data.chunkSecs,
        timeoutSecs: settings.data.serverTranscribeTimeout,
        onProgress: (done, total) => {
          progress = { done, total };
          status = total > 1 ? `Transcription de ${file.name} ${done}/${total}…` : `Transcription de ${file.name} en cours...`;
        },
      });
      status = "Terminé";
      copied = false;
      // Copie auto (réglable dans Paramètres) pour coller ensuite dans l'appli active (Ctrl+V).
      if (settings.data.copyAuto) {
        try {
          await writeText(result);
          toast.success("Transcription copiée — colle avec Ctrl+V");
        } catch (e) {
          console.warn("Copie presse-papiers impossible:", e);
        }
      }
    } catch (err) {
      handleTranscribeError(err);
    } finally {
      processingFile = false;
      transcribing = false;
      progress = null;
      stopElapsedTimer();
    }
  }

  function handleDrop(e: DragEvent) {
    e.preventDefault();
    dragOver = false;
    const file = e.dataTransfer?.files?.[0];
    if (file) void transcribeFile(file);
  }

  function handleFileInput(e: Event) {
    const input = e.target as HTMLInputElement;
    const file = input.files?.[0];
    if (file) void transcribeFile(file);
    input.value = "";
  }

  function pickFile() {
    if (!processingFile && !recording) fileInput?.click();
  }
</script>

<div class="nju-page max-w-[1120px]">
  <PageHeader
    title="Nouvelle transcription"
    description="Maintiens le bouton pour dicter, ou dépose un fichier audio à transcrire."
  />

  <div class="@container">
    <div class="grid gap-5 @2xl:grid-cols-[minmax(0,0.92fr)_minmax(0,1.08fr)] @2xl:items-start">
      <!-- Capture -->
      <div class="flex min-w-0 flex-col gap-5">
        <Panel title="Enregistrer" description="Le texte arrive dès que tu relâches le bouton.">
          <div class="flex flex-wrap items-center gap-2">
            <DropdownMenu>
              <DropdownMenuTrigger
                class="inline-flex h-8 min-w-0 items-center gap-2 rounded-lg border border-border bg-surface px-3 text-[13px] font-medium text-foreground transition-colors hover:border-border-strong/60 hover:bg-surface-2"
                aria-label="Choisir le moteur de transcription"
              >
                <span class={cn("size-2 shrink-0 rounded-full", TONE_DOT[engineTone(engineState)])}></span>
                <span class="max-w-[168px] truncate">{engines.active?.name ?? "Aucun moteur"}</span>
                <ChevronDown class="size-3.5 shrink-0 text-muted-foreground" aria-hidden="true" />
              </DropdownMenuTrigger>
              <DropdownMenuContent align="start" class="w-64">
                <DropdownMenuLabel class="text-xs text-muted-foreground">Choisir un moteur</DropdownMenuLabel>
                <DropdownMenuSeparator />
                {#each allEngines as e (e.id)}
                  {@const st = engines.status[e.id]?.state ?? "unknown"}
                  <DropdownMenuItem onSelect={() => engines.setActive(e.id)} class="gap-2">
                    <span class={cn("size-2 shrink-0 rounded-full", TONE_DOT[engineTone(st)])}></span>
                    <span class="truncate">{e.name}</span>
                    {#if engines.activeId === e.id}
                      <Check class="ml-auto size-3.5 shrink-0" />
                    {/if}
                  </DropdownMenuItem>
                {:else}
                  <DropdownMenuItem disabled>Aucun moteur configuré</DropdownMenuItem>
                {/each}
                <DropdownMenuSeparator />
                <DropdownMenuItem onSelect={() => goto("/modeles")} class="gap-2 text-muted-foreground">
                  Gérer les modèles…
                </DropdownMenuItem>
              </DropdownMenuContent>
            </DropdownMenu>

            <StatusBadge
              tone={engineTone(engineState)}
              label={engineLabel(engineState, activeKind)}
              pulse={engineState === "checking"}
            />
          </div>

          <div class="mt-4">
            <AudioLevel {stream} active={recording} />
          </div>

          <div class="mt-3 flex items-center gap-3">
            <Button
              class={cn(
                "h-11 flex-1 touch-none rounded-xl text-sm font-medium select-none",
                recording && "bg-rec text-white hover:bg-rec/90 dark:text-[#0e1114]",
              )}
              variant="default"
              onpointerdown={(e) => {
                e.currentTarget.setPointerCapture(e.pointerId);
                start();
              }}
              onpointerup={stop}
              onpointercancel={stop}
              oncontextmenu={(e) => e.preventDefault()}
              aria-label={recording ? "Arrêter l'enregistrement" : "Démarrer l'enregistrement"}
              disabled={!modelLoaded || busy}
            >
              {#if recording}
                <span class="nju-rec-dot size-2 rounded-full bg-current" aria-hidden="true"></span>
                Relâcher pour transcrire
              {:else}
                <Mic class="size-4" aria-hidden="true" />
                Maintenir pour parler
              {/if}
            </Button>
            <span
              class={cn(
                "w-[3.25rem] shrink-0 text-right font-mono text-[15px] tabular-nums",
                recording ? "text-rec" : "text-muted-foreground",
              )}
              aria-label="Durée"
            >
              {formatElapsed(elapsedSec)}
            </span>
          </div>

          <div class="mt-3 flex min-h-6 flex-wrap items-center justify-between gap-2">
            <p class="flex items-center gap-2 text-[13px] text-muted-foreground" aria-live="polite">
              {#if recording}
                <span class="nju-rec-dot size-1.5 rounded-full bg-rec" aria-hidden="true"></span>
                Enregistrement en cours…
              {:else}
                {status}
              {/if}
            </p>
            {#if transcribing && canCancel}
              <Button variant="outline" size="sm" onclick={cancel}>
                <Square class="size-3" aria-hidden="true" />
                Annuler
              </Button>
            {/if}
          </div>
          {#if transcribing && !canCancel}
            <p class="mt-1 text-xs text-muted-foreground">Annulation indisponible pour un serveur.</p>
          {/if}

          {#if !modelLoaded && !busy}
            <div class="mt-3">
              <Callout tone="warn">
                Aucun modèle chargé. Choisis ou télécharge un moteur dans
                <a href="/modeles" class="font-medium text-primary underline underline-offset-2">Modèles</a>.
              </Callout>
            </div>
          {/if}

          <div class="mt-4 flex flex-wrap items-center gap-2 border-t border-border pt-3 text-xs text-muted-foreground">
            <span>Raccourci global</span>
            <Kbd keys={settings.data.hotkey} />
            <span class="text-muted-foreground/80">— fonctionne depuis n'importe quelle page.</span>
          </div>
        </Panel>

        <!-- Import de fichier -->
        <div
          class={cn(
            "rounded-xl border border-dashed p-1 transition-colors",
            dragOver ? "border-primary bg-primary/5" : "border-border-strong/45",
          )}
          role="group"
          aria-label="Importer un fichier audio"
          ondragover={(e) => {
            e.preventDefault();
            if (!processingFile) dragOver = true;
          }}
          ondragleave={() => (dragOver = false)}
          ondrop={handleDrop}
        >
          <button
            type="button"
            class={cn(
              "flex w-full items-center gap-3 rounded-lg px-3 py-3 text-left transition-colors outline-none",
              "hover:bg-surface-2 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background",
              (processingFile || recording) && "cursor-default opacity-80",
            )}
            disabled={processingFile || recording}
            onclick={pickFile}
          >
            <span
              class="grid size-9 shrink-0 place-items-center rounded-lg border border-border bg-surface-2 text-muted-foreground"
              aria-hidden="true"
            >
              {#if processingFile}
                <Loader2 class="size-4 animate-spin text-primary" />
              {:else}
                <FileUp class="size-4" />
              {/if}
            </span>
            <span class="min-w-0 flex-1">
              {#if processingFile}
                <span class="block text-[13px] font-medium text-foreground">
                  {#if progress && progress.total > 1}
                    Transcription en cours… {progress.done}/{progress.total} morceaux
                  {:else}
                    Transcription en cours…
                  {/if}
                  <span class="font-mono text-xs font-normal text-muted-foreground">· {formatElapsed(elapsedSec)}</span>
                </span>
                <span class="mt-1 block text-xs text-muted-foreground">
                  Les longs audios sont découpés automatiquement, patiente.
                </span>
                {#if progress && progress.total > 1}
                  <span class="mt-2 block h-1 w-full max-w-[240px] overflow-hidden rounded-full bg-surface-2" aria-hidden="true">
                    <span
                      class="block h-full rounded-full bg-primary transition-[width] duration-300"
                      style="width: {progressPct}%"
                    ></span>
                  </span>
                {/if}
              {:else}
                <span class="block text-[13px] font-medium text-foreground">
                  {dragOver ? "Relâche le fichier pour lancer la transcription" : "Glisse un fichier audio ici"}
                </span>
                <span class="mt-0.5 block text-xs text-muted-foreground">
                  ou clique pour choisir · mp3, wav, ogg, webm… · max {settings.data.maxFileMB} Mo
                </span>
              {/if}
            </span>
            {#if !processingFile}
              <ArrowRight class="size-4 shrink-0 text-muted-foreground" aria-hidden="true" />
            {/if}
          </button>
          <input
            type="file"
            accept="audio/*"
            class="hidden"
            bind:this={fileInput}
            onchange={handleFileInput}
          />
        </div>
      </div>

      <!-- Feuille de transcription -->
      <Panel flush class="min-w-0">
        <div class="flex items-center justify-between gap-3 border-b border-border px-5 py-3">
          <div class="flex items-center gap-2">
            <h2 class="text-[13px] font-semibold tracking-[-0.005em] text-foreground">Transcription</h2>
            {#if result && !isError}
              <span class="font-mono text-[11px] text-muted-foreground">
                {result.trim().split(/\s+/).filter(Boolean).length} mots
              </span>
            {/if}
          </div>
          <Button
            variant="ghost"
            size="sm"
            onclick={copyToClipboard}
            class={cn("h-7 gap-1.5 px-2 text-xs", copied && "text-ok")}
            aria-label={copied ? "Copié !" : "Copier la transcription"}
            disabled={!result || isError || busy}
          >
            {#if copied}
              <Check class="size-3.5" aria-hidden="true" />
              Copié
            {:else}
              <Copy class="size-3.5" aria-hidden="true" />
              Copier
            {/if}
          </Button>
        </div>

        <div class="min-h-[280px] p-5" aria-live="polite">
          {#if isError}
            <Callout tone="danger">
              <p class="font-medium">La transcription a échoué</p>
              <p class="mt-1 break-words text-muted-foreground">{errorText}</p>
            </Callout>
          {:else if transcribing}
            <div class="flex flex-col items-center justify-center px-4 py-10 text-center">
              <Loader2 class="size-6 animate-spin text-primary" aria-hidden="true" />
              <p class="mt-3 text-[13px] font-medium text-foreground">
                {processingFile && status.startsWith("Transcription de ")
                  ? status
                  : progress && progress.total > 1
                    ? `Transcription ${progress.done}/${progress.total}…`
                    : "Transcription en cours…"}
              </p>
              {#if progress && progress.total > 1}
                <div class="mt-3 w-full max-w-[260px]">
                  <div class="h-1.5 overflow-hidden rounded-full bg-surface-2" aria-hidden="true">
                    <div
                      class="h-full rounded-full bg-primary transition-[width] duration-300"
                      style="width: {progressPct}%"
                    ></div>
                  </div>
                  <p class="mt-1.5 font-mono text-xs text-muted-foreground">
                    {progress.done} / {progress.total} morceaux · {formatElapsed(elapsedSec)}
                  </p>
                </div>
              {:else}
                <p class="mt-1 font-mono text-xs text-muted-foreground">{formatElapsed(elapsedSec)}</p>
              {/if}
              {#if canCancel}
                <Button variant="outline" size="sm" class="mt-4" onclick={cancel}>
                  <Square class="size-3" aria-hidden="true" />
                  Annuler
                </Button>
              {/if}
            </div>
          {:else if result}
            <article
              class="nju-rise max-w-[70ch] font-serif text-[18px] leading-[1.65] whitespace-pre-wrap text-foreground"
              aria-label="Transcription"
            >{result}</article>
          {:else if recording}
            <div class="flex flex-col items-center justify-center px-4 py-10 text-center">
              <span class="flex items-end gap-1" aria-hidden="true">
                <span class="h-2 w-1 rounded-full bg-rec"></span>
                <span class="nju-rec-dot h-5 w-1 rounded-full bg-rec"></span>
                <span class="h-3 w-1 rounded-full bg-rec"></span>
              </span>
              <p class="mt-3 text-[13px] font-medium text-foreground">Écoute en cours…</p>
              <p class="mt-1 max-w-[38ch] text-xs leading-relaxed text-muted-foreground">
                Parle normalement, puis relâche le bouton : le texte s'écrira ici.
              </p>
            </div>
          {:else}
            <EmptyState
              icon={AudioLines}
              title="La transcription apparaîtra ici"
              description="Maintiens le bouton, dicte, puis relâche. Le texte s'affiche sur cette feuille, prêt à être copié ou corrigé dans l'historique."
              class="py-12"
            />
          {/if}
        </div>
      </Panel>
    </div>
  </div>
</div>
