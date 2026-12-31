//! Moteur Whisper (export Optimum ONNX) : log-mel Slaney, décodeur
//! encodeur-décodeur avec cache KV, décodage glouton des tokens.

use std::collections::{HashMap, HashSet};
use std::f32::consts::PI;
use std::fs;
use std::path::Path;
use std::sync::Arc;

use ort::session::{Session, SessionInputValue};
use ort::value::{DynValue, Tensor, TensorElementType, ValueType};
use realfft::{RealFftPlanner, RealToComplex};
use serde_json::Value as Json;

const SAMPLE_RATE: u32 = 16_000;
const N_FFT: usize = 400;
const HOP_LENGTH: usize = 160;
const N_SAMPLES: usize = 30 * SAMPLE_RATE as usize; // 480 000
const NUM_FRAMES: usize = N_SAMPLES / HOP_LENGTH; // 3 000
const FFT_BINS: usize = N_FFT / 2 + 1; // 201
const MEL_FLOOR: f32 = 1e-10;

// ---------------------------------------------------------------------------
// Caractéristiques log-mel (WhisperFeatureExtractor)
// ---------------------------------------------------------------------------

fn slaney_hz_to_mel(freq: f64) -> f64 {
    if freq >= 1000.0 {
        15.0 + (freq / 1000.0).ln() * (27.0 / 6.4_f64.ln())
    } else {
        3.0 * freq / 200.0
    }
}

fn slaney_mel_to_hz(mel: f64) -> f64 {
    if mel >= 15.0 {
        1000.0 * ((mel - 15.0) * (6.4_f64.ln() / 27.0)).exp()
    } else {
        200.0 * mel / 3.0
    }
}

fn slaney_mel_filters(num_mel: usize) -> Vec<Vec<f32>> {
    let mel_min = slaney_hz_to_mel(0.0);
    let mel_max = slaney_hz_to_mel(8000.0);
    let mut filter_freqs = Vec::with_capacity(num_mel + 2);
    for i in 0..num_mel + 2 {
        let mel = mel_min + (mel_max - mel_min) * i as f64 / (num_mel as f64 + 1.0);
        filter_freqs.push(slaney_mel_to_hz(mel));
    }
    let fft_freqs: Vec<f64> = (0..FFT_BINS)
        .map(|i| 8000.0 * i as f64 / (FFT_BINS as f64 - 1.0))
        .collect();
    let mut rows = Vec::with_capacity(num_mel);
    for m in 0..num_mel {
        let up = filter_freqs[m];
        let center = filter_freqs[m + 1];
        let down = filter_freqs[m + 2];
        let enorm = if down > up { 2.0 / (down - up) } else { 0.0 };
        let mut row = vec![0.0f32; FFT_BINS];
        for (k, &f) in fft_freqs.iter().enumerate() {
            let w = if f >= up && f <= center && center > up {
                (f - up) / (center - up)
            } else if f > center && f <= down && down > center {
                (down - f) / (down - center)
            } else {
                0.0
            };
            row[k] = (w * enorm) as f32;
        }
        rows.push(row);
    }
    rows
}

fn hann_window() -> Vec<f32> {
    (0..N_FFT)
        .map(|i| 0.5 - 0.5 * (2.0 * PI * i as f32 / N_FFT as f32).cos())
        .collect()
}

pub struct WhisperFeatures {
    num_mel_bins: usize,
    window: Vec<f32>,
    filters: Vec<Vec<f32>>,
    fft: Arc<dyn RealToComplex<f32>>,
}

impl WhisperFeatures {
    pub fn new(num_mel_bins: usize) -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(N_FFT);
        Self {
            num_mel_bins,
            window: hann_window(),
            filters: slaney_mel_filters(num_mel_bins),
            fft,
        }
    }

    /// Renvoie les caractéristiques au format `[mel][frames]` aplati.
    pub fn extract(&self, audio: &[f32]) -> Vec<f32> {
        // Troncature / complétion à 30 s de silence.
        let mut base = vec![0.0f32; N_SAMPLES];
        let n_copy = audio.len().min(N_SAMPLES);
        base[..n_copy].copy_from_slice(&audio[..n_copy]);

        let pad = N_FFT / 2;
        let mut frame_input = vec![0.0f32; N_FFT];
        let mut spectrum = vec![realfft::num_complex::Complex::new(0.0f32, 0.0f32); FFT_BINS];
        let mut power = vec![0.0f32; FFT_BINS];
        let mut feats = vec![0.0f32; self.num_mel_bins * NUM_FRAMES];
        let mut max_log = f32::NEG_INFINITY;
        let n_i = N_SAMPLES as isize;

        for frame in 0..NUM_FRAMES {
            let start = frame as isize * HOP_LENGTH as isize - pad as isize;
            for (j, dst) in frame_input.iter_mut().enumerate() {
                let p = start + j as isize;
                let idx = if p < 0 {
                    (-p) as usize
                } else if p >= n_i {
                    (2 * n_i - 2 - p) as usize
                } else {
                    p as usize
                };
                *dst = base[idx] * self.window[j];
            }
            self.fft
                .process(&mut frame_input, &mut spectrum)
                .expect("FFT de taille fixe 400");
            for k in 0..FFT_BINS {
                let c = spectrum[k];
                power[k] = c.re * c.re + c.im * c.im;
            }
            for m in 0..self.num_mel_bins {
                let filter = &self.filters[m];
                let mut energy = 0.0f32;
                for k in 0..FFT_BINS {
                    energy += filter[k] * power[k];
                }
                let v = energy.max(MEL_FLOOR).log10();
                feats[m * NUM_FRAMES + frame] = v;
                if v > max_log {
                    max_log = v;
                }
            }
        }

        let threshold = max_log - 8.0;
        for v in feats.iter_mut() {
            *v = ((*v).max(threshold) + 4.0) / 4.0;
        }
        feats
    }
}

