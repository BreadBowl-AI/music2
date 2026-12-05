//! The kernel of the pack `@m2/mallets`, its own sound code (PACK-21, PACK-38): `modal`, one voice of a
//! struck bar, tube or tine, called by the pack's id, `kernel("@m2/mallets:modal", …)`. Port order
//! must match the pack's `m2pkg.toml`. Built with std's kernels by `std/build.sh` into
//! `packs/@m2/mallets/kernels/mallets.wasm` (ABI-10). This folder is no part of the pack (PACK-20).
//!
//! Modal synthesis: a struck object rings at a few frequencies, its modes, each a sine that fades at
//! its own rate. Each mode here is a rotation, every sample, of a point in the plane by the mode's
//! frequency and its decay (in f64, so a mode stays at its ratio within far less than a cent and
//! decays as declared over a minute). The mallet touches the bar for its contact time, and its blow
//! reaches a mode as its spectrum does at the mode's frequency: flat below the inverse of its
//! contact time, falling 15 dB an octave above it (a pulse of force shaped by Hertz's law of
//! contact, `sin^1.5`, without the nulls of its exact shape, which would silence a mode at one
//! velocity and not the next). So a soft mallet (a long contact) leaves the high modes still. Each
//! mode starts from rest, so a note starts from silence; once every mode has fallen below −100 dBFS
//! together the voice is exactly silent.

use m2_dsp::voice::{Memo, Noise, Ramp, T60, TICK, clampf, hash, hz, pitch_of, sin2pi};
use m2_kernel::{Cfg, Io, Kernel, abi, db_to_gain, export};

use materials::{F0, MODES, Material, material, note_mode, shape};

abi!();

pub mod materials;

// Inputs, in manifest order.
pub const PITCH: usize = 0;
pub const GATE: usize = 1;
pub const VELOCITY: usize = 2;
pub const MATERIAL: usize = 3;
pub const HARDNESS: usize = 4;
pub const POSITION: usize = 5;
pub const DECAY: usize = 6;
pub const RESONATOR: usize = 7;
pub const TREMOLO: usize = 8;
pub const RATE: usize = 9;
pub const DAMPER: usize = 10;
pub const BRIGHTNESS: usize = 11;
pub const BUZZ: usize = 12;
pub const VARIATION: usize = 13;
pub const VEL_AMOUNT: usize = 14;
pub const LEVEL: usize = 15;
pub const CLOCK: usize = 16;
pub const INPUTS: usize = 17;

/// The softest mallet's contact time (`hardness` 0) and the hardest's (1), in seconds: a soft yarn
/// mallet on a low marimba bar, and a brass one on a glockenspiel.
pub const SOFTEST: f32 = 0.004;
pub const HARDEST: f32 = 0.000_06;
/// The shortest and longest a contact may be, once velocity has changed it.
pub const SHORTEST: f32 = 0.000_04;
pub const LONGEST: f32 = 0.012;
/// How much shorter a contact is when played harder: `(velocity / 0.8)^-0.5` (Hertz's law alone
/// gives −0.2; a mallet's yarn or felt stiffens as it is pressed, so more).
pub const CONTACT_VELOCITY: f32 = -0.5;
/// A resonator at 1 adds this many times a mode's level at its tube's peak (4 times as loud: +12
/// dB), and takes this share off its decay (it gives up its energy faster, Rossing).
pub const TUBE: f32 = 3.0;
pub const TUBE_SHORTER: f32 = 0.2;
/// How sharp the tube's resonances are, and how loud its second (at 3 times its first, as a tube
/// closed at its foot has) against its first.
pub const TUBE_Q: f32 = 25.0;
pub const TUBE_THIRD: f32 = 0.5;
/// A new note fades in over its mallet's contact, or this long when that is shorter (seconds).
const FADE: f32 = 0.000_5;
/// Brightness lifts a mode at most this much (12 dB), however high it is.
pub const TILT: f32 = 4.0;
/// A damper at 1 stops a mode in this long (−60 dB), at 0.5 in twice it.
pub const DAMP: f32 = 0.08;
/// The highest a mode may be: a mode above 0.45 of the rate, or 20 kHz, is left out, faded over the
/// tenth below.
pub const NYQUIST: f32 = 0.45;
pub const TOP: f32 = 20_000.0;
/// A click's fall (−60 dB in this long) and the highpass it goes through, in Hz.
const CLICK_T60: f32 = 0.002;
const CLICK_CUT: f32 = 1_500.0;
/// A buzz sounds where the note's mode is above this share of its peak.
const BUZZ_FROM: f32 = 0.85;
const BUZZ_GAIN: f32 = 0.6;
/// The voice is silent once its modes' power is below this (−100 dBFS).
const SILENT: f64 = 1e-10;
/// A mode quieter than this (its power) is set to 0, so it never runs as a denormal.
const FLUSH: f64 = 1e-30;

