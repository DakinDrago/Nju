<script lang="ts">
  import { goto } from "$app/navigation";
  import { page } from "$app/state";
  import { batch } from "$lib/batch.svelte";
  import { settings } from "$lib/settings.svelte";
  import JobHeader from "$lib/components/labo/JobHeader.svelte";
  import QueueControls from "$lib/components/labo/QueueControls.svelte";
  import ItemsTable from "$lib/components/labo/ItemsTable.svelte";
  import ItemEditor from "$lib/components/labo/ItemEditor.svelte";
  import BulkBar from "$lib/components/labo/BulkBar.svelte";
  import ExportDialog from "$lib/components/labo/ExportDialog.svelte";
  import LaboBackdrop from "$lib/components/labo/LaboBackdrop.svelte";
  import { Button } from "$lib/components/ui/button";
  import { ArrowLeft, FileText, Loader2 } from "@lucide/svelte";
  import { toast } from "svelte-sonner";
  import EmptyState from "$lib/components/app/EmptyState.svelte";
  import Panel from "$lib/components/app/Panel.svelte";

  let exportOpen = $state(false);
  const jobId = $derived(page.params.id ?? "");

  // Dernier identifiant pris en charge par cette page : évite de relancer
  // l'ouverture à chaque réévaluation du store.
  let loadedId: string | null = null;
  let loadingId = $state<string | null>(null);

  // Garde : la page n'existe que si le mode développeur est actif, et chaque
  // lot a sa propre adresse (`/labo/<id>`) pour que l'accueil reste la page
  // par défaut du Labo.
  $effect(() => {
    if (!settings.ready) return;
    if (!settings.data.devMode) {
      void goto("/", { replaceState: true });
      return;
    }

    const id = jobId;
    if (!id) {
      void goto("/labo", { replaceState: true });
      return;
    }

    // Pendant une transcription, on ne remplace pas le lot courant.
    if (batch.running) {
      if (batch.job?.id !== id) {
        void goto(batch.job ? `/labo/${batch.job.id}` : "/labo", { replaceState: true });
      }
      return;
    }

    if (batch.job?.id === id) {
      loadedId = id;
      loadingId = null;
      return;
    }

    if (loadedId === id) return;
    loadedId = id;
    loadingId = id;
    void (async () => {
      try {
        await batch.openJob(id);
      } catch (e) {
        if (jobId !== id) return;
        loadedId = null;
        toast.error("Ouverture du lot impossible : " + String(e));
        await goto("/labo", { replaceState: true });
      } finally {
        if (jobId === id) loadingId = null;
      }
    })();
  });
</script>

<LaboBackdrop />

{#if settings.ready && settings.data.devMode}
  <div class="@container relative z-10">
    <div class="nju-page max-w-[1440px] space-y-4">
      <div>
        <a
          href="/labo"
          class="inline-flex items-center gap-1.5 rounded-md px-1 py-0.5 text-xs font-medium text-muted-foreground outline-none transition-colors hover:text-foreground focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-2 focus-visible:ring-offset-background"
        >
          <ArrowLeft class="size-3.5" aria-hidden="true" />
          Tous les lots
        </a>
      </div>

      {#if batch.job && batch.job.id === jobId}
        <JobHeader onexport={() => (exportOpen = true)} />
        <QueueControls />
        <BulkBar />
        <div
          class="grid min-w-0 gap-4 @4xl:grid-cols-[minmax(0,1.05fr)_minmax(0,0.95fr)] @4xl:items-start"
        >
          <ItemsTable />
          {#if batch.selected}
            <ItemEditor />
          {:else}
            <Panel flush>
              <EmptyState
                icon={FileText}
                title="Sélectionne un fichier"
                description="Choisis une ligne du tableau pour écouter l'audio, comparer la transcription automatique et saisir ta correction."
                class="py-12"
              />
            </Panel>
          {/if}
        </div>
      {:else if batch.running}
        <Panel flush>
          <div class="flex flex-col items-center justify-center gap-2 px-6 py-16 text-center">
            <Loader2 class="size-4 animate-spin text-muted-foreground" aria-hidden="true" />
            <p class="text-xs text-muted-foreground">
              Un lot est en cours : ouverture du lot courant…
            </p>
          </div>
        </Panel>
      {:else}
        <Panel flush>
          <div class="flex flex-col items-center justify-center gap-2 px-6 py-16 text-center">
            {#if loadingId === jobId || batch.job}
              <Loader2 class="size-4 animate-spin text-muted-foreground" aria-hidden="true" />
              <p class="text-xs text-muted-foreground">Ouverture du lot…</p>
            {:else}
              <p class="text-[13px] font-medium text-foreground">Lot indisponible</p>
              <p class="mt-0.5 max-w-[42ch] text-xs text-muted-foreground">
                Ce lot n'existe plus ou n'a pas pu être chargé.
              </p>
              <Button href="/labo" variant="outline" size="sm" class="mt-2">
                Retour aux lots
              </Button>
            {/if}
          </div>
        </Panel>
      {/if}
    </div>
  </div>

  <ExportDialog bind:open={exportOpen} />
{/if}
