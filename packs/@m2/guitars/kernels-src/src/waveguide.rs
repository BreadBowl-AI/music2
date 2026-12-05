//! `string`, the voice behind every sound of @m2/guitars: one plucked string as a digital waveguide
//! (Karplus–Strong grown up: Jaffe and Smith's extensions, Karjalainen and Välimäki's single delay
//! loop). Port order must match the pack's `m2pkg.toml`.
//!
//! The loop: a delay line the string's length; an allpass for the fraction of a sample (Thiran's
//! first order, its coefficient worked out at the note's own frequency, so the note is in tune to a
//! hundredth of a cent, not only at low notes); four allpasses for a stiff string's dispersion; and a
//! one-pole loss filter, which loses more the higher the frequency, set from two decay times (the
//! fundamental's and the highs'), so the highs die first and a low note rings longer than a high one.
//! The pluck goes in as a short pulse (its width and brightness follow velocity), through the pick
//! position's comb and the body's resonances (commuted synthesis: body.rs). A second string can ring
//! beside the first (a course), a pickup can listen at a point along it (a comb on what the string
//! plays), and a sitar's curved bridge, which the string lies on at the top of each swing, buzzes
//! (`buzz`).
//!
//! Its controls are read on its own clock, a tick every 16 samples from the note's start, and moved
//! to sample by sample, so its sound is the same however the host splits its blocks, and a bend
//! moves the string's length smoothly.

use std::f32::consts::TAU;

use m2_dsp::voice::{DcBlock, Glide, Noise, Ramp, Svf, TICK, clampf, flush, hash, hz, pitch_of, sin2pi, soft};
use m2_kernel::{Cfg, Io, Kernel, db_to_gain, export};

use crate::body::{BODIES, MODES, Mode, RADIATES_ALL, rings_for};

// Inputs, in manifest order.
pub const PITCH: usize = 0;
pub const GATE: usize = 1;
pub const VELOCITY: usize = 2;
pub const PLUCK: usize = 3;
pub const POSITION: usize = 4;
pub const BRIGHTNESS: usize = 5;
pub const DECAY: usize = 6;
pub const STIFFNESS: usize = 7;
pub const BODY: usize = 8;
pub const PICKUP: usize = 9;
pub const MUTE: usize = 10;
pub const COURSE: usize = 11;
pub const DETUNE: usize = 12;
pub const STRUM: usize = 13;
pub const BUZZ: usize = 14;
pub const SYMPATHETIC: usize = 15;
pub const RELEASE: usize = 16;
pub const VEL_AMOUNT: usize = 17;
pub const LEVEL: usize = 18;
pub const WHEEL: usize = 19;
pub const INPUTS: usize = 20;

/// The lowest note a string plays, in Hz (E0 is 20.6): its delay line is this long.
const LOWEST: f32 = 20.0;
/// The stiffness allpasses.
const DISPERSION: usize = 8;
/// Where a voice ends: once a whole period of its sound is under this (-100 dB), every sample is 0.
const END_LEVEL: f32 = 1e-5;
/// How long a note struck again on a ringing voice damps the old one first, in seconds.
const CHOKE: f32 = 0.003;
/// Middle C, in Hz: `decay` is how long it rings.
const MIDDLE_C: f32 = 261.625_58;
/// The pluck's level: a note at velocity 0.8 on the default string peaks near -10 dBFS; a pull's
/// step's and a slap's pulse's share of it.
const PLUCK_LEVEL: f32 = 0.5;
const STEP_LEVEL: f32 = 1.0;
const SLAP_LEVEL: f32 = 1.0;
/// The sound's level out.
const OUT: f32 = 1.0;
/// A sitar's bridge: the share of its swing, from the top, the string lies on it for, and how loud
/// its buzz is.
const BRIDGE: f32 = 0.75;
const BUZZ_LEVEL: f32 = 20.0;
/// Where the buzz's highs start, in Hz.
const BUZZ_HZ: f32 = 1_200.0;
/// The most a note starts late, so a chord's attacks don't stack, in seconds.
const LATE: f32 = 0.003;
/// The mod wheel's vibrato: its rate in Hz and its depth at full wheel, in semitones.
const VIBRATO_HZ: f32 = 5.5;
const VIBRATO: f32 = 1.0 / 3.0;
/// A course's second string's level: an octave string is thinner.
const OCTAVE_LEVEL: f32 = 1.0;
const UNISON_LEVEL: f32 = 0.85;
/// The sympathetic strings: how much of the string they take in, how loud they ring and for how long.
const SYMPATHY_IN: f32 = 0.04;
const SYMPATHY_OUT: f32 = 0.6;
const SYMPATHY_RING: f32 = 3.0;

// ---------------------------------------------------------------- the maths of the loop

/// The phase delay, in samples, of the allpass (a + z⁻¹) / (1 + a z⁻¹) at `w` radians a sample.
fn allpass_delay(a: f64, w: f64) -> f64 {
    let (s, c) = w.sin_cos();
    -((-s).atan2(a + c) - (-a * s).atan2(1.0 + a * c)) / w
}

/// The phase delay, in samples, of the loss filter g / (1 + p z⁻¹) at `w`.
fn loss_delay(p: f64, w: f64) -> f64 {
    let (s, c) = w.sin_cos();
    (-p * s).atan2(1.0 + p * c) / w
}

