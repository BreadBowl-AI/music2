//! `clav`, one voice of the clavinet (PACK-37). A key presses a hammer pad (its tangent) up against
//! the string, which strikes it and holds it on an anvil; the string rings between the anvil and the
//! bridge; let go, the pad drops and a yarn winding damps it. Port order must match the pack's
//! `m2pkg.toml`.
//!
//! - **The string** is a waveguide: a delay line one period long, a loss filter (a one-pole lowpass,
//!   so the highs die first) and a first-order allpass for the period's fraction, its coefficient
//!   solved exactly for the note's frequency with the lowpass's own delay taken off, so a note is in
//!   tune within a cent at any rate.
//! - **The strike**: a short bump of force into the string, shorter and brighter the harder the key
//!   (`brightness` opens it too), and louder.
//! - **The pickups**: two magnetic pickups under the string, each hearing it where it sits: a comb, the
//!   wave now less the wave from as far back as the pickup is along the string (a sixth of the way
//!   for the neck, a fourteenth for the bridge, which is brighter). Both is their sum; out of phase
//!   their difference, the bridge's matched to the neck's at the fundamental, so the lows cancel:
//!   thin and funky.
//! - **The mute**: felt on the strings, shorter and duller.
//! - **The key-off**: the tangent leaves the string, which drops three semitones as the yarn damps it
//!   (about 19 dB in its first 40 ms), with a short thunk of the pad dropping.
//! - **The amp**: the D6's, 3 dB down under 130 Hz and 3 dB up over 4 kHz.
//!
//! Its numbers are measured from a D6: a recording of one by Markus Ruffing (Wikimedia Commons, free
//! to use), where an open string rings 20 to 30 s, and Gabrielli et al.'s measurements (EURASIP J. Adv.
//! Signal Process. 2013:103): the drop at release, the amp.

use m2_dsp::voice::{DcBlock, END, Memo, Noise, Ramp, T60, TICK, clampf, hz, one_pole, pitch_of};
use m2_kernel::{Cfg, Io, Kernel, db_to_gain, export};

// Inputs, in manifest order.
const PITCH: usize = 0;
const GATE: usize = 1;
const VELOCITY: usize = 2;
const PICKUP: usize = 3;
const MUTE: usize = 4;
const BRIGHTNESS: usize = 5;
const DECAY: usize = 6;
const THUNK: usize = 7;
const VEL_AMOUNT: usize = 8;
const LEVEL: usize = 9;
const INPUTS: usize = 10;

/// The lowest note its line holds a period of.
const LOWEST_HZ: f32 = 20.0;
/// Where each pickup sits along the string, from the bridge.
const NECK: f32 = 0.17;
const BRIDGE: f32 = 0.07;
/// Each pickup choice's gain, so each is about as loud: neck, bridge, both, out of phase.
const PICKUP_GAIN: [f32; 4] = [0.85, 0.95, 1.0, 0.5];
/// A decay at middle C is this much longer an octave down.
const LONGER: f32 = 1.4;
/// The mute at 1 shortens the decay by this many octaves (about 25 s to a third of one).
const MUTE_OCTAVES: f32 = 6.4;
/// The loss filter: how much the highs die first, open and fully muted; how much shorter the mute
/// makes it; and how dull, a lowpass after the pickups from 18 kHz open to this fully muted. (The
/// felt dulls the string itself too, but a loss filter that strong in the string would pull its
/// note flat as it dies.)
const LOSS: [f32; 2] = [0.08, 0.2];
const MUTE_DULL: [f32; 2] = [18000.0, 1500.0];
/// The yarn's time to −60 dB, and how dull it is: the recording's released notes fall 18 to 20 dB in
/// 40 ms.
const YARN: f32 = 0.2;
const YARN_LOSS: f32 = 0.5;
/// Let go, the string drops this many semitones (Gabrielli et al. §2.3.1), over this long.
const RELEASE_DROP: f32 = 3.0;
const RELEASE_GLIDE: f32 = 0.004;
/// The D6's amp: a first-order low shelf at 130 Hz and high shelf at 4 kHz, 3 dB each.
const AMP_LOW: (f32, f32) = (130.0, -3.0);
const AMP_HIGH: (f32, f32) = (4000.0, 3.0);
/// The strike: its length at the softest and the hardest, and its brightness's range.
const STRIKE: [f32; 2] = [0.0008, 0.00015];
const STRIKE_CUT: [f32; 2] = [300.0, 5000.0];
/// The strike's dispersion: first-order allpasses, each delaying the lows 9 samples and the highs a
/// tenth of one on the lowest strings, less up the keyboard (thinner strings are less stiff for
/// their length), so a chord's strikes don't all peak together.
const SPREAD: usize = 6;
const SPREAD_C: [f32; 2] = [-0.8, -0.5];
/// The thunk: its level at `thunk` 1, its time to −60 dB, its lowpass.
const THUNK_LEVEL: f32 = 0.1;
const THUNK_TIME: f32 = 0.08;
const THUNK_CUT: f32 = 120.0;
/// Output gain: one note at velocity 0.8 peaks near −10 dBFS.
const OUT: f32 = 4.2;
/// Above E4 a thinner string's strike is quieter: this many dB a key up, to the D6's top E6, make it
/// up, so the keyboard plays evenly.
const TREBLE_DB: f32 = 0.35;

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Idle,
    Held,
    Released,
}

