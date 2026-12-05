//! The pack's native tests (PACK-37), a file for each kernel, and what they share: m2-dsp's harness
//! (`m2_dsp::testing`), read against the pack's manifest, and a count of what a thread allocates.

pub(crate) use m2_dsp::testing::*;

mod clav;
mod cpu;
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
