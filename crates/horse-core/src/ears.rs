//! Ears: when a spoken turn is over. Silero VAD (MIT) tells speech from other
//! sound, and Smart Turn v3 (BSD-2-Clause) tells a finished question from a
//! pause in the middle of one, both on the processor through ONNX Runtime.
//! They are fetched into the data folder the first time Talk needs them;
//! without them a turn ends by its quiet, as before.
use crate::catalog::{Entry, File};
use crate::talk::{Judge, CHUNK};
use ort::session::Session;
use ort::value::Tensor;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Mutex;

/// The two models, pinned to the commit their checksums were taken at.
fn entry() -> Entry {
    let file = |repo: &str, path: &str, size, sha256: &str, revision: &str| File {
        repo: repo.into(),
        path: path.into(),
        size,
        sha256: sha256.into(),
        revision: revision.into(),
    };
    Entry {
        id: "ears".into(),
        name: "Silero VAD and Smart Turn v3".into(),
        does: "Hears when you have finished speaking.".into(),
        roles: vec![],
        licence: "MIT and BSD 2-Clause: free for any use.".into(),
        recommended: vec![],
        untested: false,
        files: vec![
            file(
                "onnx-community/silero-vad",
                "onnx/model.onnx",
                2_243_022,
                "a4a068cd6cf1ea8355b84327595838ca748ec29a25bc91fc82e6c299ccdc5808",
                "e71cae966052b992a7eca6b17738916ce0eca4ec",
            ),
            file(
                "pipecat-ai/smart-turn-v3",
                "smart-turn-v3.2-cpu.onnx",
                8_679_182,
                "2bb026316b14a660486a75b1733cd3fbab8c2fd0314dc9af7be49f8cca967e4f",
                "f766f81d3cfdf7737ac64aad813d91bbfd56bf93",
            ),
        ],
    }
}

/// Where the models are kept: their own folder in the app's data folder.
pub fn dir() -> PathBuf {
    crate::engines::data_root().join("ears")
}

fn paths(dir: &Path) -> (PathBuf, PathBuf) {
    let e = entry();
    let at = |i: usize| dir.join(crate::catalog::save_path(&e, &e.files[i]));
    (at(0), at(1))
}

/// Fetches the models into `dir` unless they are there: resumable and checked.
pub fn ensure(dir: &Path, on: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    ensure_from(crate::hub::HUB, dir, on)
}

pub fn ensure_from(base: &str, dir: &Path, on: &mut dyn FnMut(u64, u64)) -> Result<(), String> {
    let e = entry();
    crate::catalog::download_from(base, &[&e], dir, on, &AtomicBool::new(false))
}

/// The models, loaded once and shared: one turn listens at a time.
pub struct Ears {
    vad: Session,
    turn: Session,
    /// Silero's memory between chunks, and the end of the chunk before.
    state: Vec<f32>,
    context: Vec<f32>,
    /// A model could not run: the turn goes back to the quiet rule, and these are dropped.
    failed: bool,
}

impl Ears {
    pub fn load(dir: &Path) -> Result<Ears, String> {
        let (vad, turn) = paths(dir);
        // only what was fetched and checked is ever loaded
        for (p, f) in [&vad, &turn].into_iter().zip(&entry().files) {
            use sha2::{Digest, Sha256};
            let bytes =
                std::fs::read(p).map_err(|e| format!("Could not read {}: {e}", p.display()))?;
            if bytes.len() as u64 != f.size || format!("{:x}", Sha256::digest(&bytes)) != f.sha256 {
                return Err(format!("{} is not the one fetched.", p.display()));
            }
        }
        let env = ort::init()
            .build()
            .map_err(|e| format!("Could not start ONNX Runtime: {e}"))?;
        let open = |p: &Path| -> Result<Session, String> {
            let why = |e: &dyn std::fmt::Display| format!("Could not open {}: {e}", p.display());
            Session::builder(&env)
                .map_err(|e| why(&e))?
                .with_intra_threads(1)
                .map_err(|e| why(&e))?
                .commit_from_file(p)
                .map_err(|e| why(&e))
        };
        Ok(Ears {
            vad: open(&vad)?,
            turn: open(&turn)?,
            state: vec![0.0; 2 * 128],
            context: vec![0.0; 64],
            failed: false,
        })
    }
}

/// The models of `dir`, loaded the first time they are all there; None
/// (the quiet rule) while they are not.
pub fn shared(dir: &Path) -> std::sync::MutexGuard<'static, Option<Ears>> {
    static EARS: Mutex<Option<Ears>> = Mutex::new(None);
    let mut ears = EARS.lock().unwrap_or_else(|e| e.into_inner());
    if ears.as_ref().is_some_and(|e| e.failed) {
        *ears = None;
    }
    if ears.is_none() {
        let (vad, turn) = paths(dir);
        if vad.is_file() && turn.is_file() {
            *ears = Ears::load(dir).ok();
        }
    }
    ears
}

