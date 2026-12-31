//! Moteur Zipformer CTC hors ligne : fbank Kaldi + inférence ONNX + CTC glouton.

use std::collections::HashMap;
use std::fs;
use std::path::Path;

use ort::session::Session;
use ort::value::{DynValue, Tensor, ValueType};

use super::fbank::{KaldiFbank, NUM_BINS};
use super::lm::{CtcTokens, LmParams, TokenPiece, WordLm, decode_beam_lm};

pub struct SymbolTable {
    id2sym: HashMap<i32, String>,
    blank_id: usize,
    sil_id: Option<usize>,
    is_bbpe: bool,
    byte_fallback_start: Option<i32>,
    bbpe_inverse: HashMap<char, u8>,
}

fn is_bbpe_shape(sym: &str) -> bool {
    let b = sym.as_bytes();
    let b = if b.len() >= 3 && b[0] == 0xe2 && b[1] == 0x96 && b[2] == 0x81 {
        &b[3..]
    } else {
        b
    };
    b.iter().all(|&x| x <= 0xc6)
}

fn max_bbpe_byte(sym: &str) -> u8 {
    let b = sym.as_bytes();
    let b = if b.len() >= 3 && b[0] == 0xe2 && b[1] == 0x96 && b[2] == 0x81 {
        &b[3..]
    } else {
        b
    };
    b.iter().copied().max().unwrap_or(0)
}

impl SymbolTable {
    pub fn load(path: &Path) -> Result<Self, String> {
        let content = fs::read_to_string(path)
            .map_err(|e| format!("Lecture de {} impossible : {e}", path.display()))?;
        let mut id2sym: HashMap<i32, String> = HashMap::new();
        let mut sym2id: HashMap<String, i32> = HashMap::new();

        for raw in content.lines() {
            let line =
                raw.trim_matches(|c: char| matches!(c, ' ' | '\t' | '\r' | '\n' | '\x0b' | '\x0c'));
            if line.is_empty() {
                continue;
            }
            let mut parts = line.split_whitespace();
            let first = parts.next().unwrap();
            let second = parts.next();
            if parts.next().is_some() {
                return Err(format!("tokens.txt : ligne invalide « {line} »"));
            }
            let (sym, id) = match second {
                None => match first.parse::<i32>() {
                    Ok(id) => (" ".to_string(), id),
                    Err(_) => continue,
                },
                Some(id_str) => {
                    let id = id_str.parse::<i32>().map_err(|_| {
                        format!("tokens.txt : identifiant invalide dans « {line} »")
                    })?;
                    (first.to_string(), id)
                }
            };
            id2sym.entry(id).or_insert(sym.clone());
            sym2id.entry(sym).or_insert(id);
        }

        if id2sym.is_empty() {
            return Err("tokens.txt est vide".into());
        }

        let blank_id = ["<blk>", "<eps>", "<blank>"]
            .iter()
            .find_map(|s| sym2id.get(*s).copied())
            .ok_or("tokens.txt doit contenir <blk>, <eps> ou <blank>")?;
        if blank_id < 0 {
            return Err("tokens.txt : identifiant de blank négatif".into());
        }
        let sil_id = sym2id
            .get("SIL")
            .copied()
            .filter(|&id| id >= 0)
            .map(|id| id as usize);

        let is_bbpe = id2sym.values().all(|s| is_bbpe_shape(s))
            && id2sym.values().map(|s| max_bbpe_byte(s)).max() == Some(0xc6);

        let byte_fallback_start = match (sym2id.get("<0x00>"), sym2id.get("<0xFF>")) {
            (Some(&lo), Some(&hi)) if hi - lo == 255 => Some(lo),
            _ => None,
        };

        let bbpe_inverse = if is_bbpe {
            super::lm::bbpe_table()
        } else {
            HashMap::new()
        };
        Ok(SymbolTable {
            id2sym,
            blank_id: blank_id as usize,
            sil_id,
            is_bbpe,
            byte_fallback_start,
            bbpe_inverse,
        })
    }

