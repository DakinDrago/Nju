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
</script>

{#if batch.job}
  <!-- Un seul nœud racine : sinon l'en-tête et les compteurs deviennent deux
       blocs du parent, espacés deux fois. -->
  <div>
    <div class="flex flex-wrap items-start justify-between gap-3">
      <div class="min-w-0">
        <h1 class="truncate text-lg font-semibold">{batch.job.name}</h1>
        <p
          class="flex items-center gap-1 truncate text-xs text-muted-foreground"
          title={batch.job.sourceDir}
        >
          <FolderOpen class="h-3 w-3 shrink-0" />
          <span class="truncate">{batch.job.sourceDir}</span>
          {#if batch.job.recursive}<span class="shrink-0">· récursif</span>{/if}
        </p>
      </div>
      <div class="flex flex-wrap gap-2">
        <Button size="sm" variant="outline" onclick={rescan} disabled={rescanning || batch.running}>
          <RefreshCw class="mr-1 h-3 w-3 {rescanning ? 'animate-spin' : ''}" /> Rescanner
        </Button>
        <Button size="sm" variant="outline" onclick={onexport} disabled={batch.running}>
          <Download class="mr-1 h-3 w-3" /> Exporter le lot
        </Button>
      </div>
    </div>

    <div class="mt-3 grid grid-cols-2 gap-2 sm:grid-cols-5">
      <div class="rounded-lg border p-2">
        <p class="text-[11px] text-muted-foreground">Fichiers</p>
        <p class="text-lg font-semibold">{batch.job.total}</p>
      </div>
      <div class="rounded-lg border p-2">
        <p class="text-[11px] text-muted-foreground">En attente</p>
        <p class="text-lg font-semibold">{batch.job.pending}</p>
      </div>
      <div class="rounded-lg border p-2">
        <p class="text-[11px] text-muted-foreground">Transcrits</p>
        <p class="text-lg font-semibold">{batch.job.original}</p>
      </div>
      <div class="rounded-lg border p-2">
        <p class="text-[11px] text-muted-foreground">Corrigés</p>
        <p class="text-lg font-semibold text-emerald-600 dark:text-emerald-400">{batch.job.corrected}</p>
      </div>
      <div class="rounded-lg border p-2">
        <p class="text-[11px] text-muted-foreground">Échecs</p>
        <p class="text-lg font-semibold text-danger">{batch.job.failed}</p>
      </div>
    </div>
  </div>
{/if}
