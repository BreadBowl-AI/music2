//! The modal voice (PACK-38): each mode at its ratio, the note in tune, decays as declared, the
//! mallet, the place it strikes, the resonator and its motor, the damper, nothing above Nyquist,
//! every hit new, then what every voice guarantees (no allocation, the same bits however the
//! blocks split, a reset, no NaN, levels for a mix).

use super::materials::{F0, MATERIALS, Material, Shape, note_mode, shape};
use super::*;
use m2_dsp::testing::*;
use m2_kernel::Host;

const MANIFEST: &str = include_str!("../../m2pkg.toml");

const NAMES: [&str; INPUTS] = [
    "pitch",
    "gate",
    "velocity",
    "material",
    "hardness",
    "position",
    "decay",
    "resonator",
    "tremolo",
    "rate",
    "damper",
    "brightness",
    "buzz",
    "variation",
    "vel_amount",
    "level",
    "clock",
];

/// The manifest's defaults with `changes`.
fn patch(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut p = defaults_in(MANIFEST, "modal", &NAMES);
    for &(port, v) in changes {
        p[port] = v;
    }
    p
}

/// A patch of one material, struck as plainly as can be: no variation, no resonator, no damper.
fn plain(material: usize, changes: &[(usize, f32)]) -> Vec<f32> {
    let mut p = patch(&[(MATERIAL, material as f32), (VARIATION, 0.0), (RESONATOR, 0.0), (DAMPER, 0.0), (BUZZ, 0.0)]);
    for &(port, v) in changes {
        p[port] = v;
    }
    p
}

/// The pack's named sounds (`src/index.ts`), as plain values: their material and their knobs.
fn named() -> Vec<(&'static str, f32, Vec<f32>)> {
    let sound = |m: usize, changes: &[(usize, f32)]| {
        let mut p = patch(&[(MATERIAL, m as f32)]);
        for &(port, v) in changes {
            p[port] = v;
        }
        p
    };
    vec![
        ("marimba", 60.0, sound(0, &[(HARDNESS, 0.4), (POSITION, 0.2), (RESONATOR, 1.0)])),
        ("xylophone", 84.0, sound(1, &[(HARDNESS, 0.7), (POSITION, 0.2), (RESONATOR, 1.0)])),
        ("vibraphone", 65.0, sound(2, &[(HARDNESS, 0.45), (POSITION, 0.25), (RESONATOR, 1.0), (TREMOLO, 0.5), (RATE, 4.5), (DAMPER, 0.3)])),
        ("glockenspiel", 84.0, sound(3, &[(HARDNESS, 0.75), (POSITION, 0.25)])),
        ("celesta", 72.0, sound(4, &[(HARDNESS, 0.3), (POSITION, 0.15), (RESONATOR, 1.0), (DAMPER, 0.3)])),
        ("tubular bells", 72.0, sound(5, &[(HARDNESS, 0.6), (POSITION, 0.1)])),
        ("kalimba", 72.0, sound(6, &[(HARDNESS, 0.25), (POSITION, 0.05), (BUZZ, 0.3)])),
        ("steel pan", 72.0, sound(7, &[(HARDNESS, 0.4), (POSITION, 0.25)])),
        ("music box", 84.0, sound(8, &[(HARDNESS, 0.85), (POSITION, 0.05)])),
    ]
}

/// A note `(pitch, velocity, start, end)` each, played by a voice of its own and summed (as `poly`
/// would), at `sr`; the song's clock runs from 0 with the samples.
fn play_at_rate(sr: f32, p: &[f32], notes: &[(f32, f32, usize, usize)], frames: usize) -> Vec<f32> {
    let mut sum = vec![0.0; frames];
    for &(pitch, velocity, on, off) in notes {
        let input = |port: usize, _c: usize, t: usize| match port {
            PITCH => pitch,
            VELOCITY => velocity,
            GATE => (t >= on && t < off) as i32 as f32,
            CLOCK => t as f32 / sr,
            _ => p[port],
        };
        for (s, x) in sum.iter_mut().zip(play_at::<Modal>(sr, 2, frames, BLOCK, &input).left()) {
            *s += x;
        }
    }
    sum
}

fn play_notes(p: &[f32], notes: &[(f32, f32, usize, usize)], frames: usize) -> Vec<f32> {
    play_at_rate(SR, p, notes, frames)
}

/// One note held for all of `seconds`, at velocity 0.8, at `sr`.
fn held(sr: f32, p: &[f32], pitch: f32, seconds: f32) -> Vec<f32> {
    let n = (seconds * sr) as usize;
    play_at_rate(sr, p, &[(pitch, 0.8, 0, n)], n)
}

