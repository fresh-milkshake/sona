use crate::context::{Context, Mark};
use anyhow::{ensure, Result};
use ort::{session::Session, value::TensorRef};
use std::path::Path;

#[path = "giga/features.rs"]
mod features;
#[path = "giga/hints.rs"]
mod hints;
#[path = "giga/joint.rs"]
mod joint;

pub struct Giga {
    front: features::Front,
    encoder: Session,
    predict: Session,
    joint: joint::Joint,
    vocab: Vec<String>,
}

impl Giga {
    pub fn load(dir: &Path, threads: usize, runtime: &Path) -> Result<Self> {
        ort::init_from(runtime.join("onnxruntime.dll"))?.commit();
        let load = |name: &str, n: usize| -> Result<Session> {
            let mut s = Session::builder()?
                .with_intra_threads(n)
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .with_inter_threads(1)
                .map_err(|e| anyhow::anyhow!("{e}"))?
                .with_intra_op_spinning(false)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            Ok(s.commit_from_file(dir.join(name))?)
        };
        let vocab: Vec<String> = std::fs::read_to_string(dir.join("v4_rnnt_e2e_vocab.txt"))?
            .lines()
            .enumerate()
            .map(|(i, s)| {
                let (piece, id) = s
                    .rsplit_once(' ')
                    .ok_or_else(|| anyhow::anyhow!("Повреждён словарь GigaAM"))?;
                ensure!(
                    id.parse::<usize>()? == i,
                    "Неверный индекс в словаре GigaAM"
                );
                Ok(piece.replace('▁', " "))
            })
            .collect::<Result<_>>()?;
        ensure!(
            vocab.len() == 1025 && vocab[1024] == "<blk>",
            "Повреждён словарь GigaAM"
        );
        Ok(Self {
            front: features::Front::load(&dir.join("gigaam_v4.onnx"))?,
            encoder: load("v4_rnnt_encoder.int8.onnx", threads)?,
            predict: load("v4_rnnt_e2e_decoder.int8.onnx", 1)?,
            joint: joint::Joint::load(&dir.join("v4_rnnt_e2e_joint.int8.onnx"))?,
            vocab,
        })
    }
    fn decode(
        &mut self,
        pcm: &[f32],
        origin: usize,
        mut timing: Option<&mut Vec<Mark>>,
        hints: &hints::Hints,
        preferred: Script,
    ) -> Result<String> {
        if pcm.len() < 1600 {
            return Ok(String::new());
        }
        let (features, count) = self.front.process(pcm);
        let e = self.encoder.run(ort::inputs![
            TensorRef::from_array_view(([1, 64, count], features.as_slice()))?,
            TensorRef::from_array_view(([1], &[count as i64][..]))?
        ])?;
        let (shape, enc) = e["encoded"].try_extract_tensor::<f32>()?;
        let length = e["encoded_len"]
            .try_extract_tensor::<i32>()?
            .1
            .first()
            .copied()
            .unwrap_or(-1) as usize;
        ensure!(
            shape.len() == 3 && shape[0] == 1 && shape[2] >= 0,
            "Неверный формат выхода GigaAM"
        );
        let stride = shape[2] as usize;
        ensure!(
            length <= stride && shape[1] == 768,
            "Неверная размерность тензора GigaAM"
        );
        let (mut h, mut c, mut d, mut frame) = ([0f32; 320], [0f32; 320], [0f32; 320], [0f32; 768]);
        let mut acoustic = [0f32; 320];
        let mut scores = [0f32; 1025];
        let mut next = Some(1024i64);
        let mut prefix = 0;
        let mut out = String::new();
        let mut leading = 0;
        for t in 0..length {
            for (j, v) in frame.iter_mut().enumerate() {
                *v = enc[j * stride + t];
            }
            self.joint.audio(&frame, &mut acoustic);
            for _ in 0..10 {
                // Predictor state is reused over all successive blanks.
                if let Some(token) = next.take() {
                    let r = self.predict.run(ort::inputs![
                        TensorRef::from_array_view(([1, 1], &[token][..]))?,
                        TensorRef::from_array_view(([1, 1, 320], &h[..]))?,
                        TensorRef::from_array_view(([1, 1, 320], &c[..]))?
                    ])?;
                    let state = r["dec"].try_extract_tensor::<f32>()?.1;
                    let hn = r["h"].try_extract_tensor::<f32>()?.1;
                    let cn = r["c"].try_extract_tensor::<f32>()?.1;
                    ensure!(
                        state.len() == 320 && hn.len() == 320 && cn.len() == 320,
                        "Неверная размерность декодера GigaAM"
                    );
                    self.joint.language(state, &mut d);
                    h.copy_from_slice(hn);
                    c.copy_from_slice(cn);
                }
                self.joint.logits(&acoustic, &d, &mut scores);
                let id =
                    scores
                        .iter()
                        .enumerate()
                        .fold(0, |best, (i, x)| if *x > scores[best] { i } else { best });
                if id == 1024 {
                    break;
                }
                // Blanks neither advance the spelling nor acquire a bonus.
                let id = preferred.choose(id, &self.vocab, &scores, out.is_empty());
                let id = hints.choose(&mut prefix, &self.vocab, &scores, id, out.is_empty());
                next = Some(id as i64);
                if let Some(marks) = timing.as_mut() {
                    if out.is_empty() {
                        leading = self.vocab[id].len() - self.vocab[id].trim_start().len()
                    }
                    marks.push((
                        out.len().saturating_sub(leading),
                        origin + t * pcm.len() / length,
                    ));
                }
                out.push_str(&self.vocab[id]);
            }
        }
        Ok(out.trim().to_owned())
    }
}