impl Judge for Ears {
    fn reset(&mut self) {
        self.state.fill(0.0);
        self.context.fill(0.0);
    }

    fn speech(&mut self, chunk: &[f32]) -> f32 {
        let mut input = self.context.clone();
        input.extend_from_slice(chunk);
        self.context.copy_from_slice(&chunk[CHUNK - 64..]);
        let run = || -> ort::Result<f32> {
            let out = self.vad.run(ort::inputs![
                "input" => Tensor::from_array(([1usize, input.len()], input))?,
                "state" => Tensor::from_array(([2usize, 1, 128], self.state.clone()))?,
                "sr" => Tensor::from_array(([0usize; 0], vec![16000i64]))?,
            ])?;
            let p = out["output"].try_extract_tensor::<f32>()?.1[0];
            let state = out["stateN"].try_extract_tensor::<f32>()?.1.to_vec();
            self.state = state;
            Ok(p)
        };
        run().unwrap_or_else(|_| {
            self.failed = true;
            0.0
        })
    }

    fn failed(&self) -> bool {
        self.failed
    }

    fn finished(&mut self, audio: &[f32]) -> f32 {
        let features = features(audio);
        let run = || -> ort::Result<f32> {
            let out = self.turn.run(ort::inputs![
                "input_features" => Tensor::from_array(([1usize, MELS, FRAMES], features))?,
            ])?;
            Ok(out["logits"].try_extract_tensor::<f32>()?.1[0])
        };
        run().unwrap_or_else(|_| {
            self.failed = true;
            0.0
        })
    }
}

const MELS: usize = 80;
/// 8 s at a 10 ms hop.
const FRAMES: usize = 800;
const N_FFT: usize = 400;
const HOP: usize = 160;
const RATE: f32 = 16000.0;

/// Whisper's log-mel features of the last 8 s of `audio` (padded with silence
/// in front), as Smart Turn was trained on: the samples brought to zero mean
/// and unit variance, a periodic Hann window of 400, a 160 hop, 80 Slaney mel
/// bands, log10 clamped to 8 below the loudest, scaled by (x + 4) / 4.
pub fn features(audio: &[f32]) -> Vec<f32> {
    let n = FRAMES * HOP;
    let mut x = vec![0f32; n];
    let tail = &audio[audio.len().saturating_sub(n)..];
    x[n - tail.len()..].copy_from_slice(tail);
    let mean = x.iter().map(|&v| v as f64).sum::<f64>() / n as f64;
    let var = x.iter().map(|&v| (v as f64 - mean).powi(2)).sum::<f64>() / n as f64;
    let sd = (var + 1e-7).sqrt();
    let x: Vec<f32> = x.iter().map(|&v| ((v as f64 - mean) / sd) as f32).collect();
    // centred frames: the signal mirrored at both ends by half a window
    let half = N_FFT / 2;
    let at = |i: isize| -> f32 {
        let n = n as isize;
        let j = if i < 0 {
            -i
        } else if i >= n {
            2 * (n - 1) - i
        } else {
            i
        };
        x[j as usize]
    };
    let (cos, sin, window, filters) = tables();
    let bins = N_FFT / 2 + 1;
    let mut mel = vec![0f32; MELS * FRAMES];
    let mut frame = vec![0f32; N_FFT];
    let mut power = vec![0f32; bins];
    for t in 0..FRAMES {
        let start = (t * HOP) as isize - half as isize;
        for (k, f) in frame.iter_mut().enumerate() {
            *f = at(start + k as isize) * window[k];
        }
        for (b, p) in power.iter_mut().enumerate() {
            let (c, s) = (&cos[b * N_FFT..][..N_FFT], &sin[b * N_FFT..][..N_FFT]);
            let (mut re, mut im) = (0f32, 0f32);
            for k in 0..N_FFT {
                re += frame[k] * c[k];
                im += frame[k] * s[k];
            }
            *p = re * re + im * im;
        }
        for m in 0..MELS {
            let w = &filters[m * bins..][..bins];
            let e: f32 = w.iter().zip(&power).map(|(a, b)| a * b).sum();
            mel[m * FRAMES + t] = e.max(1e-10).log10();
        }
    }
    let top = mel.iter().cloned().fold(f32::MIN, f32::max);
    mel.iter()
        .map(|&v| (v.max(top - 8.0) + 4.0) / 4.0)
        .collect()
}

type Tables = (Vec<f32>, Vec<f32>, Vec<f32>, Vec<f32>);

