//! Single-frame RNN-T joiner. Retain the original three per-channel
//! quantized projections. The acoustic projection changes once per frame,
//! the language projection only when a non-blank token has been emitted.
use super::features::{floats, tensor, zero_points};
use anyhow::{ensure, Result};
use std::path::Path;

struct Projection {
    // Tiles of 32 outputs. Each adjacent pair of i16 values is multiplied
    // by one adjacent pair of input activations using an i32 accumulator.
    weights: Vec<i16>,
    scale: Vec<f32>,
    bias: Vec<f32>,
}
impl Projection {
    fn load(file: &[u8], name: &str, bias: &str, inputs: usize, outputs: usize) -> Result<Self> {
        let q = tensor(file, &format!("{name}_quantized"))?;
        let scale = floats(file, &format!("{name}_scale"), outputs)?;
        let zero = zero_points(file, &format!("{name}_zero_point"), outputs)?;
        let bias = floats(file, bias, outputs)?;
        ensure!(
            inputs <= 768
                && inputs % 2 == 0
                && q.len() == inputs * outputs
                && scale.iter().all(|v| *v > 0.),
            "GigaAM: invalid matrix"
        );
        let mut weights = Vec::with_capacity(inputs * outputs.next_multiple_of(32));
        for start in (0..outputs).step_by(32) {
            for k in (0..inputs).step_by(2) {
                for j in start..start + 32 {
                    if j < outputs {
                        weights.push(i16::from(q[k * outputs + j]) - zero[j]);
                        weights.push(i16::from(q[(k + 1) * outputs + j]) - zero[j]);
                    } else {
                        weights.extend_from_slice(&[0, 0]);
                    }
                }
            }
        }
        Ok(Self {
            weights,
            scale,
            bias,
        })
    }
    fn project(&self, x: &[f32], y: &mut [f32]) {
        let (lo, hi) = x
            .iter()
            .fold((0f32, 0f32), |(l, h), &v| (l.min(v), h.max(v)));
        let scale = if hi > lo { (hi - lo) / 255. } else { 1. };
        let zero = (-lo / scale).round_ties_even().clamp(0., 255.) as i16;
        let mut data = [0i16; 768];
        for (d, v) in data.iter_mut().zip(x) {
            *d = ((*v / scale).round_ties_even() as i16).clamp(-zero, 255 - zero);
        }
        assert_eq!(y.len(), self.bias.len());
        let data = &data[..x.len()];
        for (j, (w, dst)) in self
            .weights
            .chunks_exact(32 * x.len())
            .zip(y.chunks_mut(32))
            .enumerate()
        {
            let sums = dot(data, w);
            for (p, value) in dst.iter_mut().enumerate() {
                let k = j * 32 + p;
                *value = (sums[p] as f32) * (scale * self.scale[k]) + self.bias[k];
            }
        }
    }
}

#[cfg(any(test, not(all(target_arch = "x86_64", target_feature = "avx2"))))]
fn scalar(x: &[i16], w: &[i16]) -> [i32; 32] {
    let mut acc = [0; 32];
    for (p, u) in x.chunks_exact(2).zip(w.chunks_exact(64)) {
        for (a, q) in acc.iter_mut().zip(u.chunks_exact(2)) {
            *a += p[0] as i32 * q[0] as i32 + p[1] as i32 * q[1] as i32;
        }
    }
    acc
}
#[cfg(not(all(target_arch = "x86_64", target_feature = "avx2")))]
use scalar as dot;

#[cfg(all(target_arch = "x86_64", target_feature = "avx2"))]
#[inline]
fn dot(x: &[i16], w: &[i16]) -> [i32; 32] {
    use std::arch::x86_64::*;
    // SAFETY: this branch is compiled only with AVX2. Each block contains
    // exactly 64 i16 entries and each store covers eight of the 32 outputs.
    // Products are accumulated without i16 saturation (768*255^2 < 2^31).
    unsafe {
        let mut acc = [_mm256_setzero_si256(); 4];
        for (p, u) in x.chunks_exact(2).zip(w.chunks_exact(64)) {
            let pair = _mm256_set1_epi32((p[0] as u16 as i32) | ((p[1] as i32) << 16));
            for (j, a) in acc.iter_mut().enumerate() {
                let weights = _mm256_loadu_si256(u.as_ptr().add(16 * j).cast());
                *a = _mm256_add_epi32(*a, _mm256_madd_epi16(pair, weights));
            }
        }
        let mut sums = [0i32; 32];
        for (j, a) in acc.into_iter().enumerate() {
            _mm256_storeu_si256(sums.as_mut_ptr().add(8 * j).cast(), a);
        }
        sums
    }
}
pub(super) struct Joint {
    audio: Projection,
    text: Projection,
    output: Projection,
}
impl Joint {
    pub fn load(path: &Path) -> Result<Self> {
        let f = std::fs::read(path)?;
        Ok(Self {
            audio: Projection::load(&f, "val_2", "enc.bias", 768, 320)?,
            text: Projection::load(&f, "val_5", "pred.bias", 320, 320)?,
            output: Projection::load(&f, "val_8", "joint_net.1.bias", 320, 1025)?,
        })
    }
    pub fn audio(&self, x: &[f32], out: &mut [f32; 320]) {
        self.audio.project(x, out)
    }
    pub fn language(&self, x: &[f32], out: &mut [f32; 320]) {
        self.text.project(x, out)
    }
    pub fn logits(&self, a: &[f32; 320], b: &[f32; 320], out: &mut [f32; 1025]) {
        let mut hidden = [0.; 320];
        for i in 0..320 {
            hidden[i] = (a[i] + b[i]).max(0.);
        }
        // Argmax and differences of logits are invariant under log-softmax.
        self.output.project(&hidden, out);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_i32_accumulation() {
        let x: Vec<i16> = (0..768).map(|p| ((p * 13) % 511 - 255) as i16).collect();
        let w: Vec<i16> = (0..768 * 32)
            .map(|p| ((p * 17) % 511 - 255) as i16)
            .collect();
        assert_eq!(dot(&x, &w), scalar(&x, &w));
    }
}
