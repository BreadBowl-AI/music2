//! `epiano`, one voice of the electric piano (PACK-37). A hammer strikes a tine (model `tine`, a
//! Rhodes) or a reed (model `reed`, a Wurlitzer): its swing is a few partials, each a sine fading at
//! its own rate, and a pickup turns the swing into sound. Port order must match the pack's
//! `m2pkg.toml`.
//!
//! - **The strike.** Velocity sets how far the tine swings, and how short the hammer's touch is: a
//!   short touch reaches the high partials (a half-sine touch's spectrum), so harder is brighter.
//!   The swing grows over the touch, so a note starts with no click.
//! - **The tine's partials**: its note; a weak partial 2.76 times it (the tone bar's); the bell, the
//!   tine's own second mode, near 7 times the note low on the keyboard and 5.5 high, fading in half a
//!   second; and the attack, 17.5 times it, gone in 50 ms. A reed's: its note, and its cantilever's
//!   6.27 and 17.55. `bell` sets all but the note.
//! - **The pickup.** A tine's is magnetic: the sound is how fast the flux through it changes as the
//!   tine's tip swings across its field, 1 / (1 + (u + 0.45)²) for a swing u set off-centre. A small
//!   swing is a round sine; a big one swings past the field's peak and the sound folds over into
//!   harmonics, even and odd: the bark. `bark` is how near the pickup sits (how big u is). A reed's is
//!   electrostatic: its plate's charge, 1 / (1 − u) − 1, mostly a second harmonic as it nears.
//! - **Decay** longer low, shorter high; a felt damper at release; its thump.
//!
//! It runs at twice the song's rate, so the bark's harmonics fold into m2-dsp's halfband, not back
//! into hearing. A control tick every 16 samples on its own clock, from its note's start.

use m2_dsp::fx::Filter;
use m2_dsp::voice::{DcBlock, END, Halfband, Memo, Noise, Ramp, T60, TICK, clampf, hz, one_pole, pitch_of, sin2pi, soft};
use m2_kernel::{Cfg, Io, Kernel, db_to_gain, export};

// Inputs, in manifest order.
const PITCH: usize = 0;
const GATE: usize = 1;
const VELOCITY: usize = 2;
const MODEL: usize = 3;
const BARK: usize = 4;
const BELL: usize = 5;
const DECAY: usize = 6;
const TONE: usize = 7;
const DAMPER: usize = 8;
const THUMP: usize = 9;
const VEL_AMOUNT: usize = 10;
const LEVEL: usize = 11;
const INPUTS: usize = 12;

/// Partials a voice plays.
const MODES: usize = 4;
/// The tine's pickup: how far off its field's centre the tine rests, and how big a swing is at bark
/// 0 and at 1 (against the field's width).
const TINE_OFFSET: f64 = 0.45;
const TINE_NEAR: [f32; 2] = [0.55, 2.2];
/// The reed's: how near its plate is at bark 0 and 1 (a swing of 1 would touch it), and the most of
/// the gap a swing comes to.
const REED_NEAR: [f32; 2] = [0.2, 0.7];
const REED_GAP: f64 = 0.5;
/// Each model's partials: ratio to the note, level at bell 1 (the note's is 1), and time to −60 dB
/// (0 for the note's own).
const TINE: [(f32, f32, f32); MODES] = [(1.0, 1.0, 0.0), (2.76, 0.03, 0.0), (7.1, 0.35, 0.5), (17.5, 0.2, 0.05)];
const REED: [(f32, f32, f32); MODES] = [(1.0, 1.0, 0.0), (6.27, 0.25, 0.4), (17.55, 0.12, 0.04), (2.0, 0.0, 0.1)];
/// The tine's bell partial, lower in ratio up the keyboard: from 7.1 at C2 to 5.5 at C7.
const BELL_HIGH: f32 = 5.5;
/// The hammer's touch at the softest and the hardest, in seconds.
const TOUCH: [f32; 2] = [0.0035, 0.0008];
/// A decay at middle C is this much longer an octave down.
const LONGER: f32 = 1.6;
/// The reed's decay against the tine's.
const REED_DECAY: f32 = 0.4;
/// The tone bar's partial fades at this share of the note's time.
const TONE_BAR: f32 = 0.3;
/// The thump: its level at `thump` 1, its time to −60 dB, and its lowpass.
const THUMP_LEVEL: f32 = 0.03;
const THUMP_TIME: f32 = 0.05;
const THUMP_CUT: f32 = 300.0;
/// The amp's treble: a shelf from this frequency, `tone` from −9 to +9 dB.
const SHELF: f32 = 2500.0;
/// The Wurlitzer's amp's middle: a bump here.
const REED_MID: f32 = 1000.0;
/// Output gain: one note at velocity 0.8 peaks near −13 dBFS, so a hard chord of five stays near 0.
const OUT: f32 = 0.27;

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Idle,
    Held,
    Released,
}