/// The DFT's cosines and sines, the window and the mel filters, made once.
fn tables() -> &'static Tables {
    static T: std::sync::OnceLock<Tables> = std::sync::OnceLock::new();
    T.get_or_init(|| {
        let bins = N_FFT / 2 + 1;
        let tau = std::f64::consts::TAU;
        let mut cos = vec![0f32; bins * N_FFT];
        let mut sin = vec![0f32; bins * N_FFT];
        for b in 0..bins {
            for k in 0..N_FFT {
                let a = tau * (b * k % N_FFT) as f64 / N_FFT as f64;
                cos[b * N_FFT + k] = a.cos() as f32;
                sin[b * N_FFT + k] = a.sin() as f32;
            }
        }
        let window = (0..N_FFT)
            .map(|k| (0.5 - 0.5 * (tau * k as f64 / N_FFT as f64).cos()) as f32)
            .collect();
        // Slaney's mel scale: linear below 1 kHz, logarithmic above
        let to_mel = |f: f64| {
            if f < 1000.0 {
                3.0 * f / 200.0
            } else {
                15.0 + 27.0 * (f / 1000.0).ln() / 6.4f64.ln()
            }
        };
        let to_hz = |m: f64| {
            if m < 15.0 {
                200.0 * m / 3.0
            } else {
                1000.0 * (6.4f64.ln() * (m - 15.0) / 27.0).exp()
            }
        };
        let top = to_mel(RATE as f64 / 2.0);
        let edges: Vec<f64> = (0..MELS + 2)
            .map(|i| to_hz(top * i as f64 / (MELS + 1) as f64))
            .collect();
        let mut filters = vec![0f32; MELS * bins];
        for m in 0..MELS {
            let (lo, mid, hi) = (edges[m], edges[m + 1], edges[m + 2]);
            let norm = 2.0 / (hi - lo);
            for b in 0..bins {
                let f = b as f64 * RATE as f64 / N_FFT as f64;
                let w = ((f - lo) / (mid - lo)).min((hi - f) / (hi - mid)).max(0.0);
                filters[m * bins + b] = (w * norm) as f32;
            }
        }
        (cos, sin, window, filters)
    })
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_model_file_that_is_not_the_one_fetched_is_never_loaded() {
        let d = tempfile::tempdir().unwrap();
        let (vad, turn) = paths(d.path());
        for p in [&vad, &turn] {
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, b"something else").unwrap();
        }
        let why = Ears::load(d.path()).err().unwrap();
        assert!(why.contains("not the one fetched"), "{why}");
    }

    use super::*;

    #[test]
    fn features_of_a_tone_peak_in_its_own_band() {
        let tone: Vec<f32> = (0..16000)
            .map(|i| (std::f32::consts::TAU * 1000.0 * i as f32 / 16000.0).sin() * 0.3)
            .collect();
        let f = features(&tone);
        assert_eq!(f.len(), MELS * FRAMES);
        // the last frame is in the tone: its loudest band holds 1 kHz (band 26 of 80 on Slaney's scale)
        let last: Vec<f32> = (0..MELS).map(|m| f[m * FRAMES + FRAMES - 2]).collect();
        let loudest = (0..MELS)
            .max_by(|&a, &b| last[a].total_cmp(&last[b]))
            .unwrap();
        assert!((25..=28).contains(&loudest), "band {loudest}");
        // the silence in front is flat and 8 below the loudest, so (-8 + 4) / 4 under it
        let top = f.iter().cloned().fold(f32::MIN, f32::max);
        assert!((f[0] - (top - 2.0)).abs() < 1e-4, "{} {top}", f[0]);
    }

    #[test]
    fn the_models_are_fetched_from_their_pinned_commit_and_checked() {
        let e = entry();
        for f in &e.files {
            assert_eq!(f.revision.len(), 40, "{}", f.path);
            assert_eq!(f.sha256.len(), 64, "{}", f.path);
        }
        let d = tempfile::tempdir().unwrap();
        // nothing on disk: no models, so the quiet rule
        assert!(Ears::load(d.path()).is_err());
        let (vad, turn) = paths(d.path());
        assert_eq!(vad, d.path().join("silero-vad/model.onnx"));
        assert_eq!(
            turn,
            d.path().join("smart-turn-v3/smart-turn-v3.2-cpu.onnx")
        );
    }

    /// The real models, when a check has already fetched them: speech against
    /// a hum, and Smart Turn's answer is a probability.
    #[test]
    fn the_real_models_tell_a_tone_from_quiet() {
        let d = dir();
        let Ok(mut ears) = Ears::load(&d) else {
            return eprintln!("skipped: no models in {}", d.display());
        };
        ears.reset();
        let hum: Vec<f32> = (0..CHUNK).map(|i| (i as f32 * 0.07).sin() * 0.05).collect();
        let p = ears.speech(&hum);
        assert!((0.0..0.5).contains(&p), "a hum is not speech: {p}");
        let f = ears.finished(&vec![0.0; 16000]);
        assert!((0.0..=1.0).contains(&f), "{f}");
    }
}
