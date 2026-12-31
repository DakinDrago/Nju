//! Moteur local : exécute un modèle ASR exporté en ONNX, sans Python ni serveur.
//! Les modèles sont des sous-dossiers de `<données de l'appli>/models/` :
//! - wav2vec2 : model.onnx (+ model.onnx.data), vocab.json, meta.json ;
//! - Zipformer CTC : model.onnx, tokens.txt ;
//! - Whisper (export Optimum) : encodeur/décodeur ONNX, config.json,
//!   tokenizer.json (+ generation_config.json facultatif).

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use base64::{Engine as _, engine::general_purpose::STANDARD};
use ort::{
    session::{
        Session,
        builder::{BuilderResult, SessionBuilder},
    },
    value::Tensor,
};
use serde::Serialize;
use tauri::{AppHandle, Emitter, State};

use crate::asr::{
    self, Architecture, ModelLayout, WhisperDecoder,
    lm::{LmParams, WordLm},
    whisper::{WhisperDecoderSessions, WhisperEngine},
    zipformer::ZipformerCtc,
};
use crate::audio_import;
use crate::ctc::{self, Meta};
use crate::fsops;

const MAX_CHUNK_SECS: f32 = 25.0;
const WHISPER_MAX_CHUNK_SECS: f32 = 30.0;
const MIN_CHUNK_SAMPLES: usize = 1600; // 0,1 s à 16 kHz

enum Engine {
    Wav2Vec2 {
        session: Session,
        meta: Meta,
        lm: Option<WordLm>,
    },
    Zipformer(ZipformerCtc),
    Whisper(WhisperEngine),
}

struct Loaded {
    name: String,
    engine: Engine,
    /// Périphérique réellement utilisé, affiché dans l'interface (« CPU », « GPU »).
    device: String,
    sample_rate: u32,
    architecture: Architecture,
}

/// Un seul modèle chargé à la fois (le précédent est libéré avant d'en charger un autre).
pub struct LocalState {
    slot: Arc<Mutex<Option<Loaded>>>,
    /// Mode de périphérique : "auto" (GPU si disponible, sinon CPU),
    /// "gpu" (GPU requis, erreur sinon), "cpu" (universel).
    device_mode: Arc<Mutex<String>>,
    /// Threads CPU imposés aux sessions ONNX (None = défaut ORT).
    cpu_threads: Arc<Mutex<Option<usize>>>,
    /// Paramètres de décodage avec modèle de langue KenLM.
    lm_params: Arc<Mutex<LmParams>>,
    /// Génération de la transcription en cours : `cancel_transcription`
    /// l'incrémente pour interrompre le découpage après le chunk courant.
    run_id: Arc<Mutex<u64>>,
}

impl Default for LocalState {
    fn default() -> Self {
        Self {
            slot: Arc::new(Mutex::new(None)),
            device_mode: Arc::new(Mutex::new("auto".to_string())),
            cpu_threads: Arc::new(Mutex::new(None)),
            lm_params: Arc::new(Mutex::new(LmParams::default())),
            run_id: Arc::new(Mutex::new(0)),
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalModelInfo {
    id: String,
    name: String,
    size_mb: u64,
    architecture: String,
    architecture_label: String,
    /// Nom du fichier KenLM détecté dans le dossier (Wav2Vec2/Zipformer).
    lm: Option<String>,
}

fn models_root(app: &AppHandle) -> Result<PathBuf, String> {
    // Nom de dossier figé (voir `paths::data_dir`) : survivra à un
    // changement d'`identifier` Tauri sans déplacer les modèles.
    let dir = crate::paths::data_dir(app)?.join("models");
    fs::create_dir_all(&dir).map_err(|e| format!("Impossible de créer {} : {e}", dir.display()))?;
    Ok(dir)
}

fn model_dir(app: &AppHandle, name: &str) -> Result<PathBuf, String> {
    if !fsops::valid_name(name) {
        return Err("Nom de modèle invalide".into());
    }
    Ok(models_root(app)?.join(name))
}

fn dir_size_bytes(dir: &Path) -> u64 {
    fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| {
                    let path = e.path();
                    match e.metadata() {
                        Ok(m) if m.is_file() => m.len(),
                        Ok(m) if m.is_dir() => dir_size_bytes(&path),
                        _ => 0,
                    }
                })
                .sum::<u64>()
        })
        .unwrap_or(0)
}

fn dir_size_mb(dir: &Path) -> u64 {
    dir_size_bytes(dir) / 1_000_000
}

