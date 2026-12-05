//! `rotary`, the rotating speaker (PACK-37), as a Leslie 122 cabinet: its input summed to one, its
//! tube amp (where an organ's grit comes from: driven, it overloads in the bass first, and its products
//! go on through the crossover and turn with the rotors), split at 800 Hz, the highs into a horn and
//! the lows into a drum, each turning, each coloured by its part of the cabinet.
//! Two mics, `spread` apart, hear each: the horn through a delay that swings with its turn (the
//! Doppler shift), its mouth a beam that is loud and bright as it faces the mic, duller to the side,
//! with a small lobe behind, and a reflection of it off the cabinet that swings the other way; its
//! driver passes little above 4 kHz. The drum through its own swing, its level rising and falling
//! less. Port order must match the pack's `m2pkg.toml`.
//!
//! Its numbers are measured: the rotors' speeds, ramps and swings, and the cabinet's colour, on
//! recordings of a real organ through a Leslie (PACK-37 names them), the horn's beam on a real horn
//! (Smith et al., DAFx-02).
//!
//! `speed` is a knob from slow (0, chorale) to fast (1, tremolo), so a preset can set it and a lane
//! can move it; a real cabinet's switch is its two ends. Each rotor heads for its new speed as on
//! the recording: the light horn in about a second, the heavy drum over seconds, never slowing
//! faster than its brake lets it. Its rotors and its control clock (a tick every 16 samples) move
//! only while the song plays or sound is in it (RENDER-33).

use m2_dsp::fx::{flush, sane};

use crate::ring::Ring;
use m2_dsp::voice::{Clip, DcBlock, Svf, TICK, clampf, one_pole, sin2pi};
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
/// drum's (so a partial's pitch swings as on the recordings: the horn's 42 cents from end to end at
/// fast). The horn's reflection comes this much later.
const DISTANCE: f32 = 0.0015;
const HORN_SWING: f32 = 0.00030;
const DRUM_SWING: f32 = 0.00035;
const REFLECTION: f32 = 0.0013;
const REFLECTION_LEVEL: f32 = 0.3;
/// The horn's mouth as the mic hears it, by the angle between them, shaped as Smith, Serafin, Abel and
/// Berners measured a Leslie's horn ("Doppler simulation and the Leslie", DAFx-02, their figure 8: a
/// beam in front, the sides lower, a small lobe behind): to the side `HORN_SIDE`, `HORN_BEAM` more
/// about facing the mic (a beam ((1 + cos θ) / 2)^8), and `HORN_BACK` more facing away (a lobe
/// ((1 − cos θ) / 2)^4); as deep as the recordings' level swings (5.9 dB fast, 6.7 slow).
const HORN_SIDE: f32 = 0.8;
const HORN_BEAM: f32 = 0.85;
const HORN_BACK: f32 = 0.12;
/// How dull the horn sounds off its beam: a lowpass at this frequency.
const HORN_DULL: f32 = 4000.0;
/// The horn's driver: a 4th-order lowpass here (a real one passes little above 4 kHz: through it the
/// key click comes out as quiet as R2's).
const HORN_TOP: f32 = 3800.0;
/// The cabinet's colour, as R2's twelve notes heard it (each drawbar's partials against the note's
/// mean, by frequency): the drum's woofer and box louder about 230 Hz and quieter about 430, the horn
/// louder about 1.7 kHz. Each a peak: its frequency, its gain and its Q.
const DRUM_BUMP: (f32, f32, f32) = (230.0, 6.0, 1.0);
const DRUM_DIP: (f32, f32, f32) = (430.0, -6.0, 1.4);
const HORN_PEAK: (f32, f32, f32) = (1700.0, 6.0, 1.0);
/// The horn against the drum: a 122's horn is the louder.
const HORN_GAIN: f32 = 1.4;
/// The drum's woofer: a 2-pole lowpass here past the crossover's (a 15-inch woofer passes little
/// above 1 kHz, so the tube amp's harmonics of the highs don't come out of the drum).
const DRUM_TOP: f32 = 1200.0;
/// How far the drum's level falls as it turns away from a mic: to 0.73 (−2.7 dB), so its band's
/// level swings about as the recordings' (3.9 dB slow, 4.7 fast).
const DRUM_DEPTH: f32 = 0.27;
/// Its tube amp, the 122's (a push-pull pair of 6550s, driven by a 12AU7): the gain into its clip at
/// `drive` 0, where an organ played at its usual level gets what a real Leslie gives it (R3's, R4's
/// and R5's sums and differences of wheels, as the tests measure them), and how many dB `drive` 1
/// adds; where it sits on the clip's curve with no signal, a little to one side (push-pull is nearly
/// even, so its products are mostly odd); and the bass lifted into it (`BASS_DB` under `BASS_HZ`, and
/// let down just as much after it), as its output transformer and supply give out in the bass first:
/// on R4 a chord with the lowest bass got 12.5 dB more products than one without, and its highs
/// gargled (G6 less A2 its strongest).
const DRIVE_IN: f32 = 1.2;
const DRIVE_DB: f32 = 24.0;
const BIAS: f32 = 0.1;
const BASS_HZ: f32 = 150.0;
const BASS_DB: f32 = 12.0;
/// As `drive` raises the amp's gain in, its gain out falls by that gain to this power, so a driven
/// organ stays about as loud.
const OUT_LAW: f32 = 0.33;
/// What comes out against what goes in: an organ's chord about 1.7 dB quieter (RMS), as before the
/// cabinet had its colour, so the organ's levels hold.
const OUT: f32 = 0.83;
/// How long a setting glides to a new value.
const GLIDE: f32 = 0.02;

