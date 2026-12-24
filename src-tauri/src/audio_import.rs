//! Décodage audio natif pour le mode Labo.
//!
//! La WebView décode l'audio via l'API Web Audio, ce qui charge tout le fichier
//! en mémoire (float32 stéréo) avant de le rééchantillonner. Pour un lot, on
//! préfère décoder ici (Symphonia) et n'écrire que le PCM 16 kHz mono attendu
//! par le moteur : le pic mémoire devient proportionnel à la durée utile
//! (~115 Mo par heure) et le fichier ne traverse plus l'IPC.
//!
//! Le résultat est un WAV PCM 16 bits mono 16 kHz, directement accepté par
//! `ctc::parse_wav`. Si le format n'est pas décodable ici (Opus, WebM…),
//! l'erreur est préfixée par `AUDIO_DECODE:` et l'interface retombe sur le
//! décodage Web Audio habituel.

use std::fs::File;
use std::io::{ErrorKind, Read, Seek, SeekFrom};
use std::path::Path;

use symphonia::core::audio::SampleBuffer;
use symphonia::core::codecs::{CODEC_TYPE_NULL, DecoderOptions};
use symphonia::core::errors::Error as DecodeError;
use symphonia::core::formats::FormatOptions;
use symphonia::core::io::{MediaSource, MediaSourceStream};
use symphonia::core::meta::MetadataOptions;
use symphonia::core::probe::Hint;

/// Fréquence du pipeline de transcription.
pub const TARGET_RATE: u32 = 16_000;
/// Garde-fou : au-delà de 3 h, le PCM 16 bits pesait ~345 Mo. Refus explicite
/// plutôt qu'un plantage mémoire.
const MAX_SECONDS: f64 = 3.0 * 3600.0;
/// Taille maximale d'un audio traité (garde anti-OOM), alignée sur le Labo.
pub const MAX_AUDIO_BYTES: u64 = 512 * 1024 * 1024;
/// Longueur maximale d'une chaîne base64 représentant `MAX_AUDIO_BYTES`
/// (4 caractères pour 3 octets, arrondi supérieur).
const MAX_AUDIO_B64_LEN: usize = (MAX_AUDIO_BYTES as usize / 3 + 1) * 4;

fn too_big() -> String {
    format!(
        "Fichier audio trop volumineux (max {} Mo).",
        MAX_AUDIO_BYTES / (1024 * 1024)
    )
}

fn b64_length_ok(len: usize) -> bool {
    len <= MAX_AUDIO_B64_LEN
}

/// Refuse un audio base64 trop gros AVANT de le décoder : sans cette borne, la
/// WebView peut envoyer plusieurs Go et faire exploser la mémoire du processus.
pub fn check_audio_b64_len(audio_b64: &str) -> Result<(), String> {
    if !b64_length_ok(audio_b64.len()) {
        return Err(too_big());
    }
    Ok(())
}

/// Audio décodé, prêt pour le moteur local.
#[derive(Debug)]
pub struct DecodedWav {
    pub wav: Vec<u8>,
    pub duration_sec: f32,
}

fn wav_header() -> [u8; 44] {
    let mut header = [0u8; 44];
    header[0..4].copy_from_slice(b"RIFF");
    header[8..12].copy_from_slice(b"WAVE");
    header[12..16].copy_from_slice(b"fmt ");
    header[16..20].copy_from_slice(&16u32.to_le_bytes());
    header[20..22].copy_from_slice(&1u16.to_le_bytes()); // PCM
    header[22..24].copy_from_slice(&1u16.to_le_bytes()); // mono
    header[24..28].copy_from_slice(&TARGET_RATE.to_le_bytes());
    header[28..32].copy_from_slice(&(TARGET_RATE * 2).to_le_bytes());
    header[32..34].copy_from_slice(&2u16.to_le_bytes());
    header[34..36].copy_from_slice(&16u16.to_le_bytes());
    header[36..40].copy_from_slice(b"data");
    header
}

fn clamp_i16(sample: f32) -> i16 {
    (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16
}

/// Fenêtre du noyau de Lanczos, en passages par zéro de chaque côté.
const SINC_LOBES: f64 = 8.0;

/// Nombre maximal de phases tabulées : borne la table du noyau à quelques
/// centaines de kilo-octets, même pour une fréquence source exotique.
const MAX_PHASES: usize = 2048;

fn gcd_u32(mut a: u32, mut b: u32) -> u32 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
}

