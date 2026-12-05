//! The materials: each a list of modes (a ratio to the note, a level and a share of the decay), how
//! its modes decay, its shape (where each mode is loud along it) and its click. The numbers are
//! measured ones, from Rossing, *Science of Percussion Instruments* (2000), and Fletcher and
//! Rossing, *The Physics of Musical Instruments* (1998), rounded; where a mode's tuning is a maker's
//! choice (a marimba's third mode at 10), the usual one. `src/materials.ts` holds the same tables for
//! the card's picture (CARD-150), and a test checks the two agree.

/// The most modes a material has.
pub const MODES: usize = 16;

/// Middle C, in Hz: where a material's decay `t60` is measured.
pub const F0: f32 = 261.625_58;

/// Where a mode is loud along the object, so a strike's place sets how hard it is excited.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shape {
    /// A bar free at both ends (a marimba's, a glockenspiel's), struck from its middle (position
    /// 0) to its end (1).
    Bar,
    /// A tube hung free (a chime), its modes a free bar's, struck from its top end (0) towards its
    /// middle (1).
    Tube,
    /// A tine fixed at one end (a kalimba's, a music box's), plucked from its tip (0) towards where
    /// it is held (1).
    Tine,
    /// A steel pan's note: its odd modes loud at its centre (0), its even ones (the octave) off it,
    /// towards its edge (1).
    Pan,
}

/// One mode: its frequency as a ratio to the note, its level in dB (struck by a very hard mallet
/// where it is loudest) and its own share of the material's decay.
#[derive(Clone, Copy, Debug)]
pub struct Mode {
    pub ratio: f32,
    pub db: f32,
    pub share: f32,
}

const fn m(ratio: f32, db: f32, share: f32) -> Mode {
    Mode { ratio, db, share }
}

/// A material: its modes, its shape, its decay at middle C (`t60`, seconds, for a mode at f0 with a
/// share of 1) and how it falls with frequency (`alpha`: `t60 × (f0 / f)^alpha`), its click (the
/// noise of a hard mallet's contact, as a level), and its output gain, so each sound sits near the
/// polysynth's level.
#[derive(Clone, Copy, Debug)]
pub struct Material {
    pub name: &'static str,
    pub modes: &'static [Mode],
    pub shape: Shape,
    pub t60: f32,
    pub alpha: f32,
    pub click: f32,
    pub gain: f32,
}

/// Every material, in the order of the kernel's `material` menu.
pub const MATERIALS: [Material; 9] = [
    // Rosewood, its bar arched underneath so its first three modes are tuned 1 : 4 : 10 (two
    // octaves, then three octaves and a major third). Wood loses its highs fastest: a Q near 110 at
    // every mode (alpha 1), so middle C rings about a second, and an upper mode dies in a tenth.
    Material {
        name: "marimba",
        modes: &[m(1.0, 0.0, 1.0), m(4.0, -6.0, 0.6), m(10.0, -12.0, 0.45), m(17.6, -20.0, 0.35), m(27.0, -28.0, 0.3)],
        shape: Shape::Bar,
        t60: 0.93,
        alpha: 1.0,
        click: 0.15,
        gain: 0.169,
    },
    // Rosewood or plastic, tuned 1 : 3 : 6 (a twelfth, then two octaves and a fifth): brighter and
    // shorter than the marimba, and played higher.
    Material {
        name: "xylophone",
        modes: &[m(1.0, 0.0, 1.0), m(3.0, -4.0, 0.7), m(6.0, -10.0, 0.5), m(10.2, -16.0, 0.4), m(14.8, -22.0, 0.35)],
        shape: Shape::Bar,
        t60: 1.2,
        alpha: 1.0,
        click: 0.5,
        gain: 0.173,
    },
    // Aluminium, tuned 1 : 4 : 10 as the marimba: metal loses little, so a note rings for many
    // seconds (alpha 0.7), its upper modes much sooner than its first.
    Material {
        name: "vibraphone",
        modes: &[m(1.0, 0.0, 1.0), m(4.0, -8.0, 0.35), m(10.0, -16.0, 0.2), m(17.6, -24.0, 0.15), m(27.4, -30.0, 0.12)],
        shape: Shape::Bar,
        t60: 12.0,
        alpha: 0.7,
        click: 0.2,
        gain: 0.104,
    },
    // A steel bar, not arched: its modes are a thick free bar's, untuned (1 : 2.71 : 5.15 : 8.43,
    // lowered from an ideal bar's 2.76, 5.40 and 8.93 by its thickness). Bright and long.
    Material {
        name: "glockenspiel",
        modes: &[
            m(1.0, 0.0, 1.0),
            m(2.71, -3.0, 0.6),
            m(5.15, -8.0, 0.45),
            m(8.43, -14.0, 0.35),
            m(12.1, -20.0, 0.3),
            m(16.1, -26.0, 0.25),
        ],
        shape: Shape::Bar,
        t60: 6.0,
        alpha: 0.5,
        click: 0.6,
        gain: 0.253,
    },
    // Steel plates over wooden boxes, struck by felt hammers: an ideal free bar's modes (1 : 2.76 :
    // 5.40 : 8.93), its first far louder than the rest, so the tone is round and pure.
    Material {
        name: "celesta",
        modes: &[m(1.0, 0.0, 1.0), m(2.76, -14.0, 0.4), m(5.40, -22.0, 0.3), m(8.93, -30.0, 0.25)],
        shape: Shape::Bar,
        t60: 3.0,
        alpha: 0.6,
        click: 0.1,
        gain: 0.116,
    },
    // A brass tube: a free bar's modes (1 : 2.76 : 5.40 : 8.93 : …), the higher ones lowered by the
    // tube's rotary inertia so that modes 4, 5 and 6 fall near 2 : 3 : 4. The ear hears a strike
    // note an octave below mode 4, which is the note: so mode 4 is at 2, and modes 1 to 3 below
    // the note (mode 3, at 1.21, the bell's minor-third hum). Very long.
    Material {
        name: "tubular bells",
        modes: &[
            m(0.2239, -36.0, 1.0),
            m(0.617, -24.0, 1.0),
            m(1.209, -12.0, 0.9),
            m(2.0, 0.0, 1.0),
            m(2.976, -2.0, 0.85),
            m(4.0, -4.0, 0.7),
            m(5.17, -8.0, 0.6),
            m(6.45, -13.0, 0.5),
            m(7.8, -18.0, 0.45),
            m(9.25, -24.0, 0.4),
        ],
        shape: Shape::Tube,
        t60: 20.0,
        alpha: 0.6,
        click: 0.4,
        gain: 0.292,
    },
    // A steel tine held at one end and plucked by a thumb: its modes far apart (1 : 5.4 : 13),
    // its upper ones gone in a moment.
    Material {
        name: "kalimba",
        modes: &[m(1.0, 0.0, 1.0), m(5.4, -10.0, 0.25), m(13.0, -20.0, 0.15)],
        shape: Shape::Tine,
        t60: 2.5,
        alpha: 0.6,
        click: 0.1,
        gain: 0.277,
    },
    // A steel pan's note area, hammered so its modes are harmonics (1 : 2 : 3 : 4 …), the octave
    // nearly as loud as the note.
    Material {
        name: "steel pan",
        modes: &[m(1.0, 0.0, 1.0), m(2.0, -3.0, 0.8), m(3.0, -9.0, 0.6), m(4.0, -15.0, 0.5), m(5.0, -21.0, 0.4), m(6.0, -27.0, 0.35)],
        shape: Shape::Pan,
        t60: 1.6,
        alpha: 0.5,
        click: 0.1,
        gain: 0.259,
    },
    // Steel tines of a comb, plucked by pins: an ideal fixed tine's modes (1 : 6.27 : 17.55 : 34.4),
    // bright and short.
    Material {
        name: "music box",
        modes: &[m(1.0, 0.0, 1.0), m(6.27, -8.0, 0.3), m(17.55, -16.0, 0.2), m(34.39, -24.0, 0.15)],
        shape: Shape::Tine,
        t60: 3.0,
        alpha: 0.7,
        click: 0.5,
        gain: 0.212,
    },
];