pub struct Epiano {
    /// Twice the song's rate: where it plays.
    sr2: f32,
    stage: Stage,
    gate: bool,
    clock: u32,
    reed: bool,
    /// The note's frequency at the last tick.
    f0: f32,
    pitch_at: f32,
    /// Each partial: its phase (32-bit turns), its step a sample, its level, where the touch takes it
    /// from and to, and its fall a sample.
    phase: [u32; MODES],
    dt: [u32; MODES],
    amp: [f32; MODES],
    from: [f32; MODES],
    to: [f32; MODES],
    fall: [f32; MODES],
    /// How far into the hammer's touch, and its length, in samples at twice the rate.
    touch: u32,
    touch_len: u32,
    /// The swing: its size against the pickup.
    near: f32,
    /// The pickup's last flux and the gain that makes a small swing's sound as big as the swing.
    flux: f64,
    norm: f32,
    thump: f32,
    thump_fall: f32,
    thump_lp: f32,
    thump_g: f32,
    noise: Noise,
    shelf: Filter,
    shelf_s: [f32; 2],
    mid: Filter,
    mid_s: [f32; 2],
    tone: Memo,
    dc: DcBlock,
    dc_pole: f32,
    half: Halfband,
    out: Ramp,
    level: Memo,
    jump: bool,
}

/// The note's time to −60 dB, from `decay` at middle C, longer by 1.6 an octave down.
fn decay_at(decay: f32, pitch: f32) -> f32 {
    clampf(decay, 0.5, 20.0) * LONGER.powf((60.0 - pitch) / 12.0)
}

impl Epiano {
    /// The hammer strikes: each partial heads for its level over the touch.
    fn strike(&mut self, at: &dyn Fn(usize) -> f32) {
        self.reed = at(MODEL) >= 0.5;
        let fresh = self.stage == Stage::Idle;
        let vel = clampf(at(VEL_AMOUNT), 0.0, 1.0);
        let v = 1.0 - vel * (1.0 - clampf(at(VELOCITY), 0.0, 1.0));
        let touch = TOUCH[0] + (TOUCH[1] - TOUCH[0]) * v;
        self.touch_len = (touch * self.sr2).max(1.0) as u32;
        self.touch = 0;
        let pitch = pitch_of(at(PITCH));
        let f0 = hz(pitch);
        let bell = clampf(at(BELL), 0.0, 1.0);
        let swing = v * v;
        let modes = if self.reed { REED } else { TINE };
        for (k, mode) in modes.iter().enumerate() {
            let ratio = self.ratio(k, pitch);
            let f = ratio * f0;
            // A half-sine touch reaches little above 1 / (its length): harder is shorter, so brighter.
            let reach = 1.0 / (1.0 + (1.5 * f * touch).powi(2));
            let level = if k == 0 { 1.0 } else { mode.1 * bell * reach };
            self.from[k] = if fresh { 0.0 } else { self.amp[k] };
            self.to[k] = swing * level;
        }
        if fresh {
            // A struck tine starts from rest: every partial from its zero.
            self.phase = [0; MODES];
            self.flux = f64::NAN;
            self.dc = DcBlock::default();
            self.half = Halfband::default();
            self.shelf_s = [0.0; 2];
            self.mid_s = [0.0; 2];
            self.thump = 0.0;
            self.thump_lp = 0.0;
        }
        self.stage = Stage::Held;
        self.clock = 0;
    }