fn sinc(x: f64) -> f64 {
    if x == 0.0 {
        1.0
    } else {
        let px = std::f64::consts::PI * x;
        px.sin() / px
    }
}

/// Rééchantillonnage par sinc fenêtré (Lanczos), en flux.
///
/// Le même noyau sert de filtre passe-bas à la descente en fréquence
/// (`cutoff` < 1) : sans lui, un 48 kHz replierait tout ce qui dépasse 8 kHz
/// dans la bande parole et dégraderait la transcription.
///
/// Le tampon ne garde que les échantillons lisibles par le noyau, donc la
/// mémoire reste bornée quelle que soit la durée du fichier. L'historique est
/// conservé d'un paquet à l'autre : les échantillons situés de part et
/// d'autre d'une frontière sont interpolés ensemble (aucun trou, aucun clic).
struct SincResampler {
    /// Fréquence source : la phase se calcule en entiers, sans dérive.
    src_rate: i64,
    /// Fréquence de coupure normalisée (1 = pas de repliement possible).
    cutoff: f64,
    /// Demi-largeur du noyau, en échantillons source.
    half: i64,
    /// Nombre de coefficients par phase (`2 * half`).
    taps: usize,
    /// Phases distinctes du rapport `src_rate / 16 000`.
    phases: usize,
    /// Noyaux précalculés et normalisés : `phases` lignes de `taps` poids.
    table: Vec<f32>,
    /// Échantillons source encore utiles.
    buf: Vec<f32>,
    /// Index absolu (dans le flux source) de `buf[0]`.
    buf_base: i64,
    /// Index du prochain échantillon de sortie : la phase reste globale.
    next_out: i64,
}

impl SincResampler {
    fn new(src_rate: u32) -> Self {
        let cutoff = (TARGET_RATE as f64 / src_rate as f64).min(1.0);
        let half = (SINC_LOBES / cutoff).ceil() as i64;
        let taps = (2 * half) as usize;
        // Le rapport src_rate / 16 000 est rationnel : les positions
        // fractionnaires du noyau se répètent, d'où une table précalculée
        // (48 kHz tient en une phase, 44,1 kHz en 160). Le sinus n'est alors
        // évalué qu'une fois par coefficient, pas à chaque échantillon.
        let g = gcd_u32(src_rate, TARGET_RATE) as usize;
        let phases = (TARGET_RATE as usize / g).min(MAX_PHASES);
        let mut table = vec![0.0f32; phases * taps];
        for p in 0..phases {
            let frac = p as f64 / phases as f64;
            let start = p * taps;
            let row = &mut table[start..start + taps];
            let mut norm = 0.0f64;
            for (j, slot) in row.iter_mut().enumerate() {
                let offset = j as i64 - (half - 1);
                let x = (frac - offset as f64) * cutoff;
                let w = if x.abs() >= SINC_LOBES {
                    0.0
                } else {
                    sinc(x) * sinc(x / SINC_LOBES) * cutoff
                };
                *slot = w as f32;
                norm += w;
            }
            // Somme ramenée à 1 : la boucle chaude évite une division.
            if norm.abs() > 1e-9 {
                let inv = (1.0 / norm) as f32;
                for slot in row.iter_mut() {
                    *slot *= inv;
                }
            }
        }
        Self {
            src_rate: src_rate as i64,
            cutoff,
            half,
            taps,
            phases,
            table,
            buf: Vec::new(),
            buf_base: 0,
            next_out: 0,
        }
    }

    /// Ajoute un paquet mono et empile les échantillons de sortie prêts.
    fn push(&mut self, mono: &[f32], out: &mut Vec<i16>) {
        self.buf.extend_from_slice(mono);
        self.emit(out, false);
        // Ne garde que ce que le noyau du prochain échantillon peut lire.
        let keep_from = (self.next_out * self.src_rate) / TARGET_RATE as i64 - self.half - 2;
        let drop = (keep_from - self.buf_base).max(0) as usize;
        if drop > 0 {
            let drop = drop.min(self.buf.len());
            self.buf.drain(..drop);
            self.buf_base += drop as i64;
        }
    }

    /// Fin de flux : émet la fin (bord droit du noyau tronqué puis renormalisé).
    fn finish(&mut self, out: &mut Vec<i16>) {
        self.emit(out, true);
    }

