/** Un élément navigable du Labo (structure minimale : id + statut). */
export type NavItem = { id: string; status: string };

/**
 * Index de l'élément suivant/précédent à partir de `index`.
 *
 * Avec `skipCorrected`, les fichiers déjà corrigés sont sautés. Renvoie `null`
 * quand rien n'existe dans cette direction (la sélection reste alors en place).
 */
export function stepIndex(
  items: readonly NavItem[],
  index: number,
  delta: number,
  skipCorrected: boolean,
): number | null {
  if (delta === 0 || index < 0 || index >= items.length) return null;
  for (let i = index + delta; i >= 0 && i < items.length; i += delta) {
    if (!skipCorrected || items[i].status !== "corrected") return i;
  }
  return null;
}
