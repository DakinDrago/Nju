<script lang="ts">
  import type { Snippet } from "svelte";

  let {
    label,
    for: forId,
    description,
    danger,
    stack = false,
    children,
  }: {
    label: string;
    for?: string;
    description?: string;
    /** Message d'alerte affiché sous la description (bloque une action). */
    danger?: string;
    /** Contrôle large (champ, groupe de champs) : passe sous le texte. */
    stack?: boolean;
    children: Snippet;
  } = $props();
</script>

<div
  class="flex gap-x-6 gap-y-2.5 border-b border-border px-4 py-3.5 last:border-b-0 {stack
    ? 'flex-col'
    : 'flex-wrap items-center justify-between'}"
>
  <div class={stack ? "min-w-0" : "min-w-0 flex-1 basis-52"}>
    {#if forId}
      <label for={forId} class="block text-[13px] leading-snug font-medium text-foreground">{label}</label>
    {:else}
      <p class="text-[13px] leading-snug font-medium text-foreground">{label}</p>
    {/if}
    {#if description}
      <p class="mt-0.5 max-w-[58ch] text-xs leading-relaxed text-muted-foreground">{description}</p>
    {/if}
    {#if danger}
      <p class="mt-1 text-xs text-danger">{danger}</p>
    {/if}
  </div>
  <div class={stack ? "w-full" : "flex shrink-0 items-center gap-2"}>{@render children()}</div>
</div>