/// How far the variation moves each part of a hit at `variation` 1: the contact time (in octaves),
/// the level and an upper mode's level (in dB), the place struck and the click (as a share).
const VARY_CONTACT: f32 = 0.25;
const VARY_LEVEL: f32 = 1.5;
const VARY_MODE: f32 = 2.0;
const VARY_PLACE: f32 = 0.06;
const VARY_CLICK: f32 = 0.6;

/// A mallet's contact time for `hardness` and `velocity`, before any variation.
pub fn contact(hardness: f32, velocity: f32) -> f32 {
    let h = clampf(hardness, 0.0, 1.0);
    let t = SOFTEST * (HARDEST / SOFTEST).powf(h);
    clampf(t * (velocity.max(1e-3) / 0.8).powf(CONTACT_VELOCITY), SHORTEST, LONGEST)
}

/// How hard a mallet whose contact lasts `tau` seconds strikes a mode at `f` Hz: 1 well below
/// `1 / tau`, 3.8 dB down at it, falling 15 dB an octave above: `(1 + (f tau)^4)^-0.625`.
pub fn mallet(f: f32, tau: f32) -> f32 {
    let x = f * tau;
    let x2 = x * x;
    (1.0 + x2 * x2).powf(-0.625)
}

/// How much a resonator tuned to the note's mode adds to a mode at `ratio` times it, at 1: its
/// first resonance and its second, at 3.
pub fn tube(ratio: f32) -> f32 {
    let peak = |x: f32| 1.0 / (1.0 + (TUBE_Q * (x - 1.0)) * (TUBE_Q * (x - 1.0)));
    peak(ratio) + TUBE_THIRD * peak(ratio / 3.0)
}

/// Mode `k`'s fall to −60 dB, in seconds, at `f` Hz: `decay × T × (f0 / f)^α × its share`, held to
/// 5 ms to 60 s, then shortened by the resonator.
pub fn t60(m: &Material, k: usize, f: f32, decay: f32, resonator: f32, note_ratio: f32) -> f32 {
    let t = clampf(decay * m.t60 * (F0 / f.max(1.0)).powf(m.alpha) * m.modes[k].share, 0.005, 60.0);
    t * (1.0 - TUBE_SHORTER * resonator * tube(m.modes[k].ratio / note_ratio))
}

/// A mode's gain for its frequency: 1, falling to 0 over the tenth below the highest a mode may be.
fn below_nyquist(f: f32, sr: f32) -> f32 {
    let top = (NYQUIST * sr).min(TOP);
    clampf((top - f) / (0.1 * top), 0.0, 1.0)
}

/// One voice.
pub struct Modal {
    sr: f32,
    gate: bool,
    /// Whether any mode or the click still sounds.
    sounding: bool,
    /// Samples since the last tick.
    clock: u32,
    /// The modes in play, and their state: each a point (re, im) turned every sample by (cr, ci),
    /// its frequency and its decay; `im` is what it sounds.
    n: usize,
    re: [f64; MODES],
    im: [f64; MODES],
    cr: [f64; MODES],
    ci: [f64; MODES],
    /// Each mode's decay a sample, its ratio to the note, and what it sounds: `a` from the bar, `b`
    /// from the tube (which the motor turns up and down).
    r: [f64; MODES],
    ratio: [f32; MODES],
    a0: [f32; MODES],
    b0: [f32; MODES],
    a: [f64; MODES],
    b: [f64; MODES],
    /// The pitch the modes are turned for.
    pitch: f32,
    /// The click: its level now, its fall a sample, its noise and its highpass (with the buzz).
    click: f32,
    click_fall: f32,
    noise: Noise,
    low: f32,
    cut: f32,
    /// The buzz: how much, the note's mode, and 1 / its amplitude (at the last tick).
    buzz: f32,
    note: usize,
    buzz_inv: f64,
    /// The motor: its phase (in cycles), its step a sample, and how deep it turns the tubes.
    phase: f32,
    step: f32,
    depth: Ramp,
    /// A new note's fade in: how far through it is (0 to 1), and its step a sample.
    fade: f32,
    fade_step: f32,
    /// The output gain: the material's, the level's and velocity's.
    out: Ramp,
    loud: f32,
    gain: f32,
    level: Memo,
}

