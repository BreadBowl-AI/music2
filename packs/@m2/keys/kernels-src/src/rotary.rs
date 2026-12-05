//! `rotary`, the rotating speaker (PACK-37), as a Leslie 122 cabinet: its input summed to one, a
//! touch of its tube amp, split at 800 Hz, the highs into a horn and the lows into a drum, each
//! turning. Two mics, `spread` apart, hear each: the horn through a delay that swings with its turn
//! (the Doppler shift), louder and brighter as its mouth faces the mic, and a reflection of it off
//! the cabinet that swings the other way; the drum through a shorter swing, its level rising and
//! falling less. Port order must match the pack's `m2pkg.toml`.
//!
//! `speed` is a knob from slow (0, chorale) to fast (1, tremolo), so a preset can set it and a lane
//! can move it; a real cabinet's switch is its two ends. Each rotor heads for its new speed as a real one does: the light horn in a fraction of a second,
//! the heavy drum over seconds, each faster up than down or the other way about (time constants
//! measured on a 122 by setBfree's authors). Its rotors and its control clock (a tick every 16
//! samples) move only while the song plays or sound is in it (RENDER-33).

use m2_dsp::fx::{flush, sane};

use crate::ring::Ring;
use m2_dsp::voice::{Clip, Svf, TICK, clampf, one_pole, sin2pi};
use m2_kernel::{Cfg, Io, Kernel, export};

// Inputs, in manifest order.
const SPEED: usize = 1;
const WHEEL: usize = 2;
const BALANCE: usize = 3;
const RAMP: usize = 4;
const DRIVE: usize = 5;
const SPREAD: usize = 6;
const PLAYING: usize = 7;
const INPUTS: usize = 8;

/// Where the horn and the drum split.
const CROSSOVER: f32 = 800.0;
/// The mics' distance from the rotors, as a delay, and how far a turn swings it: the horn's and the
/// drum's. The horn's reflection comes this much later.
const DISTANCE: f32 = 0.0015;
const HORN_SWING: f32 = 0.00045;
const DRUM_SWING: f32 = 0.0002;
const REFLECTION: f32 = 0.0013;
const REFLECTION_LEVEL: f32 = 0.3;
/// How far each one's level falls as it turns away from a mic: the horn to 0.4 (−8 dB), the drum to
/// 0.63 (−4 dB).
const HORN_DEPTH: f32 = 0.6;
const DRUM_DEPTH: f32 = 0.37;
/// How dull the horn sounds turned away: a lowpass at this frequency.
const HORN_DULL: f32 = 2500.0;
/// Its tube amp: the gain into the clip at `drive` 0, and how many dB `drive` 1 adds.
const DRIVE_IN: f32 = 0.35;
const DRIVE_DB: f32 = 20.0;
/// What comes out against what goes in: the turning takes about a third of the level on average.
const OUT: f32 = 1.15;
/// How long a setting glides to a new value.
const GLIDE: f32 = 0.02;

/// A rotor: its speed now, in turns a second, its two speeds, and its time constants speeding up
/// and slowing down.
#[derive(Clone, Copy)]
pub(crate) struct Rotor {
    pub hz: f32,
    pub slow: f32,
    pub fast: f32,
    up: f32,
    down: f32,
}

impl Rotor {
    /// The treble horn: 0.80 turns a second slow (chorale), 6.75 fast (tremolo).
    pub(crate) fn horn() -> Self {
        Rotor { hz: 0.80, slow: 0.80, fast: 6.75, up: 0.161, down: 0.321 }
    }

    /// The bass drum: 0.67 slow, 5.83 fast, and heavy.
    pub(crate) fn drum() -> Self {
        Rotor { hz: 0.67, slow: 0.67, fast: 5.83, up: 4.127, down: 1.371 }
    }

    /// `seconds` on, heading for its speed at `speed` (0 slow, 1 fast, or between), its time
    /// constants times `ramp`.
    pub(crate) fn step(&mut self, speed: f32, ramp: f32, seconds: f32) {
        let to = self.slow + (self.fast - self.slow) * clampf(speed, 0.0, 1.0);
        let tau = if to > self.hz { self.up } else { self.down } * ramp;
        self.hz = to + (self.hz - to) * (-seconds / tau).exp();
    }
}

pub struct Rotary {
    sr: f32,
    horn: Rotor,
    drum: Rotor,
    /// Where each rotor is, in turns.
    horn_at: f32,
    drum_at: f32,
    low: Svf,
    high: Svf,
    horn_line: Ring,
    drum_line: Ring,
    /// Each mic's dulled horn.
    dull: [f32; 2],
    dull_g: f32,
    clip: Clip,
    /// Settings gliding to where they are set: the drive's gains in and out, the horn's and the
    /// drum's levels, and each mic's angle.
    set: [f32; 5],
    glide: f32,
    sub: u32,
    /// Samples since sound last came in, and how many more it runs after (its lines and filters
    /// emptying).
    quiet: u32,
    hold: u32,
}

impl Rotary {
    fn with(sr: f32, mut horn_line: Ring, mut drum_line: Ring) -> Self {
        horn_line.clear();
        drum_line.clear();
        let hold = (0.1 * sr) as u32;
        Rotary {
            sr,
            horn: Rotor::horn(),
            drum: Rotor::drum(),
            horn_at: 0.0,
            drum_at: 0.37,
            low: Svf::lowpass(sr, CROSSOVER, 0.5),
            high: Svf::highpass(sr, CROSSOVER, 0.5),
            horn_line,
            drum_line,
            dull: [0.0; 2],
            dull_g: one_pole(HORN_DULL, sr),
            clip: Clip::default(),
            set: [f32::NAN; 5],
            glide: (-(TICK as f32) / (GLIDE * sr)).exp(),
            sub: 0,
            quiet: hold,
            hold,
        }
    }

