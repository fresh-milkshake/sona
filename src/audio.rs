use anyhow::{bail, Context, Result};
use cpal::{
    self,
    traits::{DeviceTrait, HostTrait, StreamTrait},
    FromSample, SampleFormat, SizedSample,
};
use std::{
    io::{BufReader, Read},
    os::windows::process::CommandExt,
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicU8, Ordering::Relaxed},
        mpsc::{sync_channel, Receiver, RecvTimeoutError, SyncSender},
        Arc,
    },
    time::Duration,
};
pub const RUN: u8 = 1;
pub const PAUSE: u8 = 2;
pub const STOP: u8 = 3;
pub const CANCEL: u8 = 4;
const HIDDEN: u32 = 0x08000000;
pub fn inputs() -> Vec<String> {
    cpal::default_host()
        .input_devices()
        .map(|devs| devs.filter_map(|d| d.name().ok()).collect())
        .unwrap_or_default()
}
fn media_tool(tool: &str) -> Command {
    // Bypass the extra process created by a Chocolatey shim when its native binary exists.
    if let Some(root) = std::env::var_os("ChocolateyInstall") {
        let exe = Path::new(&root)
            .join("lib/ffmpeg/tools/ffmpeg/bin")
            .join(format!("{tool}.exe"));
        if exe.is_absolute() && exe.is_file() {
            return Command::new(exe);
        }
    }
    Command::new(tool)
}
pub fn duration(path: &Path) -> Option<f64> {
    let out = media_tool("ffprobe")
        .creation_flags(HIDDEN)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "file,pipe",
            "-show_entries",
            "format=duration",
            "-of",
            "csv=p=0",
        ])
        .arg(path)
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite() && *v > 0.)
}
pub struct FileAudio {
    child: Child,
}
impl Drop for FileAudio {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
impl FileAudio {
    pub fn open(path: &Path) -> Result<Self> {
        let child = media_tool("ffmpeg")
            .creation_flags(HIDDEN)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-protocol_whitelist",
                "file,pipe",
                "-threads",
                "2",
                "-i",
            ])
            .arg(path)
            .args([
                "-vn", "-map", "0:a:0", "-ar", "16000", "-ac", "1", "-f", "f32le", "pipe:1",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .context("Для чтения файлов нужен FFmpeg в PATH")?;
        Ok(Self { child })
    }
    pub fn read(&mut self, mut send: impl FnMut(&[f32]) -> Result<bool>) -> Result<()> {
        let mut reader = BufReader::new(self.child.stdout.take().unwrap());
        let mut buf = vec![0u8; 64000];
        let mut data = Vec::with_capacity(16000);
        loop {
            let mut used = 0;
            while used < buf.len() {
                let n = reader.read(&mut buf[used..])?;
                if n == 0 {
                    break;
                }
                used += n;
            }
            if used == 0 {
                break;
            }
            data.clear();
            data.extend(
                buf[..used]
                    .chunks_exact(4)
                    .map(|p| f32::from_le_bytes(p.try_into().unwrap()).clamp(-1., 1.)),
            );
            if !send(&data)? {
                return Ok(());
            }
        }
        if !self.child.wait()?.success() {
            bail!("Не удалось прочитать звуковую дорожку файла")
        }
        Ok(())
    }
}

// Band-limited mono resampler. The input callback only averages channels and hands off blocks.
const TAPS: usize = 48;
struct Resampler {
    bank: Vec<[f32; TAPS]>,
    step: f64,
    pos: f64,
    cache: Vec<f32>,
}
impl Resampler {
    fn new(rate: u32) -> Self {
        let step = rate as f64 / 16000.;
        let cutoff = 0.93 / step.max(1.);
        let bank = (0..=128)
            .map(|phase| {
                let mut h = [0f32; TAPS];
                for (i, c) in h.iter_mut().enumerate() {
                    let x = i as f64 - 23. - phase as f64 / 128.;
                    let p = x * std::f64::consts::PI;
                    let win = 0.42 + 0.5 * (p / 24.).cos() + 0.08 * (p / 12.).cos();
                    *c = (win
                        * if x == 0. {
                            cutoff
                        } else {
                            (cutoff * p).sin() / p
                        }) as f32;
                }
                let total: f32 = h.iter().sum();
                h.iter_mut().for_each(|c| *c /= total);
                h
            })
            .collect();
        Self {
            bank,
            step,
            pos: 0.,
            cache: vec![0.; 23],
        }
    }
    fn feed(&mut self, src: &[f32], dst: &mut Vec<f32>) {
        self.cache.extend_from_slice(src);
        while self.pos as usize + TAPS <= self.cache.len() {
            let i = self.pos as usize;
            let h = &self.bank[(self.pos.fract() * 128.).round() as usize];
            dst.push(
                h.iter()
                    .zip(&self.cache[i..i + TAPS])
                    .map(|(x, v)| x * v)
                    .sum(),
            );
            self.pos += self.step;
        }
        let drop = (self.pos as usize).min(self.cache.len());
        self.cache.drain(..drop);
        self.pos -= drop as f64;
    }
}
pub struct Microphone {
    stream: cpal::Stream,
    rx: Receiver<Vec<f32>>,
    resampler: Resampler,
    status: Arc<AtomicU8>,
    err: Arc<AtomicU8>,
}
fn capture<T: SizedSample>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    tx: SyncSender<Vec<f32>>,
    status: Arc<AtomicU8>,
    error: Arc<AtomicU8>,
) -> Result<cpal::Stream>
where
    f32: FromSample<T>,
{
    let channels = config.channels as usize;
    let err = error.clone();
    Ok(device.build_input_stream(
        config,
        move |samples: &[T], _| {
            if status.load(Relaxed) != RUN {
                return;
            }
            let mono: Vec<f32> = samples
                .chunks_exact(channels)
                .map(|frame| {
                    frame.iter().map(|s| s.to_sample::<f32>()).sum::<f32>() / channels as f32
                })
                .collect();
            if tx.try_send(mono).is_err() {
                err.store(2, Relaxed)
            }
        },
        move |_| error.store(1, Relaxed),
        None,
    )?)
}
impl Microphone {
    pub fn open(id: &str, status: Arc<AtomicU8>) -> Result<Self> {
        let host = cpal::default_host();
        let device = if id.is_empty() {
            host.default_input_device()
        } else {
            host.input_devices()?
                .find(|d| d.name().ok().as_deref() == Some(id))
        }
        .context("Микрофон не найден. Выберите другое устройство в настройках.")?;
        let cfg = device.default_input_config()?;
        let rate = cfg.sample_rate().0;
        let (tx, rx) = sync_channel(1024);
        let err = Arc::new(AtomicU8::new(0));
        macro_rules! typed {
            ($t:ty) => {
                capture::<$t>(&device, &cfg.config(), tx, status.clone(), err.clone())?
            };
        }
        let stream = match cfg.sample_format() {
            SampleFormat::F32 => typed!(f32),
            SampleFormat::I16 => typed!(i16),
            SampleFormat::I32 => typed!(i32),
            SampleFormat::U16 => typed!(u16),
            SampleFormat::F64 => typed!(f64),
            _ => bail!("Неподдерживаемый формат микрофона"),
        };
        stream.play()?;
        Ok(Self {
            stream,
            rx,
            resampler: Resampler::new(rate),
            status,
            err,
        })
    }
    pub fn read(mut self, mut send: impl FnMut(&[f32]) -> Result<()>) -> Result<()> {
        let mut block = Vec::with_capacity(2400);
        let mut paused = false;
        loop {
            match self.err.load(Relaxed) {
                1 => bail!("Микрофон отключён. Проверьте устройство и разрешения Windows."),
                2 => bail!("Процессор не успевает обработать звук. Попробуйте TinyASR."),
                _ => {}
            }
            let state = self.status.load(Relaxed);
            if state >= STOP {
                break;
            }
            if paused != (state == PAUSE) {
                paused = !paused;
                if paused {
                    let _ = self.stream.pause();
                } else {
                    self.stream.play()?
                }
            }
            match self.rx.recv_timeout(Duration::from_millis(40)) {
                Ok(x) => self.resampler.feed(&x, &mut block),
                Err(RecvTimeoutError::Disconnected) => bail!("Микрофон недоступен"),
                _ => {}
            }
            if block.len() >= 960 {
                send(&block)?;
                block.clear()
            }
        }
        drop(self.stream);
        if self.status.load(Relaxed) != CANCEL {
            while let Ok(x) = self.rx.try_recv() {
                self.resampler.feed(&x, &mut block)
            }
            self.resampler.feed(&[0.; 25], &mut block);
            if !block.is_empty() {
                send(&block)?
            }
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn stable_rate() {
        for rate in [44100, 48000, 16000, 96000] {
            let mut r = Resampler::new(rate);
            let mut dst = vec![];
            for x in vec![0.4; rate as usize].chunks(157) {
                r.feed(x, &mut dst)
            }
            r.feed(&[0.; 25], &mut dst);
            assert!(dst.len().abs_diff(16000) < 2);
            assert!(dst[100..15900].iter().all(|x| (x - 0.4).abs() < 0.001));
        }
    }
}
