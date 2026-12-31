<script lang="ts">
  /**
   * Signature Njū' : un glyphe « signal » (trois barres de hauteur croissante,
   * comme une trace d'onde) pose le rythme ; le mot-symbole reste en Charis,
   * la police pensée pour l'orthographe fe'efe'e.
   */
  let { size = "md", class: className = "" }: { size?: "sm" | "md" | "lg"; class?: string } = $props();

  const mark = $derived(
    size === "sm" ? "size-6 rounded-md" : size === "lg" ? "size-9 rounded-[0.55rem]" : "size-7 rounded-[0.4rem]",
  );
  const word = $derived(
    size === "sm" ? "text-[17px]" : size === "lg" ? "text-[25px]" : "text-[20px]",
  );
</script>

<span class="inline-flex items-center gap-2.5 select-none {className}" aria-label="Njū'">
  <span
    class="relative grid shrink-0 place-items-center bg-primary text-primary-foreground {mark}"
    aria-hidden="true"
  >
    <svg viewBox="0 0 20 20" class="h-[62%] w-[62%]" fill="none" stroke="currentColor" stroke-width="2.1" stroke-linecap="round">
      <path d="M5 12.5v-2" />
      <path d="M10 14V6" />
      <path d="M15 12.5v-5" />
    </svg>
  </span>
  <span class="font-serif font-semibold leading-none tracking-[-0.01em] text-foreground {word}">
    Njū<span class="text-primary">’</span>
  </span>
</span>