    fn emit(&mut self, out: &mut Vec<i16>, eof: bool) {
        loop {
            // Position exacte en entiers : aucune dérive de phase sur 3 h.
            let num = self.next_out * self.src_rate;
            let center = num / TARGET_RATE as i64;
            let rem = (num % TARGET_RATE as i64) as usize;
            let last = self.buf_base + self.buf.len() as i64 - 1;
            // Il faut le bord droit du noyau : sinon on attend le paquet suivant
            // (ou, en fin de flux, on se contente de ce qui reste).
            if center + self.half > last && (!eof || center > last) {
                break;
            }
            let first = center - self.half + 1 - self.buf_base;
            let row = (rem * self.phases) / TARGET_RATE as usize;
            let value = if first >= 0 && first + self.taps as i64 <= self.buf.len() as i64 {
                // Cœur du flux : noyau complet, poids tabulés (une MAC par prise).
                let weights = &self.table[row * self.taps..(row + 1) * self.taps];
                let base = first as usize;
                let mut acc = 0.0f64;
                for (j, w) in weights.iter().enumerate() {
                    acc += self.buf[base + j] as f64 * *w as f64;
                }
                acc as f32
            } else {
                // Bords de flux : noyau tronqué puis renormalisé.
                self.edge_value(row, first)
            };
            out.push(clamp_i16(value));
            self.next_out += 1;
        }
    }

    /// Valeur d'un échantillon dont le noyau dépasse du tampon (début ou fin
    /// de flux) : les coefficients réellement disponibles sont renormalisés.
    fn edge_value(&self, row: usize, first: i64) -> f32 {
        let frac = row as f64 / self.phases as f64;
        let (mut acc, mut norm) = (0.0f64, 0.0f64);
        for j in 0..self.taps {
            let index = first + j as i64;
            if index < 0 || index >= self.buf.len() as i64 {
                continue;
            }
            let offset = j as i64 - (self.half - 1);
            let x = (frac - offset as f64) * self.cutoff;
            if x.abs() >= SINC_LOBES {
                continue;
            }
            let w = sinc(x) * sinc(x / SINC_LOBES) * self.cutoff;
            acc += self.buf[index as usize] as f64 * w;
            norm += w;
        }
        if norm.abs() < 1e-9 {
            0.0
        } else {
            (acc / norm) as f32
        }
    }
}
/// Source Symphonia en mémoire : un fichier importé arrive déjà en RAM, on
/// évite un aller-retour inutile par le disque.
struct MemSource(std::io::Cursor<Vec<u8>>);

impl Read for MemSource {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buf)
    }
}

impl Seek for MemSource {
    fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
        self.0.seek(pos)
    }
}

impl MediaSource for MemSource {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.0.get_ref().len() as u64)
    }
}

/// Décode un fichier audio et le convertit en WAV PCM 16 bits mono 16 kHz.
///
/// Le rééchantillonnage est fait au fil du décodage (sinc fenêtré avec phase
/// globale) : aucun tampon intermédiaire à la fréquence d'origine.
pub fn to_wav16k(path: &Path) -> Result<DecodedWav, String> {
    let size = std::fs::metadata(path)
        .map_err(|e| format!("Taille de {} : {e}", path.display()))?
        .len();
    if size > MAX_AUDIO_BYTES {
        return Err(too_big());
    }
    let file = File::open(path).map_err(|e| format!("Ouverture de {} : {e}", path.display()))?;
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
    decode_to_wav16k(Box::new(file), ext)
}

/// Même pipeline, à partir d'octets déjà en mémoire (import depuis la WebView).
///
/// Le format est sondé grâce à `ext` : sans extension, certains conteneurs ne
/// sont pas reconnus. Toute erreur doit être préfixée `AUDIO_DECODE:` par
/// l'appelant pour déclencher le repli Web Audio.
pub fn bytes_to_wav16k(bytes: Vec<u8>, ext: &str) -> Result<DecodedWav, String> {
    if bytes.len() as u64 > MAX_AUDIO_BYTES {
        return Err(too_big());
    }
    decode_to_wav16k(Box::new(MemSource(std::io::Cursor::new(bytes))), ext)
}