impl Modal {
    /// A strike, at the sample whose inputs `at` reads.
    fn strike(&mut self, at: &dyn Fn(usize) -> f32) {
        let sr = self.sr;
        let m = material(at(MATERIAL));
        let pitch = pitch_of(at(PITCH));
        let velocity = clampf(at(VELOCITY), 0.0, 1.0);
        let clock = at(CLOCK);
        let clock = if clock.is_finite() { clock } else { 0.0 };
        // Every hit is new: a seed from its pitch, its velocity and the song's time, so the same
        // song plays the same bits.
        let seed = hash(hash(pitch.to_bits(), velocity.to_bits()), clock.to_bits());
        let variation = clampf(at(VARIATION), 0.0, 1.0);
        let dev = |i: u32| variation * ((hash(seed, i) >> 8) as f32 / (1u32 << 24) as f32 - 0.5);

        // The mallet: its contact time and its click.
        let tau = clampf(contact(at(HARDNESS), velocity) * (VARY_CONTACT * dev(0)).exp2(), SHORTEST, LONGEST);
        let hard = clampf((SOFTEST / tau).ln() / (SOFTEST / HARDEST).ln(), 0.0, 1.0);
        self.click = m.click * hard * hard * (1.0 + VARY_CLICK * dev(1));
        self.click_fall = (-T60 / (CLICK_T60 * sr)).exp();
        // With no variation every hit is the same: the click's noise too.
        self.noise = Noise::new(if variation > 0.0 { seed } else { pitch.to_bits() } | 1);

        // Each mode: how hard it is struck where it is struck, its brightness, the tube's share.
        let position = clampf(clampf(at(POSITION), 0.0, 1.0) + VARY_PLACE * dev(2), 0.0, 1.0);
        let brightness = clampf(at(BRIGHTNESS), -1.0, 1.0);
        let resonator = clampf(at(RESONATOR), 0.0, 1.0);
        let decay = clampf(at(DECAY), 0.1, 4.0);
        let f = hz(pitch);
        self.note = note_mode(m);
        let note_ratio = m.modes[self.note].ratio;
        // A voice struck again while it rings (a note again with no reset) rings on from where it
        // is: its modes are turned to the new note, and those the new material hasn't keep ringing
        // as they were, struck no more.
        let fresh = !self.sounding;
        let was = if fresh { 0 } else { self.n };
        let start = ((hash((pitch * 64.0) as i32 as u32, 7) >> 8) as f32 / (1u32 << 24) as f32) as f64;
        self.n = m.modes.len().min(MODES).max(was);
        for (k, mode) in m.modes.iter().enumerate().take(MODES) {
            let mut g = db_to_gain(mode.db)
                * shape(m.shape, k, mode.ratio, position)
                * (mode.ratio / note_ratio).powf(brightness).min(TILT)
                * mallet(f * mode.ratio, tau);
            if k != self.note {
                g *= db_to_gain(VARY_MODE * dev(3 + k as u32));
            }
            self.ratio[k] = mode.ratio;
            self.a0[k] = 1.0;
            self.b0[k] = resonator * TUBE * tube(mode.ratio / note_ratio);
            let t = t60(m, k, f * mode.ratio, decay, resonator, note_ratio);
            self.r[k] = (-(T60 as f64) / (t as f64 * sr as f64)).exp();
            if fresh {
                // A new note starts its modes as they would be a fraction of the note's period
                // after the blow, the fraction set by its pitch (as @m2/synths' FM voice does): the
                // same sound, a little later, the same every time; but a chord's notes, struck
                // together, don't start on one peak, so they add up as one hears them, not as one
                // wave. The fade in, as long as the mallet's contact, starts it from silence.
                let turn = 2.0 * std::f64::consts::PI * (mode.ratio as f64 * start).fract();
                self.re[k] = g as f64 * turn.cos();
                self.im[k] = g as f64 * turn.sin();
            } else {
                // Struck again while it rings: the blow adds to what it holds.
                self.re[k] += g as f64;
            }
        }
        if fresh {
            self.fade = 0.0;
            self.fade_step = 1.0 / (tau.max(FADE) * sr);
        }
        self.pitch = f32::NAN;
        self.turn(pitch);

        self.buzz = clampf(at(BUZZ), 0.0, 1.0) * BUZZ_GAIN;
        self.buzz_inv = 0.0;
        self.low = 0.0;
        // The motor's phase is the song's time: every note of a song pulses together.
        let turns = (clampf(at(RATE), 0.5, 12.0) as f64 * clock as f64).rem_euclid(1.0);
        self.phase = if turns.is_finite() { turns as f32 } else { 0.0 };

        let vel_amount = clampf(at(VEL_AMOUNT), 0.0, 1.0);
        self.loud = velocity.powf(2.0 * vel_amount) * db_to_gain(VARY_LEVEL * dev(2 + MODES as u32 + 1));
        self.gain = m.gain;
        self.sounding = true;
        self.clock = 0;
    }

