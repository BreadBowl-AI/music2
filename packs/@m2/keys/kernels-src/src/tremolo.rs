//! `tremolo`, the electric piano's tremolo (PACK-37): `stereo` on, it pans the sound from side to
//! side, as a Rhodes Suitcase's "vibrato" does (its two amps turned up and down in turn, by
//! m2-dsp's equal-power pan, so the two sides keep their power); off, it turns both sides up and
//! down together, as a Wurlitzer 200A's does. A sine, `rate` times a second, from its birth, `depth`
//! deep: at depth 0 its input passes bit for bit. Its sine and its control clock move only while the
//! song plays or sound is in it (RENDER-33). Port order must match the pack's `m2pkg.toml`.

use m2_dsp::fx::sane;
use m2_dsp::voice::{TICK, clampf, pan, sin2pi};
use m2_kernel::{Cfg, Io, Kernel, export};

const RATE: usize = 1;
const DEPTH: usize = 2;
const STEREO: usize = 3;
const PLAYING: usize = 4;

/// How long the depth and the stereo switch glide.
const GLIDE: f32 = 0.02;

pub struct Tremolo {
    sr: f32,
    phase: f32,
    /// The depth, and how stereo it is (0 or 1, gliding between), each gliding to its setting.
    depth: f32,
    stereo: f32,
    glide: f32,
    rate: f32,
    sub: u32,
    /// Samples since sound last came in, and how long it goes on after (a moment of silence inside a
    /// sound doesn't stop it).
    quiet: u32,
    hold: u32,
}

impl Tremolo {
    fn tick(&mut self, at: &dyn Fn(usize) -> f32) {
        let depth = clampf(at(DEPTH), 0.0, 1.0);
        let stereo = if at(STEREO) >= 0.5 { 1.0 } else { 0.0 };
        let first = self.depth.is_nan();
        for (x, to) in [(&mut self.depth, depth), (&mut self.stereo, stereo)] {
            *x = if first { to } else { to + (*x - to) * self.glide };
            if (*x - to).abs() <= 1e-6 {
                *x = to;
            }
        }
        self.rate = clampf(at(RATE), 1.0, 10.0);
    }
}

impl Kernel for Tremolo {
    const INPUTS: usize = 5;
    const OUTPUTS: usize = 1;

    fn new(cfg: &Cfg) -> Self {
        let sr = cfg.sample_rate.max(1.0);
        Tremolo {
            sr,
            phase: 0.0,
            depth: f32::NAN,
            stereo: 1.0,
            glide: (-(TICK as f32) / (GLIDE * sr)).exp(),
            rate: 4.5,
            sub: 0,
            quiet: (0.05 * sr) as u32,
            hold: (0.05 * sr) as u32,
        }
    }

    fn process(&mut self, io: &mut Io) {
        let (ins, [l, r]) = io.ports([(0, 0), (0, 1), (RATE, 0), (DEPTH, 0), (STEREO, 0), (PLAYING, 0)], [(0, 0), (0, 1)]);
        for i in 0..l.len() {
            let (a, b) = (ins[0][i], ins[1][i]);
            self.quiet = if a != 0.0 || b != 0.0 { 0 } else { (self.quiet + 1).min(self.hold) };
            if !(ins[5][i] > 0.5 || self.quiet < self.hold) {
                l[i] = sane(a);
                r[i] = sane(b);
                continue;
            }
            if self.sub == 0 {
                let at = |p: usize| ins[p + 1][i];
                self.tick(&at);
            }
            self.sub = (self.sub + 1) % TICK;
            let s = sin2pi(self.phase);
            self.phase += self.rate / self.sr;
            if self.phase >= 1.0 {
                self.phase -= 1.0;
            }
            if self.depth == 0.0 {
                l[i] = sane(a);
                r[i] = sane(b);
                continue;
            }
            // Panned, or turned down by depth at the sine's foot; the stereo switch glides between.
            let [pl, pr] = pan(self.depth * s);
            let level = 1.0 - self.depth * 0.5 * (1.0 - s);
            let st = self.stereo;
            l[i] = sane(a) * (st * pl + (1.0 - st) * level);
            r[i] = sane(b) * (st * pr + (1.0 - st) * level);
        }
    }
}

export!(tremolo, Tremolo);
