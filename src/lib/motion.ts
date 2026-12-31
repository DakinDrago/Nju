/**
 * Durée d'animation à passer aux transitions Svelte (qui n'obéissent pas à la
 * règle CSS `prefers-reduced-motion`) : 0 ms quand le mouvement est réduit.
 */
export function motionMs(ms: number): number {
  if (typeof matchMedia !== "function") return ms;
  return matchMedia("(prefers-reduced-motion: reduce)").matches ? 0 : ms;
}
