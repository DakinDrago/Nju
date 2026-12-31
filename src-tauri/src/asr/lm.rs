//! Modèle de langue KenLM (n-gram) et décodage CTC par faisceau avec fusion
//! superficielle (« shallow fusion »).
//!
//! Le modèle est chargé une fois depuis un fichier `.bin` (KenLM binaire) ou
//! `.arpa` placé dans le dossier du modèle ASR. Il est utilisé pour départager
//! les hypothèses acoustiques des modèles CTC (Wav2Vec2 et Zipformer).

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use kenlm::{ArpaLoadComplain, Config, Model, State};

use super::zipformer::byte_bpe_inverse_table;

/// Constante de conversion log10 → log naturel.
const LN_10: f32 = std::f32::consts::LN_10;
const NEG_INF: f32 = f32::NEG_INFINITY;

/// Fichiers de modèle de langue recherchés en priorité dans un dossier de modèle.
const LM_NAMES: [&str; 6] = [
    "lm.bin",
    "lm.arpa",
    "kenlm.bin",
    "kenlm.arpa",
    "language_model.bin",
    "language_model.arpa",
];

/// Paramètres de décodage CTC avec LM, réglables dans l'interface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LmParams {
    /// Poids du score de langue (α).
    pub weight: f32,
    /// Bonus par mot complété (β), en log naturel.
    pub word_bonus: f32,
    /// Taille du faisceau.
    pub beam_size: usize,
}

impl Default for LmParams {
    fn default() -> Self {
        Self {
            weight: 0.5,
            word_bonus: 0.0,
            beam_size: 8,
        }
    }
}

/// Cherche un fichier KenLM dans un dossier de modèle.
///
/// Ordre : noms conventionnels (`lm.bin`, `lm.arpa`, `kenlm.*`,
/// `language_model.*`), puis n'importe quel `.arpa`/`.bin` s'il est unique.
pub fn find_lm_file(dir: &Path) -> Option<PathBuf> {
    for name in LM_NAMES {
        let p = dir.join(name);
        if p.is_file() {
            return Some(p);
        }
    }
    let mut candidates: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    e.eq_ignore_ascii_case("arpa") || e.eq_ignore_ascii_case("bin")
                })
        })
        .collect();
    if candidates.len() == 1 {
        candidates.pop()
    } else {
        None
    }
}

/// Modèle de langue KenLM chargé en mémoire.
pub struct WordLm {
    model: Model,
}

impl WordLm {
    pub fn load(path: &Path) -> Result<Self, String> {
        let config = Config {
            show_progress: false,
            arpa_complain: ArpaLoadComplain::None,
            ..Config::default()
        };
        let model = Model::with_config(path, config)
            .map_err(|e| format!("chargement de {} impossible : {e}", path.display()))?;
        Ok(Self { model })
    }

    #[cfg(test)]
    pub fn order(&self) -> u8 {
        self.model.order()
    }

    fn begin_state(&self) -> State {
        self.model.begin_sentence_state()
    }

    fn end_score(&self, state: &State) -> f32 {
        let mut next = self.model.null_context_state();
        self.model
            .base_score(state, self.model.end_sentence_index(), &mut next)
            .unwrap_or(0.0)
    }

    /// Note log10 du mot `word` après l'état `state` ; renvoie le nouvel état
    /// et la note cumulée (mot + éventuelle fin de phrase).
    fn step(&self, state: &State, word: &str, eos: bool) -> (State, f32) {
        let index = match self.model.index(word) {
            Ok(i) => i,
            Err(_) => return (state.clone(), 0.0),
        };
        let mut next = self.model.null_context_state();
        let mut total = match self.model.base_score(state, index, &mut next) {
            Ok(s) => s,
            Err(_) => return (state.clone(), 0.0),
        };
        if eos {
            let mut after = self.model.null_context_state();
            match self
                .model
                .base_score(&next, self.model.end_sentence_index(), &mut after)
            {
                Ok(s) => {
                    total += s;
                    next = after;
                }
                Err(_) => {}
            }
        }
        (next, total)
    }
}

/// Morceau de texte produit par un identifiant de token CTC.
#[derive(Clone, Debug, Default)]
pub struct TokenPiece {
    /// Octets à ajouter au mot courant (peut contenir des espaces).
    pub bytes: Vec<u8>,
    /// Ce token commence un nouveau mot (ex. `▁` / token délimiteur).
    pub starts_word: bool,
}

