/**
 * Palettes de couleur du sélecteur de thème.
 *
 * L'identifiant est posé en `data-palette` sur <html> (voir
 * `lib/theme.svelte.ts`) ; les couleurs réelles vivent dans `src/app.css`.
 * Ici on ne décrit que le nom et la pastille du sélecteur.
 *
 * Ajouter une palette : un id ici, un bloc CSS clair et un bloc sombre
 * sous « Palettes de couleur » dans `src/app.css` (le test le vérifie).
 */
export type PaletteId = "nju" | "ocean" | "foret" | "braise" | "amethyste" | "rose" | "sable";

export type Palette = {
  id: PaletteId;
  label: string;
  /** Dégradé de la pastille du sélecteur. */
  swatch: string;
};

export const DEFAULT_PALETTE: PaletteId = "nju";

export const PALETTES: Palette[] = [
  { id: "nju", label: "Nju", swatch: "linear-gradient(135deg, #5b8def, #22d3ee)" },
  { id: "ocean", label: "Océan", swatch: "linear-gradient(135deg, #0d9488, #38bdf8)" },
  { id: "foret", label: "Forêt", swatch: "linear-gradient(135deg, #3f8f5f, #a3e635)" },
  { id: "braise", label: "Braise", swatch: "linear-gradient(135deg, #f59e0b, #f43f5e)" },
  { id: "amethyste", label: "Améthyste", swatch: "linear-gradient(135deg, #8b5cf6, #e879f9)" },
  { id: "rose", label: "Rose", swatch: "linear-gradient(135deg, #ec4899, #fb7185)" },
  { id: "sable", label: "Sable", swatch: "linear-gradient(135deg, #d4a373, #eab308)" },
];

const IDS = new Set<string>(PALETTES.map((palette) => palette.id));

/** Vrai si la valeur vient d'une palette connue (localStorage potentiellement périmé). */
export function isPaletteId(value: unknown): value is PaletteId {
  return typeof value === "string" && IDS.has(value);
}

export function paletteById(id: PaletteId): Palette {
  return PALETTES.find((palette) => palette.id === id) ?? PALETTES[0]!;
}
