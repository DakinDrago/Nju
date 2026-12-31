<script lang="ts">
  import type { Snippet } from "svelte";
  import { Info, TriangleAlert, CircleAlert, CircleCheck } from "@lucide/svelte";
  import { cn } from "$lib/utils";

  let {
    tone = "info",
    icon,
    class: className = "",
    children,
  }: {
    tone?: "info" | "warn" | "danger" | "ok";
    /** Masque l'icône par défaut du ton. */
    icon?: Snippet | null;
    class?: string;
    children: Snippet;
  } = $props();

  const tones = {
    info: "border-border bg-surface-2 text-foreground [--callout-icon:var(--info)]",
    warn: "border-warn/30 bg-warn/[0.07] text-foreground [--callout-icon:var(--warn)]",
    danger: "border-danger/30 bg-danger/[0.07] text-foreground [--callout-icon:var(--danger)]",
    ok: "border-ok/30 bg-ok/[0.07] text-foreground [--callout-icon:var(--ok)]",
  } as const;

  const icons = { info: Info, warn: TriangleAlert, danger: CircleAlert, ok: CircleCheck };
</script>

<div class={cn("flex items-start gap-2.5 rounded-lg border px-3 py-2.5 text-xs leading-relaxed", tones[tone], className)}>
  {#if icon === undefined}
    {@const Icon = icons[tone]}
    <Icon class="mt-px size-4 shrink-0 text-(--callout-icon)" aria-hidden="true" />
  {:else if icon}
    <span class="mt-px shrink-0 text-(--callout-icon)" aria-hidden="true">{@render icon()}</span>
  {/if}
  <div class="min-w-0 flex-1">{@render children()}</div>
</div>
