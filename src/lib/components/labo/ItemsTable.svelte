<script lang="ts">
  import { batch, type BatchFilter, type ItemStatus } from "$lib/batch.svelte";
  import { Button } from "$lib/components/ui/button";
  import { Input } from "$lib/components/ui/input";
  import { formatDuration } from "$lib/labo-format";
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
    original: "text-amber-600 dark:text-amber-400",
    corrected: "text-emerald-600 dark:text-emerald-400",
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
<div class="flex min-w-0 flex-col gap-2">
  <div class="flex flex-wrap items-center gap-1">
    {#each Object.keys(labels) as key (key)}
      <Button
        size="sm"
        variant={batch.filter === key ? "secondary" : "ghost"}
        onclick={() => batch.setFilter(key as BatchFilter)}
      >
        {labels[key as BatchFilter]}
        <span class="ml-1 text-[10px] text-muted-foreground">{count(key as BatchFilter)}</span>
      </Button>
    {/each}
    <div class="relative ml-auto w-full sm:w-56">
      <Search class="absolute left-2 top-1/2 h-3 w-3 -translate-y-1/2 text-muted-foreground" />
      <Input
        class="h-8 pl-7 text-xs"
        placeholder="Filtrer par nom ou texte…"
        bind:value={search}
        oninput={() => onSearch(search)}
        aria-label="Rechercher dans le lot"
      />
    </div>
  </div>

  <div class="overflow-hidden rounded-lg border">
    <div class="max-h-[26rem] overflow-y-auto">
      <table class="w-full text-left text-xs">
        <thead class="sticky top-0 z-10 bg-card text-muted-foreground">
          <tr>
            <th class="px-3 py-2 font-medium">Fichier</th>
            <th class="w-16 px-2 py-2 font-medium">Durée</th>
            <th class="w-24 px-2 py-2 font-medium">Statut</th>
            <th class="px-2 py-2 font-medium">Texte</th>
            <th class="w-10 px-2 py-2"></th>
          </tr>
        </thead>
        <tbody>
          {#each batch.items as item (item.id)}
            <tr
              class="cursor-pointer border-t border-border/60 hover:bg-muted/60 focus-visible:outline-none focus-visible:ring-2 focus-visible:ring-ring/50 {batch.selectedId ===
              item.id
                ? 'bg-primary/10'
                : ''}"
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
              <td class="max-w-[14rem] truncate px-3 py-1.5" title={item.relativePath}>{item.relativePath}</td>
              <td class="px-2 py-1.5 text-muted-foreground">{formatDuration(item.durationSec)}</td>
              <td class="px-2 py-1.5 {statusClass[item.status]}">{statusLabel[item.status]}</td>
              <td class="max-w-[20rem] truncate px-2 py-1.5 text-muted-foreground">
                {item.correctedText || item.originalText || item.error || ""}
              </td>
              <td class="px-1 py-1.5">
                <Button
                  variant="ghost"
                  size="icon"
                  class="h-6 w-6"
                  aria-label={`Corriger ${item.fileName}`}
                  onclick={(event) => {
                    event.stopPropagation();
                    batch.select(item.id);
                  }}
                >
                  <Pencil class="h-3 w-3" />
                </Button>
              </td>
            </tr>
          {:else}
            <tr>
              <td colspan="5" class="px-3 py-8 text-center text-muted-foreground">Aucun fichier dans ce filtre.</td>
            </tr>
          {/each}
        </tbody>
      </table>
    </div>
  </div>

  <div class="flex items-center justify-between text-[11px] text-muted-foreground">
    <span>{first}–{last} sur {batch.total}</span>
    <div class="flex gap-1">
      <Button
        size="sm"
        variant="outline"
        class="h-7 w-7 p-0"
        disabled={batch.offset === 0}
        onclick={() => batch.setPage(batch.offset - batch.limit)}
        aria-label="Page précédente"
      >
        <ChevronLeft class="h-3 w-3" />
      </Button>
      <Button
        size="sm"
        variant="outline"
        class="h-7 w-7 p-0"
        disabled={last >= batch.total}
        onclick={() => batch.setPage(batch.offset + batch.limit)}
        aria-label="Page suivante"
      >
        <ChevronRight class="h-3 w-3" />
      </Button>
    </div>
  </div>
</div>
