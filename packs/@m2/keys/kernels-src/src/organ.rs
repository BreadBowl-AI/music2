//! `organ`, the tonewheel organ (PACK-37): one tone generator all its keys share, as a Hammond B3
//! is one machine. It takes the lane's notes itself (ABI-8), at the module's top level. Port order
//! must match the pack's `m2pkg.toml`.
//!
//! - **Wheels.** 91 tonewheels, each a sine that never stops turning, from a phase of its own. Wheel n
//!   is note (n − 1) mod 12 of octave (n − 1) div 12, at 20 × R × 2^(octave + 1) Hz: R is the B3's gear
//!   ratio for that note, 20 its motor's turns a second, 2^(octave + 1) the wheel's teeth. So A4 is
//!   440 Hz and the rest are up to 0.71 cents off equal temperament, as on the real one. Each wheel's
//!   phase is a 32-bit count, so its pitch is exact to far under a hundredth of a cent.
//! - **Keys and drawbars.** Key m plays nine wheels, one a drawbar (its footage): m − 23 plus −12, 7,
//!   0, 12, 19, 24, 28, 31, 36, a wheel past either end moved an octave at a time into 1 to 91
//!   (foldback). Each key's nine contacts close one by one over its first 1.5 ms; the busbars add the
//!   contacts of every key, so two keys on one wheel play it once, louder, in phase.
//! - **Click and release.** `click` is how sharp a contact closes, with a burst of contact noise; a
//!   key let go fades over 10 ms.
//! - **Percussion**: the 4′ or 2⅔′ wheel of each held key through one envelope all keys share,
//!   started only when a key goes down with no other held (single-trigger). Its level is a knob, so
//!   a preset (numbers only) can turn it off: 0.5 is a B3's soft, 1 its normal.
//! - **Scanner**: the vibrato is the sound through a short delay swept back and forth; the chorus
//!   mixes it with the sound.
//! - **Preamp**: a soft clip (`drive`), then m2-dsp's `knee`, so a full chord never clips.
//!
//! It keeps a control clock of its own, a tick every 8 samples, and its wheels' clock; both move
//! only while the song plays or it sounds (RENDER-33).

use m2_dsp::fx::flush;

use crate::ring::Ring;
use m2_dsp::voice::{Clip, END, Noise, Svf, T60, clampf, hash, knee, one_pole, pitch_of, sin2pi};
use m2_kernel::{Cfg, Event, Io, Kernel, db_to_gain, export};

// Inputs, in manifest order.
const NOTES: usize = 0;
/// The nine drawbars, 16′ to 1′, are inputs 1 to 9.
const BARS: usize = 1;
const PERCUSSION: usize = 10;
const HARMONIC: usize = 11;
const DECAY: usize = 12;
const VIBRATO: usize = 13;
const CLICK: usize = 14;
const LEAK: usize = 15;
const DRIVE: usize = 16;
const LEVEL: usize = 17;
const PLAYING: usize = 18;
const INPUTS: usize = 19;

/// The tonewheels.
const WHEELS: usize = 91;
/// The B3's gear ratios, C to B: each pair of gears that drives a note's wheels.
const RATIO: [f64; 12] = [
    85.0 / 104.0,
    71.0 / 82.0,
    67.0 / 73.0,
    105.0 / 108.0,
    103.0 / 100.0,
    84.0 / 77.0,
    74.0 / 64.0,
    98.0 / 80.0,
    96.0 / 74.0,
    88.0 / 64.0,
    67.0 / 46.0,
    108.0 / 70.0,
];
/// Each drawbar's wheel, in semitones above the key's 8′: 16′, 5⅓′, 8′, 4′, 2⅔′, 2′, 1⅗′, 1⅓′, 1′.
const FOOTAGE: [i32; 9] = [-12, 7, 0, 12, 19, 24, 28, 31, 36];
/// The drawbar whose contact the percussion takes (the 1′), and the 4′'s and 2⅔′'s places.
const ONE_FOOT: usize = 8;
const SECOND: usize = 3;
const THIRD: usize = 4;

