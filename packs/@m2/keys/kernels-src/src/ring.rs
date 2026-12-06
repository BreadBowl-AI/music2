//! A delay line read between samples, as m2-dsp's `Line` is (4-point Hermite), but a power of two
//! long, so each read finds its samples with a mask, not a division: the rotary reads six a sample.

#[derive(Default)]
pub(crate) struct Ring {
    buf: Vec<f32>,
    mask: usize,
    pos: usize,
}

impl Ring {
    /// Room for at least `len` samples.
    pub(crate) fn new(len: usize) -> Self {
        let n = len.max(8).next_power_of_two();
        Ring { buf: vec![0.0; n], mask: n - 1, pos: 0 }
    }

    /// As `new` left it, in place.
    pub(crate) fn clear(&mut self) {
        self.buf.fill(0.0);
        self.pos = 0;
    }

    pub(crate) fn push(&mut self, x: f32) {
        self.pos = (self.pos + 1) & self.mask;
        self.buf[self.pos] = x;
    }

    /// The signal `d` samples ago, between samples (`d` from 1 to its length less 3).
    pub(crate) fn read(&self, d: f32) -> f32 {
        let d = d.clamp(1.0, (self.buf.len() - 3) as f32);
        let i = d as usize;
        let t = d - i as f32;
        let at = |back: usize| self.buf[self.pos.wrapping_sub(back) & self.mask];
        let (y0, y1, y2, y3) = (at(i - 1), at(i), at(i + 1), at(i + 2));
        let c1 = 0.5 * (y2 - y0);
        let c2 = y0 - 2.5 * y1 + 2.0 * y2 - 0.5 * y3;
        let c3 = 0.5 * (y3 - y0) + 1.5 * (y1 - y2);
        ((c3 * t + c2) * t + c1) * t + y1
    }
}
