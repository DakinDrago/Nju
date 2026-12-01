<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { engines, dotClass, localKey } from "$lib/engines.svelte";
  import { transcribe, cancelTranscription } from "$lib/transcribe";
  import { Button } from "$lib/components/ui/button";
  import { Card, CardHeader, CardTitle, CardContent } from "$lib/components/ui/card";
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
  import { Mic, MicOff, Copy, Check, AlertCircle, FileUp, Loader2 } from "@lucide/svelte";
  import { toast } from "svelte-sonner";
  import { writeText } from "@tauri-apps/plugin-clipboard-manager";
  import { toggleRequests, consumeRecordingToggle } from "$lib/recording";
  import { nfc } from "$lib/text";

  const engineState = $derived(
    engines.active ? (engines.status[engines.active.id]?.state ?? "unknown") : "unknown",
  );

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

  let stream: MediaStream | null = null;
  let mediaRecorder: MediaRecorder | null = null;
  let recordStartTime = 0;
  let startToken = 0;
  let acquireToken = 0;

  // Check if model is loaded
  const modelLoaded = $derived(engines.active && engines.status[engines.active.id]?.state === "online");
  const modelStatus = $derived(engines.active ? engines.status[engines.active.id]?.state : "unknown");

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
</script>

<div class="mx-auto flex w-full max-w-2xl flex-col items-center px-4 py-8 text-center md:px-8 md:py-12">
  <h1 class="text-2xl font-semibold tracking-tight">Nouvelle transcription</h1>
  <p class="mt-2 mb-5 text-sm text-muted-foreground">Maintenir le bouton pour parler</p>

  <!-- Model status indicator + sélecteur rapide -->
  <div class="mb-6 flex items-center justify-center gap-2">
    <DropdownMenu>
      <DropdownMenuTrigger
        class="inline-flex h-6 items-center gap-2 rounded-full border border-border bg-card px-3 text-xs text-muted-foreground transition-colors hover:text-foreground"
        aria-label="Choisir le moteur de transcription"
      >
        <span class={`size-2 rounded-full ${dotClass[engineState]}`}></span>
        {engines.active?.name ?? "Aucun moteur"}
      </DropdownMenuTrigger>
      <DropdownMenuContent align="center" class="w-64">
        <DropdownMenuLabel class="text-xs">Choisir un moteur</DropdownMenuLabel>
        <DropdownMenuSeparator />
        {#each allEngines as e (e.id)}
          {@const st = engines.status[e.id]?.state ?? "unknown"}
          <DropdownMenuItem onSelect={() => engines.setActive(e.id)} class="gap-2">
            <span class={`size-2 shrink-0 rounded-full ${dotClass[st]}`}></span>
            <span class="truncate">{e.name}</span>
            {#if engines.activeId === e.id}
              <Check class="ml-auto h-3 w-3 shrink-0" />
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
    
    <div
      class={`inline-flex h-6 min-w-[9.5rem] items-center justify-center gap-1.5 rounded-full border px-3 text-xs ${
        modelStatus === "online"
          ? "border-emerald-600/20 bg-emerald-500/10 text-emerald-700 dark:border-emerald-400/20 dark:bg-emerald-400/10 dark:text-emerald-400"
          : modelStatus === "checking"
            ? "border-amber-500/20 bg-amber-500/10 text-amber-700 dark:border-amber-400/20 dark:bg-amber-400/10 dark:text-amber-400"
            : "border-destructive/20 bg-destructive/10 text-destructive"
      }`}
    >
      {#if modelStatus === "online"}
        <span class="size-1.5 rounded-full bg-emerald-500"></span>
        Modèle prêt
      {:else if modelStatus === "checking"}
        <Loader2 class="h-3 w-3 animate-spin" />
        Chargement…
      {:else}
        <AlertCircle class="h-3 w-3 shrink-0" />
        Modèle non chargé
      {/if}
    </div>
  </div>

  <Button
    class="grid size-28 touch-none place-items-center rounded-full text-base font-medium shadow-lg transition select-none md:size-36"
    variant={recording ? "destructive" : "default"}
    size="icon"
    onpointerdown={(e) => {
      e.currentTarget.setPointerCapture(e.pointerId);
      start();
    }}
    onpointerup={stop}
    onpointercancel={stop}
    oncontextmenu={(e) => e.preventDefault()}
    aria-label={recording ? "Arrêter l'enregistrement" : "Démarrer l'enregistrement"}
    disabled={!modelLoaded || transcribing || processingFile}
  >
    <span class="flex flex-col items-center gap-1">
      {#if recording}
        <Mic class="size-6" />
        <span class="text-xs">Relâcher</span>
      {:else}
        <MicOff class="size-6" />
        <span class="text-xs">Maintenir</span>
      {/if}
    </span>
  </Button>

  <p class="mt-6 min-h-6 text-sm text-muted-foreground">
    {recording ? `Enregistrement… ${formatElapsed(elapsedSec)}` : status}
  </p>
  <div class="mt-2 flex h-7 items-center justify-center gap-2">
    {#if transcribing && canCancel}
      <Button variant="outline" size="sm" onclick={cancel}>
        Annuler
      </Button>
    {:else if transcribing}
      <span class="text-xs text-muted-foreground">Annulation indisponible pour un serveur</span>
    {/if}
  </div>

  <section class="mt-10 w-full text-left">
    <Card>
      <CardHeader class="flex min-h-8 flex-row items-center justify-between">
        <CardTitle class="text-xs font-medium tracking-wide text-muted-foreground uppercase">Transcription</CardTitle>
        <Button
          variant="ghost"
          size="icon"
          onclick={copyToClipboard}
          class={copied ? "text-emerald-600 dark:text-emerald-400" : ""}
          aria-label={copied ? "Copié !" : "Copier la transcription"}
          disabled={!result}
        >
          {#if copied}
            <Check class="h-4 w-4 text-emerald-600 dark:text-emerald-400" />
          {:else}
            <Copy class="h-4 w-4" />
          {/if}
        </Button>
      </CardHeader>
      <CardContent class="min-h-28 text-base leading-relaxed">
        {#if result}
          <div class="whitespace-pre-wrap">{result}</div>
        {:else}
          <p class="text-muted-foreground">La transcription apparaîtra ici...</p>
        {/if}
      </CardContent>
    </Card>
  </section>

  <section class="mt-6 w-full text-left">
    <div
      role="button"
      tabindex="0"
      aria-label="Déposer un fichier audio à transcrire"
      class={`flex flex-col items-center justify-center gap-2 rounded-xl border border-dashed p-8 text-center transition-colors ${
        dragOver
          ? "border-accent bg-accent/10"
          : "border-border bg-surface hover:border-accent/50"
      } ${processingFile ? "opacity-70" : "cursor-pointer"}`}
      ondragover={(e) => {
        e.preventDefault();
        if (!processingFile) dragOver = true;
      }}
      ondragleave={() => (dragOver = false)}
      ondrop={handleDrop}
      onclick={() => {
        if (!processingFile) fileInput?.click();
      }}
      onkeydown={(e) => {
        if (!processingFile && (e.key === "Enter" || e.key === " ")) fileInput?.click();
      }}
    >
      {#if processingFile}
        <Loader2 class="h-8 w-8 animate-spin text-accent" />
        <p class="text-sm font-medium">
          {#if progress && progress.total > 1}
            Transcription en cours... {progress.done}/{progress.total} morceaux · {formatElapsed(elapsedSec)}
          {:else}
            Transcription en cours... {formatElapsed(elapsedSec)}
          {/if}
        </p>
        <p class="text-xs text-muted-foreground">Les longs audios sont découpés automatiquement, patiente.</p>
        {#if canCancel}
          <Button
            variant="outline"
            size="sm"
            onclick={(e) => {
              e.stopPropagation();
              cancel();
            }}
          >
            Annuler
          </Button>
        {/if}
      {:else}
        <FileUp class="h-8 w-8 text-muted-foreground" />
        <p class="text-sm font-medium">Glisse un fichier audio ici</p>
        <p class="text-xs text-muted-foreground">ou clique pour choisir (mp3, wav, ogg, webm... · max {settings.data.maxFileMB} Mo)</p>
      {/if}
      <input
        type="file"
        accept="audio/*"
        class="hidden"
        bind:this={fileInput}
        onchange={handleFileInput}
      />
    </div>
  </section>
</div>
