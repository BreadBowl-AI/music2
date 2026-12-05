//! The pack's native tests (PACK-37), a file for each kernel, and what they share: m2-dsp's harness
//! (`m2_dsp::testing`), read against the pack's manifest, and a count of what a thread allocates.

pub(crate) use m2_dsp::testing::*;

mod clav;
mod cpu;
mod drive;
mod epiano;
mod organ;
mod rotary;
mod tremolo;

/// The manifest's file: the pack's.
const MANIFEST: &str = include_str!("../../m2pkg.toml");

/// The defaults of the pack's `kernel`, by port, with `names` checked against the manifest's order
/// (an input without a default reads 0), then `changes` by place.
pub(crate) fn patch(kernel: &str, names: &[&str], changes: &[(usize, f32)]) -> Vec<f32> {
    let mut p = defaults_in(MANIFEST, kernel, names);
    for &(port, v) in changes {
        p[port] = v;
    }
    p
}

pub(crate) fn cents(f: f64, want: f64) -> f64 {
    1200.0 * (f / want).log2()
}

/// The power of a partial at `f`, in dB: all in the window's main lobe about it (8 bins each way).
pub(crate) fn power_at(spec: &[(f64, f64)], f: f64) -> f64 {
    let bin = spec[1].0;
    let p: f64 = spec.iter().filter(|s| (s.0 - f).abs() <= 8.0 * bin).map(|s| s.1).sum();
    10.0 * p.max(1e-300).log10()
}

/// The power between `lo` and `hi` Hz, in dB.
pub(crate) fn power_between(spec: &[(f64, f64)], lo: f64, hi: f64) -> f64 {
    let p: f64 = spec.iter().filter(|s| s.0 >= lo && s.0 <= hi).map(|s| s.1).sum();
    10.0 * p.max(1e-300).log10()
}

/// The mean power of `x[from..to]` above about 6 kHz at 48 kHz (a 4th-order difference), in dB.
pub(crate) fn highs_db(x: &[f32], from: usize, to: usize) -> f64 {
    let hp = |i: usize| (x[i] - 4.0 * x[i - 1] + 6.0 * x[i - 2] - 4.0 * x[i - 3] + x[i - 4]) as f64;
    let p = (from.max(4)..to).map(|i| hp(i).powi(2)).sum::<f64>() / (to - from.max(4)).max(1) as f64;
    10.0 * p.max(1e-300).log10()
}

/// The frequency of a level's rise and fall: `x` rectified and averaged over each millisecond,
/// then the strongest frequency of that between `lo` and `hi` Hz.
pub(crate) fn wobble_hz(x: &[f32], sr: f32, lo: f64, hi: f64) -> f64 {
    let ms = (sr / 1000.0) as usize;
    let env: Vec<f32> = x.chunks(ms).map(|c| c.iter().map(|v| v * v).sum::<f32>() / c.len() as f32).collect();
    let mean = env.iter().sum::<f32>() / env.len() as f32;
    let env: Vec<f32> = env.iter().map(|v| v - mean).collect();
    peak_hz(&env, 1000.0, lo, hi)
}

/// The frequency of the partial near `f0` (within a few hertz), from how far its phase moves: its
/// phase in a window of 0.1 s (Hann) at `from`, and again 0.2 s later. A decay changes its level,
/// never its phase, so this hears a fading note's pitch as well as a held one's.
pub(crate) fn phase_hz(x: &[f32], sr: f32, from: usize, f0: f64) -> f64 {
    let n = (0.1 * sr) as usize;
    let gap = (0.2 * sr) as usize;
    let at = |start: usize| {
        let (mut re, mut im) = (0.0, 0.0);
        for i in 0..n {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            let t = (start + i) as f64 / sr as f64;
            let a = std::f64::consts::TAU * f0 * t;
            re += w * x[start + i] as f64 * a.cos();
            im -= w * x[start + i] as f64 * a.sin();
        }
        im.atan2(re)
    };
    let mut d = at(from + gap) - at(from);
    while d > std::f64::consts::PI {
        d -= std::f64::consts::TAU;
    }
    while d < -std::f64::consts::PI {
        d += std::f64::consts::TAU;
    }
    f0 + d / (std::f64::consts::TAU * gap as f64 / sr as f64)
}

// ---------------------------------------------------------------- measured as on the recordings
// The measurements the tests against recordings of a real organ make, made here exactly as the
// organ track's analysis made them on the recordings (forward filters, no look-ahead), so a number
// taken from a recording is the number a test holds.

/// A 4th-order Butterworth high- or low-pass at `fc`: two biquads (Q 0.5412 and 1.3066), run forward.
pub(crate) fn butter4(x: &[f32], sr: f32, fc: f64, high: bool) -> Vec<f32> {
    let mut y: Vec<f64> = x.iter().map(|&v| v as f64).collect();
    for q in [0.5412, 1.3066] {
        let w = std::f64::consts::TAU * fc / sr as f64;
        let (cw, alpha) = (w.cos(), w.sin() / (2.0 * q));
        let b = if high { [(1.0 + cw) / 2.0, -(1.0 + cw), (1.0 + cw) / 2.0] } else { [(1.0 - cw) / 2.0, 1.0 - cw, (1.0 - cw) / 2.0] };
        let a0 = 1.0 + alpha;
        let (a1, a2) = (-2.0 * cw / a0, (1.0 - alpha) / a0);
        let (b0, b1, b2) = (b[0] / a0, b[1] / a0, b[2] / a0);
        let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
        for v in y.iter_mut() {
            let out = b0 * *v + b1 * x1 + b2 * x2 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, *v, y1, out);
            *v = out;
        }
    }
    y.iter().map(|&v| v as f32).collect()
}

