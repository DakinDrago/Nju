<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { batch, resolveEngine, type JobSummary } from "$lib/batch.svelte";
  import { settings } from "$lib/settings.svelte";
  import NewJobDialog from "$lib/components/labo/NewJobDialog.svelte";
  import LaboBackdrop from "$lib/components/labo/LaboBackdrop.svelte";
  import { Button } from "$lib/components/ui/button";
  import { Badge, type BadgeVariant } from "$lib/components/ui/badge";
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
    ArrowRight,
    FlaskConical,
    FolderOpen,
    Loader2,
    Plus,
    Trash2,
  } from "@lucide/svelte";
  import { toast } from "svelte-sonner";
  import PageHeader from "$lib/components/app/PageHeader.svelte";
  import EmptyState from "$lib/components/app/EmptyState.svelte";
  import Callout from "$lib/components/app/Callout.svelte";
  import { cn } from "$lib/utils";

  let newOpen = $state(false);
  let loading = $state(true);
  let loadError = $state<string | null>(null);
  let deletingId = $state<string | null>(null);

  // Garde : la page n'existe que si le mode développeur est actif.
  $effect(() => {
    if (settings.ready && !settings.data.devMode) {
      void goto("/", { replaceState: true });
    }
  });

  async function loadJobs() {
    loading = true;
    loadError = null;
    try {
      await batch.refreshJobs();
    } catch (e) {
      loadError = String(e);
    } finally {
      loading = false;
    }
  }

  onMount(() => {
    if (!settings.data.devMode) return;
    void loadJobs();
  });

  async function open(job: JobSummary) {
    if (batch.running && batch.job?.id !== job.id) return;
    try {
      if (!batch.running) await batch.openJob(job.id);
      await goto(`/labo/${job.id}`);
    } catch (e) {
      toast.error("Ouverture du lot impossible : " + String(e));
    }
  }

  async function remove(job: JobSummary) {
    if (batch.running) return;
    deletingId = job.id;
    try {
      await batch.deleteJob(job.id);
      toast.success("Lot supprimé (les fichiers source sont intacts)");
    } catch (e) {
      toast.error("Suppression impossible : " + String(e));
    } finally {
      if (deletingId === job.id) deletingId = null;
    }
  }

  function formatCreated(iso: string): string {
    const d = new Date(iso);
    if (Number.isNaN(d.getTime())) return "date inconnue";
    return d.toLocaleDateString("fr-FR", { day: "2-digit", month: "short", year: "numeric" });
  }

  function engineLabel(job: JobSummary): string {
    const engine = resolveEngine(job.engineId);
    if (!engine) return "Moteur introuvable";
    return engine.kind === "local" ? `Local : ${engine.name}` : `Serveur : ${engine.name}`;
  }

  type Phase = { label: string; variant: BadgeVariant; pulse?: boolean };

  function phaseOf(job: JobSummary): Phase {
    if (batch.running && batch.job?.id === job.id) {
      return { label: "En cours", variant: "active", pulse: true };
    }
    if (job.total === 0) return { label: "Vide", variant: "outline" };
    if (job.pending === job.total) return { label: "À démarrer", variant: "outline" };
    if (job.pending > 0) return { label: "À reprendre", variant: "warn" };
    if (job.original > 0) return { label: "À corriger", variant: "warn" };
    if (job.failed > 0 && job.corrected > 0) return { label: "Partiel", variant: "danger" };
    if (job.failed > 0) return { label: "Échec", variant: "danger" };
    return { label: "Terminé", variant: "ok" };
  }

  function processed(job: JobSummary): number {
    return job.total - job.pending;
  }

  function percent(job: JobSummary): number {
    return job.total > 0 ? Math.round((processed(job) / job.total) * 100) : 0;
  }

  function barWidth(count: number, total: number): string {
    return total > 0 ? `${(count / total) * 100}%` : "0%";
  }

  const totals = $derived.by(() => {
    const sum = { files: 0, corrected: 0, pending: 0 };
    for (const job of batch.jobs) {
      sum.files += job.total;
      sum.corrected += job.corrected;
      sum.pending += job.pending;
    }
    return sum;
  });

  const stats = $derived([
    { label: "Lots", value: batch.jobs.length, tone: "" },
    { label: "Fichiers", value: totals.files, tone: "" },
    { label: "Corrigés", value: totals.corrected, tone: totals.corrected > 0 ? "text-ok" : "" },
    { label: "En attente", value: totals.pending, tone: "" },
  ]);

  const runningPercent = $derived(
    batch.job && batch.job.total > 0 ? percent(batch.job) : 0,
  );
