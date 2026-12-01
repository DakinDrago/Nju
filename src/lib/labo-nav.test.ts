import { describe, expect, test } from "bun:test";

import { stepIndex } from "./labo-nav";

const items = [
  { id: "a", status: "corrected" },
  { id: "b", status: "pending" },
  { id: "c", status: "corrected" },
  { id: "d", status: "failed" },
  { id: "e", status: "original" },
];

describe("stepIndex", () => {
  test("avance et recule d'un cran", () => {
    expect(stepIndex(items, 1, 1, false)).toBe(2);
    expect(stepIndex(items, 1, -1, false)).toBe(0);
  });

  test("saute les corrigés quand demandé", () => {
    expect(stepIndex(items, 1, 1, true)).toBe(3);
    expect(stepIndex(items, 3, -1, true)).toBe(1);
  });

  test("s'arrête aux extrémités", () => {
    expect(stepIndex(items, 0, -1, false)).toBeNull();
    expect(stepIndex(items, 4, 1, false)).toBeNull();
  });

  test("rien à sauter : ne bouge pas", () => {
    const allCorrected = [
      { id: "a", status: "corrected" },
      { id: "b", status: "corrected" },
    ];
    expect(stepIndex(allCorrected, 0, 1, true)).toBeNull();
  });

  test("index hors bornes ou delta nul", () => {
    expect(stepIndex(items, -1, 1, false)).toBeNull();
    expect(stepIndex(items, 9, 1, false)).toBeNull();
    expect(stepIndex(items, 2, 0, false)).toBeNull();
  });
});
