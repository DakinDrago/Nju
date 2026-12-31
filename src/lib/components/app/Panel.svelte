<script lang="ts">
  import type { Snippet } from "svelte";
  import { cn } from "$lib/utils";

  let {
    title,
    description,
    actions,
    flush = false,
    id,
    class: className = "",
    children,
  }: {
    title?: string;
    description?: string;
    actions?: Snippet;
    /** Le corps n'a pas de padding : les lignes (SettingRow, listes) gèrent le leur. */
    flush?: boolean;
    id?: string;
    class?: string;
    children: Snippet;
  } = $props();
</script>

<section {id} class={cn("rounded-xl border border-border bg-card", className)}>
  {#if title || actions}
    <div class="flex items-start justify-between gap-4 border-b border-border px-4 py-3">
      <div class="min-w-0">
        {#if title}
          <h2 class="text-[13px] leading-tight font-semibold tracking-[-0.005em] text-foreground">{title}</h2>
        {/if}
        {#if description}
          <p class="mt-0.5 text-xs leading-relaxed text-muted-foreground">{description}</p>
        {/if}
      </div>
      {#if actions}
        <div class="flex shrink-0 items-center gap-2">{@render actions()}</div>
      {/if}
    </div>
  {/if}
  <div class={flush ? "" : "p-4"}>{@render children()}</div>
</section>
