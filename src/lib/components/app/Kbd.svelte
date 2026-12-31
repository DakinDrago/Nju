<script lang="ts">
  /**
   * Affiche un raccourci stocké au format DOM (« Ctrl+Shift+Space ») avec des
   * touches lisibles et des noms français (« Ctrl », « Maj », « Espace »).
   */
  let { keys, class: className = "" }: { keys: string; class?: string } = $props();

  const LABELS: Record<string, string> = {
    ctrl: "Ctrl",
    control: "Ctrl",
    shift: "Maj",
    alt: "Alt",
    option: "Alt",
    meta: "Cmd",
    super: "Cmd",
    cmd: "Cmd",
    command: "Cmd",
    space: "Espace",
    spacebar: "Espace",
    enter: "Entrée",
    return: "Entrée",
    escape: "Échap",
    esc: "Échap",
    tab: "Tab",
    backspace: "Retour",
    delete: "Suppr",
    arrowup: "↑",
    arrowdown: "↓",
    arrowleft: "←",
    arrowright: "→",
  };

  const tokens = $derived(
    keys
      .split("+")
      .map((k) => k.trim())
      .filter(Boolean)
      .map((k) => LABELS[k.toLowerCase()] ?? (k.length === 1 ? k.toUpperCase() : k[0]!.toUpperCase() + k.slice(1))),
  );
</script>

<span class="inline-flex items-center gap-1 {className}">
  {#each tokens as token, i}
    {#if i > 0}<span class="text-[11px] text-muted-foreground/70" aria-hidden="true">+</span>{/if}
    <kbd class="nju-kbd">{token}</kbd>
  {/each}
</span>