/// The keys the organ has: a note past them plays as the key an octave at a time into them.
const LOWEST: i32 = 24;
const HIGHEST: i32 = 108;
/// Notes it keeps track of at once (by their ids): far more than hands play.
const HELD: usize = 128;

/// Samples between control ticks, counted on its own clock.
const TICK: u32 = 8;
/// One wheel at drawbar 8, before its taper: a key at 88 8000 000 peaks near −15 dBFS, and a chord
/// of four as loud as @m2/synths' pad.
const UNIT: f32 = 0.09;
/// The contacts of a key close over this long, each at its own moment.
const CONTACTS_SPREAD: f32 = 0.0015;
/// How long a contact takes to close, at `click` 0 and at 1.
const SOFT_CLOSE: f32 = 0.004;
const HARD_CLOSE: f32 = 0.0005;
/// How long a contact takes to open.
const OPEN: f32 = 0.010;
/// The contact noise: its level for a contact at drawbar 8 and `click` 1, and its time to −60 dB.
const CLICK_LEVEL: f32 = 0.06;
const CLICK_TIME: f32 = 0.003;
/// Leakage at `leak` 1: from the wheel that shares a compartment (48 away) and from each neighbour.
const LEAK_PARTNER: f32 = 0.0056;
const LEAK_NEIGHBOUR: f32 = 0.0032;
/// The percussion's time to −60 dB, fast and slow.
const PERC_TIME: [f32; 2] = [1.0, 4.0];
/// The scanner: its turns a second, the delay it sweeps from end to end for V1 to V3, the shortest
/// delay it reads, and its line's dulling.
const SCANNER_HZ: f32 = 6.87;
const SWING: [f32; 3] = [0.0003, 0.0006, 0.0009];
const SCANNER_BASE: f32 = 0.00025;
const SCANNER_CUT: f32 = 5000.0;
/// What a wheel's pickup and filter leave of its highs: half its power at this frequency.
const TAPER_HZ: f64 = 6000.0;
/// The preamp: its gain into the clip at `drive` 0, and how many dB `drive` 1 adds.
const DRIVE_IN: f32 = 0.35;
const DRIVE_DB: f32 = 20.0;
/// How long a setting takes to glide to a new value.
const GLIDE: f32 = 0.01;

/// Wheel `n`'s frequency (0-based: wheel 1 is 0).
fn wheel_hz(n: usize) -> f64 {
    20.0 * RATIO[n % 12] * 2f64.powi(n as i32 / 12 + 1)
}

/// The wheel (0-based) that drawbar `bar` of key `key` plays, folded into the 91.
fn wheel_of(key: usize, bar: usize) -> usize {
    let mut w = key as i32 - 23 + FOOTAGE[bar] - 1;
    while w < 0 {
        w += 12;
    }
    while w >= WHEELS as i32 {
        w -= 12;
    }
    w as usize
}

/// A drawbar's gain, 0 to 8: 3 dB a step down from 8, and straight down to silence below 1.
fn bar_gain(n: f32) -> f32 {
    let n = clampf(n, 0.0, 8.0);
    if n >= 1.0 { (-(8.0 - n) * 0.5).exp2() } else { n * (-3.5f32).exp2() }
}

/// A choice's place: the nearest whole number from 0 to `last`.
fn choice(x: f32, last: usize) -> usize {
    clampf(x + 0.5, 0.0, last as f32 + 0.5) as usize
}

/// Smoothstep: how a contact's gain closes and opens, with no corner at either end.
fn smooth(g: f32) -> f32 {
    g * g * (3.0 - 2.0 * g)
}

/// The wheels that sound this tick, side by side: each one's levels and their steps a sample, its
/// step and its phase at the clock's 0.
struct Sounding {
    amp: [f32; WHEELS],
    amp_step: [f32; WHEELS],
    perc: [f32; WHEELS],
    perc_step: [f32; WHEELS],
    dt: [u32; WHEELS],
    phase: [u32; WHEELS],
}

