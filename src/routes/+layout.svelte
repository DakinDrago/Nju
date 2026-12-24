<script lang="ts">
  import "../app.css";
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import Sidebar from "$lib/components/Sidebar.svelte";
  import { theme } from "$lib/theme.svelte";
  import { engines } from "$lib/engines.svelte";
  import { Toaster } from "$lib/components/ui/sonner";
  import { Select, SelectContent, SelectItem, SelectTrigger } from "$lib/components/ui/select";
  import { Button } from "$lib/components/ui/button";
  import { microphone } from "$lib/stores";
  import { settings } from "$lib/settings.svelte";
  import { updater } from "$lib/updater.svelte";
  import { whatsNew } from "$lib/whats-new.svelte";
  import { requestRecordingToggle } from "$lib/recording";
  import { labo } from "$lib/labo.svelte";
  import { restoreWindowGeometry, trackWindowGeometry } from "$lib/window-state";
  import LaboBadge from "$lib/components/LaboBadge.svelte";
  import LaboTransition from "$lib/components/LaboTransition.svelte";
  import WhatsNewDialog from "$lib/components/WhatsNewDialog.svelte";
  import { toast } from "svelte-sonner";
  import { persistStorageSnapshot, flushStorageSnapshot } from "$lib/storage-snapshot";
  import { listen } from "@tauri-apps/api/event";
  import { Mic, Loader2, RefreshCw } from "@lucide/svelte";

  let { children } = $props();

  const micDevices = microphone.devices;
  const micLoading = microphone.isLoading;
  const micSelectedDevice = microphone.selectedDevice;

  let updateCheckStarted = false;

  // Vérifie les mises à jour une fois l'éventuelle fenêtre « Nouveautés »
  // refermée, pour ne pas afficher un toast derrière le dialogue.
  $effect(() => {
    if (!whatsNew.ready || whatsNew.open || updateCheckStarted) return;
    updateCheckStarted = true;
    void updater.checkForUpdates(true).then((found) => {
      if (found) toast.success(`Mise à jour ${updater.availableVersion} disponible (voir Paramètres)`);
    });
  });

  // Le mode développeur pilote l'ambiance Night Lab (rideau d'entrée/sortie) ;
  // le réglage « Ambiance Night Lab » peut la couper en gardant le mode dev.
  $effect(() => {
    if (!settings.ready) return;
    labo.sync(settings.data.devMode);
  });
  $effect(() => {
    if (!settings.ready) return;
    if (settings.data.laboAmbiance !== labo.ambiance) labo.syncAmbiance();
  });

  onMount(() => {
    // Géométrie de la fenêtre : restaurée avant le premier rendu utile, puis
    // mémorisée à chaque déplacement (le Labo a besoin de place).
    void restoreWindowGeometry();
    let stopGeometry: (() => void) | null = null;
    void trackWindowGeometry().then((stop) => (stopGeometry = stop));
    // Instantané des réglages (préparation à une migration d'`identifier`) :
    // écrit le `localStorage` courant dans le dossier de données. Rien ne le
    // relit encore ; échec silencieux hors Tauri / sans disque (voir
    // storage-snapshot.ts). Lancé en premier, avant les init() qui écrivent.
    persistStorageSnapshot();
    // En premier : l'absence de données `nju-*` distingue une installation
    // neuve d'une mise à jour (voir whats-new.svelte.ts).
    void whatsNew.init();
    theme.init();
    // Les réglages (timeouts serveur) sont chargés avant le premier test de
    // connexion lancé par `engines.init()`.
    void settings.init().then(() => {
      // L'habillage Night Lab lit les réglages : il démarre après eux.
      labo.init();
      engines.init();
    });
    void microphone.loadDevices();
    const stopMicWatch = microphone.startWatching();

    // Raccourci global : écouté ici (et non dans la page d'accueil) pour qu'il
    // fonctionne depuis n'importe quelle page. La page d'accueil consomme la
    // demande, y compris si elle se monte après la navigation.
    let disposed = false;
    let unlistenToggle: (() => void) | null = null;
    listen("toggle-recording", () => {
      if (page.url.pathname !== "/") void goto("/");
      requestRecordingToggle();
    })
      .then((unlisten) => {
        if (disposed) unlisten();
        else unlistenToggle = unlisten;
      })
      .catch((e) => console.error("Écoute toggle-recording impossible:", e));

    // Production : neutralise les raccourcis de rechargement de la WebView.
    // (Windows a en plus un blocage natif WebView2 ; ceci couvre Linux/macOS.)
    // Ne touche ni au copier/coller ni à la saisie.
    const blockReload = (e: KeyboardEvent) => {
      const key = e.key.toLowerCase();
      const mod = e.ctrlKey || e.metaKey;
      if (key === "f5" || (mod && key === "r")) {
        e.preventDefault();
        e.stopPropagation();
      }
    };
    if (import.meta.env.PROD) {
      window.addEventListener("keydown", blockReload, { capture: true });
    }

    return () => {
      disposed = true;
      unlistenToggle?.();
      stopMicWatch();
      stopGeometry?.();
      // Dernier instantané avant destruction (le débounce de 300 ms pourrait
      // ne pas avoir eu lieu) : les réglages de la session restent sauvegardés.
      flushStorageSnapshot();
      window.removeEventListener("keydown", blockReload, { capture: true });
    };
  });