    fn tick(&mut self, at: &dyn Fn(usize) -> f32) {
        // The speed's knob, or fast while the mod wheel is half way up or more.
        let fast = if at(WHEEL) >= 0.5 { 1.0 } else { clampf(at(SPEED), 0.0, 1.0) };
        let ramp = clampf(at(RAMP), 0.25, 4.0);
        let dt = TICK as f32 / self.sr;
        self.horn.step(fast, ramp, dt);
        self.drum.step(fast, ramp, dt);
        let g = (clampf(at(DRIVE), 0.0, 1.0) * DRIVE_DB / 20.0 * std::f32::consts::LN_10).exp();
        let balance = clampf(at(BALANCE), -1.0, 1.0);
        let targets = [
            DRIVE_IN * g,
            1.0 / (1.5 * DRIVE_IN * g.powf(0.7)),
            (1.0 + balance).min(1.0),
            (1.0 - balance).min(1.0),
            clampf(at(SPREAD), 0.0, 1.0) * 0.25,
        ];
        let first = self.set[0].is_nan();
        for (x, to) in self.set.iter_mut().zip(targets) {
            *x = if first { to } else { to + (*x - to) * self.glide };
            if (*x - to).abs() <= 1e-6 {
                *x = to;
            }
        }
        self.dull = self.dull.map(flush);
    }
}

impl Kernel for Rotary {
    const INPUTS: usize = INPUTS;
    const OUTPUTS: usize = 1;

    fn new(cfg: &Cfg) -> Self {
        let sr = cfg.sample_rate.max(1.0);
        let len = (0.006 * sr) as usize + 8;
        Rotary::with(sr, Ring::new(len), Ring::new(len))
    }

    fn reset(&mut self, cfg: &Cfg) {
        let (h, d) = (std::mem::take(&mut self.horn_line), std::mem::take(&mut self.drum_line));
        *self = Rotary::with(cfg.sample_rate.max(1.0), h, d);
    }

    fn process(&mut self, io: &mut Io) {
        let (ins, [l, r]) = io.ports(
            [(0, 0), (0, 1), (SPEED, 0), (WHEEL, 0), (BALANCE, 0), (RAMP, 0), (DRIVE, 0), (SPREAD, 0), (PLAYING, 0)],
            [(0, 0), (0, 1)],
        );
        let sr = self.sr;
        for i in 0..l.len() {
            // Its input as one: a mono port's second channel is its first.
            let x = 0.5 * (sane(ins[0][i]) + sane(ins[1][i]));
            if x != 0.0 {
                self.quiet = 0;
            } else if self.quiet < self.hold {
                self.quiet += 1;
                if self.quiet == self.hold {
                    // Its lines hold nothing now: what its filters hold is let go.
                    self.low = Svf::lowpass(sr, CROSSOVER, 0.5);
                    self.high = Svf::highpass(sr, CROSSOVER, 0.5);
                    self.dull = [0.0; 2];
                    self.clip = Clip::default();
                }
            }
            if !(ins[8][i] > 0.5 || self.quiet < self.hold) {
                l[i] = 0.0;
                r[i] = 0.0;
                continue;
            }
            if self.sub == 0 {
                let at = |p: usize| ins[p + 1][i];
                self.tick(&at);
            }
            self.sub = (self.sub + 1) % TICK;
            let [drive_in, drive_out, horn_level, drum_level, angle] = self.set;
            let y = self.clip.tick(drive_in * x) * drive_out;
            self.horn_line.push(self.high.tick(y));
            self.drum_line.push(self.low.tick(y));
            let mut out = [0.0; 2];
            for (m, o) in out.iter_mut().enumerate() {
                // The left mic is `angle` turns one way, the right the other.
                let mic = if m == 0 { -angle } else { angle };
                let facing = sin2pi(self.horn_at - mic + 0.25);
                let f = 0.5 + 0.5 * facing;
                let direct = self.horn_line.read((DISTANCE - HORN_SWING * facing) * sr);
                let reflected = self.horn_line.read((DISTANCE + REFLECTION + HORN_SWING * facing) * sr);
                self.dull[m] += self.dull_g * (direct - self.dull[m]);
                let horn = (1.0 - HORN_DEPTH * (1.0 - f)) * (f * direct + (1.0 - f) * self.dull[m]) + REFLECTION_LEVEL * reflected;
                let facing = sin2pi(self.drum_at - mic + 0.25);
                let drum = (1.0 - DRUM_DEPTH * 0.5 * (1.0 - facing)) * self.drum_line.read((DISTANCE - DRUM_SWING * facing) * sr);
                *o = OUT * (horn_level * horn + drum_level * drum);
            }
            l[i] = out[0];
            r[i] = out[1];
            self.horn_at = (self.horn_at + self.horn.hz / sr).fract();
            self.drum_at = (self.drum_at + self.drum.hz / sr).fract();
        }
    }

    fn active(&self) -> bool {
        self.quiet < self.hold
    }
}

export!(rotary, Rotary);