/// `sin(2π turn)` for a turn in 32-bit fractions: m2-dsp's `sin2pi`'s polynomial, folded with no
/// branch, so a sum of many runs straight.
#[allow(clippy::approx_constant)]
fn sine(turn: u32) -> f32 {
    let y = (turn as i32 >> 8) as f32 * (1.0 / 16_777_216.0);
    let q = y.abs();
    let z = q.min(0.5 - q);
    let z2 = z * z;
    (z * (6.283_185 + z2 * (-41.341_656 + z2 * (81.601_006 + z2 * (-76.549_78 + z2 * 39.536_705))))).copysign(y)
}

/// One key: how many notes hold it, how long since it went down, and its nine contacts.
#[derive(Clone, Copy)]
struct Key {
    held: u8,
    /// Samples (on its clock) since it went down.
    age: u32,
    /// Each contact's way from open (0) to closed (1).
    contact: [f32; 9],
    sounding: bool,
}

pub struct Organ {
    sr: f32,
    /// Its clock: samples it has run, which sets every wheel's phase.
    clock: u32,
    /// Where its clock is in a tick.
    sub: u32,
    keys: [Key; 128],
    /// When each key's contacts close after it goes down, in samples.
    closes: [[u32; 9]; 128],
    /// The notes held, by id: their key, so an Off finds it.
    notes: [(u32, u8); HELD],
    held: usize,
    /// Each wheel's step a sample and phase at its clock's 0, in 32-bit fractions of a turn, and
    /// its taper.
    dt: [u32; WHEELS],
    phase: [u32; WHEELS],
    taper: [f32; WHEELS],
    /// Each wheel's level from the drawbars and from the percussion at the last tick, and where it
    /// heads by the next.
    amp: [f32; WHEELS],
    amp_to: [f32; WHEELS],
    perc: [f32; WHEELS],
    perc_to: [f32; WHEELS],
    /// The wheels sounding this tick, `sounding` of them, and the keys.
    on: Sounding,
    sounding: usize,
    keys_sounding: usize,
    /// The percussion's envelope and its fall a sample.
    perc_env: f32,
    perc_fall: f32,
    /// The contact noise's level, its fall a sample, its noise and its band.
    click_env: f32,
    click_fall: f32,
    noise: Noise,
    band: Svf,
    /// The scanner: its line, its phase, its line's lowpass, and its mix and swing gliding to their
    /// settings.
    line: Ring,
    scan: f32,
    lp: f32,
    lp_g: f32,
    dry: f32,
    wet: f32,
    swing: f32,
    /// The preamp: its clip, and its gains into it and out, gliding.
    clip: Clip,
    drive_in: f32,
    drive_out: f32,
    gain: f32,
    /// A setting's glide a tick.
    glide: f32,
    /// Samples to run after its sound stops, so its line and filters empty.
    tail: u32,
    tail_len: u32,
    /// The mod wheel, 0 to 1.
    wheel: f32,
    /// This call's events, as they come.
    events: Vec<Event>,
}

impl Organ {
    fn with(sr: f32, mut line: Ring, mut events: Vec<Event>) -> Self {
        line.clear();
        events.clear();
        let closes = std::array::from_fn(|k| {
            std::array::from_fn(|c| {
                let u = (hash(k as u32, c as u32 + 0x0B3) >> 8) as f32 / (1u32 << 24) as f32;
                (u * CONTACTS_SPREAD * sr) as u32
            })
        });
        let to_u32 = |turns: f64| (turns.rem_euclid(1.0) * 4_294_967_296.0) as u64 as u32;
        Organ {
            sr,
            clock: 0,
            sub: 0,
            keys: [Key { held: 0, age: 0, contact: [0.0; 9], sounding: false }; 128],
            closes,
            notes: [(0, 0); HELD],
            held: 0,
            dt: std::array::from_fn(|w| to_u32(wheel_hz(w) / sr as f64)),
            phase: std::array::from_fn(|w| hash(w as u32, 0x4F52_4741)),
            taper: std::array::from_fn(|w| {
                let f = wheel_hz(w);
                let fade = ((0.45 * sr as f64 - f) / (0.05 * sr as f64)).clamp(0.0, 1.0);
                (fade / (1.0 + (f / TAPER_HZ).powi(2)).sqrt()) as f32
            }),
            amp: [0.0; WHEELS],
            amp_to: [0.0; WHEELS],
            perc: [0.0; WHEELS],
            perc_to: [0.0; WHEELS],
            on: Sounding {
                amp: [0.0; WHEELS],
                amp_step: [0.0; WHEELS],
                perc: [0.0; WHEELS],
                perc_step: [0.0; WHEELS],
                dt: [0; WHEELS],
                phase: [0; WHEELS],
            },
            sounding: 0,
            keys_sounding: 0,
            perc_env: 0.0,
            perc_fall: 1.0,
            click_env: 0.0,
            click_fall: (-T60 / (CLICK_TIME * sr)).exp(),
            noise: Noise::new(0xB3B3),
            band: Svf::bandpass(sr, 3000.0_f32.min(0.4 * sr), 0.7),
            line,
            scan: 0.0,
            lp: 0.0,
            lp_g: one_pole(SCANNER_CUT, sr),
            dry: f32::NAN,
            wet: 0.0,
            swing: 0.0,
            clip: Clip::default(),
            drive_in: 0.0,
            drive_out: 0.0,
            gain: 0.0,
            glide: (-(TICK as f32) / (GLIDE * sr)).exp(),
            tail: 0,
            tail_len: (0.012 * sr) as u32 + 64,
            wheel: 0.0,
            events,
        }
    }