/// Conversion tokens ↔ texte propre à une architecture CTC.
pub trait CtcTokens {
    fn piece(&self, id: usize) -> TokenPiece;
    fn decode(&self, tokens: &[usize]) -> String;
}

#[derive(Clone)]
struct Beam {
    pb: f32,
    pnb: f32,
    state: State,
    word: Vec<u8>,
    lm_score: f32,
    words: usize,
}

impl Beam {
    fn initial(lm: &WordLm) -> Self {
        Self {
            pb: 0.0,
            pnb: NEG_INF,
            state: lm.begin_state(),
            word: Vec::new(),
            lm_score: 0.0,
            words: 0,
        }
    }

    fn total_log_prob(&self) -> f32 {
        log_add(self.pb, self.pnb)
    }

    fn score(&self) -> f32 {
        self.total_log_prob() + self.lm_score
    }

    fn finish_word(&mut self, lm: &WordLm, params: &LmParams, eos: bool) {
        if self.word.is_empty() {
            return;
        }
        let word = String::from_utf8_lossy(&self.word).trim().to_string();
        self.word.clear();
        if word.is_empty() {
            return;
        }
        let (next, log10) = lm.step(&self.state, &word, eos);
        self.state = next;
        self.lm_score += params.weight * log10 * LN_10 + params.word_bonus;
        self.words += 1;
    }

    fn feed_piece(&mut self, piece: &TokenPiece, lm: &WordLm, params: &LmParams) {
        if piece.starts_word {
            self.finish_word(lm, params, false);
        }
        for &b in &piece.bytes {
            if b.is_ascii_whitespace() {
                self.finish_word(lm, params, false);
            } else {
                self.word.push(b);
            }
        }
    }

    /// Note finale : mot en cours + `</s>` si au moins un mot a été émis.
    fn final_score(&self, lm: &WordLm, params: &LmParams) -> f32 {
        let mut b = self.clone();
        if !b.word.is_empty() {
            b.finish_word(lm, params, true);
        } else if b.words > 0 {
            let s = lm.end_score(&b.state);
            b.lm_score += params.weight * s * LN_10;
        }
        b.score()
    }
}

fn log_add(a: f32, b: f32) -> f32 {
    if a == NEG_INF {
        return b;
    }
    if b == NEG_INF {
        return a;
    }
    let m = a.max(b);
    m + (1.0 + (-(a - b).abs()).exp()).ln()
}

fn log_softmax(row: &[f32]) -> Vec<f32> {
    let max = row
        .iter()
        .copied()
        .fold(NEG_INF, |m, v| if v.is_nan() { m } else { m.max(v) });
    if !max.is_finite() {
        return vec![NEG_INF; row.len()];
    }
    let sum: f32 = row
        .iter()
        .map(|&v| if v.is_nan() { 0.0 } else { (v - max).exp() })
        .sum();
    let lse = max + sum.max(f32::MIN_POSITIVE).ln();
    row.iter()
        .map(|&v| if v.is_nan() { NEG_INF } else { v - lse })
        .collect()
}

fn top_candidates(row: &[f32], k: usize) -> Vec<(usize, f32)> {
    let mut idx: Vec<usize> = (0..row.len()).collect();
    let k = k.max(1).min(row.len());
    if idx.len() > k {
        idx.select_nth_unstable_by(k, |&a, &b| row[b].total_cmp(&row[a]));
        idx.truncate(k);
    }
    idx.sort_unstable_by(|&a, &b| row[b].total_cmp(&row[a]));
    idx.into_iter().map(|i| (i, row[i])).collect()
}

#[derive(Clone, Copy)]
enum Contribution {
    Blank(f32),
    NonBlank(f32),
}

fn insert_update(
    map: &mut HashMap<Vec<usize>, Beam>,
    prefix: Vec<usize>,
    contrib: Contribution,
    canonical: &Beam,
) {
    match map.entry(prefix) {
        std::collections::hash_map::Entry::Vacant(e) => {
            let mut b = canonical.clone();
            b.pb = NEG_INF;
            b.pnb = NEG_INF;
            match contrib {
                Contribution::Blank(v) => b.pb = v,
                Contribution::NonBlank(v) => b.pnb = v,
            }
            e.insert(b);
        }
        std::collections::hash_map::Entry::Occupied(mut e) => {
            let b = e.get_mut();
            match contrib {
                Contribution::Blank(v) => b.pb = log_add(b.pb, v),
                Contribution::NonBlank(v) => b.pnb = log_add(b.pnb, v),
            }
        }
    }
}

