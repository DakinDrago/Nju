//! Détection et moteurs des architectures ASR locales prises en charge :
//! wav2vec2 CTC, Zipformer CTC et Whisper.

use std::fs;
use std::path::{Path, PathBuf};

pub mod fbank;
pub mod lm;
pub mod whisper;
pub mod zipformer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Architecture {
    Wav2Vec2,
    Zipformer,
    Whisper,
}

impl Architecture {
    pub fn as_str(self) -> &'static str {
        match self {
            Architecture::Wav2Vec2 => "wav2vec2",
            Architecture::Zipformer => "zipformer",
            Architecture::Whisper => "whisper",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Architecture::Wav2Vec2 => "Wav2Vec2 CTC",
            Architecture::Zipformer => "Zipformer CTC",
            Architecture::Whisper => "Whisper",
        }
    }
}

/// Disposition des fichiers Whisper reconnue (export Optimum).
#[derive(Clone, Debug)]
pub enum WhisperDecoder {
    /// Un seul `decoder_model_merged.onnx` (ou variante quantifiée).
    Merged(PathBuf),
    /// `decoder_model.onnx` + `decoder_with_past_model.onnx`.
    Separate {
        decoder: PathBuf,
        with_past: PathBuf,
    },
}

#[derive(Clone, Debug)]
pub struct WhisperFiles {
    pub encoder: PathBuf,
    pub decoder: WhisperDecoder,
    pub config: PathBuf,
    pub tokenizer: PathBuf,
    pub generation_config: Option<PathBuf>,
}

/// Fichiers reconnus dans un dossier de modèle.
#[derive(Clone, Debug)]
pub enum ModelLayout {
    Wav2Vec2 {
        model: PathBuf,
        lm: Option<PathBuf>,
    },
    Zipformer {
        model: PathBuf,
        tokens: PathBuf,
        lm: Option<PathBuf>,
    },
    Whisper(WhisperFiles),
}

impl ModelLayout {
    pub fn architecture(&self) -> Architecture {
        match self {
            ModelLayout::Wav2Vec2 { .. } => Architecture::Wav2Vec2,
            ModelLayout::Zipformer { .. } => Architecture::Zipformer,
            ModelLayout::Whisper(_) => Architecture::Whisper,
        }
    }

    /// Modèle de langue KenLM facultatif (Wav2Vec2 et Zipformer uniquement).
    pub fn lm_file(&self) -> Option<&Path> {
        match self {
            ModelLayout::Wav2Vec2 { lm, .. } | ModelLayout::Zipformer { lm, .. } => lm.as_deref(),
            ModelLayout::Whisper(_) => None,
        }
    }
}

fn onnx_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(rd) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("onnx"))
        })
        .collect();
    out.sort_by_key(|p| p.file_name().map(|n| n.to_os_string()));
    out
}

fn looks_quantized(path: &Path) -> bool {
    let n = path
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    ["quantized", "int8", "uint8", "fp16", "q4", "q8", "quant"]
        .iter()
        .any(|k| n.contains(k))
}

/// Préfère une variante non quantifiée à variante égale, en gardant l'ordre
/// de découverte (racine puis sous-dossier `onnx`).
fn pick_preferred(candidates: &[PathBuf], pred: impl Fn(&str) -> bool) -> Option<PathBuf> {
    let mut matching: Vec<&PathBuf> = candidates
        .iter()
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| pred(&n.to_ascii_lowercase()))
        })
        .collect();
    matching.sort_by_key(|p| looks_quantized(p));
    matching.first().cloned().cloned()
}

fn detect_whisper(dir: &Path) -> Option<WhisperFiles> {
    let config = dir.join("config.json");
    let tokenizer = dir.join("tokenizer.json");
    if !config.is_file() || !tokenizer.is_file() {
        return None;
    }

    let mut candidates = onnx_files(dir);
    let onnx_sub = dir.join("onnx");
    if onnx_sub.is_dir() {
        candidates.extend(onnx_files(&onnx_sub));
    }

    let encoder = pick_preferred(&candidates, |n| {
        n.contains("encoder") && !n.contains("decoder")
    })?;
    let merged = pick_preferred(&candidates, |n| {
        n.contains("decoder") && n.contains("merged")
    });
    let decoder = if let Some(merged) = merged {
        WhisperDecoder::Merged(merged)
    } else {
        let decoder = pick_preferred(&candidates, |n| {
            n.contains("decoder") && !n.contains("with_past") && !n.contains("with-past")
        })?;
        let with_past = pick_preferred(&candidates, |n| {
            n.contains("decoder") && (n.contains("with_past") || n.contains("with-past"))
        })?;
        WhisperDecoder::Separate { decoder, with_past }
    };

    let generation_config = {
        let p = dir.join("generation_config.json");
        p.is_file().then_some(p)
    };

    Some(WhisperFiles {
        encoder,
        decoder,
        config,
        tokenizer,
        generation_config,
    })
}

