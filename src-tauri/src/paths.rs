//! Chemins Windows tels qu'on les montre à l'utilisateur.
//!
//! `canonicalize` (et ORT pour ses DLL) renvoie des chemins « verbatim »
//! préfixés `\\?\`, et `\\?\UNC\` pour les partages réseau. Ce préfixe
//! autorise les chemins de plus de 260 caractères, mais il est illisible et
//! l'Explorateur refuse de l'ouvrir : il n'a donc rien à faire dans
//! l'interface.
//!
//! Les chemins restent verbatim en interne (c'est ce qui fait fonctionner les
//! fichiers longs) ; seule la copie envoyée à l'interface est nettoyée.

use std::path::Path;

/// Préfixe verbatim d'un chemin local (`\\?\C:\...`).
const VERBATIM: &str = r"\\?\";
/// Préfixe verbatim d'un chemin réseau (`\\?\UNC\serveur\partage`).
const VERBATIM_UNC: &str = r"\\?\UNC\";

/// Chemin affichable : préfixe verbatim retiré, reste inchangé.
pub fn display(path: &Path) -> String {
    display_str(&path.to_string_lossy())
}

/// Même nettoyage sur une chaîne déjà convertie (valeur venue de SQLite).
pub fn display_str(raw: &str) -> String {
    if let Some(rest) = raw.strip_prefix(VERBATIM_UNC) {
        // `\\?\UNC\serveur\partage` → `\\serveur\partage`.
        format!(r"\\{rest}")
    } else if let Some(rest) = raw.strip_prefix(VERBATIM) {
        rest.to_string()
    } else {
        raw.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retire_le_prefixe_verbatim() {
        assert_eq!(display_str(r"\\?\B:\anjou\src"), r"B:\anjou\src");
        assert_eq!(display_str(r"B:\anjou\src"), r"B:\anjou\src");
    }

    #[test]
    fn remet_un_partage_reseau_en_forme() {
        assert_eq!(
            display_str(r"\\?\UNC\nas\partage\lot"),
            r"\\nas\partage\lot"
        );
    }

    #[test]
    fn laisse_un_chemin_ordinaire_intact() {
        assert_eq!(display_str("/home/anjou/src"), "/home/anjou/src");
        assert_eq!(display_str(""), "");
    }
}