    /// The modes turned for `pitch`, each with its decay: a note's start, a bend.
    fn turn(&mut self, pitch: f32) {
        if pitch == self.pitch {
            return;
        }
        self.pitch = pitch;
        let f = hz(pitch);
        for k in 0..self.n {
            let fk = f * self.ratio[k];
            let w = 2.0 * std::f64::consts::PI * (fk as f64 / self.sr as f64).min(0.5);
            self.cr[k] = self.r[k] * w.cos();
            self.ci[k] = self.r[k] * w.sin();
            let g = below_nyquist(fk, self.sr) as f64;
            self.a[k] = self.a0[k] as f64 * g;
            self.b[k] = self.b0[k] as f64 * g;
        }
    }

    /// Every mode stopped in `0.08 / damper` seconds, or its own time when that is shorter.
    fn damp(&mut self, damper: f32) {
        if damper <= 0.0 {
            return;
        }
        let r = (-(T60 as f64) / ((DAMP / damper) as f64 * self.sr as f64)).exp();
        for k in 0..self.n {
            if self.r[k] > r {
                let s = r / self.r[k];
                self.r[k] = r;
                self.cr[k] *= s;
                self.ci[k] *= s;
            }
        }
    }

    /// The control tick: the level, the motor, a bend, and whether the voice has gone silent.
    fn tick(&mut self, at: &dyn Fn(usize) -> f32, jump: bool) {
        let level = self.level.get(clampf(at(LEVEL), -60.0, 12.0), db_to_gain);
        self.out.to(self.gain * level * self.loud, jump);
        self.depth.to(clampf(at(TREMOLO), 0.0, 1.0), jump);
        self.step = clampf(at(RATE), 0.5, 12.0) / self.sr;
        self.turn(pitch_of(at(PITCH)));
        let mut power = 0.0;
        for k in 0..self.n {
            let p = self.re[k] * self.re[k] + self.im[k] * self.im[k];
            if p < FLUSH {
                self.re[k] = 0.0;
                self.im[k] = 0.0;
            }
            let g = self.a[k] + self.b[k];
            power += p * g * g;
        }
        let nm = self.note;
        let amp = (self.re[nm] * self.re[nm] + self.im[nm] * self.im[nm]).sqrt();
        self.buzz_inv = if amp > 1e-12 { 1.0 / amp } else { 0.0 };
        if self.click.abs() < 1e-7 {
            self.click = 0.0;
        }
        self.low = if self.low.abs() < 1e-20 { 0.0 } else { self.low };
        let gain = self.out.value.max(self.gain * level * self.loud) as f64;
        if self.click == 0.0 && power * gain * gain < SILENT {
            self.sounding = false;
            self.re = [0.0; MODES];
            self.im = [0.0; MODES];
            self.low = 0.0;
        }
    }
}

