//! Fixed 16 kHz front end of GigaAM v4. Read the actual window/filter bank
//! from the shipped model. Only their sparse representation is cached.
use anyhow::{bail, ensure, Context, Result};
use std::path::Path;

fn varint(bytes: &mut &[u8]) -> Option<usize> {
    let mut x = 0usize;
    for shift in (0..usize::BITS).step_by(7) {
        let (&v, tail) = bytes.split_first()?;
        *bytes = tail;
        x |= usize::from(v & 127) << shift;
        if v < 128 {
            return Some(x);
        }
    }
    None
}

// Only the length-delimited fields of these small, local ONNX files are
// needed. No recursion, allocations based on a declared size or unsafe casts.
fn field<'a>(
    mut data: &'a [u8],
    key: usize,
    predicate: impl Fn(&[u8]) -> bool,
) -> Option<&'a [u8]> {
    while !data.is_empty() {
        let tag = varint(&mut data)?;
        let len = match tag & 7 {
            0 => {
                varint(&mut data)?;
                continue;
            }
            1 => 8,
            2 => varint(&mut data)?,
            5 => 4,
            _ => return None,
        };
        let (part, rest) = data.split_at_checked(len)?;
        if tag == (key << 3 | 2) && predicate(part) {
            return Some(part);
        }
        data = rest;
    }
    None
}
pub(super) fn tensor<'a>(file: &'a [u8], name: &str) -> Result<&'a [u8]> {
    let graph = field(file, 7, |_| true).context("GigaAM: missing graph")?;
    let t = field(graph, 5, |t| field(t, 8, |_| true) == Some(name.as_bytes()))
        .with_context(|| format!("GigaAM: missing {name}"))?;
    field(t, 9, |_| true)
        .or_else(|| field(t, 4, |_| true))
        .or_else(|| field(t, 5, |_| true))
        .context("GigaAM: missing data")
}
pub(super) fn zero_points(file: &[u8], name: &str, n: usize) -> Result<Vec<i16>> {
    let mut b = tensor(file, name)?;
    let mut z = Vec::with_capacity(n);
    for _ in 0..n {
        let u = varint(&mut b).context("GigaAM: invalid zero point")?;
        z.push(i16::from(u8::try_from(u)?));
    }
    ensure!(b.is_empty(), "GigaAM: wrong channel count");
    Ok(z)
}
pub(super) fn floats(file: &[u8], name: &str, n: usize) -> Result<Vec<f32>> {
    let data = tensor(file, name)?;
    ensure!(data.len() == 4 * n, "GigaAM: wrong size for {name}");
    let v: Vec<_> = data
        .chunks_exact(4)
        .map(|p| f32::from_le_bytes(p.try_into().unwrap()))
        .collect();
    if v.iter().any(|x| !x.is_finite()) {
        bail!("GigaAM: invalid {name}")
    }
    Ok(v)
}
pub(super) struct Front {
    window: Vec<f32>,
    // At most two triangular filters intersect a given frequency.
    filters: Vec<(usize, usize, f32)>,
    twiddle: [(f32, f32); 320],
    order: [usize; 64],
}
impl Front {
    pub fn load(path: &Path) -> Result<Self> {
        let file = std::fs::read(path)?;
        let window = floats(&file, "hann_window", 320)?;
        let bank = floats(&file, "filters_cast", 161 * 64)?;
        let filters = bank
            .iter()
            .enumerate()
            .filter(|(_, w)| **w != 0.0)
            .map(|(i, w)| (i / 64, i % 64, *w))
            .collect();
        let twiddle = std::array::from_fn(|k| {
            let (s, c) = (-std::f64::consts::TAU * k as f64 / 320.).sin_cos();
            (c as f32, s as f32)
        });
        let order = std::array::from_fn(|k| k.reverse_bits() >> (usize::BITS - 6));
        Ok(Self {
            window,
            filters,
            twiddle,
            order,
        })
    }
    // Mixed-radix 320 = 5 * 64. Transform the five interleaved lanes,
    // then combine only the 161 bins of a one-sided real STFT.
    fn spectrum(&self, x: &[f32], power: &mut [f32; 161]) {
        let mut re = [[0f32; 64]; 5];
        let mut im = [[0f32; 64]; 5];
        for lane in 0..5 {
            let (r, s) = (&mut re[lane], &mut im[lane]);
            for k in 0..64 {
                let idx = self.order[k] * 5 + lane;
                r[k] = x[idx] * self.window[idx];
            }
            let mut half = 1;
            while half < 64 {
                let step = 160 / half;
                for base in (0..64).step_by(half * 2) {
                    for k in 0..half {
                        let j = base + k;
                        let h = j + half;
                        let (c, b) = self.twiddle[k * step];
                        let a = r[h] * c - s[h] * b;
                        let d = r[h] * b + s[h] * c;
                        r[h] = r[j] - a;
                        s[h] = s[j] - d;
                        r[j] += a;
                        s[j] += d;
                    }
                }
                half *= 2;
            }
        }
        for (k, v) in power.iter_mut().enumerate() {
            let j = k % 64;
            let (mut a, mut b) = (re[0][j], im[0][j]);
            for m in 1..5 {
                let (c, d) = self.twiddle[(k * m) % 320];
                a += c * re[m][j] - d * im[m][j];
                b += d * re[m][j] + c * im[m][j];
            }
            *v = a * a + b * b;
        }
    }
    pub fn process(&self, pcm: &[f32]) -> (Vec<f32>, usize) {
        let n = pcm.len().div_ceil(160) + 9;
        let mut features = vec![0.; n * 64];
        let mut scratch = [0f32; 320];
        let mut power = [0.; 161];
        for t in 0..n {
            let pos = t * 160;
            let frame = if pos >= 800 && pos + 320 <= pcm.len() + 800 {
                &pcm[pos - 800..pos - 480]
            } else {
                scratch.fill(0.);
                let start = pos.saturating_sub(800).min(pcm.len());
                let end = (pos + 320).saturating_sub(800).min(pcm.len());
                if start < end {
                    let j = 800usize.saturating_sub(pos);
                    scratch[j..j + end - start].copy_from_slice(&pcm[start..end]);
                }
                &scratch[..]
            };
            self.spectrum(frame, &mut power);
            let mut bins = [0f32; 64];
            for &(i, j, w) in &self.filters {
                bins[j] += power[i] * w;
            }
            for (j, b) in bins.into_iter().enumerate() {
                features[j * n + t] = b.clamp(1e-9, 1e9).ln();
            }
        }
        (features, n)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn short_data_rejected() {
        assert!(tensor(&[58, 255, 255, 255], "x").is_err());
    }
    #[test]
    #[ignore = "requires GigaAM release assets"]
    fn matches_direct_dft() {
        let f = Front::load(Path::new("assets/gigaam_v4.onnx")).unwrap();
        let x: Vec<f32> = (0..320)
            .map(|k| ((k * 313 % 89) as f32 - 44.0) / 120.)
            .collect();
        let mut bins = [0.; 161];
        f.spectrum(&x, &mut bins);
        for (k, pow) in bins.iter().enumerate() {
            let (mut a, mut b) = (0., 0.);
            for (t, v) in x.iter().enumerate() {
                let (s, c) = (-std::f64::consts::TAU * (t * k) as f64 / 320.).sin_cos();
                let w = (v * f.window[t]) as f64;
                a += w * c;
                b += w * s;
            }
            let expected = a * a + b * b;
            assert!(
                (*pow as f64 - expected).abs() < 2e-5 * (1. + expected),
                "{k}"
            );
        }
        for n in [0, 1, 159, 160, 161, 319, 320, 321, 31200] {
            let (v, len) = f.process(&vec![0.; n]);
            assert_eq!(len, (n + 1600).div_ceil(160) - 1);
            assert!(v.iter().all(|v| *v == 1e-9f32.ln()));
        }
    }
}
