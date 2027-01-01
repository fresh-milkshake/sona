#![allow(dead_code)]
#[path = "../audio.rs"]
mod audio;
#[path = "../context.rs"]
mod context;
#[path = "../engine.rs"]
mod engine;
#[path = "../giga.rs"]
mod giga;
use std::io::Write;
use std::{
    fs,
    path::Path,
    time::{Duration, Instant},
};
fn main() -> anyhow::Result<()> {
    let p = std::env::args().nth(1).unwrap();
    let file = Path::new(&p);
    let dict = engine::Dictionary::new("", true)?;
    let out = std::env::args().nth(2).expect("output directory");
    let dir = Path::new(&out);
    fs::create_dir_all(dir)?;
    let filter = std::env::args().nth(3).unwrap_or_default();
    let only = std::env::args().nth(4).unwrap_or_default();
    // Explicit, disposable profile for transfer tests. The desktop user's
    // settings and external applications are never consulted by this CLI.
    let profile: context::Profile = if let Some(path) = std::env::args_os().nth(5) {
        serde_json::from_slice(&fs::read(path)?)?
    } else {
        Default::default()
    };
    anyhow::ensure!(
        matches!(only.as_str(), "" | "tiny" | "giga"),
        "Expected tiny or giga"
    );
    let mut log = fs::File::create(dir.join("run.csv"))?;
    writeln!(log,"model,mode,audio_s,load_s,time_s,first_text_at_s,updates,segments,words,flush_ms,estimated_peak_backlog_ms,meter_updates,meter_total_ms,threads,checks,applied")?;
    for model in ["giga", "tiny"] {
        if !only.is_empty() && only != model {
            continue;
        }
        for (live, threads, mode) in [(false, 4, "file"), (true, 2, "stream"), (false, 2, "file2")]
        {
            if !filter.is_empty() && filter != mode {
                continue;
            }
            let start = Instant::now();
            let mut net =
                engine::Engine::load(Path::new("assets"), model, threads, Path::new("assets"))?;
            let load = start.elapsed().as_secs_f64();
            let begin = Instant::now();
            let mut dec = net.configured(&dict, live, &profile)?;
            let mut n = 0usize;
            let (mut text, mut stamps) = (Vec::new(), Vec::new());
            let mut previews = 0;
            let mut meter_time = Duration::ZERO;
            let mut levels = 0;
            let mut last = Instant::now() - Duration::from_secs(2);
            let mut meter = |pcm: &[f32], _: usize| {
                if last.elapsed().as_millis() < 48 {
                    return;
                }
                last = Instant::now();
                let signal: Vec<_> = pcm
                    .chunks(pcm.len().div_ceil(91).max(1))
                    .map(|slice| {
                        let power = slice.iter().map(|x| x * x).sum::<f32>() / slice.len() as f32;
                        ((power.sqrt() - 0.00035).max(0.).sqrt() * 4.2 * 255.).round() as u8
                    })
                    .collect();
                std::hint::black_box(serde_json::to_vec(&signal).unwrap());
                levels += 1;
                meter_time += last.elapsed();
            };
            let mut first = 0.;
            let mut queue = 0.0f64;
            let mut peak = 0.0f64;
            let mut emit = |v: String, stable: bool, t: f64| {
                if v.is_empty() {
                    return;
                }
                if first == 0. {
                    first = t;
                }
                if stable {
                    stamps.push(format!("{t:.2}\t{v}"));
                    text.push(v);
                } else {
                    previews += 1
                }
            };
            let mut next = 60;
            audio::FileAudio::open(file)?.read(|pcm| {
                for b in pcm.chunks(if live { 960 } else { 16000 }) {
                    let tick = Instant::now();
                    n += b.len();
                    let t = n as f64 / 16000.;
                    dec.feed_metered(b, false, |s, k| emit(s, k, t), &mut meter)?;
                    queue =
                        (queue - b.len() as f64 / 16000.).max(0.) + tick.elapsed().as_secs_f64();
                    peak = peak.max(queue);
                    if t >= next as f64 {
                        println!("{model} {mode} {t:.1} {}", begin.elapsed().as_secs_f32());
                        next += 60;
                    }
                }
                Ok(true)
            })?;
            let end = Instant::now();
            let t = n as f64 / 16000.;
            dec.feed_metered(&[], true, |s, k| emit(s, k, t), &mut meter)?;
            let flush = end.elapsed().as_secs_f64() * 1000.;
            let elapsed = begin.elapsed().as_secs_f64();
            let joined = text.join(" ");
            let words = joined.split_whitespace().count();
            let row=format!("{model},{mode},{t:.3},{load:.3},{elapsed:.3},{first:.3},{previews},{},{words},{flush:.2},{:.1},{levels},{:.2},{threads},{},{}",text.len(),peak*1000.,meter_time.as_secs_f64()*1000.,dec.context.checks,dec.context.applied);
            println!("{row}");
            writeln!(log, "{row}")?;
            log.flush()?;
            fs::write(dir.join(format!("{model}-{mode}.txt")), joined)?;
            fs::write(dir.join(format!("{model}-{mode}.tsv")), stamps.join("\n"))?;
        }
    }
    Ok(())
}