// ---------------------------------------------------------------------------
// Tokenizer Whisper (tokenizer.json, BPE byte-level + tokens ajoutés)
// ---------------------------------------------------------------------------

fn gpt2_byte_decoder() -> HashMap<char, u8> {
    let mut bytes: Vec<u8> = Vec::new();
    bytes.extend(b'!'..=b'~');
    bytes.extend(0xA1..=0xAC);
    bytes.extend(0xAE..=0xFF);
    let mut chars: Vec<u32> = bytes.iter().map(|&b| b as u32).collect();
    let mut n = 0u32;
    for b in 0..=255u8 {
        if !bytes.contains(&b) {
            bytes.push(b);
            chars.push(256 + n);
            n += 1;
        }
    }
    chars
        .into_iter()
        .zip(bytes)
        .filter_map(|(c, b)| char::from_u32(c).map(|ch| (ch, b)))
        .collect()
}

pub struct WhisperTokenizer {
    id_to_token: HashMap<i64, String>,
    content_to_id: HashMap<String, i64>,
    skip: HashSet<i64>,
    byte_decoder: HashMap<char, u8>,
}

impl WhisperTokenizer {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = fs::read_to_string(path)
            .map_err(|e| format!("Lecture de {} impossible : {e}", path.display()))?;
        let json: Json = serde_json::from_str(&text)
            .map_err(|e| format!("{} : JSON invalide ({e})", path.display()))?;

        let mut id_to_token: HashMap<i64, String> = HashMap::new();
        let mut content_to_id: HashMap<String, i64> = HashMap::new();

        if let Some(vocab) = json.pointer("/model/vocab").and_then(|v| v.as_object()) {
            for (tok, idv) in vocab {
                if let Some(id) = idv.as_i64() {
                    id_to_token.insert(id, tok.clone());
                    content_to_id.entry(tok.clone()).or_insert(id);
                }
            }
        }

        let mut skip = HashSet::new();
        if let Some(arr) = json.get("added_tokens").and_then(|v| v.as_array()) {
            for item in arr {
                let Some(id) = item.get("id").and_then(|v| v.as_i64()) else {
                    continue;
                };
                let content = item.get("content").and_then(|v| v.as_str()).unwrap_or("");
                let special = item
                    .get("special")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if !content.is_empty() {
                    id_to_token.insert(id, content.to_string());
                    content_to_id.insert(content.to_string(), id);
                }
                if special || (content.starts_with("<|") && content.ends_with("|>")) {
                    skip.insert(id);
                }
            }
        }

        if id_to_token.is_empty() {
            return Err("tokenizer.json ne contient pas de vocabulaire".into());
        }

        Ok(Self {
            id_to_token,
            content_to_id,
            skip,
            byte_decoder: gpt2_byte_decoder(),
        })
    }

    pub fn id_of(&self, content: &str) -> Option<i64> {
        self.content_to_id.get(content).copied()
    }

    /// Langues déclarées par les tokens ajoutés (`<|fr|>`, `<|en|>`…).
    pub fn discovered_languages(&self) -> HashMap<String, i64> {
        let mut out = HashMap::new();
        for (tok, &id) in &self.content_to_id {
            if let Some(inner) = tok.strip_prefix("<|").and_then(|s| s.strip_suffix("|>"))
                && (2..=3).contains(&inner.len())
                && inner.bytes().all(|b| b.is_ascii_lowercase())
            {
                out.insert(tok.clone(), id);
            }
        }
        out
    }

    pub fn decode(&self, ids: &[i64]) -> String {
        let mut bytes: Vec<u8> = Vec::new();
        for &id in ids {
            if self.skip.contains(&id) {
                continue;
            }
            let Some(tok) = self.id_to_token.get(&id) else {
                continue;
            };
            for ch in tok.chars() {
                if let Some(&b) = self.byte_decoder.get(&ch) {
                    bytes.push(b);
                } else {
                    let mut buf = [0u8; 4];
                    bytes.extend_from_slice(ch.encode_utf8(&mut buf).as_bytes());
                }
            }
        }
        String::from_utf8_lossy(&bytes).into_owned()
    }
}

// ---------------------------------------------------------------------------
// Configuration et plan de prompt
// ---------------------------------------------------------------------------

fn load_json(path: &Path) -> Result<Json, String> {
    let text = fs::read_to_string(path)
        .map_err(|e| format!("Lecture de {} impossible : {e}", path.display()))?;
    serde_json::from_str(&text).map_err(|e| format!("{} : JSON invalide ({e})", path.display()))
}

/// Champ de `primary` s'il est présent (même `null`), sinon de `fallback`.
fn field<'a>(primary: &'a Json, fallback: &'a Json, key: &str) -> Option<&'a Json> {
    primary
        .as_object()
        .and_then(|o| o.get(key))
        .or_else(|| fallback.get(key))
}

fn as_i64(v: Option<&Json>) -> Option<i64> {
    v.and_then(|v| v.as_i64())
}

