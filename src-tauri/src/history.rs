//! Historique des transcriptions : stockage, correction, export MMS-1B-all (TSV)
//!
//! L'index (`history/index.json`) est réécrit de façon atomique (fichier
//! temporaire + `rename`) avec une copie de secours (`.bak`) : une coupure
//! pendant l'écriture ne peut plus rendre tout l'historique illisible.

use std::fs;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Manager, State};

const SPEAKER_ID: &str = "speaker_001";
const LANGUAGE: &str = "fmp";

#[derive(Debug, Serialize, Deserialize, Clone)]
pub struct Transcription {
    pub id: String,
    pub timestamp: String,  // ISO 8601
    pub engine: String,     // ex: "local:mms-fmp" ou "server:mon-serveur"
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
pub enum TranscriptionStatus {
    Original,  // texte original, pas corrigé
    Pending,   // en attente de correction
    Corrected, // corrigé par l'utilisateur
}

impl Default for TranscriptionStatus {
    fn default() -> Self {
        TranscriptionStatus::Original
    }
}

pub struct HistoryState {
    /// Racine `history/` (les chemins de `audio_file` sont relatifs à elle).
    base_dir: PathBuf,
    /// `history/audio/` (cible validée des lectures et écritures audio).
    audio_dir: PathBuf,
    index_path: PathBuf,
    lock: Arc<Mutex<()>>,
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
        let base_dir = app
            .path()
            .app_data_dir()
            .map_err(|e| e.to_string())?
            .join("history");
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
            Ok(items) => Ok(items),
            Err(e) => {
                // Index corrompu (écriture interrompue par une ancienne version) :
                // on tente la copie de secours avant d'abandonner.
                let bak = self.index_path.with_extension("json.bak");
                if let Ok(backup) = fs::read_to_string(&bak) {
                    if let Ok(items) = serde_json::from_str(&backup) {
                        eprintln!("index.json illisible, récupération depuis index.json.bak");
                        return Ok(items);
                    }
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
        original_text,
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
        t.corrected_text = corrected_text.clone();
        t.status = if corrected_text.trim().is_empty() {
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
    if let Ok(path) = history.audio_path(&removed.audio_file) {
        if let Err(e) = fs::remove_file(&path) {
            if e.kind() != std::io::ErrorKind::NotFound {
                eprintln!("Suppression audio impossible ({}): {e}", path.display());
            }
        }
    }
    Ok(())
}

/// Neutralise les caractères qui casseraient un champ TSV.
fn tsv_field(value: &str) -> String {
    value
        .chars()
        .filter(|c| !matches!(c, '\t' | '\n' | '\r'))
        .collect::<String>()
        .trim()
        .to_string()
}

/// Exporte au format MMS-1B-all (TSV) + copie les audios.
/// `language` / `speaker` : valeurs réglables dans Paramètres (défauts : "fmp" / "speaker_001").
#[tauri::command]
pub async fn export_mms_tsv(
    state: State<'_, HistoryState>,
    output_dir: String,
    corrected_only: Option<bool>,
    language: Option<String>,
    speaker: Option<String>,
) -> Result<String, String> {
    let history = state.inner();
    let items = history.read_index()?;

    let corrected_only = corrected_only.unwrap_or(true);
    let language = language
        .as_deref()
        .map(tsv_field)
        .filter(|l| !l.is_empty())
        .unwrap_or_else(|| LANGUAGE.to_string());
    let speaker = speaker
        .as_deref()
        .map(tsv_field)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| SPEAKER_ID.to_string());

    let selected: Vec<_> = items
        .into_iter()
        .filter(|t| !corrected_only || t.status == TranscriptionStatus::Corrected)
        .collect();

    if selected.is_empty() {
        return Err("Aucune transcription à exporter".into());
    }

    let out_base = PathBuf::from(&output_dir);
    let export_dir = out_base.join(format!(
        "export_mms_{}",
        chrono::Utc::now().format("%Y-%m-%d_%H-%M-%S")
    ));
    let audio_out_dir = export_dir.join("audio");
    fs::create_dir_all(&audio_out_dir).map_err(|e| e.to_string())?;

    // Copie les fichiers audio et ne garde que les entrées réellement exportables :
    // une ligne TSV sans fichier audio casserait le dataset.
    let mut exported: Vec<(&Transcription, String)> = Vec::new();
    let mut missing = 0usize;
    for t in &selected {
        let src = match history.audio_path(&t.audio_file) {
            Ok(p) if p.is_file() => p,
            _ => {
                missing += 1;
                continue;
            }
        };
        let Some(name) = src.file_name() else {
            missing += 1;
            continue;
        };
        fs::copy(&src, audio_out_dir.join(name))
            .map_err(|e| format!("Copie audio {} : {e}", t.id))?;
        // Le TSV référence les fichiers depuis la racine de l'export.
        exported.push((t, format!("audio/{}", name.to_string_lossy())));
    }

    if exported.is_empty() {
        return Err(
            "Aucun fichier audio disponible pour l'export (les enregistrements ont peut-être été supprimés)"
                .into(),
        );
    }
    if missing > 0 {
        eprintln!("{missing} entrée(s) ignorée(s) : fichier audio manquant dans l'historique");
    }

    // Génère le TSV
    let tsv_path = export_dir.join("dataset.tsv");
    let mut tsv_content = String::from("path\ttext\tlanguage\tspeaker_id\tduration\n");
    for (t, relative_path) in &exported {
        let text =
            if t.status == TranscriptionStatus::Corrected && !t.corrected_text.trim().is_empty() {
                &t.corrected_text
            } else {
                &t.original_text
            };
        let text_escaped = tsv_field(text);
        tsv_content.push_str(&format!(
            "{}\t{}\t{}\t{}\t{:.3}\n",
            relative_path, text_escaped, language, speaker, t.duration_sec
        ));
    }
    fs::write(&tsv_path, tsv_content).map_err(|e| e.to_string())?;

    // README
    let total_duration: f32 = exported.iter().map(|(t, _)| t.duration_sec).sum();
    let readme = format!(
        r#"# Export MMS-1B-all - {}

- Échantillons : {}
- Durée totale : {:.1}s ({:.1} min)
- Langue : {}
- Locuteur : {}
- Filtre : {}

Généré le {} par Njū'
"#,
        export_dir
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| "export".to_string()),
        exported.len(),
        total_duration,
        total_duration / 60.0,
        language,
        speaker,
        if corrected_only {
            "corrigées uniquement"
        } else {
            "toutes"
        },
        chrono::Utc::now().format("%Y-%m-%d %H:%M:%S UTC")
    );
    fs::write(export_dir.join("README.md"), readme).map_err(|e| e.to_string())?;

    Ok(export_dir.display().to_string())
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