fn hz_of(pitch: f32) -> f64 {
    440.0 * 2f64.powf((pitch as f64 - 69.0) / 12.0)
}

/// The 4-term Blackman–Harris window (its sidelobes 92 dB down) at `i` of `n`.
fn bh(i: usize, n: usize) -> f64 {
    let t = 2.0 * std::f64::consts::PI * i as f64 / (n - 1) as f64;
    0.35875 - 0.48829 * t.cos() + 0.14128 * (2.0 * t).cos() - 0.01168 * (3.0 * t).cos()
}

/// What `x` holds at `f` Hz over `w` samples from `from`, under the window: its amplitude (a sine of
/// amplitude A at f gives A) and its phase, measured against the sample's own place, so the phases
/// of two windows of one steady sine are the same.
fn at(x: &[f32], sr: f32, f: f64, from: usize, w: usize) -> (f64, f64) {
    let omega = 2.0 * std::f64::consts::PI * f / sr as f64;
    let (mut re, mut im, mut sum) = (0.0, 0.0, 0.0);
    for i in 0..w {
        let n = from + i;
        let g = bh(i, w);
        re += g * x[n] as f64 * (omega * n as f64).cos();
        im -= g * x[n] as f64 * (omega * n as f64).sin();
        sum += g;
    }
    (2.0 * (re * re + im * im).sqrt() / sum, im.atan2(re))
}

/// The frequency near `f` that `x` holds, from how its phase moves between two windows `gap`
/// samples apart.
fn frequency(x: &[f32], sr: f32, f: f64, from: usize, w: usize, gap: usize) -> f64 {
    let (_, a) = at(x, sr, f, from, w);
    let (_, b) = at(x, sr, f, from + gap, w);
    let mut d = b - a;
    while d > std::f64::consts::PI {
        d -= 2.0 * std::f64::consts::PI;
    }
    while d < -std::f64::consts::PI {
        d += 2.0 * std::f64::consts::PI;
    }
    f + d / (2.0 * std::f64::consts::PI * gap as f64 / sr as f64)
}

/// Windows to hear a mode that falls 60 dB in about `t60` seconds: where the first starts (after
/// the click), how long each is and how far apart, in samples.
fn windows(sr: f32, t60: f64) -> (usize, usize, usize) {
    let sr = sr as f64;
    ((0.005 * sr) as usize, ((0.5 * t60).clamp(0.005, 0.25) * sr) as usize, ((0.3 * t60).clamp(0.002, 0.25) * sr) as usize)
}

/// How loud the mode at `f` is as the note starts (its sine's amplitude at sample 0), from two
/// windows, the fall between them taken back to the start.
fn onset(x: &[f32], sr: f32, f: f64, t60: f64) -> f64 {
    let (from, w, gap) = windows(sr, t60);
    let (a, _) = at(x, sr, f, from, w);
    let (b, _) = at(x, sr, f, from + gap, w);
    if !(b > 0.0 && b < a) {
        return a;
    }
    let fall = (a / b).ln() / gap as f64;
    let (whole, heard) = (0..w).fold((0.0, 0.0), |(s, t), i| (s + bh(i, w), t + bh(i, w) * (-fall * (from + i) as f64).exp()));
    a * whole / heard
}

fn cents(f: f64, want: f64) -> f64 {
    1200.0 * (f / want).log2()
}

/// The position, of a grid, at which the weakest mode of `m` is loudest: a place no mode has a node.
fn no_node(m: &Material) -> f32 {
    (0..=40)
        .map(|i| i as f32 / 40.0)
        .max_by(|&a, &b| {
            let weakest = |p: f32| m.modes.iter().enumerate().map(|(k, x)| shape(m.shape, k, x.ratio, p).abs()).fold(1.0f32, f32::min);
            weakest(a).total_cmp(&weakest(b))
        })
        .unwrap()
}

/// A pitch where every mode of `m` is heard, well under the highest rate's Nyquist and above 20 Hz.
fn pitch_for(m: &Material, top: f64) -> f32 {
    let high = m.modes.iter().map(|x| x.ratio).fold(0.0, f32::max) as f64;
    let f = (top / high).min(2093.0);
    (69.0 + 12.0 * (f / 440.0).log2()).floor() as f32
}

// ---------------------------------------------------------------- pitch