/// Thiran's first-order allpass coefficient for a phase delay of `d` samples at `w`: exact there.
fn thiran(d: f64, w: f64) -> f32 {
    ((w * (1.0 - d) * 0.5).sin() / (w * (1.0 + d) * 0.5).sin()) as f32
}

/// The loss filter g / (1 + p z⁻¹) whose gain is `g0` at `w0` and `g1` (no more than `g0`) at `w1`:
/// its gain g and pole p (−0.98 to 0, a lowpass). Its gain at DC, its most, stays under 1.
fn loss(g0: f64, g1: f64, w0: f64, w1: f64) -> (f64, f64) {
    let r = (g1 / g0).min(1.0);
    let (c0, c1) = (w0.cos(), w1.cos());
    let p = if r > 0.999_999 {
        0.0
    } else {
        // r² (1 + 2p cos w1 + p²) = 1 + 2p cos w0 + p²: the two roots multiply to 1; the one inside.
        let r2 = r * r;
        let (a, b) = (r2 - 1.0, 2.0 * (r2 * c1 - c0));
        let disc = (b * b - 4.0 * a * a).max(0.0).sqrt();
        let (p1, p2) = ((-b + disc) / (2.0 * a), (-b - disc) / (2.0 * a));
        (if p1.abs() < p2.abs() { p1 } else { p2 }).clamp(-0.98, 0.0)
    };
    let g = g0 * (1.0 + 2.0 * p * c0 + p * p).sqrt();
    (g.min(0.9999 * (1.0 + p)), p)
}

/// The partial a stiff string's stretch is met at: the highest harmonic under 4 kHz and a quarter
/// of the rate, from the 2nd to the 40th.
fn reference_partial(f: f64, sr: f64) -> f64 {
    ((4000f64.min(0.25 * sr) / f).floor()).clamp(2.0, 40.0)
}

/// The stiffness allpasses' coefficient for a string at `f` Hz with inharmonicity `b` (its loss
/// filter's pole `pole`): the one that puts its reference partial where a stiff string's is,
/// n f √(1 + B n²) / √(1 + B), found by halving; held where the loop has no more room.
fn stiffness(f: f64, b: f64, pole: f64, sr: f64) -> f32 {
    if b <= 0.0 {
        return 0.0;
    }
    let n = reference_partial(f, sr);
    let w0 = std::f64::consts::TAU * f / sr;
    let wt = w0 * n * ((1.0 + b * n * n) / (1.0 + b)).sqrt();
    let period = sr / f;
    let m = DISPERSION as f64;
    let miss = |a: f64| {
        wt * (period + m * (allpass_delay(a, wt) - allpass_delay(a, w0)) + loss_delay(pole, wt) - loss_delay(pole, w0))
            - std::f64::consts::TAU * n
    };
    // The loop needs two whole samples and a fraction besides the four.
    let room = |a: f64| period - 3.0 - m * allpass_delay(a, w0);
    let halve = |f: &dyn Fn(f64) -> f64, mut lo: f64, mut hi: f64| {
        for _ in 0..40 {
            let mid = 0.5 * (lo + hi);
            if f(mid) > 0.0 { hi = mid } else { lo = mid }
        }
        hi
    };
    // The furthest the coefficient may go, toward -1.
    let floor = if room(-0.95) >= 0.0 { -0.95 } else { -halve(&|a| -room(-a), 0.0, 0.95) };
    if miss(floor) > 0.0 { floor as f32 } else { halve(&miss, floor, 0.0) as f32 }
}

// ---------------------------------------------------------------- one string

/// One string's loop.
struct Wave {
    buf: Vec<f32>,
    mask: usize,
    /// How many samples it has written: the next goes at `at & mask`.
    at: usize,
    /// The whole samples of the delay, and the fraction the allpass gives at the note.
    len: usize,
    frac: f32,
    /// The fraction's allpass: its coefficient and its last output.
    eta: Ramp,
    last: f32,
    /// The stiffness allpasses' coefficient (0: none), and each one's last input and output.
    stiff: f32,
    sx: [f32; DISPERSION],
    sy: [f32; DISPERSION],
    /// The loss filter, y = gain·x − pole·y₁, and its last output.
    gain: Ramp,
    pole: Ramp,
    ly: f32,
    /// The string's period, in samples.
    period: Ramp,
}

impl Wave {
    fn new(len: usize) -> Self {
        let size = len.next_power_of_two();
        Wave {
            buf: vec![0.0; size],
            mask: size - 1,
            at: 0,
            len: 2,
            frac: 1.0,
            eta: Ramp::default(),
            last: 0.0,
            stiff: 0.0,
            sx: [0.0; DISPERSION],
            sy: [0.0; DISPERSION],
            gain: Ramp::default(),
            pole: Ramp::default(),
            ly: 0.0,
            period: Ramp::default(),
        }
    }

    /// Silent, as born, its line cleared in place.
    fn clear(&mut self) {
        self.buf.fill(0.0);
        self.at = 0;
        (self.len, self.frac, self.last, self.ly, self.stiff) = (2, 1.0, 0.0, 0.0, 0.0);
        (self.sx, self.sy) = ([0.0; DISPERSION], [0.0; DISPERSION]);
        (self.eta, self.gain, self.pole, self.period) = (Ramp::default(), Ramp::default(), Ramp::default(), Ramp::default());
    }

