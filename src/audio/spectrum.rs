//! Turns samples into bar heights.

use std::f32::consts::TAU;

use rustfft::{FftPlanner, num_complex::Complex};

pub const FFT_SIZE: usize = 2048;

const MIN_HZ: f32 = 40.0;
const MAX_HZ: f32 = 16_000.0;
const FLOOR_DB: f32 = -60.0;

/// Returns `bands` levels in `0.0..=1.0`, spaced logarithmically in frequency.
pub fn levels(samples: &[f32], sample_rate: u32, bands: usize) -> Vec<f32> {
    if samples.len() < FFT_SIZE || sample_rate == 0 {
        return vec![0.0; bands];
    }

    let mut bins: Vec<Complex<f32>> = samples[samples.len() - FFT_SIZE..]
        .iter()
        .enumerate()
        .map(|(i, &s)| {
            let hann = 0.5 - 0.5 * (TAU * i as f32 / FFT_SIZE as f32).cos();
            Complex::new(s * hann, 0.0)
        })
        .collect();
    FftPlanner::new()
        .plan_fft_forward(FFT_SIZE)
        .process(&mut bins);

    let bin_hz = sample_rate as f32 / FFT_SIZE as f32;
    let edge = |i: usize| MIN_HZ * (MAX_HZ / MIN_HZ).powf(i as f32 / bands as f32);
    (0..bands)
        .map(|band| {
            let first = ((edge(band) / bin_hz) as usize).min(FFT_SIZE / 2 - 1);
            let end = ((edge(band + 1) / bin_hz) as usize).clamp(first + 1, FFT_SIZE / 2);
            // A full-scale sine under a Hann window peaks at FFT_SIZE / 4.
            let peak = bins[first..end]
                .iter()
                .map(|c| c.norm() / (FFT_SIZE as f32 / 4.0))
                .fold(0.0, f32::max);
            (1.0 - 20.0 * peak.log10() / FLOOR_DB).clamp(0.0, 1.0)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silence_is_empty() {
        assert_eq!(levels(&[0.0; FFT_SIZE], 44_100, 8), vec![0.0; 8]);
    }

    #[test]
    fn sine_lights_up_its_band() {
        let samples: Vec<f32> = (0..FFT_SIZE)
            .map(|i| (TAU * 1000.0 * i as f32 / 44_100.0).sin())
            .collect();
        let levels = levels(&samples, 44_100, 8);
        let loudest = (0..8).max_by(|&a, &b| levels[a].total_cmp(&levels[b]));
        // 8 bands over 40 Hz..16 kHz: 1 kHz falls into the fifth.
        assert_eq!(loudest, Some(4));
        assert!(levels[4] > 0.9);
    }
}
