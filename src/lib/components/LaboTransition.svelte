<script lang="ts">
  import { labo } from "$lib/labo.svelte";
</script>

{#if labo.phase !== "idle"}
  <div class="labo-veil" data-phase={labo.phase} aria-hidden="true">
    <div class="labo-slats"></div>
  </div>
{/if}