    /// Set for `f` Hz (at `sr`), its gain per period `g0` at the note and `g1` at `f1`: the loss
    /// filter, then the whole samples and the fraction that make the loop's delay at the note one
    /// period, the loss filter's and the stiffness's delay there taken in.
    fn tune(&mut self, f: f32, sr: f32, g0: f32, g1: f32, f1: f32, jump: bool) {
        let (f, sr) = (f as f64, sr as f64);
        let w0 = std::f64::consts::TAU * f / sr;
        let w1 = std::f64::consts::TAU * (f1 as f64).max(1.5 * f).min(0.45 * sr) / sr;
        let (gain, pole) = loss(g0 as f64, g1 as f64, w0, w1);
        let period = sr / f;
        let stiff = if self.stiff != 0.0 { DISPERSION as f64 * allpass_delay(self.stiff as f64, w0) } else { 0.0 };
        let rest = period - loss_delay(pole, w0) - stiff;
        // The whole samples stay while the fraction is between 0.4 and 2.2, so a bend moves them
        // seldom; set again, the fraction lands near 1.5, and the allpass carries on from the delay
        // it had, counted from the new whole.
        let most = (self.mask - 4) as f64;
        let mut d = rest - self.len as f64;
        if jump || !(0.4..=2.2).contains(&d) {
            let len = (rest - 1.5).round().clamp(2.0, most);
            if !jump {
                let carried = self.frac as f64 + self.len as f64 - len;
                self.eta.value = thiran(carried.clamp(0.1, 4.0), w0);
            }
            self.len = len as usize;
            d = rest - len;
        }
        let d = d.clamp(0.1, 4.0);
        self.frac = d as f32;
        self.eta.to(thiran(d, w0), jump);
        self.gain.to(gain as f32, jump);
        self.pole.to(pole as f32, jump);
        self.period.to(period as f32, jump);
    }

    /// Stay where the last tick set it: each ramp has landed, and stops.
    fn hold(&mut self) {
        for r in [&mut self.eta, &mut self.gain, &mut self.pole, &mut self.period] {
            r.to(r.value, false);
        }
    }

    /// The sample written `back` samples ago (1: the last), between samples in a straight line.
    fn read(&self, back: f32) -> f32 {
        let back = clampf(back, 1.0, self.mask as f32 - 2.0);
        let i = back as usize;
        let t = back - i as f32;
        let a = self.buf[self.at.wrapping_sub(i) & self.mask];
        let b = self.buf[self.at.wrapping_sub(i + 1) & self.mask];
        a + t * (b - a)
    }

    /// One sample round the loop, with `e` coming in; `hold` (1 but in a choke) scales what comes
    /// round. Returns what it writes.
    fn tick(&mut self, e: f32, hold: f32) -> f32 {
        let m = self.mask;
        let a = self.buf[self.at.wrapping_sub(self.len) & m];
        let b = self.buf[self.at.wrapping_sub(self.len + 1) & m];
        let eta = self.eta.next();
        let mut x = eta * (a - self.last) + b;
        self.last = x;
        if self.stiff != 0.0 {
            for k in 0..DISPERSION {
                let y = self.stiff * (x - self.sy[k]) + self.sx[k];
                self.sx[k] = x;
                self.sy[k] = y;
                x = y;
            }
        }
        let y = self.gain.next() * x - self.pole.next() * self.ly;
        self.ly = y;
        self.period.next();
        let out = y * hold + e;
        self.buf[self.at & m] = out;
        self.at = self.at.wrapping_add(1);
        out
    }

    /// Zero any state far below hearing (once a tick).
    fn flush(&mut self) {
        self.last = flush(self.last);
        self.ly = flush(self.ly);
        self.sx = self.sx.map(flush);
        self.sy = self.sy.map(flush);
    }
}

/// A sympathetic string: a loop with nothing plucking it but the string beside it.
struct Sympathy {
    line: Wave,
    /// Its period in samples, and its gain each time round.
    delay: Ramp,
    gain: f32,
}

impl Sympathy {
    fn tick(&mut self, x: f32) -> f32 {
        let d = self.delay.next();
        let back = self.line.read(d);
        // A gentle lowpass in its loop, so its highs die first.
        let y = x + self.gain * (0.7 * back + 0.3 * self.line.ly);
        self.line.ly = back;
        self.line.buf[self.line.at & self.line.mask] = y;
        self.line.at = self.line.at.wrapping_add(1);
        y
    }
}

// ---------------------------------------------------------------- the pluck

/// What plucks the string, as the force it puts on the bridge: a finger or a pick pulls the string
/// aside and lets go, a step (its rise as long as the finger or the pick is wide), which the pick
/// position's comb then makes the rectangle a plucked string's bridge feels, its harmonics falling
/// as 1/n; a slap strikes it, a pulse, its harmonics level. Then a pick's click, a slap's snap,
/// and a lowpass, brighter the harder it is played.
#[derive(Clone, Copy, Default)]
struct Pluck {
    /// Samples before it starts.
    wait: u32,
    /// Samples since it started.
    t: u32,
    /// The pulse: its width in samples and its height.
    width: f32,
    height: f32,
    /// A pull's step: the pulse added up, each sample keeping `keep` of what it had (it lets go of
    /// it over a few periods, so no DC is left).
    step: f32,
    keep: f32,
    /// A pick's click and a slap's snap: their levels, falling each sample by `fade`.
    click: f32,
    snap: f32,
    fade: f32,
    snap_at: u32,
    /// The lowpass: its coefficient and its two stages.
    lp: f32,
    s: [f32; 2],
    /// The last noise, for the snap's highpass.
    last: f32,
}