fn decode_to_wav16k(source: Box<dyn MediaSource>, ext: &str) -> Result<DecodedWav, String> {
    let stream = MediaSourceStream::new(source, Default::default());
    let mut hint = Hint::new();
    if !ext.is_empty() {
        hint.with_extension(ext);
    }
    let probed = symphonia::default::get_probe()
        .format(
            &hint,
            stream,
            &FormatOptions {
                enable_gapless: true,
                ..Default::default()
            },
            &MetadataOptions::default(),
        )
        .map_err(|e| format!("Format audio non reconnu : {e}"))?;
    let mut format = probed.format;
    let track = format
        .tracks()
        .iter()
        .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
        .ok_or_else(|| "Aucune piste audio dans le fichier".to_string())?;
    let track_id = track.id;
    let src_rate = track.codec_params.sample_rate.unwrap_or(48_000);
    if src_rate == 0 {
        return Err("Fréquence d'échantillonnage inconnue".into());
    }
    let mut decoder = symphonia::default::get_codecs()
        .make(&track.codec_params, &DecoderOptions::default())
        .map_err(|e| format!("Décodeur indisponible : {e}"))?;

    let max_samples = (MAX_SECONDS * TARGET_RATE as f64) as usize;
    let mut resampler = SincResampler::new(src_rate);
    let mut wav = Vec::with_capacity(44 + TARGET_RATE as usize * 2 * 60);
    wav.extend_from_slice(&wav_header());
    let mut mono: Vec<f32> = Vec::new();
    let mut samples: Vec<i16> = Vec::new();
    let mut buffer: Option<SampleBuffer<f32>> = None;

    loop {
        let packet = match format.next_packet() {
            Ok(packet) => packet,
            Err(DecodeError::IoError(e)) if e.kind() == ErrorKind::UnexpectedEof => break,
            // Fins de flux propres (certains conteneurs) : on garde ce qu'on a.
            Err(DecodeError::ResetRequired) => break,
            Err(e) => return Err(format!("Lecture audio : {e}")),
        };
        if packet.track_id() != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            // Un paquet corrompu ne doit pas condamner tout le fichier.
            Err(DecodeError::DecodeError(_)) => continue,
            Err(e) => return Err(format!("Décodage audio : {e}")),
        };
        let frames = decoded.frames();
        if frames == 0 {
            continue;
        }
        let spec = *decoded.spec();
        let channels = spec.channels.count().max(1);
        // La capacité d'un paquet varie selon le codec : on (ré)alloue dès
        // qu'elle ne suffit plus (Symphonia panique sinon).
        let needed = frames * channels;
        if buffer.as_ref().is_none_or(|buf| buf.capacity() < needed) {
            buffer = Some(SampleBuffer::<f32>::new(frames as u64, spec));
        }
        let buf = buffer.as_mut().expect("tampon d'échantillons initialisé");
        buf.copy_interleaved_ref(decoded);

        // Mixage en mono : moyenne des canaux, comme le pipeline Web Audio.
        mono.clear();
        mono.reserve(frames);
        for frame in buf.samples().chunks(channels) {
            let sum: f32 = frame.iter().copied().sum();
            mono.push(sum / channels as f32);
        }
        if mono.is_empty() {
            continue;
        }

        samples.clear();
        resampler.push(&mono, &mut samples);
        for sample in &samples {
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        if (wav.len() - 44) / 2 >= max_samples {
            return Err(format!(
                "Audio trop long ({} h max pour le Labo) : découpe-le en plusieurs fichiers",
                MAX_SECONDS / 3600.0
            ));
        }
    }

    // Derniers échantillons : le bord droit du noyau n'existe plus, on
    // renormalise sur ce qui reste.
    samples.clear();
    resampler.finish(&mut samples);
    for sample in &samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }

    let data_len = (wav.len() - 44) as u32;
    if data_len == 0 {
        return Err("Aucun échantillon audio décodé".into());
    }
    wav[4..8].copy_from_slice(&(36 + data_len).to_le_bytes());
    wav[40..44].copy_from_slice(&data_len.to_le_bytes());
    let duration_sec = (data_len / 2) as f32 / TARGET_RATE as f32;
    Ok(DecodedWav { wav, duration_sec })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::path::PathBuf;

    fn tmpdir(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nju-audio-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Construit un WAV PCM 16 bits minimal (en-tête standard de 44 octets).
    fn make_wav(samples: &[i16], rate: u32, channels: u16) -> Vec<u8> {
        let data_len = (samples.len() * 2) as u32;
        let mut wav = Vec::with_capacity(44 + data_len as usize);
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + data_len).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&1u16.to_le_bytes());
        wav.extend_from_slice(&channels.to_le_bytes());
        wav.extend_from_slice(&rate.to_le_bytes());
        wav.extend_from_slice(&(rate * channels as u32 * 2).to_le_bytes());
        wav.extend_from_slice(&(channels * 2).to_le_bytes());
        wav.extend_from_slice(&16u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&data_len.to_le_bytes());
        for sample in samples {
            wav.extend_from_slice(&sample.to_le_bytes());
        }
        wav
    }

    fn read_u32(wav: &[u8], at: usize) -> u32 {
        u32::from_le_bytes(wav[at..at + 4].try_into().unwrap())
    }

    fn read_u16(wav: &[u8], at: usize) -> u16 {
        u16::from_le_bytes(wav[at..at + 2].try_into().unwrap())
    }

    #[test]
    fn convertit_un_wav_8k_en_16k_mono() {
        let dir = tmpdir("wav8k");
        let path = dir.join("entree.wav");
        // 0,1 s à 8 kHz : 800 échantillons.
        let samples: Vec<i16> = (0..800).map(|i| ((i % 40) as i16 - 20) * 1000).collect();
        fs::write(&path, make_wav(&samples, 8_000, 1)).unwrap();

        let decoded = to_wav16k(&path).unwrap();
        assert_eq!(&decoded.wav[0..4], b"RIFF");
        assert_eq!(read_u32(&decoded.wav, 24), 16_000, "fréquence de sortie");
        assert_eq!(read_u16(&decoded.wav, 22), 1, "mono");
        assert_eq!(read_u16(&decoded.wav, 34), 16, "16 bits");
        let data_len = read_u32(&decoded.wav, 40) as usize;
        assert_eq!(data_len, decoded.wav.len() - 44);
        let produced = data_len / 2;
        assert!(
            (1_580..=1_600).contains(&produced),
            "{produced} échantillons"
        );
        assert!(
            (decoded.duration_sec - 0.1).abs() < 0.005,
            "{}",
            decoded.duration_sec
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn mixe_la_stereo_en_mono() {
        let dir = tmpdir("stereo");
        let path = dir.join("entree.wav");
        // Voie gauche et voie droite opposées : le mixage doit donner ~0.
        let mut samples = Vec::new();
        for _ in 0..4_410 {
            samples.push(10_000i16);
            samples.push(-10_000i16);
        }
        fs::write(&path, make_wav(&samples, 44_100, 2)).unwrap();

        let decoded = to_wav16k(&path).unwrap();
        let data = &decoded.wav[44..];
        let peak = data
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
            .max()
            .unwrap_or(0);
        assert!(peak <= 1, "pic après mixage : {peak}");
        assert!(
            (decoded.duration_sec - 0.1).abs() < 0.01,
            "{}",
            decoded.duration_sec
        );
        let _ = fs::remove_dir_all(&dir);
    }

    fn pcm16(wav: &[u8]) -> Vec<i16> {
        wav[44..]
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]))
            .collect()
    }

    #[test]
    fn reechantillonne_sans_trou_entre_les_paquets() {
        let dir = tmpdir("continu");
        let path = dir.join("continu.wav");
        // 2 s de signal continu à 8 kHz (donc plusieurs paquets décodés) :
        // l'ancienne interpolation linéaire sautait un échantillon par
        // frontière de paquet, ce qui semait des zéros (clics) réguliers.
        let samples = vec![16_384i16; 16_000];
        fs::write(&path, make_wav(&samples, 8_000, 1)).unwrap();

        let decoded = to_wav16k(&path).unwrap();
        let pcm = pcm16(&decoded.wav);
        assert!(pcm.len() > 31_000, "{} échantillons", pcm.len());
        for (i, &s) in pcm.iter().enumerate().skip(200).take(pcm.len() - 400) {
            assert!((s - 16_384).abs() <= 2, "échantillon {i} = {s}");
        }
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn filtre_les_aigus_avant_de_descendre_en_frequence() {
        fn peak_after_decode(name: &str, dir: &std::path::Path, rate: u32, hz: f64) -> u16 {
            let path = dir.join(name);
            let frames = rate / 4;
            let samples: Vec<i16> = (0..frames)
                .map(|i| {
                    let phase = 2.0 * std::f64::consts::PI * hz * i as f64 / rate as f64;
                    (0.5 * phase.sin() * i16::MAX as f64) as i16
                })
                .collect();
            fs::write(&path, make_wav(&samples, rate, 1)).unwrap();
            let decoded = to_wav16k(&path).unwrap();
            let pcm = pcm16(&decoded.wav);
            pcm.iter()
                .skip(200)
                .take(pcm.len().saturating_sub(400))
                .map(|s| s.unsigned_abs())
                .max()
                .unwrap_or(0)
        }

        let dir = tmpdir("antirepliement");
        // 12 kHz est au-delà du Nyquist de sortie (8 kHz) : sans filtre, il se
        // replierait à 4 kHz, en pleine bande parole.
        let high = peak_after_decode("aigu.wav", &dir, 48_000, 12_000.0);
        assert!(high < 3_300, "pic de l'aigu après filtrage : {high}");
        // Le 1 kHz, lui, doit traverser intact (amplitude 0,5).
        let speech = peak_after_decode("parole.wav", &dir, 48_000, 1_000.0);
        assert!(speech > 14_000, "pic du 1 kHz : {speech}");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn refuse_un_fichier_illisible() {
        let dir = tmpdir("corrompu");
        let path = dir.join("faux.wav");
        fs::write(&path, b"ceci n'est pas de l'audio").unwrap();
        let err = to_wav16k(&path).unwrap_err();
        assert!(err.contains("audio"), "{err}");
        let _ = fs::remove_dir_all(&dir);
    }

    /// Import depuis la WebView : le fichier arrive en mémoire, sans passer par
    /// le disque (voir `transcribe_local` et `bytes_to_wav16k`).
    #[test]
    fn decode_les_octets_en_memoire() {
        let samples = vec![4_096i16; 8_000]; // 1 s à 8 kHz
        let decoded = bytes_to_wav16k(make_wav(&samples, 8_000, 1), "wav").unwrap();
        assert_eq!(&decoded.wav[0..4], b"RIFF");
        assert_eq!(read_u32(&decoded.wav, 24), 16_000, "fréquence de sortie");
        assert_eq!(read_u16(&decoded.wav, 22), 1, "mono");
        assert!(
            (decoded.duration_sec - 1.0).abs() < 0.02,
            "{}",
            decoded.duration_sec
        );
        // La source en mémoire est aussi complète que le fichier équivalent.
        let dir = tmpdir("memoire");
        let path = dir.join("entree.wav");
        fs::write(&path, make_wav(&samples, 8_000, 1)).unwrap();
        let from_file = to_wav16k(&path).unwrap();
        assert_eq!(decoded.wav, from_file.wav);
        let _ = fs::remove_dir_all(&dir);
    }

    /// 44,1 kHz : c'est le cas qui exerce la table polyphase (160 phases) et
    /// le chemin « bord de flux », tous deux ajoutés pour tenir la charge.
    #[test]
    fn garde_le_niveau_a_44_1_khz() {
        let samples = vec![8_192i16; 44_100]; // 1 s de continu
        let decoded = bytes_to_wav16k(make_wav(&samples, 44_100, 1), "wav").unwrap();
        let pcm = pcm16(&decoded.wav);
        assert!(
            (pcm.len() as i64 - 16_000).abs() < 8,
            "{} échantillons",
            pcm.len()
        );
        // Le continu doit ressortir intact, bords compris (renormalisation).
        for (i, &s) in pcm.iter().enumerate() {
            assert!((s - 8_192).abs() <= 2, "échantillon {i} = {s}");
        }
        assert!(
            (decoded.duration_sec - 1.0).abs() < 0.02,
            "{}",
            decoded.duration_sec
        );
    }

    #[test]
    fn refuse_des_octets_illisibles() {
        let err = bytes_to_wav16k(vec![0u8; 512], "wav").unwrap_err();
        assert!(!err.is_empty());
    }

    #[test]
    fn borne_la_taille_du_base64_avant_decodage() {
        // Le seuil est testé sans allouer les 512 Mo : seule la longueur compte.
        assert!(b64_length_ok(MAX_AUDIO_B64_LEN));
        assert!(!b64_length_ok(MAX_AUDIO_B64_LEN + 1));
        assert!(check_audio_b64_len("QUJD").is_ok());
        assert!(too_big().contains("trop volumineux"));
    }
}