    /// Texte du symbole brut, comme `SymbolTable::operator[]` de sherpa-onnx
    /// (remplacement de `▁` par une espace hors BBPE).
    fn raw_symbol(&self, id: usize) -> String {
        let mut sym = self.id2sym.get(&(id as i32)).cloned().unwrap_or_default();
        if !self.is_bbpe && sym.starts_with('▁') {
            sym = sym.replacen('▁', " ", 1);
        }
        sym
    }

    fn is_sil(&self, id: usize) -> bool {
        self.sil_id == Some(id)
    }

    pub fn decode_ctc(&self, logits: &[f32], frames: usize, vocab: usize) -> String {
        let mut tokens: Vec<usize> = Vec::new();
        let mut prev: Option<usize> = None;
        for t in 0..frames {
            let row = &logits[t * vocab..(t + 1) * vocab];
            let mut best = 0usize;
            for (i, &x) in row.iter().enumerate() {
                if x > row[best] {
                    best = i;
                }
            }
            if best != self.blank_id && Some(best) != prev {
                tokens.push(best);
            }
            prev = Some(best);
        }
        self.decode_tokens(&tokens)
    }

    pub fn decode_tokens(&self, tokens: &[usize]) -> String {
        let tokens: Vec<usize> = tokens
            .iter()
            .copied()
            .filter(|&id| !self.is_sil(id))
            .collect();
        if self.is_bbpe {
            let mut text = String::new();
            for &id in &tokens {
                text.push_str(&self.raw_symbol(id));
            }
            decode_bbpe(&text, &self.bbpe_inverse).trim().to_string()
        } else {
            let mut bytes: Vec<u8> = Vec::new();
            for &id in &tokens {
                let sym = self.raw_symbol(id);
                if let Some(lo) = self.byte_fallback_start
                    && let Some(byte) = byte_fallback_value(&sym, id, lo)
                {
                    bytes.push(byte);
                    continue;
                }
                bytes.extend_from_slice(sym.as_bytes());
            }
            String::from_utf8_lossy(&bytes).trim().to_string()
        }
    }

    /// Morceau de texte d'un token pour la fusion du modèle de langue.
    fn lm_piece(&self, id: usize) -> TokenPiece {
        let sym = self.id2sym.get(&(id as i32)).cloned().unwrap_or_default();
        if self.is_sil(id) {
            return TokenPiece::default();
        }
        if self.is_bbpe {
            let starts_word = sym.starts_with('▁');
            let mut bytes = Vec::new();
            for cp in sym.chars() {
                if cp == '▁' {
                    continue;
                }
                if (cp as u32) < 0x80 && cp.is_ascii_whitespace() {
                    continue;
                }
                if let Some(&byte) = self.bbpe_inverse.get(&cp) {
                    bytes.push(byte);
                } else if (0x20..=0x7e).contains(&(cp as u32)) {
                    bytes.push(cp as u8);
                }
            }
            TokenPiece {
                starts_word: starts_word || bytes.first() == Some(&b' '),
                bytes,
            }
        } else {
            let sym = self.raw_symbol(id);
            if let Some(lo) = self.byte_fallback_start
                && let Some(byte) = byte_fallback_value(&sym, id, lo)
            {
                return TokenPiece {
                    bytes: vec![byte],
                    starts_word: false,
                };
            }
            let starts_word = sym.starts_with(' ');
            TokenPiece {
                bytes: sym.into_bytes(),
                starts_word,
            }
        }
    }
}

impl CtcTokens for SymbolTable {
    fn piece(&self, id: usize) -> TokenPiece {
        self.lm_piece(id)
    }

    fn decode(&self, tokens: &[usize]) -> String {
        self.decode_tokens(tokens)
    }
}