fn parse_id_list(v: Option<&Json>) -> Vec<i64> {
    v.and_then(|v| v.as_array())
        .map(|a| a.iter().filter_map(|x| x.as_i64()).collect())
        .unwrap_or_default()
}

fn parse_map(v: Option<&Json>) -> HashMap<String, i64> {
    let mut out = HashMap::new();
    if let Some(obj) = v.and_then(|v| v.as_object()) {
        for (k, val) in obj {
            if let Some(id) = val.as_i64() {
                out.insert(k.clone(), id);
            }
        }
    }
    out
}

#[derive(Debug, Clone)]
struct WhisperRuntimeConfig {
    num_mel_bins: usize,
    max_target_positions: usize,
    decoder_start_token_id: i64,
    eos_token_id: i64,
    is_multilingual: bool,
    language_id: Option<i64>,
    task_id: Option<i64>,
    no_timestamps_id: Option<i64>,
    lang_ids: Vec<i64>,
    suppress_tokens: Vec<i64>,
    begin_suppress_tokens: Vec<i64>,
    decoder_attention_heads: usize,
    head_dim: usize,
}

impl WhisperRuntimeConfig {
    fn load(
        config_path: &Path,
        gen_path: Option<&Path>,
        tok: &WhisperTokenizer,
    ) -> Result<Self, String> {
        let cfg = load_json(config_path)?;
        let empty = Json::Object(Default::default());
        let gen_cfg = match gen_path {
            Some(p) => load_json(p)?,
            None => empty,
        };
        let gen_cfg = &gen_cfg;
        let cfg = &cfg;

        let num_mel_bins = as_i64(field(gen_cfg, cfg, "num_mel_bins"))
            .or_else(|| as_i64(field(gen_cfg, cfg, "feature_size")))
            .unwrap_or(80)
            .max(1) as usize;
        let max_target_positions = as_i64(cfg.get("max_target_positions"))
            .or_else(|| as_i64(gen_cfg.get("max_length")))
            .or_else(|| as_i64(cfg.get("max_length")))
            .unwrap_or(448)
            .max(1) as usize;
        let decoder_start_token_id = as_i64(field(gen_cfg, cfg, "decoder_start_token_id"))
            .or_else(|| tok.id_of("<|startoftranscript|>"))
            .unwrap_or(50258);
        let eos_token_id = field(gen_cfg, cfg, "eos_token_id")
            .and_then(|v| {
                v.as_i64()
                    .or_else(|| v.as_array().and_then(|a| a.first()?.as_i64()))
            })
            .or_else(|| tok.id_of("<|endoftext|>"))
            .unwrap_or(50257);

        let mut lang_to_id = parse_map(field(gen_cfg, cfg, "lang_to_id"));
        if lang_to_id.is_empty() {
            lang_to_id = tok.discovered_languages();
        }
        let mut lang_ids: Vec<i64> = lang_to_id.values().copied().collect();
        lang_ids.sort_unstable();
        lang_ids.dedup();

        let mut task_to_id = parse_map(field(gen_cfg, cfg, "task_to_id"));
        if let Some(id) = tok.id_of("<|transcribe|>") {
            task_to_id.entry("transcribe".to_string()).or_insert(id);
        }
        if let Some(id) = tok.id_of("<|translate|>") {
            task_to_id.entry("translate".to_string()).or_insert(id);
        }

        let is_multilingual = field(gen_cfg, cfg, "is_multilingual")
            .and_then(|v| v.as_bool())
            .unwrap_or(!lang_ids.is_empty());

        let mut no_timestamps_id = as_i64(field(gen_cfg, cfg, "no_timestamps_token_id"))
            .or_else(|| tok.id_of("<|notimestamps|>"));

        // forced_decoder_ids : présent dans generation_config.json sinon config.json.
        let mut forced_language: Option<i64> = None;
        let mut forced_language_auto = false;
        let mut forced_task: Option<i64> = None;
        let forced = gen_cfg
            .as_object()
            .and_then(|o| o.get("forced_decoder_ids"))
            .or_else(|| cfg.get("forced_decoder_ids"));
        if let Some(arr) = forced.and_then(|v| v.as_array()) {
            for item in arr {
                let Some(pair) = item.as_array() else {
                    continue;
                };
                if pair.len() != 2 {
                    continue;
                }
                let Some(index) = pair[0].as_i64() else {
                    continue;
                };
                match index {
                    1 => {
                        if let Some(id) = pair[1].as_i64() {
                            if id >= 0 {
                                forced_language = Some(id);
                            }
                        } else if pair[1].is_null() {
                            forced_language_auto = true;
                        }
                    }
                    2 => {
                        if let Some(id) = pair[1].as_i64()
                            && id >= 0
                        {
                            forced_task = Some(id);
                        }
                    }
                    3 => {
                        if no_timestamps_id.is_none()
                            && let Some(id) = pair[1].as_i64()
                            && id >= 0
                        {
                            no_timestamps_id = Some(id);
                        }
                    }
                    _ => {}
                }
            }
        }

        let mut language_id = None;
        if let Some(lang_val) = field(gen_cfg, cfg, "language").filter(|v| !v.is_null()) {
            if let Some(s) = lang_val.as_str() {
                let code = s
                    .trim()
                    .trim_start_matches("<|")
                    .trim_end_matches("|>")
                    .to_ascii_lowercase();
                let token = format!("<|{code}|>");
                language_id = lang_to_id.get(&token).copied();
                if language_id.is_none() {
                    return Err(format!(
                        "config.json/generation_config.json : langue « {s} » absente du tokenizer"
                    ));
                }
            } else if let Some(id) = lang_val.as_i64() {
                language_id = Some(id);
            }
        }
        if language_id.is_none() {
            language_id = forced_language;
        }
        let _ = forced_language_auto;
        // Sans langue explicite, un modèle multilingue la détecte sur <|sot|>.
        if is_multilingual && language_id.is_none() && lang_ids.is_empty() {
            return Err("Modèle Whisper multilingue sans tokens de langue".into());
        }

        let task_id = field(gen_cfg, cfg, "task")
            .and_then(|v| v.as_str())
            .and_then(|s| task_to_id.get(&s.to_ascii_lowercase()).copied())
            .or(forced_task)
            .or_else(|| task_to_id.get("transcribe").copied());

        let suppress_tokens = {
            let from_gen = gen_cfg.as_object().and_then(|o| o.get("suppress_tokens"));
            parse_id_list(from_gen.or_else(|| cfg.get("suppress_tokens")))
        };
        let begin_suppress_tokens = {
            let from_gen = gen_cfg
                .as_object()
                .and_then(|o| o.get("begin_suppress_tokens"));
            parse_id_list(from_gen.or_else(|| cfg.get("begin_suppress_tokens")))
        };

        let heads = as_i64(cfg.get("decoder_attention_heads"))
            .or_else(|| as_i64(cfg.get("encoder_attention_heads")))
            .ok_or("config.json : decoder_attention_heads manquant")?
            .max(1) as usize;
        let d_model = as_i64(cfg.get("d_model"))
            .or_else(|| as_i64(cfg.get("hidden_size")))
            .ok_or("config.json : d_model manquant")?
            .max(1) as usize;
        let head_dim = (d_model / heads).max(1);

        Ok(Self {
            num_mel_bins,
            max_target_positions,
            decoder_start_token_id,
            eos_token_id,
            is_multilingual,
            language_id,
            task_id,
            no_timestamps_id,
            lang_ids,
            suppress_tokens,
            begin_suppress_tokens,
            decoder_attention_heads: heads,
            head_dim,
        })
    }
}

