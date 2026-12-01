<script lang="ts">
  import { onMount } from "svelte";
  import { goto } from "$app/navigation";
  import { batch } from "$lib/batch.svelte";
  import { settings } from "$lib/settings.svelte";
  import { labo } from "$lib/labo.svelte";
  import NewJobDialog from "$lib/components/labo/NewJobDialog.svelte";
  import JobHeader from "$lib/components/labo/JobHeader.svelte";
  import QueueControls from "$lib/components/labo/QueueControls.svelte";
  import ItemsTable from "$lib/components/labo/ItemsTable.svelte";
  import ItemEditor from "$lib/components/labo/ItemEditor.svelte";
  import BulkBar from "$lib/components/labo/BulkBar.svelte";
  import ExportDialog from "$lib/components/labo/ExportDialog.svelte";
  import { Button } from "$lib/components/ui/button";
  import { FlaskConical, Plus } from "@lucide/svelte";

  let exportOpen = $state(false);
  let newOpen = $state(false);

  // « Spotlight » : un halo très discret suit le curseur, uniquement ici.
  let spotX = $state(0);
  let spotY = $state(0);
  let raf = 0;
  let target = { x: 0, y: 0 };
  const still = typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  function onMove(event: MouseEvent) {
    // Sans ambiance, le halo n'est pas rendu : inutile de suivre le curseur.
    if (still || !labo.ambiance) return;
    target = { x: event.clientX, y: event.clientY };
    if (!raf) raf = requestAnimationFrame(flush);
  }

  function flush() {
    raf = 0;
    spotX = target.x;
    spotY = target.y;
  }

  $effect(() => {
    spotX = window.innerWidth / 2;
    spotY = window.innerHeight / 2;
    target = { x: spotX, y: spotY };
    return () => {
      if (raf) cancelAnimationFrame(raf);
    };
  });

  // Garde : la page n'existe que si le mode développeur est actif.
  $effect(() => {
    if (settings.ready && !settings.data.devMode) {
      void goto("/", { replaceState: true });
    }
  });

  onMount(async () => {
    if (!settings.data.devMode) return;
    try {
      await batch.refreshJobs();
      if (!batch.job && batch.jobs.length > 0) await batch.openJob(batch.jobs[0].id);
    } catch (e) {
      batch.lastError = String(e);
    }
  });
</script>

<svelte:window onmousemove={onMove} />

{#if settings.ready && settings.data.devMode}
  {#if labo.ambiance}
    <!-- Grille pointillée de paillasse + halo qui suit le curseur : décor de
         l'ambiance, donc masqués quand on garde le thème habituel. -->
    <div
      class="pointer-events-none fixed inset-0 z-0 opacity-70"
      aria-hidden="true"
      style="background-image: radial-gradient(rgba(139, 92, 246, 0.22) 1px, transparent 1px); background-size: 22px 22px; mask-image: radial-gradient(65% 65% at 50% 35%, #000 25%, transparent 100%)"
    ></div>
    {#if !still}
      <div
        class="pointer-events-none fixed inset-0 z-0"
        aria-hidden="true"
        style="background: radial-gradient(420px circle at {spotX}px {spotY}px, rgba(34, 211, 238, 0.10), transparent 70%)"
      ></div>
    {/if}
  {/if}

  <!-- Les lots vivent dans la barre latérale : la page garde toute la largeur
       pour le tableau et l'éditeur. -->
  <div class="relative z-10 space-y-3 p-4">
    {#if batch.job}
      <JobHeader onexport={() => (exportOpen = true)} />
      <QueueControls />
      <BulkBar />
      <div class="grid min-w-0 gap-3 xl:grid-cols-2">
        <ItemsTable />
        <ItemEditor />
      </div>
    {:else}
      <div
        class="flex flex-col items-center justify-center gap-2 rounded-lg border border-dashed p-10 text-center"
      >
        <FlaskConical class="h-8 w-8 text-muted-foreground" />
        <p class="text-sm font-medium">Aucun lot ouvert</p>
        <p class="max-w-sm text-xs text-muted-foreground">
          Crée un lot à partir d'un dossier d'audios : le Labo les transcrit en série, sans
          toucher à l'historique, puis tu corriges et exportes le dataset. Les lots déjà
          créés sont listés dans la barre latérale.
        </p>
        <Button class="mt-1" onclick={() => (newOpen = true)}>
          <Plus class="mr-1 h-3.5 w-3.5" /> Nouveau lot
        </Button>
      </div>
    {/if}
  </div>

  <NewJobDialog bind:open={newOpen} />
  <ExportDialog bind:open={exportOpen} />
{/if}