// v4 has a shared RU/EN output head and no language input. Only break
// near-ties at word starts. Never suppress names or change blank emissions.
#[derive(Clone, Copy, PartialEq, Default)]
enum Script {
    Latin,
    Cyrillic,
    #[default]
    Neutral,
}

impl Script {
    fn of(piece: &str) -> Self {
        match piece.trim_start().chars().next() {
            Some('A'..='Z' | 'a'..='z') => Self::Latin,
            Some('А'..='я' | 'ё' | 'Ё') => Self::Cyrillic,
            _ => Self::Neutral,
        }
    }

    fn choose(self, raw: usize, vocab: &[String], scores: &[f32], first: bool) -> usize {
        let boundary = vocab[raw].starts_with(' ');
        if self == Self::Neutral || (!boundary && !first) {
            return raw;
        }
        let script = Self::of(&vocab[raw]);
        if script == Self::Neutral || script == self {
            return raw;
        }
        let mut best = raw;
        let mut high = scores[raw] - 0.25;
        for (i, &score) in scores.iter().enumerate() {
            if score > high && vocab[i].starts_with(' ') == boundary && Self::of(&vocab[i]) == self
            {
                best = i;
                high = score;
            }
        }
        best
    }
}

// Rolling 10 ms energy windows. Never recompute stable text, only the open phrase.
#[derive(Default)]
pub struct Phrases {
    hints: hints::Hints,
    preferred: Script,
    buf: Vec<f32>,
    energy: Vec<f32>,
    last_preview: usize,
    origin: usize,
}
impl Phrases {
    pub fn set_language(&mut self, language: &str) {
        self.preferred = match language {
            "ru" => Script::Cyrillic,
            "en" => Script::Latin,
            _ => Script::Neutral,
        };
    }
    pub fn set_hints(&mut self, net: &Giga, phrases: &[String]) {
        self.hints = hints::Hints::compile(&net.vocab, phrases.iter().map(String::as_str));
    }

