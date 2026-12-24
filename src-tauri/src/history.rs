//! Historique des transcriptions : stockage, correction, export du dataset (TSV)
//!
//! L'index (`history/index.json`) est réécrit de façon atomique (fichier
//! temporaire + `rename`) avec une copie de secours (`.bak`) : une coupure
//! pendant l'écriture ne peut plus rendre tout l'historique illisible.
//!
//! Les textes sont normalisés en NFC à l'écriture **et** à la lecture : les
//! anciennes entrées enregistrées en NFD (modèles produisant des lettres
//! décomposées) sont corrigées à l'affichage comme à l'export.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, State};

use crate::dataset::{self, ExportEntry, ExportOptions, ExportSummary, nfc};

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Transcription {
    pub id: String,
    pub timestamp: String,  // ISO 8601
    pub engine: String,     // ex: "local:mon-modele" ou "server:mon-serveur"
    pub audio_file: String, // chemin relatif à history/ : "audio/uuid.wav"
    pub original_text: String,
    #[serde(default)]
    pub corrected_text: String, // vide = pas encore corrigé
    pub duration_sec: f32,
    pub sample_rate: u32,
    #[serde(default)]
    pub status: TranscriptionStatus,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
#[derive(Default)]
pub enum TranscriptionStatus {
    #[default]
    Original, // texte original, pas corrigé
    Pending,   // en attente de correction
    Corrected, // corrigé par l'utilisateur
}

pub struct HistoryState {
    /// Racine `history/` (les chemins de `audio_file` sont relatifs à elle).
    base_dir: PathBuf,
    /// `history/audio/` (cible validée des lectures et écritures audio).
    audio_dir: PathBuf,
    index_path: PathBuf,
    lock: Arc<Mutex<()>>,
}

/// Normalise les textes lus (couvre les entrées NFD écrites par d'anciennes versions).
fn normalize_items(items: Vec<Transcription>) -> Vec<Transcription> {
    items
        .into_iter()
        .map(|mut t| {
            t.original_text = nfc(&t.original_text);
            t.corrected_text = nfc(&t.corrected_text);
            t
        })
        .collect()
}

/// Écrit un fichier de façon atomique : contenu dans `<nom>.tmp`, copie de
/// l'ancienne version dans `<nom>.bak`, puis `rename` (atomique sur le même
/// volume). En cas de crash, l'ancien index reste lisible.
fn write_atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let tmp = path.with_extension("json.tmp");
    let bak = path.with_extension("json.bak");
    fs::write(&tmp, bytes).map_err(|e| format!("Écriture {} : {e}", tmp.display()))?;
    if path.exists() {
        // La sauvegarde est un confort : son échec ne doit pas bloquer l'écriture.
        let _ = fs::copy(path, &bak);
    }
    fs::rename(&tmp, path).map_err(|e| {
        let _ = fs::remove_file(&tmp);
        format!("Remplacement de {} : {e}", path.display())
    })
}

/// Valide un chemin relatif fourni par l'interface (pas de `..`, pas d'absolu).
fn safe_relative(rel: &str) -> Result<PathBuf, String> {
    let path = Path::new(rel);
    if path.is_absolute() {
        return Err("Chemin audio invalide".into());
    }
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => out.push(part),
            Component::CurDir => {}
            _ => return Err("Chemin audio invalide".into()),
        }
    }
    if out.as_os_str().is_empty() {
        return Err("Chemin audio invalide".into());
    }
    Ok(out)
}

impl HistoryState {
    fn new(app: &AppHandle) -> Result<Self, String> {
        // Nom de dossier figé (voir `paths::data_dir`) : survivra à un
        // changement d'`identifier` Tauri sans déplacer l'historique.
        let base_dir = crate::paths::data_dir(app)?.join("history");
        let audio_dir = base_dir.join("audio");
        fs::create_dir_all(&audio_dir)
            .map_err(|e| format!("Impossible de créer {} : {e}", audio_dir.display()))?;
        let index_path = base_dir.join("index.json");
        if !index_path.exists() {
            write_atomic(&index_path, b"[]")?;
        }
        Ok(Self {
            base_dir,
            audio_dir,
            index_path,
            lock: Arc::new(Mutex::new(())),
        })
    }