// ---------------------------------------------------------------------------
// Moteur
// ---------------------------------------------------------------------------

pub enum WhisperDecoderSessions {
    Merged(Session),
    Separate { prefill: Session, step: Session },
}

struct EncoderInfo {
    input_name: String,
    /// true si l'entrée attend `[1, frames, mel]` au lieu de `[1, mel, frames]`.
    frames_major: bool,
}

pub struct WhisperEngine {
    encoder: Session,
    decoder: WhisperDecoderSessions,
    features: WhisperFeatures,
    tokenizer: WhisperTokenizer,
    cfg: WhisperRuntimeConfig,
    encoder_info: EncoderInfo,
}

fn tensor_shape(v: &DynValue) -> Result<Vec<i64>, String> {
    match v.dtype() {
        ValueType::Tensor { shape, .. } => Ok(shape.iter().copied().collect()),
        _ => Err("Valeur ONNX non tensorielle".into()),
    }
}

fn make_i64_tensor(shape: Vec<usize>, data: Vec<i64>) -> Result<DynValue, String> {
    Tensor::from_array((shape, data))
        .map(|t| t.into_dyn())
        .map_err(|e| format!("Tenseur int64 : {e}"))
}

fn make_f32_tensor(shape: Vec<usize>, data: Vec<f32>) -> Result<DynValue, String> {
    Tensor::from_array((shape, data))
        .map(|t| t.into_dyn())
        .map_err(|e| format!("Tenseur float32 : {e}"))
}

fn make_int_values(
    values: Vec<i64>,
    shape: Vec<usize>,
    ty: TensorElementType,
) -> Result<DynValue, String> {
    match ty {
        TensorElementType::Int64 => make_i64_tensor(shape, values),
        TensorElementType::Int32 => Tensor::from_array((
            shape,
            values.into_iter().map(|v| v as i32).collect::<Vec<_>>(),
        ))
        .map(|t| t.into_dyn())
        .map_err(|e| format!("Tenseur int32 : {e}")),
        other => Err(format!("Type entier non pris en charge : {other:?}")),
    }
}

fn outlet_tensor_type(
    outlet: &ort::value::Outlet,
) -> Result<(TensorElementType, Vec<i64>, Vec<String>), String> {
    match outlet.dtype() {
        ValueType::Tensor {
            ty,
            shape,
            dimension_symbols,
        } => Ok((
            *ty,
            shape.iter().copied().collect(),
            dimension_symbols.iter().cloned().collect(),
        )),
        _ => Err(format!(
            "L'entrée ONNX {} n'est pas un tenseur",
            outlet.name()
        )),
    }
}