pub struct Clav {
    sr: f32,
    stage: Stage,
    gate: bool,
    clock: u32,
    line: Vec<f32>,
    at: usize,
    /// The period: its whole samples, the allpass's coefficient and state, and the loss filter's
    /// gain, its share of the last output and its state.
    n: usize,
    eta: f32,
    ap: (f32, f32),
    g: f32,
    a: f32,
    lp: f32,
    period: f32,
    /// The strike: samples into it, its length, its level and its lowpass.
    strike: u32,
    strike_len: u32,
    strike_amp: f32,
    strike_lp: f32,
    strike_g: f32,
    thunk: f32,
    thunk_fall: f32,
    thunk_lp: f32,
    thunk_g: f32,
    noise: Noise,
    dc: DcBlock,
    dc_pole: f32,
    /// The strike's dispersion: each allpass's last input and output.
    spread: [(f32, f32); SPREAD],
    spread_c: f32,
    /// The mute's dulling: its lowpass's state and coefficient.
    dull: f32,
    dull_g: f32,
    dull_at: Memo,
    /// The bridge pickup's gain out of phase, matching the neck's at the fundamental.
    match_k: f32,
    /// How loud it still is, to know when it has ended.
    env: f32,
    env_fall: f32,
    /// Samples since the key was let go.
    since: u32,
    /// The amp's shelves: each first-order section's coefficients (b0, b1, a1) and last in and out.
    amp: [[f32; 3]; 2],
    amp_s: [[f32; 2]; 2],
    out: Ramp,
    level: Memo,
    jump: bool,
}

/// A first-order shelf, `db` above `f` (high) or below it (low), flat elsewhere (bilinear,
/// prewarped): its (b0, b1, a1).
fn shelf(sr: f32, f: f32, db: f32, high: bool) -> [f32; 3] {
    let g = db_to_gain(db);
    let w = (std::f32::consts::PI * f.min(0.45 * sr) / sr).tan();
    let (b0, b1) = if high { (g + w, w - g) } else { (1.0 + g * w, g * w - 1.0) };
    [b0 / (1.0 + w), b1 / (1.0 + w), (w - 1.0) / (1.0 + w)]
}

impl Clav {
    fn with(sr: f32, mut line: Vec<f32>) -> Self {
        line.fill(0.0);
        Clav {
            sr,
            stage: Stage::Idle,
            gate: false,
            clock: 0,
            line,
            at: 0,
            n: 2,
            eta: 0.0,
            ap: (0.0, 0.0),
            g: 0.0,
            a: 0.0,
            lp: 0.0,
            period: 2.0,
            strike: 0,
            strike_len: 1,
            strike_amp: 0.0,
            strike_lp: 0.0,
            strike_g: 0.0,
            thunk: 0.0,
            thunk_fall: (-T60 / (THUNK_TIME * sr)).exp(),
            thunk_lp: 0.0,
            thunk_g: one_pole(THUNK_CUT, sr),
            noise: Noise::new(0xC1A7),
            dc: DcBlock::default(),
            dc_pole: DcBlock::pole(sr),
            spread: [(0.0, 0.0); SPREAD],
            spread_c: SPREAD_C[0],
            dull: 0.0,
            dull_g: 1.0,
            dull_at: Memo::new(),
            match_k: (std::f32::consts::PI * NECK).sin() / (std::f32::consts::PI * BRIDGE).sin(),
            env: 0.0,
            env_fall: (-T60 / (0.01 * sr)).exp(),
            since: 0,
            amp: [shelf(sr, AMP_LOW.0, AMP_LOW.1, false), shelf(sr, AMP_HIGH.0, AMP_HIGH.1, true)],
            amp_s: [[0.0; 2]; 2],
            out: Ramp::default(),
            level: Memo::new(),
            jump: true,
        }
    }

