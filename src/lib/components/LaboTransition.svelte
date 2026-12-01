<script lang="ts">
  import { labo } from "$lib/labo.svelte";

  // Lattes du store vénitien : assez pour lire le mouvement, assez peu pour
  // rester fluide sur une WebView modeste.
  const slats = Array.from({ length: 9 }, (_, index) => index);
</script>

{#if labo.phase !== "idle"}
  <div
    class="labo-veil"
    data-phase={labo.phase}
    data-direction={labo.direction}
    aria-hidden="true"
  >
    <div class="labo-slats">
      {#each slats as index (index)}
        <span style="--i: {index}"></span>
      {/each}
    </div>
    <div class="labo-iris"></div>
    <p class="labo-mark">{labo.direction === "out" ? "✓" : "Labo"}</p>
  </div>
{/if}
