//! The sound: blocks of 512 to 4096 values as their frequencies (Fourier's or the cosine transform's), each block's start
//! blended with the end of the one before.

use crate::bits::Bits;
use crate::{Track, bad};
use std::io;

/// Where the bands of frequencies end, in Hz (ffmpeg's `ff_wma_critical_freqs`).
const BANDS: [u32; 25] =
    [100, 200, 300, 400, 510, 630, 770, 920, 1080, 1270, 1480, 1720, 2000, 2320, 2700, 3150, 3700, 4400, 5300, 6400, 7700, 9500, 12000, 15500, 24500];

/// How many times eight values share their number of bits.
const RUNS: [u8; 16] = [2, 3, 4, 5, 6, 8, 9, 10, 11, 12, 13, 14, 15, 16, 32, 64];

pub struct Audio {
    dct: bool,
    /// transforms a block: one a channel (the cosine), or one for all, the channels in turn
    each: usize,
    /// values a transform, and those blended with the next one's
    len: usize,
    overlap: usize,
    /// where the bands end, in values
    bands: Vec<usize>,
    /// the step of each loudness
    steps: [f32; 96],
    /// the last block's end, by transform (none before the first)
    previous: Vec<Vec<f32>>,
    fft: Fft,
}

impl Audio {
    pub fn new(t: &Track) -> Audio {
        let channels = t.channels as usize;
        let mut len = if t.rate < 22050 { 512 } else if t.rate < 44100 { 1024 } else { 2048 };
        let (each, rate) = if t.dct { (channels, t.rate) } else { (1, t.rate * channels as u32) };
        if !t.dct {
            len *= channels;
        }
        let half = rate.div_ceil(2);
        let n = 1 + BANDS[..24].iter().take_while(|f| **f < half).count();
        let mut bands = vec![2];
        bands.extend(BANDS[..n - 1].iter().map(|f| (*f as usize * len / half as usize) & !1));
        bands.push(len);
        let root = if t.dct { len as f32 } else { 2.0 } / ((len as f32).sqrt() * 32768.0);
        let steps = std::array::from_fn(|i| (i as f32 * 0.152_891_65).exp() * root);
        Audio { dct: t.dct, each, len, overlap: len / 16, bands, steps, previous: Vec::new(), fft: Fft::new(if t.dct { len } else { len / 2 }, t.dct) }
    }

    /// The sound of a packet, after `out`'s: the channels in turn, 1 the loudest.
    pub fn decode(&mut self, packet: &[u8], out: &mut Vec<f32>) -> io::Result<()> {
        if packet.len() < 4 {
            return Ok(());
        }
        // (its size once decoded comes first)
        let mut b = Bits::new(&packet[4..]);
        while b.left() > 0 {
            if self.dct {
                b.skip(2);
            }
            let mut blocks = Vec::with_capacity(self.each);
            for _ in 0..self.each {
                let c = self.values(&mut b)?;
                blocks.push(if self.dct { self.fft.cosines(&c) } else { self.fft.waves(&c) });
            }
            for (i, x) in blocks.iter_mut().enumerate() {
                if let Some(was) = self.previous.get(i) {
                    // (over all the block's transforms in turn, a little further along for each)
                    let count = (self.overlap * self.each) as f32;
                    for (j, (v, w)) in x.iter_mut().zip(was).enumerate() {
                        let k = (i + j * self.each) as f32;
                        *v = (w * (count - k) + *v * k) / count;
                    }
                }
            }
            let keep = self.len - self.overlap;
            self.previous = blocks.iter().map(|x| x[keep..].to_vec()).collect();
            for k in 0..keep {
                out.extend(blocks.iter().map(|x| x[k]));
            }
            b.align32();
        }
        Ok(())
    }

    /// A transform's values, in their steps.
    fn values(&self, b: &mut Bits) -> io::Result<Vec<f32>> {
        let n = self.bands.len() - 1;
        if b.left() < 58 + 8 * n as isize {
            return Err(bad("a block of sound cut short"));
        }
        let mut c = vec![0f32; self.len];
        for v in &mut c[..2] {
            // (a float of theirs: its power, 23 bits, its sign)
            let power = b.get(5) as i32;
            let f = b.get(23) as f32 * 2f32.powi(power - 23);
            *v = if b.bit() { -f } else { f } * self.steps[0];
        }
        let steps: Vec<f32> = (0..n).map(|_| self.steps[b.get(8).min(95) as usize]).collect();
        let (mut i, mut band, mut step) = (2, 0, steps[0]);
        while i < self.len {
            let run = if b.bit() { RUNS[b.get(4) as usize] as usize * 8 } else { 8 };
            let end = (i + run).min(self.len);
            let bits = b.get(4);
            if bits == 0 {
                i = end;
                while self.bands[band] < i {
                    step = steps[band];
                    band += 1;
                }
                continue;
            }
            for (at, v) in c.iter_mut().enumerate().take(end).skip(i) {
                if self.bands[band] == at {
                    step = steps[band];
                    band += 1;
                }
                let q = b.get(bits);
                if q != 0 {
                    *v = if b.bit() { -step } else { step } * q as f32;
                }
            }
            i = end;
        }
        Ok(c)
    }
}