// PACK-38: every mode of every material rings at its ratio to the note, within 0.05 cents, at
// 44.1, 48 and 96 kHz.
#[test]
fn each_mode_rings_at_its_ratio() {
    for sr in [44_100.0, 48_000.0, 96_000.0] {
        for (i, m) in MATERIALS.iter().enumerate() {
            let pitch = pitch_for(m, 15_000.0);
            // Struck hard, where no mode has a node, and long, so every mode is heard well.
            let p = plain(i, &[(HARDNESS, 1.0), (POSITION, no_node(m)), (DECAY, 4.0)]);
            let x = held(sr, &p, pitch, 1.2);
            for (k, mode) in m.modes.iter().enumerate() {
                let want = hz_of(pitch) * mode.ratio as f64;
                let (from, w, gap) = windows(sr, declared_t60(m, k, pitch, 4.0));
                let (a, _) = at(&x, sr, want, from, w);
                assert!(a > 1e-6, "{} mode {k} at {pitch}: not heard ({a:e})", m.name);
                let f = frequency(&x, sr, want, from, w, gap);
                let c = cents(f, want);
                assert!(c.abs() < 0.05, "{} at {sr} Hz, mode {k} ({}): {c:.4} cents", m.name, mode.ratio);
            }
        }
    }
}

// PACK-38: the note's mode is at the note within 0.05 cents from A0 to C8, wherever the rate has
// room for it, at 44.1, 48 and 96 kHz.
#[test]
fn the_note_is_in_tune_across_the_keyboard() {
    for sr in [44_100.0, 48_000.0, 96_000.0] {
        for (i, m) in MATERIALS.iter().enumerate() {
            let k = note_mode(m);
            for pitch in (21..=108).step_by(7).map(|p| p as f32) {
                let want = hz_of(pitch) * m.modes[k].ratio as f64;
                if want > 0.4 * sr as f64 || want > 18_000.0 {
                    continue;
                }
                let p = plain(i, &[(DECAY, 4.0)]);
                let x = held(sr, &p, pitch, 0.6);
                let (from, w, gap) = windows(sr, declared_t60(m, k, pitch, 4.0));
                let (a, _) = at(&x, sr, want, from, w);
                assert!(a > 1e-5, "{} at {pitch}, {sr} Hz: not heard ({a:e})", m.name);
                let f = frequency(&x, sr, want, from, w, gap);
                let c = cents(f, want);
                assert!(c.abs() < 0.05, "{} at {pitch}, {sr} Hz: {c:.4} cents", m.name);
            }
        }
    }
}

// ---------------------------------------------------------------- decays

/// Mode `k`'s fall to −60 dB as PACK-38 declares it, at the note `pitch`, `decay` times.
fn declared_t60(m: &Material, k: usize, pitch: f32, decay: f32) -> f64 {
    let f = hz_of(pitch) * m.modes[k].ratio as f64;
    (decay as f64 * m.t60 as f64 * (F0 as f64 / f).powf(m.alpha as f64) * m.modes[k].share as f64).clamp(0.005, 60.0)
}

/// Mode `k`'s fall to −60 dB as `x` plays it, from its level in two windows.
fn measured_t60(x: &[f32], sr: f32, f: f64, t60: f64) -> f64 {
    let (from, w, _) = windows(sr, t60);
    let gap = ((0.4 * t60).min(4.0) * sr as f64) as usize;
    let (a, _) = at(x, sr, f, from, w);
    let (b, _) = at(x, sr, f, from + gap, w);
    60.0 * gap as f64 / sr as f64 / (20.0 * (a / b).log10())
}

// PACK-38: each mode falls 60 dB in decay × T × (f0 / f)^α × its share, within 5 %; `decay` scales
// every one. A mode gone in less than 30 ms is a blip under the click, too short to measure.
#[test]
fn each_mode_decays_as_declared() {
    for (i, m) in MATERIALS.iter().enumerate() {
        for decay in [1.0, 0.3] {
            let pitch = 60.0;
            let p = plain(i, &[(HARDNESS, 1.0), (POSITION, no_node(m)), (DECAY, decay)]);
            let longest = (0..m.modes.len()).map(|k| declared_t60(m, k, pitch, decay)).fold(0.0, f64::max);
            let x = held(SR, &p, pitch, (0.4 * longest).min(4.0) as f32 + 0.5);
            for (k, mode) in m.modes.iter().enumerate() {
                let f = hz_of(pitch) * mode.ratio as f64;
                if f > 0.4 * SR as f64 {
                    continue;
                }
                let want = declared_t60(m, k, pitch, decay);
                if want < 0.03 {
                    continue;
                }
                let got = measured_t60(&x, SR, f, want);
                assert!((got / want - 1.0).abs() < 0.05, "{} mode {k}, decay {decay}: {got:.4} s, declared {want:.4} s", m.name);
            }
        }
    }
}

