<script lang="ts">
  import { page } from "$app/state";
  import { goto } from "$app/navigation";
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
  import { Button } from "$lib/components/ui/button";
  import {
    Mic,
    History,
    Cpu,
    SlidersHorizontal,
    FlaskConical,
    Plus,
    Trash2,
    Sun,
    Moon,
    Monitor,
  } from "@lucide/svelte";
  import { fly } from "svelte/transition";
  import { cn } from "$lib/utils";
  import { motionMs } from "$lib/motion";
  import { settings } from "$lib/settings.svelte";
  import { theme, type Theme } from "$lib/theme.svelte";
  import { PALETTES } from "$lib/themes";
  import { batch, type JobSummary } from "$lib/batch.svelte";
  import { engines } from "$lib/engines.svelte";
  import { engineLabel, engineTone, TONE_DOT } from "$lib/status";
  import BrandMark from "$lib/components/app/BrandMark.svelte";
  import NewJobDialog from "$lib/components/labo/NewJobDialog.svelte";
  import { toast } from "svelte-sonner";

  // Navigation groupée par usage : dicter, relire, régler. Le Labo est rendu
  // en permanence mais replié tant que le mode développeur est inactif :
  // sa ligne s'ouvre alors sans faire sauter les autres liens.
  const groups = [
    { label: "Capture", items: [{ href: "/", label: "Nouveau", icon: Mic }] },
    { label: "Corpus", items: [{ href: "/historique", label: "Historique", icon: History }] },
    {
      label: "Système",
      items: [
        { href: "/modeles", label: "Modèles", icon: Cpu },
        { href: "/labo", label: "Labo", icon: FlaskConical, devOnly: true },
        { href: "/parametres", label: "Paramètres", icon: SlidersHorizontal },
      ],
    },
  ];

  // Sélecteur de thème visible en permanence : le mode d'affichage et la
  // couleur d'accent, sans passer par les Paramètres.
  const MODES: { value: Theme; label: string; icon: typeof Sun }[] = [
    { value: "light", label: "Clair", icon: Sun },
    { value: "dark", label: "Sombre", icon: Moon },
    { value: "system", label: "Système", icon: Monitor },
  ];

  const isActive = (href: string) =>
    href === "/" ? page.url.pathname === "/" : page.url.pathname.startsWith(href);

  const activeEngineState = $derived(
    engines.active ? (engines.status[engines.active.id]?.state ?? "unknown") : "unknown",
  );
  const activeEngineKind = $derived(engines.active?.kind === "server" ? "server" : "local");

  let openNew = $state(false);

  // Les lots vivent ici : un seul endroit pour les choisir, comme une liste
  // de conversations sous les utilités.
  let loaded = false;
  $effect(() => {
    if (!settings.ready) return;
    if (!settings.data.devMode) {
      loaded = false;
      return;
    }
    if (loaded) return;
    loaded = true;
    void batch.refreshJobs().catch(() => {});
  });

  // Ligne d'état compacte, façon liste de conversations.
  function subtitle(job: JobSummary): string {
    if (batch.running && batch.job?.id === job.id) return "en cours…";
    if (job.pending > 0) return `${job.pending} en attente`;
    if (job.failed > 0) return `${job.failed} échec${job.failed > 1 ? "s" : ""}`;
    return `${job.corrected}/${job.total} corrigés`;
  }

  async function openLot(job: JobSummary) {
    // Pendant une transcription, seul le lot en cours reste consultable.
    if (batch.running && batch.job?.id !== job.id) return;
    const target = `/labo/${job.id}`;
    try {
      if (!batch.running) await batch.openJob(job.id);
      if (page.url.pathname !== target) await goto(target);
    } catch (e) {
      toast.error("Ouverture du lot impossible : " + String(e));
    }
  }

  async function remove(id: string) {
    const wasCurrent = batch.job?.id === id;
    const wasViewing = page.url.pathname === `/labo/${id}`;
    try {
      await batch.deleteJob(id);
      toast.success("Lot supprimé (les fichiers source sont intacts)");
      if (wasCurrent && wasViewing) await goto("/labo");
    } catch (e) {
      toast.error("Suppression impossible : " + String(e));
    }
  }