/// The transforms back to a wave, by a Fourier transform of `n` complex values.
struct Fft {
    n: usize,
    /// e^(2πik/n), k up to n/2
    turns: Vec<(f32, f32)>,
    /// between them: e^(πik/n) for the values packed two by two, e^(πik/2n) for the cosines
    halves: Vec<(f32, f32)>,
}

fn times(a: (f32, f32), b: (f32, f32)) -> (f32, f32) {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

impl Fft {
    fn new(n: usize, cosines: bool) -> Fft {
        let turn = |k: usize, of: usize| {
            let a = std::f64::consts::PI * k as f64 / of as f64;
            (a.cos() as f32, a.sin() as f32)
        };
        Fft { n, turns: (0..n / 2).map(|k| turn(2 * k, n)).collect(), halves: (0..n).map(|k| turn(k, if cosines { 2 * n } else { n })).collect() }
    }

    /// x[j] = Σ z[k] e^(2πijk/n), in place.
    fn run(&self, z: &mut [(f32, f32)]) {
        let n = self.n;
        let shift = usize::BITS - n.trailing_zeros();
        for i in 0..n {
            let j = i.reverse_bits() >> shift;
            if i < j {
                z.swap(i, j);
            }
        }
        let mut half = 1;
        while half < n {
            let step = n / (2 * half);
            for part in z.chunks_exact_mut(2 * half) {
                let (l, r) = part.split_at_mut(half);
                for (k, (a, b)) in l.iter_mut().zip(r).enumerate() {
                    let t = times(*b, self.turns[k * step]);
                    (*a, *b) = ((a.0 + t.0, a.1 + t.1), (a.0 - t.0, a.1 - t.1));
                }
            }
            half *= 2;
        }
    }

    /// From a real wave's Fourier values (2n of them: the first and the middle one, then real and imaginary in turn), the wave.
    fn waves(&self, c: &[f32]) -> Vec<f32> {
        let n = self.n;
        // (theirs turn the other way: the imaginary parts change sign)
        let x = |k: usize| match k {
            0 => (c[0], 0.0),
            k if k == n => (c[1], 0.0),
            k => (c[2 * k], -c[2 * k + 1]),
        };
        // the even and the odd values of the wave as one complex wave of half its length
        let mut z: Vec<(f32, f32)> = (0..n)
            .map(|k| {
                let (a, b) = (x(k), x(n - k));
                let (even, odd) = ((a.0 + b.0, a.1 - b.1), times((a.0 - b.0, a.1 + b.1), self.halves[k]));
                (0.5 * (even.0 - odd.1), 0.5 * (even.1 + odd.0))
            })
            .collect();
        self.run(&mut z);
        z.into_iter().flat_map(|(a, b)| [a, b]).collect()
    }

    /// From a wave's cosines (n of them), the wave: 2 Σ c[k] cos(π k (j + ½) / n), over n.
    fn cosines(&self, c: &[f32]) -> Vec<f32> {
        let n = self.n;
        // the wave with its even places first and its odd ones back from the end is a Fourier transform's
        let mut z: Vec<(f32, f32)> = (0..n)
            .map(|k| {
                let back = if k == 0 { 0.0 } else { c[n - k] };
                times((if k == 0 { 2.0 * c[0] } else { c[k] }, -back), self.halves[k])
            })
            .collect();
        self.run(&mut z);
        let by = 1.0 / n as f32;
        let mut out = vec![0.0; n];
        for j in 0..n / 2 {
            out[2 * j] = z[j].0 * by;
            out[2 * j + 1] = z[n - 1 - j].0 * by;
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The quick transforms against their sums written out.
    #[test]
    fn the_transforms_are_their_sums() {
        let n = 32;
        let c: Vec<f32> = (0..2 * n).map(|i| ((i * i * 7 + 3) % 23) as f32 - 11.0).collect();
        let pi = std::f64::consts::PI;
        let x = Fft::new(n, false).waves(&c);
        for (j, v) in x.iter().enumerate() {
            let turn = |k: usize| pi * (j * k) as f64 / n as f64;
            let mut s = 0.5 * (c[0] as f64 + c[1] as f64 * turn(n).cos());
            s += (1..n).map(|k| c[2 * k] as f64 * turn(k).cos() + c[2 * k + 1] as f64 * turn(k).sin()).sum::<f64>();
            assert!((s - *v as f64).abs() < 1e-3, "{j}: {s} {v}");
        }
        let x = Fft::new(n, true).cosines(&c[..n]);
        for (j, v) in x.iter().enumerate() {
            let s = 2.0 * (0..n).map(|k| c[k] as f64 * (pi * k as f64 * (j as f64 + 0.5) / n as f64).cos()).sum::<f64>();
            assert!((s / n as f64 - *v as f64).abs() < 1e-4, "{j}: {} {v}", s / n as f64);
        }
    }
}