impl Pluck {
    fn next(&mut self, noise: &mut Noise) -> f32 {
        if self.wait > 0 {
            self.wait -= 1;
            return 0.0;
        }
        let t = self.t as f32;
        self.t = self.t.saturating_add(1);
        let mut x = 0.0;
        if t < self.width {
            // A raised cosine, 0 to its height and back.
            x = self.height * 0.5 * (1.0 - sin2pi(t / self.width + 0.25));
        }
        if self.keep > 0.0 {
            self.step = flush(self.step * self.keep + x);
            x = self.step;
        }
        if self.click != 0.0 || self.snap != 0.0 {
            let n = noise.next();
            x += self.click * n;
            self.click = flush(self.click * self.fade);
            if self.t > self.snap_at {
                x += self.snap * (n - self.last);
                self.snap = flush(self.snap * self.fade);
            }
            self.last = n;
        }
        for s in &mut self.s {
            *s += self.lp * (x - *s);
            x = *s;
        }
        x
    }
}

// ---------------------------------------------------------------- the voice

/// Inputs: pitch, gate, velocity, then the patch (see the manifest). Output: mono.
pub struct GuitarString {
    sr: f32,
    gate: bool,
    /// Whether it sounds: from a pluck until a period of its sound is under -100 dB.
    sounding: bool,
    clock: u32,
    jump: bool,
    /// Samples since the note started.
    since: u32,
    /// What the note started with: its pluck, body and course.
    pluck_kind: u32,
    body: usize,
    course: u32,
    velocity: f32,
    waves: [Wave; 2],
    sympathy: [Sympathy; 2],
    /// The second string's frequency against the first's, its level, and how late it is plucked.
    ratio: f32,
    second: f32,
    strum: f32,
    /// The pluck, its noise, the body's modes and how much of the pluck it lets straight through.
    pluck: Pluck,
    noise: Noise,
    modes: [Mode; MODES],
    direct: f32,
    /// The body's radiation: how much the highs rise (0: none), its lowpass's coefficient and state,
    /// and the pluck's last sample.
    radiate: f32,
    rise_g: f32,
    rise: f32,
    last_x: f32,
    /// What the body made of the pluck, for the pick position's comb and the second string.
    ex: Wave,
    /// Samples left to run the pluck and the body.
    exciting: u32,
    /// The pick position, the pickup (0: a piezo), the pickup's own resonance.
    position: Ramp,
    pickup: Ramp,
    coil: Svf,
    electric: bool,
    /// The buzz (the knob, and a slap's moment of fret buzz): its level, the swing it listens to
    /// (a peak that falls slowly), its highpass's two stages; and the sympathetic strings' share.
    buzz: Ramp,
    swing: f32,
    swing_fall: f32,
    buzz_hp: [f32; 2],
    buzz_g: f32,
    sympathetic: Ramp,
    /// The damper's fade: where it is, and how much it falls each sample.
    fade: f32,
    fade_step: f32,
    /// The sympathetic strings' input's highpass (so no DC gathers in them).
    sym_low: f32,
    sym_g: f32,
    /// The mute and the damper, smoothed on the tick clock, and where they are.
    mute: Glide,
    damp: Glide,
    mute_now: f32,
    damp_now: f32,
    level: Glide,
    out: Ramp,
    dc: DcBlock,
    dc_pole: f32,
    /// Samples left of a choke, and whether a pluck waits for its end.
    choke: u32,
    choke_len: u32,
    /// The loudest sample of each tick, the last of them in a ring, and this tick's so far.
    peaks: Vec<f32>,
    peak_at: usize,
    tick_peak: f32,
    /// The last tick's settings, so a tick that changes nothing works nothing out again.
    tuned: [f32; 8],
}