</script>

<aside
  data-app-sidebar
  class="flex min-h-0 w-56 shrink-0 flex-col border-r border-border bg-surface px-3 py-4"
>
  <a href="/" class="flex items-center gap-2.5 rounded-lg px-2 pb-1 pt-0.5" aria-label="Njū' — accueil">
    <BrandMark size="md" />
  </a>
  <p class="px-2 pb-4 font-mono text-[11px] tracking-tight text-muted-foreground">
    ASR · fe'efe'e <span class="text-muted-foreground/60">(fmp)</span>
  </p>

  <nav class="flex flex-col gap-4" aria-label="Navigation principale">
    {#each groups as group (group.label)}
      <div>
        <p class="px-2 pb-1.5 text-[11px] font-semibold tracking-[0.02em] text-muted-foreground/85">
          {group.label}
        </p>
        <div class="flex flex-col gap-0.5">
          {#each group.items as item (item.href)}
            {@const active = isActive(item.href)}
            {@const open = !("devOnly" in item && item.devOnly) || settings.data.devMode}
            <!-- L'entrée/sortie du Labo (mode développeur) déplie sa hauteur
                 sans superposer les liens voisins. -->
            <div class="nju-collapse" data-open={open} inert={!open}>
              <a
                href={item.href}
                class={cn(
                  "relative flex items-center gap-2.5 rounded-lg px-2.5 py-1.5 text-[13px] font-medium transition-colors duration-150 outline-none",
                  "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-surface",
                  active
                    ? "bg-primary/[0.09] text-primary"
                    : "text-muted-foreground hover:bg-surface-2 hover:text-foreground",
                )}
                aria-current={active ? "page" : undefined}
                tabindex={open ? undefined : -1}
              >
                {#if active}
                  <span class="absolute top-1.5 bottom-1.5 left-0 w-[2px] rounded-full bg-primary" aria-hidden="true"></span>
                {/if}
                <item.icon class="size-4 shrink-0" aria-hidden="true" />
                {item.label}
              </a>
            </div>
          {/each}
        </div>
      </div>
    {/each}
  </nav>

  {#if settings.data.devMode}
    <div
      class="mt-4 flex min-h-0 flex-1 flex-col border-t border-border pt-3"
      in:fly={{ y: 6, duration: motionMs(180) }}
      out:fly={{ y: 4, duration: motionMs(100) }}
    >
      <div class="flex items-center justify-between pb-1 pl-2">
        <a
          href="/labo"
          class="rounded-md text-[11px] font-semibold tracking-[0.02em] text-muted-foreground/85 outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-surface"
          title="Accueil des lots"
        >
          Lots
        </a>
        <Button
          size="icon"
          variant="ghost"
          class="size-6"
          disabled={batch.running}
          onclick={() => (openNew = true)}
          aria-label="Nouveau lot"
          title="Nouveau lot"
        >
          <Plus class="size-3.5" />
        </Button>
      </div>

      <div class="min-h-0 flex-1 space-y-0.5 overflow-y-auto pr-1">
        {#each batch.jobs as job (job.id)}
          {@const current = page.url.pathname === `/labo/${job.id}` && batch.job?.id === job.id}
          {@const blocked = batch.running && batch.job?.id !== job.id}
          <div
            class={cn(
              "group relative flex items-start gap-1 rounded-lg px-2 py-1.5 transition-colors",
              current ? "bg-primary/[0.09]" : "hover:bg-surface-2",
            )}
          >
            <button
              type="button"
              class="min-w-0 flex-1 text-left disabled:cursor-not-allowed disabled:opacity-60"
              disabled={blocked}
              aria-current={current ? "page" : undefined}
              onclick={() => void openLot(job)}
            >
              <span
                class="block truncate text-[13px] font-medium {current
                  ? 'text-primary'
                  : 'text-foreground'}"
                title={job.name}>{job.name}</span
              >
              <span class="block truncate font-mono text-[10px] text-muted-foreground">
                {subtitle(job)}
              </span>
            </button>
            <AlertDialog>
              <AlertDialogTrigger>
                <Button
                  variant="ghost"
                  size="icon"
                  class="size-5 shrink-0 opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100"
                  disabled={batch.running}
                  aria-label={`Supprimer le lot ${job.name}`}
                >
                  <Trash2 class="size-3" />
                </Button>
              </AlertDialogTrigger>
              <AlertDialogContent>
                <AlertDialogHeader>
                  <AlertDialogTitle>Supprimer le lot « {job.name} » ?</AlertDialogTitle>
                  <AlertDialogDescription>
                    Le lot et ses {job.total} entrée(s) sont retirés de la base du Labo. Les
                    fichiers audio d'origine ne sont jamais touchés.
                  </AlertDialogDescription>
                </AlertDialogHeader>
                <AlertDialogFooter>
                  <AlertDialogCancel>Annuler</AlertDialogCancel>
                  <AlertDialogAction variant="destructive" size="sm" onclick={() => void remove(job.id)}>
                    Supprimer
                  </AlertDialogAction>
                </AlertDialogFooter>
              </AlertDialogContent>
            </AlertDialog>
          </div>
        {:else}
          <p class="px-2 py-1 text-[11px] text-muted-foreground">Aucun lot.</p>
        {/each}
      </div>
    </div>
  {/if}

  <div class="mt-auto shrink-0 space-y-2.5 border-t border-border pt-3">
    <!-- État du moteur actif : raccourci vers Modèles. -->
    <a
      href="/modeles"
      class="flex items-center gap-2 rounded-lg px-2 py-1.5 text-xs transition-colors outline-none hover:bg-surface-2 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-surface"
      title="Gérer les modèles"
    >
      <span
        class={cn("size-1.5 shrink-0 rounded-full", TONE_DOT[engineTone(activeEngineState)])}
        aria-hidden="true"
      ></span>
      <span class="min-w-0 flex-1 truncate text-muted-foreground">
        {engines.active?.name ?? "Aucun moteur"}
      </span>
      <span class="shrink-0 text-[11px] font-medium text-muted-foreground">
        {engineLabel(activeEngineState, activeEngineKind)}
      </span>
    </a>

    <div class="px-1" role="group" aria-label="Mode d'affichage">
      <div class="grid grid-cols-3 gap-0.5 rounded-lg border border-border bg-surface-2 p-0.5">
        {#each MODES as mode}
          {@const active = theme.mode === mode.value}
          <button
            type="button"
            class={cn(
              "flex h-6 items-center justify-center gap-1.5 rounded-md text-[11px] font-medium transition-colors duration-150 outline-none",
              "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-surface-2",
              active
                ? "bg-surface text-foreground shadow-[0_1px_2px_rgb(0_0_0/0.08)]"
                : "text-muted-foreground hover:text-foreground",
            )}
            title={mode.label}
            aria-label={mode.label}
            aria-pressed={active}
            onclick={() => theme.set(mode.value)}
          >
            <mode.icon class="size-3.5" aria-hidden="true" />
            <span class="sr-only">{mode.label}</span>
          </button>
        {/each}
      </div>
    </div>

    <div class="flex items-center gap-1.5 px-1" role="group" aria-label="Couleur du thème">
      {#each PALETTES as palette}
        {@const active = theme.palette === palette.id}
        <button
          type="button"
          class={cn(
            "size-5 rounded-full transition-transform duration-150 outline-none hover:scale-110",
            "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-surface",
            active ? "ring-2 ring-foreground ring-offset-2 ring-offset-surface" : "ring-1 ring-border",
          )}
          style="background: {palette.swatch}"
          title={palette.label}
          aria-label={`Couleur ${palette.label}`}
          aria-pressed={active}
          onclick={() => theme.setPalette(palette.id)}
        ></button>
      {/each}
    </div>
  </div>

  <NewJobDialog bind:open={openNew} />
</aside>
