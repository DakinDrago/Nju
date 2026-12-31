<script lang="ts">
  import type { Component, Snippet } from "svelte";
  import { cn } from "$lib/utils";

  let {
    icon,
    title,
    description,
    action,
    class: className = "",
  }: {
    icon?: Component;
    title: string;
    description?: string;
    action?: Snippet;
    class?: string;
  } = $props();
</script>

<div class={cn("flex flex-col items-center justify-center px-6 py-10 text-center", className)}>
  {#if icon}
    {@const Icon = icon}
    <span class="mb-3 grid size-10 place-items-center rounded-full border border-border bg-surface-2 text-muted-foreground" aria-hidden="true">
      <Icon class="size-[18px]" />
    </span>
  {/if}
  <p class="text-[13px] font-medium text-foreground">{title}</p>
  {#if description}
    <p class="mt-1 max-w-[42ch] text-xs leading-relaxed text-muted-foreground">{description}</p>
  {/if}
  {#if action}
    <div class="mt-4">{@render action()}</div>
  {/if}
</div>