/// Résout la forme d'un cache vide à partir des métadonnées de session.
fn empty_cache_shape(
    name: &str,
    shape: &[i64],
    symbols: &[String],
    cfg: &WhisperRuntimeConfig,
) -> Vec<usize> {
    let heads = cfg.decoder_attention_heads;
    let head_dim = cfg.head_dim;
    shape
        .iter()
        .enumerate()
        .map(|(i, &d)| {
            if d > 0 {
                return d as usize;
            }
            let sym = symbols
                .get(i)
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            if sym.contains("batch") && sym.contains("head") {
                return heads;
            }
            if sym.contains("batch") {
                return 1;
            }
            if sym.contains("dim") || sym.contains("hidden") {
                return head_dim;
            }
            if sym.contains("head") {
                return heads;
            }
            if sym.contains("past") || sym.contains("seq") || sym.contains("len") {
                return 0;
            }
            // Repli selon le rang standard [batch, heads, seq, head_dim].
            match shape.len() {
                4 => match i {
                    0 => 1,
                    1 => heads,
                    3 => head_dim,
                    _ => 0,
                },
                3 => match i {
                    0 => heads,
                    2 => head_dim,
                    _ => 0,
                },
                _ => {
                    let _ = name;
                    0
                }
            }
        })
        .collect()
}

impl WhisperEngine {
    pub fn new(
        encoder: Session,
        decoder: WhisperDecoderSessions,
        config_path: &Path,
        tokenizer_path: &Path,
        generation_config_path: Option<&Path>,
    ) -> Result<Self, String> {
        let tokenizer = WhisperTokenizer::load(tokenizer_path)?;
        let cfg = WhisperRuntimeConfig::load(config_path, generation_config_path, &tokenizer)?;
        let encoder_inputs = encoder.inputs();
        let Some(first) = encoder_inputs.first() else {
            return Err("Modèle Whisper : l'encodeur n'a aucune entrée".into());
        };
        let input_name = first.name().to_string();
        let (_, shape, symbols) = outlet_tensor_type(first)?;
        let frames_major = {
            // Forme standard [batch, mel, frames]. Si les dimensions fixes
            // indiquent l'inverse, on transpose.
            let dim1 = shape.get(1).copied();
            let dim2 = shape.get(2).copied();
            let sym1 = symbols
                .get(1)
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let sym2 = symbols
                .get(2)
                .map(|s| s.to_ascii_lowercase())
                .unwrap_or_default();
            let d1_mel = dim1 == Some(cfg.num_mel_bins as i64);
            let d2_mel = dim2 == Some(cfg.num_mel_bins as i64);
            if d2_mel && !d1_mel {
                true
            } else if d1_mel && !d2_mel {
                false
            } else if sym2.contains("mel") || sym2.contains("feature") {
                true
            } else if sym1.contains("mel") || sym1.contains("feature") {
                false
            } else {
                false
            }
        };

        let features = WhisperFeatures::new(cfg.num_mel_bins);
        Ok(Self {
            encoder,
            decoder,
            features,
            tokenizer,
            cfg,
            encoder_info: EncoderInfo {
                input_name,
                frames_major,
            },
        })
    }

    fn run_encoder(&mut self, audio: &[f32]) -> Result<(DynValue, usize), String> {
        let feats = self.features.extract(audio);
        let mel = self.cfg.num_mel_bins;
        let data = if self.encoder_info.frames_major {
            let mut t = vec![0.0f32; feats.len()];
            for m in 0..mel {
                for f in 0..NUM_FRAMES {
                    t[f * mel + m] = feats[m * NUM_FRAMES + f];
                }
            }
            t
        } else {
            feats
        };
        let shape = if self.encoder_info.frames_major {
            vec![1usize, NUM_FRAMES, mel]
        } else {
            vec![1usize, mel, NUM_FRAMES]
        };
        let input = make_f32_tensor(shape, data)?;
        let outputs = self
            .encoder
            .run(vec![(
                self.encoder_info.input_name.clone(),
                SessionInputValue::from(input),
            )])
            .map_err(|e| format!("Encodeur Whisper : {e}"))?;
        let mut outs: Vec<(String, DynValue)> = outputs
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();
        if outs.is_empty() {
            return Err("Encodeur Whisper : aucune sortie".into());
        }
        let idx = outs
            .iter()
            .position(|(k, _)| k.contains("last_hidden_state"))
            .unwrap_or(0);
        let (_, hidden) = outs.swap_remove(idx);
        let shape = tensor_shape(&hidden)?;
        let enc_seq_len = match shape.as_slice() {
            [_, seq, _] => (*seq).max(0) as usize,
            _ if shape.len() >= 2 => shape[shape.len() - 2].max(0) as usize,
            _ => 0,
        };
        if enc_seq_len == 0 {
            return Err("Encodeur Whisper : sortie de longueur nulle".into());
        }
        Ok((hidden, enc_seq_len))
    }