    /// The string tuned to `pitch`, its loss for a decay of `t60` seconds and a share `a` of highs
    /// lost first.
    fn tune(&mut self, pitch: f32, t60: f32, a: f32) {
        let sr = self.sr;
        let f = hz(pitch).min(0.25 * sr);
        let p = (sr / f).min((self.line.len() - 4) as f32);
        let w = std::f32::consts::TAU / p;
        // The lowpass's own delay at the note, taken off what the line and the allpass make.
        let lp_delay = (a * w.sin()).atan2(1.0 - a * w.cos()) / w;
        let rest = p - lp_delay;
        let n = (rest - 0.5).floor().max(1.0);
        let frac = rest - n;
        // The allpass whose delay at the note is exactly `frac`.
        let theta = 0.5 * w * (1.0 - frac);
        self.eta = theta.sin() / (w - theta).sin();
        self.n = n as usize;
        self.a = a;
        self.period = p;
        // Its loss each time round: −60 dB in t60 seconds, and the lowpass's own loss at the note
        // made up, so the note's own decay is t60; never past 1 at any frequency (the lowpass passes
        // its lows whole), or the string would grow.
        let lp_gain = (1.0 - a) / (1.0 + a * a - 2.0 * a * w.cos()).sqrt();
        self.g = ((-T60 / (t60 * f)).exp() / lp_gain).min(0.99995);
    }

    fn strike_it(&mut self, at: &dyn Fn(usize) -> f32) {
        let fresh = self.stage == Stage::Idle;
        if fresh {
            self.line.fill(0.0);
            self.ap = (0.0, 0.0);
            self.lp = 0.0;
            self.dc = DcBlock::default();
            self.dull = 0.0;
            self.spread = [(0.0, 0.0); SPREAD];
            self.env = 0.0;
            self.amp_s = [[0.0; 2]; 2];
        }
        let vel = clampf(at(VEL_AMOUNT), 0.0, 1.0);
        let v = 1.0 - vel * (1.0 - clampf(at(VELOCITY), 0.0, 1.0));
        let bright = clampf(at(BRIGHTNESS), 0.0, 1.0);
        let up = clampf((pitch_of(at(PITCH)) - 29.0) / 60.0, 0.0, 1.0);
        self.spread_c = SPREAD_C[0] + (SPREAD_C[1] - SPREAD_C[0]) * up;
        let len = STRIKE[0] + (STRIKE[1] - STRIKE[0]) * v;
        self.strike_len = (len * self.sr).max(2.0) as u32;
        self.strike = 0;
        // A bump of force: its area, not its height, the same whatever its length.
        self.strike_amp = v * v.sqrt() * 2.0 / self.strike_len as f32 * (self.period / 100.0).sqrt().clamp(0.3, 2.0);
        let cut = STRIKE_CUT[0] * (STRIKE_CUT[1] / STRIKE_CUT[0]).powf(bright * (0.4 + 0.6 * v));
        self.strike_g = one_pole(cut, self.sr);
        self.strike_lp = 0.0;
        self.stage = Stage::Held;
        self.clock = 0;
    }

    fn tick(&mut self, at: &dyn Fn(usize) -> f32) {
        let jump = std::mem::take(&mut self.jump);
        let pitch = pitch_of(at(PITCH));
        let mute = clampf(at(MUTE), 0.0, 1.0);
        let (t60, a, played) = if self.stage == Stage::Released {
            // The tangent has left the string: it drops as the yarn damps it.
            let glide = clampf(self.since as f32 / (RELEASE_GLIDE * self.sr), 0.0, 1.0);
            (YARN, YARN_LOSS, pitch - RELEASE_DROP * glide)
        } else {
            let t = clampf(at(DECAY), 0.3, 40.0) * LONGER.powf((60.0 - pitch) / 12.0) * (-MUTE_OCTAVES * mute).exp2();
            (t, LOSS[0] + (LOSS[1] - LOSS[0]) * mute, pitch)
        };
        let sr = self.sr;
        self.dull_g = self.dull_at.get(mute, |m| one_pole((MUTE_DULL[0] * (MUTE_DULL[1] / MUTE_DULL[0]).powf(m)).min(0.45 * sr), sr));
        self.dull = m2_dsp::voice::flush(self.dull);
        self.tune(played, t60, a);
        let pickup = clampf(at(PICKUP) + 0.5, 0.0, 3.5) as usize;
        let even = db_to_gain(TREBLE_DB * clampf(pitch - 64.0, 0.0, 24.0));
        self.out.to(OUT * PICKUP_GAIN[pickup] * even * self.level.get(clampf(at(LEVEL), -60.0, 12.0), db_to_gain), jump);
        self.lp = m2_dsp::voice::flush(self.lp);
        self.amp_s = self.amp_s.map(|s| s.map(m2_dsp::voice::flush));
    }

