import { describe, expect, test } from "bun:test";

import { nfc } from "./text";

describe("nfc", () => {
  test("recompose les lettres décomposées", () => {
    expect(nfc("e\u0301")).toBe("\u00e9");
    expect(nfc("cre\u0301e\u0301")).toBe("cr\u00e9\u00e9");
  });

  test("laisse le NFC intact", () => {
    expect(nfc("déjà")).toBe("déjà");
  });
});