/// A rotor: its speed now, in turns a second, its two speeds, and how it heads for a new one: a time
/// constant speeding up and one slowing down, and the most it slows each second (its brake).
#[derive(Clone, Copy)]
pub(crate) struct Rotor {
    pub hz: f32,
    pub slow: f32,
    pub fast: f32,
    up: f32,
    down: f32,
    brake: f32,
}

impl Rotor {
    /// The treble horn: 0.67 turns a second slow (chorale), 6.6 fast (tremolo); 90% of the way in
    /// 1.25 s up and 1.48 s down.
    pub(crate) fn horn() -> Self {
        Rotor { hz: 0.67, slow: 0.67, fast: 6.6, up: 0.543, down: 0.642, brake: f32::MAX }
    }

    /// The bass drum: 0.67 slow, 5.95 fast, and heavy: 90% of the way up in 7.3 s, and down (never
    /// slowing more than 0.75 turns a second each second) in 6.6 s.
    pub(crate) fn drum() -> Self {
        Rotor { hz: 0.67, slow: 0.67, fast: 5.95, up: 3.17, down: 1.4, brake: 0.75 }
    }

    /// `seconds` on, heading for its speed at `speed` (0 slow, 1 fast, or between), its times times
    /// `ramp`.
    pub(crate) fn step(&mut self, speed: f32, ramp: f32, seconds: f32) {
        let to = self.slow + (self.fast - self.slow) * clampf(speed, 0.0, 1.0);
        let tau = if to > self.hz { self.up } else { self.down } * ramp;
        let next = to + (self.hz - to) * (-seconds / tau).exp();
        self.hz = next.max(self.hz - self.brake / ramp * seconds);
    }
}

