//! Mode Labo : lots de fichiers audio transcrits en série, stockés dans une base
//! SQLite dédiée (séparée de `history/`).
//!
//! La base vit dans `<données de l'appli>/batch/batch.db`. Elle est ouverte
//! PARESSEUSEMENT, au premier appel `batch_*` : en mode normal, le démarrage ne
//! paie ni dossier, ni connexion, ni scan.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use rusqlite::{Connection, OptionalExtension, params, params_from_iter, types::Value};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, State};

use crate::audio_import;
use crate::dataset::{self, ExportEntry, ExportOptions, ExportSummary, nfc};
use crate::local::{self, LocalState};

/// Extensions audio acceptées par le scan.
const AUDIO_EXTENSIONS: [&str; 9] = [
    "wav", "mp3", "ogg", "opus", "webm", "m4a", "flac", "aiff", "mp4",
];
/// Profondeur maximale du scan récursif (protège des arborescences piégées).
const MAX_DEPTH: u32 = 32;
/// Taille maximale d'un audio lu par le Labo (garde anti-OOM, partagée avec
/// le décodeur natif).
const MAX_AUDIO_BYTES: u64 = audio_import::MAX_AUDIO_BYTES;
/// Version du schéma, suivie par `PRAGMA user_version`.
/// v1 : lots et items. v2 : `claimed_at` (réservation d'un item par une file).
const SCHEMA_VERSION: i64 = 2;
/// Durée de vie d'une réservation d'item : au-delà, on considère que le
/// processus qui l'avait prise a disparu et le fichier redevient prenable.
const CLAIM_TTL_SECS: i64 = 15 * 60;

const SCHEMA: &str = r#"
CREATE TABLE IF NOT EXISTS jobs (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    source_dir TEXT NOT NULL,
    recursive INTEGER NOT NULL DEFAULT 1,
    engine_id TEXT NOT NULL DEFAULT '',
    language TEXT NOT NULL DEFAULT 'fmp',
    speaker TEXT NOT NULL DEFAULT 'speaker_001',
    created_at TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS items (
    id TEXT PRIMARY KEY,
    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
    source_path TEXT NOT NULL,
    relative_path TEXT NOT NULL,
    file_name TEXT NOT NULL,
    size_bytes INTEGER NOT NULL DEFAULT 0,
    duration_sec REAL,
    sample_rate INTEGER,
    original_text TEXT NOT NULL DEFAULT '',
    corrected_text TEXT NOT NULL DEFAULT '',
    status TEXT NOT NULL DEFAULT 'pending',
    error TEXT,
    updated_at TEXT,
    claimed_at TEXT,
    UNIQUE(job_id, source_path)
);
CREATE INDEX IF NOT EXISTS idx_items_job_status ON items(job_id, status);
"#;

/// Colonnes d'un item, dans l'ordre attendu par `row_to_item`.
const ITEM_COLUMNS: &str = "id, job_id, source_path, relative_path, file_name, size_bytes, \
duration_sec, sample_rate, original_text, corrected_text, status, error, updated_at";

/// Nom de la collation SQLite « naturelle », enregistrée sur la connexion.
const NATURAL_COLLATION: &str = "NATURAL";

/// Ordre naturel et stable des items, partagé par l'affichage, la file
/// d'attente et l'export. `relative_path` puis `id` départagent les égalités du
/// comparateur, pour que la pagination `LIMIT/OFFSET` reste déterministe.
/// Le nom de collation est entre guillemets : `NATURAL` est aussi un mot-clé SQL.
const ITEM_ORDER: &str = r#"relative_path COLLATE "NATURAL", relative_path, id"#;

/// Connexion SQLite ouverte à la demande.
pub struct BatchState {
    db_path: PathBuf,
    conn: Mutex<Option<Connection>>,
}

impl BatchState {
    /// Prépare le chemin de la base (aucune ouverture, aucun dossier créé ici).
    pub fn new(app: &AppHandle) -> Result<Self, String> {
        // Nom de dossier figé (voir `paths::data_dir`) : survivra à un
        // changement d'`identifier` Tauri sans déplacer la base du Labo.
        let dir = crate::paths::data_dir(app)?.join("batch");
        Ok(Self {
            db_path: dir.join("batch.db"),
            conn: Mutex::new(None),
        })
    }

    fn with_conn<T>(&self, f: impl FnOnce(&Connection) -> Result<T, String>) -> Result<T, String> {
        // Un panic (tâche bloquante) empoisonne le mutex : on récupère quand
        // même la connexion, sinon le Labo resterait inutilisable jusqu'au
        // redémarrage alors que SQLite est intact.
        let mut guard = self
            .conn
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if guard.is_none() {
            *guard = Some(open_db(&self.db_path)?);
        }
        match guard.as_ref() {
            Some(conn) => f(conn),
            None => Err("connexion du Labo non initialisée".to_string()),
        }
    }
}

// ---------------------------------------------------------------------------
// Tri « naturel » des noms de fichiers
// ---------------------------------------------------------------------------

/// Compare deux chemins « naturellement » : d'abord le nom sans extension, puis
/// l'extension. Les suites de chiffres sont comparées par valeur (`2` < `10`)
/// et le reste sans tenir compte de la casse ASCII (même règle que
/// `COLLATE NOCASE`).
///
/// Comparer le nom avant l'extension place `resu1.Audio.opus` avant
/// `resu1.Audio 1.opus` (le nom « nu » d'abord, puis les variantes numérotées).
/// Les chaînes identiques à la casse près sont à égalité : les requêtes
/// ajoutent `relative_path` puis `id` pour rester stables.
fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (stem_a, ext_a) = split_extension(a);
    let (stem_b, ext_b) = split_extension(b);
    natural_part_cmp(stem_a, stem_b).then_with(|| natural_part_cmp(ext_a, ext_b))
}

/// Découpe un chemin à sa dernière extension (`a/b.c.opus` → `a/b.c` + `.opus`),
/// sans toucher aux points d'un dossier parent.
fn split_extension(path: &str) -> (&str, &str) {
    let name_start = path.rfind(['/', '\\']).map_or(0, |i| i + 1);
    match path[name_start..].rfind('.') {
        Some(dot) => path.split_at(name_start + dot),
        None => (path, ""),
    }
}