    /// Partial `k`'s ratio to the note.
    fn ratio(&self, k: usize, pitch: f32) -> f32 {
        if self.reed {
            REED[k].0
        } else if k == 2 {
            let up = clampf((pitch - 36.0) / 60.0, 0.0, 1.0);
            TINE[2].0 + (BELL_HIGH - TINE[2].0) * up
        } else {
            TINE[k].0
        }
    }

    fn tick(&mut self, at: &dyn Fn(usize) -> f32) {
        let sr2 = self.sr2;
        let jump = std::mem::take(&mut self.jump);
        let pitch = pitch_of(at(PITCH));
        let f0 = hz(pitch);
        self.f0 = f0;
        self.pitch_at = pitch;
        let modes = if self.reed { REED } else { TINE };
        let shorter = LONGER.powf((60.0 - pitch) / 12.0).clamp(0.25, 4.0);
        let note = decay_at(at(DECAY), pitch) * if self.reed { REED_DECAY } else { 1.0 };
        let damper = clampf(at(DAMPER), 0.03, 1.0) * (1.3f32.powf((48.0 - pitch) / 12.0)).max(1.0);
        for (k, mode) in modes.iter().enumerate() {
            let f = self.ratio(k, pitch) * f0;
            // A partial too high for twice the rate is left out.
            self.dt[k] = if f < 0.2 * sr2 { ((f / sr2) as f64 * 4_294_967_296.0) as u64 as u32 } else { 0 };
            if self.dt[k] == 0 {
                self.to[k] = 0.0;
                self.amp[k] = 0.0;
            }
            let t60 = match k {
                0 => note,
                _ if !self.reed && k == 1 => note * TONE_BAR,
                _ => (mode.2 * shorter).min(note),
            };
            let t60 = if self.stage == Stage::Released { t60.min(damper) } else { t60 };
            self.fall[k] = (-T60 / (t60 * sr2)).exp();
        }
        let near = clampf(at(BARK), 0.0, 1.0);
        let [lo, hi] = if self.reed { REED_NEAR } else { TINE_NEAR };
        self.near = lo + (hi - lo) * near;
        // The tine's pickup: the flux's slope where the tine rests, and the step a sample a swing
        // of 1 at the note makes, so a small swing's sound is as big as the swing.
        let slope = 2.0 * TINE_OFFSET / (1.0 + TINE_OFFSET * TINE_OFFSET).powi(2);
        self.norm = if self.reed { 1.0 / self.near } else { 1.0 / (slope as f32 * self.near * std::f32::consts::TAU * f0 / sr2) };
        let tone = clampf(at(TONE), 0.0, 1.0);
        let reed = self.reed;
        let (sr, s) = (sr2, &mut self.shelf);
        self.tone.get(tone + if reed { 2.0 } else { 0.0 }, |_| {
            *s = Filter::high_shelf(sr, SHELF, 0.707, (tone - 0.5) * 18.0);
            0.0
        });
        self.out.to(OUT * self.level.get(clampf(at(LEVEL), -60.0, 12.0), db_to_gain), jump);
    }

    /// Whether anything it plays is still there.
    fn sounding(&self) -> bool {
        self.amp.iter().any(|&a| a != 0.0) || self.to.iter().any(|&a| a != 0.0) && self.touch < self.touch_len || self.thump != 0.0
    }
}

impl Kernel for Epiano {
    const INPUTS: usize = INPUTS;
    const OUTPUTS: usize = 1;

