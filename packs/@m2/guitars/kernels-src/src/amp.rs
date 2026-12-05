//! `amp`, the electric guitars' amp, run once on a sound's voices together (so a chord's notes
//! drive each other, as through a real amp): a highpass that tightens the lows, drive into an
//! asymmetric soft clip at four times the rate (odd and even harmonics, as a valve's), and a speaker
//! cabinet's lowpass. Port order must match the pack's `m2pkg.toml`.

use m2_dsp::fx::{Glide, clampf, flush, prewarp, sane};
use m2_dsp::voice::{DcBlock, Halfband};
use m2_kernel::{Cfg, Io, Kernel, db_to_gain, export};

/// The halfband's coefficients (m2-dsp's decimator's, Laurent de Soras' design), run the other way
/// round to double the rate: the even ones make one sample of each pair, the odd ones the other.
const HALFBAND: [f32; 7] = [0.051_802_01, 0.187_978_45, 0.365_053_7, 0.542_327_4, 0.697_778_1, 0.828_226_6, 0.943_126_7];
/// The clip's lean: an asymmetric curve gives even harmonics too.
const BIAS: f32 = 0.3;
/// Where the drive's highpass and the cabinet's lowpass sit.
const TIGHT_HZ: f32 = 110.0;
const CAB_LO_HZ: f32 = 80.0;

/// A smooth clip: about `x` for small `x`, ±1 far out, with no corner to fold back.
fn clip(x: f32) -> f32 {
    x / (1.0 + x * x).sqrt()
}

/// Two samples from one, at twice the rate (twice over: four).
#[derive(Clone, Copy, Default)]
struct Upsample {
    x: [f32; 7],
    y: [f32; 7],
}

impl Upsample {
    fn tick(&mut self, v: f32) -> [f32; 2] {
        let mut p = [v, v];
        for (i, &c) in HALFBAND.iter().enumerate() {
            let s = &mut p[i & 1];
            let y = (*s - self.y[i]) * c + self.x[i];
            self.x[i] = *s;
            self.y[i] = y;
            *s = y;
        }
        [p[0], p[1]]
    }

    fn flush(&mut self) {
        self.x = self.x.map(flush);
        self.y = self.y.map(flush);
    }
}

/// A TPT one-pole's state and its coefficient's use: lowpass out (highpass = in − lowpass).
fn one_pole(s: &mut f32, g: f32, x: f32) -> f32 {
    let v = (x - *s) * g;
    let lp = v + *s;
    *s = lp + v;
    lp
}

/// One channel's state.
#[derive(Clone, Copy, Default)]
struct Channel {
    tight: f32,
    up: [Upsample; 2],
    down: [Halfband; 2],
    cab: [f32; 2],
    low: f32,
    dc: DcBlock,
}

/// Inputs: in, drive (dB), tone (0 to 1), level (dB). Output: as many channels as in.
pub struct Amp {
    sr: f32,
    channels: [Channel; 2],
    drive: Glide,
    tone: Glide,
    level: Glide,
    /// The cabinet's coefficient, worked out again only when the tone moves, and the fixed filters'.
    tone_at: f32,
    cab_g: f32,
    tight_g: f32,
    low_g: f32,
    dc_pole: f32,
    /// Samples since it was born, for its flushes.
    count: u32,
}

impl Kernel for Amp {
    const INPUTS: usize = 4;
    const OUTPUTS: usize = 1;

    fn new(cfg: &Cfg) -> Self {
        let sr = cfg.sample_rate.max(1.0);
        let g = |f: f32| {
            let g = prewarp(f, sr);
            g / (1.0 + g)
        };
        Amp {
            sr,
            channels: [Channel::default(); 2],
            drive: Glide::new(0.01, sr),
            tone: Glide::new(0.02, sr),
            level: Glide::new(0.01, sr),
            tone_at: f32::NAN,
            cab_g: 0.0,
            tight_g: g(TIGHT_HZ),
            low_g: g(CAB_LO_HZ),
            dc_pole: DcBlock::pole(sr),
            count: 0,
        }
    }

    fn process(&mut self, io: &mut Io) {
        let channels = io.channels.min(2);
        let ([x0, x1, drive, tone, level], [o0, o1]) = io.ports([(0, 0), (0, 1), (1, 0), (2, 0), (3, 0)], [(0, 0), (0, 1)]);
        let (ins, outs) = ([x0, x1], [o0, o1]);
        for i in 0..outs[0].len() {
            let d = self.drive.next(clampf(drive[i], 0.0, 48.0));
            let t = self.tone.next(clampf(tone[i], 0.0, 1.0));
            let l = self.level.next(clampf(level[i], -60.0, 12.0));
            // How much of the amp is heard: none at drive 0 (its input, bit for bit), all from 3 dB.
            let wet = clampf(d / 3.0, 0.0, 1.0);
            if wet == 0.0 {
                for ch in 0..channels {
                    outs[ch][i] = sane(ins[ch][i]);
                }
                continue;
            }
            if t != self.tone_at {
                self.tone_at = t;
                // The cabinet: 2.5 to 7.6 kHz, at four times the rate.
                let g = prewarp(2_500.0 * (1.6 * t).exp2(), 4.0 * self.sr);
                self.cab_g = g / (1.0 + g);
            }
            let gain = db_to_gain(d);
            let make_up = db_to_gain(l) / gain.sqrt();
            for ch in 0..channels {
                let x = sane(ins[ch][i]);
                let c = &mut self.channels[ch];
                let tight = x - one_pole(&mut c.tight, self.tight_g, x);
                // Up to four times the rate, clipped, the cabinet, and down again.
                let [a, b] = c.up[0].tick(tight * gain);
                let mut four = [c.up[1].tick(a), c.up[1].tick(b)];
                for pair in &mut four {
                    for v in pair.iter_mut() {
                        let mut y = clip(*v + BIAS) - clip(BIAS);
                        for s in &mut c.cab {
                            y = one_pole(s, self.cab_g, y);
                        }
                        *v = y;
                    }
                }
                let [[a0, a1], [b0, b1]] = four;
                let (a, b) = (c.down[1].tick(a0, a1), c.down[1].tick(b0, b1));
                let y = c.down[0].tick(a, b);
                let y = y - one_pole(&mut c.low, self.low_g, y);
                let y = c.dc.tick(y, self.dc_pole) * make_up;
                outs[ch][i] = x + wet * (y - x);
            }
            self.count = self.count.wrapping_add(1);
            if self.count.is_multiple_of(16) {
                for c in &mut self.channels[..channels] {
                    c.tight = flush(c.tight);
                    c.low = flush(c.low);
                    c.cab = c.cab.map(flush);
                    c.up.iter_mut().for_each(Upsample::flush);
                    c.down.iter_mut().for_each(Halfband::flush);
                    c.dc.flush();
                }
            }
        }
    }
}

export!(amp, Amp);