impl Kernel for Modal {
    const INPUTS: usize = INPUTS;
    const OUTPUTS: usize = 1;

    fn new(cfg: &Cfg) -> Self {
        let sr = cfg.sample_rate.max(1.0);
        Modal {
            sr,
            gate: false,
            sounding: false,
            clock: 0,
            n: 0,
            re: [0.0; MODES],
            im: [0.0; MODES],
            cr: [0.0; MODES],
            ci: [0.0; MODES],
            r: [0.0; MODES],
            ratio: [1.0; MODES],
            a0: [0.0; MODES],
            b0: [0.0; MODES],
            a: [0.0; MODES],
            b: [0.0; MODES],
            pitch: f32::NAN,
            click: 0.0,
            click_fall: 0.0,
            noise: Noise::new(1),
            low: 0.0,
            cut: 1.0 - (-2.0 * std::f32::consts::PI * CLICK_CUT / sr).exp(),
            buzz: 0.0,
            note: 0,
            buzz_inv: 0.0,
            phase: 0.0,
            step: 0.0,
            fade: 1.0,
            fade_step: 0.0,
            depth: Ramp::default(),
            out: Ramp::default(),
            loud: 0.0,
            gain: 0.0,
            level: Memo::new(),
        }
    }

    fn process(&mut self, io: &mut Io) {
        let (ins, [out]) = io.ports(std::array::from_fn::<_, INPUTS, _>(|p| (p, 0)), [(0, 0)]);
        for i in 0..out.len() {
            let at = |p: usize| ins[p][i];
            let gate = at(GATE) > 0.5;
            if gate != self.gate {
                self.gate = gate;
                if gate {
                    let fresh = !self.sounding;
                    self.strike(&at);
                    self.tick(&at, fresh);
                    self.clock = 1;
                } else if self.sounding {
                    self.damp(clampf(at(DAMPER), 0.0, 1.0));
                }
            }
            if !self.sounding {
                out[i] = 0.0;
                continue;
            }
            if self.clock == 0 {
                self.tick(&at, false);
                if !self.sounding {
                    out[i] = 0.0;
                    continue;
                }
            }
            self.clock = (self.clock + 1) % TICK;

            let (mut bar, mut pipe) = (0.0f64, 0.0f64);
            for k in 0..self.n {
                let (zr, zi) = (self.re[k], self.im[k]);
                self.re[k] = self.cr[k] * zr - self.ci[k] * zi;
                self.im[k] = self.ci[k] * zr + self.cr[k] * zi;
                bar += self.a[k] * self.im[k];
                pipe += self.b[k] * self.im[k];
            }
            // The motor turns the tubes' part up and down.
            let depth = self.depth.next();
            let motor = 1.0 - depth * (0.5 - 0.5 * sin2pi(self.phase + 0.25));
            self.phase = (self.phase + self.step).fract();
            let mut sound = (bar + motor as f64 * pipe) as f32;
            if self.fade < 1.0 {
                sound *= 0.5 - 0.5 * sin2pi(0.5 * self.fade + 0.25);
                self.fade += self.fade_step;
            }
            // The click and the buzz, highpassed together.
            let mut noise = 0.0;
            if self.click != 0.0 {
                noise += self.click * self.noise.next();
                self.click *= self.click_fall;
            }
            if self.buzz > 0.0 {
                let nm = self.note;
                let s = (self.im[nm] * self.buzz_inv) as f32;
                let rattle = (s - BUZZ_FROM).max(0.0) / (1.0 - BUZZ_FROM);
                if rattle > 0.0 {
                    noise += self.buzz * rattle * self.noise.next() / self.buzz_inv.max(1e-12) as f32;
                }
            }
            if noise != 0.0 || self.low != 0.0 {
                self.low += self.cut * (noise - self.low);
                sound += noise - self.low;
            }
            out[i] = sound * self.out.next();
        }
    }

    fn active(&self) -> bool {
        self.sounding && !self.gate
    }
}

export!(modal, Modal);

#[cfg(test)]
mod tests;