/// The RMS of each `n` samples of `x`.
pub(crate) fn rms_every(x: &[f32], n: usize) -> Vec<f64> {
    x.chunks_exact(n).map(|c| (c.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / n as f64).sqrt()).collect()
}

/// The `p`th percentile (0 to 100) of `v`, between neighbours as numpy's default.
pub(crate) fn percentile(v: &[f64], p: f64) -> f64 {
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    let at = p / 100.0 * (s.len() - 1) as f64;
    let (i, t) = (at.floor() as usize, at.fract());
    if i + 1 < s.len() { s[i] + t * (s[i + 1] - s[i]) } else { s[i] }
}

/// The median of `v`.
pub(crate) fn median(v: &[f64]) -> f64 {
    percentile(v, 50.0)
}

fn db64(v: f64) -> f64 {
    20.0 * v.max(1e-12).log10()
}

/// The key click of a note that starts at sample `at` of `x`: its level above 6 kHz every 0.25 ms,
/// against the steady note's RMS (150 to 350 ms on): (that level's peak in dB, and how many ms it
/// stays within 20 dB of its peak in the 25 ms from 1 ms before the note).
pub(crate) fn click_of(x: &[f32], sr: f32, at: usize) -> (f64, f64) {
    let pre = (0.004 * sr) as usize;
    let mut seg = vec![0.0; pre.saturating_sub(at)];
    seg.extend_from_slice(&x[at.saturating_sub(pre)..at + (0.4 * sr) as usize]);
    let steady = &seg[pre + (0.15 * sr) as usize..pre + (0.35 * sr) as usize];
    let note = (steady.iter().map(|&v| (v as f64).powi(2)).sum::<f64>() / steady.len() as f64).sqrt();
    let n = (0.00025 * sr) as usize;
    let l: Vec<f64> = rms_every(&butter4(&seg, sr, 6000.0, true), n).iter().map(|&e| db64(e) - db64(note)).collect();
    let w = &l[pre / n - 4..pre / n + (0.025 * sr) as usize / n];
    let peak = w.iter().copied().fold(f64::MIN, f64::max);
    (peak, w.iter().filter(|&&v| v > peak - 20.0).count() as f64 * n as f64 / sr as f64 * 1000.0)
}

/// A band's level every ms (dB), averaged over 25 ms.
pub(crate) fn band_level(x: &[f32], sr: f32, lo: f64, hi: f64) -> Vec<f64> {
    let y = butter4(&butter4(x, sr, lo, true), sr, hi, false);
    let l: Vec<f64> = rms_every(&y, (sr / 1000.0) as usize).iter().map(|&e| db64(e)).collect();
    l.windows(25).map(|w| w.iter().sum::<f64>() / 25.0).collect()
}

/// How far a band's level swings, in dB: from its 5th to its 95th percentile.
pub(crate) fn band_swing(x: &[f32], sr: f32, lo: f64, hi: f64) -> f64 {
    let l = band_level(x, sr, lo, hi);
    percentile(&l, 95.0) - percentile(&l, 5.0)
}

/// How far a lone sine's pitch swings, in cents from its 5th to its 95th percentile: its frequency
/// from each period between rising zero crossings, averaged over 25 ms.
pub(crate) fn pitch_swing(x: &[f32], sr: f32) -> f64 {
    let ups: Vec<f64> = (1..x.len())
        .filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0)
        .map(|i| (i - 1) as f64 + x[i - 1] as f64 / (x[i - 1] - x[i]) as f64)
        .collect();
    let f: Vec<f64> = ups.windows(2).map(|w| sr as f64 / (w[1] - w[0])).collect();
    let k = ((0.025 * f.iter().sum::<f64>() / f.len() as f64) as usize).max(1);
    let smooth: Vec<f64> = f.windows(k).map(|w| w.iter().sum::<f64>() / k as f64).collect();
    let mid = median(&smooth);
    let c: Vec<f64> = smooth.iter().map(|&v| 1200.0 * (v / mid).log2()).collect();
    percentile(&c, 95.0) - percentile(&c, 5.0)
}

pub(crate) mod counting {
    //! A count of what this thread allocates and frees.
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static HERE: Cell<u64> = const { Cell::new(0) };
    }

    pub struct Counting;

    fn count() {
        let _ = HERE.try_with(|c| c.set(c.get() + 1));
    }

    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            count();
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            count();
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            count();
            unsafe { System.realloc(ptr, layout, size) }
        }
    }

    #[global_allocator]
    static COUNTING: Counting = Counting;

    /// What this thread has allocated and freed so far.
    pub fn here() -> u64 {
        HERE.with(Cell::get)
    }
}