impl GuitarString {
    /// Pluck the string (from silence): what the note is, read once, and the pluck set going.
    fn strike(&mut self, at: &dyn Fn(usize) -> f32) {
        let sr = self.sr;
        self.sounding = true;
        self.jump = true;
        (self.fade, self.fade_step, self.sym_low) = (1.0, 1.0, 0.0);
        self.clock = 0;
        self.since = 0;
        self.pluck_kind = clampf(at(PLUCK), 0.0, 2.0) as u32;
        self.body = clampf(at(BODY), 0.0, (BODIES.len() - 1) as f32) as usize;
        self.course = clampf(at(COURSE), 0.0, 2.0) as u32;
        self.velocity = clampf(at(VELOCITY), 0.0, 1.0);
        let cents = clampf(at(DETUNE), 0.0, 50.0);
        (self.ratio, self.second) = match self.course {
            1 => (2.0 * (cents / 1200.0).exp2(), OCTAVE_LEVEL),
            2 => ((cents / 1200.0).exp2(), UNISON_LEVEL),
            _ => (1.0, 0.0),
        };
        self.strum = if self.course == 0 { 0.0 } else { clampf(at(STRUM), 0.0, 0.03) * sr };
        let body = &BODIES[self.body];
        self.electric = self.body == 0;
        self.direct = body.direct;
        // A difference over a sample is 2π f / sr of the sound at f: so many of them reach 1 at the
        // radiation's start.
        // The rise starts at `radiates` and ends at 3 kHz, at most 16 dB up.
        let start = body.radiates.max(RADIATES_ALL / 6.0);
        self.radiate = if body.radiates > 0.0 { sr / (TAU * start) } else { 0.0 };
        (self.rise, self.last_x) = (0.0, 0.0);
        for (k, m) in self.modes.iter_mut().enumerate() {
            *m = body.modes.get(k).map_or(Mode::default(), |&(f, q, g)| Mode::new(f, q, g, sr));
        }
        let f = self.frequency(at);
        // The stiffness, from the loss filter the note starts with.
        let b = 0.0004 * clampf(at(STIFFNESS), 0.0, 1.0) as f64;
        (self.mute_now, self.damp_now) = (clampf(at(MUTE), 0.0, 1.0), 0.0);
        let (g0, g1, f1, _) = self.losses(at, f);
        let w0 = std::f64::consts::TAU * f as f64 / sr as f64;
        let w1 = std::f64::consts::TAU * (f1 as f64).max(1.5 * f as f64).min(0.45 * sr as f64) / sr as f64;
        let (_, pole) = loss(g0 as f64, g1 as f64, w0, w1);
        self.waves[0].stiff = stiffness(f as f64, b, pole, sr as f64);
        self.waves[1].stiff = if self.course == 0 { 0.0 } else { stiffness((f * self.ratio) as f64, b, pole, sr as f64) };
        // The pluck: its width falls and its brightness rises with velocity.
        let v = self.velocity;
        let bright = clampf(at(BRIGHTNESS), 0.0, 1.0);
        let (width_ms, base_hz, click, snap) = match self.pluck_kind {
            // A fingertip lets go of the string in a few tenths of a millisecond (its flesh rounds the
            // string's corner, which the lowpass stands for): a wider, slower rise left a nylon
            // string's attack with nothing above 2 kHz, 50 dB under its fundamental.
            0 => (0.9 - 0.6 * v, 3_500.0, 0.0, 0.0),
            1 => (0.8 - 0.7 * v, 7_000.0, 0.12 * v, 0.0),
            _ => (2.2 - 1.2 * v, 3_000.0, 0.0, 0.6 * v),
        };
        let period = sr / f;
        let width = (width_ms * 0.001 * sr).min(0.45 * period).max(1.0);
        let loud = if v <= 0.0 { 0.0 } else { v.powf(2.0 * clampf(at(VEL_AMOUNT), 0.0, 1.0)) };
        let level = PLUCK_LEVEL * loud * (MIDDLE_C / f).powf(0.15);
        // A pull: a pulse of area 1 (its height 2 / width), added up into a step of the level. A
        // strike (a slap): a narrow pulse stands higher, though not so high as to give as much.
        let (height, keep) = if self.pluck_kind == 2 {
            (SLAP_LEVEL * level / (1000.0 * width / sr).sqrt(), 0.0)
        } else {
            (STEP_LEVEL * level * 2.0 / width, (-1.0 / (2.0 * period)).exp())
        };
        let fc = clampf(base_hz * (2.0 * (bright - 0.5)).exp2() * (4.0 * (v - 0.6)).exp2(), 60.0, 0.45 * sr);
        // The pick position changes the tone, not the loudness: the comb's loss, weighed over the
        // note's harmonics as the pluck gives them, is given back against a pluck at 0.2.
        let position = clampf(at(POSITION), 0.02, 0.5);
        let height = height
            * (comb_weight(0.2, f, fc, self.pluck_kind != 2, sr) / comb_weight(position, f, fc, self.pluck_kind != 2, sr)).clamp(0.5, 4.0);
        // A chord's notes struck together don't land on one sample: each starts up to 3 ms late, by
        // its pitch, the same every time, as a hand's never do, so their attacks don't stack.
        let late = (hash((pitch_of(at(PITCH)) * 16.0) as i32 as u32, 11) >> 8) as f32 / (1u32 << 24) as f32 * LATE * sr;
        // A burst of noise longer than a period piles up round the loop: a high note gets less.
        let burst = if self.pluck_kind == 2 { 0.004 } else { 0.0005 } * sr;
        let pile = (period / burst).min(1.0).sqrt();
        self.pluck = Pluck {
            wait: late as u32,
            t: 0,
            width,
            height,
            step: 0.0,
            keep,
            click: click * loud * pile,
            snap: snap * loud * pile,
            fade: (-1.0 / burst).exp(),
            snap_at: (0.001 * sr) as u32,
            lp: 1.0 - (-TAU * fc / sr).exp(),
            s: [0.0; 2],
            last: 0.0,
        };
        self.noise = Noise::new(hash(f.to_bits(), self.velocity.to_bits()));
        self.exciting = ((rings_for(body) + 0.03) * sr + self.strum + period + late) as u32;
        if self.electric {
            self.coil = Svf::lowpass(sr, 4_500.0f32.min(0.4 * sr), 1.6);
        }
    }

    /// The note's frequency now, with the wheel's vibrato, kept where the loop can play it.
    fn frequency(&self, at: &dyn Fn(usize) -> f32) -> f32 {
        let wheel = clampf(at(WHEEL), 0.0, 1.0);
        let vib = if wheel > 0.0 { VIBRATO * wheel * sin2pi(VIBRATO_HZ * self.since as f32 / self.sr) } else { 0.0 };
        clampf(hz(pitch_of(at(PITCH)) + vib), LOWEST, self.sr / 8.0)
    }

