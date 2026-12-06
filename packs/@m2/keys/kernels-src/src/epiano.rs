//! `epiano`, one voice of the electric piano (PACK-37). A hammer strikes a tine (model `tine`, a
//! Rhodes) or a reed (model `reed`, a Wurlitzer): its swing is a few modes, each a sine fading at its
//! own rate, and a pickup turns the swing into sound. Its numbers are measured from recordings of
//! the real instruments (design §7): the tine's from jRhodes3d, a 1977 Rhodes Mark I Stage 73
//! recorded from its harp by Jeff Learman (CC BY 4.0); the reed's from Greg Sullivan's Wurlitzer
//! EP200 (CC BY 3.0) and OldBassMan's Wurlitzer 200A (CC BY 4.0). Port order must match the pack's
//! `m2pkg.toml`.
//!
//! - **The swing.** How far each key swings against its pickup's field, and where it rests off the
//!   field's centre, is the instrument's voicing, measured key by key from the recordings: a low
//!   tine swings several widths of the field, off its centre; a high one a small part of one.
//!   Velocity sets the swing (as a power of it); `bark` is how near the pickup sits (the swing from
//!   0.4 to 2.5 times the recordings'). The swing grows over the hammer's touch, so a note starts
//!   with no click.
//! - **The pickup.** Its curve, the flux through a tine's pickup or a reed's capacitance against the
//!   tip's place u (in the field's widths), is read out of the recordings: the tine and the reed
//!   swing as sines (Pfeifle and Münster filmed them, DAGA 2017), so a period of a note's sound,
//!   summed up over time, against the swing draws the pickup's curve, going up and coming down alike.
//!   A tine's flux is a sharp bump in a broad one: the pole's chisel tip near the tine, and the
//!   magnet's body further off (Pfeifle's monopoles, DAFx-17, at two depths). A small swing is a
//!   round sine; a big one passes the sharp core fast, so its pulses are sharp: the bark, and a hard
//!   low note's top as bright as jRhodes3d's. The sound is how fast the flux changes. A reed's
//!   capacitance peaks where it lies in the plate's slot (its edges facing the slot's, a sharp core
//!   there) with a broad shoulder to one side, where its face with the solder meets the plate ("the
//!   capacity change differs at each excursion depending on moving direction", Pfeifle and Münster).
//!   Its current flows into the amp's input, where the pickup's own capacitance against the input's
//!   resistance turns it into the capacitance's change itself above about 1.5 kHz, the amp and its
//!   speaker fall away above 3 kHz, and a coupling capacitor cuts below 146 Hz, as the EP200's and the
//!   200A's recordings show (their waveforms read so trace one curve; a 200A's pickup is about 240 pF
//!   into about 300 kΩ).
//! - **The modes.** The note; a tine's bell, its second mode, key by key as jRhodes3d's (7.33 times the
//!   note at D4 and 40 dB under it in the sound, 7.16 times at B4 and 24 dB under, 6.52 times at D6
//!   and 34 dB under played hard, far quieter soft); its tone bar's, 2.5 times; a reed's second mode,
//!   7 times. `bell` sets the second mode's level.
//! - **Levels.** Each key's hardest swing peaks about as high as any other's, wherever it rests; then
//!   each key's output is trimmed so the keyboard plays as evenly as the recordings', soft and hard.
//! - **Decay** as measured: a Rhodes rings long (19 s to −60 dB at middle C), a Wurlitzer shorter; a
//!   big swing loses more each cycle, so a hard tine's bark fades in its first second; let go, a
//!   felt damper stops it, with a thump.
//! - **The hammer's knock**: a short burst of noise above 3 kHz, louder the harder.
//! - **The amp's treble**: a first-order shelf above 1.2 kHz, `tone`.
//!
//! It runs at twice the song's rate, so the bark's harmonics fold into m2-dsp's halfband, not back
//! into hearing. A control tick every 16 samples on its own clock, from its note's start.

use m2_dsp::voice::{END, Halfband, Memo, Noise, Ramp, Svf, T60, TICK, clampf, flush, hz, one_pole, pitch_of, sin2pi};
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

/// Modes a voice plays: the note, the second (the tine's bell, or the reed's), the tine's tone bar.
const MODES: usize = 3;
/// The most bumps a pickup's curve has.
const BUMPS: usize = 3;