// PACK-38: low notes ring longer, as on the real instrument.
#[test]
fn low_notes_ring_longer() {
    for (i, m) in MATERIALS.iter().enumerate() {
        let k = note_mode(m);
        let t60 = |pitch: f32| {
            let x = held(SR, &plain(i, &[]), pitch, 2.5);
            let f = hz_of(pitch) * m.modes[k].ratio as f64;
            measured_t60(&x, SR, f, declared_t60(m, k, pitch, 1.0).min(5.0))
        };
        let (low, mid, high) = (t60(48.0), t60(60.0), t60(72.0));
        assert!(low > mid && mid > high, "{}: {low:.2} s, {mid:.2} s, {high:.2} s", m.name);
    }
}

// ---------------------------------------------------------------- the mallet and the place

/// The level of each mode of `m` as `x` starts (at `decay` 1).
fn levels(x: &[f32], m: &Material, pitch: f32) -> Vec<f64> {
    (0..m.modes.len()).map(|k| onset(x, SR, hz_of(pitch) * m.modes[k].ratio as f64, declared_t60(m, k, pitch, 1.0))).collect()
}

// PACK-38: a soft mallet reaches only the low modes; a harder one the high ones too, and played
// harder it is brighter, not only louder.
#[test]
fn hardness_and_velocity_change_the_spectrum() {
    let m = &MATERIALS[0];
    let third = |p: &[f32], velocity: f32| {
        let x = play_notes(p, &[(60.0, velocity, 0, s(0.6))], s(0.6));
        let l = levels(&x, m, 60.0);
        20.0 * (l[2] / l[0]).log10()
    };
    let mut last = f64::NEG_INFINITY;
    for h in [0.0, 0.25, 0.5, 0.75] {
        let now = third(&plain(0, &[(HARDNESS, h)]), 0.8);
        println!("hardness {h}: the third mode {now:.1} dB against the first");
        assert!(now > last + 3.0, "hardness {h}: {now:.1} dB after {last:.1}");
        last = now;
    }
    // Past 0.75 the third mode (at 2.6 kHz) is reached whole; the fifth (at 7 kHz) is not yet.
    let fifth = |h: f32| {
        let x = held(SR, &plain(0, &[(HARDNESS, h)]), 60.0, 0.6);
        let l = levels(&x, m, 60.0);
        20.0 * (l[4] / l[0]).log10()
    };
    assert!(fifth(1.0) > fifth(0.75) + 3.0, "the fifth mode: {:.1} dB, then {:.1} dB", fifth(0.75), fifth(1.0));
    let bright = |h: f32| centroid(&held(SR, &plain(0, &[(HARDNESS, h)]), 60.0, 0.3)[..s(0.2)], SR);
    for w in [0.0, 0.25, 0.5, 0.75, 1.0].windows(2) {
        assert!(bright(w[1]) > bright(w[0]), "hardness {} is no brighter than {}", w[1], w[0]);
    }
    let p = plain(0, &[(HARDNESS, 0.4)]);
    let (soft, hard) = (third(&p, 0.3), third(&p, 1.0));
    assert!(hard > soft + 3.0, "velocity 0.3: {soft:.1} dB, 1: {hard:.1} dB");
    let second = |v: f32| {
        let l = levels(&play_notes(&p, &[(60.0, v, 0, s(0.6))], s(0.6)), m, 60.0);
        20.0 * (l[1] / l[0]).log10()
    };
    assert!(second(1.0) > second(0.3) + 2.0, "the second mode: {:.1} dB at 0.3, {:.1} dB at 1", second(0.3), second(1.0));
}

// PACK-38: a mode with a node where it is struck goes quiet: a bar struck in its middle has no
// second mode, and one struck off it has.
#[test]
fn the_place_struck_silences_a_mode_with_a_node_there() {
    for i in [0, 2, 3] {
        let m = &MATERIALS[i];
        let second = |position: f32| {
            let x = held(SR, &plain(i, &[(HARDNESS, 1.0), (POSITION, position)]), 60.0, 0.6);
            let l = levels(&x, m, 60.0);
            20.0 * (l[1] / l[0]).log10()
        };
        let (middle, off) = (second(0.0), second(0.5));
        assert!(middle < -80.0, "{}: struck in its middle, its second mode is {middle:.1} dB", m.name);
        assert!(off > -30.0, "{}: struck off it, {off:.1} dB", m.name);
    }
    // A pan note's octave is quiet at its centre too, and a tine's every mode loud at its tip.
    let pan = held(SR, &plain(7, &[(HARDNESS, 1.0), (POSITION, 0.0)]), 72.0, 0.6);
    let l = levels(&pan, &MATERIALS[7], 72.0);
    assert!(20.0 * (l[1] / l[0]).log10() < -80.0);
    assert!(shape(Shape::Tine, 2, 13.0, 0.0).abs() > 0.99);
}

// ---------------------------------------------------------------- resonator, motor, damper

