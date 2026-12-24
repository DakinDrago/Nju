//! Chemins Windows tels qu'on les montre à l'utilisateur.
//!
//! Ce module porte aussi le dossier de données de l'application : son nom
//! est figé (`HISTORICAL_DATA_DIR_NAME`, l'ancien `identifier`
//! `com.dakindrago.to-nju`) et ne doit plus jamais suivre l'`identifier`
//! Tauri. Ainsi, changer l'`identifier` (p. ex. vers `com.dakindrago.nju`)
//! ne déplace pas `history/`, `models/` ni `batch/` et n'efface pas
//! l'historique des utilisateurs existants. Le nouveau nom arrivera dans la
//! version qui bascule l'`identifier` ; d'ici là, ce chemin est identique à
//! `app_data_dir()`.
//!
//! `canonicalize` (et ORT pour ses DLL) renvoie des chemins « verbatim »
//! préfixés `\\?\`, et `\\?\UNC\` pour les partages réseau. Ce préfixe
//! autorise les chemins de plus de 260 caractères, mais il est illisible et
//! l'Explorateur refuse de l'ouvrir : il n'a donc rien à faire dans
//! l'interface.
//!
//! Les chemins restent verbatim en interne (c'est ce qui fait fonctionner les
//! fichiers longs) ; seule la copie envoyée à l'interface est nettoyée.

use std::fs;
use std::path::{Path, PathBuf};

use tauri::{AppHandle, Manager};

/// Nom du dossier de données, figé pour survivre à un changement
/// d'`identifier` Tauri. NE PAS changer sans une migration explicite des
/// dossiers existants (voir l'en-tête du module).
pub const HISTORICAL_DATA_DIR_NAME: &str = "com.dakindrago.to-nju";

/// Dossier racine des données de l'application (`history/`, `models/`,
/// `batch/`, instantané du `localStorage`…), indépendant de l'`identifier`.
///
/// Tant que l'`identifier` vaut encore `com.dakindrago.to-nju`, c'est
/// exactement `app_data_dir()` : aucun dossier n'est déplacé.
pub fn data_dir(app: &AppHandle) -> Result<PathBuf, String> {
    let base = app.path().app_data_dir().map_err(|e| e.to_string())?;
    // `app_data_dir()` se termine par l'`identifier` ; on ne remplace que
    // ce dernier composant et on conserve le répertoire parent tel quel.
    let parent = base
        .parent()
        .ok_or_else(|| format!("Dossier de données invalide : {}", base.display()))?;
    Ok(parent.join(HISTORICAL_DATA_DIR_NAME))
}

fn storage_snapshot_path(app: &AppHandle) -> Result<PathBuf, String> {
    Ok(data_dir(app)?.join("storage-snapshot.json"))
}

/// Écriture atomique (miroir de `history::write_atomic`) : fichier
/// temporaire + `rename` sur le même volume, pour ne pas laisser un
/// instantané tronqué en cas de coupure pendant l'écriture.
fn write_atomic_snapshot(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, bytes).map_err(|e| format!("Écriture {} : {e}", tmp.display()))?;
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Remplacement de {} : {e}", path.display())
    })
}

/// Borne l'instantané écrit par l'interface : quelques clés de réglages,
/// jamais des audios ni des modèles.
const MAX_SNAPSHOT_BYTES: usize = 1024 * 1024;

/// Persiste l'instantané du `localStorage` fourni par l'interface
/// (`storage-snapshot.json` dans le dossier de données).
///
/// Préparation d'une migration d'`identifier` : le profil WebView suit
/// l'`identifier`, donc une version future restaurera cet instantané dans
/// le nouveau profil au lieu de repartir de zéro. Échec non bloquant côté
/// interface (l'application reste utilisable telle quelle).
#[tauri::command]
pub async fn save_storage_snapshot(app: AppHandle, snapshot: String) -> Result<(), String> {
    if snapshot.len() > MAX_SNAPSHOT_BYTES {
        return Err("Instantané des réglages trop volumineux.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let path = storage_snapshot_path(&app)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)
                .map_err(|e| format!("Création de {} : {e}", parent.display()))?;
        }
        write_atomic_snapshot(&path, snapshot.as_bytes())
    })
    .await
    .map_err(|e| format!("Enregistrement des réglages interrompu : {e}"))?
}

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
    fn snapshot_temporaire_dans_le_meme_dossier() {
        // Le fichier temporaire doit rester sur le même volume que la cible
        // pour que le `rename` soit atomique.
        let target = Path::new("donnees").join("storage-snapshot.json");
        let tmp = {
            let mut p = target.clone();
            p.set_extension("json.tmp");
            p
        };
        assert_eq!(tmp.parent(), target.parent());
        assert_eq!(tmp.file_name().unwrap(), "storage-snapshot.json.tmp");
    }

    #[test]
    fn laisse_un_chemin_ordinaire_intact() {
        assert_eq!(display_str("/home/anjou/src"), "/home/anjou/src");
        assert_eq!(display_str(""), "");
    }
}
