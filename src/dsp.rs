use dc_denoise::{BLOCK, Denoiser};
use sonora::{
    AudioProcessing, Config, StreamConfig,
    config::{AdaptiveDigital, FixedDigital, GainController2},
};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicU32, Ordering};

pub const SAMPLE_RATE: u32 = 48_000;

/// Thread-safe normalized VST2 parameters (`0.0..=1.0`).
pub struct Params {
    pub denoise: AtomicU32,
    pub agc: AtomicU32,
    pub headroom: AtomicU32,
    pub max_gain: AtomicU32,
    pub max_noise: AtomicU32,
    pub output_gain: AtomicU32,
}

impl Default for Params {
    fn default() -> Self {
        Self::new()
    }
}

impl Params {
    pub fn new() -> Self {
        Self {
            denoise: AtomicU32::new(1.0f32.to_bits()),
            agc: AtomicU32::new(1.0f32.to_bits()),
            // 5.0 dB on 0..12 dB range
            headroom: AtomicU32::new((5.0f32 / 12.0f32).to_bits()),
            // 50.0 dB on 0..50 dB range
            max_gain: AtomicU32::new(1.0f32.to_bits()),
            // -50.0 dBFS on -70..-30 dBFS range
            max_noise: AtomicU32::new(0.5f32.to_bits()),
            // 0.0 dB on -12..+12 dB range
            output_gain: AtomicU32::new(0.5f32.to_bits()),
        }
    }

    pub fn get(&self, index: i32) -> f32 {
        let bits = match index {
            0 => self.denoise.load(Ordering::Relaxed),
            1 => self.agc.load(Ordering::Relaxed),
            2 => self.headroom.load(Ordering::Relaxed),
            3 => self.max_gain.load(Ordering::Relaxed),
            4 => self.max_noise.load(Ordering::Relaxed),
            5 => self.output_gain.load(Ordering::Relaxed),
            _ => return 0.0,
        };
        f32::from_bits(bits)
    }

    pub fn set(&self, index: i32, value: f32) {
        let clamped = value.clamp(0.0, 1.0).to_bits();
        match index {
            0 => self.denoise.store(clamped, Ordering::Relaxed),
            1 => self.agc.store(clamped, Ordering::Relaxed),
            2 => self.headroom.store(clamped, Ordering::Relaxed),
            3 => self.max_gain.store(clamped, Ordering::Relaxed),
            4 => self.max_noise.store(clamped, Ordering::Relaxed),
            5 => self.output_gain.store(clamped, Ordering::Relaxed),
            _ => {}
        }
    }

    #[inline]
    pub fn denoise_on(&self) -> bool {
        f32::from_bits(self.denoise.load(Ordering::Relaxed)) >= 0.5
    }

    #[inline]
    pub fn agc_on(&self) -> bool {
        f32::from_bits(self.agc.load(Ordering::Relaxed)) >= 0.5
    }

    #[inline]
    pub fn headroom_db(&self) -> f32 {
        f32::from_bits(self.headroom.load(Ordering::Relaxed)) * 12.0
    }

    #[inline]
    pub fn max_gain_db(&self) -> f32 {
        f32::from_bits(self.max_gain.load(Ordering::Relaxed)) * 50.0
    }

    #[inline]
    pub fn max_noise_dbfs(&self) -> f32 {
        -70.0 + f32::from_bits(self.max_noise.load(Ordering::Relaxed)) * 40.0
    }

    #[inline]
    pub fn output_gain_db(&self) -> f32 {
        -12.0 + f32::from_bits(self.output_gain.load(Ordering::Relaxed)) * 24.0
    }
}

fn build_agc(headroom_db: f32, max_gain_db: f32, max_output_noise_level_dbfs: f32) -> AudioProcessing {
    let config = Config {
        gain_controller2: Some(GainController2 {
            input_volume_controller: false,
            adaptive_digital: Some(AdaptiveDigital {
                headroom_db,
                max_gain_db,
                initial_gain_db: 15.0,
                max_gain_change_db_per_second: 6.0,
                max_output_noise_level_dbfs,
            }),
            fixed_digital: FixedDigital { gain_db: 0.0 },
        }),
        ..Default::default()
    };
    AudioProcessing::builder()
        .config(config)
        .capture_config(StreamConfig::new(SAMPLE_RATE, 1))
        .render_config(StreamConfig::new(SAMPLE_RATE, 1))
        .build()
}

