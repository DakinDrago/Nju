/**
 * Contenu des fenêtres « Nouveautés ».
 *
 * Ajouter une entrée en tête de tableau à chaque version publiée. Le champ
 * `version` doit correspondre exactement à la version de l'application
 * (`package.json` / `tauri.conf.json`). Les sections affichées sont celles
 * qui intéressent l'utilisateur ; les détails internes restent dans les
 * commits et les notes de release.
 *
 * Style : quelques points par version, une ligne courte par idée, sans
 * jargon. C'est ce que la plupart des gens liront — pas la peine d'en dire
 * plus.
 */
export type ChangelogSection = {
  title: string;
  items: string[];
};

export type ChangelogRelease = {
  version: string;
  /** Date ISO (AAAA-MM-JJ). */
  date: string;
  sections: ChangelogSection[];
};

export const RELEASES: ChangelogRelease[] = [
  {
    version: "0.3.1",
    date: "2026-12-01",
    sections: [
      {
        title: "Corrigé",
        items: [
          "Sur un portable à deux cartes, le calcul choisit celle qui sait accélérer.",
          "Message clair quand la carte graphique ne peut pas servir, avec le détail sur demande.",
        ],
      },
    ],
  },
  {
    version: "0.3.0",
    date: "2026-12-01",
    sections: [
      {
        title: "Ajouté",
        items: [
          "Le Labo : tout un dossier d'un coup (Paramètres → Avancé pour l'activer).",
          "Lots dans le menu de gauche, export en un clic, aussi depuis l'historique.",
          "Les gros fichiers passent directement : plus d'attente à l'import.",
          "Sept couleurs de thème, à choisir dans le menu de gauche.",
        ],
      },
      {
        title: "Corrigé",
        items: [
          "Accents identiques partout, export sans mélange de fichiers, son sans clics.",
          "La fenêtre se rouvre où tu l'avais laissée.",
        ],
      },
    ],
  },
  {
    version: "0.2.2",
    date: "2026-11-12",
    sections: [
      {
        title: "Ajouté",
        items: [
          "Fenêtre « Nouveautés », carte graphique sous Windows, mode sombre terminé.",
          "Micros branchés ou débranchés détectés tout de suite.",
        ],
      },
      {
        title: "Corrigé",
        items: [
          "Recharger l'interface ne fait plus perdre le modèle ; interrupteurs, badges et boutons restent en place.",
        ],
      },
    ],
  },
];

/** Compare deux versions numériques (`0.2.2`, `v0.2.2`, `0.3`). */
export function compareVersions(a: string, b: string): number {
  const parse = (value: string): number[] =>
    value
      .replace(/^v/i, "")
      .split(/[.+-]/)
      .map((part) => {
        const n = Number.parseInt(part, 10);
        return Number.isFinite(n) ? n : 0;
      });

  const pa = parse(a);
  const pb = parse(b);
  const length = Math.max(pa.length, pb.length);
  for (let i = 0; i < length; i++) {
    const diff = (pa[i] ?? 0) - (pb[i] ?? 0);
    if (diff !== 0) return diff;
  }
  return 0;
}

/** Versions à présenter : `lastSeen` exclu, `current` inclus, plus récentes d'abord. */
export function releasesSince(current: string, lastSeen: string | null): ChangelogRelease[] {
  return RELEASES.filter((release) => {
    if (compareVersions(release.version, current) > 0) return false;
    if (lastSeen && compareVersions(release.version, lastSeen) <= 0) return false;
    return true;
  }).sort((a, b) => compareVersions(b.version, a.version));
}

/** Entrée correspondant exactement à une version, si elle existe. */
export function releaseForVersion(version: string): ChangelogRelease | undefined {
  return RELEASES.find((release) => compareVersions(release.version, version) === 0);
}
