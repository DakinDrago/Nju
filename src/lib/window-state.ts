import { PhysicalPosition, PhysicalSize } from "@tauri-apps/api/dpi";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { persistStorageSnapshot } from "./storage-snapshot";

/** Géométrie mémorisée de la fenêtre principale (taille physique + position). */
const KEY = "nju-window-geometry";

type Geometry = { width: number; height: number; x: number; y: number };

/** Vrai dans l’application native : hors WebView Tauri, ce module est inerte. */
function inTauri(): boolean {
  return typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;
}

function read(): Geometry | null {
  try {
    const raw = localStorage.getItem(KEY);
    if (!raw) return null;
    const geo = JSON.parse(raw) as Partial<Geometry>;
    const values = [geo.width, geo.height, geo.x, geo.y];
    if (values.some((v) => typeof v !== "number" || !Number.isFinite(v))) return null;
    const { width, height } = geo as Geometry;
    // Taille absurde (écran retiré, données bricolées) : on garde la fenêtre par défaut.
    if (width < 640 || height < 400) return null;
    return geo as Geometry;
  } catch {
    return null;
  }
}

/** Applique la taille et la position du dernier lancement (sans effet au premier). */
export async function restoreWindowGeometry(): Promise<void> {
  if (!inTauri()) return;
  const geo = read();
  if (!geo) return;
  try {
    const win = getCurrentWindow();
    await win.setSize(new PhysicalSize(geo.width, geo.height));
    await win.setPosition(new PhysicalPosition(geo.x, geo.y));
  } catch {
    // Position hors écran (moniteur débranché) : la fenêtre reste centrée.
  }
}

/**
 * Mémorise la géométrie à chaque redimensionnement/déplacement (débounce de
 * 500 ms). Renvoie la fonction de nettoyage.
 */
export async function trackWindowGeometry(): Promise<() => void> {
  if (!inTauri()) return () => {};
  const win = getCurrentWindow();
  let timer: ReturnType<typeof setTimeout> | null = null;
  let disposed = false;

  const save = async () => {
    try {
      const [size, position] = await Promise.all([win.innerSize(), win.outerPosition()]);
      if (disposed) return;
      localStorage.setItem(
        KEY,
        JSON.stringify({ width: size.width, height: size.height, x: position.x, y: position.y }),
      );
      // La géométrie change souvent : `persistStorageSnapshot` est débouncé.
      persistStorageSnapshot();
    } catch {
      // Fenêtre déjà détruite : rien à enregistrer.
    }
  };

  const schedule = () => {
    if (timer) clearTimeout(timer);
    timer = setTimeout(() => {
      timer = null;
      void save();
    }, 500);
  };

  try {
    const unlisten = await Promise.all([win.onResized(schedule), win.onMoved(schedule)]);
    return () => {
      disposed = true;
      if (timer) clearTimeout(timer);
      for (const stop of unlisten) stop();
    };
  } catch {
    return () => {};
  }
}
