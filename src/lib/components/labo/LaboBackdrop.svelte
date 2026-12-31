<script lang="ts">
  import { labo } from "$lib/labo.svelte";

  // « Spotlight » : un halo très discret suit le curseur, uniquement ici.
  let spotX = $state(0);
  let spotY = $state(0);
  let raf = 0;
  let target = { x: 0, y: 0 };
  const still =
    typeof matchMedia !== "undefined" && matchMedia("(prefers-reduced-motion: reduce)").matches;

  function onMove(event: MouseEvent) {
    // Sans ambiance, le halo n'est pas rendu : inutile de suivre le curseur.
    if (still || !labo.ambiance) return;
    target = { x: event.clientX, y: event.clientY };
    if (!raf) raf = requestAnimationFrame(flush);
  }

  function flush() {
    raf = 0;
    spotX = target.x;
    spotY = target.y;
  }

  $effect(() => {
    spotX = window.innerWidth / 2;
    spotY = window.innerHeight / 2;
    target = { x: spotX, y: spotY };
    return () => {
      if (raf) cancelAnimationFrame(raf);
    };
  });
</script>

<svelte:window onmousemove={onMove} />

{#if labo.ambiance}
  <!-- Grille pointillée de paillasse + halo qui suit le curseur : décor de
       l'ambiance, donc masqués quand on garde le thème habituel. -->
  <div
    class="pointer-events-none fixed inset-0 z-0 opacity-60"
    aria-hidden="true"
    style="background-image: radial-gradient(rgba(139, 147, 248, 0.18) 1px, transparent 1px); background-size: 24px 24px; mask-image: radial-gradient(65% 65% at 50% 35%, #000 25%, transparent 100%)"
  ></div>
  {#if !still}
    <div
      class="pointer-events-none fixed inset-0 z-0"
      aria-hidden="true"
      style="background: radial-gradient(420px circle at {spotX}px {spotY}px, rgba(88, 196, 214, 0.07), transparent 70%)"
    ></div>
  {/if}
{/if}