    /// A note goes down: its key, folded into the organ's, held once more. The percussion starts
    /// only when no other key is held.
    fn down(&mut self, id: u32, pitch: f32) {
        if self.held >= HELD {
            return;
        }
        let mut k = pitch_of(pitch).round() as i32;
        while k < LOWEST {
            k += 12;
        }
        while k > HIGHEST {
            k -= 12;
        }
        if self.held == 0 {
            self.perc_env = 1.0;
        }
        let key = &mut self.keys[k as usize];
        if key.held == 0 {
            key.age = 0;
        }
        key.held = key.held.saturating_add(1);
        if !key.sounding {
            key.sounding = true;
            self.keys_sounding += 1;
        }
        self.notes[self.held] = (id, k as u8);
        self.held += 1;
    }

    /// A note comes up: its key held once less.
    fn up(&mut self, id: u32) {
        if let Some(i) = self.notes[..self.held].iter().position(|n| n.0 == id) {
            let k = self.notes[i].1 as usize;
            self.keys[k].held = self.keys[k].held.saturating_sub(1);
            self.held -= 1;
            self.notes[i] = self.notes[self.held];
        }
    }

    /// A control tick: each key's contacts move, each wheel's level is summed from them, and the
    /// scanner's and the preamp's settings move.
    fn tick(&mut self, at: &dyn Fn(usize) -> f32) {
        let sr = self.sr;
        let click = clampf(at(CLICK), 0.0, 1.0);
        let close = TICK as f32 / ((SOFT_CLOSE + (HARD_CLOSE - SOFT_CLOSE) * click) * sr);
        let open = TICK as f32 / (OPEN * sr);
        // The percussion's level: 0 off, 0.5 a B3's soft (6 dB down), 1 its normal. While it is on
        // the drawbars play up to 3 dB down (all 3 at normal, as a B3's do) and the 1′ is silent.
        let perc_level = clampf(at(PERCUSSION), 0.0, 1.0);
        let perc_on = perc_level > 0.0;
        let harmonic = if choice(at(HARMONIC), 1) == 0 { SECOND } else { THIRD };
        self.perc_fall = (-T60 / (PERC_TIME[choice(at(DECAY), 1)] * sr)).exp();
        let mut bars: [f32; 9] = std::array::from_fn(|b| bar_gain(at(BARS + b)));
        if perc_on {
            bars[ONE_FOOT] = 0.0;
            let down = (-0.5 * perc_level).exp2();
            bars.iter_mut().for_each(|g| *g *= down);
        }
        let leak = clampf(at(LEAK), 0.0, 1.0);
        // Each wheel lands where it was heading, and heads anew.
        self.amp = self.amp_to;
        self.perc = self.perc_to;
        self.amp_to = [0.0; WHEELS];
        self.perc_to = [0.0; WHEELS];
        for k in 0..128 {
            let key = &mut self.keys[k];
            if !key.sounding {
                continue;
            }
            let mut any = key.held > 0;
            for (c, (g, bar)) in key.contact.iter_mut().zip(bars).enumerate() {
                *g = if key.held > 0 && key.age >= self.closes[k][c] {
                    if *g == 0.0 && click > 0.0 {
                        // A contact closing: its burst of noise.
                        let level = if c == ONE_FOOT { bar.max(perc_level) } else { bar };
                        self.click_env += CLICK_LEVEL * click * level;
                    }
                    (*g + close).min(1.0)
                } else if key.held > 0 {
                    *g
                } else {
                    (*g - open).max(0.0)
                };
                any |= *g > 0.0;
            }
            key.age = key.age.saturating_add(TICK);
            key.sounding = any;
            if !any {
                self.keys_sounding -= 1;
            }
            let contact = key.contact;
            for c in 0..9 {
                let e = smooth(contact[c]) * bars[c];
                if e == 0.0 {
                    continue;
                }
                let w = wheel_of(k, c);
                self.amp_to[w] += e;
                if leak > 0.0 {
                    let l = e * leak;
                    if w >= 48 {
                        self.amp_to[w - 48] += l * LEAK_PARTNER;
                    }
                    if w + 48 < WHEELS {
                        self.amp_to[w + 48] += l * LEAK_PARTNER;
                    }
                    if w > 0 {
                        self.amp_to[w - 1] += l * LEAK_NEIGHBOUR;
                    }
                    if w + 1 < WHEELS {
                        self.amp_to[w + 1] += l * LEAK_NEIGHBOUR;
                    }
                }
            }
            if perc_level > 0.0 {
                let e = smooth(contact[ONE_FOOT]) * perc_level;
                if e > 0.0 {
                    self.perc_to[wheel_of(k, harmonic)] += e;
                }
            }
        }
        // The wheels that sound this tick, side by side, so each sample's sum runs straight through them.
        let mut n = 0;
        let step = 1.0 / TICK as f32;
        for w in 0..WHEELS {
            let g = UNIT * self.taper[w];
            self.amp_to[w] *= g;
            self.perc_to[w] *= g;
            if self.amp[w] != 0.0 || self.amp_to[w] != 0.0 || self.perc[w] != 0.0 || self.perc_to[w] != 0.0 {
                let o = &mut self.on;
                o.amp[n] = self.amp[w];
                o.amp_step[n] = (self.amp_to[w] - self.amp[w]) * step;
                o.perc[n] = self.perc[w];
                o.perc_step[n] = (self.perc_to[w] - self.perc[w]) * step;
                o.dt[n] = self.dt[w];
                o.phase[n] = self.phase[w];
                n += 1;
            }
        }
        self.sounding = n;
        // The scanner's mix and swing, the preamp and the level glide to their settings.
        let mode = choice(at(VIBRATO), 6);
        let (dry, wet, swing) = match mode {
            0 => (1.0, 0.0, 0.0),
            1..=3 => (0.0, 1.0, SWING[mode - 1]),
            _ => (0.5, 0.5, SWING[mode - 4]),
        };
        let g = (clampf(at(DRIVE), 0.0, 1.0) * DRIVE_DB / 20.0 * std::f32::consts::LN_10).exp();
        let targets = [dry, wet, swing, DRIVE_IN * g, 1.0 / (1.5 * DRIVE_IN * g.powf(0.7)), db_to_gain(clampf(at(LEVEL), -60.0, 12.0))];
        let first = self.dry.is_nan();
        let glide = self.glide;
        for (x, to) in [&mut self.dry, &mut self.wet, &mut self.swing, &mut self.drive_in, &mut self.drive_out, &mut self.gain]
            .into_iter()
            .zip(targets)
        {
            *x = if first { to } else { to + (*x - to) * glide };
            if (*x - to).abs() <= 1e-6 * (1.0 + to.abs()) {
                *x = to;
            }
        }
        self.lp = flush(self.lp);
    }