#[inline]
fn soft_clip(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    let abs = v.abs();
    if abs <= 0.90 {
        v
    } else {
        v.signum() * (0.90 + 0.08 * ((abs - 0.90) / 0.08).tanh())
    }
}

pub struct VoiceProcessor {
    denoiser: Denoiser,
    agc: AudioProcessing,
    last_agc_cfg: (u32, u32, u32),
    stereo_detected: bool,
    in_fifo: VecDeque<f32>,
    out_fifo: VecDeque<f32>,
}

impl Default for VoiceProcessor {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceProcessor {
    pub fn new() -> Self {
        let params = Params::new();
        let headroom = params.headroom_db();
        let max_gain = params.max_gain_db();
        let max_noise = params.max_noise_dbfs();
        let mut out_fifo = VecDeque::with_capacity(BLOCK * 4);
        out_fifo.resize(BLOCK, 0.0);
        Self {
            denoiser: Denoiser::new(),
            agc: build_agc(headroom, max_gain, max_noise),
            last_agc_cfg: (headroom.to_bits(), max_gain.to_bits(), max_noise.to_bits()),
            stereo_detected: false,
            in_fifo: VecDeque::with_capacity(BLOCK * 4),
            out_fifo,
        }
    }

    pub fn reset(&mut self) {
        self.denoiser.reset();
        self.stereo_detected = false;
        self.in_fifo.clear();
        self.out_fifo.clear();
        self.out_fifo.resize(BLOCK, 0.0);
    }

    /// Enqueues mono-downmixed input samples before creating any `&mut` output slices
    /// (prevents aliasing UB when a VST2 host calls `processReplacing` in place).
    pub fn enqueue_inputs(&mut self, ch0: &[f32], ch1: Option<&[f32]>) {
        let frames = ch0.len();
        if let Some(c1) = ch1 {
            if !self.stereo_detected && c1.iter().take(frames).any(|&s| s.is_finite() && s.abs() > 1e-4) {
                self.stereo_detected = true;
            }
            if self.stereo_detected {
                for i in 0..frames {
                    let s0 = ch0.get(i).copied().unwrap_or(0.0);
                    let s1 = c1.get(i).copied().unwrap_or(0.0);
                    let s = 0.5 * (s0 + s1);
                    self.in_fifo.push_back(if s.is_finite() { s } else { 0.0 });
                }
                return;
            }
        }
        for &s in ch0 {
            self.in_fifo.push_back(if s.is_finite() { s } else { 0.0 });
        }
    }

    /// Processes all complete 480-sample blocks and writes output samples.
    pub fn process_and_write(&mut self, out0: &mut [f32], out1: Option<&mut [f32]>, params: &Params) {
        let frames = out0.len();
        if frames == 0 {
            return;
        }

        // Update AGC2 config only when parameters change.
        let headroom = params.headroom_db();
        let max_gain = params.max_gain_db();
        let max_noise = params.max_noise_dbfs();
        let cfg_key = (headroom.to_bits(), max_gain.to_bits(), max_noise.to_bits());
        if cfg_key != self.last_agc_cfg {
            let config = Config {
                gain_controller2: Some(GainController2 {
                    input_volume_controller: false,
                    adaptive_digital: Some(AdaptiveDigital {
                        headroom_db: headroom,
                        max_gain_db: max_gain,
                        initial_gain_db: 15.0,
                        max_gain_change_db_per_second: 6.0,
                        max_output_noise_level_dbfs: max_noise,
                    }),
                    fixed_digital: FixedDigital { gain_db: 0.0 },
                }),
                ..Default::default()
            };
            self.agc.apply_config(config);
            self.last_agc_cfg = cfg_key;
        }

        let denoise_on = params.denoise_on();
        let agc_on = params.agc_on();
        let out_gain_db = params.output_gain_db();
        let out_gain_lin = 10.0f32.powf(out_gain_db / 20.0);

        while self.in_fifo.len() >= BLOCK {
            let mut block = [0.0f32; BLOCK];
            for sample in &mut block {
                *sample = self.in_fifo.pop_front().unwrap_or(0.0);
            }

            if denoise_on {
                let _ = self.denoiser.process(&mut block);
            }

            if agc_on {
                let mut agc_out = [0.0f32; BLOCK];
                if self
                    .agc
                    .process_capture_f32(&[&block[..]], &mut [&mut agc_out])
                    .is_ok()
                {
                    block.copy_from_slice(&agc_out);
                }
            }

            for sample in &block {
                self.out_fifo.push_back(soft_clip(*sample * out_gain_lin));
            }
        }

        if let Some(o1) = out1 {
            for i in 0..frames {
                let s = self.out_fifo.pop_front().unwrap_or(0.0);
                out0[i] = s;
                if let Some(dst) = o1.get_mut(i) {
                    *dst = s;
                }
            }
        } else {
            for dst in out0.iter_mut() {
                *dst = self.out_fifo.pop_front().unwrap_or(0.0);
            }
        }
    }

