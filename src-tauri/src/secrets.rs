//! Stockage des clés API des serveurs.
//!
//! Les clés ne doivent jamais atterrir dans le `localStorage` de la WebView :
//! n'importe quel script injecté pourrait les lire, et elles resteraient en
//! clair sur le disque du profil. On s'appuie donc sur le trousseau de l'OS
//! (Windows Credential Manager, Keychain macOS, Secret Service Linux via
//! `keyring`). Si aucun magasin n'est disponible, les commandes renvoient une
//! erreur explicite : l'interface conserve alors la clé en mémoire pour la
//! session et prévient l'utilisateur.

use std::collections::HashMap;

use keyring::{Entry, Error as KeyringError};

/// Identifiant du service dans le trousseau (miroir de l'identifiant Tauri).
const SERVICE: &str = "com.dakindrago.to-nju";
/// Préfixe des comptes : réserve la place à d'autres secrets éventuels.
const ACCOUNT_PREFIX: &str = "server:";
/// Identifiant de serveur : UUID généré côté interface ; on borne quand même
/// pour éviter qu'un identifiant arbitraire ne pollue le trousseau.
const MAX_SERVER_ID_BYTES: usize = 128;
/// Garde-fou : une clé API reste courte (quelques centaines d'octets).
const MAX_API_KEY_BYTES: usize = 16 * 1024;
/// Borne le nombre d'entrées parcourues en une requête.
const MAX_SERVERS_PER_LOAD: usize = 500;

fn account(server_id: &str) -> Result<String, String> {
    let id = server_id.trim();
    if id.is_empty()
        || id.len() > MAX_SERVER_ID_BYTES
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
    {
        return Err("Identifiant de serveur invalide".into());
    }
    Ok(format!("{ACCOUNT_PREFIX}{id}"))
}

/// Message français à partir d'une erreur du trousseau.
fn describe(error: KeyringError) -> String {
    match error {
        KeyringError::NoEntry => "Aucune clé API enregistrée".into(),
        other => format!("Gestionnaire de clés de l'OS indisponible : {other}"),
    }
}

fn entry(server_id: &str) -> Result<Entry, String> {
    Entry::new(SERVICE, &account(server_id)?).map_err(describe)
}

/// Charge les clés API connues pour ces serveurs.
#[tauri::command]
pub async fn load_api_keys(server_ids: Vec<String>) -> Result<HashMap<String, String>, String> {
    if server_ids.len() > MAX_SERVERS_PER_LOAD {
        return Err("Trop de serveurs à interroger d'un coup.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let mut keys = HashMap::new();
        for id in server_ids {
            let store = entry(&id)?;
            match store.get_password() {
                Ok(api_key) if !api_key.is_empty() => {
                    keys.insert(id, api_key);
                }
                Ok(_) => {}
                Err(KeyringError::NoEntry) => {}
                Err(e) => return Err(describe(e)),
            }
        }
        Ok(keys)
    })
    .await
    .map_err(|e| format!("Chargement des clés API interrompu : {e}"))?
}

/// Enregistre (ou efface si vide) la clé API d'un serveur.
#[tauri::command]
pub async fn save_api_key(server_id: String, api_key: String) -> Result<(), String> {
    if api_key.len() > MAX_API_KEY_BYTES {
        return Err("Clé API trop longue.".into());
    }
    tauri::async_runtime::spawn_blocking(move || {
        let store = entry(&server_id)?;
        if api_key.trim().is_empty() {
            return match store.delete_credential() {
                Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
                Err(e) => Err(describe(e)),
            };
        }
        store.set_password(&api_key).map_err(describe)
    })
    .await
    .map_err(|e| format!("Enregistrement de la clé API interrompu : {e}"))?
}

/// Supprime la clé API d'un serveur supprimé.
#[tauri::command]
pub async fn delete_api_key(server_id: String) -> Result<(), String> {
    tauri::async_runtime::spawn_blocking(move || {
        let store = entry(&server_id)?;
        match store.delete_credential() {
            Ok(()) | Err(KeyringError::NoEntry) => Ok(()),
            Err(e) => Err(describe(e)),
        }
    })
    .await
    .map_err(|e| format!("Suppression de la clé API interrompue : {e}"))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comptes_du_trousseau() {
        assert_eq!(
            account("123e4567-e89b-12d3-a456-426614174000").unwrap(),
            "server:123e4567-e89b-12d3-a456-426614174000"
        );
        assert_eq!(account("  abc_123  ").unwrap(), "server:abc_123");
        assert!(account("").is_err());
        assert!(account("charge utile").is_err());
        assert!(account("a/b").is_err());
        assert!(account(&"a".repeat(MAX_SERVER_ID_BYTES + 1)).is_err());
    }

    #[test]
    fn messages_en_francais() {
        assert_eq!(
            describe(KeyringError::NoEntry),
            "Aucune clé API enregistrée"
        );
        assert!(describe(KeyringError::NoDefaultStore).starts_with("Gestionnaire de clés"));
    }
}