// PACK-38: the resonator makes a mode near 1 or 3 times the note louder (up to 12 dB) and a little
// shorter, and leaves the others as they were.
#[test]
fn the_resonator_makes_its_modes_louder() {
    let gain = |i: usize, k: usize| {
        let m = &MATERIALS[i];
        let without = levels(&held(SR, &plain(i, &[(HARDNESS, 1.0), (POSITION, 0.3)]), 60.0, 0.6), m, 60.0);
        let with = levels(&held(SR, &plain(i, &[(HARDNESS, 1.0), (POSITION, 0.3), (RESONATOR, 1.0)]), 60.0, 0.6), m, 60.0);
        20.0 * (with[k] / without[k]).log10()
    };
    let first = gain(0, 0);
    assert!((first - 12.0).abs() < 0.5, "a marimba's first mode: {first:.2} dB");
    assert!(gain(0, 1).abs() < 0.5, "its second, at 4: {:.2} dB", gain(0, 1));
    assert!(gain(1, 1) > 4.0, "a xylophone's second, at 3: {:.2} dB", gain(1, 1));
    let m = &MATERIALS[0];
    let t = |r: f32| measured_t60(&held(SR, &plain(0, &[(RESONATOR, r)]), 60.0, 1.0), SR, hz_of(60.0), declared_t60(m, 0, 60.0, 1.0));
    let (dry, tube) = (t(0.0), t(1.0));
    assert!(tube < dry && tube > 0.75 * dry, "{dry:.3} s without, {tube:.3} s with");
}

// PACK-38: the motor turns what the tubes give up and down at its rate; without it, a note only
// falls.
#[test]
fn the_motor_pulses_at_its_rate() {
    let level_over_time = |tremolo: f32| {
        let p = plain(2, &[(RESONATOR, 1.0), (TREMOLO, tremolo), (RATE, 5.0)]);
        let x = held(SR, &p, 60.0, 2.0);
        (0..80).map(|j| at(&x, SR, hz_of(60.0), s(0.1) + j * s(0.02), s(0.02)).0).collect::<Vec<_>>()
    };
    let steady = level_over_time(0.0);
    assert!(steady.windows(2).all(|w| w[1] <= w[0] * 1.001), "without the motor it only falls");
    let pulsing = level_over_time(1.0);
    // Its peaks and dips: 5 a second, over 1.6 s, so 8.
    let peaks = (1..pulsing.len() - 1).filter(|&j| pulsing[j] > pulsing[j - 1] && pulsing[j] >= pulsing[j + 1]).count();
    assert!((7..=9).contains(&peaks), "{peaks} peaks in 1.6 s");
    let (hi, lo) = (pulsing.iter().cloned().fold(0.0, f64::max), pulsing[..20].iter().cloned().fold(f64::MAX, f64::min));
    assert!(20.0 * (hi / lo).log10() > 10.0, "it dips {:.1} dB", 20.0 * (hi / lo).log10());
}

// PACK-38: every note of a song pulses together: the motor's phase is the song's time.
#[test]
fn every_note_pulses_with_the_song() {
    let p = plain(2, &[(RESONATOR, 1.0), (TREMOLO, 1.0), (RATE, 5.0)]);
    // A note at 0.1 s and one at 0.3 s (a whole period later): from 0.5 s on, their level over
    // time rises and falls together.
    let x = play_notes(&p, &[(60.0, 0.8, s(0.1), s(2.0))], s(2.0));
    let y = play_notes(&p, &[(67.0, 0.8, s(0.3), s(2.0))], s(2.0));
    let a: Vec<f64> = (0..50).map(|j| at(&x, SR, hz_of(60.0), s(0.5) + j * s(0.01), s(0.02)).0).collect();
    let b: Vec<f64> = (0..50).map(|j| at(&y, SR, hz_of(67.0), s(0.5) + j * s(0.01), s(0.02)).0).collect();
    assert!(a.iter().chain(&b).all(|&l| l > 1e-4), "both notes sound");
    let rising = |v: &[f64]| v.windows(2).map(|w| w[1] > w[0]).collect::<Vec<_>>();
    let same = rising(&a).iter().zip(rising(&b)).filter(|(p, q)| **p == *q).count();
    assert!(same >= 44, "{same} of 49 steps move the same way");
}