/// Comparaison caractère à caractère, chiffres par valeur.
fn natural_part_cmp(a: &str, b: &str) -> Ordering {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let (mut ia, mut ib) = (0usize, 0usize);
    while ia < a.len() && ib < b.len() {
        if a[ia].is_ascii_digit() && b[ib].is_ascii_digit() {
            let (start_a, start_b) = (ia, ib);
            while ia < a.len() && a[ia].is_ascii_digit() {
                ia += 1;
            }
            while ib < b.len() && b[ib].is_ascii_digit() {
                ib += 1;
            }
            let na = trim_leading_zeros(&a[start_a..ia]);
            let nb = trim_leading_zeros(&b[start_b..ib]);
            // Plus de chiffres significatifs = plus grand, sinon comparaison
            // textuelle de même longueur (équivalente à la valeur numérique).
            // À valeur égale, `7` passe avant `07` puis `007`.
            let ord = na
                .len()
                .cmp(&nb.len())
                .then_with(|| na.cmp(nb))
                .then_with(|| (ia - start_a).cmp(&(ib - start_b)));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            let ord = a[ia].to_ascii_lowercase().cmp(&b[ib].to_ascii_lowercase());
            if ord != Ordering::Equal {
                return ord;
            }
            ia += 1;
            ib += 1;
        }
    }
    // Plus rien à comparer d'un côté : la chaîne la plus longue passe après.
    match (ia == a.len(), ib == b.len()) {
        (true, true) => Ordering::Equal,
        (true, false) => Ordering::Less,
        (false, _) => Ordering::Greater,
    }
}

/// Retire les zéros de tête d'une suite de chiffres (`007` → `7`), en gardant
/// au moins un caractère pour une suite entièrement nulle.
fn trim_leading_zeros(digits: &[u8]) -> &[u8] {
    let start = digits
        .iter()
        .position(|d| *d != b'0')
        .unwrap_or(digits.len() - 1);
    &digits[start..]
}

// ---------------------------------------------------------------------------
// Types échangés avec l'interface (camelCase)
// ---------------------------------------------------------------------------

/// Un lot, avec ses compteurs par statut (listes et en-tête du Labo).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JobSummary {
    pub id: String,
    pub name: String,
    pub source_dir: String,
    pub recursive: bool,
    pub engine_id: String,
    pub language: String,
    pub speaker: String,
    pub created_at: String,
    pub total: u32,
    pub pending: u32,
    pub original: u32,
    pub corrected: u32,
    pub failed: u32,
}

/// Détail d'un lot : mêmes champs que le résumé (les compteurs y sont déjà).
pub type JobDetail = JobSummary;

/// Un fichier du lot et son état de transcription/correction.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub id: String,
    pub job_id: String,
    pub source_path: String,
    pub relative_path: String,
    pub file_name: String,
    pub size_bytes: i64,
    pub duration_sec: Option<f32>,
    pub sample_rate: Option<u32>,
    pub original_text: String,
    pub corrected_text: String,
    /// `pending` | `original` | `corrected` | `failed`
    pub status: String,
    pub error: Option<String>,
    pub updated_at: Option<String>,
}

/// Compteurs par statut, dans le périmètre courant (lot + recherche).
#[derive(Debug, Clone, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StatusCounts {
    pub pending: u32,
    pub original: u32,
    pub corrected: u32,
    pub failed: u32,
    pub total: u32,
}

/// Une page de la file, avec le total du filtre courant.
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ItemPage {
    pub items: Vec<Item>,
    pub total: u32,
    /// Compteurs des onglets, calculés avec la recherche mais sans le filtre
    /// de statut : les onglets restent justes quand on cherche un mot.
    pub counts: StatusCounts,
}

/// Résultat d'un scan (création ou ajout de fichiers).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ScanSummary {
    pub added: u32,
    /// Éléments en attente dont le fichier a disparu (passés en échec).
    pub missing: u32,
    pub total: u32,
}

/// Résultat d'une transcription locale faite par le Labo (décodage natif).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchTranscript {
    pub text: String,
    pub duration_sec: f32,
}

/// Avancement d'un export (émis pendant la copie des audios).
#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExportProgress {
    pub done: usize,
    pub total: usize,
}

/// Options d'export d'un lot.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BatchExportOptions {
    pub language: String,
    pub speaker: String,
    pub copy_audio: bool,
    /// Inclure aussi les transcriptions non corrigées (défaut : corrigées seules).
    #[serde(default)]
    pub include_original: bool,
}

// ---------------------------------------------------------------------------
// Ouverture et schéma
// ---------------------------------------------------------------------------

fn open_db(path: &Path) -> Result<Connection, String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| format!("Dossier du Labo : {e}"))?;
    }
    let conn = Connection::open(path).map_err(|e| format!("Ouverture de la base du Labo : {e}"))?;
    // Tri naturel des fichiers : `2` avant `10` (voir `ITEM_ORDER`).
    conn.create_collation(NATURAL_COLLATION, natural_cmp)
        .map_err(|e| format!("Collation du Labo : {e}"))?;
    conn.pragma_update(None, "journal_mode", "WAL")
        .map_err(|e| format!("WAL : {e}"))?;
    conn.pragma_update(None, "foreign_keys", "ON")
        .map_err(|e| format!("Clés étrangères : {e}"))?;
    conn.pragma_update(None, "synchronous", "NORMAL")
        .map_err(|e| format!("Synchronisation : {e}"))?;
    let version: i64 = conn
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|e| e.to_string())?;
    if version < SCHEMA_VERSION {
        conn.execute_batch(SCHEMA)
            .map_err(|e| format!("Création du schéma du Labo : {e}"))?;
        // Bases créées en v1 (déjà installées) : le schéma ci-dessus ne fait
        // que des `CREATE ... IF NOT EXISTS`, la colonne doit être ajoutée.
        if version == 1 {
            conn.execute("ALTER TABLE items ADD COLUMN claimed_at TEXT", [])
                .map_err(|e| format!("Migration du schéma du Labo : {e}"))?;
        }
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)
            .map_err(|e| e.to_string())?;
    }
    Ok(conn)
}

// ---------------------------------------------------------------------------
// Scan du dossier source
// ---------------------------------------------------------------------------

