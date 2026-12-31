//! Extraction de caractéristiques log-mel « Kaldi fbank » pour Zipformer CTC.
//!
//! Paramètres par défaut de sherpa-onnx pour un modèle Zipformer hors ligne :
//! 16 kHz, fenêtre 25 ms (400), pas 10 ms (160), FFT 512, 80 filtres mel,
//! 20–7600 Hz, fenêtre Povey, préaccentuation 0,97, retrait de la composante
//! continue, `snip_edges=false`, sans dither ni normalisation.

use std::f32::consts::PI;
use std::sync::Arc;

use realfft::{RealFftPlanner, RealToComplex};

pub const SAMPLE_RATE: u32 = 16_000;
pub const FRAME_LENGTH: usize = 400;
pub const FRAME_SHIFT: usize = 160;
pub const FFT_SIZE: usize = 512;
pub const NUM_BINS: usize = 80;
const PREEMPH: f32 = 0.97;
const LOW_FREQ: f32 = 20.0;
const HIGH_FREQ: f32 = 7_600.0;

fn mel_scale(freq: f32) -> f32 {
    1127.0 * (1.0 + freq / 700.0).ln()
}

fn povey_window() -> Vec<f32> {
    (0..FRAME_LENGTH)
        .map(|i| {
            let a = 2.0 * PI / (FRAME_LENGTH as f32 - 1.0);
            (0.5 - 0.5 * (a * i as f32).cos()).powf(0.85)
        })
        .collect()
}

/// Filtres mel de Kaldi : matrice `NUM_BINS × (FFT_SIZE / 2)`.
fn kaldi_mel_filters() -> Vec<Vec<f32>> {
    let num_fft_bins = FFT_SIZE / 2; // 256 (la bin de Nyquist n'est pas utilisée)
    let fft_bin_width = SAMPLE_RATE as f32 / FFT_SIZE as f32;
    let mel_low = mel_scale(LOW_FREQ);
    let mel_high = mel_scale(HIGH_FREQ);
    let delta = (mel_high - mel_low) / (NUM_BINS as f32 + 1.0);

    (0..NUM_BINS)
        .map(|bin| {
            let left = mel_low + bin as f32 * delta;
            let center = mel_low + (bin + 1) as f32 * delta;
            let right = mel_low + (bin + 2) as f32 * delta;
            let mut row = vec![0.0f32; num_fft_bins];
            for (i, w) in row.iter_mut().enumerate() {
                let mel = mel_scale(fft_bin_width * i as f32);
                if mel > left && mel < right {
                    *w = if mel <= center {
                        (mel - left) / (center - left)
                    } else {
                        (right - mel) / (right - center)
                    };
                }
            }
            row
        })
        .collect()
}

fn reflect_index(mut s: isize, n: isize) -> usize {
    if n <= 1 {
        return 0;
    }
    while s < 0 || s >= n {
        if s < 0 {
            s = -s - 1;
        } else if s >= n {
            s = 2 * n - 1 - s;
        }
    }
    s as usize
}

pub struct KaldiFbank {
    window: Vec<f32>,
    filters: Vec<Vec<f32>>,
    fft: Arc<dyn RealToComplex<f32>>,
}

impl KaldiFbank {
    pub fn new() -> Self {
        let mut planner = RealFftPlanner::<f32>::new();
        let fft = planner.plan_fft_forward(FFT_SIZE);
        Self {
            window: povey_window(),
            filters: kaldi_mel_filters(),
            fft,
        }
    }

    /// Nombre de trames pour `num_samples` échantillons (`snip_edges=false`).
    pub fn num_frames(num_samples: usize) -> usize {
        (num_samples + FRAME_SHIFT / 2) / FRAME_SHIFT
    }