    /// The gain each period at `f` and at the highs (and where the highs are), and the damper's fade
    /// each sample: from `decay` (how
    /// long middle C rings, a lower note longer), the brightness, the mute and the damper.
    fn losses(&self, at: &dyn Fn(usize) -> f32, f: f32) -> (f32, f32, f32, f32) {
        let (mute, damp) = (self.mute_now, self.damp_now);
        let ring = clampf(at(DECAY), 0.05, 30.0) * (MIDDLE_C / f).sqrt() * (1.0 - 0.95 * mute);
        let bright = clampf(at(BRIGHTNESS), 0.0, 1.0);
        let mut highs = (0.04 + 0.5 * bright * bright) * (1.0 - 0.8 * mute);
        // A slap's frets keep its highs for a moment.
        if self.pluck_kind == 2 {
            highs = (highs * (1.0 + 8.0 * (-(self.since as f32) / (0.05 * self.sr)).exp())).min(1.0);
        }
        // The damper: down to the release, the highs faster, over its glide. The loop damps no
        // faster than over three periods, which it does a period at a time, in steps; the rest of a
        // shorter release is a fade, smooth sample by sample.
        let release = clampf(at(RELEASE), 0.005, 5.0).min(ring);
        let looped = release.max(3.0 / f).min(ring);
        let ring = (ring.ln() + damp * (looped.ln() - ring.ln())).exp().max(0.004);
        let highs = highs + damp * (0.3 - highs).min(0.0);
        let per = |t: f32| (10f32.powf(-3.0 / (t * f))).min(0.999_99);
        let fade = damp * (6.907_755 / release - 6.907_755 / looped).max(0.0);
        (per(ring), per(ring * highs), (2.0 * f).max(2_000.0), (-fade / self.sr).exp())
    }

    /// The control clock: every 16 samples from the note's start, the string set for the note as
    /// it is now.
    fn tick(&mut self, at: &dyn Fn(usize) -> f32) {
        let sr = self.sr;
        let jump = std::mem::take(&mut self.jump);
        if jump {
            self.mute = Glide::new(0.01, sr / TICK as f32);
            self.damp = Glide::new(0.004, sr / TICK as f32);
            self.level = Glide::new(0.01, sr / TICK as f32);
        }
        self.mute_now = self.mute.next(clampf(at(MUTE), 0.0, 1.0));
        self.damp_now = self.damp.next(if self.gate { 0.0 } else { 1.0 });
        let f = self.frequency(at);
        let knobs = [
            f,
            self.mute_now,
            self.damp_now,
            at(DECAY),
            at(BRIGHTNESS),
            at(RELEASE),
            if self.pluck_kind == 2 { self.since as f32 } else { 0.0 },
            0.0,
        ];
        if jump || knobs != self.tuned {
            self.tuned = knobs;
            let (g0, g1, f1, fade) = self.losses(at, f);
            self.fade_step = fade;
            self.waves[0].tune(f, sr, g0, g1, f1, jump);
            if self.course != 0 {
                let f2 = (f * self.ratio).min(sr / 8.0);
                let (g0, g1, f1, _) = self.losses(at, f2);
                self.waves[1].tune(f2, sr, g0, g1, f1, jump);
            }
        } else {
            for w in &mut self.waves {
                w.hold();
            }
        }
        self.since = self.since.saturating_add(TICK);
        for w in &mut self.waves {
            w.flush();
        }
        self.dc.flush();
        self.sym_low = flush(self.sym_low);
        self.position.to(clampf(at(POSITION), 0.02, 0.5), jump);
        self.pickup.to(if self.electric { clampf(at(PICKUP), 0.0, 0.5) } else { 0.0 }, jump);
        // The buzz: the knob, and a slap's fret buzz as it starts.
        let snap = if self.pluck_kind == 2 { 0.7 * (-(self.since as f32) / (0.06 * sr)).exp() } else { 0.0 };
        // Above 800 Hz a note's buzz would fold back past Nyquist: it fades out by 1.6 kHz.
        let high = clampf((1_600.0 - f) / 800.0, 0.0, 1.0);
        self.buzz.to(BUZZ_LEVEL * (clampf(at(BUZZ), 0.0, 1.0) + snap) * high, jump);
        self.buzz_hp = self.buzz_hp.map(flush);
        let sym = clampf(at(SYMPATHETIC), 0.0, 1.0);
        self.sympathetic.to(sym, jump);
        if sym > 0.0 || self.sympathetic.value > 0.0 {
            // An octave a little sharp and a fifth above it a little flat, so they shimmer.
            for (s, r) in self.sympathy.iter_mut().zip([2.0 * (2.0f32 / 1200.0).exp2(), 1.5 * (-3.0f32 / 1200.0).exp2()]) {
                let fs = (f * r).min(sr / 8.0);
                s.delay.to(sr / fs - 0.43, jump);
                s.gain = 10f32.powf(-3.0 / (SYMPATHY_RING * fs));
                s.line.flush();
            }
        }
        let level = self.level.next(clampf(at(LEVEL), -60.0, 12.0));
        self.out.to(OUT * db_to_gain(level), jump);
    }