fn is_audio_file(path: &Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .map(|e| AUDIO_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or(false)
}

/// Liste les fichiers audio sous `root` : récursif (profondeur bornée), sans
/// suivre les liens symboliques.
fn scan_audio(root: &Path, recursive: bool) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut stack = vec![(root.to_path_buf(), 0u32)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else {
                continue;
            };
            if meta.file_type().is_symlink() {
                continue;
            }
            if meta.is_dir() {
                if recursive && depth < MAX_DEPTH {
                    stack.push((path, depth + 1));
                }
            } else if meta.is_file() && is_audio_file(&path) {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// Insère les fichiers du dossier dans le lot : `UNIQUE(job_id, source_path)`
/// rend l'opération rejouable sans doublon (reprise après crash).
fn insert_items(
    conn: &Connection,
    job_id: &str,
    root: &Path,
    recursive: bool,
) -> Result<u32, String> {
    let files = scan_audio(root, recursive);
    let now = chrono::Utc::now().to_rfc3339();
    let tx = conn
        .unchecked_transaction()
        .map_err(|e| format!("Transaction du Labo : {e}"))?;
    let mut added = 0u32;
    {
        let mut stmt = tx
            .prepare(
                "INSERT OR IGNORE INTO items (id, job_id, source_path, relative_path, file_name, size_bytes, updated_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            )
            .map_err(|e| e.to_string())?;
        for path in files {
            let relative = path
                .strip_prefix(root)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            let file_name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(0) as i64;
            let changed = stmt
                .execute(params![
                    uuid::Uuid::new_v4().to_string(),
                    job_id,
                    path.to_string_lossy(),
                    relative,
                    file_name,
                    size,
                    now,
                ])
                .map_err(|e| format!("Ajout du fichier {} : {e}", path.display()))?;
            if changed > 0 {
                added += 1;
            }
        }
    }
    tx.commit().map_err(|e| e.to_string())?;
    Ok(added)
}

/// Passe en échec les éléments encore en attente dont le fichier a disparu.
/// Les éléments déjà transcrits sont laissés tels quels : leur texte reste
/// exploitable et l'export signale l'audio manquant.
fn mark_missing(conn: &Connection, job_id: &str) -> Result<u32, String> {
    let now = chrono::Utc::now().to_rfc3339();
    let mut select = conn
        .prepare("SELECT id, source_path FROM items WHERE job_id = ?1 AND status = 'pending'")
        .map_err(|e| e.to_string())?;
    let rows = select
        .query_map(params![job_id], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .map_err(|e| e.to_string())?;
    let mut missing = 0u32;
    {
        let mut update = conn
            .prepare(
                "UPDATE items SET status = 'failed', error = ?2, updated_at = ?3 WHERE id = ?1",
            )
            .map_err(|e| e.to_string())?;
        for row in rows {
            let (id, path) = row.map_err(|e| e.to_string())?;
            if Path::new(&path).is_file() {
                continue;
            }
            update
                .execute(params![id, "Fichier introuvable au dernier scan", now])
                .map_err(|e| e.to_string())?;
            missing += 1;
        }
    }
    Ok(missing)
}

fn count_items(conn: &Connection, job_id: &str) -> Result<u32, String> {
    conn.query_row(
        "SELECT COUNT(*) FROM items WHERE job_id = ?1",
        params![job_id],
        |row| row.get::<_, i64>(0),
    )
    .map(|n| n as u32)
    .map_err(|e| e.to_string())
}

// ---------------------------------------------------------------------------
// Requêtes
// ---------------------------------------------------------------------------

/// Filtre de statut → fragment SQL. Toute valeur inconnue = tous les items.
fn filter_clause(filter: &str) -> &'static str {
    match filter {
        "pending" => " AND status = 'pending'",
        "original" => " AND status = 'original'",
        "corrected" => " AND status = 'corrected'",
        "failed" => " AND status = 'failed'",
        "todo" => " AND status IN ('pending', 'failed')",
        _ => "",
    }
}

/// Échappe `%`, `_` et `\` pour un `LIKE ... ESCAPE '\'`.
fn like_pattern(search: &str) -> String {
    let mut out = String::with_capacity(search.len() + 2);
    out.push('%');
    for c in search.chars() {
        match c {
            '%' => out.push_str("\\%"),
            '_' => out.push_str("\\_"),
            '\\' => out.push_str("\\\\"),
            c => out.push(c),
        }
    }
    out.push('%');
    out
}

fn row_to_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<Item> {
    Ok(Item {
        id: row.get(0)?,
        job_id: row.get(1)?,
        source_path: row.get(2)?,
        relative_path: row.get(3)?,
        file_name: row.get(4)?,
        size_bytes: row.get(5)?,
        duration_sec: row.get::<_, Option<f64>>(6)?.map(|v| v as f32),
        sample_rate: row.get::<_, Option<i64>>(7)?.map(|v| v as u32),
        original_text: row.get(8)?,
        corrected_text: row.get(9)?,
        status: row.get(10)?,
        error: row.get(11)?,
        updated_at: row.get(12)?,
    })
}

const JOB_SELECT: &str = "SELECT j.id, j.name, j.source_dir, j.recursive, j.engine_id, j.language, \
     j.speaker, j.created_at, \
     COALESCE(COUNT(i.id), 0), \
     COALESCE(SUM(CASE WHEN i.status = 'pending' THEN 1 ELSE 0 END), 0), \
     COALESCE(SUM(CASE WHEN i.status = 'original' THEN 1 ELSE 0 END), 0), \
     COALESCE(SUM(CASE WHEN i.status = 'corrected' THEN 1 ELSE 0 END), 0), \
     COALESCE(SUM(CASE WHEN i.status = 'failed' THEN 1 ELSE 0 END), 0) \
     FROM jobs j LEFT JOIN items i ON i.job_id = j.id";

fn row_to_job(row: &rusqlite::Row<'_>) -> rusqlite::Result<JobSummary> {
    Ok(JobSummary {
        id: row.get(0)?,
        name: row.get(1)?,
        // Chemin « verbatim » (préfixe \\?\) retiré : illisible et inouvrable
        // depuis l'interface. Le stockage, lui, reste verbatim.
        source_dir: crate::paths::display_str(&row.get::<_, String>(2)?),
        recursive: row.get(3)?,
        engine_id: row.get(4)?,
        language: row.get(5)?,
        speaker: row.get(6)?,
        created_at: row.get(7)?,
        total: row.get::<_, i64>(8)? as u32,
        pending: row.get::<_, i64>(9)? as u32,
        original: row.get::<_, i64>(10)? as u32,
        corrected: row.get::<_, i64>(11)? as u32,
        failed: row.get::<_, i64>(12)? as u32,
    })
}

fn job_summary(conn: &Connection, job_id: &str) -> Result<Option<JobSummary>, String> {
    let sql = format!("{JOB_SELECT} WHERE j.id = ?1 GROUP BY j.id");
    conn.query_row(&sql, params![job_id], row_to_job)
        .optional()
        .map_err(|e| e.to_string())
}

fn job_source_dir(conn: &Connection, job_id: &str) -> Result<String, String> {
    conn.query_row(
        "SELECT source_dir FROM jobs WHERE id = ?1",
        params![job_id],
        |row| row.get::<_, String>(0),
    )
    .map_err(|_| "Lot introuvable".to_string())
}

/// Résout et confine un chemin audio sous le dossier du lot, sans limite de
/// taille : le décodage natif lit le fichier en flux (pas de copie en mémoire).
fn resolve_audio_path(source_dir: &str, source_path: &str) -> Result<PathBuf, String> {
    let root = Path::new(source_dir)
        .canonicalize()
        .map_err(|_| "Dossier source introuvable".to_string())?;
    let file = Path::new(source_path)
        .canonicalize()
        .map_err(|_| "Fichier audio introuvable".to_string())?;
    if !file.starts_with(&root) {
        return Err("Chemin audio hors du dossier du lot".into());
    }
    if !file.is_file() {
        return Err("Fichier audio introuvable".to_string());
    }
    Ok(file)
}

/// Comme `resolve_audio_path`, avec la limite de taille imposée par l'IPC
/// (`batch_read_item_audio` renvoie tout le fichier à la WebView).
fn resolve_audio(source_dir: &str, source_path: &str) -> Result<PathBuf, String> {
    let file = resolve_audio_path(source_dir, source_path)?;
    let len = fs::metadata(&file).map_err(|e| e.to_string())?.len();
    if len > MAX_AUDIO_BYTES {
        return Err("Fichier audio trop volumineux pour la WebView (max 512 Mo)".into());
    }
    Ok(file)
}

// ---------------------------------------------------------------------------
// Commandes Tauri
// ---------------------------------------------------------------------------

#[tauri::command]
pub async fn batch_list_jobs(state: State<'_, Arc<BatchState>>) -> Result<Vec<JobSummary>, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        st.with_conn(|conn| {
            let sql = format!("{JOB_SELECT} GROUP BY j.id ORDER BY j.created_at DESC");
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt.query_map([], row_to_job).map_err(|e| e.to_string())?;
            rows.collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|e| e.to_string())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn batch_create_job(
    state: State<'_, Arc<BatchState>>,
    source_dir: String,
    recursive: bool,
    engine_id: String,
    language: String,
    speaker: String,
    name: String,
) -> Result<JobSummary, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let root = Path::new(&source_dir)
            .canonicalize()
            .map_err(|e| format!("Dossier source introuvable : {e}"))?;
        if !root.is_dir() {
            return Err("Le dossier source n'est pas un dossier".to_string());
        }
        let id = uuid::Uuid::new_v4().to_string();
        let created = chrono::Utc::now().to_rfc3339();
        let label = if name.trim().is_empty() {
            root.file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "Lot".to_string())
        } else {
            name.trim().to_string()
        };
        let language = if language.trim().is_empty() {
            "fmp".to_string()
        } else {
            language.trim().to_string()
        };
        let speaker = if speaker.trim().is_empty() {
            "speaker_001".to_string()
        } else {
            speaker.trim().to_string()
        };
        st.with_conn(|conn| {
            conn.execute(
                "INSERT INTO jobs (id, name, source_dir, recursive, engine_id, language, speaker, created_at) \
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    id,
                    label,
                    root.to_string_lossy(),
                    recursive,
                    engine_id,
                    language,
                    speaker,
                    created,
                ],
            )
            .map_err(|e| format!("Création du lot : {e}"))?;
            insert_items(conn, &id, &root, recursive)?;
            job_summary(conn, &id)?.ok_or_else(|| "Lot introuvable après création".to_string())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn batch_rescan_job(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
) -> Result<ScanSummary, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        st.with_conn(|conn| {
            let (source_dir, recursive) = conn
                .query_row(
                    "SELECT source_dir, recursive FROM jobs WHERE id = ?1",
                    params![job_id],
                    |row| Ok((row.get::<_, String>(0)?, row.get::<_, bool>(1)?)),
                )
                .map_err(|_| "Lot introuvable".to_string())?;
            let root = Path::new(&source_dir)
                .canonicalize()
                .map_err(|e| format!("Dossier source introuvable : {e}"))?;
            let added = insert_items(conn, &job_id, &root, recursive)?;
            let missing = mark_missing(conn, &job_id)?;
            Ok(ScanSummary {
                added,
                missing,
                total: count_items(conn, &job_id)?,
            })
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn batch_get_job(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
) -> Result<JobDetail, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        st.with_conn(|conn| {
            job_summary(conn, &job_id)?.ok_or_else(|| "Lot introuvable".to_string())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn batch_list_items(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
    filter: String,
    search: Option<String>,
    offset: Option<u32>,
    limit: Option<u32>,
) -> Result<ItemPage, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let offset = offset.unwrap_or(0);
        let limit = limit.unwrap_or(100).clamp(1, 500);
        let search = search.unwrap_or_default().trim().to_string();
        st.with_conn(|conn| {
            // `scope` = lot + recherche (servira aussi aux compteurs), `filters`
            // y ajoute le statut demandé.
            let mut scope = String::from(" WHERE job_id = ?");
            let mut values: Vec<Value> = vec![Value::Text(job_id.clone())];
            if !search.is_empty() {
                scope.push_str(
                    " AND (file_name LIKE ? ESCAPE '\\' OR relative_path LIKE ? ESCAPE '\\' \
                     OR original_text LIKE ? ESCAPE '\\' OR corrected_text LIKE ? ESCAPE '\\')",
                );
                let pattern = like_pattern(&search);
                for _ in 0..4 {
                    values.push(Value::Text(pattern.clone()));
                }
            }
            let filters = format!("{scope}{}", filter_clause(&filter));
            let total: i64 = conn
                .query_row(
                    &format!("SELECT COUNT(*) FROM items{filters}"),
                    params_from_iter(values.clone()),
                    |row| row.get(0),
                )
                .map_err(|e| e.to_string())?;
            let mut counts = StatusCounts::default();
            {
                let mut stmt = conn
                    .prepare(&format!(
                        "SELECT status, COUNT(*) FROM items{scope} GROUP BY status"
                    ))
                    .map_err(|e| e.to_string())?;
                let rows = stmt
                    .query_map(params_from_iter(values.clone()), |row| {
                        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
                    })
                    .map_err(|e| e.to_string())?;
                for row in rows {
                    let (status, count) = row.map_err(|e| e.to_string())?;
                    let count = count as u32;
                    counts.total += count;
                    match status.as_str() {
                        "pending" => counts.pending = count,
                        "original" => counts.original = count,
                        "corrected" => counts.corrected = count,
                        "failed" => counts.failed = count,
                        _ => {}
                    }
                }
            }
            let sql = format!(
                "SELECT {ITEM_COLUMNS} FROM items{filters} ORDER BY {ITEM_ORDER} LIMIT ? OFFSET ?"
            );
            let mut page_values = values;
            page_values.push(Value::Integer(limit as i64));
            page_values.push(Value::Integer(offset as i64));
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let items = stmt
                .query_map(params_from_iter(page_values), row_to_item)
                .map_err(|e| e.to_string())?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|e| e.to_string())?;
            Ok(ItemPage {
                items,
                total: total as u32,
                counts,
            })
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Renvoie le prochain fichier à transcrire **et le réserve**, en une seule
/// requête : deux files (deux fenêtres, un test) ne peuvent pas tomber sur le
/// même fichier. La réservation est un simple verrou — le statut reste
/// `pending` jusqu'au résultat — et expire après `CLAIM_TTL_SECS` si le
/// processus disparaît en cours de route.
#[tauri::command]
pub async fn batch_next_pending(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
) -> Result<Option<Item>, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        st.with_conn(|conn| claim_next_pending(conn, &job_id))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Corps de `batch_next_pending`, isolé pour être testable sans Tauri.
fn claim_next_pending(conn: &Connection, job_id: &str) -> Result<Option<Item>, String> {
    let now = chrono::Utc::now();
    let stale = (now - chrono::Duration::seconds(CLAIM_TTL_SECS)).to_rfc3339();
    let sql = format!(
        "UPDATE items SET claimed_at = ?2 \
         WHERE id = (SELECT id FROM items \
                     WHERE job_id = ?1 AND status = 'pending' \
                       AND (claimed_at IS NULL OR claimed_at < ?3) \
                     ORDER BY {ITEM_ORDER} LIMIT 1) \
         RETURNING {ITEM_COLUMNS}"
    );
    conn.query_row(&sql, params![job_id, now.to_rfc3339(), stale], row_to_item)
        .optional()
        .map_err(|e| e.to_string())
}

/// Libère les réservations d'un lot : appelé au démarrage de la file pour
/// qu'un fichier interrompu (arrêt manuel, plantage) soit repris tout de suite
/// au lieu d'attendre l'expiration de sa réservation.
#[tauri::command]
pub async fn batch_release_claims(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
) -> Result<usize, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        st.with_conn(|conn| {
            conn.execute(
                "UPDATE items SET claimed_at = NULL WHERE job_id = ?1 AND claimed_at IS NOT NULL",
                params![job_id],
            )
            .map_err(|e| e.to_string())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn batch_set_result(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
    item_id: String,
    original_text: String,
    duration_sec: f32,
    sample_rate: u32,
    error: Option<String>,
) -> Result<Item, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let text = nfc(&original_text);
        let error = error.map(|e| nfc(&e));
        st.with_conn(|conn| {
            let changed = conn
                .execute(
                    "UPDATE items SET original_text = ?3, duration_sec = ?4, sample_rate = ?5, \
                     error = ?6, updated_at = ?7, claimed_at = NULL, \
                     status = CASE WHEN ?6 IS NOT NULL THEN 'failed' \
                                   WHEN TRIM(corrected_text) <> '' THEN 'corrected' \
                                   ELSE 'original' END \
                     WHERE id = ?1 AND job_id = ?2",
                    params![
                        item_id,
                        job_id,
                        text,
                        duration_sec,
                        sample_rate,
                        error,
                        chrono::Utc::now().to_rfc3339(),
                    ],
                )
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Err("Élément du lot introuvable".to_string());
            }
            let sql = format!("SELECT {ITEM_COLUMNS} FROM items WHERE id = ?1 AND job_id = ?2");
            conn.query_row(&sql, params![item_id, job_id], row_to_item)
                .map_err(|e| e.to_string())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn batch_set_correction(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
    item_id: String,
    corrected_text: String,
) -> Result<Item, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let text = nfc(&corrected_text);
        st.with_conn(|conn| {
            let changed = conn
                .execute(
                    "UPDATE items SET corrected_text = ?3, updated_at = ?4, error = NULL, \
                     status = CASE WHEN TRIM(?3) = '' \
                                   THEN CASE WHEN TRIM(original_text) = '' THEN 'pending' ELSE 'original' END \
                                   ELSE 'corrected' END \
                     WHERE id = ?1 AND job_id = ?2",
                    params![item_id, job_id, text, chrono::Utc::now().to_rfc3339()],
                )
                .map_err(|e| e.to_string())?;
            if changed == 0 {
                return Err("Élément du lot introuvable".to_string());
            }
            let sql = format!("SELECT {ITEM_COLUMNS} FROM items WHERE id = ?1 AND job_id = ?2");
            conn.query_row(&sql, params![item_id, job_id], row_to_item)
                .map_err(|e| e.to_string())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Actions groupées : `retry` (échecs → en attente, quel que soit le filtre) ou
/// `accept` (valider l'original comme correction, sur le filtre courant).
#[tauri::command]
pub async fn batch_bulk_update(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
    filter: String,
    action: String,
) -> Result<usize, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        st.with_conn(|conn| {
            let where_clause = format!(" WHERE job_id = ?1{}", filter_clause(&filter));
            let now = chrono::Utc::now().to_rfc3339();
            let (sql, values): (String, Vec<Value>) = match action.as_str() {
                // Toujours les échecs : avec le filtre « tous », un retry
                // remettrait en attente des corrections déjà validées.
                "retry" => (
                    "UPDATE items SET status = 'pending', error = NULL, updated_at = ?2, \
                     claimed_at = NULL \
                     WHERE job_id = ?1 AND status = 'failed'"
                        .to_string(),
                    vec![Value::Text(job_id), Value::Text(now)],
                ),
                "accept" => (
                    format!(
                        "UPDATE items SET corrected_text = original_text, error = NULL, updated_at = ?2, \
                         status = CASE WHEN TRIM(original_text) = '' THEN status ELSE 'corrected' END{where_clause}"
                    ),
                    vec![Value::Text(job_id), Value::Text(now)],
                ),
                other => {
                    return Err(format!("Action groupée inconnue : {other}"));
                }
            };
            conn.execute(&sql, params_from_iter(values))
                .map_err(|e| e.to_string())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn batch_bulk_delete(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
    filter: String,
) -> Result<usize, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        st.with_conn(|conn| {
            let sql = format!(
                "DELETE FROM items WHERE job_id = ?1{}",
                filter_clause(&filter)
            );
            conn.execute(&sql, params![job_id])
                .map_err(|e| e.to_string())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub async fn batch_clear_results(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
    filter: String,
) -> Result<usize, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        st.with_conn(|conn| {
            let sql = format!(
                "UPDATE items SET original_text = '', corrected_text = '', duration_sec = NULL, \
                 sample_rate = NULL, status = 'pending', error = NULL, updated_at = ?2, \
                 claimed_at = NULL \
                 WHERE job_id = ?1{}",
                filter_clause(&filter)
            );
            conn.execute(&sql, params![job_id, chrono::Utc::now().to_rfc3339()])
                .map_err(|e| e.to_string())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Supprime le lot et ses items (métadonnées uniquement : les fichiers source
/// ne sont jamais touchés).
#[tauri::command]
pub async fn batch_delete_job(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
) -> Result<(), String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        st.with_conn(|conn| {
            conn.execute("DELETE FROM items WHERE job_id = ?1", params![job_id])
                .map_err(|e| e.to_string())?;
            conn.execute("DELETE FROM jobs WHERE id = ?1", params![job_id])
                .map_err(|e| e.to_string())?;
            Ok(())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Purge toutes les données du Labo (lots + items). Les fichiers audio d'origine
/// ne sont jamais touchés ; la base est compactée après coup.
#[tauri::command]
pub async fn batch_delete_all(state: State<'_, Arc<BatchState>>) -> Result<(), String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        st.with_conn(|conn| {
            conn.execute_batch("DELETE FROM items; DELETE FROM jobs;")
                .map_err(|e| format!("Purge du Labo : {e}"))?;
            // Compactage best-effort : un échec du checkpoint n'est pas fatal.
            let _ = conn.execute_batch("PRAGMA wal_checkpoint(TRUNCATE); VACUUM;");
            Ok(())
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Lit l'audio brut d'un item (borné au dossier du lot, taille maximale 512 Mo).
#[tauri::command]
pub async fn batch_read_item_audio(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
    item_id: String,
) -> Result<tauri::ipc::Response, String> {
    let st = state.inner().clone();
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let (source_dir, source_path) = st.with_conn(|conn| {
            conn.query_row(
                "SELECT j.source_dir, i.source_path FROM items i \
                 JOIN jobs j ON j.id = i.job_id WHERE i.id = ?1 AND i.job_id = ?2",
                params![item_id, job_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Élément du lot introuvable".to_string())
        })?;
        let path = resolve_audio(&source_dir, &source_path)?;
        fs::read(&path).map_err(|e| format!("Lecture audio : {e}"))
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Variante de `batch_read_item_audio` : réduit l'audio au format du pipeline
/// (16 kHz mono, PCM 16 bits) avant de le passer à la WebView.
///
/// Un serveur Whisper rééchantillonne de toute façon à 16 kHz : envoyer le
/// fichier d'origine ne gagne aucune qualité et multiplie le coût IPC et
/// mémoire (un WAV 48 kHz stéréo arrive ici environ six fois plus petit).
/// Échoue avec le préfixe `AUDIO_DECODE:` si le format n'est pas décodable
/// (Opus, WebM…) : l'interface renvoie alors l'audio d'origine.
#[tauri::command]
pub async fn batch_read_item_wav16k(
    state: State<'_, Arc<BatchState>>,
    job_id: String,
    item_id: String,
) -> Result<tauri::ipc::Response, String> {
    let st = state.inner().clone();
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        let (source_dir, source_path) = st.with_conn(|conn| {
            conn.query_row(
                "SELECT j.source_dir, i.source_path FROM items i \
                 JOIN jobs j ON j.id = i.job_id WHERE i.id = ?1 AND i.job_id = ?2",
                params![item_id, job_id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Élément du lot introuvable".to_string())
        })?;
        let path = resolve_audio(&source_dir, &source_path)?;
        audio_import::to_wav16k(&path)
            .map(|decoded| decoded.wav)
            .map_err(|e| format!("AUDIO_DECODE:{e}"))
    })
    .await
    .map_err(|e| e.to_string())??;
    Ok(tauri::ipc::Response::new(bytes))
}

/// Transcrit un élément localement sans passer l'audio par l'IPC.
///
/// Le décodage se fait en Rust (`audio_import`) : le fichier n'est jamais
/// chargé dans la WebView. Une erreur de décodage est préfixée par
/// `AUDIO_DECODE:` pour que l'interface retombe sur le décodage Web Audio
/// (Opus, WebM…).
#[tauri::command]
pub async fn batch_transcribe_local(
    app: AppHandle,
    state: State<'_, Arc<BatchState>>,
    local_state: State<'_, LocalState>,
    job_id: String,
    item_id: String,
    model: String,
    chunk_secs: Option<f32>,
) -> Result<BatchTranscript, String> {
    let st = state.inner().clone();
    let lookup_job = job_id.clone();
    let lookup_item = item_id.clone();
    let path = tauri::async_runtime::spawn_blocking(move || {
        let (source_dir, source_path) = st.with_conn(|conn| {
            conn.query_row(
                "SELECT j.source_dir, i.source_path FROM items i \
                 JOIN jobs j ON j.id = i.job_id WHERE i.id = ?1 AND i.job_id = ?2",
                params![lookup_item, lookup_job],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(|e| e.to_string())?
            .ok_or_else(|| "Élément du lot introuvable".to_string())
        })?;
        resolve_audio_path(&source_dir, &source_path)
    })
    .await
    .map_err(|e| e.to_string())??;

    let decoded = tauri::async_runtime::spawn_blocking(move || audio_import::to_wav16k(&path))
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("AUDIO_DECODE:{e}"))?;

    let text =
        local::transcribe_wav(&app, local_state.inner(), model, decoded.wav, chunk_secs).await?;
    Ok(BatchTranscript {
        text: nfc(&text),
        duration_sec: decoded.duration_sec,
    })
}

/// Exporte le lot via le module partagé (mêmes règles que l'historique).
#[tauri::command]
pub async fn batch_export(
    app: AppHandle,
    state: State<'_, Arc<BatchState>>,
    job_id: String,
    output_dir: String,
    options: BatchExportOptions,
) -> Result<ExportSummary, String> {
    let st = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let (source_dir, entries) = st.with_conn(|conn| {
            let source_dir = job_source_dir(conn, &job_id)?;
            let sql = if options.include_original {
                format!(
                    "SELECT source_path, original_text, corrected_text, duration_sec FROM items \
                     WHERE job_id = ?1 AND status IN ('original', 'corrected') ORDER BY {ITEM_ORDER}"
                )
            } else {
                format!(
                    "SELECT source_path, original_text, corrected_text, duration_sec FROM items \
                     WHERE job_id = ?1 AND status = 'corrected' ORDER BY {ITEM_ORDER}"
                )
            };
            let mut stmt = conn.prepare(&sql).map_err(|e| e.to_string())?;
            let rows = stmt
                .query_map(params![job_id], |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, String>(2)?,
                        row.get::<_, Option<f64>>(3)?,
                    ))
                })
                .map_err(|e| e.to_string())?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(|e| e.to_string())?;
            Ok((source_dir, rows))
        })?;

        let entries: Vec<ExportEntry> = entries
            .into_iter()
            .map(|(source_path, original, corrected, duration)| {
                let text = if corrected.trim().is_empty() {
                    original
                } else {
                    corrected
                };
                let audio_path = resolve_audio(&source_dir, &source_path)
                    .unwrap_or_else(|_| Path::new(&source_dir).join("__absent__"));
                ExportEntry {
                    audio_path,
                    text,
                    duration_sec: duration.unwrap_or(0.0) as f32,
                }
            })
            .collect();

        let opts = ExportOptions {
            language: options.language,
            speaker: options.speaker,
            copy_audio: options.copy_audio,
        };
        dataset::export_dataset_with_progress(
            Path::new(&output_dir),
            "export",
            &entries,
            &opts,
            &mut |done, total| {
                // Un événement tous les 25 fichiers suffit à animer la barre.
                if done == total || done % 25 == 0 {
                    let _ = app.emit("batch-export-progress", ExportProgress { done, total });
                }
            },
        )
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nju-batch-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(path: &Path) {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).unwrap();
        }
        fs::write(path, b"audio").unwrap();
    }

    #[test]
    fn scan_filtre_les_extensions_et_ignore_le_non_audio() {
        let root = tmpdir("scan");
        touch(&root.join("a.wav"));
        touch(&root.join("b.MP3"));
        touch(&root.join("c.FLAC"));
        touch(&root.join("notes.txt"));
        touch(&root.join("video.mkv"));

        let found = scan_audio(&root, true);
        let names: Vec<String> = found
            .iter()
            .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
            .collect();
        assert_eq!(names, vec!["a.wav", "b.MP3", "c.FLAC"]);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn scan_est_recursif_ou_non() {
        let root = tmpdir("depth");
        touch(&root.join("top.wav"));
        touch(&root.join("sous/niveau1.wav"));
        touch(&root.join("sous/encore/niveau2.wav"));

        assert_eq!(scan_audio(&root, false).len(), 1);
        assert_eq!(scan_audio(&root, true).len(), 3);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn ajout_rejouable_sans_doublon() {
        let root = tmpdir("resume");
        touch(&root.join("a.wav"));
        touch(&root.join("sous/b.wav"));
        let db = root.join("batch.db");
        let conn = open_db(&db).unwrap();
        conn.execute(
            "INSERT INTO jobs (id, name, source_dir, recursive, engine_id, language, speaker, created_at) \
             VALUES ('j1', 'Lot', ?1, 1, 'local:x', 'fmp', 'speaker_001', '2026-01-01T00:00:00Z')",
            params![root.to_string_lossy()],
        )
        .unwrap();

        assert_eq!(insert_items(&conn, "j1", &root, true).unwrap(), 2);
        // Deuxième passage (reprise après crash) : rien de nouveau.
        assert_eq!(insert_items(&conn, "j1", &root, true).unwrap(), 0);
        assert_eq!(count_items(&conn, "j1").unwrap(), 2);

        let summary = job_summary(&conn, "j1").unwrap().unwrap();
        assert_eq!(summary.total, 2);
        assert_eq!(summary.pending, 2);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn les_fichiers_disparus_passent_en_echec() {
        let root = tmpdir("missing");
        touch(&root.join("a.wav"));
        touch(&root.join("b.wav"));
        let db = root.join("batch.db");
        let conn = open_db(&db).unwrap();
        conn.execute(
            "INSERT INTO jobs (id, name, source_dir, recursive, engine_id, language, speaker, created_at) \
             VALUES ('j1', 'Lot', ?1, 1, 'local:x', 'fmp', 'speaker_001', '2026-01-01T00:00:00Z')",
            params![root.to_string_lossy()],
        )
        .unwrap();
        insert_items(&conn, "j1", &root, true).unwrap();
        // Un élément déjà transcrit garde son texte même si l'audio disparaît.
        conn.execute(
            "UPDATE items SET status = 'original', original_text = 'bonjour' WHERE file_name = 'b.wav'",
            [],
        )
        .unwrap();
        fs::remove_file(root.join("a.wav")).unwrap();
        fs::remove_file(root.join("b.wav")).unwrap();

        assert_eq!(mark_missing(&conn, "j1").unwrap(), 1);
        let failed: String = conn
            .query_row(
                "SELECT status FROM items WHERE file_name = 'a.wav'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(failed, "failed");
        let kept: String = conn
            .query_row(
                "SELECT status FROM items WHERE file_name = 'b.wav'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, "original");
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn la_file_reserve_chaque_fichier_une_seule_fois() {
        let root = tmpdir("claim");
        touch(&root.join("a.wav"));
        touch(&root.join("b.wav"));
        let conn = open_db(&root.join("batch.db")).unwrap();
        conn.execute(
            "INSERT INTO jobs (id, name, source_dir, recursive, engine_id, language, speaker, created_at) \
             VALUES ('j1', 'Lot', ?1, 1, 'local:x', 'fmp', 'speaker_001', '2026-01-01T00:00:00Z')",
            params![root.to_string_lossy()],
        )
        .unwrap();
        insert_items(&conn, "j1", &root, true).unwrap();

        let first = claim_next_pending(&conn, "j1").unwrap().unwrap();
        let second = claim_next_pending(&conn, "j1").unwrap().unwrap();
        assert_ne!(
            first.id, second.id,
            "deux réservations pour le même fichier"
        );
        // Les deux fichiers sont réservés : la file ne les reprend pas.
        assert!(claim_next_pending(&conn, "j1").unwrap().is_none());
        // Réservation oubliée (plantage) : elle expire et le fichier revient.
        conn.execute(
            "UPDATE items SET claimed_at = '2000-01-01T00:00:00+00:00'",
            [],
        )
        .unwrap();
        assert!(claim_next_pending(&conn, "j1").unwrap().is_some());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn migre_une_base_creee_avant_la_v2() {
        let root = tmpdir("migration");
        let db = root.join("batch.db");
        {
            // Base v1 : le schéma d'avant la colonne `claimed_at`.
            let conn = Connection::open(&db).unwrap();
            conn.execute_batch(
                "CREATE TABLE jobs (id TEXT PRIMARY KEY, name TEXT NOT NULL, source_dir TEXT NOT NULL, \
                 recursive INTEGER NOT NULL DEFAULT 1, engine_id TEXT NOT NULL DEFAULT '', \
                 language TEXT NOT NULL DEFAULT 'fmp', speaker TEXT NOT NULL DEFAULT 'speaker_001', \
                 created_at TEXT NOT NULL); \
                 CREATE TABLE items (id TEXT PRIMARY KEY, \
                 job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE, \
                 source_path TEXT NOT NULL, relative_path TEXT NOT NULL, file_name TEXT NOT NULL, \
                 size_bytes INTEGER NOT NULL DEFAULT 0, duration_sec REAL, sample_rate INTEGER, \
                 original_text TEXT NOT NULL DEFAULT '', corrected_text TEXT NOT NULL DEFAULT '', \
                 status TEXT NOT NULL DEFAULT 'pending', error TEXT, updated_at TEXT, \
                 UNIQUE(job_id, source_path)); \
                 PRAGMA user_version = 1;",
            )
            .unwrap();
        }

        let conn = open_db(&db).unwrap();
        let version: i64 = conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, SCHEMA_VERSION);
        // La colonne ajoutée est bien utilisable.
        conn.execute("UPDATE items SET claimed_at = 'x'", [])
            .unwrap();
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn audio_confine_au_dossier_du_lot() {
        let root = tmpdir("confine");
        let inside = root.join("lot/a.wav");
        let outside = root.join("ailleurs.wav");
        touch(&inside);
        touch(&outside);
        let lot = root.join("lot");

        assert!(resolve_audio(&lot.to_string_lossy(), &inside.to_string_lossy()).is_ok());
        let err = resolve_audio(&lot.to_string_lossy(), &outside.to_string_lossy()).unwrap_err();
        assert!(err.contains("hors du dossier"), "{err}");
        assert!(
            resolve_audio(
                &lot.to_string_lossy(),
                &lot.join("absent.wav").to_string_lossy()
            )
            .is_err()
        );
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn correction_et_statuts() {
        let root = tmpdir("statuts");
        touch(&root.join("a.wav"));
        let conn = open_db(&root.join("batch.db")).unwrap();
        conn.execute(
            "INSERT INTO jobs (id, name, source_dir, recursive, engine_id, language, speaker, created_at) \
             VALUES ('j1', 'Lot', ?1, 1, 'local:x', 'fmp', 'speaker_001', '2026-01-01T00:00:00Z')",
            params![root.to_string_lossy()],
        )
        .unwrap();
        insert_items(&conn, "j1", &root, true).unwrap();
        let item_id: String = conn
            .query_row("SELECT id FROM items WHERE job_id = 'j1'", [], |r| r.get(0))
            .unwrap();

        // Texte NFD enregistré en NFC.
        conn.execute(
            "UPDATE items SET original_text = ?2, status = 'original' WHERE id = ?1",
            params![item_id, nfc("e\u{0301}")],
        )
        .unwrap();
        let text: String = conn
            .query_row(
                "SELECT original_text FROM items WHERE id = ?1",
                params![item_id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(text, "\u{e9}");

        let summary = job_summary(&conn, "j1").unwrap().unwrap();
        assert_eq!(summary.original, 1);
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn tri_naturel_compare_les_nombres_par_valeur() {
        assert_eq!(natural_cmp("piste2.opus", "piste10.opus"), Ordering::Less);
        assert_eq!(
            natural_cmp("piste10.opus", "piste2.opus"),
            Ordering::Greater
        );
        assert_eq!(natural_cmp("piste2.opus", "piste2.opus"), Ordering::Equal);
        // Même valeur numérique : départagé par la longueur, puis par la requête.
        assert_eq!(natural_cmp("piste7.opus", "piste07.opus"), Ordering::Less);
        assert_eq!(natural_cmp("piste7.opus", "piste007.opus"), Ordering::Less);
        // Casse ignorée, comme `COLLATE NOCASE`.
        assert_eq!(natural_cmp("Piste.opus", "piste.opus"), Ordering::Equal);
        // Le nom « nu » passe avant ses variantes numérotées.
        assert_eq!(natural_cmp("a.opus", "a 1.opus"), Ordering::Less);
        assert_eq!(natural_cmp("a 1.opus", "a.opus"), Ordering::Greater);
        // Un dossier profond se compare segment par segment.
        assert_eq!(
            natural_cmp("sous/dossier2/a.opus", "sous/dossier10/a.opus"),
            Ordering::Less
        );
    }

    #[test]
    fn tri_naturel_de_la_file() {
        let root = tmpdir("naturel");
        for name in [
            "resu1.Audio.opus",
            "resu1.Audio 1.opus",
            "resu1.Audio 10.opus",
            "resu1.Audio 11.opus",
            "resu1.Audio 12.opus",
            "resu1.Audio 2.opus",
            "resu1.Audio 3.opus",
        ] {
            touch(&root.join(name));
        }
        let conn = open_db(&root.join("batch.db")).unwrap();
        conn.execute(
            "INSERT INTO jobs (id, name, source_dir, recursive, engine_id, language, speaker, created_at) \
             VALUES ('j1', 'Lot', ?1, 1, 'local:x', 'fmp', 'speaker_001', '2026-01-01T00:00:00Z')",
            params![root.to_string_lossy()],
        )
        .unwrap();
        insert_items(&conn, "j1", &root, true).unwrap();

        let sql =
            format!("SELECT relative_path FROM items WHERE job_id = 'j1' ORDER BY {ITEM_ORDER}");
        let mut stmt = conn.prepare(&sql).unwrap();
        let order: Vec<String> = stmt
            .query_map([], |row| row.get(0))
            .unwrap()
            .collect::<rusqlite::Result<Vec<_>>>()
            .unwrap();

        assert_eq!(
            order,
            vec![
                "resu1.Audio.opus",
                "resu1.Audio 1.opus",
                "resu1.Audio 2.opus",
                "resu1.Audio 3.opus",
                "resu1.Audio 10.opus",
                "resu1.Audio 11.opus",
                "resu1.Audio 12.opus",
            ]
        );
        let _ = fs::remove_dir_all(&root);
    }
}
