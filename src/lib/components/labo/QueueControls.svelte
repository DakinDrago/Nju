<script lang="ts">
  import { batch } from "$lib/batch.svelte";
  import { Button } from "$lib/components/ui/button";
  import { Pause, Play, Square } from "@lucide/svelte";

  const current = $derived(batch.currentItem);
  const percent = $derived(batch.job && batch.job.total > 0 ? Math.min(100, (batch.done / batch.job.total) * 100) : 0);
</script>

{#if batch.job}
  <div class="rounded-xl border border-border bg-card p-3">
    <div class="flex flex-wrap items-center gap-2">
      {#if batch.running}
        {#if batch.paused}
          <Button size="sm" onclick={() => batch.resume()}>
            <Play class="size-3.5" aria-hidden="true" /> Reprendre
          </Button>
        {:else}
          <Button size="sm" variant="outline" onclick={() => batch.pause()}>
            <Pause class="size-3.5" aria-hidden="true" /> Pause
          </Button>
        {/if}
        <Button size="sm" variant="outline" onclick={() => batch.stop()} disabled={batch.stopping}>
          <Square class="size-3" aria-hidden="true" /> Arrêter
        </Button>
      {:else}
        <Button size="sm" onclick={() => batch.start()} disabled={!batch.engine || batch.job.pending === 0}>
          <Play class="size-3.5" aria-hidden="true" /> Démarrer
        </Button>
      {/if}

      <span class="text-xs text-muted-foreground">{batch.engineLabel}</span>
      {#if batch.running && current}
        <span class="ml-auto flex max-w-[55%] items-center gap-2 text-xs" title={current.relativePath}>
          <span class="truncate font-mono text-[11px] text-foreground">{current.fileName}</span>
          {#if batch.chunkTotal > 0}
            <span class="shrink-0 font-mono text-[11px] tabular-nums text-muted-foreground">
              {batch.chunkDone}/{batch.chunkTotal}
            </span>
          {/if}
        </span>
      {/if}
    </div>

    <div class="mt-2.5 h-1.5 overflow-hidden rounded-full bg-surface-2" aria-hidden="true">
      <div class="h-full rounded-full bg-primary transition-[width] duration-300" style="width: {percent}%"></div>
    </div>
    <p class="mt-1.5 text-[11px] text-muted-foreground">
      <span class="font-mono tabular-nums">{batch.done} / {batch.job.total}</span> terminé(s) ({Math.round(percent)} %)
      {#if batch.job.failed > 0} — {batch.job.failed} échec(s){/if}
      {#if !batch.engine} — moteur du lot introuvable, réinstalle-le dans Modèles{/if}
    </p>
    {#if batch.lastError}
      <p class="mt-1 text-[11px] text-danger">{batch.lastError}</p>
    {/if}
  </div>
{/if}