    /// Whether a period of its sound has gone by under -100 dB: then it is done.
    fn quiet(&mut self) -> bool {
        let ring = self.peaks.len();
        self.peaks[self.peak_at] = std::mem::take(&mut self.tick_peak);
        self.peak_at = (self.peak_at + 1) % ring;
        if self.exciting > 0 || self.choke > 0 || self.peaks[(self.peak_at + ring - 1) % ring] >= END_LEVEL {
            return false;
        }
        let longest = self.waves[0].period.value.max(if self.course != 0 { self.waves[1].period.value } else { 0.0 });
        let ticks = ((longest / TICK as f32) as usize + 2).min(ring);
        (1..=ticks).all(|k| self.peaks[(self.peak_at + ring - k) % ring] < END_LEVEL)
    }

    /// Back to silence, every line cleared in place.
    fn silence(&mut self) {
        self.sounding = false;
        for w in &mut self.waves {
            w.clear();
        }
        self.ex.clear();
        for s in &mut self.sympathy {
            s.line.clear();
            s.delay = Ramp::default();
        }
        self.modes = [Mode::default(); MODES];
        self.dc = DcBlock::default();
        self.coil = Svf::lowpass(self.sr, 1_000.0, 0.7);
        self.peaks.fill(0.0);
        self.tick_peak = 0.0;
        self.exciting = 0;
        self.pluck = Pluck::default();
        self.buzz = Ramp::default();
        (self.swing, self.buzz_hp) = (0.0, [0.0; 2]);
        self.sympathetic = Ramp::default();
        self.position = Ramp::default();
        self.pickup = Ramp::default();
        self.out = Ramp::default();
    }
}

impl Kernel for GuitarString {
    const INPUTS: usize = INPUTS;
    const OUTPUTS: usize = 1;

    fn new(cfg: &Cfg) -> Self {
        let sr = cfg.sample_rate.max(1.0);
        let len = (sr / LOWEST) as usize + 8;
        let ex = (sr * (0.5 / LOWEST + 0.045)) as usize + 8;
        GuitarString {
            sr,
            gate: false,
            sounding: false,
            clock: 0,
            jump: true,
            since: 0,
            pluck_kind: 1,
            body: 1,
            course: 0,
            velocity: 0.0,
            waves: [Wave::new(len), Wave::new(len)],
            sympathy: std::array::from_fn(|_| Sympathy { line: Wave::new(len / 2), delay: Ramp::default(), gain: 0.0 }),
            ratio: 1.0,
            second: 0.0,
            strum: 0.0,
            pluck: Pluck::default(),
            noise: Noise::new(1),
            modes: [Mode::default(); MODES],
            direct: 1.0,
            radiate: 0.0,
            rise_g: 1.0 - (-TAU * RADIATES_ALL / sr).exp(),
            rise: 0.0,
            last_x: 0.0,
            ex: Wave::new(ex),
            exciting: 0,
            position: Ramp::default(),
            pickup: Ramp::default(),
            coil: Svf::lowpass(sr, 1_000.0, 0.7),
            electric: false,
            buzz: Ramp::default(),
            sympathetic: Ramp::default(),
            mute: Glide::new(0.01, sr / TICK as f32),
            damp: Glide::new(0.004, sr / TICK as f32),
            level: Glide::new(0.01, sr / TICK as f32),
            mute_now: 0.0,
            damp_now: 0.0,
            swing: 0.0,
            swing_fall: (-1.0 / (0.05 * sr)).exp(),
            buzz_hp: [0.0; 2],
            buzz_g: 1.0 - (-TAU * BUZZ_HZ / sr).exp(),
            fade: 1.0,
            fade_step: 1.0,
            sym_low: 0.0,
            sym_g: 1.0 - (-TAU * 100.0 / sr).exp(),
            out: Ramp::default(),
            dc: DcBlock::default(),
            dc_pole: DcBlock::pole(sr),
            choke: 0,
            choke_len: ((CHOKE * sr) as u32).max(1),
            peaks: vec![0.0; ((sr / LOWEST) as usize / TICK as usize + 4).next_power_of_two()],
            peak_at: 0,
            tick_peak: 0.0,
            tuned: [f32::NAN; 8],
        }
    }

    /// As `new` leaves it, its lines cleared in place: a reset takes no memory.
    fn reset(&mut self, _: &Cfg) {
        self.silence();
        self.gate = false;
        self.clock = 0;
        self.jump = true;
        self.since = 0;
        self.choke = 0;
        self.peak_at = 0;
        self.velocity = 0.0;
        self.tuned = [f32::NAN; 8];
        self.noise = Noise::new(1);
        let sr = self.sr;
        self.mute = Glide::new(0.01, sr / TICK as f32);
        self.damp = Glide::new(0.004, sr / TICK as f32);
        self.level = Glide::new(0.01, sr / TICK as f32);
        (self.mute_now, self.damp_now) = (0.0, 0.0);
    }