// PACK-38: let go with the damper on, every mode falls fast, from where it is: no click, then exact
// silence; with it off, the note rings on. It is active while it sounds after its key is let go.
#[test]
fn the_damper_stops_a_note_without_a_click() {
    for sr in [44_100.0, 48_000.0, 96_000.0] {
        let off = (0.5 * sr) as usize;
        let n = (2.0 * sr) as usize;
        let p = plain(2, &[(RESONATOR, 1.0), (DAMPER, 1.0)]);
        let input = |port: usize, _c: usize, t: usize| match port {
            PITCH => 60.0,
            VELOCITY => 0.8,
            GATE => (t < off) as i32 as f32,
            CLOCK => t as f32 / sr,
            _ => p[port],
        };
        let out = play_at::<Modal>(sr, 2, n, BLOCK, &input);
        let x = out.left();
        let end = last_sound(&x).unwrap();
        assert!(end > off && end < off + (0.25 * sr) as usize, "at {sr}: silent {:.3} s after the key", (end - off) as f32 / sr);
        assert!(x[end].abs() < 1e-4, "it ends at {:e}", x[end]);
        assert!(x.iter().all(|&v| v == 0.0 || v.abs() >= f32::MIN_POSITIVE));
        assert!(out.active[off + 10], "active as it is damped");
        assert!(!out.active[end + (0.01 * sr) as usize], "not once silent");
        assert!(!out.active[off - 2 * BLOCK], "not while its key is down");
        if sr == SR {
            let rise = high_rise(&x, off);
            assert!(rise < 3.0, "the damper adds {rise:.1} dB above 8 kHz");
        }
        let free = plain(2, &[(RESONATOR, 1.0), (DAMPER, 0.0)]);
        let input = |port: usize, _c: usize, t: usize| match port {
            PITCH => 60.0,
            GATE => (t < off) as i32 as f32,
            _ => free[port],
        };
        let x = play_at::<Modal>(sr, 2, n, BLOCK, &input).left();
        assert!(peak(&x[n - (0.1 * sr) as usize..]) > 1e-3, "with no damper it rings on");
    }
}

// ---------------------------------------------------------------- aliasing

// PACK-38: a mode at or above 0.45 of the rate is left out, so nothing folds back: a high note
// holds only its modes below Nyquist.
#[test]
fn no_mode_above_nyquist() {
    for sr in [44_100.0f32, 48_000.0, 96_000.0] {
        for (i, m) in MATERIALS.iter().enumerate() {
            for pitch in [96.0f32, 108.0] {
                let f = hz_of(pitch);
                let x = held(sr, &plain(i, &[(HARDNESS, 1.0), (POSITION, no_node(m)), (DECAY, 4.0)]), pitch, 0.5);
                let spec = spectrum(&x[(0.02 * sr) as usize..], sr);
                let heard: Vec<f64> =
                    m.modes.iter().map(|x| f * x.ratio as f64).filter(|&g| g < 0.45 * sr as f64 && g < 20_000.0).collect();
                let bin = spec[1].0;
                // The loudest line far from every mode heard, against the loudest of all. A mode
                // that fades fast is a wide line, whose skirt is its own; a mode folded back would
                // be a line of its own, far from any.
                let (mut top, mut off) = (0.0f64, 0.0f64);
                for &(g, power) in &spec {
                    top = top.max(power);
                    if !heard.iter().any(|&h| (g - h).abs() <= (12.0 * bin).max(300.0)) {
                        off = off.max(power);
                    }
                }
                let db = 10.0 * (off.max(1e-300) / top).log10();
                assert!(db < -100.0, "{} at {pitch}, {sr} Hz: a line {db:.1} dB down, far from its modes", m.name);
            }
        }
    }
}

// ---------------------------------------------------------------- every hit

// PACK-38: every hit is a little different, from its pitch, velocity and the song's time; the same
// song plays the same bits; with no variation every hit is the same.
#[test]
fn every_hit_is_new_and_the_same_song_the_same() {
    let p = plain(0, &[(VARIATION, 0.5)]);
    let hit = |p: &[f32], clock: f32| {
        let input = |port: usize, _c: usize, t: usize| match port {
            PITCH => 60.0,
            VELOCITY => 0.8,
            GATE => (t < s(0.2)) as i32 as f32,
            CLOCK => clock + t as f32 / SR,
            _ => p[port],
        };
        play::<Modal>(s(0.3), BLOCK, &input).left()
    };
    assert!(hit(&p, 1.0) != hit(&p, 1.25), "two hits at different times differ");
    assert!(hit(&p, 1.0) == hit(&p, 1.0), "the same hit at the same time is the same");
    let a = hit(&p, 1.0);
    let b = hit(&p, 1.25);
    let d = db(peak(&a)) - db(peak(&b));
    assert!(d.abs() < 2.0, "they differ a little, not a lot: {d:.2} dB");
    let none = plain(0, &[(VARIATION, 0.0)]);
    assert!(hit(&none, 1.0) == hit(&none, 1.25), "with no variation every hit is the same");
}

