//! The bodies: what each instrument's wood, drum head or soundboard does to a pluck, as a bank of
//! resonances (its modes: a frequency, how sharp, how loud) beside the pluck itself (`direct`).
//!
//! They are run on the pluck before it reaches the string (commuted synthesis, after Smith, and
//! Karjalainen and Välimäki): the string and the body are both linear, so the order makes no
//! difference to the sound, and run first the body costs a voice its resonances only while they
//! ring, a few tenths of a second, not for the whole note. The modes are what measurements of each
//! kind of instrument report, rounded: a guitar's air (Helmholtz) resonance near 100 Hz and its top
//! plate's near 200 Hz, a ukulele's an octave up, a banjo's head bright from 300 Hz to 4 kHz, a
//! harp's soundboard broad and soft, an upright bass's air near 60 Hz.

use std::f32::consts::PI;

/// The most modes a body has.
pub const MODES: usize = 8;

/// One body: the pluck's own share, where its radiation starts to rise (Hz; 0 for none), and each
/// mode's (Hz, Q, gain). A wooden top radiates the highs better than the lows, rising 6 dB an octave
/// from about where it is stiff enough to, up to where it radiates everything (about 3 kHz): what
/// makes a steel-string guitar bright and a harp's big soundboard soft.
pub struct Body {
    pub direct: f32,
    pub radiates: f32,
    pub modes: &'static [(f32, f32, f32)],
}

/// Where every body's radiation stops rising, in Hz.
pub const RADIATES_ALL: f32 = 3_000.0;

/// The bodies, in the manifest's order: none (an electric), dreadnought, classical, small, banjo,
/// harp, upright.
pub const BODIES: [Body; 7] = [
    Body { direct: 1.0, radiates: 0.0, modes: &[] },
    // A steel-string dreadnought: a deep air resonance, the top's pair, and a bright upper body.
    Body {
        direct: 0.45,
        radiates: 350.0,
        modes: &[
            (102.0, 16.0, 1.3),
            (196.0, 18.0, 1.2),
            (242.0, 14.0, 0.7),
            (385.0, 12.0, 0.6),
            (550.0, 10.0, 0.5),
            (820.0, 8.0, 0.4),
            (1_350.0, 6.0, 0.35),
            (2_700.0, 4.0, 0.3),
        ],
    },
    // A classical guitar: rounder, its top a little higher and softer above 1 kHz.
    Body {
        direct: 0.4,
        radiates: 700.0,
        modes: &[
            (96.0, 14.0, 1.1),
            (188.0, 16.0, 1.3),
            (262.0, 12.0, 0.7),
            (410.0, 10.0, 0.5),
            (560.0, 10.0, 0.35),
            (900.0, 7.0, 0.25),
            (1_500.0, 5.0, 0.15),
        ],
    },
    // A small body (a ukulele, a parlour guitar): everything an octave up, little low end.
    Body {
        direct: 0.5,
        radiates: 650.0,
        modes: &[
            (225.0, 12.0, 1.0),
            (410.0, 14.0, 1.1),
            (590.0, 10.0, 0.6),
            (920.0, 8.0, 0.45),
            (1_450.0, 6.0, 0.35),
            (2_600.0, 4.0, 0.25),
        ],
    },
    // A banjo's drum head: no air, many bright, ringing modes; it soaks up the string's energy.
    Body {
        direct: 0.35,
        radiates: 250.0,
        modes: &[
            (320.0, 9.0, 0.8),
            (610.0, 9.0, 0.9),
            (930.0, 8.0, 0.9),
            (1_350.0, 8.0, 0.9),
            (1_950.0, 7.0, 0.8),
            (2_850.0, 6.0, 0.7),
            (4_100.0, 5.0, 0.6),
        ],
    },
    // A harp's soundboard: broad and soft, so no knock.
    Body {
        direct: 0.6,
        radiates: 1_200.0,
        modes: &[(140.0, 5.0, 0.5), (270.0, 6.0, 0.6), (460.0, 6.0, 0.5), (760.0, 5.0, 0.35), (1_250.0, 4.0, 0.2)],
    },
    // An upright bass: deep air and a woody top.
    Body {
        direct: 0.4,
        radiates: 600.0,
        modes: &[
            (62.0, 12.0, 1.3),
            (104.0, 14.0, 1.2),
            (148.0, 12.0, 0.9),
            (222.0, 10.0, 0.6),
            (335.0, 8.0, 0.45),
            (520.0, 6.0, 0.3),
            (900.0, 4.0, 0.15),
        ],
    },
];

/// One mode: a two-pole resonator with its peak gain 1, times its gain.
#[derive(Clone, Copy, Default)]
pub struct Mode {
    b0: f32,
    a1: f32,
    a2: f32,
    x: [f32; 2],
    y: [f32; 2],
}

impl Mode {
    /// The mode at `f` Hz with quality `q` and gain `gain`, at `sr` (silent at or past Nyquist).
    pub fn new(f: f32, q: f32, gain: f32, sr: f32) -> Self {
        if f >= 0.45 * sr {
            return Mode::default();
        }
        let r = (-PI * f / (q * sr)).exp();
        Mode { b0: gain * 0.5 * (1.0 - r * r), a1: 2.0 * r * (2.0 * PI * f / sr).cos(), a2: -r * r, x: [0.0; 2], y: [0.0; 2] }
    }

    pub fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * (x - self.x[1]) + self.a1 * self.y[0] + self.a2 * self.y[1];
        self.x = [x, self.x[0]];
        self.y = [y, self.y[0]];
        y
    }
}

/// How long a body rings, in seconds: its slowest mode's fall to -90 dB.
pub fn rings_for(body: &Body) -> f32 {
    body.modes.iter().map(|&(f, q, _)| 1.5 * 6.907_755 * q / (PI * f)).fold(0.0, f32::max)
}
