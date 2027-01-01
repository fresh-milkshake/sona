use crate::{
    audio::{self, *},
    engine::{Dictionary, Engine},
};
use anyhow::{Context, Result};
use serde::Deserialize;
use std::{
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU8, Ordering::SeqCst},
        mpsc, Arc,
    },
    time::{Duration, Instant},
};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Deserialize)]
pub struct Job {
    #[serde(default)]
    pub profile: crate::context::Profile,
    #[serde(default)]
    pub sources: crate::sources::Options,
    #[serde(skip)]
    pub source_target: Option<(isize, isize, u32)>,
    #[serde(skip)]
    pub hold: Option<crate::dictation::Delivery>,
    pub model: String,
    pub threads: usize,
    pub file: Option<PathBuf>,
    device: String,
    custom: String,
    standard: bool,
}
pub struct Control {
    pub status: Arc<AtomicU8>,
    pub mic: Arc<AtomicBool>,
    tx: mpsc::Sender<Option<Job>>,
}
impl Control {
    pub fn start(&self, j: Job) -> Result<(), String> {
        if !matches!(j.model.as_str(), "tiny" | "giga") || !(1..=4).contains(&j.threads) {
            return Err("Проверьте выбранную модель и потоки".into());
        }
        if j.file
            .as_ref()
            .is_some_and(|p| !p.is_absolute() || !p.is_file())
        {
            return Err("Файл не найден".into());
        }
        self.status
            .compare_exchange(0, RUN, SeqCst, SeqCst)
            .map_err(|_| "Уже идёт распознавание")?;
        self.mic.store(j.file.is_none(), SeqCst);
        self.tx.send(Some(j)).map_err(|_| {
            self.status.store(0, SeqCst);
            "Перезапустите Sona".to_string()
        })
    }
    pub fn hide(&self) {
        if self.mic.load(SeqCst) {
            let _ = self
                .status
                .fetch_update(SeqCst, SeqCst, |s| matches!(s, RUN | PAUSE).then_some(STOP));
        }
        let _ = self.tx.send(None);
    }
    pub fn new(app: AppHandle) -> Self {
        let (tx, rx) = mpsc::channel::<Option<Job>>();
        let status = Arc::new(AtomicU8::new(0));
        let mic = Arc::new(AtomicBool::new(false));
        let (flag, recording) = (status.clone(), mic.clone());
        std::thread::spawn(move || {
            let mut cached = None;
            loop {
                let mut job = match rx.recv_timeout(Duration::from_secs(90)) {
                    Ok(Some(j)) => j,
                    Ok(None) | Err(mpsc::RecvTimeoutError::Timeout) => {
                        cached = None;
                        continue;
                    }
                    _ => break,
                };
                let start = Instant::now();
                let hold = job.hold.take();
                let mut transcript = String::new();
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    process(
                        &app,
                        &flag,
                        &mut cached,
                        job,
                        hold.as_ref().map(|_| &mut transcript),
                    )
                }));
                let (seconds, error) = match result {
                    Ok(Ok(seconds)) => (seconds, String::new()),
                    Ok(Err(e)) => (0., format!("{e:#}")),
                    Err(_) => {
                        cached = None;
                        (0., "Ошибка движка. Попробуйте другую модель.".into())
                    }
                };
                recording.store(false, SeqCst);
                let mut delivery_error = "";
                let mut token = 0u32;
                if let Some(task) = hold {
                    token = task.id;
                    if task.external()
                        && flag.load(SeqCst) == STOP
                        && error.is_empty()
                        && !transcript.trim().is_empty()
                    {
                        if crate::dictation::released(&app, token) {
                            if let Err(e) = task.send(&transcript) {
                                delivery_error = e;
                            }
                        } else {
                            delivery_error = "Диктовка прервана. Текст остался в Sona.";
                        }
                    }
                    crate::dictation::end(&app, token);
                }
                let cancelled = flag.swap(0, SeqCst) == CANCEL;
                let _ = app.emit(
                    "complete",
                    (
                        seconds,
                        start.elapsed().as_secs_f64(),
                        cancelled,
                        error,
                        token,
                        delivery_error,
                    ),
                );
            }
        });
        Self { status, tx, mic }
    }
}
type Cache = Option<(PathBuf, usize, Engine)>;
fn process(
    app: &AppHandle,
    status: &Arc<AtomicU8>,
    cache: &mut Cache,
    mut job: Job,
    mut transcript: Option<&mut String>,
) -> Result<f64> {
    let store = app.state::<crate::models::Store>();
    let weights = store
        .weights(&job.model, &job.profile.speech_language)
        .map_err(anyhow::Error::msg)?;
    let live = job.file.is_none();
    let pending = crate::sources::begin(job.profile.enabled, job.sources, job.source_target);
    let dict = Dictionary::new(&job.custom, job.standard)?;
    let input = if live {
        Some(
            Microphone::open(&job.device, status.clone())
                .context("Не удалось включить микрофон")?,
        )
    } else {
        None
    };
    if live {
        let _ = app.emit("capturing", ());
    }
    if !matches!(cache,Some((path,n,_)) if path==&weights && *n==job.threads) {
        *cache = None;
        let assets = std::env::current_exe()?.parent().unwrap().join("assets");
        let engine = if job.model == "tiny" {
            Engine::tiny(&weights, &store.0.join("tiny"), job.threads)
        } else {
            Engine::load(&weights, &job.model, job.threads, &assets)
        }
        .context("Не удалось открыть модель. Переустановите её в меню выбора")?;
        *cache = Some((weights, job.threads, engine));
    }
    if status.load(SeqCst) == CANCEL {
        return Ok(0.);
    }
    job.profile.candidates.extend(pending.finish());
    let mut dec = cache
        .as_mut()
        .unwrap()
        .2
        .configured(&dict, live, &job.profile)?;
    let mut samples = 0;
    let mut emit = |text: String, stable: bool| {
        if stable && !text.is_empty() {
            if let Some(out) = transcript.as_mut() {
                if !out.is_empty() {
                    out.push(' ')
                }
                out.push_str(&text)
            }
        }
        let _ = app.emit("words", (text, stable));
    };
    if let Some(mic) = input {
        mic.read(|part| {
            samples += part.len();
            let rms = (part.iter().map(|x| x * x).sum::<f32>() / part.len() as f32).sqrt();
            let _ = app.emit("level", (samples as f64 / 16000., rms));
            dec.feed(part, false, &mut emit)
        })?;
        if status.load(SeqCst) != CANCEL {
            dec.feed(&[], true, &mut emit)?
        }
    } else if let Some(path) = job.file {
        let total = audio::duration(&path).unwrap_or_default();
        let _ = app.emit("progress", (0., total));
        let mut last = Instant::now() - Duration::from_secs(1);
        let mut meter = |n: usize, pcm: &[f32]| {
            if last.elapsed().as_millis() >= 48 {
                let _ = app.emit("progress", (n as f64 / 16000., total, envelope(pcm)));
                last = Instant::now();
            }
        };
        FileAudio::open(&path)?.read(|part| {
            if status.load(SeqCst) == CANCEL {
                return Ok(false);
            }
            samples += part.len();
            dec.feed_metered(part, false, &mut emit, |pcm, pending| {
                meter(samples.saturating_sub(pending), pcm)
            })?;
            Ok(true)
        })?;
        if status.load(SeqCst) != CANCEL {
            dec.feed_metered(&[], true, &mut emit, |pcm, pending| {
                meter(samples.saturating_sub(pending), pcm)
            })?
        }
    }
    Ok(samples as f64 / 16000.)
}
// Reduce PCM to one byte per visible column, at most ~21 updates/s.
fn envelope(pcm: &[f32]) -> Vec<u8> {
    pcm.chunks(pcm.len().div_ceil(91).max(1))
        .map(|slice| {
            let power = slice.iter().map(|x| x * x).sum::<f32>() / slice.len() as f32;
            let level = power.sqrt();
            ((level - 0.00035).max(0.).sqrt() * 4.2 * 255.).round() as u8
        })
        .collect()
}
#[cfg(test)]
mod tests {
    #[test]
    fn file_levels() {
        let mut a = vec![0.; 16000];
        a[7300..8000].fill(0.05);
        let y = super::envelope(&a);
        assert_eq!(y.len(), 91);
        assert_eq!(y[0], 0);
        assert!(y[43] > 100);
        assert_eq!(y[90], 0);
    }
}