    pub fn process_block(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]], params: &Params) {
        if let Some(ch0) = inputs.first() {
            self.enqueue_inputs(ch0, inputs.get(1).copied());
        } else if let Some(out0) = outputs.first() {
            for _ in 0..out0.len() {
                self.in_fifo.push_back(0.0);
            }
        }
        let (first, rest) = match outputs.split_first_mut() {
            Some(parts) => parts,
            None => return,
        };
        self.process_and_write(first, rest.first_mut().map(|s| &mut **s), params);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rms(samples: &[f32]) -> f32 {
        let sum: f64 = samples.iter().map(|s| (*s as f64) * (*s as f64)).sum();
        (sum / samples.len().max(1) as f64).sqrt() as f32
    }

    #[test]
    fn stationary_noise_is_attenuated() {
        let mut proc = VoiceProcessor::new();
        let params = Params::new();
        // Disable AGC so we measure pure DPDFNet2 noise suppression.
        params.set(1, 0.0);

        let mut seed: u32 = 0x1234_5678;
        let mut next_noise = || -> f32 {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            ((seed as f32 / u32::MAX as f32) * 2.0 - 1.0) * 0.05
        };

        let in_buf: Vec<f32> = (0..(BLOCK * 60)).map(|_| next_noise()).collect();
        let mut out_buf = vec![0.0f32; in_buf.len()];
        proc.process_block(&[&in_buf], &mut [&mut out_buf], &params);

        let in_rms = rms(&in_buf[BLOCK * 30..]);
        let out_rms = rms(&out_buf[BLOCK * 30..]);
        let atten_db = 20.0 * (in_rms / out_rms.max(1e-9)).log10();
        assert!(out_buf.iter().all(|s| s.is_finite()), "output contains NaN/Inf");
        assert!(
            atten_db > 15.0,
            "expected >15 dB noise attenuation, got {atten_db:.1} dB (in={in_rms:.5}, out={out_rms:.5})"
        );
    }

    #[test]
    fn odd_buffer_sizes_stream_cleanly() {
        let mut proc = VoiceProcessor::new();
        let params = Params::new();
        let sizes = [128usize, 441, 512, 73, 480, 960];
        let mut phase = 0.0f32;

        for &n in &sizes {
            let mut input = vec![0.0f32; n];
            for s in &mut input {
                *s = (phase * std::f32::consts::TAU).sin() * 0.1;
                phase = (phase + 220.0 / SAMPLE_RATE as f32) % 1.0;
            }
            let mut out_l = vec![0.0f32; n];
            let mut out_r = vec![0.0f32; n];
            proc.process_block(&[&input, &input], &mut [&mut out_l, &mut out_r], &params);

            for s in out_l.iter().chain(out_r.iter()) {
                assert!(s.is_finite() && (-1.0..=1.0).contains(s));
            }
        }
    }
}