    // Keep every completed 10 ms block. A short last block is recalculated
    // when the next microphone packet completes it.
    fn append(&mut self, data: &[f32]) {
        let done = self.buf.len() / 160;
        self.buf.extend_from_slice(data);
        self.energy.truncate(done);
        self.energy.extend(
            self.buf[done * 160..]
                .chunks(160)
                .map(|a| a.iter().map(|x| x * x).sum::<f32>() / 160.),
        );
    }
    fn discard(&mut self, frames: usize) {
        let samples = (160 * frames).min(self.buf.len());
        self.energy.drain(..frames);
        self.buf.drain(..samples);
        self.origin += samples;
        self.last_preview = 0;
    }
    pub fn push(
        &mut self,
        net: &mut Giga,
        data: &[f32],
        live: bool,
        end: bool,
        context: &mut Context,
        mut emit: impl FnMut(String, bool),
        mut meter: impl FnMut(&[f32], usize),
    ) -> Result<()> {
        self.append(data);
        loop {
            let energy = &self.energy;
            let n = energy.len();
            if n == 0 {
                break;
            }
            let voiced: Vec<bool> = (0..n)
                .map(|i| {
                    energy[i.saturating_sub(4)..(i + 5).min(n)]
                        .iter()
                        .sum::<f32>()
                        > 0.00002846
                })
                .collect();
            let mut cut = 0;
            let mut last = 0;
            for (i, &talk) in voiced.iter().enumerate() {
                if talk {
                    last = i + 1
                }
                let gap = i + 1 - last;
                // Prefer a complete phrase over cutting on a short hesitation.
                if gap >= 48 && last > 0 && last + gap / 2 > if live { 140 } else { 500 } {
                    let mut right = i + 1;
                    while right < n && !voiced[right] {
                        right += 1
                    }
                    let mid = (last + right) / 2;
                    if live || n - mid > 180 {
                        cut = mid;
                        break;
                    }
                }
            }
            let cap = if live { 1000 } else { 1950 };
            if n > cap && (cut == 0 || cut > cap) {
                let s = if live { 580 } else { 900 };
                let stop = (n - 120).min(if live { 950 } else { 1660 });
                cut = s
                    + 12
                    + energy[s..stop]
                        .windows(25)
                        .enumerate()
                        .min_by(|a, b| a.1.iter().sum::<f32>().total_cmp(&b.1.iter().sum::<f32>()))
                        .map_or(0, |x| x.0);
            }
            let final_piece = cut > 0 || end;
            if cut == 0 {
                cut = n
            }
            let first = voiced[..cut].iter().position(|&x| x);
            let until = (cut * 160).min(self.buf.len());
            if let Some(start) = first {
                let interval = match self.last_preview {
                    0 => 115,
                    1..=299 => 185,
                    _ => 260,
                };
                if !final_piece && (!live || n < self.last_preview + interval) {
                    break;
                }
                let stop = voiced[..cut].iter().rposition(|&x| x).unwrap_or(start);
                // A pause would only rerun the previous draft. Final audio always runs.
                if !final_piece && cut - stop > 16 && self.last_preview != 0 {
                    break;
                }
                let a = &self.buf[start.saturating_sub(20) * 160..until.min((stop + 21) * 160)];
                if !live {
                    meter(a, self.buf.len() - until);
                }
                let offset = self.origin + start.saturating_sub(20) * 160;
                let mut marks = Vec::new();
                let mut text = net.decode(
                    a,
                    offset,
                    (final_piece && context.enabled()).then_some(&mut marks),
                    &self.hints,
                    self.preferred,
                )?;
                if final_piece {
                    text = context.refine(text, &marks, |b, e, name| {
                        let slice =
                            a.get(b.saturating_sub(offset)..e.saturating_sub(offset).min(a.len()))?;
                        // Only the proposed spelling may affect the check. An
                        // empty name explicitly requests a neutral second pass.
                        let check = hints::Hints::compile(&net.vocab, [name]);
                        net.decode(slice, 0, None, &check, self.preferred).ok()
                    });
                }
                emit(text, final_piece);
                self.last_preview = n;
            } else if !final_piece && n > 100 {
                if !live {
                    meter(&self.buf, 0)
                }
                self.discard(n - 30);
            }
            if !final_piece {
                break;
            }
            self.discard(cut);
        }
        Ok(())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn script_preference_only_breaks_close_word_start_ties() {
        let vocab = [" на", " na", "na", ".", "<blk>"].map(str::to_string);
        let scores = [2.0, 1.9, 1.98, 1.0, 1.0];
        assert_eq!(Script::Latin.choose(0, &vocab, &scores, false), 1);
        assert_eq!(Script::Cyrillic.choose(0, &vocab, &scores, false), 0);
        assert_eq!(Script::Cyrillic.choose(2, &vocab, &scores, false), 2);
        assert_eq!(Script::Latin.choose(4, &vocab, &scores, false), 4);
        assert_eq!(Script::Cyrillic.choose(3, &vocab, &scores, false), 3);
        assert_eq!(
            Script::Latin.choose(0, &vocab, &[2., 1., 1., 0., 0.], false),
            0
        );
    }
    #[test]
    fn packet_and_cut_invariance() {
        let mut p = Phrases::default();
        let x: Vec<_> = (0..6502).map(|k| (k % 347) as f32 / 347.).collect();
        for data in x.chunks(413) {
            p.append(data);
            assert_eq!(
                p.energy,
                p.buf
                    .chunks(160)
                    .map(|b| b.iter().map(|v| v * v).sum::<f32>() / 160.)
                    .collect::<Vec<_>>()
            );
            if p.energy.len() > 9 {
                p.discard(5);
            }
            assert_eq!(&x[p.origin..p.origin + p.buf.len()], p.buf);
        }
        p.discard(p.energy.len());
        assert_eq!(p.origin, x.len());
        assert!(p.energy.is_empty() && p.buf.is_empty());
    }
    #[test]
    #[ignore = "requires GigaAM release assets"]
    fn native_matches_exported_network() -> Result<()> {
        let dir = Path::new("assets");
        ort::init_from(dir.join("onnxruntime.dll"))?.commit();
        let open = |file: &str| -> Result<Session> {
            let mut session = Session::builder()?
                .with_intra_threads(1)
                .map_err(|e| anyhow::anyhow!("{e}"))?;
            Ok(session.commit_from_file(dir.join(file))?)
        };
        let mut original = open("gigaam_v4.onnx")?;
        let front = features::Front::load(&dir.join("gigaam_v4.onnx"))?;
        let mut state = 123u32;
        let mut rand = || {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            state as i32 as f32 / i32::MAX as f32
        };
        for n in [1600usize, 16001, 49600] {
            let signal: Vec<_> = (0..n)
                .map(|k| 0.2 * rand() + 0.3 * (k as f32 * 0.1).sin())
                .collect();
            let (mel, len) = front.process(&signal);
            let mut a = vec![0.; 800];
            a.extend_from_slice(&signal);
            a.resize((a.len() + 800).div_ceil(160) * 160, 0.);
            let f = original.run(ort::inputs![
                TensorRef::from_array_view(([1, a.len()], a.as_slice()))?,
                TensorRef::from_array_view(([1], &[a.len() as i64][..]))?
            ])?;
            let reference = f["features"].try_extract_tensor::<f32>()?.1;
            assert_eq!(
                f["features_lens"].try_extract_tensor::<i64>()?.1[0] as usize,
                len
            );
            assert_eq!(reference.len(), mel.len());
            let err = reference
                .iter()
                .zip(&mel)
                .map(|(x, y)| (x - y).abs())
                .sum::<f32>()
                / mel.len() as f32;
            println!("front n={n}: mean abs error {err}");
            assert!(err < 0.0001);
        }
        let net = joint::Joint::load(&dir.join("v4_rnnt_e2e_joint.int8.onnx"))?;
        let mut reference = open("v4_rnnt_e2e_joint.int8.onnx")?;
        let mut max_err = 0f32;
        let mut missed = 0;
        for _ in 0..96 {
            let x: [f32; 768] = std::array::from_fn(|_| rand() * 1.7);
            let d: [f32; 320] = std::array::from_fn(|_| rand());
            let (mut h, mut l, mut logits) = ([0.; 320], [0.; 320], [0.; 1025]);
            net.audio(&x, &mut h);
            net.language(&d, &mut l);
            net.logits(&h, &l, &mut logits);
            let r = reference.run(ort::inputs![
                TensorRef::from_array_view(([1, 768, 1], &x[..]))?,
                TensorRef::from_array_view(([1, 320, 1], &d[..]))?
            ])?;
            let scores = r["joint"].try_extract_tensor::<f32>()?.1;
            let best = |v: &[f32]| {
                v.iter()
                    .enumerate()
                    .max_by(|a, b| a.1.total_cmp(b.1))
                    .unwrap()
                    .0
            };
            missed += usize::from(best(scores) != best(&logits));
            for i in 0..1025 {
                max_err = max_err.max(((scores[i] - scores[0]) - (logits[i] - logits[0])).abs())
            }
        }
        println!("joint max delta error {max_err}, top-1 mismatches {missed}");
        assert_eq!(missed, 0);
        assert!(max_err < 0.035);
        Ok(())
    }
}