    /// Exécute un pas du décodeur (préremplissage ou génération).
    ///
    /// `cache` est mis à jour en place avec les tenseurs `present.*` renommés
    /// en `past_key_values.*`. Renvoie les logits du dernier token d'entrée.
    #[allow(clippy::too_many_arguments)]
    fn decoder_run(
        session: &mut Session,
        tokens: &[i64],
        enc_hidden: &DynValue,
        enc_seq_len: usize,
        cache: &mut HashMap<String, DynValue>,
        past_len: usize,
        cfg: &WhisperRuntimeConfig,
    ) -> Result<Vec<f32>, String> {
        if tokens.is_empty() {
            return Err("Décodeur Whisper : séquence de tokens vide".into());
        }
        let had_cache = !cache.is_empty();
        let seq_len = tokens.len();

        // Prépare les entrées attendues par la session.
        struct InputSpec {
            name: String,
            kind: InputKind,
        }
        enum InputKind {
            InputIds,
            EncoderHidden,
            Past,
            UseCacheBranch,
            AttentionMask,
            EncoderAttentionMask,
            PositionIds,
            NumLogitsToKeep,
        }

        let mut specs: Vec<InputSpec> = Vec::new();
        for outlet in session.inputs() {
            let name = outlet.name().to_string();
            let kind = if name == "input_ids" {
                InputKind::InputIds
            } else if name == "past_key_values" || name.starts_with("past_key_values.") {
                InputKind::Past
            } else if name == "use_cache_branch" {
                InputKind::UseCacheBranch
            } else if name == "attention_mask" || name == "decoder_attention_mask" {
                InputKind::AttentionMask
            } else if name == "encoder_attention_mask" {
                InputKind::EncoderAttentionMask
            } else if name == "position_ids" {
                InputKind::PositionIds
            } else if name == "num_logits_to_keep" {
                InputKind::NumLogitsToKeep
            } else if name == "encoder_hidden_states"
                || name == "last_hidden_state"
                || name == "encoder_outputs"
            {
                InputKind::EncoderHidden
            } else {
                // Entrée 3D flottante restante : sortie d'encodeur.
                let (ty, shape, _) = outlet_tensor_type(outlet).unwrap_or((
                    TensorElementType::Float32,
                    Vec::new(),
                    Vec::new(),
                ));
                if ty == TensorElementType::Float32 && shape.len() == 3 {
                    InputKind::EncoderHidden
                } else {
                    return Err(format!(
                        "Décodeur Whisper : entrée ONNX inconnue « {name} »"
                    ));
                }
            };
            specs.push(InputSpec { name, kind });
        }

        // Crée les caches vides manquants (préremplissage d'un décodeur fusionné).
        let mut extras: HashMap<String, DynValue> = HashMap::new();
        for (idx, outlet) in session.inputs().iter().enumerate() {
            let spec = &specs[idx];
            let (ty, shape, symbols) = outlet_tensor_type(outlet)?;
            match spec.kind {
                InputKind::InputIds => {
                    let data = tokens.to_vec();
                    extras.insert(
                        spec.name.clone(),
                        make_int_values(data, vec![1, seq_len], ty)?,
                    );
                }
                InputKind::Past => {
                    if !cache.contains_key(&spec.name) {
                        if ty != TensorElementType::Float32 {
                            return Err(format!(
                                "Décodeur Whisper : cache {} en type non pris en charge ({ty:?})",
                                spec.name
                            ));
                        }
                        let empty_shape = empty_cache_shape(&spec.name, &shape, &symbols, cfg);
                        let count: usize = empty_shape.iter().product();
                        let value = make_f32_tensor(empty_shape, vec![0.0f32; count])?;
                        cache.insert(spec.name.clone(), value);
                    }
                }
                InputKind::UseCacheBranch => {
                    let bool_shape = if shape.is_empty() { vec![] } else { vec![1] };
                    let value = Tensor::from_array((bool_shape, vec![had_cache]))
                        .map(|t| t.into_dyn())
                        .map_err(|e| format!("Tenseur bool : {e}"))?;
                    extras.insert(spec.name.clone(), value);
                }
                InputKind::AttentionMask => {
                    let len = past_len + seq_len;
                    extras.insert(
                        spec.name.clone(),
                        make_int_values(vec![1; len], vec![1, len], ty)?,
                    );
                }
                InputKind::EncoderAttentionMask => {
                    extras.insert(
                        spec.name.clone(),
                        make_int_values(vec![1; enc_seq_len], vec![1, enc_seq_len], ty)?,
                    );
                }
                InputKind::PositionIds => {
                    let vals: Vec<i64> = (past_len..past_len + seq_len).map(|v| v as i64).collect();
                    extras.insert(
                        spec.name.clone(),
                        make_int_values(vals, vec![1, seq_len], ty)?,
                    );
                }
                InputKind::NumLogitsToKeep => {
                    let scalar_shape = if shape.is_empty() { vec![] } else { vec![1] };
                    extras.insert(
                        spec.name.clone(),
                        make_int_values(vec![1], scalar_shape, ty)?,
                    );
                }
                InputKind::EncoderHidden => {}
            }
        }

        let mut inputs: Vec<(String, SessionInputValue<'_>)> = Vec::with_capacity(specs.len());
        for spec in &specs {
            match spec.kind {
                InputKind::EncoderHidden => {
                    inputs.push((spec.name.clone(), SessionInputValue::from(enc_hidden)));
                }
                InputKind::Past => {
                    let val = cache
                        .get(&spec.name)
                        .ok_or_else(|| format!("Cache Whisper manquant : {}", spec.name))?;
                    inputs.push((spec.name.clone(), SessionInputValue::from(val)));
                }
                _ => {
                    let val = extras
                        .remove(&spec.name)
                        .ok_or_else(|| format!("Entrée Whisper non préparée : {}", spec.name))?;
                    inputs.push((spec.name.clone(), SessionInputValue::from(val)));
                }
            }
        }

        let outputs = session
            .run(inputs)
            .map_err(|e| format!("Décodeur Whisper : {e}"))?;
        let outs: Vec<(String, DynValue)> = outputs
            .into_iter()
            .map(|(k, v)| (k.to_string(), v))
            .collect();

        // Extrait les logits du dernier token.
        let logits_idx = outs
            .iter()
            .position(|(k, _)| k == "logits")
            .or_else(|| outs.iter().position(|(k, _)| k.contains("logits")))
            .unwrap_or(0);
        let (shape, logits) = outs[logits_idx]
            .1
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("Logits Whisper illisibles : {e}"))?;
        let dims: Vec<i64> = shape.iter().copied().collect();
        let (out_len, vocab) = match dims.as_slice() {
            [_, seq, vocab] => (*seq.max(&0) as usize, *vocab.max(&0) as usize),
            [_, vocab] => (1usize, *vocab.max(&0) as usize),
            _ => return Err(format!("Logits Whisper : rang inattendu {dims:?}")),
        };
        if vocab == 0 || out_len == 0 || logits.len() < out_len * vocab {
            return Err(format!(
                "Logits Whisper : dimensions incohérentes {dims:?} ({} valeurs)",
                logits.len()
            ));
        }
        let start = (out_len - 1) * vocab;
        let last_logits = logits[start..start + vocab].to_vec();

        // Met à jour le cache avec les sorties `present.*`.
        for (name, value) in outs {
            if let Some(rest) = name.strip_prefix("present") {
                let key = format!("past_key_values{rest}");
                // Le cache d'attention croisée est constant : on garde celui
                // du préremplissage (comme optimum/transformers.js).
                if key.contains("encoder") && had_cache {
                    continue;
                }
                cache.insert(key, value);
            }
        }
        Ok(last_logits)
    }

