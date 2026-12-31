<script lang="ts">
  import type { Component } from "svelte";
  import { cn } from "$lib/utils";

  type Option = { value: string; label: string; icon?: Component; disabled?: boolean; title?: string };

  let {
    options,
    value,
    onValueChange,
    ariaLabel,
    label,
    class: className = "",
  }: {
    options: Option[];
    value: string;
    onValueChange: (value: string) => void;
    ariaLabel: string;
    /** Libellé visible optionnel, affiché devant le groupe. */
    label?: string;
    class?: string;
  } = $props();
</script>

<div class={cn("inline-flex items-center gap-2.5", className)}>
  {#if label}
    <span class="text-xs text-muted-foreground" id="seg-{ariaLabel.replace(/\W+/g, '-')}">{label}</span>
  {/if}
  <div
    class="inline-flex items-center gap-0.5 rounded-lg border border-border bg-surface-2 p-0.5"
    role="group"
    aria-label={ariaLabel}
  >
    {#each options as option (option.value)}
      {@const active = option.value === value}
      <button
        type="button"
        class={cn(
          "inline-flex h-6.5 items-center gap-1.5 rounded-md px-2.5 text-xs font-medium transition-colors duration-150 outline-none select-none",
          "focus-visible:ring-2 focus-visible:ring-ring focus-visible:ring-offset-1 focus-visible:ring-offset-surface-2",
          active
            ? "bg-surface text-foreground shadow-[0_1px_2px_rgb(0_0_0/0.08)]"
            : "text-muted-foreground hover:text-foreground",
          option.disabled && "pointer-events-none opacity-40",
        )}
        aria-pressed={active}
        title={option.title}
        disabled={option.disabled}
        onclick={() => onValueChange(option.value)}
      >
        {#if option.icon}
          <option.icon class="size-3.5 shrink-0" aria-hidden="true" />
        {/if}
        {option.label}
      </button>
    {/each}
  </div>
</div>