    /// Renvoie `[num_frames][NUM_BINS]` aplati en `f32`.
    pub fn compute(&self, samples: &[f32]) -> Vec<f32> {
        let n = samples.len();
        let frames = Self::num_frames(n);
        let mut out = vec![0.0f32; frames * NUM_BINS];
        if frames == 0 {
            return out;
        }

        let mut frame = vec![0.0f32; FRAME_LENGTH];
        let mut fft_in = vec![0.0f32; FFT_SIZE];
        let mut spectrum =
            vec![realfft::num_complex::Complex::new(0.0f32, 0.0f32); FFT_SIZE / 2 + 1];
        // Spectre de puissance Kaldi : indices 0..=256 dans l'ordre des fréquences.
        let mut power = vec![0.0f32; FFT_SIZE / 2 + 1];
        let n_i = n as isize;

        for f in 0..frames {
            let start = f as isize * FRAME_SHIFT as isize + (FRAME_SHIFT as isize) / 2
                - (FRAME_LENGTH as isize) / 2;
            for (i, dst) in frame.iter_mut().enumerate() {
                let s = reflect_index(start + i as isize, n_i);
                *dst = samples[s];
            }

            // Retrait de la composante continue.
            let mean = frame.iter().sum::<f32>() / FRAME_LENGTH as f32;
            for v in frame.iter_mut() {
                *v -= mean;
            }

            // Préaccentuation (descendante, comme Kaldi).
            for i in (1..FRAME_LENGTH).rev() {
                frame[i] -= PREEMPH * frame[i - 1];
            }
            frame[0] -= PREEMPH * frame[0];

            for i in 0..FRAME_LENGTH {
                fft_in[i] = frame[i] * self.window[i];
            }
            fft_in[FRAME_LENGTH..].fill(0.0);

            self.fft
                .process(&mut fft_in, &mut spectrum)
                .expect("FFT de taille fixe");
            power[0] = spectrum[0].re * spectrum[0].re;
            for i in 1..FFT_SIZE / 2 {
                let c = spectrum[i];
                power[i] = c.re * c.re + c.im * c.im;
            }
            let nyq = spectrum[FFT_SIZE / 2];
            power[FFT_SIZE / 2] = nyq.re * nyq.re;

            let row = &mut out[f * NUM_BINS..(f + 1) * NUM_BINS];
            for (bin, filter) in self.filters.iter().enumerate() {
                let mut energy = 0.0f32;
                for (i, &w) in filter.iter().enumerate() {
                    if w != 0.0 {
                        energy += w * power[i];
                    }
                }
                row[bin] = energy.max(f32::EPSILON).ln();
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nombre_de_trames_snip_edges_false() {
        assert_eq!(KaldiFbank::num_frames(0), 0);
        assert_eq!(KaldiFbank::num_frames(1600), (1600 + 80) / 160);
        assert_eq!(KaldiFbank::num_frames(16_000), (16_000 + 80) / 160);
    }

    #[test]
    fn silence_produit_le_plancher_log() {
        let fb = KaldiFbank::new();
        let feat = fb.compute(&vec![0.0f32; 4000]);
        let frames = KaldiFbank::num_frames(4000);
        assert_eq!(feat.len(), frames * NUM_BINS);
        // L'énergie nulle est ramenée à f32::EPSILON avant log.
        let floor = f32::EPSILON.ln();
        assert!(feat.iter().all(|&v| (v - floor).abs() < 1e-4));
    }

    #[test]
    fn sinus_produit_une_energie_finie_et_localisee() {
        let fb = KaldiFbank::new();
        let sr = SAMPLE_RATE as f32;
        let samples: Vec<f32> = (0..8000)
            .map(|i| (2.0 * PI * 1000.0 * i as f32 / sr).sin() * 0.5)
            .collect();
        let feat = fb.compute(&samples);
        assert!(feat.iter().all(|v| v.is_finite()));
        let frames = KaldiFbank::num_frames(samples.len());
        let row = &feat[(frames / 2) * NUM_BINS..(frames / 2 + 1) * NUM_BINS];
        let (max_i, _) = row
            .iter()
            .enumerate()
            .max_by(|a, b| a.1.partial_cmp(b.1).unwrap())
            .unwrap();
        // 1000 Hz tombe autour du bin mel 27 (échelle Kaldi 20–7600 sur 80 bins).
        assert!((25..=30).contains(&max_i), "bin max {max_i}");
    }
}
