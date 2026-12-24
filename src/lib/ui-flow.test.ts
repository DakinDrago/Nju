import { describe, expect, test } from "bun:test";
import { readFileSync } from "node:fs";
import { compile } from "svelte/compiler";

function compiledContains(relativePath: string, needle: string): boolean {
  const source = readFileSync(relativePath, "utf8");
  const out = compile(source, { filename: relativePath, generate: "client" });
  return out.js.code.includes(needle);
}

describe("UI flow markers", () => {
  test("LaboBadge exposes the labo badge class", () => {
    expect(compiledContains("src/lib/components/LaboBadge.svelte", "labo-badge")).toBe(true);
  });

  test("LaboTransition renders the veil and slats", () => {
    expect(compiledContains("src/lib/components/LaboTransition.svelte", "labo-veil")).toBe(true);
    expect(compiledContains("src/lib/components/LaboTransition.svelte", "labo-slats")).toBe(true);
  });

  test("Sidebar renders the app-sidebar anchor used by Labo CSS", () => {
    expect(compiledContains("src/lib/components/Sidebar.svelte", "data-app-sidebar")).toBe(true);
  });

  test("app.html carries the pre-paint Labo boot curtain", () => {
    const html = readFileSync("src/app.html", "utf8");
    expect(html).toContain('id="nju-boot"');
    expect(html).toContain("data-boot");
  });

  test("app.css keeps reduced-motion handling for Labo animations", () => {
    const css = readFileSync("src/app.css", "utf8");
    expect(css).toContain("@media (prefers-reduced-motion: reduce)");
    expect(css).toContain("labo-veil");
  });
});
