<script lang="ts">
  import { batch } from "$lib/batch.svelte";
  import { Button } from "$lib/components/ui/button";
  import { toast } from "svelte-sonner";
  import { Download, FolderOpen, RefreshCw } from "@lucide/svelte";

  let { onexport }: { onexport: () => void } = $props();

  let rescanning = $state(false);

  async function rescan() {
    rescanning = true;
    try {
      const { added, missing } = await batch.rescan();
      const parts: string[] = [];
      if (added > 0) parts.push(`${added} nouveau(x) fichier(s)`);
      if (missing > 0) parts.push(`${missing} fichier(s) introuvable(s) passé(s) en échec`);
      if (parts.length === 0) parts.push("Aucun nouveau fichier");
      const message = parts.join(" · ");
      if (missing > 0) toast.warning(message);
      else toast.success(message);
    } catch (e) {
      toast.error("Scan impossible : " + String(e));
    } finally {
      rescanning = false;
    }
  }

  const stats = $derived(
    batch.job
      ? [
          { label: "Fichiers", value: batch.job.total, tone: "" },
          { label: "En attente", value: batch.job.pending, tone: "" },
          { label: "Transcrits", value: batch.job.original, tone: "" },
          { label: "Corrigés", value: batch.job.corrected, tone: batch.job.corrected > 0 ? "text-ok" : "" },
          { label: "Échecs", value: batch.job.failed, tone: batch.job.failed > 0 ? "text-danger" : "" },
        ]
      : [],
  );
</script>

{#if batch.job}
  <!-- Un seul nœud racine : sinon l'en-tête et les compteurs deviennent deux
       blocs du parent, espacés deux fois. -->
  <div>
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0">
        <h1 class="truncate text-[19px] leading-tight font-semibold tracking-[-0.015em] text-foreground">
          {batch.job.name}
        </h1>
        <p
          class="mt-1 flex items-center gap-1.5 truncate font-mono text-[11px] text-muted-foreground"
          title={batch.job.sourceDir}
        >
          <FolderOpen class="size-3.5 shrink-0" aria-hidden="true" />
          <span class="truncate">{batch.job.sourceDir}</span>
          {#if batch.job.recursive}<span class="shrink-0">· récursif</span>{/if}
        </p>
      </div>
      <div class="flex flex-wrap gap-2">
        <Button size="sm" variant="outline" onclick={rescan} disabled={rescanning || batch.running}>
          <RefreshCw class="size-3.5 {rescanning ? 'animate-spin' : ''}" aria-hidden="true" />
          Rescanner
        </Button>
        <Button size="sm" variant="outline" onclick={onexport} disabled={batch.running}>
          <Download class="size-3.5" aria-hidden="true" />
          Exporter le lot
        </Button>
      </div>
    </div>

    <!-- Bandeau de compteurs : une seule bande divisée, pas cinq cartes. -->
    <div class="mt-3 grid grid-cols-2 gap-px overflow-hidden rounded-xl border border-border bg-border sm:grid-cols-5">
      {#each stats as stat (stat.label)}
        <div class="bg-card px-3 py-2.5">
          <p class="text-[11px] text-muted-foreground">{stat.label}</p>
          <p class="mt-0.5 font-mono text-[19px] leading-tight font-medium tabular-nums text-foreground {stat.tone}">
            {stat.value}
          </p>
        </div>
      {/each}
    </div>
  </div>
{/if}
