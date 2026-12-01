<script lang="ts">
  import { batch } from "$lib/batch.svelte";
  import { Button } from "$lib/components/ui/button";
  import { Pause, Play, Square } from "@lucide/svelte";

  const current = $derived(batch.currentItem);
  const percent = $derived(batch.job && batch.job.total > 0 ? Math.min(100, (batch.done / batch.job.total) * 100) : 0);
</script>

{#if batch.job}
  <div class="rounded-lg border p-3">
    <div class="flex flex-wrap items-center gap-2">
      {#if batch.running}
        {#if batch.paused}
          <Button size="sm" onclick={() => batch.resume()}>
            <Play class="mr-1 h-3 w-3" /> Reprendre
          </Button>
        {:else}
          <Button size="sm" variant="outline" onclick={() => batch.pause()}>
            <Pause class="mr-1 h-3 w-3" /> Pause
          </Button>
        {/if}
        <Button size="sm" variant="outline" onclick={() => batch.stop()} disabled={batch.stopping}>
          <Square class="mr-1 h-3 w-3" /> Arrêter
        </Button>
      {:else}
        <Button size="sm" onclick={() => batch.start()} disabled={!batch.engine || batch.job.pending === 0}>
          <Play class="mr-1 h-3 w-3" /> Démarrer
        </Button>
      {/if}

      <span class="text-xs text-muted-foreground">{batch.engineLabel}</span>
      {#if batch.running && current}
        <span class="ml-auto flex max-w-[55%] items-center gap-2 text-xs" title={current.relativePath}>
          <span class="truncate">{current.fileName}</span>
          {#if batch.chunkTotal > 0}
            <span class="shrink-0 tabular-nums text-muted-foreground">
              {batch.chunkDone}/{batch.chunkTotal}
            </span>
          {/if}
        </span>
      {/if}
    </div>

    <div class="mt-2 h-1.5 overflow-hidden rounded-full bg-muted">
      <div class="h-full bg-primary transition-all duration-300" style="width: {percent}%"></div>
    </div>
    <p class="mt-1 text-[11px] text-muted-foreground">
      {batch.done} / {batch.job.total} terminé(s) ({Math.round(percent)} %)
      {#if batch.job.failed > 0} — {batch.job.failed} échec(s){/if}
      {#if !batch.engine} — moteur du lot introuvable, réinstalle-le dans Modèles{/if}
    </p>
    {#if batch.lastError}
      <p class="mt-1 text-[11px] text-danger">{batch.lastError}</p>
    {/if}
  </div>
{/if}