/// Décode une matrice de sorties CTC `[frames, vocab]` par recherche en
/// faisceau de préfixes, avec fusion superficielle du modèle KenLM.
///
/// `apply_log_softmax` doit être vrai pour des logits bruts (Wav2Vec2) et faux
/// pour des log-probabilités déjà normalisées (Zipformer).
pub fn decode_beam_lm(
    logits: &[f32],
    frames: usize,
    vocab: usize,
    blank_id: usize,
    apply_log_softmax: bool,
    tokens: &dyn CtcTokens,
    lm: &WordLm,
    params: &LmParams,
) -> String {
    if frames == 0 || vocab == 0 || blank_id >= vocab || logits.len() < frames * vocab {
        return String::new();
    }
    let beam_size = params.beam_size.clamp(1, 32);
    let k = (beam_size * 2 + 4).min(vocab);

    let mut beams: HashMap<Vec<usize>, Beam> = HashMap::new();
    beams.insert(Vec::new(), Beam::initial(lm));

    for t in 0..frames {
        let raw = &logits[t * vocab..(t + 1) * vocab];
        let row: Vec<f32> = if apply_log_softmax {
            log_softmax(raw)
        } else {
            raw.to_vec()
        };
        let mut cand = top_candidates(&row, k);
        if !cand.iter().any(|(id, _)| *id == blank_id) {
            cand.push((blank_id, row[blank_id]));
        }

        let mut next: HashMap<Vec<usize>, Beam> = HashMap::new();
        for (prefix, beam) in &beams {
            let total = beam.total_log_prob();
            let lp_blank = row[blank_id];
            if total.is_finite() && lp_blank.is_finite() {
                insert_update(
                    &mut next,
                    prefix.clone(),
                    Contribution::Blank(total + lp_blank),
                    beam,
                );
            }

            let last = prefix.last().copied();
            for &(c, lp) in &cand {
                if c == blank_id || !lp.is_finite() {
                    continue;
                }
                if Some(c) == last {
                    // Même token répété : reste sur le même préfixe depuis pnb.
                    if beam.pnb.is_finite() {
                        insert_update(
                            &mut next,
                            prefix.clone(),
                            Contribution::NonBlank(beam.pnb + lp),
                            beam,
                        );
                    }
                    // Token après un blanc : nouveau préfixe, depuis pb.
                    if beam.pb.is_finite() {
                        let new_prefix = {
                            let mut p = prefix.clone();
                            p.push(c);
                            p
                        };
                        let mut extended = beam.clone();
                        extended.feed_piece(&tokens.piece(c), lm, params);
                        insert_update(
                            &mut next,
                            new_prefix,
                            Contribution::NonBlank(beam.pb + lp),
                            &extended,
                        );
                    }
                } else if total.is_finite() {
                    let new_prefix = {
                        let mut p = prefix.clone();
                        p.push(c);
                        p
                    };
                    let mut extended = beam.clone();
                    extended.feed_piece(&tokens.piece(c), lm, params);
                    insert_update(
                        &mut next,
                        new_prefix,
                        Contribution::NonBlank(total + lp),
                        &extended,
                    );
                }
            }
        }

        let mut list: Vec<(Vec<usize>, Beam)> = next.into_iter().collect();
        list.sort_unstable_by(|a, b| b.1.score().total_cmp(&a.1.score()));
        list.truncate(beam_size);
        beams = list.into_iter().collect();
        if beams.is_empty() {
            break;
        }
    }

    beams
        .into_iter()
        .map(|(prefix, beam)| (beam.final_score(lm, params), prefix))
        .max_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, prefix)| tokens.decode(&prefix))
        .unwrap_or_default()
}