/// A model's numbers, each measured from its recordings.
struct Model {
    /// The pickup's curve against the tip's place u (in the field's widths): bumps, each (weight, width,
    /// centre), weight / (1 + ((u - centre) / width)²).
    curve: &'static [(f32, f32, f32)],
    /// The swing at velocity 1 and bark 0.5, log2 of it in widths of the pickup's field, by key
    /// (the key, the value; a straight line between keys, flat past the ends).
    swing: &'static [(f32, f32)],
    /// Where it rests off the field's centre, in its widths, by key.
    rest: &'static [(f32, f32)],
    /// The swing goes as velocity to this power.
    power: f32,
    /// A swing as big as the hardest loses `1 + kappa` times as much each cycle as a small one.
    kappa: f32,
    /// The note's time to −60 dB: `decay` times `share` at middle C, `longer` times longer an
    /// octave down, at most `most` seconds, and at the top divided by 1 + (f / `top`)⁶.
    share: f32,
    longer: f32,
    most: f32,
    top: f32,
    /// The second mode: its ratio to the note by key, its swing against the note's at bell 0.5 in dB
    /// by key, how many dB more it is from velocity 0 to 1 by key (a harder hammer reaches a high
    /// tine's bell more), its time to −60 dB to E4 and the keys up that halve it.
    second_ratio: &'static [(f32, f32)],
    second: &'static [(f32, f32)],
    second_vel: &'static [(f32, f32)],
    second_time: f32,
    second_halves: f32,
    /// The third mode (the tine's tone bar): its ratio, its swing against the note's in dB (0 for
    /// none), its share of the note's time.
    third: (f32, f32, f32),
    /// The hammer's knock at velocity 1, dB against the note, and how many dB less it is from 1 to 0.
    knock: f32,
    knock_vel: f32,
    /// The amp's treble lift above `SHELF` at tone 0.5, dB.
    lift: f32,
    /// Each key's output, dB, by key: the keyboard as even as the recordings', soft and hard.
    trim: &'static [(f32, f32)],
    /// The amp's input, Hz (0 for none): above the first the pickup's current turns into its
    /// capacitance's own change (a first-order lowpass: the pickup's capacitance against the input's
    /// resistance), above the second the amp and its speaker fall away (another), below the third a
    /// coupling capacitor's first-order highpass.
    input: [f32; 3],
}

/// jRhodes3d's: the curve, and each key's swing and rest, fitted to the recordings' harmonics to 8 kHz
/// (all 65 notes at once) and checked on their waveforms (the track's fit_shape2.py, fit_combo.py).
const TINE: Model = Model {
    curve: &[(0.795, 1.0, 0.0), (0.205, 0.4706, 0.0)],
    swing: &[
        (29.0, 2.3),
        (35.0, 2.09),
        (40.0, 1.42),
        (45.0, 0.85),
        (50.0, 0.49),
        (55.0, 0.57),
        (59.0, 0.04),
        (62.0, -0.3),
        (65.0, -0.34),
        (71.0, -1.3),
        (76.0, -0.71),
        (81.0, -1.12),
        (86.0, -2.29),
        (91.0, -4.99),
        (96.0, -3.01),
        (108.0, -4.5),
    ],
    rest: &[
        (29.0, 0.95),
        (35.0, 1.17),
        (40.0, 0.41),
        (45.0, 0.37),
        (50.0, 0.17),
        (55.0, 0.69),
        (59.0, 0.38),
        (62.0, 0.29),
        (65.0, 0.5),
        (71.0, 0.22),
        (76.0, 0.62),
        (81.0, 0.73),
        (86.0, 0.6),
        (91.0, 1.98),
        (96.0, 2.45),
    ],
    power: 2.72,
    kappa: 1.0,
    share: 1.0,
    longer: 1.5,
    most: 40.0,
    top: 1700.0,
    second_ratio: &[
        (50.0, 7.3),
        (59.0, 7.356),
        (62.0, 7.33),
        (65.0, 7.41),
        (71.0, 7.157),
        (76.0, 7.39),
        (81.0, 7.016),
        (86.0, 6.52),
        (91.0, 6.31),
    ],
    second: &[
        (59.0, -63.0),
        (62.0, -60.0),
        (65.0, -63.5),
        (71.0, -45.0),
        (76.0, -62.0),
        (81.0, -79.0),
        (86.0, -50.5),
        (91.0, -58.0),
        (96.0, -72.0),
    ],
    second_vel: &[(59.0, 25.0), (62.0, 18.0), (65.0, 4.0), (71.0, 4.0), (76.0, 8.0), (81.0, 9.0), (86.0, 40.0), (91.0, 16.0), (96.0, 25.0)],
    second_time: 1.2,
    second_halves: 7.5,
    third: (2.5, -55.0, 0.4),
    knock: -17.0,
    knock_vel: 14.0,
    lift: 8.0,
    input: [0.0, 0.0, 0.0],
    trim: &[
        (29.0, 3.5),
        (35.0, 5.0),
        (40.0, 2.1),
        (45.0, 1.5),
        (50.0, 2.5),
        (55.0, 2.2),
        (59.0, 1.5),
        (62.0, 1.2),
        (65.0, 1.1),
        (71.0, -0.9),
        (76.0, -0.3),
    ],
};

