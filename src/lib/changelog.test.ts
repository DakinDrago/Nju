import { describe, expect, test } from "bun:test";

import { RELEASES, compareVersions, releaseForVersion, releasesSince } from "./changelog";

describe("compareVersions", () => {
  test("ordonne les versions numériques", () => {
    expect(compareVersions("0.3.0", "0.2.2")).toBeGreaterThan(0);
    expect(compareVersions("0.2.2", "0.3.0")).toBeLessThan(0);
    expect(compareVersions("0.2.2", "0.2.2")).toBe(0);
    expect(compareVersions("v0.2.2", "0.2.2")).toBe(0);
    expect(compareVersions("0.3", "0.3.0")).toBe(0);
  });
});

describe("releasesSince", () => {
  test("ne garde que les versions plus récentes que la dernière vue", () => {
    expect(releasesSince("0.3.0", "0.2.2").map((r) => r.version)).toEqual(["0.3.0"]);
  });

  test("une version déjà vue ne se réaffiche pas", () => {
    expect(releasesSince("0.3.0", "0.3.0")).toEqual([]);
  });

  test("les versions futures sont ignorées", () => {
    expect(releasesSince("0.2.2", "0.2.2")).toEqual([]);
  });
});

describe("RELEASES", () => {
  test("la version de tête est la plus récente et documentée", () => {
    const versions = RELEASES.map((r) => r.version);
    const sorted = [...versions].sort(compareVersions).reverse();
    expect(versions).toEqual(sorted);
    for (const release of RELEASES) {
      expect(release.sections.length).toBeGreaterThan(0);
      expect(release.sections.every((s) => s.items.length > 0)).toBe(true);
    }
  });

  test("releaseForVersion retrouve une entrée exacte", () => {
    expect(releaseForVersion(RELEASES[0].version)?.version).toBe(RELEASES[0].version);
    expect(releaseForVersion("9.9.9")).toBeUndefined();
  });
});