</script>

<LaboBackdrop />

{#if settings.ready && settings.data.devMode}
  <div class="@container relative z-10">
    <div class="nju-page max-w-[1180px]">
      <PageHeader
        title="Labo"
        description="Transcris un dossier d'audios en série, corrige les transcriptions puis exporte le dataset. Chaque lot reste séparé de l'historique."
      >
        <Button onclick={() => (newOpen = true)}>
          <Plus class="size-3.5" aria-hidden="true" /> Nouveau lot
        </Button>
      </PageHeader>

      <div class="space-y-4">
        {#if loadError}
          <Callout tone="danger">
            <div class="flex flex-wrap items-center justify-between gap-2">
              <span>Impossible de charger les lots : {loadError}</span>
              <Button size="xs" variant="outline" onclick={() => void loadJobs()}>
                Réessayer
              </Button>
            </div>
          </Callout>
        {/if}

        {#if batch.running && batch.job}
          <div class="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-xl border border-primary/25 bg-primary/[0.06] px-3.5 py-2.5">
            <span class="relative flex size-2 shrink-0" aria-hidden="true">
              <span class="absolute inline-flex size-2 rounded-full bg-primary/35"></span>
              <span class="relative inline-flex size-2 rounded-full bg-primary nju-rec-dot"></span>
            </span>
            <p class="min-w-0 text-xs text-foreground">
              <span class="font-medium">{batch.job.name}</span>
              <span class="text-muted-foreground">
                — {processed(batch.job)} / {batch.job.total} fichiers traités ({runningPercent} %)
              </span>
            </p>
            <a
              href={`/labo/${batch.job.id}`}
              class="ml-auto inline-flex items-center gap-1 rounded-md px-1.5 py-0.5 text-xs font-medium text-primary outline-none transition-colors hover:text-primary/80 focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
            >
              Revoir le lot
              <ArrowRight class="size-3.5" aria-hidden="true" />
            </a>
          </div>
        {/if}

        {#if batch.jobs.length > 0}
          <!-- Bandeau agrégé : une seule surface divisée, pas une grille de cartes. -->
          <div class="grid grid-cols-2 gap-px overflow-hidden rounded-xl border border-border bg-border sm:grid-cols-4">
            {#each stats as stat (stat.label)}
              <div class="bg-card px-3.5 py-3">
                <p class="text-[11px] text-muted-foreground">{stat.label}</p>
                <p
                  class="mt-0.5 font-mono text-[20px] leading-tight font-medium tabular-nums text-foreground {stat.tone}"
                >
                  {stat.value}
                </p>
              </div>
            {/each}
          </div>
        {/if}

        {#if loading && batch.jobs.length === 0}
          <div class="flex items-center justify-center gap-2 rounded-xl border border-border bg-card py-16 text-xs text-muted-foreground">
            <Loader2 class="size-4 animate-spin" aria-hidden="true" />
            Chargement des lots…
          </div>
        {:else if batch.jobs.length === 0}
          {#if !loadError}
            <div class="rounded-xl border border-dashed border-border-strong/45 bg-card/70">
              <EmptyState
                icon={FlaskConical}
                title="Aucun lot pour le moment"
                description="Crée un lot à partir d'un dossier d'audios : le Labo les transcrit en série, puis tu corriges et exportes le dataset. Rien n'est copié, les audios restent où ils sont."
                class="py-14"
              >
                {#snippet action()}
                  <Button onclick={() => (newOpen = true)}>
                    <Plus class="size-3.5" aria-hidden="true" /> Nouveau lot
                  </Button>
                {/snippet}
              </EmptyState>
            </div>
          {/if}
        {:else}
          <section class="overflow-hidden rounded-xl border border-border bg-card" aria-label="Lots">
            <div class="flex flex-wrap items-end justify-between gap-x-4 gap-y-1 border-b border-border px-4 py-3">
              <div class="min-w-0">
                <h2 class="text-[13px] leading-tight font-semibold tracking-[-0.005em] text-foreground">
                  Tous les lots
                </h2>
                <p class="mt-0.5 text-xs text-muted-foreground">
                  Ouvre un lot pour transcrire, corriger et exporter son dataset.
                </p>
              </div>
              {#if batch.running}
                <p class="text-[11px] text-muted-foreground">
                  Un lot est en cours : les autres lots sont verrouillés jusqu'à son arrêt.
                </p>
              {/if}
            </div>

            {#each batch.jobs as job (job.id)}
              {@const phase = phaseOf(job)}
              {@const isRunning = batch.running && batch.job?.id === job.id}
              {@const blocked = batch.running && !isRunning}
              <div
                class={cn(
                  "group relative border-b border-border last:border-b-0",
                  isRunning && "bg-primary/[0.035]",
                  !blocked && "transition-colors hover:bg-surface-2/50",
                )}
              >
                {#if isRunning}
                  <span class="absolute inset-y-0 left-0 w-[2px] bg-primary" aria-hidden="true"></span>
                {/if}

                <div class="grid gap-x-6 gap-y-3 px-4 py-4 @4xl:grid-cols-[minmax(0,1fr)_minmax(240px,300px)_auto] @4xl:items-center">
                  <!-- Zone principale : bouton (et non lien) pour rester désactivable
                       tant qu'un autre lot tourne. -->
                  <button
                    type="button"
                    class={cn(
                      "flex min-w-0 items-start gap-3 rounded-lg text-left outline-none",
                      "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-4 focus-visible:ring-offset-card",
                      blocked ? "cursor-not-allowed" : "cursor-pointer",
                    )}
                    disabled={blocked}
                    title={blocked ? "Un lot est déjà en cours : arrête-le pour ouvrir celui-ci." : undefined}
                    onclick={() => void open(job)}
                  >
                    <span
                      class="mt-0.5 grid size-9 shrink-0 place-items-center rounded-lg border border-border bg-surface-2 text-muted-foreground transition-colors group-hover:border-border-strong/50 group-hover:text-foreground"
                      aria-hidden="true"
                    >
                      <FolderOpen class="size-4" />
                    </span>
                    <span class="min-w-0 flex-1">
                      <span class="flex flex-wrap items-center gap-x-2 gap-y-1">
                        <span
                          class="truncate text-[14px] leading-tight font-semibold tracking-[-0.01em] text-foreground"
                          title={job.name}
                        >
                          {job.name}
                        </span>
                        <Badge variant={phase.variant} class="gap-1.5">
                          {#if phase.pulse}
                            <span class="size-1.5 shrink-0 rounded-full bg-primary nju-rec-dot" aria-hidden="true"></span>
                          {/if}
                          {phase.label}
                        </Badge>
                      </span>
                      <span
                        class="mt-1 flex items-center gap-1.5 font-mono text-[11px] text-muted-foreground"
                        title={job.sourceDir}
                      >
                        <span class="truncate">{job.sourceDir}</span>
                      </span>
                      <span class="mt-1 flex flex-wrap items-center gap-x-1.5 gap-y-0.5 text-[11px] text-muted-foreground">
                        <span>Créé le {formatCreated(job.createdAt)}</span>
                        <span aria-hidden="true">·</span>
                        <span>{engineLabel(job)}</span>
                        <span aria-hidden="true">·</span>
                        <span class="font-mono">{job.language}</span>
                        <span aria-hidden="true">·</span>
                        <span class="font-mono">{job.speaker}</span>
                        {#if job.recursive}
                          <span aria-hidden="true">·</span>
                          <span>récursif</span>
                        {/if}
                      </span>
                    </span>
                  </button>

                  <!-- Avancement : transcription (bleu), correction (vert), échecs (rouge). -->
                  <div class="min-w-0">
                    <div class="flex items-baseline justify-between gap-3">
                      <span class="text-[11px] font-medium text-muted-foreground">Avancement</span>
                      {#if job.total > 0}
                        <span class="font-mono text-[11px] tabular-nums text-muted-foreground">
                          <span class="text-foreground">{processed(job)}</span>/{job.total} traités
                          · {percent(job)} %
                        </span>
                      {:else}
                        <span class="text-[11px] text-muted-foreground">Aucun fichier</span>
                      {/if}
                    </div>
                    <div class="mt-1.5 flex h-1.5 overflow-hidden rounded-full bg-surface-2" aria-hidden="true">
                      <div class="h-full bg-ok" style="width: {barWidth(job.corrected, job.total)}"></div>
                      <div class="h-full bg-primary/45" style="width: {barWidth(job.original, job.total)}"></div>
                      <div class="h-full bg-danger" style="width: {barWidth(job.failed, job.total)}"></div>
                    </div>
                    <div class="mt-1.5 flex flex-wrap gap-x-3 gap-y-0.5 text-[11px] text-muted-foreground">
                      {#if job.corrected > 0}
                        <span>
                          <span class="font-mono tabular-nums text-ok">{job.corrected}</span>
                          corrigé{job.corrected > 1 ? "s" : ""}
                        </span>
                      {/if}
                      {#if job.original > 0}
                        <span>
                          <span class="font-mono tabular-nums text-foreground">{job.original}</span>
                          transcrit{job.original > 1 ? "s" : ""}
                        </span>
                      {/if}
                      {#if job.failed > 0}
                        <span class="text-danger">
                          <span class="font-mono tabular-nums">{job.failed}</span>
                          échec{job.failed > 1 ? "s" : ""}
                        </span>
                      {/if}
                      {#if job.pending > 0}
                        <span>
                          <span class="font-mono tabular-nums">{job.pending}</span> en attente
                        </span>
                      {/if}
                    </div>
                  </div>

                  <div class="flex items-center justify-end gap-1">
                    <Button
                      variant="outline"
                      size="sm"
                      disabled={blocked}
                      onclick={() => void open(job)}
                    >
                      Ouvrir
                      <ArrowRight class="size-3.5" aria-hidden="true" />
                    </Button>
                    <AlertDialog>
                      <AlertDialogTrigger>
                        <Button
                          variant="ghost"
                          size="icon"
                          class="size-7 text-muted-foreground hover:text-danger"
                          disabled={batch.running || deletingId === job.id}
                          aria-label={`Supprimer le lot ${job.name}`}
                          title={
                            batch.running
                              ? "Arrête le lot en cours avant de le supprimer."
                              : "Supprimer le lot"
                          }
                        >
                          {#if deletingId === job.id}
                            <Loader2 class="size-3.5 animate-spin" aria-hidden="true" />
                          {:else}
                            <Trash2 class="size-3.5" aria-hidden="true" />
                          {/if}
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
                          <AlertDialogAction
                            variant="destructive"
                            size="sm"
                            onclick={() => void remove(job)}
                          >
                            Supprimer
                          </AlertDialogAction>
                        </AlertDialogFooter>
                      </AlertDialogContent>
                    </AlertDialog>
                  </div>
                </div>
              </div>
            {/each}
          </section>
        {/if}
      </div>
    </div>
  </div>

  <NewJobDialog bind:open={newOpen} />
{/if}