</script>

<Toaster />
<WhatsNewDialog />
<LaboTransition />
<p class="sr-only" aria-live="polite">{labo.engaged ? "Mode Labo activé" : "Mode normal"}</p>

<div class="flex h-screen overflow-hidden">
  <Sidebar />
  <main class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden">
    <header class="flex flex-wrap items-center justify-between gap-2 px-4 py-3 border-b border-border bg-background/95 backdrop-blur-sm sticky top-0 z-10">
      <div class="flex items-center gap-3">
        <h1 class="text-lg font-semibold tracking-tight">Njū'</h1>
        <LaboBadge />
      </div>
      <div class="flex items-center gap-3">
        <div class="flex items-center gap-1">
          <div class="relative">
            {#if $micLoading}
              <div class="flex h-8 w-[220px] items-center gap-2 text-sm text-muted-foreground">
                <Loader2 class="h-4 w-4 animate-spin" />
                <span>Chargement...</span>
              </div>
            {:else}
              <Select
                type="single"
                value={$microphone ?? ""}
                onValueChange={(val) => {
                  if (typeof val === "string" && val) microphone.selectDevice(val);
                }}
                onOpenChange={(open) => {
                  if (open) void microphone.loadDevices(true);
                }}
                disabled={$micDevices.length === 0}
              >
                <SelectTrigger class="h-8 w-[220px] text-sm" aria-label="Sélectionner le microphone">
                  <span class="flex min-w-0 flex-1 items-center gap-2">
                    <Mic class="h-4 w-4 shrink-0 text-muted-foreground" />
                    <span
                      class="truncate"
                      title={$micSelectedDevice?.label ?? "Aucun microphone détecté"}
                    >
                      {$micSelectedDevice?.label ?? "Aucun microphone détecté"}
                    </span>
                  </span>
                </SelectTrigger>
                <SelectContent side="bottom" sideOffset={4}>
                  {#if $micDevices.length === 0}
                    <SelectItem value="__none" disabled>
                      <div class="flex items-center gap-2 text-muted-foreground py-2">
                        <span>Aucun microphone détecté</span>
                      </div>
                    </SelectItem>
                  {:else}
                    {#each $micDevices as device}
                      <SelectItem value={device.deviceId}>
                        <div class="flex min-w-0 items-center gap-2">
                          <Mic class="h-4 w-4 shrink-0 text-muted-foreground" />
                          <span
                            class="max-w-[180px] truncate"
                            title={device.label || `Microphone ${device.deviceId.slice(0, 8)}...`}
                          >
                            {device.label || `Microphone ${device.deviceId.slice(0, 8)}...`}
                          </span>
                        </div>
                      </SelectItem>
                    {/each}
                  {/if}
                </SelectContent>
              </Select>
            {/if}
          </div>
          <Button
            variant="ghost"
            size="icon"
            class="h-8 w-8 shrink-0"
            title="Rechercher les microphones"
            aria-label="Rechercher les microphones"
            onclick={() => void microphone.loadDevices()}
            disabled={$micLoading}
          >
            {#if $micLoading}
              <Loader2 class="h-4 w-4 animate-spin" />
            {:else}
              <RefreshCw class="h-4 w-4" />
            {/if}
          </Button>
        </div>
      </div>
    </header>
    <div class="min-h-0 flex-1 overflow-y-auto">
      {@render children()}
    </div>
  </main>
</div>