pub(super) fn byte_bpe_inverse_table() -> HashMap<char, u8> {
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

fn byte_fallback_value(sym: &str, id: usize, lo: i32) -> Option<u8> {
    let b = sym.as_bytes();
    if b.len() == 6 && &b[0..3] == b"<0x" && b[5] == b'>' {
        let hi = (b[3] as char).to_digit(16)?;
        let lo_digit = (b[4] as char).to_digit(16)?;
        let value = (hi * 16 + lo_digit) as i32;
        if value == id as i32 - lo {
            return Some(value as u8);
        }
    }
    None
}

fn is_cjk(cp: u32) -> bool {
    matches!(
        cp,
        0x4E00..=0x9FFF
            | 0x3400..=0x4DBF
            | 0x20000..=0x2A6DF
            | 0x2A700..=0x2B73F
            | 0x2B740..=0x2B81F
            | 0x2B820..=0x2CEAF
            | 0xF900..=0xFAFF
            | 0x2F800..=0x2FA1F
            | 0x3040..=0x309F
            | 0x30A0..=0x30FF
            | 0xAC00..=0xD7AF
    )
}

fn needs_space_before(decoded: &[u8]) -> bool {
    if decoded.is_empty() {
        return false;
    }
    let mut i = decoded.len() - 1;
    while i > 0 && (decoded[i] & 0xc0) == 0x80 {
        i -= 1;
    }
    let lead = decoded[i];
    if lead < 0x80 {
        return lead != b' ' && (0x21..=0x7e).contains(&lead);
    }
    match std::str::from_utf8(&decoded[i..])
        .ok()
        .and_then(|s| s.chars().next())
    {
        Some(ch) => ch != '\u{FFFD}' && !is_cjk(ch as u32),
        None => false,
    }
}

fn decode_bbpe(text: &str, table: &HashMap<char, u8>) -> String {
    let mut out: Vec<u8> = Vec::new();
    for cp in text.chars() {
        if (cp as u32) < 0x80 && cp.is_ascii_whitespace() {
            continue;
        }
        if cp == '▁' {
            if needs_space_before(&out) {
                out.push(b' ');
            }
        } else if let Some(&byte) = table.get(&cp) {
            out.push(byte);
        } else if (0x20..=0x7e).contains(&(cp as u32)) {
            out.push(cp as u8);
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub struct ZipformerCtc {
    session: Session,
    fbank: KaldiFbank,
    symbols: SymbolTable,
    input_x: String,
    input_len: String,
    len_is_i64: bool,
    lm: Option<WordLm>,
}

impl ZipformerCtc {
    pub fn new(session: Session, tokens: &Path, lm: Option<WordLm>) -> Result<Self, String> {
        let symbols = SymbolTable::load(tokens)?;
        let inputs = session.inputs();
        if inputs.len() < 2 {
            return Err(format!(
                "Modèle Zipformer : 2 entrées attendues (features, longueurs), {} trouvée(s)",
                inputs.len()
            ));
        }
        let input_x = inputs[0].name().to_string();
        let input_len = inputs[1].name().to_string();
        let len_is_i64 = matches!(
            inputs[1].dtype(),
            ValueType::Tensor { ty, .. } if *ty == ort::value::TensorElementType::Int64
        );
        Ok(Self {
            session,
            fbank: KaldiFbank::new(),
            symbols,
            input_x,
            input_len,
            len_is_i64,
            lm,
        })
    }

    pub fn transcribe(&mut self, audio: &[f32], lm_params: &LmParams) -> Result<String, String> {
        let feats = self.fbank.compute(audio);
        let frames = feats.len() / NUM_BINS;
        if frames == 0 {
            return Ok(String::new());
        }
        let x =
            Tensor::from_array(([1usize, frames, NUM_BINS], feats)).map_err(|e| e.to_string())?;
        let x: DynValue = x.into_dyn();
        let len: DynValue = if self.len_is_i64 {
            Tensor::from_array(([1usize], vec![frames as i64]))
                .map_err(|e| e.to_string())?
                .into_dyn()
        } else {
            Tensor::from_array(([1usize], vec![frames as i32]))
                .map_err(|e| e.to_string())?
                .into_dyn()
        };
        let inputs: Vec<(String, DynValue)> =
            vec![(self.input_x.clone(), x), (self.input_len.clone(), len)];
        let outputs = self.session.run(inputs).map_err(|e| e.to_string())?;
        let out = &outputs[0];
        let (shape, logits) = out
            .try_extract_tensor::<f32>()
            .map_err(|e| format!("Sortie Zipformer illisible : {e}"))?;
        let dims: &[i64] = shape;
        if dims.len() < 3 {
            return Err("Sortie Zipformer : tenseur 3D [lot, trames, vocabulaire] attendu".into());
        }
        let frames_out = dims[1].max(0) as usize;
        let vocab = dims[2].max(0) as usize;
        if vocab == 0 || logits.len() < frames_out.saturating_mul(vocab) {
            return Err("Sortie Zipformer : dimensions incohérentes".into());
        }
        match &self.lm {
            Some(lm) => Ok(decode_beam_lm(
                logits,
                frames_out,
                vocab,
                self.symbols.blank_id,
                false,
                &self.symbols,
                lm,
                lm_params,
            )),
            None => Ok(self.symbols.decode_ctc(logits, frames_out, vocab)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn table(path: &Path, content: &str) -> SymbolTable {
        fs::write(path, content).unwrap();
        SymbolTable::load(path).unwrap()
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("nju-zip-{name}-{}.txt", std::process::id()))
    }

    #[test]
    fn parse_tokens_et_ctc_glouton() {
        let p = tmp("basic");
        let st = table(&p, "<blk> 0\n▁ 1\na 2\nb 3\nSIL 4\n");
        // trames : a, a, blank, a, b, b, SIL
        let vocab = 5;
        let seq = [2usize, 2, 0, 2, 3, 3, 4];
        let mut logits = vec![0.0f32; seq.len() * vocab];
        for (t, &id) in seq.iter().enumerate() {
            logits[t * vocab + id] = 5.0;
        }
        assert_eq!(st.decode_ctc(&logits, seq.len(), vocab), "aab");
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn decodage_bbpe_et_marqueur_de_mot() {
        // Table GPT-2 : octets ASCII imprimables inchangés ; « Ġ » = espace.
        let p = tmp("bbpe");
        let st = table(&p, "<blk> 0\n▁ 1\nĠ 2\nh 3\ni 4\n<0xFF> 5\n");
        // Le max byte 0xc6 n'est pas atteint -> ce n'est pas BBPE ici ; on
        // teste le remplacement simple de ▁.
        assert_eq!(st.decode_tokens(&[1, 3, 4]), "hi");
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn bye_fallback_reassemble_les_octets_utf8() {
        let p = tmp("fb");
        // ids 2..=257 couvrent <0x00>..<0xFF>
        let mut content = String::from("<blk> 0\n▁ 1\n");
        for i in 0..=255 {
            content.push_str(&format!("<0x{:02X}> {}\n", i, i + 2));
        }
        let st = table(&p, &content);
        // « é » = C3 A9 -> ids 2+0xC3=197, 2+0xA9=171
        assert_eq!(st.decode_tokens(&[197, 171]), "é");
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn lignes_numeriques_seules_deviennent_espace() {
        let p = tmp("numeric");
        // Une ligne réduite à un identifiant représente le symbole espace.
        let st = table(&p, "<blk> 0\n8\n1\n");
        assert_eq!(st.blank_id, 0);
        assert_eq!(st.id2sym.get(&8).map(String::as_str), Some(" "));
        assert_eq!(st.id2sym.get(&1).map(String::as_str), Some(" "));
        assert_eq!(st.decode_tokens(&[8]), "");
        let _ = fs::remove_file(&p);
    }
}
