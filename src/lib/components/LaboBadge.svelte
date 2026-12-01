<script lang="ts">
  import { labo } from "$lib/labo.svelte";
</script>

{#if labo.engaged}
  <a
    href="/labo"
    class="labo-badge inline-flex items-center gap-1.5 rounded-full border border-accent/40 bg-accent/10 px-2 py-0.5 text-[10px] font-semibold tracking-[0.16em] text-accent transition-colors hover:bg-accent/20"
    title="Mode Labo actif — ouvrir le Labo"
  >
    <span class="labo-dot h-1.5 w-1.5 rounded-full bg-accent"></span>
    LABO
  </a>
{/if}