    fn new(cfg: &Cfg) -> Self {
        let sr = cfg.sample_rate.max(1.0);
        let sr2 = 2.0 * sr;
        Epiano {
            sr2,
            stage: Stage::Idle,
            gate: false,
            clock: 0,
            reed: false,
            f0: 261.6,
            pitch_at: 60.0,
            phase: [0; MODES],
            dt: [0; MODES],
            amp: [0.0; MODES],
            from: [0.0; MODES],
            to: [0.0; MODES],
            fall: [1.0; MODES],
            touch: 0,
            touch_len: 1,
            near: 1.0,
            flux: f64::NAN,
            norm: 1.0,
            thump: 0.0,
            thump_fall: (-T60 / (THUMP_TIME * sr2)).exp(),
            thump_lp: 0.0,
            thump_g: one_pole(THUMP_CUT, sr2),
            noise: Noise::new(0x7E57),
            shelf: Filter::high_shelf(sr2, SHELF, 0.707, 0.0),
            shelf_s: [0.0; 2],
            mid: Filter::bell(sr2, REED_MID, 0.7, 4.0),
            mid_s: [0.0; 2],
            tone: Memo::new(),
            dc: DcBlock::default(),
            dc_pole: (-2.0 * std::f32::consts::PI * 10.0 / sr2).exp(),
            half: Halfband::default(),
            out: Ramp::default(),
            level: Memo::new(),
            jump: true,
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
                    self.jump = self.stage == Stage::Idle;
                    self.strike(&at);
                } else if self.stage == Stage::Held {
                    // The damper: a soft thump as the felt meets the tine.
                    self.stage = Stage::Released;
                    self.thump = THUMP_LEVEL * clampf(at(THUMP), 0.0, 1.0);
                    self.clock = 0;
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
            let gain = self.out.next();
            let mut two = [0.0f32; 2];
            for y in &mut two {
                // The swing: each partial at its level, the touch moving its level.
                let mut x = 0.0;
                let into = if self.touch < self.touch_len {
                    let u = self.touch as f32 / self.touch_len as f32;
                    self.touch += 1;
                    Some(u * u * (3.0 - 2.0 * u))
                } else {
                    None
                };
                for k in 0..MODES {
                    self.amp[k] = match into {
                        Some(u) => self.from[k] + (self.to[k] - self.from[k]) * u,
                        None => {
                            let a = self.amp[k] * self.fall[k];
                            if a.abs() < END * 0.03 { 0.0 } else { a }
                        }
                    };
                    if self.amp[k] != 0.0 {
                        x += self.amp[k] * sin2pi((self.phase[k] >> 8) as f32 * (1.0 / 16_777_216.0));
                    }
                    self.phase[k] = self.phase[k].wrapping_add(self.dt[k]);
                }
                if into.is_some_and(|u| u >= 1.0 - 1e-6) || self.touch == self.touch_len {
                    self.to = self.amp;
                }
                let u = (self.near * x) as f64;
                let s = if self.reed {
                    // The reed's plate: its charge, worked out from the swing as it nears. A reed
                    // never touches its plate: its swing bends smoothly short of half the gap.
                    let u = (REED_GAP * soft((u / REED_GAP) as f32) as f64).clamp(-0.9, 0.9);
                    let c = 1.0 / (1.0 - u) - 1.0;
                    self.dc.tick(c as f32 * self.norm, self.dc_pole)
                } else {
                    let flux = 1.0 / (1.0 + (u + TINE_OFFSET) * (u + TINE_OFFSET));
                    let last = if self.flux.is_nan() { flux } else { self.flux };
                    self.flux = flux;
                    (last - flux) as f32 * self.norm
                };
                // The thump: noise, dull, falling fast.
                let mut t = 0.0;
                if self.thump != 0.0 {
                    self.thump_lp += self.thump_g * (self.noise.next() - self.thump_lp);
                    t = self.thump * self.thump_lp * 4.0;
                    self.thump = if self.thump * self.thump_fall < END * THUMP_LEVEL { 0.0 } else { self.thump * self.thump_fall };
                }
                let mut z = self.shelf.tick(&mut self.shelf_s, s + t);
                if self.reed {
                    z = self.mid.tick(&mut self.mid_s, z);
                }
                *y = z;
            }
            let x = self.half.tick(two[0], two[1]);
            out[i] = x * gain;
            if self.stage == Stage::Released && !self.sounding() {
                self.stage = Stage::Idle;
                self.amp = [0.0; MODES];
                self.to = [0.0; MODES];
            }
        }
    }

    fn active(&self) -> bool {
        self.stage != Stage::Idle
    }
}

export!(epiano, Epiano);
