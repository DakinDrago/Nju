<script lang="ts">
  import { batch, type BatchFilter, type ItemStatus } from "$lib/batch.svelte";
  import { Button } from "$lib/components/ui/button";
  import { Input } from "$lib/components/ui/input";
  import { formatDuration } from "$lib/labo-format";
  import { cn } from "$lib/utils";
  import { ChevronLeft, ChevronRight, Pencil, Search } from "@lucide/svelte";

  const labels: Record<BatchFilter, string> = {
    all: "Tous",
    pending: "En attente",
    original: "Transcrits",
    corrected: "Corrigés",
    failed: "Échecs",
  };

  const statusLabel: Record<ItemStatus, string> = {
    pending: "—",
    original: "Transcrit",
    corrected: "Corrigé",
    failed: "Échec",
  };

  const statusClass: Record<ItemStatus, string> = {
    pending: "text-muted-foreground",
    original: "text-warn",
    corrected: "text-ok",
    failed: "text-danger",
  };

  // Compteurs fournis par le backend : ils tiennent compte de la recherche,
  // contrairement aux totaux du lot (qui couvrent tous les fichiers).
  function count(filter: BatchFilter): number {
    return filter === "all" ? batch.counts.total : batch.counts[filter];
  }

  let search = $state(batch.search);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function onSearch(value: string) {
    clearTimeout(timer);
    timer = setTimeout(() => void batch.setSearch(value), 200);
  }

  // Changement de lot : le store vide déjà sa recherche, on aligne le champ.
  let searchJob: string | null = null;
  $effect(() => {
    const id = batch.job?.id ?? null;
    if (id !== searchJob) {
      searchJob = id;
      clearTimeout(timer);
      search = "";
    }
  });

  const first = $derived(batch.total === 0 ? 0 : batch.offset + 1);
  const last = $derived(Math.min(batch.offset + batch.limit, batch.total));
</script>
<!-- Un seul nœud racine : sinon chaque bloc (filtres, table, pagination) devient
     une cellule distincte de la grille à deux colonnes de la page Labo. -->
<div class="flex min-w-0 flex-col gap-2.5">
  <div class="flex flex-wrap items-center gap-1">
    {#each Object.keys(labels) as key (key)}
      {@const f = key as BatchFilter}
      {@const active = batch.filter === f}
      <button
        type="button"
        class={cn(
          "inline-flex h-7 items-center gap-1.5 rounded-md border px-2.5 text-xs font-medium transition-colors duration-150 outline-none",
          "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-background",
          active
            ? "border-primary/30 bg-primary/[0.09] text-primary"
            : "border-transparent text-muted-foreground hover:bg-surface-2 hover:text-foreground",
        )}
        aria-pressed={active}
        onclick={() => batch.setFilter(f)}
      >
        {labels[f]}
        <span class="font-mono text-[10px] tabular-nums opacity-70">{count(f)}</span>
      </button>
    {/each}
    <div class="relative ml-auto w-full sm:w-56">
      <Search
        class="pointer-events-none absolute top-1/2 left-2.5 size-3.5 -translate-y-1/2 text-muted-foreground"
        aria-hidden="true"
      />
      <Input
        class="h-8 pl-8 text-xs"
        placeholder="Filtrer par nom ou texte…"
        bind:value={search}
        oninput={() => onSearch(search)}
        aria-label="Rechercher dans le lot"
      />
    </div>
  </div>

  <div class="overflow-hidden rounded-xl border border-border bg-card">
    <div class="max-h-[26rem] overflow-y-auto">
      <table class="w-full text-left text-xs">
        <thead class="sticky top-0 z-10 bg-surface-2 text-[11px] text-muted-foreground">
          <tr>
            <th class="px-3 py-2 font-medium">Fichier</th>
            <th class="w-16 px-2 py-2 font-medium">Durée</th>
            <th class="w-24 px-2 py-2 font-medium">Statut</th>
            <th class="px-2 py-2 font-medium">Texte</th>
            <th class="w-10 px-2 py-2"><span class="sr-only">Corriger</span></th>
          </tr>
        </thead>
        <tbody>
          {#each batch.items as item (item.id)}
            <tr
              class={cn(
                "cursor-pointer border-t border-border transition-colors duration-150 outline-none",
                "hover:bg-surface-2 focus-visible:ring-2 focus-visible:ring-inset focus-visible:ring-ring",
                batch.selectedId === item.id && "bg-primary/[0.08]",
              )}
              tabindex="0"
              aria-current={batch.selectedId === item.id ? "true" : undefined}
              onclick={() => batch.select(item.id)}
              onkeydown={(event) => {
                if (event.key === "Enter" || event.key === " ") {
                  event.preventDefault();
                  batch.select(item.id);
                }
              }}
            >
              <td
                class={cn(
                  "max-w-[13rem] truncate border-l-2 px-3 py-2 font-mono text-[11px] text-foreground",
                  batch.selectedId === item.id ? "border-primary" : "border-transparent",
                )}
                title={item.relativePath}
              >
                {item.relativePath}
              </td>
              <td class="px-2 py-2 font-mono text-[11px] tabular-nums text-muted-foreground">
                {formatDuration(item.durationSec)}
              </td>
              <td class="px-2 py-2 text-[11px] font-medium {statusClass[item.status]}">
                {statusLabel[item.status]}
              </td>
              <td class="max-w-[18rem] truncate px-2 py-2 font-serif text-[13px] text-muted-foreground">
                {item.correctedText || item.originalText || item.error || ""}
              </td>
              <td class="px-1 py-2">
                <Button
                  variant="ghost"
                  size="icon"
                  class="size-6"
                  aria-label={`Corriger ${item.fileName}`}
                  onclick={(event) => {
                    event.stopPropagation();
                    batch.select(item.id);
                  }}
                >
                  <Pencil class="size-3" />
                </Button>
              </td>
            </tr>
          {:else}
            <tr>
              <td colspan="5" class="px-3 py-8 text-center text-muted-foreground">
                Aucun fichier dans ce filtre.
              </td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </div>

  <div class="flex items-center justify-between text-[11px] text-muted-foreground">
    <span class="font-mono tabular-nums">{first}–{last} sur {batch.total}</span>
    <div class="flex gap-1">
      <Button
        size="sm"
        variant="outline"
        class="size-7 p-0"
        disabled={batch.offset === 0}
        onclick={() => batch.setPage(batch.offset - batch.limit)}
        aria-label="Page précédente"
      >
        <ChevronLeft class="size-3.5" />
      </Button>
      <Button
        size="sm"
        variant="outline"
        class="size-7 p-0"
        disabled={last >= batch.total}
        onclick={() => batch.setPage(batch.offset + batch.limit)}
        aria-label="Page suivante"
      >
        <ChevronRight class="size-3.5" />
      </Button>
    </div>
  </div>
</div>
