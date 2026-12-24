import { isPaletteId, type PaletteId, DEFAULT_PALETTE } from "./themes";
import { persistStorageSnapshot } from "./storage-snapshot";

export type Theme = "light" | "dark" | "system";

const KEY = "nju-theme";
const PALETTE_KEY = "nju-palette";

class ThemeStore {
  mode = $state<Theme>("system");
  /** Palette d'accent, posée en `data-palette` sur <html> (voir app.css). */
  palette = $state<PaletteId>(DEFAULT_PALETTE);
  /** Thème effectif (mode explicite ou préférence système), utilisé par les composants. */
  isDark = $state(false);

  init() {
    try {
      const saved = localStorage.getItem(KEY);
      if (saved === "light" || saved === "dark" || saved === "system") this.mode = saved;
      const savedPalette = localStorage.getItem(PALETTE_KEY);
      if (isPaletteId(savedPalette)) this.palette = savedPalette;
    } catch {}
    this.apply();
    matchMedia("(prefers-color-scheme: dark)").addEventListener("change", () => this.apply());
  }

  set(mode: Theme) {
    this.mode = mode;
    try {
      localStorage.setItem(KEY, mode);
    } catch {}
    persistStorageSnapshot();
    this.apply();
  }

  setPalette(palette: PaletteId) {
    this.palette = palette;
    try {
      localStorage.setItem(PALETTE_KEY, palette);
    } catch {}
    persistStorageSnapshot();
    this.applyPalette();
  }

  private apply() {
    const dark =
      this.mode === "dark" ||
      (this.mode === "system" && matchMedia("(prefers-color-scheme: dark)").matches);
    this.isDark = dark;
    document.documentElement.classList.toggle("dark", dark);
    this.applyPalette();
  }

  private applyPalette() {
    document.documentElement.dataset.palette = this.palette;
  }
}

export const theme = new ThemeStore();