    fn read_index_unlocked(&self) -> Result<Vec<Transcription>, String> {
        let content = match fs::read_to_string(&self.index_path) {
            Ok(content) => content,
            // Index absent (supprimé manuellement) : on repart d'un historique vide
            // plutôt que de bloquer toute nouvelle transcription.
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(e) => return Err(e.to_string()),
        };
        match serde_json::from_str(&content) {
            Ok(items) => Ok(normalize_items(items)),
            Err(e) => {
                // Index corrompu (écriture interrompue par une ancienne version) :
                // on tente la copie de secours avant d'abandonner.
                let bak = self.index_path.with_extension("json.bak");
                if let Ok(backup) = fs::read_to_string(&bak)
                    && let Ok(items) = serde_json::from_str(&backup)
                {
                    eprintln!("index.json illisible, récupération depuis index.json.bak");
                    return Ok(normalize_items(items));
                }
                Err(format!("index.json illisible : {e}"))
            }
        }
    }

    fn write_index_unlocked(&self, items: &[Transcription]) -> Result<(), String> {
        let content = serde_json::to_string_pretty(items).map_err(|e| e.to_string())?;
        write_atomic(&self.index_path, content.as_bytes())
    }

    /// Lecture cohérente de l'index (verrou pris sur toute la lecture).
    fn read_index(&self) -> Result<Vec<Transcription>, String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "Verrou historique indisponible".to_string())?;
        self.read_index_unlocked()
    }

    /// Lecture-modification-écriture atomique : le verrou couvre toute la
    /// séquence, deux commandes concurrentes ne peuvent plus perdre une entrée.
    fn with_items<T>(
        &self,
        f: impl FnOnce(&mut Vec<Transcription>) -> Result<T, String>,
    ) -> Result<T, String> {
        let _guard = self
            .lock
            .lock()
            .map_err(|_| "Verrou historique indisponible".to_string())?;
        let mut items = self.read_index_unlocked()?;
        let out = f(&mut items)?;
        self.write_index_unlocked(&items)?;
        Ok(out)
    }

    /// Chemin absolu d'un fichier audio, à partir du chemin relatif stocké.
    fn audio_path(&self, relative: &str) -> Result<PathBuf, String> {
        Ok(self.base_dir.join(safe_relative(relative)?))
    }

    /// Chemin existant garanti sous `history/audio/` (protège des liens
    /// symboliques et des chemins fournis par l'interface).
    fn existing_audio_path(&self, relative: &str) -> Result<PathBuf, String> {
        let candidate = self.audio_path(relative)?;
        let audio_root = self
            .audio_dir
            .canonicalize()
            .map_err(|e| format!("Dossier audio introuvable : {e}"))?;
        let resolved = candidate
            .canonicalize()
            .map_err(|_| "Fichier audio introuvable".to_string())?;
        if !resolved.starts_with(&audio_root) {
            return Err("Chemin audio invalide".into());
        }
        Ok(resolved)
    }
}

/// Sauvegarde une nouvelle transcription (appelée depuis l'UI après transcription)
#[tauri::command]
pub async fn save_transcription(
    state: State<'_, HistoryState>,
    audio_b64: String,
    original_text: String,
    engine: String,
    duration_sec: f32,
    sample_rate: u32,
    extension: Option<String>,
) -> Result<String, String> {
    let history = state.inner();
    let id = uuid::Uuid::new_v4().to_string();
    // Extension du fichier d'origine (opus par défaut pour les enregistrements micro)
    let ext = extension
        .unwrap_or_else(|| "opus".to_string())
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(8)
        .collect::<String>();
    let ext = if ext.is_empty() {
        "opus".to_string()
    } else {
        ext
    };
    let audio_file = format!("audio/{id}.{ext}");
    let audio_path = history.audio_path(&audio_file)?;

    let audio_bytes = STANDARD.decode(&audio_b64).map_err(|e| e.to_string())?;
    fs::write(&audio_path, audio_bytes).map_err(|e| format!("Écriture audio : {e}"))?;

    let transcription = Transcription {
        id: id.clone(),
        timestamp: chrono::Utc::now().to_rfc3339(),
        engine,
        audio_file,
        original_text: nfc(&original_text),
        corrected_text: String::new(),
        duration_sec,
        sample_rate,
        status: TranscriptionStatus::Original,
    };

    let inserted = history.with_items(|items| {
        items.insert(0, transcription); // plus récent en premier
        Ok(())
    });
    if let Err(e) = inserted {
        // Pas d'audio orphelin si l'index n'a pas pu être mis à jour.
        let _ = fs::remove_file(&audio_path);
        return Err(e);
    }

    Ok(id)
}

/// Liste l'historique (paginé)
#[tauri::command]
pub async fn list_history(
    state: State<'_, HistoryState>,
    limit: Option<usize>,
    offset: Option<usize>,
) -> Result<Vec<Transcription>, String> {
    let history = state.inner();
    let mut items = history.read_index()?;
    let offset = offset.unwrap_or(0);
    let limit = limit.unwrap_or(50);
    items.drain(..offset.min(items.len())).for_each(drop);
    items.truncate(limit);
    Ok(items)
}