/// Greg Sullivan's EP200's and OldBassMan's 200A's at once: the curve, the amp's input, each key's swing
/// and rest and velocity's power fitted to both's waveforms and harmonics (the track's fit_combo.py); the
/// rests from E3 to E5 set off the curve's bend, so the 2nd harmonic never drops out at any velocity, as
/// it never does on them.
const REED: Model = Model {
    curve: &[(0.5383, 1.0, 0.0), (0.4014, 1.5695, -1.4784), (0.0602, 0.3691, -0.0146)],
    swing: &[
        (33.0, 2.91),
        (38.0, 2.57),
        (42.0, 2.46),
        (47.0, 2.33),
        (52.0, 1.76),
        (56.0, 1.45),
        (61.0, 2.06),
        (66.0, 1.12),
        (70.0, 1.53),
        (74.0, 0.54),
        (79.0, 0.24),
        (85.0, 0.12),
        (92.0, -2.17),
        (108.0, -3.67),
    ],
    rest: &[
        (33.0, 0.80),
        (38.0, 0.54),
        (42.0, 0.63),
        (47.0, 0.62),
        (52.0, 0.7),
        (56.0, 0.65),
        (61.0, 0.7),
        (66.0, 0.7),
        (70.0, 0.7),
        (74.0, 0.95),
        (79.0, 0.91),
        (85.0, 0.87),
        (92.0, 0.64),
    ],
    power: 1.76,
    kappa: 0.5,
    share: 0.37,
    longer: 1.3,
    most: 30.0,
    top: 20000.0,
    second_ratio: &[(30.0, 7.0)],
    second: &[(60.0, -45.0)],
    second_vel: &[(60.0, 4.0)],
    second_time: 0.3,
    second_halves: 12.0,
    third: (2.5, 0.0, 0.4),
    knock: -18.0,
    knock_vel: 25.0,
    lift: 0.0,
    input: [1500.0, 3000.0, 146.0],
    trim: &[
        (28.0, -6.5),
        (34.0, -3.8),
        (40.0, -1.1),
        (46.0, 1.4),
        (52.0, 3.3),
        (58.0, 4.9),
        (64.0, 5.0),
        (70.0, 6.9),
        (76.0, 5.3),
        (82.0, 5.8),
        (88.0, 5.1),
        (94.0, 4.6),
    ],
};

/// `bark` 0 and 1: the swing this many octaves under and over the recordings'.
const BARK_OCTAVES: f32 = 1.3;
/// The hammer's touch at the softest and the hardest, in seconds: the swing grows over it.
const TOUCH: [f32; 2] = [0.003, 0.0008];
/// The knock: its highpass and its time to −60 dB.
const KNOCK_CUT: f32 = 3000.0;
const KNOCK_TIME: f32 = 0.012;
/// The thump: its level at `thump` 1, its time to −60 dB, and its lowpass.
const THUMP_LEVEL: f32 = 0.03;
const THUMP_TIME: f32 = 0.05;
const THUMP_CUT: f32 = 300.0;
/// The amp's treble: a first-order shelf from this frequency, `tone` from 9 dB under the model's
/// lift to 9 over.
const SHELF: f32 = 1200.0;
/// Output gain: one note at velocity 0.8 peaks near −10 dBFS, so a hard chord of four stays under 0.
const OUT: f32 = 0.25;

#[derive(Clone, Copy, PartialEq)]
enum Stage {
    Idle,
    Held,
    Released,
}

/// A pickup's curve at `u`, as it plays: its bumps as (weight, 1 / width, centre), over one denominator (a
/// division a sample).
fn play_curve(c: &[(f32, f32, f32); BUMPS], u: f32) -> f32 {
    let (mut num, mut den) = (0.0, 1.0);
    for &(w, k, x) in c {
        let d = (u - x) * k;
        let q = 1.0 + d * d;
        num = num * q + w * den;
        den *= q;
    }
    num / den
}