/// Nom de la lib ONNX Runtime partagée par OS.
fn ort_lib_filename() -> &'static str {
    if cfg!(target_os = "windows") {
        "onnxruntime.dll"
    } else if cfg!(target_os = "macos") {
        "libonnxruntime.dylib"
    } else {
        "libonnxruntime.so"
    }
}

/// Localise la lib ONNX Runtime SANS appeler ort : si elle est introuvable,
/// on renvoie une erreur propre au lieu du panic d'ort (`expect`, fatal avec
/// `panic = "abort"` en release → exit 134). Miroir de la résolution d'ort :
/// 1. `ORT_DYLIB_PATH` (posée par setup() pour les paquets, ou par l'utilisateur),
/// 2. à côté de l'exécutable (dev / binaire direct, géré par build.rs).
pub(crate) fn ort_library_path() -> Result<PathBuf, String> {
    if let Ok(s) = std::env::var("ORT_DYLIB_PATH")
        && !s.is_empty()
    {
        let p = PathBuf::from(&s);
        return p.exists().then_some(p).ok_or_else(|| {
            format!("ONNX Runtime introuvable : ORT_DYLIB_PATH pointe vers un fichier absent ({s})")
        });
    }
    let exe_dir = std::env::current_exe()
        .map_err(|e| format!("Impossible de localiser l'exécutable : {e}"))?
        .parent()
        .ok_or("Chemin d'exécutable invalide")?
        .to_path_buf();
    let p = exe_dir.join(ort_lib_filename());
    if p.exists() {
        return Ok(p);
    }
    Err("ONNX Runtime introuvable à côté de l'exécutable : réinstallez l'application (moteur local indisponible, le mode serveur reste utilisable)".into())
}

/// Détecte une erreur d'allocation mémoire (RAM/VRAM pleine) dans un message ORT.
fn is_oom_message(msg: &str) -> bool {
    let m = msg.to_lowercase();
    [
        "out of memory",
        "out-of-memory",
        "insufficient memory",
        "not enough memory",
        "failed to allocate",
        "allocation failed",
        "bad_alloc",
        "bad alloc",
        "memory budget",
        "exceeds available",
        "cuda error 2",
    ]
    .iter()
    .any(|k| m.contains(k))
}

/// Vrai si une erreur déjà mise en forme signale un manque de mémoire (déclenche le retry).
fn is_oom_error(err: &str) -> bool {
    err.starts_with("Mémoire insuffisante")
}

/// Erreur de chargement enrichie quand la cause est la mémoire.
fn oom_load_error(e: impl ToString) -> String {
    let full = e.to_string();
    if is_oom_message(&full) {
        let why: String = full.chars().take(120).collect();
        format!(
            "Mémoire insuffisante pour charger ce modèle (RAM/VRAM pleine). Ferme d'autres applis ou passe en CPU avec un morceau plus court. Détail : {why}"
        )
    } else {
        format!("Chargement ONNX impossible : {full}")
    }
}

/// Erreur d'inférence enrichie quand la cause est la mémoire.
fn oom_infer_error(e: impl ToString) -> String {
    let full = e.to_string();
    if is_oom_message(&full) {
        let why: String = full.chars().take(120).collect();
        format!(
            "Mémoire insuffisante pendant la transcription. Réessaie avec un réglage Morceau plus court, ou en CPU. Détail : {why}"
        )
    } else {
        format!("Inférence ONNX : {full}")
    }
}

/// Erreur du mode « GPU requis » : cause lisible + conseil de repli.
/// Windows/DirectML : traduit les échecs classiques (DLL absente ou trop
/// ancienne, aucun GPU DirectX 12, pilote incompatible) tout en gardant le
/// détail ORT pour le diagnostic.
fn gpu_load_error(detail: &str) -> String {
    let why: String = detail.chars().take(160).collect();
    #[cfg(target_os = "windows")]
    {
        let m = detail.to_lowercase();
        let hint = if m.contains("specified module")
            || m.contains("specified procedure")
            || m.contains("0x8007007e")
            || m.contains("0x8007007f")
        {
            "DirectML.dll est introuvable ou incompatible (réinstalle l'application)"
        } else if m.contains("no gpu")
            || m.contains("no devices detected")
            || m.contains("dxcore")
            || m.contains("887a0004")
        {
            "aucun GPU compatible DirectX 12 utilisable n'a été détecté"
        } else if m.contains("feature") || m.contains("e_nointerface") || m.contains("0x80004002") {
            "le pilote graphique ne prend pas en charge DirectML 5.0 (DirectX 12)"
        } else {
            "DirectML n'a pas pu démarrer"
        };
        format!(
            "GPU indisponible : {hint}. Choisis « CPU » ou « Auto » pour continuer. Détail : {why}"
        )
    }
    #[cfg(not(target_os = "windows"))]
    {
        format!("GPU indisponible : {why}. Choisis « CPU » ou « Auto » pour continuer.")
    }
}