/// Récupère une transcription complète (pour édition)
#[tauri::command]
pub async fn get_transcription(
    state: State<'_, HistoryState>,
    id: String,
) -> Result<Option<Transcription>, String> {
    let history = state.inner();
    let items = history.read_index()?;
    Ok(items.into_iter().find(|t| t.id == id))
}

/// Met à jour le texte corrigé
#[tauri::command]
pub async fn update_transcription(
    state: State<'_, HistoryState>,
    id: String,
    corrected_text: String,
) -> Result<(), String> {
    let history = state.inner();
    history.with_items(|items| {
        let t = items
            .iter_mut()
            .find(|t| t.id == id)
            .ok_or_else(|| "Transcription non trouvée".to_string())?;
        t.corrected_text = nfc(&corrected_text);
        t.status = if t.corrected_text.trim().is_empty() {
            TranscriptionStatus::Pending
        } else {
            TranscriptionStatus::Corrected
        };
        Ok(())
    })
}

/// Supprime une transcription (audio + index)
#[tauri::command]
pub async fn delete_transcription(
    state: State<'_, HistoryState>,
    id: String,
) -> Result<(), String> {
    let history = state.inner();
    // L'index est mis à jour d'abord : si la suppression du fichier échoue,
    // l'entrée ne reste pas dans l'historique avec un audio fantôme.
    let removed = history.with_items(|items| {
        let pos = items
            .iter()
            .position(|t| t.id == id)
            .ok_or_else(|| "Transcription non trouvée".to_string())?;
        Ok(items.remove(pos))
    })?;
    if let Ok(path) = history.audio_path(&removed.audio_file)
        && let Err(e) = fs::remove_file(&path)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        eprintln!("Suppression audio impossible ({}): {e}", path.display());
    }
    Ok(())
}

/// Exporte le dataset (TSV + copie des audios) via le module partagé.
///
/// `language` / `speaker` : valeurs réglables dans Paramètres (défauts : "fmp" /
/// "speaker_001"). `corrected_only` : n'exporter que les transcriptions corrigées.
#[tauri::command]
pub async fn export_dataset_tsv(
    state: State<'_, HistoryState>,
    output_dir: String,
    corrected_only: Option<bool>,
    language: Option<String>,
    speaker: Option<String>,
) -> Result<ExportSummary, String> {
    let history = state.inner();
    let items = history.read_index()?;

    let corrected_only = corrected_only.unwrap_or(true);
    let opts = ExportOptions {
        language: language.unwrap_or_default(),
        speaker: speaker.unwrap_or_default(),
        copy_audio: true,
    };

    let entries: Vec<ExportEntry> = items
        .into_iter()
        .filter(|t| !corrected_only || t.status == TranscriptionStatus::Corrected)
        .map(|t| {
            let text = if t.corrected_text.trim().is_empty() {
                t.original_text.clone()
            } else {
                t.corrected_text.clone()
            };
            // `existing_audio_path` confine le chemin à `history/audio/` : un lien
            // symbolique sortant n'est jamais copié. En cas d'échec (fichier
            // absent), le chemin reste inexistant et l'export le compte comme
            // manquant au lieu d'échouer entièrement.
            let audio_path = history
                .existing_audio_path(&t.audio_file)
                .unwrap_or_else(|_| history.base_dir.join("audio").join("__absent__"));
            ExportEntry {
                audio_path,
                text,
                duration_sec: t.duration_sec,
            }
        })
        .collect();

    if entries.is_empty() {
        return Err("Aucune transcription à exporter".into());
    }

    dataset::export_dataset(Path::new(&output_dir), "export", &entries, &opts)
}

/// Initialise l'état historique (appelé au démarrage)
pub fn init_history(app: &AppHandle) -> Result<HistoryState, String> {
    HistoryState::new(app)
}

/// Lit un fichier audio et le retourne en base64 (pour lecture dans le navigateur)
#[tauri::command]
pub async fn read_audio_file(
    state: State<'_, HistoryState>,
    audio_file: String,
) -> Result<String, String> {
    let history = state.inner();
    // `existing_audio_path` refuse les chemins absolus, les `..` et les liens
    // qui sortiraient de `history/audio/`.
    let audio_path = history.existing_audio_path(&audio_file)?;
    let bytes = fs::read(audio_path).map_err(|e| e.to_string())?;
    Ok(STANDARD.encode(bytes))
}