/// Its slope at `u`.
fn slope(c: &[(f32, f32, f32)], u: f32) -> f32 {
    c.iter()
        .map(|&(w, s, x)| {
            let d = (u - x) / s;
            -2.0 * w * d / (s * (1.0 + d * d) * (1.0 + d * d))
        })
        .sum()
}

/// The steepest the curve changes, a turn of the swing (radians), swinging `a` about `rest`: the largest
/// |slope(u)| × a cos θ, at u = rest + a sin θ, over 64 places and each bump's steepest points.
fn steepest(c: &[(f32, f32, f32)], rest: f32, a: f32) -> f32 {
    let at = |u: f32| {
        let d = (u - rest) / a;
        if d.abs() >= 1.0 { 0.0 } else { slope(c, u).abs() * a * (1.0 - d * d).sqrt() }
    };
    let mut best = (0..64).map(|i| at(rest + a * ((i as f32 + 0.5) / 32.0 - 1.0))).fold(0.0, f32::max);
    for &(_, s, x) in c {
        for k in [-0.577_35f32, 0.577_35] {
            best = best.max(at(x + k * s));
        }
    }
    best.max(1e-9)
}

/// A table of (key, value) read at `key`: a straight line between its keys, flat past its ends.
fn by_key(table: &[(f32, f32)], key: f32) -> f32 {
    let mut last = table[0];
    if key <= last.0 {
        return last.1;
    }
    for &(k, v) in &table[1..] {
        if key <= k {
            return last.1 + (v - last.1) * (key - last.0) / (k - last.0);
        }
        last = (k, v);
    }
    last.1
}

pub struct Epiano {
    /// Twice the song's rate: where it plays.
    sr2: f32,
    stage: Stage,
    gate: bool,
    clock: u32,
    reed: bool,
    /// Each mode: its phase (32-bit turns), its step a sample, its level (the swing, 1 at the
    /// hardest), where the touch takes it from and to, and its fall a sample.
    phase: [u32; MODES],
    dt: [u32; MODES],
    amp: [f32; MODES],
    from: [f32; MODES],
    to: [f32; MODES],
    fall: [f32; MODES],
    /// How far into the hammer's touch, and its length, in samples at twice the rate.
    touch: u32,
    touch_len: u32,
    /// The key's swing at velocity 1 and bark 0.5 (log2), and where it rests, from the strike.
    swing_key: f32,
    rest: f32,
    /// The swing at velocity 1 now (with `bark`), and the gain that makes the hardest swing's sound
    /// peak near 1.
    swing: f32,
    norm: f32,
    /// The steepest the pickup's sound gets at the swing at velocity 1, a radian of the swing.
    peak: Memo,
    /// The pickup's curve as it plays (`play_curve`), and its last flux (or capacitance).
    bumps: [(f32, f32, f32); BUMPS],
    flux: f32,
    knock: f32,
    knock_fall: f32,
    knock_hp: Svf,
    thump: f32,
    thump_fall: f32,
    thump_lp: f32,
    thump_g: f32,
    noise: Noise,
    /// The amp's input: its lowpasses' and highpass's coefficients, and their last outputs (and the
    /// highpass's last input).
    input: [f32; 3],
    input_s: [f32; 4],
    /// The amp's treble: a first-order shelf's coefficients (b0, b1, a1), its last input and output.
    shelf: [f32; 3],
    shelf_s: [f32; 2],
    tone: Memo,
    half: Halfband,
    out: Ramp,
    level: Memo,
    jump: bool,
}