/// The mode at the note: the loudest (0 dB), the first for all but the tubular bells, whose note is
/// an octave below it.
pub fn note_mode(m: &Material) -> usize {
    m.modes.iter().position(|x| x.db == 0.0).unwrap_or(0)
}

/// The material at a place of the menu (a NaN or one past the end is the first).
pub fn material(at: f32) -> &'static Material {
    let i = if at.is_finite() { at.round().clamp(0.0, (MATERIALS.len() - 1) as f32) as usize } else { 0 };
    &MATERIALS[i]
}

/// `β L` of a free bar's modes, the roots of `cos β cosh β = 1`; past the fifth, `(2n + 1) π / 2`.
const FREE: [f64; 5] = [4.730_040_7, 7.853_204_6, 10.995_607_8, 14.137_165_5, 17.278_759_6];
/// `β L` of a tine's (held at one end), the roots of `cos β cosh β = −1`; past the fifth, `(2n − 1) π / 2`.
const HELD: [f64; 5] = [1.875_104_1, 4.694_091_1, 7.854_757_4, 10.995_540_7, 14.137_168_4];

/// How loud mode `k` (from 0, at `ratio` to the note) of a shape is when struck at `position` (0 to
/// 1), from −1 to 1: 1 where the mode is loudest (a bar's or tube's ends, a tine's tip, a pan note's
/// centre for its odd harmonics), 0 at a node. Worked out in f64 when a note starts.
pub fn shape(shape: Shape, k: usize, ratio: f32, position: f32) -> f32 {
    let p = position.clamp(0.0, 1.0) as f64;
    let pi = std::f64::consts::PI;
    let v = match shape {
        Shape::Bar | Shape::Tube => {
            // Along the bar from one end (0) to the other (1): a bar is struck from its middle,
            // a tube from its end.
            let x = if shape == Shape::Bar { 0.5 - 0.5 * p } else { 0.5 * p };
            let b = FREE.get(k).copied().unwrap_or((2 * k + 3) as f64 * pi / 2.0);
            let s = (b.cosh() - b.cos()) / (b.sinh() - b.sin());
            // At an end it is 2.
            0.5 * ((b * x).cosh() + (b * x).cos() - s * ((b * x).sinh() + (b * x).sin()))
        }
        Shape::Tine => {
            // From where it is held (0) to its tip (1), plucked from its tip, never at its root.
            let x = 1.0 - 0.8 * p;
            let b = HELD.get(k).copied().unwrap_or((2 * k + 1) as f64 * pi / 2.0);
            let s = (b.cosh() + b.cos()) / (b.sinh() + b.sin());
            0.5 * ((b * x).cosh() - (b * x).cos() - s * ((b * x).sinh() - (b * x).sin()))
        }
        Shape::Pan => {
            // A harmonic n (its ratio, rounded): odd ones loud at the centre, even ones off it.
            let n = (ratio as f64).round().max(1.0);
            if n as u32 % 2 == 1 { (n * pi * p / 2.0).cos() } else { (n * pi * p / 2.0).sin() }
        }
    };
    v as f32
}