/// Applique le nombre de threads CPU imposé (None = défaut ORT).
///
/// Le type d'erreur vient d'ort et ne peut pas être réduit ici.
#[allow(clippy::result_large_err)]
fn apply_threads(b: SessionBuilder, threads: Option<usize>) -> BuilderResult {
    match threads {
        Some(n) => b.with_intra_threads(n),
        None => Ok(b),
    }
}

/// Crée la session ONNX. Ordre de préférence selon le mode :
/// - "auto" : GPU natif de l'OS si disponible, sinon CPU
/// - "gpu" : GPU natif seulement, erreur sinon
/// - "cpu" : CPU uniquement (universel)
fn make_session(
    path: &Path,
    mode: &str,
    threads: Option<usize>,
) -> Result<(Session, String), String> {
    // Vérifie la lib AVANT tout appel ort (voir ort_library_path).
    ort_library_path()?;

    // Essaie le GPU natif si mode "auto" ou "gpu".
    if mode == "auto" || mode == "gpu" {
        #[cfg(target_os = "windows")]
        {
            // Adaptateur retenu par la sonde : sur un portable hybride, la
            // carte choisie par défaut peut être refusée par DirectML alors
            // que l'autre fonctionne (voir options::probe_directml).
            let mut dml = ort::ep::DirectML::default();
            if let Some(device_id) = crate::options::directml_device_id() {
                dml = dml.with_device_id(device_id);
            }
            let attempt = Session::builder()
                .and_then(|b| Ok(apply_threads(b, threads)?))
                .and_then(|b| Ok(b.with_execution_providers([dml.build().error_on_failure()])?))
                .and_then(|mut b| b.commit_from_file(path));
            match attempt {
                Ok(session) => return Ok((session, "GPU".to_string())),
                Err(e) => {
                    let full = e.to_string();
                    if mode == "gpu" && is_oom_message(&full) {
                        return Err(oom_load_error(&full));
                    }
                    let why: String = full.chars().take(120).collect();
                    if mode == "gpu" {
                        return Err(gpu_load_error(&full));
                    }
                    // mode == "auto" : on continue vers CPU
                    eprintln!("GPU indisponible, fallback CPU : {why}");
                }
            }
        }
        #[cfg(target_os = "linux")]
        {
            let attempt = Session::builder()
                .and_then(|b| Ok(apply_threads(b, threads)?))
                .and_then(|b| {
                    Ok(b.with_execution_providers([ort::ep::WebGPU::default()
                        .build()
                        .error_on_failure()])?)
                })
                .and_then(|mut b| b.commit_from_file(path));
            match attempt {
                Ok(session) => return Ok((session, "GPU".to_string())),
                Err(e) => {
                    let full = e.to_string();
                    if mode == "gpu" && is_oom_message(&full) {
                        return Err(oom_load_error(&full));
                    }
                    let why: String = full.chars().take(120).collect();
                    if mode == "gpu" {
                        return Err(gpu_load_error(&full));
                    }
                    // mode == "auto" : on continue vers CPU
                    eprintln!("GPU indisponible, fallback CPU : {why}");
                }
            }
        }
        #[cfg(target_os = "macos")]
        {
            let attempt = Session::builder()
                .and_then(|b| Ok(apply_threads(b, threads)?))
                .and_then(|b| {
                    Ok(b.with_execution_providers([ort::ep::CoreML::default()
                        .build()
                        .error_on_failure()])?)
                })
                .and_then(|mut b| b.commit_from_file(path));
            match attempt {
                Ok(session) => return Ok((session, "GPU".to_string())),
                Err(e) => {
                    let full = e.to_string();
                    if mode == "gpu" && is_oom_message(&full) {
                        return Err(oom_load_error(&full));
                    }
                    let why: String = full.chars().take(120).collect();
                    if mode == "gpu" {
                        return Err(gpu_load_error(&full));
                    }
                    // mode == "auto" : on continue vers CPU
                    eprintln!("GPU indisponible, fallback CPU : {why}");
                }
            }
        }
        #[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "macos")))]
        if mode == "gpu" {
            return Err("GPU non pris en charge sur cet OS".into());
        }
    }

    // CPU (repli, ou choix explicite).
    let builder = Session::builder().map_err(|e| e.to_string())?;
    let mut builder = apply_threads(builder, threads).map_err(|e| e.to_string())?;
    let session = builder.commit_from_file(path).map_err(oom_load_error)?;
    Ok((session, "CPU".to_string()))
}