impl Epiano {
    fn model(&self) -> &'static Model {
        if self.reed { &REED } else { &TINE }
    }

    /// The hammer strikes: each mode heads for its level over the touch.
    fn strike(&mut self, at: &dyn Fn(usize) -> f32) {
        self.reed = at(MODEL) >= 0.5;
        let m = self.model();
        let fresh = self.stage == Stage::Idle;
        let vel = clampf(at(VEL_AMOUNT), 0.0, 1.0);
        let v = 1.0 - vel * (1.0 - clampf(at(VELOCITY), 0.0, 1.0));
        let touch = TOUCH[0] + (TOUCH[1] - TOUCH[0]) * v;
        self.touch_len = (touch * self.sr2).max(1.0) as u32;
        self.touch = 0;
        let pitch = pitch_of(at(PITCH));
        self.swing_key = by_key(m.swing, pitch);
        self.rest = by_key(m.rest, pitch);
        let bell = clampf(at(BELL), 0.0, 1.0);
        let swing = v.powf(m.power);
        let second = if bell > 0.0 {
            db_to_gain(by_key(m.second, pitch) + by_key(m.second_vel, pitch) * (v - 0.5) + 24.0 * (bell - 0.5))
        } else {
            0.0
        };
        let third = if m.third.1 < 0.0 { db_to_gain(m.third.1) } else { 0.0 };
        let levels = [1.0, second, third];
        for (k, level) in levels.iter().enumerate() {
            self.from[k] = if fresh { 0.0 } else { self.amp[k] };
            self.to[k] = swing * level;
        }
        self.knock = db_to_gain(m.knock + m.knock_vel * (v - 1.0)) * swing;
        self.peak = Memo::new();
        self.bumps = [(0.0, 0.0, 0.0); BUMPS];
        for (b, &(w, s, x)) in self.bumps.iter_mut().zip(m.curve) {
            *b = (w, 1.0 / s, x);
        }
        if fresh {
            // A struck tine starts from rest: every mode from its zero.
            self.phase = [0; MODES];
            self.flux = f32::NAN;
            self.half = Halfband::default();
            self.shelf_s = [0.0; 2];
            self.input_s = [0.0; 4];
            self.knock_hp = Svf::highpass(self.sr2, KNOCK_CUT, 0.707);
            self.thump = 0.0;
            self.thump_lp = 0.0;
        }
        self.stage = Stage::Held;
        self.clock = 0;
    }

    /// The note's time to −60 dB at `pitch`, from `decay`.
    fn note_time(&self, decay: f32, pitch: f32) -> f32 {
        let m = self.model();
        let t = (clampf(decay, 0.5, 40.0) * m.share * m.longer.powf((60.0 - pitch) / 12.0)).min(m.most);
        t / (1.0 + (hz(pitch) / m.top).powi(6))
    }

    fn tick(&mut self, at: &dyn Fn(usize) -> f32) {
        let sr2 = self.sr2;
        let jump = std::mem::take(&mut self.jump);
        let pitch = pitch_of(at(PITCH));
        let f0 = hz(pitch);
        let m = self.model();
        let note = self.note_time(at(DECAY), pitch);
        let second = m.second_time * (-(pitch - 64.0).max(0.0) / m.second_halves).exp2();
        let damper = clampf(at(DAMPER), 0.03, 1.0) * (1.3f32.powf((48.0 - pitch) / 12.0)).max(1.0);
        let ratios = [1.0, by_key(m.second_ratio, pitch), m.third.0];
        for (k, ratio) in ratios.iter().enumerate() {
            let f = ratio * f0;
            // A mode too high for twice the rate is left out.
            self.dt[k] = if f < 0.2 * sr2 { ((f / sr2) as f64 * 4_294_967_296.0) as u64 as u32 } else { 0 };
            if self.dt[k] == 0 {
                self.to[k] = 0.0;
                self.amp[k] = 0.0;
            }
            let t60 = match k {
                0 => note,
                1 => second.min(note),
                _ => note * m.third.2,
            };
            let t60 = if self.stage == Stage::Released { t60.min(damper) } else { t60 };
            // The note's swing loses more each cycle the bigger it is (worked out again each tick).
            let more = if k == 0 && self.stage == Stage::Held { 1.0 + m.kappa * self.amp[0].abs().min(1.0) } else { 1.0 };
            self.fall[k] = (-T60 * more / (t60 * sr2)).exp();
        }
        self.swing = (self.swing_key + (clampf(at(BARK), 0.0, 1.0) - 0.5) * 2.0 * BARK_OCTAVES).exp2();
        // A key's hardest swing peaks at about 1, wherever the key rests.
        let (c, rest) = (m.curve, self.rest);
        let peak = self.peak.get(self.swing, |a| steepest(c, rest, a));
        // The amp's input takes the note's own frequency as it would anyway, so the keyboard stays even.
        let [fc, fa, fh] = m.input;
        let f = f0.max(20.0);
        let low = |c: f32| if c > 0.0 { 1.0 / (1.0 + (f / c) * (f / c)).sqrt() } else { 1.0 };
        let through = low(fc) * low(fa) * if fh > 0.0 { f / (f * f + fh * fh).sqrt() } else { 1.0 };
        self.norm = db_to_gain(by_key(m.trim, pitch)) / (through * peak * std::f32::consts::TAU * f0 / sr2);
        let tone = clampf(at(TONE), 0.0, 1.0);
        let lift = m.lift;
        let s = &mut self.shelf;
        self.tone.get(tone + lift, |_| {
            // A first-order high shelf, flat below SHELF and `db` above (bilinear, prewarped).
            let g = db_to_gain(lift + (tone - 0.5) * 18.0);
            let w = (std::f32::consts::PI * SHELF / sr2).tan();
            *s = [(g + w) / (1.0 + w), (w - g) / (1.0 + w), (w - 1.0) / (1.0 + w)];
            0.0
        });
        self.out.to(OUT * self.level.get(clampf(at(LEVEL), -60.0, 12.0), db_to_gain), jump);
        let pole = |c: f32| if c > 0.0 { 1.0 - (-std::f32::consts::TAU * c / sr2).exp() } else { 1.0 };
        self.input = [pole(fc), pole(fa), if fh > 0.0 { (-std::f32::consts::TAU * fh / sr2).exp() } else { 1.0 }];
        self.half.flush();
        self.shelf_s = self.shelf_s.map(flush);
        self.input_s = self.input_s.map(flush);
    }

    /// Whether anything it plays is still there.
    fn sounding(&self) -> bool {
        self.amp.iter().any(|&a| a != 0.0)
            || self.to.iter().any(|&a| a != 0.0) && self.touch < self.touch_len
            || self.thump != 0.0
            || self.knock != 0.0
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
            phase: [0; MODES],
            dt: [0; MODES],
            amp: [0.0; MODES],
            from: [0.0; MODES],
            to: [0.0; MODES],
            fall: [1.0; MODES],
            touch: 0,
            touch_len: 1,
            swing_key: 0.0,
            rest: 0.55,
            swing: 1.0,
            norm: 1.0,
            peak: Memo::new(),
            bumps: [(0.0, 0.0, 0.0); BUMPS],
            flux: f32::NAN,
            knock: 0.0,
            knock_fall: (-T60 / (KNOCK_TIME * sr2)).exp(),
            knock_hp: Svf::highpass(sr2, KNOCK_CUT, 0.707),
            thump: 0.0,
            thump_fall: (-T60 / (THUMP_TIME * sr2)).exp(),
            thump_lp: 0.0,
            thump_g: one_pole(THUMP_CUT, sr2),
            noise: Noise::new(0x7E57),
            input: [1.0, 1.0, 1.0],
            input_s: [0.0; 4],
            shelf: [1.0, 0.0, 0.0],
            shelf_s: [0.0; 2],
            tone: Memo::new(),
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
                // The swing: each mode at its level, the touch moving its level.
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
                if into.is_some() && self.touch == self.touch_len {
                    self.to = self.amp;
                }
                // The pickup: the change of the tine's flux, or of the reed's capacitance.
                let u = self.rest + self.swing * x;
                let flux = play_curve(&self.bumps, u);
                let last = if self.flux.is_nan() { flux } else { self.flux };
                self.flux = flux;
                let mut s = (last - flux) * self.norm;
                // The amp's input: the pickup's own lowpass, then the coupling highpass.
                let [g, g2, a] = self.input;
                if g < 1.0 {
                    self.input_s[0] += g * (s - self.input_s[0]);
                    s = self.input_s[0];
                }
                if g2 < 1.0 {
                    self.input_s[1] += g2 * (s - self.input_s[1]);
                    s = self.input_s[1];
                }
                if a < 1.0 {
                    let y = a * (self.input_s[3] + s - self.input_s[2]);
                    self.input_s[2] = s;
                    self.input_s[3] = y;
                    s = y;
                }
                // The hammer's knock: noise above 3 kHz, falling fast.
                let mut t = 0.0;
                if self.knock != 0.0 {
                    t = self.knock * self.knock_hp.tick(self.noise.next());
                    self.knock = if self.knock * self.knock_fall < END * 1e-3 { 0.0 } else { self.knock * self.knock_fall };
                }
                // The thump: noise, dull, falling fast.
                if self.thump != 0.0 {
                    self.thump_lp += self.thump_g * (self.noise.next() - self.thump_lp);
                    t += self.thump * self.thump_lp * 4.0;
                    self.thump = if self.thump * self.thump_fall < END * THUMP_LEVEL { 0.0 } else { self.thump * self.thump_fall };
                }
                let z = s + t;
                let [b0, b1, a1] = self.shelf;
                let y1 = b0 * z + b1 * self.shelf_s[0] - a1 * self.shelf_s[1];
                self.shelf_s = [z, y1];
                *y = y1;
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
