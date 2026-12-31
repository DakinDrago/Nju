<script lang="ts">
  import { Badge } from "$lib/components/ui/badge";
  import { TONE_DOT, type Tone } from "$lib/status";
  import { cn } from "$lib/utils";
  import type { Snippet } from "svelte";

  let {
    tone = "neutral",
    label,
    pulse = false,
    icon,
    class: className = "",
  }: {
    tone?: Tone;
    label: string;
    pulse?: boolean;
    icon?: Snippet;
    class?: string;
  } = $props();

  const variant = $derived(
    tone === "ok" ? "ok" : tone === "warn" || tone === "busy" ? "warn" : tone === "danger" ? "danger" : tone === "info" ? "info" : "outline",
  );
</script>

<Badge variant={variant} class={cn("gap-1.5 px-2 py-0.5 text-[11px]", tone === "neutral" && "text-muted-foreground", className)}>
  {#if icon}
    {@render icon()}
  {:else}
    <span
      class={cn("size-1.5 shrink-0 rounded-full", TONE_DOT[tone], pulse && "nju-rec-dot")}
      aria-hidden="true"
    ></span>
  {/if}
  {label}
</Badge>