    fn process(&mut self, io: &mut Io) {
        let (ins, [out]) = io.ports(std::array::from_fn::<_, INPUTS, _>(|p| (p, 0)), [(0, 0)]);
        for i in 0..out.len() {
            let at = |p: usize| ins[p][i];
            let gate = at(GATE) > 0.5;
            if gate != self.gate {
                self.gate = gate;
                if !gate {
                    // The hand that damps the string stills the body too: the pluck is over.
                    self.exciting = 0;
                }
                if gate {
                    if self.sounding {
                        // A note struck again: the old one damped over a choke, then the pluck.
                        self.choke = self.choke_len;
                    } else {
                        self.strike(&at);
                    }
                }
            }
            if !self.sounding {
                out[i] = 0.0;
                continue;
            }
            if self.clock == 0 {
                if self.quiet() {
                    self.silence();
                    out[i] = 0.0;
                    continue;
                }
                self.tick(&at);
            }
            self.clock = (self.clock + 1) % TICK;
            let hold = if self.choke > 0 {
                self.choke -= 1;
                self.choke as f32 / self.choke_len as f32
            } else {
                1.0
            };
            let position = self.position.next();
            let (mut e1, mut e2) = (0.0, 0.0);
            if self.exciting > 0 {
                self.exciting -= 1;
                let x = self.pluck.next(&mut self.noise);
                let mut b = if self.radiate > 0.0 {
                    // The top's own radiation, rising 6 dB an octave from where it starts to about
                    // 3 kHz (16 dB at most), level from there.
                    self.rise += self.rise_g * ((x - self.last_x) - self.rise);
                    self.last_x = x;
                    self.direct * (x + self.radiate * self.rise)
                } else {
                    self.direct * x
                };
                for m in &mut self.modes {
                    b += m.tick(x);
                }
                self.ex.buf[self.ex.at & self.ex.mask] = b;
                self.ex.at = self.ex.at.wrapping_add(1);
                e1 = b - self.ex.read(1.0 + position * self.waves[0].period.value);
                if self.course != 0 {
                    e2 = self.ex.read(1.0 + self.strum) - self.ex.read(1.0 + self.strum + position * self.waves[1].period.value);
                }
            }
            let pickup = self.pickup.next();
            let w = &mut self.waves[0];
            let y1 = w.tick(e1, hold);
            let heard = |w: &Wave, y: f32| if pickup > 0.0 { (y - w.read(1.0 + pickup * w.period.value)) * coil_gain(pickup) } else { y };
            let mut o = heard(&self.waves[0], y1);
            if self.course != 0 {
                let y2 = self.waves[1].tick(e2, hold);
                o += self.second * heard(&self.waves[1], y2);
            }
            let buzz = self.buzz.next();
            if buzz > 0.0 {
                // The bridge: at the top of each swing the string lies on it, and that part of its
                // swing, cut off, rings out bright: a rectifier on the string, its highs added.
                self.swing = (self.swing * self.swing_fall).max(y1.abs());
                // Its edge rounded (a twentieth of the swing), so it folds less back past Nyquist.
                let (over, round) = (y1 - BRIDGE * self.swing, 0.05 * self.swing);
                let mut z = 0.5 * (over + (over * over + round * round).sqrt()) - 0.5 * round;
                for s in &mut self.buzz_hp {
                    *s += self.buzz_g * (z - *s);
                    z -= *s;
                }
                // Never louder than the swing itself.
                if self.swing > 0.0 {
                    o += self.swing * soft(buzz * z / self.swing);
                }
            }
            if self.electric && pickup > 0.0 {
                o = self.coil.tick(o);
            }
            // The damper's fade after the DC blocker, so it fades the blocker's own tail too.
            self.fade *= self.fade_step;
            let mut o = self.dc.tick(o, self.dc_pole) * self.fade;
            let sym = self.sympathetic.next();
            if sym > 0.0 {
                self.sym_low += self.sym_g * (y1 - self.sym_low);
                let x = SYMPATHY_IN * (y1 - self.sym_low) * hold;
                for s in &mut self.sympathy {
                    o += sym * SYMPATHY_OUT * s.tick(x);
                }
            }
            let o = o * self.out.next();
            out[i] = o;
            self.tick_peak = self.tick_peak.max(o.abs());
            if self.choke == 0 && hold < 1.0 {
                // The choke is over: the old note is gone, and the new one is plucked.
                self.silence();
                self.strike(&at);
            }
        }
    }

    fn active(&self) -> bool {
        self.sounding
    }
}

/// How much of a note at `f` a pluck at `position` gives, the pick position's comb weighed over its
/// harmonics (to the 32nd, under 0.45 of the rate) as a pull or a strike gives them, through the
/// pluck's two-pole lowpass at `fc`.
fn comb_weight(position: f32, f: f32, fc: f32, pull: bool, sr: f32) -> f32 {
    let mut sum = 0.0;
    for k in 1..=32 {
        let fk = k as f32 * f;
        if fk > 0.45 * sr {
            break;
        }
        let comb = 2.0 * (std::f32::consts::PI * k as f32 * position).sin();
        let lp = 1.0 / (1.0 + (fk / fc) * (fk / fc));
        // A pull's harmonics fall as 1/n, and a low one rings longer, so it counts for more of how
        // loud the note is: as 1/n³ in power, a strike's as 1/n.
        sum += comb * comb * lp * lp / if pull { (k * k * k) as f32 } else { k as f32 };
    }
    sum.sqrt().max(1e-6)
}

/// A pickup's comb, turned up so a pickup near the bridge is about as loud as one near the neck.
fn coil_gain(pickup: f32) -> f32 {
    1.0 / (2.0 * (3.0 * std::f32::consts::PI * pickup).min(std::f32::consts::FRAC_PI_2).sin()).max(0.3)
}

export!(string, GuitarString);
