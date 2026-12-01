import { describe, expect, test } from "bun:test";

import { formatBytes, formatDuration } from "./labo-format";

describe("formatDuration", () => {
  test("affiche mm:ss", () => {
    expect(formatDuration(65)).toBe("1:05");
    expect(formatDuration(3600)).toBe("60:00");
    expect(formatDuration(9.6)).toBe("0:10");
  });

  test("tiret quand la durée est inconnue", () => {
    expect(formatDuration(null)).toBe("—");
    expect(formatDuration(0)).toBe("—");
    expect(formatDuration(Number.NaN)).toBe("—");
    expect(formatDuration(-3)).toBe("—");
  });
});

describe("formatBytes", () => {
  test("choisit Ko ou Mo", () => {
    expect(formatBytes(350 * 1024)).toBe("350 Ko");
    expect(formatBytes(5 * 1024 * 1024)).toBe("5.0 Mo");
  });

  test("tiret quand la taille est inconnue", () => {
    expect(formatBytes(0)).toBe("—");
    expect(formatBytes(Number.NaN)).toBe("—");
  });
});