/// Table de l'alphabet byte-level BPE, réutilisée par les décodeurs.
pub fn bbpe_table() -> HashMap<char, u8> {
    byte_bpe_inverse_table()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn arpa_tmp(name: &str, content: &str) -> PathBuf {
        let p = std::env::temp_dir().join(format!("nju-lm-{name}-{}.arpa", std::process::id()));
        fs::write(&p, content).unwrap();
        p
    }

    fn tiny_arpa(x_score: f32, y_score: f32) -> String {
        format!(
            "\\data\\\nngram 1=4\nngram 2=5\n\n\\1-grams:\n-0.001\t<s>\t0\n-0.001\t</s>\n{x_score}\tx\t0\n{y_score}\ty\t0\n\n\\2-grams:\n{x_score}\t<s> x\n{y_score}\t<s> y\n-0.001\tx y\n-0.001\ty </s>\n-0.001\tx </s>\n\n\\end\\\n"
        )
    }

    #[test]
    fn trouve_le_fichier_lm_par_nom_ou_unique() {
        let d = std::env::temp_dir().join(format!("nju-lm-detect-{}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        assert!(find_lm_file(&d).is_none());
        fs::write(d.join("mon.arpa"), b"x").unwrap();
        assert_eq!(find_lm_file(&d).unwrap().file_name().unwrap(), "mon.arpa");
        fs::write(d.join("lm.bin"), b"x").unwrap();
        assert_eq!(find_lm_file(&d).unwrap().file_name().unwrap(), "lm.bin");
        let _ = fs::remove_dir_all(&d);
    }

    #[test]
    fn charge_et_note_un_petit_arpa() {
        let p = arpa_tmp("score", &tiny_arpa(-1.0, -0.1));
        let lm = WordLm::load(&p).unwrap();
        assert!(lm.order() >= 1);
        let st = lm.begin_state();
        let (st2, sx) = lm.step(&st, "x", false);
        let (_, sy) = lm.step(&st, "y", false);
        assert!(sx.is_finite() && sy.is_finite());
        assert!(sy > sx, "y ({sy}) devrait être mieux noté que x ({sx})");
        let (_, full) = lm.step(&st2, "x", true);
        assert!(full.is_finite());
        let _ = fs::remove_file(&p);
    }

    struct FakeTokens {
        pieces: Vec<(&'static str, bool)>,
    }

    impl CtcTokens for FakeTokens {
        fn piece(&self, id: usize) -> TokenPiece {
            let (s, w) = self.pieces[id];
            TokenPiece {
                bytes: s.as_bytes().to_vec(),
                starts_word: w,
            }
        }
        fn decode(&self, tokens: &[usize]) -> String {
            let mut out = String::new();
            for &id in tokens {
                if self.pieces[id].1 && !out.is_empty() {
                    out.push(' ');
                }
                out.push_str(self.pieces[id].0);
            }
            out.trim().to_string()
        }
    }

    #[test]
    fn le_lm_departage_les_hypotheses_proches() {
        // Une trame : x légèrement plus probable que y acoustiquement, mais
        // le LM préfère très fortement y.
        let p = arpa_tmp("beam", &tiny_arpa(-5.0, 0.0));
        let lm = WordLm::load(&p).unwrap();
        let tokens = FakeTokens {
            pieces: vec![("", false), ("x", true), ("y", true)],
        };
        let vocab = 3usize;
        let mut logits = vec![0.0f32; vocab];
        logits[0] = 0.0;
        logits[1] = 2.0; // x
        logits[2] = 1.8; // y
        let params = LmParams {
            weight: 1.0,
            word_bonus: 0.0,
            beam_size: 8,
        };
        assert_eq!(
            decode_beam_lm(&logits, 1, vocab, 0, true, &tokens, &lm, &params),
            "y"
        );
        let _ = fs::remove_file(&p);
    }

    #[test]
    fn decode_les_mots_et_espaces_avec_beam() {
        let p = arpa_tmp("words", &tiny_arpa(-1.0, -1.0));
        let lm = WordLm::load(&p).unwrap();
        // token 0 = blank, 1 = "x", 2 = "y" avec marqueur de mot
        let tokens = FakeTokens {
            pieces: vec![("", false), ("x", true), ("y", true)],
        };
        let vocab = 3usize;
        let frames = 2usize;
        let mut logits = vec![-100.0f32; frames * vocab];
        logits[0 * vocab + 0] = 0.0;
        logits[0 * vocab + 1] = 5.0;
        logits[0 * vocab + 2] = -100.0;
        logits[1 * vocab + 0] = 0.0;
        logits[1 * vocab + 1] = -100.0;
        logits[1 * vocab + 2] = 5.0;
        let params = LmParams {
            weight: 0.5,
            word_bonus: 0.0,
            beam_size: 8,
        };
        assert_eq!(
            decode_beam_lm(&logits, frames, vocab, 0, true, &tokens, &lm, &params),
            "x y"
        );
        let _ = fs::remove_file(&p);
    }
}