#[test]
fn the_same_whatever_the_block_size() {
    let (_, _, p) = named().remove(2);
    let input = |port: usize, _c: usize, t: usize| match port {
        PITCH => 60.0 + ((t / 7_000) % 3) as f32 * 5.0,
        GATE => (t % 7_000 > 10 && t % 7_000 < 5_000) as i32 as f32,
        VELOCITY => 0.5 + 0.1 * ((t / 7_000) % 4) as f32,
        LEVEL => -3.0 * ((t / 1_100) % 3) as f32,
        TREMOLO => 0.3 + 0.2 * ((t / 1_300) % 3) as f32,
        CLOCK => t as f32 / SR,
        _ => p[port],
    };
    let reference = play::<Modal>(28_000, BLOCK, &input).left();
    assert!(peak(&reference) > 0.01);
    for split in [1, 7, 64] {
        assert!(play::<Modal>(28_000, split, &input).left() == reference, "blocks of {split}");
    }
}

#[test]
fn a_reset_starts_over() {
    let (_, _, mut p) = named().remove(6);
    p[GATE] = 1.0;
    p[PITCH] = 64.0;
    p[CLOCK] = 3.0;
    assert_reset_starts_over::<Modal>(&p, 5_000);
}

#[test]
fn silence_until_a_note() {
    let p = patch(&[]);
    let input = |port: usize, _c: usize, _t: usize| if port == GATE { 0.0 } else { p[port] };
    let out = play::<Modal>(s(0.5), BLOCK, &input);
    assert!(out.left().iter().all(|&v| v == 0.0) && out.active.iter().all(|a| !a));
}

#[test]
fn extreme_settings_never_make_nan() {
    let (_, _, base) = named().remove(2);
    for set in torture(&base, &[PITCH, GATE]) {
        for pitch in [0.0, 60.0, 127.0, f32::NAN] {
            let input = |port: usize, _c: usize, t: usize| match port {
                GATE => ((t / 300) % 2) as f32,
                PITCH => pitch,
                _ => set[port],
            };
            let x = play::<Modal>(2_000, BLOCK, &input).left();
            // All at their loudest a note is +12 dB of level and of resonator over one at −6 dBFS.
            let bad = x.iter().position(|v| !v.is_finite() || v.abs() > 8.0);
            assert_eq!(bad, None, "{set:?} at {pitch}: {:?}", bad.map(|b| x[b]));
        }
    }
}

// ---------------------------------------------------------------- levels

// The bar the instruments' rules set, with the sounds matched in loudness (their phrases within 3 LU
// of each other: `the_mallets_sit_within_3_lu_of_each_other`, crates/editor): one note at velocity
// 0.8 peaks between −20 and −6 dBFS (a short, dry marimba near −11, a long bell near −19, since the
// one that rings longer is as loud with a lower peak), a 4-note chord an octave lower doesn't clip,
// velocity 0 silent, no DC.
#[test]
fn levels_suit_a_mix() {
    for (name, pitch, p) in named() {
        let one = db(peak(&play_notes(&p, &[(pitch, 0.8, 0, s(1.0))], s(1.0))));
        println!("{name}: one note peaks at {one:.1} dBFS");
        if std::env::var("M2_CALIBRATE").is_ok() {
            let low = db(peak(&play_notes(&p, &[(pitch - 12.0, 0.8, 0, s(1.0))], s(1.0))));
            let chord: Vec<_> = [0.0, 4.0, 7.0, 12.0].iter().map(|&d| (pitch - 12.0 + d, 0.8, 0, s(1.0))).collect();
            let pk = db(peak(&play_notes(&p, &chord, s(1.5))));
            let late: Vec<_> =
                [0.0, 4.0, 7.0, 12.0].iter().enumerate().map(|(j, &d)| (pitch - 12.0 + d, 0.8, j * s(0.004), s(1.0))).collect();
            let lk = db(peak(&play_notes(&p, &late, s(1.5))));
            let here: Vec<_> = [0.0, 4.0, 7.0, 12.0].iter().map(|&d| (pitch + d, 0.8, 0, s(1.0))).collect();
            let hk = db(peak(&play_notes(&p, &here, s(1.5))));
            println!("{name}: an octave down {low:.1}, chord {pk:.1}, chord rolled 4 ms {lk:.1}, chord at its pitch {hk:.1}");
            continue;
        }
        assert!((-20.0..=-6.0).contains(&one), "{name}: one note at {pitch} peaks at {one:.1} dBFS");
        let chord: Vec<_> = [0.0, 4.0, 7.0, 12.0].iter().map(|&d| (pitch - 12.0 + d, 0.8, 0, s(1.0))).collect();
        let pk = db(peak(&play_notes(&p, &chord, s(1.5))));
        println!("{name}: a 4-note chord peaks at {pk:.1} dBFS");
        // A struck bar's sound is a few sines, which a chord's notes line up now and then: their
        // peaks add up nearly as one wave (11 dB for 4 notes), where a synth's rich sound adds
        // about 6. So the marimba's and the xylophone's notes, the peakiest, set how loud the
        // pack is: their chords come near full scale, never past.
        assert!(pk < 0.0, "{name}: a chord peaks at {pk:.1} dBFS");
        assert_eq!(peak(&play_notes(&p, &[(pitch, 0.0, 0, s(0.3))], s(0.3))), 0.0, "{name}: velocity 0 is silent");
        let x = play_notes(&p, &[(pitch - 12.0, 1.0, 0, s(1.0))], s(1.0));
        let m = dc(&x[s(0.05)..]);
        assert!(m.abs() < 1e-4, "{name}: DC {m:e}");
    }
}