fn load_lm(path: Option<PathBuf>) -> Result<Option<WordLm>, String> {
    path.map(|p| {
        WordLm::load(&p)
            .map_err(|e| format!("Chargement du modèle de langue KenLM impossible : {e}"))
    })
    .transpose()
}

fn load_blocking(
    dir: &Path,
    name: &str,
    mode: &str,
    threads: Option<usize>,
) -> Result<Loaded, String> {
    let layout = asr::detect(dir).ok_or_else(|| {
        "Dossier de modèle non reconnu (Wav2Vec2, Zipformer ou Whisper attendu)".to_string()
    })?;
    let architecture = layout.architecture();
    match layout {
        ModelLayout::Wav2Vec2 { model, lm } => {
            let meta_json = fs::read_to_string(dir.join("meta.json")).map_err(|e| e.to_string())?;
            let vocab_json =
                fs::read_to_string(dir.join("vocab.json")).map_err(|e| e.to_string())?;
            let meta = ctc::load_meta(&meta_json, &vocab_json)?;
            let lm = load_lm(lm)?;
            let (session, device) = make_session(&model, mode, threads)?;
            let sample_rate = meta.sample_rate;
            Ok(Loaded {
                name: name.to_string(),
                engine: Engine::Wav2Vec2 { session, meta, lm },
                device,
                sample_rate,
                architecture,
            })
        }
        ModelLayout::Zipformer { model, tokens, lm } => {
            let lm = load_lm(lm)?;
            let (session, device) = make_session(&model, mode, threads)?;
            let engine = ZipformerCtc::new(session, &tokens, lm)
                .map_err(|e| format!("Chargement du modèle Zipformer impossible : {e}"))?;
            Ok(Loaded {
                name: name.to_string(),
                engine: Engine::Zipformer(engine),
                device,
                sample_rate: 16_000,
                architecture,
            })
        }
        ModelLayout::Whisper(files) => {
            let (encoder, mut device) = make_session(&files.encoder, mode, threads)?;
            let decoder = match files.decoder {
                WhisperDecoder::Merged(path) => {
                    let (session, d) = make_session(&path, mode, threads)?;
                    if d != device {
                        device = "CPU".to_string();
                    }
                    WhisperDecoderSessions::Merged(session)
                }
                WhisperDecoder::Separate { decoder, with_past } => {
                    let (prefill, d1) = make_session(&decoder, mode, threads)?;
                    let (step, d2) = make_session(&with_past, mode, threads)?;
                    if d1 != device || d2 != device {
                        device = "CPU".to_string();
                    }
                    WhisperDecoderSessions::Separate { prefill, step }
                }
            };
            let engine = WhisperEngine::new(
                encoder,
                decoder,
                &files.config,
                &files.tokenizer,
                files.generation_config.as_deref(),
            )
            .map_err(|e| format!("Chargement du modèle Whisper impossible : {e}"))?;
            Ok(Loaded {
                name: name.to_string(),
                engine: Engine::Whisper(engine),
                device,
                sample_rate: 16_000,
                architecture,
            })
        }
    }
}

fn ensure_loaded(
    slot: &mut Option<Loaded>,
    dir: &Path,
    name: &str,
    mode: &str,
    threads: Option<usize>,
) -> Result<(), String> {
    if slot.as_ref().is_some_and(|l| l.name == name) {
        return Ok(());
    }
    *slot = None; // libère la mémoire de l'ancien modèle d'abord
    *slot = Some(load_blocking(dir, name, mode, threads)?);
    Ok(())
}

fn runtime_error(e: String) -> String {
    if is_oom_message(&e) {
        oom_infer_error(&e)
    } else {
        e
    }
}

fn run_chunk(loaded: &mut Loaded, audio: &[f32], lm_params: LmParams) -> Result<String, String> {
    match &mut loaded.engine {
        Engine::Wav2Vec2 { session, meta, lm } => {
            // Une seule copie : le Tensor exige un Vec possédé.
            let mut buf = audio.to_vec();
            if meta.do_normalize {
                ctc::normalize(&mut buf);
            }
            let n = buf.len();
            let input = Tensor::from_array(([1_usize, n], buf)).map_err(oom_infer_error)?;
            let outputs = session.run(ort::inputs![input]).map_err(oom_infer_error)?;
            let (_shape, logits) = outputs[0]
                .try_extract_tensor::<f32>()
                .map_err(|e| e.to_string())?;
            Ok(match lm {
                Some(lm) => ctc::decode_with_lm(logits, meta, lm, &lm_params),
                None => ctc::decode_greedy(logits, meta),
            })
        }
        Engine::Zipformer(engine) => engine.transcribe(audio, &lm_params).map_err(runtime_error),
        Engine::Whisper(engine) => engine.transcribe(audio).map_err(runtime_error),
    }
}