    /// The wave `d` samples back (between samples, in a straight line).
    fn back(&self, d: f32) -> f32 {
        let len = self.line.len();
        let i = d as usize;
        let t = d - i as f32;
        let a = self.line[(self.at + len - i % len) % len];
        let b = self.line[(self.at + len - (i + 1) % len) % len];
        a + (b - a) * t
    }
}

impl Kernel for Clav {
    const INPUTS: usize = INPUTS;
    const OUTPUTS: usize = 1;

    fn new(cfg: &Cfg) -> Self {
        let sr = cfg.sample_rate.max(1.0);
        Clav::with(sr, vec![0.0; (sr / LOWEST_HZ) as usize + 8])
    }

    fn reset(&mut self, cfg: &Cfg) {
        let line = std::mem::take(&mut self.line);
        *self = Clav::with(cfg.sample_rate.max(1.0), line);
    }

    fn process(&mut self, io: &mut Io) {
        let (ins, [out]) = io.ports(std::array::from_fn::<_, INPUTS, _>(|p| (p, 0)), [(0, 0)]);
        for i in 0..out.len() {
            let at = |p: usize| ins[p][i];
            let gate = at(GATE) > 0.5;
            if gate != self.gate {
                self.gate = gate;
                if gate {
                    self.jump = self.stage == Stage::Idle;
                    // Tuned before it is struck, so the strike's loudness knows its period.
                    self.tune(pitch_of(at(PITCH)), 1.0, LOSS[0]);
                    self.strike_it(&at);
                } else if self.stage == Stage::Held {
                    self.stage = Stage::Released;
                    self.thunk = THUNK_LEVEL * clampf(at(THUNK), 0.0, 1.0);
                    self.clock = 0;
                    self.since = 0;
                }
            }
            if self.stage == Stage::Idle {
                out[i] = 0.0;
                continue;
            }
            if self.clock == 0 {
                self.tick(&at);
            }
            self.clock = (self.clock + 1) % TICK;
            self.since = self.since.saturating_add(1);
            // Round the string: the line, the allpass, the loss.
            let len = self.line.len();
            let v = self.line[(self.at + len - (self.n - 1) % len) % len];
            let (x1, y1) = self.ap;
            let y = self.eta * v + x1 - self.eta * y1;
            self.ap = (v, y);
            self.lp = self.g * ((1.0 - self.a) * y + self.a * self.lp);
            // The strike: a raised-cosine bump of force, dulled.
            let mut force = 0.0;
            if self.strike < self.strike_len {
                let u = self.strike as f32 / self.strike_len as f32;
                force = self.strike_amp * 0.5 * (1.0 - m2_dsp::voice::sin2pi(u + 0.25));
                self.strike += 1;
            }
            self.strike_lp += self.strike_g * (force - self.strike_lp);
            // Spread through a stiff string's dispersion: the same spectrum, its highs a little ahead
            // of its lows, so its first bump is no needle.
            let mut f = self.strike_lp;
            for st in &mut self.spread {
                let y = self.spread_c * f + st.0 - self.spread_c * st.1;
                *st = (f, m2_dsp::voice::flush(y));
                f = y;
            }
            self.at = (self.at + 1) % len;
            self.line[self.at] = self.lp + f;
            // The pickups.
            let now = self.line[self.at];
            let (neck, bridge) = (now - self.back(NECK * self.period), now - self.back(BRIDGE * self.period));
            let pick = match clampf(at(PICKUP) + 0.5, 0.0, 3.5) as usize {
                0 => neck,
                1 => bridge,
                2 => 0.5 * (neck + bridge),
                // Out of phase, the bridge's turned up to match the neck's at the fundamental, so
                // their lows cancel and their highs add: thin.
                _ => neck - self.match_k * bridge,
            };
            self.dull += self.dull_g * (pick - self.dull);
            let mut y = self.dc.tick(self.dull, self.dc_pole);
            if self.thunk != 0.0 {
                self.thunk_lp += self.thunk_g * (self.noise.next() - self.thunk_lp);
                y += self.thunk * self.thunk_lp * 6.0;
                self.thunk = if self.thunk * self.thunk_fall < END * THUNK_LEVEL { 0.0 } else { self.thunk * self.thunk_fall };
            }
            // The amp's shelves.
            for (c, st) in self.amp.iter().zip(&mut self.amp_s) {
                let z = c[0] * y + c[1] * st[0] - c[2] * st[1];
                *st = [y, z];
                y = z;
            }
            let x = y * self.out.next();
            self.env = (self.env * self.env_fall).max(x.abs());
            out[i] = x;
            if self.stage == Stage::Released && self.env < END * 0.3 && self.thunk == 0.0 {
                self.stage = Stage::Idle;
            }
        }
    }

    fn active(&self) -> bool {
        self.stage != Stage::Idle
    }
}

export!(clav, Clav);
