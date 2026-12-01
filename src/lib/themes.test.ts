import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";

import { DEFAULT_PALETTE, PALETTES, isPaletteId, paletteById } from "./themes";

const css = readFileSync(new URL("../app.css", import.meta.url), "utf8");

describe("PALETTES", () => {
  test("identifiants uniques et libellés remplis", () => {
    const ids = PALETTES.map((palette) => palette.id);
    expect(new Set(ids).size).toBe(ids.length);
    for (const palette of PALETTES) {
      expect(palette.label.trim().length).toBeGreaterThan(0);
      expect(palette.swatch).toContain("linear-gradient");
    }
  });

  test("la palette par défaut existe", () => {
    expect(PALETTES.some((palette) => palette.id === DEFAULT_PALETTE)).toBe(true);
  });

  test("chaque couleur a son bloc CSS, en clair comme en sombre", () => {
    for (const palette of PALETTES) {
      if (palette.id === DEFAULT_PALETTE) continue;
      expect(css).toContain(`html[data-palette="${palette.id}"] {`);
      expect(css).toContain(`html.dark[data-palette="${palette.id}"],`);
      expect(css).toContain(`html[data-mode="labo"][data-palette="${palette.id}"] {`);
    }
  });
});

describe("isPaletteId", () => {
  test("reconnaît une palette connue", () => {
    expect(isPaletteId("ocean")).toBe(true);
  });

  test("refuse une valeur inconnue", () => {
    for (const value of [null, undefined, "", "bleu", 42]) {
      expect(isPaletteId(value)).toBe(false);
    }
  });
});

describe("paletteById", () => {
  test("retrouve la palette demandée", () => {
    expect(paletteById("foret").label).toBe("Forêt");
  });
});