/// Progression émise vers l'interface après chaque morceau transcrit.
#[derive(Serialize, Clone)]
struct TranscribeProgress {
    done: usize,
    total: usize,
}

fn transcribe_blocking(
    loaded: &mut Loaded,
    wav: &[u8],
    chunk_secs: f32,
    lm_params: LmParams,
    app: &AppHandle,
    is_cancelled: &dyn Fn() -> bool,
) -> Result<String, String> {
    let (samples, rate) = ctc::parse_wav(wav)?;
    // Le chemin natif livre déjà du 16 kHz : recopier tout le signal (plusieurs
    // dizaines de Mo pour une heure d'audio) ne servirait à rien.
    let audio = if rate == loaded.sample_rate {
        samples
    } else {
        ctc::resample(&samples, rate, loaded.sample_rate)
    };
    if audio.len() < MIN_CHUNK_SAMPLES {
        return Err("Audio trop court".into());
    }

    // Whisper est entraîné sur des fenêtres de 30 s maximum.
    let chunk_secs = if loaded.architecture == Architecture::Whisper {
        chunk_secs.min(WHISPER_MAX_CHUNK_SECS)
    } else {
        chunk_secs
    };
    let chunks = ctc::split_chunks(&audio, loaded.sample_rate, chunk_secs);
    let total = chunks.len();
    let emit = |done: usize| {
        let _ = app.emit("transcribe-progress", TranscribeProgress { done, total });
    };
    emit(0);

    let mut parts = Vec::new();
    for (i, (start, end)) in chunks.into_iter().enumerate() {
        if is_cancelled() {
            return Err("Transcription annulée".into());
        }
        if end - start < MIN_CHUNK_SAMPLES {
            emit(i + 1);
            continue;
        }
        match run_chunk(loaded, &audio[start..end], lm_params) {
            Ok(text) => {
                if !text.is_empty() {
                    parts.push(text);
                }
            }
            // OOM sur un gros morceau : une seule recoupe en deux, sans récursion.
            Err(e) if is_oom_error(&e) && end - start >= MIN_CHUNK_SAMPLES * 2 => {
                let mid = start + (end - start) / 2;
                let mut retried = Vec::new();
                let mut failed: Option<String> = None;
                for (s, e2) in [(start, mid), (mid, end)] {
                    if is_cancelled() {
                        return Err("Transcription annulée".into());
                    }
                    if e2 - s < MIN_CHUNK_SAMPLES {
                        continue;
                    }
                    match run_chunk(loaded, &audio[s..e2], lm_params) {
                        Ok(t) => {
                            if !t.is_empty() {
                                retried.push(t);
                            }
                        }
                        Err(e2) => {
                            failed = Some(e2);
                            break;
                        }
                    }
                }
                if let Some(err) = failed {
                    return Err(err);
                }
                parts.extend(retried);
            }
            Err(e) => return Err(e),
        }
        emit(i + 1);
    }
    Ok(parts.join(" "))
}

#[tauri::command]
pub fn models_dir(app: AppHandle) -> Result<String, String> {
    Ok(models_root(&app)?.display().to_string())
}

#[tauri::command]
pub fn list_local_models(app: AppHandle) -> Result<Vec<LocalModelInfo>, String> {
    let root = models_root(&app)?;
    let mut models: Vec<LocalModelInfo> = fs::read_dir(&root)
        .map_err(|e| e.to_string())?
        .flatten()
        .filter(|e| e.path().is_dir()) // suit les liens ; ignore un lien dont la cible est absente
        .filter(|e| fsops::valid_name(&e.file_name().to_string_lossy()))
        .filter_map(|e| {
            let layout = asr::detect(&e.path())?;
            let arch = layout.architecture();
            let lm = layout
                .lm_file()
                .and_then(|p| p.file_name())
                .and_then(|n| n.to_str())
                .map(str::to_string);
            let name = e.file_name().to_string_lossy().to_string();
            Some(LocalModelInfo {
                id: name.clone(),
                size_mb: dir_size_mb(&e.path()),
                name,
                architecture: arch.as_str().to_string(),
                architecture_label: arch.label().to_string(),
                lm,
            })
        })
        .collect();
    models.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(models)
}