    fn select_logits(logits: &mut [f32], suppress: &[i64], begin: &[i64], first: bool) {
        for &id in suppress {
            if id >= 0 && (id as usize) < logits.len() {
                logits[id as usize] = f32::NEG_INFINITY;
            }
        }
        if first {
            for &id in begin {
                if id >= 0 && (id as usize) < logits.len() {
                    logits[id as usize] = f32::NEG_INFINITY;
                }
            }
        }
    }

    fn argmax(logits: &[f32]) -> i64 {
        let mut best = 0usize;
        let mut best_val = f32::NEG_INFINITY;
        for (i, &v) in logits.iter().enumerate() {
            if v > best_val {
                best_val = v;
                best = i;
            }
        }
        best as i64
    }

    pub fn transcribe(&mut self, audio: &[f32]) -> Result<String, String> {
        let (enc_hidden, enc_seq_len) = self.run_encoder(audio)?;
        let mut cache: HashMap<String, DynValue> = HashMap::new();
        let mut past_len = 0usize;

        // Construit / exécute le prompt initial.
        let mut current_logits: Vec<f32>;
        let prompt_len: usize;

        if !self.cfg.is_multilingual {
            let mut prompt = vec![self.cfg.decoder_start_token_id];
            if let Some(no_ts) = self.cfg.no_timestamps_id
                && prompt.last() != Some(&no_ts)
            {
                prompt.push(no_ts);
            }
            prompt_len = prompt.len();
            current_logits = self.run_decoder_tokens(
                &prompt,
                &enc_hidden,
                enc_seq_len,
                &mut cache,
                &mut past_len,
            )?;
        } else if let Some(lang_id) = self.cfg.language_id {
            let mut prompt = vec![self.cfg.decoder_start_token_id, lang_id];
            if let Some(task) = self.cfg.task_id {
                prompt.push(task);
            }
            if let Some(no_ts) = self.cfg.no_timestamps_id
                && prompt.last() != Some(&no_ts)
            {
                prompt.push(no_ts);
            }
            prompt_len = prompt.len();
            current_logits = self.run_decoder_tokens(
                &prompt,
                &enc_hidden,
                enc_seq_len,
                &mut cache,
                &mut past_len,
            )?;
        } else {
            // Détection automatique de la langue : préremplissage <|sot|>.
            let sot_logits = self.run_decoder_tokens(
                &[self.cfg.decoder_start_token_id],
                &enc_hidden,
                enc_seq_len,
                &mut cache,
                &mut past_len,
            )?;
            let mut best_lang = self.cfg.lang_ids[0];
            let mut best_val = f32::NEG_INFINITY;
            for &id in &self.cfg.lang_ids {
                if id >= 0 && (id as usize) < sot_logits.len() {
                    let v = sot_logits[id as usize];
                    if v > best_val {
                        best_val = v;
                        best_lang = id;
                    }
                }
            }
            let mut next = vec![best_lang];
            if let Some(task) = self.cfg.task_id {
                next.push(task);
            }
            if let Some(no_ts) = self.cfg.no_timestamps_id
                && next.last() != Some(&no_ts)
            {
                next.push(no_ts);
            }
            // Chaque token du prompt est passé un par un avec le cache.
            let mut logits = Vec::new();
            for (i, tok) in next.iter().enumerate() {
                let step_logits = self.run_decoder_tokens(
                    &[*tok],
                    &enc_hidden,
                    enc_seq_len,
                    &mut cache,
                    &mut past_len,
                )?;
                if i + 1 == next.len() {
                    logits = step_logits;
                }
            }
            prompt_len = 1 + next.len();
            current_logits = logits;
        }

        let max_new = self
            .cfg
            .max_target_positions
            .saturating_sub(prompt_len)
            .min(448);
        let mut generated: Vec<i64> = Vec::new();
        for _ in 0..max_new {
            let first = generated.is_empty();
            Self::select_logits(
                &mut current_logits,
                &self.cfg.suppress_tokens,
                &self.cfg.begin_suppress_tokens,
                first,
            );
            let tok = Self::argmax(&current_logits);
            if tok == self.cfg.eos_token_id {
                break;
            }
            generated.push(tok);
            if generated.len() >= max_new {
                break;
            }
            current_logits = self.run_decoder_tokens(
                &[tok],
                &enc_hidden,
                enc_seq_len,
                &mut cache,
                &mut past_len,
            )?;
        }

        Ok(self.tokenizer.decode(&generated).trim().to_string())
    }

