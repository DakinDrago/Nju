<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    title,
    description,
    children,
  }: {
    title: string;
    description?: string;
    /** Actions alignées à droite du titre (boutons primaires de la page). */
    children?: Snippet;
  } = $props();
</script>

<header class="mb-6 flex flex-wrap items-end justify-between gap-x-6 gap-y-3">
  <div class="min-w-0">
    <h1 class="text-[21px] leading-tight font-semibold tracking-[-0.015em] text-foreground">{title}</h1>
    {#if description}
      <p class="mt-1 max-w-[62ch] text-[13px] text-muted-foreground">{description}</p>
    {/if}
  </div>
  {#if children}
    <div class="flex shrink-0 flex-wrap items-center gap-2">{@render children()}</div>
  {/if}
</header>