#[tauri::command]
pub async fn load_local_model(
    app: AppHandle,
    state: State<'_, LocalState>,
    model: String,
) -> Result<String, String> {
    let dir = model_dir(&app, &model)?;
    let slot = state.slot.clone();
    let mode = state
        .device_mode
        .lock()
        .map_err(|_| "Verrou device_mode indisponible".to_string())?
        .clone();
    let threads = *state
        .cpu_threads
        .lock()
        .map_err(|_| "Verrou cpu_threads indisponible".to_string())?;
    tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let mut guard = slot
            .lock()
            .map_err(|_| "Verrou du modèle indisponible".to_string())?;
        ensure_loaded(&mut guard, &dir, &model, &mode, threads)?;
        let device = guard.as_ref().map(|l| l.device.clone()).unwrap_or_default();
        Ok(format!("Prêt · {device}"))
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Résultat d'une transcription locale : le texte, et la durée mesurée sur
/// l'audio (connue sans la WebView quand le décodage est natif).
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalTranscript {
    pub text: String,
    pub duration_sec: f32,
}

/// Formats que le décodeur natif sait lire : pour eux, la WebView n'a plus à
/// rééchantillonner avant l'envoi (voir `audio_import`).
const NATIVE_AUDIO_EXT: [&str; 9] = [
    "wav", "mp3", "flac", "ogg", "oga", "m4a", "mp4", "aiff", "aif",
];

#[tauri::command]
pub async fn transcribe_local(
    app: AppHandle,
    state: State<'_, LocalState>,
    model: String,
    audio_b64: String,
    chunk_secs: Option<f32>,
    extension: Option<String>,
) -> Result<LocalTranscript, String> {
    // Refus avant décodage : la chaîne base64 elle-même peut peser des Go.
    audio_import::check_audio_b64_len(&audio_b64)?;

    // Décodage base64 dans le thread bloquant : un gros fichier ne monopolise
    // pas un worker du runtime async.
    let bytes = tauri::async_runtime::spawn_blocking(move || {
        STANDARD.decode(audio_b64).map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())??;

    let ext = extension
        .unwrap_or_default()
        .trim_start_matches('.')
        .to_ascii_lowercase();

    // Format lisible en Rust : le décodage et le rééchantillonnage (sinc
    // fenêtré) remplacent ceux de la WebView — pas de float32 stéréo complet
    // en mémoire, pas de WAV réécrit en JavaScript.
    let (wav, duration_sec) = if NATIVE_AUDIO_EXT.contains(&ext.as_str()) {
        let decoded = tauri::async_runtime::spawn_blocking(move || {
            audio_import::bytes_to_wav16k(bytes, &ext)
        })
        .await
        .map_err(|e| e.to_string())?
        .map_err(|e| format!("AUDIO_DECODE:{e}"))?;
        (decoded.wav, decoded.duration_sec)
    } else {
        // WAV 16 kHz mono produit par la WebView (micro, Opus, WebM…).
        // On le relit avec le même analyseur que le moteur pour valider
        // l'en-tête et mesurer la durée réelle : le bloc `data` n'est pas
        // toujours à 44 octets (extension, blocs supplémentaires…).
        let (bytes, duration_sec) = tauri::async_runtime::spawn_blocking(move || {
            let duration_sec = wav_duration_sec(&bytes)?;
            Ok::<(Vec<u8>, f32), String>((bytes, duration_sec))
        })
        .await
        .map_err(|e| e.to_string())??;
        (bytes, duration_sec)
    };

    let text = transcribe_wav(&app, state.inner(), model, wav, chunk_secs).await?;
    Ok(LocalTranscript { text, duration_sec })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// WAV PCM 16 bits mono avec un bloc `LIST` avant `data` : l'en-tête
    /// dépasse 44 octets, ce que l'ancien calcul de durée ignorait.
    fn wav_avec_bloc_list(samples: usize, rate: u32) -> Vec<u8> {
        let data_len = (samples * 2) as u32;
        let list = b"LIST\x04\x00\x00\x00INFO";
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(48 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
        wav.extend_from_slice(&1u16.to_le_bytes()); // mono
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * 2).to_le_bytes());
        wav.extend_from_slice(&2u16.to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(list);
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        wav.resize(wav.len() + data_len as usize, 0);
        wav
    }

    #[test]
    fn duree_d_un_wav_a_en_tete_non_canonique() {
        let wav = wav_avec_bloc_list(16_000, 16_000);
        let duration = wav_duration_sec(&wav).unwrap();
        assert!((duration - 1.0).abs() < 1e-3, "{duration}");
        // L'ancien calcul (len - 44) aurait compté les octets du bloc LIST.
        assert!(duration < 1.02);
    }

    #[test]
    fn refuse_un_wav_sans_bloc_data() {
        assert!(wav_duration_sec(b"RIFF\x04\x00\x00\x00WAVE").is_err());
    }
}

/// Valide un WAV produit par la WebView et en renvoie la durée réelle.
///
/// Réutilise l'analyseur du moteur : le bloc `data` n'est pas forcément à
/// l'offset 44 (blocs `LIST`/`fact`, en-tête étendu…).
fn wav_duration_sec(wav: &[u8]) -> Result<f32, String> {
    let (samples, rate) = ctc::parse_wav(wav).map_err(|e| format!("AUDIO_DECODE:{e}"))?;
    if rate == 0 {
        return Err("AUDIO_DECODE:Fréquence d'échantillonnage nulle".into());
    }
    Ok(samples.len() as f32 / rate as f32)
}

/// Transcrit un WAV déjà décodé (PCM 16 bits mono 16 kHz).
///
/// Séparé de `transcribe_local` pour que le Labo fournisse ses octets après un
/// décodage natif (voir `audio_import`) sans repasser l'audio par l'IPC.
pub async fn transcribe_wav(
    app: &AppHandle,
    state: &LocalState,
    model: String,
    wav: Vec<u8>,
    chunk_secs: Option<f32>,
) -> Result<String, String> {
    let dir = model_dir(app, &model)?;
    let slot = state.slot.clone();
    let mode = state
        .device_mode
        .lock()
        .map_err(|_| "Verrou device_mode indisponible".to_string())?
        .clone();
    let threads = *state
        .cpu_threads
        .lock()
        .map_err(|_| "Verrou cpu_threads indisponible".to_string())?;
    let lm_params = *state
        .lm_params
        .lock()
        .map_err(|_| "Verrou lm_params indisponible".to_string())?;
    // Génération de cette transcription : `cancel_transcription` invalide les anciennes.
    let my_id = {
        let mut g = state
            .run_id
            .lock()
            .map_err(|_| "Verrou run_id indisponible".to_string())?;
        *g += 1;
        *g
    };
    let run_id = state.run_id.clone();
    // Durée max par morceau (réglable dans Paramètres), bornée pour rester raisonnable.
    let chunk_secs = chunk_secs.unwrap_or(MAX_CHUNK_SECS).clamp(5.0, 120.0);
    let app = app.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        let mut guard = slot
            .lock()
            .map_err(|_| "Verrou du modèle indisponible".to_string())?;
        ensure_loaded(&mut guard, &dir, &model, &mode, threads)?;
        let loaded = guard.as_mut().ok_or("Aucun modèle chargé")?;
        transcribe_blocking(loaded, &wav, chunk_secs, lm_params, &app, &|| {
            run_id.lock().map(|g| *g != my_id).unwrap_or(false)
        })
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Interrompt la transcription locale en cours après le morceau courant.
/// Sans effet s'il n'y en a pas (la prochaine transcription repart d'un id frais).
#[tauri::command]
pub async fn cancel_transcription(state: State<'_, LocalState>) -> Result<(), String> {
    *state
        .run_id
        .lock()
        .map_err(|_| "Verrou run_id indisponible".to_string())? += 1;
    Ok(())
}

/// Importe un dossier exporté (model.onnx, vocab.json, meta.json) dans le dossier des modèles.
/// mode = "copy" (copie le modèle dans l'appli) ou "link" (lien : le dossier d'origine doit rester en place).
#[tauri::command]
pub async fn import_local_model(
    app: AppHandle,
    source: String,
    mode: String,
) -> Result<String, String> {
    let src = PathBuf::from(&source);
    if !src.is_dir() || !fsops::has_model_files(&src) {
        return Err(
            "Ce dossier n'est pas un modèle local reconnu (Wav2Vec2, Zipformer ou Whisper)".into(),
        );
    }
    let name = src
        .file_name()
        .ok_or("Nom de dossier invalide")?
        .to_string_lossy()
        .to_string();
    let dst = model_dir(&app, &name)?;
    if fs::symlink_metadata(&dst).is_ok() {
        return Err(format!(
            "Un modèle nommé « {name} » existe déjà : retire-le d'abord"
        ));
    }
    let root = models_root(&app)?;

    tauri::async_runtime::spawn_blocking(move || -> Result<String, String> {
        if mode == "link" {
            fsops::link_dir(&src, &dst)?;
        } else {
            fsops::copy_model(&src, &root, &name, &dst)?;
        }
        Ok(name)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Décharge le modèle local (libère la RAM). Si `model` est donné, ne décharge
/// que si c'est lui qui est chargé. Renvoie si un modèle était chargé.
#[tauri::command]
pub async fn unload_local_model(
    state: State<'_, LocalState>,
    model: Option<String>,
) -> Result<bool, String> {
    let slot = state.slot.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<bool, String> {
        let mut guard = slot
            .lock()
            .map_err(|_| "Verrou du modèle indisponible".to_string())?;
        if let Some(name) = model
            && guard.as_ref().is_some_and(|l| l.name != name)
        {
            return Ok(false);
        }
        let was = guard.is_some();
        *guard = None;
        Ok(was)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Retire un modèle de l'appli. Pour un lien, seul le lien est supprimé.
#[tauri::command]
pub async fn remove_local_model(
    app: AppHandle,
    state: State<'_, LocalState>,
    model: String,
) -> Result<(), String> {
    let dir = model_dir(&app, &model)?;
    let slot = state.slot.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let mut guard = slot
            .lock()
            .map_err(|_| "Verrou du modèle indisponible".to_string())?;
        if guard.as_ref().is_some_and(|l| l.name == model) {
            *guard = None; // libère le fichier avant de le supprimer
        }
        fsops::remove_model(&dir)
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Choisit le périphérique : "auto" (GPU si disponible, sinon CPU),
/// "gpu" (GPU requis), "cpu" (universel). Le modèle chargé est libéré si le
/// choix change réellement, pour que le prochain chargement l'applique.
///
/// Idempotent : au rechargement de la WebView, `engines.init()` réapplique les
/// mêmes réglages ; ne pas vider le slot dans ce cas, sinon le modèle serait
/// rechargé depuis le disque et la VRAM perdue.
#[tauri::command]
pub async fn set_local_device(state: State<'_, LocalState>, device: String) -> Result<(), String> {
    // Valide le mode
    let valid_modes = ["auto", "gpu", "cpu"];
    if !valid_modes.contains(&device.as_str()) {
        return Err(format!(
            "Mode invalide : {device}. Modes valides : {}",
            valid_modes.join(", ")
        ));
    }

    let changed = {
        let mut mode = state
            .device_mode
            .lock()
            .map_err(|_| "Verrou device_mode indisponible".to_string())?;
        if *mode == device {
            false
        } else {
            *mode = device;
            true
        }
    };
    if !changed {
        return Ok(());
    }

    let slot = state.slot.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let mut guard = slot
            .lock()
            .map_err(|_| "Verrou du modèle indisponible".to_string())?;
        *guard = None;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

/// Choisit les threads CPU des sessions ONNX : 0 = défaut ORT, sinon 1–64.
/// Le modèle chargé est libéré si la valeur change réellement, pour que le
/// prochain chargement l'applique. Idempotent (même principe que
/// `set_local_device`).
/// Règle les paramètres de décodage KenLM (poids, bonus mot, taille du
/// faisceau). Appliqués immédiatement (sans recharger le modèle ONNX).
#[tauri::command]
pub fn set_local_lm_params(
    state: State<'_, LocalState>,
    lm_weight: f32,
    lm_word_bonus: f32,
    lm_beam_size: u32,
) -> Result<(), String> {
    if !lm_weight.is_finite() || !(0.0..=5.0).contains(&lm_weight) {
        return Err(format!(
            "Poids LM invalide : {lm_weight} (attendu entre 0 et 5)"
        ));
    }
    if !lm_word_bonus.is_finite() || !(-10.0..=10.0).contains(&lm_word_bonus) {
        return Err(format!(
            "Bonus mot invalide : {lm_word_bonus} (attendu entre -10 et 10)"
        ));
    }
    if !(1..=32).contains(&lm_beam_size) {
        return Err(format!(
            "Taille de faisceau invalide : {lm_beam_size} (attendu entre 1 et 32)"
        ));
    }
    *state
        .lm_params
        .lock()
        .map_err(|_| "Verrou lm_params indisponible".to_string())? = LmParams {
        weight: lm_weight,
        word_bonus: lm_word_bonus,
        beam_size: lm_beam_size as usize,
    };
    Ok(())
}

#[tauri::command]
pub async fn set_cpu_threads(state: State<'_, LocalState>, threads: u32) -> Result<(), String> {
    if threads > 64 {
        return Err(format!(
            "Nombre de threads invalide : {threads} (0 = auto, max 64)"
        ));
    }
    let desired = if threads == 0 {
        None
    } else {
        Some(threads as usize)
    };
    let changed = {
        let mut current = state
            .cpu_threads
            .lock()
            .map_err(|_| "Verrou cpu_threads indisponible".to_string())?;
        if *current == desired {
            false
        } else {
            *current = desired;
            true
        }
    };
    if !changed {
        return Ok(());
    }

    let slot = state.slot.clone();
    tauri::async_runtime::spawn_blocking(move || -> Result<(), String> {
        let mut guard = slot
            .lock()
            .map_err(|_| "Verrou du modèle indisponible".to_string())?;
        *guard = None;
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}
