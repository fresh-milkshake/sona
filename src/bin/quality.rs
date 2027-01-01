#![allow(dead_code)]
#[path = "../audio.rs"]
mod audio;
#[path = "../context.rs"]
mod context;
#[path = "../engine.rs"]
mod engine;
#[path = "../giga.rs"]
mod giga;
use std::{fs, io::Write, path::Path, time::Instant};
fn main() -> anyhow::Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    let src = fs::read(&args[0])?;
    let mut pcm = vec![];
    let mut b = src.as_slice();
    while b.len() >= 4 {
        let n = u32::from_le_bytes(b[0..4].try_into().unwrap()) as usize;
        anyhow::ensure!(n % 2 == 0 && n <= b.len() - 4);
        pcm.push(
            b[4..4 + n]
                .chunks_exact(2)
                .map(|p| i16::from_le_bytes([p[0], p[1]]) as f32 / 32768.0)
                .collect::<Vec<_>>(),
        );
        b = &b[4 + n..];
    }
    let dict = engine::Dictionary::new("", true)?;
    let mut f = fs::File::create(&args[1])?;
    let live = args.get(2).is_some_and(|s| s == "stream");
    let model = args.get(3).map_or("tiny", String::as_str);
    anyhow::ensure!(
        matches!(model, "tiny" | "giga") && b.is_empty(),
        "Bad model or truncated batch"
    );
    let profiles: Vec<serde_json::Value> = match args.get(4) {
        Some(path) => serde_json::from_slice(&fs::read(path)?)?,
        None => vec![serde_json::json!({}); pcm.len()],
    };
    anyhow::ensure!(profiles.len() == pcm.len(), "Expected one profile per clip");
    let mut net = engine::Engine::load(
        Path::new("assets"),
        model,
        if live { 2 } else { 4 },
        Path::new("assets"),
    )?;
    let now = Instant::now();
    for (x, row) in pcm.iter().zip(profiles) {
        let mut profile: context::Profile = serde_json::from_value(row.clone())?;
        profile.heading = row
            .get("heading")
            .and_then(|v| v.as_str())
            .unwrap_or_default()
            .to_owned();
        let tick = Instant::now();
        let mut d = net.configured(&dict, live, &profile)?;
        let mut parts = vec![];
        let mut emit = |v: String, stable| {
            if stable {
                parts.push(v)
            }
        };
        for chunk in x.chunks(if live { 960 } else { 16000 }) {
            d.feed(chunk, false, &mut emit)?;
        }
        d.feed(&[], true, &mut emit)?;
        writeln!(
            f,
            "{:.6}\t{}",
            tick.elapsed().as_secs_f64(),
            parts.join(" ")
        )?;
    }
    println!("{} {:.4}s", args[1], now.elapsed().as_secs_f64());
    Ok(())
}