// PACK-38: a kalimba's buzz rattles: noise as its note peaks, which brings highs a plain tine lacks.
#[test]
fn the_buzz_rattles() {
    let highs = |buzz: f32| {
        let x = held(SR, &plain(6, &[(BUZZ, buzz)]), 60.0, 0.6);
        let spec = spectrum(&x[s(0.05)..], SR);
        spec.iter().filter(|s| s.0 > 3_000.0).map(|s| s.1).sum::<f64>() / spec.iter().map(|s| s.1).sum::<f64>()
    };
    assert!(highs(1.0) > 10.0 * highs(0.0), "{:e} with the buzz, {:e} without", highs(1.0), highs(0.0));
}

// ---------------------------------------------------------------- no allocation

mod counting {
    //! A count of what this thread allocates and frees.
    use std::alloc::{GlobalAlloc, Layout, System};
    use std::cell::Cell;

    thread_local! {
        static HERE: Cell<u64> = const { Cell::new(0) };
    }

    pub struct Counting;

    fn count() {
        let _ = HERE.try_with(|c| c.set(c.get() + 1));
    }

    unsafe impl GlobalAlloc for Counting {
        unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
            count();
            unsafe { System.alloc(layout) }
        }
        unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
            count();
            unsafe { System.dealloc(ptr, layout) }
        }
        unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
            count();
            unsafe { System.realloc(ptr, layout, size) }
        }
    }

    #[global_allocator]
    static COUNTING: Counting = Counting;

    /// What this thread has allocated and freed so far.
    pub fn here() -> u64 {
        HERE.with(Cell::get)
    }
}

// PACK-38, ABI-5: a voice allocates nothing while it plays: every material, the motor, the damper,
// the buzz, a note again, a reset.
#[test]
fn no_allocation_while_playing() {
    let mut host = Host::<Modal>::new(SR, BLOCK as u32, 2);
    let p = patch(&[(RESONATOR, 1.0), (TREMOLO, 0.5), (DAMPER, 0.5), (BUZZ, 0.5)]);
    let before = counting::here();
    for b in 0..900 {
        for (port, v) in p.iter().enumerate() {
            host.port_mut(port).fill(*v);
        }
        host.port_mut(GATE).fill(if b % 100 < 70 { 1.0 } else { 0.0 });
        host.port_mut(PITCH).fill(40.0 + (b % 37) as f32);
        host.port_mut(MATERIAL).fill((b / 100) as f32);
        host.port_mut(CLOCK).fill(b as f32 * 0.01);
        host.process(BLOCK as u32);
        if b == 450 {
            host.reset();
        }
    }
    assert_eq!(counting::here() - before, 0, "it allocated or freed while it played");
}

// ---------------------------------------------------------------- what a voice costs

// What one voice costs, natively, in nanoseconds a sample: printed, judged by no bound (a test that
// judges speed belongs to the nightly tier). `cargo test --release -p m2-mallets-kernels cost --
// --ignored --nocapture`.
#[test]
#[ignore]
fn cost() {
    for (name, pitch, p) in named() {
        let mut host = Host::<Modal>::new(SR, BLOCK as u32, 2);
        let blocks = 48_000 * 20 / BLOCK;
        let start = std::time::Instant::now();
        for b in 0..blocks {
            for (port, v) in p.iter().enumerate() {
                host.port_mut(port).fill(*v);
            }
            host.port_mut(PITCH).fill(pitch);
            // A note struck every half second, held, so the voice always rings.
            host.port_mut(GATE).fill(if b % 188 == 0 { 0.0 } else { 1.0 });
            host.port_mut(CLOCK).fill(b as f32 * BLOCK as f32 / SR);
            host.process(BLOCK as u32);
        }
        let ns = start.elapsed().as_nanos() as f64 / (blocks * BLOCK) as f64;
        println!("{name}: {ns:.1} ns a sample, a voice ({:.2} % of a core at 48 kHz)", ns * 48_000.0 / 1e7);
    }
}