    fn run_decoder_tokens(
        &mut self,
        tokens: &[i64],
        enc_hidden: &DynValue,
        enc_seq_len: usize,
        cache: &mut HashMap<String, DynValue>,
        past_len: &mut usize,
    ) -> Result<Vec<f32>, String> {
        let had_cache = !cache.is_empty();
        let session = match &mut self.decoder {
            WhisperDecoderSessions::Merged(s) => s,
            WhisperDecoderSessions::Separate { prefill, step } => {
                if had_cache {
                    step
                } else {
                    prefill
                }
            }
        };
        let logits = Self::decoder_run(
            session,
            tokens,
            enc_hidden,
            enc_seq_len,
            cache,
            *past_len,
            &self.cfg,
        )?;
        *past_len += tokens.len();
        Ok(logits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_tmp(name: &str, content: &str) -> std::path::PathBuf {
        let p =
            std::env::temp_dir().join(format!("nju-whisper-{name}-{}.json", std::process::id()));
        fs::write(&p, content).unwrap();
        p
    }

    #[test]
    fn silence_donne_logmel_normalise() {
        let f = WhisperFeatures::new(80);
        let feats = f.extract(&vec![0.0f32; 1600]);
        assert_eq!(feats.len(), 80 * NUM_FRAMES);
        // log10(1e-10) = -10 -> (-10 + 4) / 4 = -1.5
        assert!(feats.iter().all(|v| (*v + 1.5).abs() < 1e-4));
    }

    #[test]
    fn sinus_1000hz_est_localise_dans_les_mels() {
        let f = WhisperFeatures::new(80);
        let samples: Vec<f32> = (0..32_000)
            .map(|i| (2.0 * PI * 1000.0 * i as f32 / SAMPLE_RATE as f32).sin() * 0.5)
            .collect();
        let feats = f.extract(&samples);
        assert!(feats.iter().all(|v| v.is_finite()));
        let mean = |m: usize| -> f32 {
            feats[m * NUM_FRAMES + 100..m * NUM_FRAMES + 400]
                .iter()
                .sum::<f32>()
        };
        let (best, _) = (0..80)
            .map(|m| (m, mean(m)))
            .max_by(|a, b| a.1.partial_cmp(&b.1).unwrap())
            .unwrap();
        // 1000 Hz correspond au bin mel ~25 de l'échelle Slaney 0–8000.
        assert!((20..=30).contains(&best), "bin mel max {best}");
    }

    #[test]
    fn decode_tokenizer_et_tokens_speciaux() {
        // Construction d'un minimal tokenizer.json : « Ġ » représente l'espace.
        let tok_json = r#"{
            "model": {"vocab": {"hello": 0, "Ġworld": 1, ".": 2, "<|endoftext|>": 3}},
            "added_tokens": [
                {"id": 3, "content": "<|endoftext|>", "special": true},
                {"id": 10, "content": "<|fr|>", "special": true},
                {"id": 11, "content": "<|transcribe|>", "special": true},
                {"id": 12, "content": "<|notimestamps|>", "special": true},
                {"id": 13, "content": "<|startoftranscript|>", "special": true}
            ]
        }"#;
        let p = write_tmp("tok", tok_json);
        let tok = WhisperTokenizer::load(&p).unwrap();
        assert_eq!(tok.decode(&[0, 1, 2]), "hello world.");
        assert_eq!(tok.decode(&[0, 3, 10, 1]), "hello world");
        assert_eq!(tok.id_of("<|fr|>"), Some(10));
        let langs = tok.discovered_languages();
        assert_eq!(langs.get("<|fr|>"), Some(&10));
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn config_multilingue_sans_langue_explicite() {
        let tok_json = r#"{
            "model": {"vocab": {}},
            "added_tokens": [
                {"id": 50257, "content": "<|endoftext|>", "special": true},
                {"id": 50258, "content": "<|startoftranscript|>", "special": true},
                {"id": 50265, "content": "<|fr|>", "special": true},
                {"id": 50259, "content": "<|en|>", "special": true},
                {"id": 50359, "content": "<|transcribe|>", "special": true},
                {"id": 50363, "content": "<|notimestamps|>", "special": true}
            ]
        }"#;
        let tok_path = write_tmp("tok2", tok_json);
        let cfg_json = r#"{
            "num_mel_bins": 80,
            "max_target_positions": 448,
            "d_model": 384,
            "decoder_attention_heads": 6
        }"#;
        let cfg_path = write_tmp("cfg2", cfg_json);
        let tok = WhisperTokenizer::load(&tok_path).unwrap();
        let cfg = WhisperRuntimeConfig::load(&cfg_path, None, &tok).unwrap();
        assert!(cfg.is_multilingual);
        assert_eq!(cfg.language_id, None);
        assert_eq!(cfg.lang_ids, vec![50259, 50265]);
        assert_eq!(cfg.eos_token_id, 50257);
        assert_eq!(cfg.decoder_start_token_id, 50258);
        assert_eq!(cfg.task_id, Some(50359));
        assert_eq!(cfg.no_timestamps_id, Some(50363));
        let _ = fs::remove_file(&tok_path);
        let _ = fs::remove_file(&cfg_path);
    }
}