/// How loud the horn's mouth is at `facing` (the cosine of its angle to the mic): its beam and
/// its lobe behind, over its level to the side.
fn beam(facing: f32) -> (f32, f32) {
    let u = 0.5 + 0.5 * facing;
    let (u2, b2) = (u * u, (1.0 - u) * (1.0 - u));
    let u4 = u2 * u2;
    (u4 * u4, b2 * b2)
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
    /// The horn's driver: two lowpass stages; and the cabinet's colour: the drum's two peaks, the
    /// horn's one.
    top: [Svf; 2],
    colour: [Svf; 3],
    woofer: Svf,
    horn_line: Ring,
    drum_line: Ring,
    /// Each mic's dulled horn.
    dull: [f32; 2],
    dull_g: f32,
    clip: Clip,
    /// The bass lifted into the amp: a one-pole lowpass of the input, its coefficient, and how much of
    /// it is added; and the lift taken out after it (its exact inverse: what went in and came out
    /// last, and its gain).
    bass: f32,
    bass_g: f32,
    bass_k: f32,
    last: [f32; 2],
    unlift: f32,
    /// The tube amp's clip at rest, and its DC taken out after.
    rest: f32,
    dc: DcBlock,
    dc_pole: f32,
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
        let (bass_g, bass_k) = (one_pole(BASS_HZ.min(0.4 * sr), sr), 10f32.powf(BASS_DB / 20.0) - 1.0);
        Rotary {
            sr,
            horn: Rotor::horn(),
            drum: Rotor::drum(),
            horn_at: 0.0,
            drum_at: 0.37,
            low: Svf::lowpass(sr, CROSSOVER, 0.5),
            high: Svf::highpass(sr, CROSSOVER, 0.5),
            top: Self::top(sr),
            colour: Self::colour(sr),
            woofer: Svf::lowpass(sr, DRUM_TOP, std::f32::consts::FRAC_1_SQRT_2),
            horn_line,
            drum_line,
            dull: [0.0; 2],
            dull_g: one_pole(HORN_DULL, sr),
            rest: Self::amp().tick(BIAS),
            clip: Self::amp(),
            bass: 0.0,
            bass_g,
            bass_k,
            last: [0.0; 2],
            unlift: 1.0 / (1.0 + bass_k * bass_g),
            dc: DcBlock::default(),
            dc_pole: DcBlock::pole(sr),
            set: [f32::NAN; 5],
            glide: (-(TICK as f32) / (GLIDE * sr)).exp(),
            sub: 0,
            quiet: hold,
            hold,
        }
    }

    /// The tube amp's clip, resting where it sits with no signal.
    fn amp() -> Clip {
        let mut c = Clip::default();
        c.tick(BIAS);
        c
    }

    /// The cabinet's colour: a bandpass for each of its peaks.
    fn colour(sr: f32) -> [Svf; 3] {
        [DRUM_BUMP, DRUM_DIP, HORN_PEAK].map(|(f, _, q)| Svf::bandpass(sr, f.min(0.4 * sr), q))
    }

    /// The horn's driver, a 4th-order Butterworth lowpass (as far under the song's Nyquist as it can).
    fn top(sr: f32) -> [Svf; 2] {
        let f = HORN_TOP.min(0.4 * sr);
        [Svf::lowpass(sr, f, 0.5412), Svf::lowpass(sr, f, 1.3066)]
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
            1.0 / (1.5 * DRIVE_IN * g.powf(OUT_LAW)),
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
        self.bass = flush(self.bass);
        self.last = self.last.map(flush);
        self.dc.flush();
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
                    // What its filters and lines still hold (far under hearing) is let go.
                    self.low = Svf::lowpass(sr, CROSSOVER, 0.5);
                    self.high = Svf::highpass(sr, CROSSOVER, 0.5);
                    self.top = Self::top(sr);
                    self.colour = Self::colour(sr);
                    self.woofer = Svf::lowpass(sr, DRUM_TOP, std::f32::consts::FRAC_1_SQRT_2);
                    self.dull = [0.0; 2];
                    self.clip = Self::amp();
                    self.bass = 0.0;
                    self.last = [0.0; 2];
                    self.dc = DcBlock::default();
                    self.horn_line.clear();
                    self.drum_line.clear();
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
            // The tube amp: the bass lifted into it, the clip from where it rests (so silence is exactly
            // 0), the lift taken out again (so a quiet sound comes out as it went in), its DC taken out.
            self.bass += self.bass_g * (x - self.bass);
            let c = (self.clip.tick(drive_in * (x + self.bass_k * self.bass) + BIAS) - self.rest) * drive_out;
            let pole = 1.0 - self.bass_g;
            let v = (c - pole * self.last[0] + pole * self.last[1]) * self.unlift;
            self.last = [c, v];
            let y = self.dc.tick(v, self.dc_pole);
            // The horn's side turned over, so horn and drum sum flat through the crossover; each
            // coloured by its part of the cabinet.
            let peak = |(_, g, _): (f32, f32, f32)| 10f32.powf(g / 20.0) - 1.0;
            let h = -HORN_GAIN * self.high.tick(y);
            let h = h + peak(HORN_PEAK) * self.colour[2].tick(h);
            let h = self.top[0].tick(h);
            let h = self.top[1].tick(h);
            self.horn_line.push(h);
            let d = self.low.tick(y);
            let d = self.woofer.tick(d);
            let d = d + peak(DRUM_BUMP) * self.colour[0].tick(d);
            let d = d + peak(DRUM_DIP) * self.colour[1].tick(d);
            self.drum_line.push(d);
            let mut out = [0.0; 2];
            for (m, o) in out.iter_mut().enumerate() {
                // The left mic is `angle` turns one way, the right the other.
                let mic = if m == 0 { -angle } else { angle };
                let facing = sin2pi(self.horn_at - mic + 0.25);
                let (front, back) = beam(facing);
                let direct = self.horn_line.read((DISTANCE - HORN_SWING * facing) * sr);
                let reflected = self.horn_line.read((DISTANCE + REFLECTION + HORN_SWING * facing) * sr);
                self.dull[m] += self.dull_g * (direct - self.dull[m]);
                let horn = (HORN_SIDE + HORN_BACK * back) * self.dull[m] + HORN_BEAM * front * direct + REFLECTION_LEVEL * reflected;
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