fn detect_zipformer(dir: &Path) -> Option<ModelLayout> {
    let tokens = dir.join("tokens.txt");
    if !tokens.is_file() {
        return None;
    }
    let candidates = onnx_files(dir);
    let lower = |p: &PathBuf| {
        p.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("")
            .to_ascii_lowercase()
    };
    let mut matching: Vec<&PathBuf> = candidates
        .iter()
        .filter(|p| {
            let n = lower(p);
            !n.contains("encoder") && !n.contains("decoder")
        })
        .collect();
    if matching.is_empty() {
        return None;
    }
    matching.sort_by_key(|p| {
        let n = lower(p);
        let rank = if n == "model.onnx" {
            0
        } else if n == "model.int8.onnx" || n == "model.quantized.onnx" {
            1
        } else if n.starts_with("model") {
            2
        } else {
            3
        };
        (rank, n)
    });
    let model = matching[0].clone();
    Some(ModelLayout::Zipformer {
        model,
        tokens,
        lm: lm::find_lm_file(dir),
    })
}

/// Détecte l'architecture d'un dossier de modèle.
///
/// Ordre : wav2vec2 (`model.onnx` + `vocab.json` + `meta.json`), puis
/// Zipformer (`*.onnx` + `tokens.txt`), puis Whisper (encodeur/décodeur ONNX
/// + `config.json` + `tokenizer.json`).
pub fn detect(dir: &Path) -> Option<ModelLayout> {
    let model = dir.join("model.onnx");
    if model.is_file() && dir.join("vocab.json").is_file() && dir.join("meta.json").is_file() {
        return Some(ModelLayout::Wav2Vec2 {
            model,
            lm: lm::find_lm_file(dir),
        });
    }
    if let Some(z) = detect_zipformer(dir) {
        return Some(z);
    }
    detect_whisper(dir).map(ModelLayout::Whisper)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("nju-asr-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn touch(dir: &Path, name: &str) {
        if let Some(parent) = dir.join(name).parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(dir.join(name), b"x").unwrap();
    }

    #[test]
    fn detecte_wav2vec2_en_priorite() {
        let d = tmpdir("w2v");
        for f in ["model.onnx", "vocab.json", "meta.json", "tokens.txt"] {
            touch(&d, f);
        }
        assert_eq!(detect(&d).unwrap().architecture(), Architecture::Wav2Vec2);
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn detecte_zipformer_et_variante_quantifiee() {
        let d = tmpdir("zip");
        touch(&d, "tokens.txt");
        touch(&d, "model.onnx");
        touch(&d, "model.int8.onnx");
        let l = detect(&d).unwrap();
        assert_eq!(l.architecture(), Architecture::Zipformer);
        assert!(l.lm_file().is_none());
        match l {
            ModelLayout::Zipformer { model, .. } => {
                assert_eq!(model.file_name().unwrap(), "model.onnx")
            }
            _ => unreachable!(),
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn detecte_le_modele_de_langue_dans_le_dossier() {
        let d = tmpdir("lm");
        touch(&d, "tokens.txt");
        touch(&d, "model.onnx");
        touch(&d, "lm.arpa");
        let l = detect(&d).unwrap();
        assert_eq!(l.lm_file().and_then(|p| p.file_name()).unwrap(), "lm.arpa");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn detecte_whisper_merged_dans_sous_dossier_onnx() {
        let d = tmpdir("whisper-merged");
        touch(&d, "config.json");
        touch(&d, "tokenizer.json");
        touch(&d, "onnx/encoder_model_quantized.onnx");
        touch(&d, "onnx/decoder_model_merged_quantized.onnx");
        touch(&d, "onnx/encoder_model.onnx");
        let l = detect(&d).unwrap();
        assert_eq!(l.architecture(), Architecture::Whisper);
        match l {
            ModelLayout::Whisper(f) => {
                assert_eq!(f.encoder.file_name().unwrap(), "encoder_model.onnx");
                match f.decoder {
                    WhisperDecoder::Merged(p) => {
                        assert_eq!(
                            p.file_name().unwrap(),
                            "decoder_model_merged_quantized.onnx"
                        );
                    }
                    _ => panic!("décodeur fusionné attendu"),
                }
            }
            _ => unreachable!(),
        }
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn detecte_whisper_separe_et_refuse_sans_tokenizer() {
        let d = tmpdir("whisper-sep");
        touch(&d, "config.json");
        touch(&d, "encoder_model.onnx");
        touch(&d, "decoder_model.onnx");
        touch(&d, "decoder_with_past_model.onnx");
        assert!(detect(&d).is_none());
        touch(&d, "tokenizer.json");
        match detect(&d).unwrap() {
            ModelLayout::Whisper(f) => {
                assert!(matches!(f.decoder, WhisperDecoder::Separate { .. }));
            }
            _ => panic!("Whisper attendu"),
        }
        let _ = fs::remove_dir_all(&d);
    }
}