    /// Whether any key or its sound is still there.
    fn sounds(&self) -> bool {
        self.sounding > 0 || self.click_env > 0.0 || self.keys_sounding > 0
    }
}

impl Kernel for Organ {
    const INPUTS: usize = INPUTS;
    const OUTPUTS: usize = 2;
    const NOTES: &'static [usize] = &[NOTES];

    fn new(cfg: &Cfg) -> Self {
        let sr = cfg.sample_rate.max(1.0);
        let line = Ring::new((0.004 * sr) as usize + 8);
        Organ::with(sr, line, Vec::with_capacity(4096))
    }

    fn reset(&mut self, cfg: &Cfg) {
        let (line, events) = (std::mem::take(&mut self.line), std::mem::take(&mut self.events));
        *self = Organ::with(cfg.sample_rate.max(1.0), line, events);
    }

    fn process(&mut self, io: &mut Io) {
        self.events.clear();
        for e in io.events(NOTES) {
            if self.events.len() < self.events.capacity() {
                self.events.push(e);
            }
        }
        let (ins, [out, wheel_out]) = io.ports(std::array::from_fn::<_, { INPUTS - 1 }, _>(|p| (p + 1, 0)), [(0, 0), (1, 0)]);
        let mut next = 0;
        for i in 0..out.len() {
            let at = |p: usize| ins[p - 1][i];
            while next < self.events.len() && self.events[next].frame() <= i {
                match self.events[next] {
                    Event::On { id, pitch, .. } => self.down(id, pitch),
                    Event::Off { id, .. } => self.up(id),
                    // The mod wheel, on any channel.
                    Event::Midi { bytes: [status, 1, value], .. } if status & 0xF0 == 0xB0 => self.wheel = value.min(127) as f32 / 127.0,
                    _ => {}
                }
                next += 1;
            }
            wheel_out[i] = self.wheel;
            let sounds = self.sounds();
            if sounds {
                self.tail = self.tail_len;
            }
            if !(at(PLAYING) > 0.5 || sounds || self.tail > 0) {
                out[i] = 0.0;
                continue;
            }
            if self.sub == 0 {
                self.tick(&at);
            }
            self.sub = (self.sub + 1) % TICK;
            // The wheels, each at its phase on the organ's clock.
            let t = self.clock;
            self.clock = self.clock.wrapping_add(1);
            let mut x = 0.0;
            let perc = self.perc_env;
            let o = &mut self.on;
            for j in 0..self.sounding {
                o.amp[j] += o.amp_step[j];
                o.perc[j] += o.perc_step[j];
                x += (o.amp[j] + perc * o.perc[j]) * sine(o.phase[j].wrapping_add(o.dt[j].wrapping_mul(t)));
            }
            self.perc_env = if perc * self.perc_fall < END { 0.0 } else { perc * self.perc_fall };
            if self.click_env > 0.0 {
                x += self.click_env * self.band.tick(self.noise.next());
                self.click_env = if self.click_env * self.click_fall < END { 0.0 } else { self.click_env * self.click_fall };
            }
            // The scanner: a line swept back and forth, dulled, mixed with the sound for a chorus.
            self.line.push(x);
            self.scan += SCANNER_HZ / self.sr;
            if self.scan >= 1.0 {
                self.scan -= 1.0;
            }
            let mut y = self.dry * x;
            if self.wet > 0.0 {
                let p = self.scan;
                // A triangle's first three partials: smooth at its turns, as the scanner's sweep is.
                let tri =
                    (sin2pi(p) - sin2pi(3.0 * p) / 9.0 + sin2pi(5.0 * p) / 25.0) * (8.0 / (std::f32::consts::PI * std::f32::consts::PI));
                let d = (SCANNER_BASE + self.swing * 0.5 * (1.0 + tri)) * self.sr;
                let v = self.line.read(d.max(1.0));
                self.lp += self.lp_g * (v - self.lp);
                y += self.wet * self.lp;
            }
            // The preamp, and the level.
            out[i] = knee(self.clip.tick(self.drive_in * y) * self.drive_out) * self.gain;
            if !sounds && self.tail > 0 {
                self.tail -= 1;
                if self.tail == 0 {
                    self.lp = 0.0;
                    self.clip = Clip::default();
                }
            }
        }
    }

    fn active(&self) -> bool {
        self.sounds() || self.tail > 0
    }
}

export!(organ, Organ);
