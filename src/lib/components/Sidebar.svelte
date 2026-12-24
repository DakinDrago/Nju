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
  import { cn } from "$lib/utils";
  import { settings } from "$lib/settings.svelte";
  import { theme, type Theme } from "$lib/theme.svelte";
  import { PALETTES } from "$lib/themes";
  import { batch, type JobSummary } from "$lib/batch.svelte";
  import NewJobDialog from "$lib/components/labo/NewJobDialog.svelte";
  import { toast } from "svelte-sonner";

  const items = $derived([
    { href: "/", label: "Nouveau", icon: Mic },
    { href: "/historique", label: "Historique", icon: History },
    { href: "/modeles", label: "Modèles", icon: Cpu },
    // Le Labo n'apparaît qu'avec le mode développeur (Paramètres → Avancé).
    ...(settings.data.devMode ? [{ href: "/labo", label: "Labo", icon: FlaskConical }] : []),
    { href: "/parametres", label: "Paramètres", icon: SlidersHorizontal },
  ]);

  // Sélecteur de thème visible en permanence : le mode d'affichage et la
  // couleur d'accent, sans passer par les Paramètres.
  const MODES: { value: Theme; label: string; icon: typeof Sun }[] = [
    { value: "light", label: "Clair", icon: Sun },
    { value: "dark", label: "Sombre", icon: Moon },
    { value: "system", label: "Système", icon: Monitor },
  ];

  const isActive = (href: string) =>
    href === "/" ? page.url.pathname === "/" : page.url.pathname.startsWith(href);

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

  async function openLot(id: string) {
    if (batch.running) return;
    try {
      await batch.openJob(id);
      if (page.url.pathname !== "/labo") await goto("/labo");
    } catch (e) {
      toast.error("Ouverture du lot impossible : " + String(e));
    }
  }

  async function remove(id: string) {
    try {
      await batch.deleteJob(id);
      toast.success("Lot supprimé (les fichiers source sont intacts)");
    } catch (e) {
      toast.error("Suppression impossible : " + String(e));
    }
  }
</script>

<aside
  data-app-sidebar
  class="flex min-h-0 w-56 shrink-0 flex-col border-r border-border bg-card px-3 py-5"
>
  <div class="px-3 pb-6 text-lg font-semibold tracking-tight">Njū'</div>

  <nav class="flex flex-col gap-1">
    {#each items as item}
      <a
        href={item.href}
        class={cn(
          "flex items-center gap-3 rounded-lg px-3 py-2 text-sm font-medium transition-colors",
          isActive(item.href)
            ? "bg-primary/10 text-primary"
            : "text-muted-foreground hover:bg-muted hover:text-foreground"
        )}
      >
        <item.icon class="size-4" />
        {item.label}
      </a>
    {/each}
  </nav>

  {#if settings.data.devMode}
    <div class="mt-4 flex min-h-0 flex-1 flex-col">
      <div class="flex items-center justify-between px-1 pb-1">
        <h2 class="text-[11px] font-semibold uppercase tracking-[0.12em] text-muted-foreground">
          Lots
        </h2>
        <Button
          size="icon"
          variant="ghost"
          class="h-6 w-6"
          disabled={batch.running}
          onclick={() => (openNew = true)}
          aria-label="Nouveau lot"
          title="Nouveau lot"
        >
          <Plus class="h-3.5 w-3.5" />
        </Button>
      </div>

      <div class="min-h-0 flex-1 space-y-0.5 overflow-y-auto pr-1">
        {#each batch.jobs as job (job.id)}
          <div
            class={cn(
              "group relative flex items-start gap-1 rounded-lg px-2 py-1.5 transition-colors",
              batch.job?.id === job.id ? "bg-primary/10" : "hover:bg-muted"
            )}
          >
            <button
              type="button"
              class="min-w-0 flex-1 text-left disabled:cursor-not-allowed disabled:opacity-60"
              disabled={batch.running}
              aria-current={batch.job?.id === job.id ? "true" : undefined}
              onclick={() => void openLot(job.id)}
            >
              <span
                class="block truncate text-[13px] font-medium {batch.job?.id === job.id
                  ? 'text-primary'
                  : ''}"
                title={job.name}>{job.name}</span
              >
              <span class="block truncate text-[10px] text-muted-foreground">
                {subtitle(job)}
              </span>
            </button>
            <AlertDialog>
              <AlertDialogTrigger>
                <Button
                  variant="ghost"
                  size="icon"
                  class="h-5 w-5 shrink-0 opacity-0 transition-opacity group-hover:opacity-100 focus-visible:opacity-100"
                  disabled={batch.running}
                  aria-label={`Supprimer le lot ${job.name}`}
                >
                  <Trash2 class="h-3 w-3" />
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
                  <AlertDialogAction onclick={() => void remove(job.id)}>Supprimer</AlertDialogAction>
                </AlertDialogFooter>
              </AlertDialogContent>
            </AlertDialog>
          </div>
        {:else}
          <p class="px-1 py-1 text-[11px] text-muted-foreground">Aucun lot.</p>
        {/each}
      </div>
    </div>
  {/if}

  <div class="mt-auto shrink-0 space-y-2 border-t border-border pt-3">
    <div class="flex items-center justify-between px-1">
      <h2 class="text-[11px] font-semibold uppercase tracking-[0.12em] text-muted-foreground">
        Thème
      </h2>
      <div class="flex items-center gap-0.5" role="group" aria-label="Mode d'affichage">
        {#each MODES as mode}
          <button
            type="button"
            class={cn(
              "rounded-md p-1.5 transition-colors",
              theme.mode === mode.value
                ? "bg-primary/15 text-primary"
                : "text-muted-foreground hover:bg-muted hover:text-foreground"
            )}
            title={mode.label}
            aria-label={mode.label}
            aria-pressed={theme.mode === mode.value}
            onclick={() => theme.set(mode.value)}
          >
            <mode.icon class="size-3.5" />
          </button>
        {/each}
      </div>
    </div>

    <div class="flex flex-wrap items-center gap-1.5 px-1" role="group" aria-label="Couleur du thème">
      {#each PALETTES as palette}
        <button
          type="button"
          class={cn(
            "size-5 rounded-full transition-transform hover:scale-110",
            theme.palette === palette.id ? "ring-2 ring-foreground" : "ring-1 ring-border"
          )}
          style="background: {palette.swatch}"
          title={palette.label}
          aria-label={`Couleur ${palette.label}`}
          aria-pressed={theme.palette === palette.id}
          onclick={() => theme.setPalette(palette.id)}
        ></button>
      {/each}
    </div>
  </div>

  <NewJobDialog bind:open={openNew} />
</aside>
