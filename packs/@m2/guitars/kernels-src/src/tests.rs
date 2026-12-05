//! Native tests of the string and the amp: the string's pitch, its decay, its pluck and pick
//! position, its stiffness, its damper, a bend; the named sounds' levels; then what every kernel
//! guarantees (no allocation while it plays, the same bits however its blocks are split, a reset
//! that starts over, nothing broken by any input).

use m2_dsp::testing::*;
use m2_dsp::voice::{clampf, hz};
use m2_kernel::Host;

use super::*;

const MANIFEST: &str = include_str!("../../m2pkg.toml");

const NAMES: [&str; INPUTS] = [
    "pitch",
    "gate",
    "velocity",
    "pluck",
    "position",
    "brightness",
    "decay",
    "stiffness",
    "body",
    "pickup",
    "mute",
    "course",
    "detune",
    "strum",
    "buzz",
    "sympathetic",
    "release",
    "vel_amount",
    "level",
    "wheel",
];

// The menus' places, as the manifest lists them.
const FINGER: f32 = 0.0;
const PICK: f32 = 1.0;
const SLAP: f32 = 2.0;
const NONE: f32 = 0.0;
const DREADNOUGHT: f32 = 1.0;
const CLASSICAL: f32 = 2.0;
const SMALL: f32 = 3.0;
const BANJO: f32 = 4.0;
const HARP: f32 = 5.0;
const UPRIGHT: f32 = 6.0;
const OCTAVE: f32 = 1.0;
const UNISON: f32 = 2.0;

/// The manifest's defaults, with `changes` applied.
fn patch(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut p = defaults_in(MANIFEST, "string", &NAMES);
    for &(port, v) in changes {
        p[port] = v;
    }
    p
}

/// A bare string: no body, heard at the bridge, not stiff.
fn bare(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut p = patch(&[(BODY, NONE), (PICKUP, 0.0), (STIFFNESS, 0.0)]);
    for &(port, v) in changes {
        p[port] = v;
    }
    p
}

/// Notes `(pitch, velocity, start, end)` at `sr`, each its own voice, summed (as `poly` would).
fn notes_at(sr: f32, patch: &[f32], notes: &[(f32, f32, usize, usize)], frames: usize) -> Vec<f32> {
    let mut sum = vec![0.0; frames];
    for &(pitch, velocity, on, off) in notes {
        let input = |p: usize, _c: usize, t: usize| match p {
            PITCH => pitch,
            VELOCITY => velocity,
            GATE => (t >= on && t < off) as i32 as f32,
            _ => patch[p],
        };
        for (s, x) in sum.iter_mut().zip(play_at::<GuitarString>(sr, 2, frames, BLOCK, &input).left()) {
            *s += x;
        }
    }
    sum
}

/// One note held from the first sample at 48 kHz.
fn note(patch: &[f32], pitch: f32, velocity: f32, frames: usize) -> Vec<f32> {
    notes_at(SR, patch, &[(pitch, velocity, 0, frames)], frames)
}

fn cents(f: f64, want: f64) -> f64 {
    1200.0 * (f / want).log2()
}

/// The partial near `f` heard through windows of 8 of its periods (Hann), a period apart, from
/// sample `from` to `to`: each window's (time in seconds, phase, magnitude).
fn demodulated(x: &[f32], sr: f32, f: f64, from: usize, to: usize) -> Vec<(f64, f64, f64)> {
    let period = sr as f64 / f;
    let win = (8.0 * period).round() as usize;
    let hop = (period.round() as usize).max(1);
    let w: Vec<f64> = (0..win).map(|i| 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / win as f64).cos()).collect();
    let mut out = vec![];
    let mut start = from;
    while start + win <= to.min(x.len()) {
        let (mut re, mut im) = (0.0, 0.0);
        for (i, wi) in w.iter().enumerate() {
            let n = start + i;
            let a = std::f64::consts::TAU * f * n as f64 / sr as f64;
            re += wi * x[n] as f64 * a.cos();
            im -= wi * x[n] as f64 * a.sin();
        }
        out.push(((start + win / 2) as f64 / sr as f64, im.atan2(re), (re * re + im * im).sqrt()));
        start += hop;
    }
    out
}

/// A least-squares line's slope through `(x, y)`.
fn slope(points: &[(f64, f64)]) -> f64 {
    let n = points.len() as f64;
    let (mx, my) = (points.iter().map(|p| p.0).sum::<f64>() / n, points.iter().map(|p| p.1).sum::<f64>() / n);
    let num: f64 = points.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum();
    let den: f64 = points.iter().map(|p| (p.0 - mx) * (p.0 - mx)).sum();
    num / den
}

/// The frequency of the partial near `f`, from how fast its phase turns between `from` and `to`.
fn measured_hz(x: &[f32], sr: f32, f: f64, from: usize, to: usize) -> f64 {
    let d = demodulated(x, sr, f, from, to);
    assert!(d.len() > 8, "too short to measure");
    let mut unwrapped = vec![(d[0].0, d[0].1)];
    for k in 1..d.len() {
        let last = unwrapped[k - 1].1;
        let mut p = d[k].1;
        while p - last > std::f64::consts::PI {
            p -= std::f64::consts::TAU;
        }
        while p - last < -std::f64::consts::PI {
            p += std::f64::consts::TAU;
        }
        unwrapped.push((d[k].0, p));
    }
    f + slope(&unwrapped) / std::f64::consts::TAU
}

/// How long the partial near `f` takes to fall 60 dB, from its fall between `from` and `to`.
fn t60(x: &[f32], sr: f32, f: f64, from: usize, to: usize) -> f64 {
    let d = demodulated(x, sr, f, from, to);
    let db: Vec<(f64, f64)> = d.iter().map(|&(t, _, m)| (t, 20.0 * m.max(1e-30).log10())).collect();
    -60.0 / slope(&db)
}

/// The power of a partial at `f`, in dB: all in the window's main lobe about it (8 bins each way).
fn power_at(spec: &[(f64, f64)], f: f64) -> f64 {
    let bin = spec[1].0;
    let p: f64 = spec.iter().filter(|s| (s.0 - f).abs() <= 8.0 * bin).map(|s| s.1).sum();
    10.0 * p.max(1e-300).log10()
}

// ---------------------------------------------------------------- pitch

// PACK-39: a note plays at its pitch within 1 cent from E1 to E6, at 44.1, 48 and 96 kHz: bare, on
// a body, stiff and palm-muted (each moves the loop's delay, which the tuning takes in).
#[test]
fn a_note_plays_at_its_pitch_within_a_cent_from_e1_to_e6() {
    let setups: [(&str, Vec<f32>); 4] = [
        ("bare", bare(&[])),
        ("dreadnought", patch(&[(BODY, DREADNOUGHT)])),
        ("stiff", bare(&[(STIFFNESS, 0.5)])),
        ("muted", bare(&[(MUTE, 0.6), (BRIGHTNESS, 0.9)])),
    ];
    for sr in [44_100.0f32, 48_000.0, 96_000.0] {
        for (name, p) in &setups {
            for pitch in (28..=88).step_by(5) {
                let want = hz(pitch as f32) as f64;
                let frames = (1.0 * sr) as usize;
                let x = notes_at(sr, p, &[(pitch as f32, 0.8, 0, frames)], frames);
                // From 0.15 s, once the pluck has gone round.
                let got = measured_hz(&x, sr, want, (0.15 * sr) as usize, frames);
                let c = cents(got, want);
                assert!(c.abs() < 1.0, "{name}, note {pitch} at {sr} Hz: {got:.4} Hz, {c:+.3} cents off");
            }
        }
    }
}

// PACK-39: a bend moves the string's length smoothly. Bending a mellow note up a tone adds no more
// of a top end than the note has held still (a delay that moves in steps, or jumps a sample at a
// time, sprays the highs), and it lands on its new pitch.
#[test]
fn a_bend_has_no_zipper_and_lands_in_tune() {
    for sr in [44_100.0f32, 48_000.0, 96_000.0] {
        let p = bare(&[(PLUCK, FINGER), (BRIGHTNESS, 0.1), (DECAY, 10.0)]);
        let (from, to) = ((0.3 * sr) as usize, (0.8 * sr) as usize);
        let frames = (1.4 * sr) as usize;
        let play = |bend: bool| {
            let p = p.clone();
            play_at::<GuitarString>(sr, 2, frames, BLOCK, &move |port, _, t| match port {
                PITCH => {
                    if !bend {
                        57.0
                    } else {
                        57.0 + 2.0 * ((t.max(from) - from) as f32 / (to - from) as f32).min(1.0)
                    }
                }
                GATE => 1.0,
                _ => p[port],
            })
            .left()
        };
        let (bent, still) = (play(true), play(false));
        // A 4th difference: little but the highs.
        let highs = |x: &[f32], a: usize, b: usize| {
            (a..b).map(|i| ((x[i] - 4.0 * x[i - 1] + 6.0 * x[i - 2] - 4.0 * x[i - 3] + x[i - 4]) as f64).powi(2)).sum::<f64>()
                / (a..b).map(|i| (x[i] as f64).powi(2)).sum::<f64>()
        };
        let (h_bent, h_still) = (highs(&bent, from + 100, to), highs(&still, from + 100, to));
        let rise = 10.0 * (h_bent / h_still).log10();
        assert!(rise < 3.0, "{sr} Hz: the bend's highs are {rise:.1} dB over the still note's");
        let landed = measured_hz(&bent, sr, hz(59.0) as f64, (0.85 * sr) as usize, frames);
        let c = cents(landed, hz(59.0) as f64);
        assert!(c.abs() < 1.0, "{sr} Hz: the bend lands {c:+.3} cents off");
    }
}

// PACK-39: the mod wheel's vibrato is as smooth as a bend.
#[test]
fn the_wheels_vibrato_is_smooth() {
    let p = bare(&[(PLUCK, FINGER), (BRIGHTNESS, 0.1), (DECAY, 10.0)]);
    let play = |wheel: f32| {
        let p = p.clone();
        play_at::<GuitarString>(SR, 2, s(1.0), BLOCK, &move |port, _, _| match port {
            PITCH => 57.0,
            GATE => 1.0,
            WHEEL => wheel,
            _ => p[port],
        })
        .left()
    };
    let (vib, still) = (play(1.0), play(0.0));
    let highs = |x: &[f32]| {
        (s(0.3)..s(0.9)).map(|i| ((x[i] - 4.0 * x[i - 1] + 6.0 * x[i - 2] - 4.0 * x[i - 3] + x[i - 4]) as f64).powi(2)).sum::<f64>()
            / (s(0.3)..s(0.9)).map(|i| (x[i] as f64).powi(2)).sum::<f64>()
    };
    let rise = 10.0 * (highs(&vib) / highs(&still)).log10();
    assert!(rise < 3.0, "the vibrato's highs are {rise:.1} dB over the still note's");
    // And it moves the pitch: the phase wanders away from a steady tone's.
    let d = demodulated(&vib, SR, hz(57.0) as f64, s(0.3), s(0.9));
    let swing = d.iter().map(|x| x.1).fold(f64::MIN, f64::max) - d.iter().map(|x| x.1).fold(f64::MAX, f64::min);
    assert!(swing > 0.5, "the vibrato moves the phase {swing:.2} radians");
}

// ---------------------------------------------------------------- decay and damping

// PACK-39: a note rings for its decay at middle C (to -60 dB, its fundamental), a low note longer
// and a high one shorter, and its highs die sooner than its fundamental.
#[test]
fn a_low_note_rings_longer_and_the_highs_die_first() {
    let p = bare(&[(DECAY, 4.0)]);
    let ring = |pitch: f32| {
        let x = note(&p, pitch, 0.8, s(3.0));
        t60(&x, SR, hz(pitch) as f64, s(0.3), s(3.0))
    };
    let c4 = ring(60.0);
    assert!((c4 / 4.0 - 1.0).abs() < 0.1, "middle C rings {c4:.2} s, not 4");
    let (e2, e4, e6) = (ring(40.0), ring(64.0), ring(88.0));
    assert!(e2 > e4 && e4 > e6, "E2 {e2:.2} s, E4 {e4:.2}, E6 {e6:.2}");
    let want_e2 = 4.0 * (hz(60.0) / hz(40.0)).sqrt() as f64;
    assert!((e2 / want_e2 - 1.0).abs() < 0.15, "E2 rings {e2:.2} s, not {want_e2:.2}");
    let x = note(&p, 45.0, 0.8, s(3.0));
    let (one, eighth) = (t60(&x, SR, 110.0, s(0.3), s(2.0)), t60(&x, SR, 880.0, s(0.3), s(2.0)));
    assert!(eighth < 0.6 * one, "the 8th harmonic rings {eighth:.2} s, the 1st {one:.2}");
}

// PACK-39: brightness keeps the highs ringing longer.
#[test]
fn brightness_keeps_the_highs_longer() {
    let late = |b: f32| {
        let x = note(&bare(&[(BRIGHTNESS, b)]), 45.0, 0.8, s(1.5));
        centroid(&x[s(0.5)..s(1.5)], SR)
    };
    assert!(late(0.9) > 1.3 * late(0.2), "{:.0} Hz against {:.0}", late(0.9), late(0.2));
}

// PACK-39: a palm mute damps the string while it plays.
#[test]
fn a_palm_mute_damps_the_string() {
    let ring = |mute: f32| {
        let x = note(&bare(&[(MUTE, mute)]), 52.0, 0.8, s(2.0));
        t60(&x, SR, hz(52.0) as f64, s(0.1), s(0.6))
    };
    let (open, muted) = (ring(0.0), ring(1.0));
    assert!(muted < 0.1 * open, "muted rings {muted:.2} s, open {open:.2}");
}

// PACK-39: at note off the string is damped over its release, with no click, to exact silence; the
// voice is then not active. And a note held until it dies ends the same way.
#[test]
fn the_damper_ends_in_exact_silence_without_a_click() {
    for release in [0.01, 0.12, 1.0] {
        let off = s(0.5);
        let p = patch(&[(RELEASE, release)]);
        let played = play::<GuitarString>(off + s(3.0 * release + 0.5), BLOCK, &|port, _, t| match port {
            PITCH => 52.0,
            GATE => (t < off) as i32 as f32,
            _ => p[port],
        });
        let x = played.left();
        let last = last_sound(&x).expect("it sounded");
        assert!(
            last < off + s(2.0 * release + 0.08),
            "release {release}: the last sound is {:.3} s after the off",
            (last - off) as f32 / SR
        );
        assert!(peak(&x[last.saturating_sub(s(0.005))..=last]) < 2e-5, "release {release}: it was cut, not let die");
        assert!(played.active[off + 10] && !played.active[last + 1], "release {release}: active while it rings, then not");
        let click = high_rise(&x, off);
        assert!(click < 3.0, "release {release}: the off adds {click:.1} dB of highs");
        assert!(x.iter().all(|&v| v == 0.0 || v.abs() >= f32::MIN_POSITIVE));
    }
    let x = note(&bare(&[(DECAY, 0.3)]), 64.0, 0.8, s(3.0));
    assert!(last_sound(&x).unwrap() < s(1.0), "a held note that dies ends: {:.2} s", last_sound(&x).unwrap() as f32 / SR);
}

// PACK-39: a note struck again on a ringing voice damps it over 3 ms first, so the old note doesn't
// go on under the new one, and nothing breaks.
#[test]
fn a_note_struck_again_damps_the_old_one_first() {
    let p = bare(&[(DECAY, 10.0)]);
    let x = play::<GuitarString>(s(1.5), BLOCK, &|port, _, t| match port {
        PITCH => {
            if t < s(0.5) {
                40.0
            } else {
                64.0
            }
        }
        GATE => (t != s(0.5)) as i32 as f32,
        _ => p[port],
    })
    .left();
    assert!(x.iter().all(|v| v.is_finite()));
    let spec = spectrum(&x[s(0.7)..], SR);
    let (old, new) = (power_at(&spec, hz(40.0) as f64), power_at(&spec, hz(64.0) as f64));
    assert!(new - old > 40.0, "the old note is {:.1} dB under the new", new - old);
}

// ---------------------------------------------------------------- the pluck

// PACK-39: a string plucked 1/k of its length from the bridge has almost no k-th harmonic (the pick
// position's comb), at least 20 dB under its two neighbours, as a note starts.
#[test]
fn the_pick_position_leaves_out_its_harmonic() {
    for sr in [44_100.0f32, 48_000.0, 96_000.0] {
        for (position, k) in [(0.5, 2usize), (1.0 / 3.0, 3), (0.25, 4), (0.2, 5), (1.0 / 7.0, 7)] {
            for pitch in [45.0f32, 57.0] {
                let p = bare(&[(POSITION, position), (BRIGHTNESS, 0.8)]);
                let x = notes_at(sr, &p, &[(pitch, 0.8, 0, (1.0 * sr) as usize)], (1.0 * sr) as usize);
                let spec = spectrum(&x[(0.02 * sr) as usize..], sr);
                let f = hz(pitch) as f64;
                let at = |h: usize| power_at(&spec, h as f64 * f);
                let gap = 0.5 * (at(k - 1) + at(k + 1)) - at(k);
                assert!(gap > 20.0, "{sr} Hz, note {pitch}, plucked at {position:.3}: harmonic {k} only {gap:.1} dB under its neighbours");
            }
        }
    }
}

// PACK-39: velocity brightens the pluck, not only its level, for each pluck.
#[test]
fn a_harder_pluck_is_brighter_and_louder() {
    for pluck in [FINGER, PICK, SLAP] {
        for pitch in [40.0, 64.0] {
            let p = patch(&[(PLUCK, pluck)]);
            let (soft, hard) = (note(&p, pitch, 0.3, s(0.4)), note(&p, pitch, 1.0, s(0.4)));
            let (cs, ch) = (centroid(&soft[..s(0.3)], SR), centroid(&hard[..s(0.3)], SR));
            assert!(ch > 1.25 * cs, "pluck {pluck}, note {pitch}: centroid {cs:.0} Hz soft, {ch:.0} hard");
            assert!(db(peak(&hard)) - db(peak(&soft)) > 8.0, "pluck {pluck}, note {pitch}: hard is not louder");
        }
    }
    assert_eq!(peak(&note(&patch(&[]), 52.0, 0.0, s(0.3))), 0.0, "velocity 0 is silent");
}

// PACK-39: the slap's snap is bright and its pick's click brighter than a finger.
#[test]
fn the_plucks_differ_as_their_names_say() {
    let bright = |pluck: f32| centroid(&note(&patch(&[(PLUCK, pluck)]), 40.0, 0.8, s(0.3))[..s(0.1)], SR);
    let (finger, pick, slap) = (bright(FINGER), bright(PICK), bright(SLAP));
    assert!(pick > 1.3 * finger, "pick {pick:.0} Hz, finger {finger:.0}");
    assert!(slap > 1.3 * finger, "slap {slap:.0} Hz, finger {finger:.0}");
}

// ---------------------------------------------------------------- stiffness

/// The partial the stiffness is met at, as the kernel picks it.
fn reference_partial(f0: f64, sr: f64) -> usize {
    ((4000.0f64.min(0.25 * sr) / f0).floor() as usize).clamp(2, 40)
}

// PACK-39: a stiff string's partials rise above its harmonics, fₙ = n f₀ √(1 + B n²) with
// B = 0.0004 × stiffness, met at the reference partial within 3 cents; the partials below rise
// one after another; a string with no stiffness is harmonic.
#[test]
fn stiffness_raises_the_upper_partials_as_declared() {
    for (pitch, stiffness) in [(45.0f32, 0.25f32), (57.0, 1.0), (52.0, 0.5), (40.0, 0.1)] {
        let p = bare(&[(STIFFNESS, stiffness), (BRIGHTNESS, 1.0), (DECAY, 20.0), (POSITION, 0.137)]);
        let x = note(&p, pitch, 1.0, s(1.5));
        let spec = spectrum(&x[s(0.05)..], SR);
        let f0 = hz(pitch) as f64;
        let b = 0.0004 * stiffness as f64;
        let n_ref = reference_partial(f0, SR as f64);
        let partial = |n: usize| {
            let want = n as f64 * f0 * (1.0 + b * (n * n) as f64).sqrt();
            let lo = want - 0.3 * f0;
            let hi = want + 0.3 * f0;
            let (k, _) = spec
                .iter()
                .enumerate()
                .filter(|(_, s)| s.0 >= lo && s.0 <= hi)
                .fold((0, 0.0), |m, (k, s)| if s.1 > m.1 { (k, s.1) } else { m });
            let (a, bb, c) = (spec[k - 1].1.ln(), spec[k].1.ln(), spec[k + 1].1.ln());
            (k as f64 + 0.5 * (a - c) / (a - 2.0 * bb + c)) * spec[1].0
        };
        // Against the stretched string's own fundamental.
        let one = partial(1);
        let got = cents(partial(n_ref), n_ref as f64 * one);
        let want = cents((1.0 + b * (n_ref * n_ref) as f64).sqrt(), (1.0 + b).sqrt());
        assert!((got - want).abs() < 3.0, "note {pitch}, stiffness {stiffness}: partial {n_ref} is {got:+.2} cents, not {want:+.2}");
        let mut last = -1.0;
        for n in 2..=n_ref {
            let c = cents(partial(n), n as f64 * one);
            assert!(c > last - 0.5, "note {pitch}, stiffness {stiffness}: partial {n} at {c:+.2} cents, under {last:+.2}");
            last = c;
        }
    }
    let x = note(&bare(&[(BRIGHTNESS, 1.0), (DECAY, 20.0), (POSITION, 0.137)]), 45.0, 1.0, s(1.5));
    let spec = spectrum(&x[s(0.05)..], SR);
    for n in [2, 5, 10, 20] {
        let f = peak_hz(&x[s(0.05)..], SR, (n as f64 - 0.3) * 110.0, (n as f64 + 0.3) * 110.0);
        let c = cents(f, n as f64 * 110.0);
        assert!(c.abs() < 1.5, "no stiffness: partial {n} is {c:+.2} cents off");
        assert!(power_at(&spec, f) > -200.0);
    }
}

// ---------------------------------------------------------------- body, pickup, courses, sitar

// PACK-39: each body colours the pluck in its own way, and none plays every note.
#[test]
fn each_body_has_its_own_colour() {
    let mut seen: Vec<(f32, f64)> = vec![];
    for body in [NONE, DREADNOUGHT, CLASSICAL, SMALL, BANJO, HARP, UPRIGHT] {
        let x = note(&patch(&[(BODY, body)]), 40.0, 0.8, s(0.5));
        assert!(peak(&x) > 0.03, "body {body} plays");
        let c = centroid(&x[..s(0.2)], SR);
        assert!(seen.iter().all(|&(_, other)| (c / other - 1.0).abs() > 0.02), "body {body}: centroid {c:.0} Hz, like another's: {seen:?}");
        seen.push((body, c));
    }
}

// PACK-39: a pickup near the bridge is thinner and brighter than one near the neck.
#[test]
fn a_bridge_pickup_is_brighter_than_a_neck_pickup() {
    let bright = |pickup: f32| centroid(&note(&patch(&[(BODY, NONE), (PICKUP, pickup)]), 45.0, 0.8, s(1.0))[s(0.05)..], SR);
    let (bridge, neck) = (bright(0.07), bright(0.25));
    assert!(bridge > 1.3 * neck, "bridge {bridge:.0} Hz, neck {neck:.0}");
}

// PACK-39: an octave course adds a string an octave up; a unison course a second string, detuned,
// plucked `strum` later. The first string plays the same bits either way, so what a course adds is
// the course's sound less the single string's: the second string alone.
#[test]
fn a_course_adds_its_second_string() {
    let one = note(&bare(&[]), 45.0, 0.8, s(1.0));
    for (course, detune, want) in
        [(OCTAVE, 0.0, 220.0), (OCTAVE, 10.0, 220.0 * (10.0f64 / 1200.0).exp2()), (UNISON, 20.0, 110.0 * (20.0f64 / 1200.0).exp2())]
    {
        let two = note(&bare(&[(COURSE, course), (DETUNE, detune), (STRUM, 0.01)]), 45.0, 0.8, s(1.0));
        assert!(one[..s(0.0099)] == two[..s(0.0099)], "the second string waits for its strum");
        let second: Vec<f32> = two.iter().zip(&one).map(|(a, b)| a - b).collect();
        let f = peak_hz(&second[s(0.05)..], SR, 50.0, 2_000.0);
        assert!(cents(f, want).abs() < 2.0, "course {course}, detune {detune}: the second string at {f:.2} Hz, not {want:.2}");
        let spec = spectrum(&second[s(0.05)..], SR);
        if course == OCTAVE {
            let under = power_at(&spec, 110.0) - power_at(&spec, f);
            assert!(under < -40.0, "an octave string has nothing at the note: {under:.1} dB");
        }
    }
}

// PACK-39: the sitar's bridge buzzes, which keeps its sound bright as it rings; its sympathetic
// strings ring on, along the octave, after its note is damped.
#[test]
fn the_sitars_bridge_buzzes_and_its_strings_ring_along() {
    let late = |buzz: f32| centroid(&note(&bare(&[(BUZZ, buzz), (DECAY, 6.0)]), 50.0, 0.8, s(1.5))[s(0.5)..s(1.5)], SR);
    assert!(late(1.0) > 1.5 * late(0.0), "buzz {:.0} Hz, none {:.0}", late(1.0), late(0.0));
    let after = |sym: f32| {
        let p = bare(&[(SYMPATHETIC, sym), (RELEASE, 0.05)]);
        let x = notes_at(SR, &p, &[(50.0, 0.8, 0, s(1.0))], s(1.6));
        rms(&x[s(1.3)..s(1.6)])
    };
    assert!(db(after(1.0)) - db(after(0.0).max(1e-9)) > 20.0, "ringing on: {:.1} dB against {:.1}", db(after(1.0)), db(after(0.0)));
}

// The rules for every instrument: no aliasing on high notes. The string is linear (its pluck, its
// loop and its body are all filters), so nothing folds back; the sitar's buzz, a rectifier, could.
// What folds back from above Nyquist lands anywhere, below the fundamental too, where a string has
// nothing: there, from C7 to C8, it holds less than -70 dB of the note. (Not between the partials:
// a high note's loop filter bends its upper partials a few cents off the harmonics, as a real
// string's stiffness does.)
#[test]
fn a_high_note_folds_nothing_below_its_fundamental() {
    for (name, p) in [
        ("string", bare(&[(PLUCK, PICK), (BRIGHTNESS, 1.0)])),
        ("electric", bare(&[(PICKUP, 0.07), (PLUCK, PICK), (BRIGHTNESS, 1.0)])),
        ("sitar", bare(&[(PLUCK, PICK), (BUZZ, 1.0), (BRIGHTNESS, 1.0)])),
    ] {
        for pitch in [96.0, 103.0, 108.0] {
            let x = note(&p, pitch, 1.0, s(1.2));
            let spec = spectrum(&x[s(0.1)..], SR);
            let f0 = hz(pitch) as f64;
            let total: f64 = spec.iter().map(|s| s.1).sum();
            let below: f64 = spec.iter().filter(|s| s.0 > 25.0 && s.0 < 0.8 * f0).map(|s| s.1).sum();
            let folded = 10.0 * (below.max(1e-300) / total).log10();
            println!("{name} at {pitch}: {folded:.1} dB below its fundamental");
            assert!(folded < -70.0, "{name} at {pitch}: {folded:.1} dB below its fundamental");
        }
    }
}

// ---------------------------------------------------------------- levels

/// A named sound, as its TypeScript plays it (src/index.ts): the string's patch at the sound's own
/// defaults, the amp after it (drive and level in dB) where it has one, and a pitch it is played at.
struct Sound {
    name: &'static str,
    patch: Vec<f32>,
    amp: Option<(f32, f32)>,
    pitch: f32,
}

/// Every named sound of the pack. Kept the same as src/index.ts by hand: a level changed there is
/// changed here.
fn sounds() -> Vec<Sound> {
    let sound = |name, changes: &[(usize, f32)], pitch| Sound { name, patch: patch(changes), amp: None, pitch };
    let mut all = vec![
        sound(
            "acoustic",
            &[
                (PLUCK, PICK),
                (BODY, DREADNOUGHT),
                (STIFFNESS, 0.08),
                (POSITION, 0.16),
                (BRIGHTNESS, 0.5),
                (DECAY, 5.0),
                (VEL_AMOUNT, 0.6),
                (LEVEL, ACOUSTIC),
            ],
            52.0,
        ),
        sound(
            "nylon",
            &[(PLUCK, FINGER), (BODY, CLASSICAL), (POSITION, 0.2), (BRIGHTNESS, 0.45), (DECAY, 3.0), (VEL_AMOUNT, 0.65), (LEVEL, NYLON)],
            52.0,
        ),
        sound(
            "electric",
            &[
                (PLUCK, PICK),
                (BODY, NONE),
                (PICKUP, 0.12),
                (STIFFNESS, 0.05),
                (POSITION, 0.18),
                (BRIGHTNESS, 0.5),
                (DECAY, 5.0),
                (VEL_AMOUNT, 0.6),
                (LEVEL, ELECTRIC),
            ],
            52.0,
        ),
        sound(
            "12-string",
            &[
                (PLUCK, PICK),
                (BODY, DREADNOUGHT),
                (COURSE, OCTAVE),
                (DETUNE, 2.0),
                (STRUM, 0.006),
                (STIFFNESS, 0.08),
                (POSITION, 0.16),
                (BRIGHTNESS, 0.55),
                (DECAY, 5.0),
                (VEL_AMOUNT, 0.6),
                (LEVEL, TWELVE),
            ],
            52.0,
        ),
        sound(
            "bass",
            &[
                (PLUCK, FINGER),
                (BODY, NONE),
                (PICKUP, 0.15),
                (STIFFNESS, 0.2),
                (POSITION, 0.2),
                (BRIGHTNESS, 0.45),
                (DECAY, 5.0),
                (VEL_AMOUNT, 0.5),
                (LEVEL, BASS),
            ],
            33.0,
        ),
        sound(
            "pick bass",
            &[
                (PLUCK, PICK),
                (BODY, NONE),
                (PICKUP, 0.12),
                (STIFFNESS, 0.2),
                (POSITION, 0.15),
                (BRIGHTNESS, 0.55),
                (DECAY, 4.0),
                (VEL_AMOUNT, 0.5),
                (LEVEL, PICK_BASS),
            ],
            33.0,
        ),
        sound(
            "slap",
            &[
                (PLUCK, SLAP),
                (BODY, NONE),
                (PICKUP, 0.1),
                (STIFFNESS, 0.25),
                (POSITION, 0.12),
                (BRIGHTNESS, 0.7),
                (DECAY, 3.0),
                (VEL_AMOUNT, 0.55),
                (LEVEL, SLAP_BASS),
            ],
            33.0,
        ),
        sound(
            "upright",
            &[
                (PLUCK, FINGER),
                (BODY, UPRIGHT),
                (STIFFNESS, 0.05),
                (POSITION, 0.25),
                (BRIGHTNESS, 0.25),
                (DECAY, 2.0),
                (VEL_AMOUNT, 0.6),
                (LEVEL, UPRIGHT_BASS),
            ],
            33.0,
        ),
        sound(
            "harp",
            &[
                (PLUCK, FINGER),
                (BODY, HARP),
                (POSITION, 0.3),
                (BRIGHTNESS, 0.5),
                (DECAY, 4.5),
                (RELEASE, 0.8),
                (VEL_AMOUNT, 0.6),
                (LEVEL, HARP_LEVEL),
            ],
            64.0,
        ),
        sound(
            "banjo",
            &[
                (PLUCK, PICK),
                (BODY, BANJO),
                (STIFFNESS, 0.05),
                (POSITION, 0.12),
                (BRIGHTNESS, 0.75),
                (DECAY, 1.5),
                (VEL_AMOUNT, 0.55),
                (LEVEL, BANJO_LEVEL),
            ],
            64.0,
        ),
        sound(
            "mandolin",
            &[
                (PLUCK, PICK),
                (BODY, SMALL),
                (COURSE, UNISON),
                (DETUNE, 3.0),
                (STRUM, 0.002),
                (STIFFNESS, 0.05),
                (POSITION, 0.14),
                (BRIGHTNESS, 0.7),
                (DECAY, 1.8),
                (VEL_AMOUNT, 0.55),
                (LEVEL, MANDOLIN),
            ],
            67.0,
        ),
        sound(
            "ukulele",
            &[(PLUCK, FINGER), (BODY, SMALL), (POSITION, 0.22), (BRIGHTNESS, 0.45), (DECAY, 2.0), (VEL_AMOUNT, 0.6), (LEVEL, UKULELE)],
            67.0,
        ),
        sound(
            "sitar",
            &[
                (PLUCK, PICK),
                (BODY, DREADNOUGHT),
                (POSITION, 0.14),
                (BRIGHTNESS, 0.55),
                (BUZZ, 0.7),
                (SYMPATHETIC, 0.6),
                (DECAY, 6.0),
                (VEL_AMOUNT, 0.55),
                (LEVEL, SITAR),
            ],
            50.0,
        ),
        sound(
            "koto",
            &[(PLUCK, PICK), (BODY, CLASSICAL), (POSITION, 0.08), (BRIGHTNESS, 0.75), (DECAY, 3.0), (VEL_AMOUNT, 0.6), (LEVEL, KOTO)],
            62.0,
        ),
        sound("plucked string", &[(LEVEL, -6.5)], 52.0),
    ];
    all.push(Sound {
        amp: Some((20.0, CRUNCH_AMP)),
        ..sound(
            "crunch",
            &[
                (PLUCK, PICK),
                (BODY, NONE),
                (PICKUP, 0.08),
                (STIFFNESS, 0.05),
                (POSITION, 0.15),
                (BRIGHTNESS, 0.6),
                (DECAY, 6.0),
                (VEL_AMOUNT, 0.4),
                (LEVEL, CRUNCH),
            ],
            52.0,
        )
    });
    all
}

// The named sounds' levels in dB, as src/index.ts sets them.
const ACOUSTIC: f32 = -6.5;
const NYLON: f32 = -1.0;
const ELECTRIC: f32 = -2.5;
const TWELVE: f32 = -11.0;
const BASS: f32 = -2.0;
const PICK_BASS: f32 = -4.0;
const SLAP_BASS: f32 = -3.0;
const UPRIGHT_BASS: f32 = 0.0;
const HARP_LEVEL: f32 = -1.0;
const BANJO_LEVEL: f32 = -7.0;
const MANDOLIN: f32 = -9.0;
const UKULELE: f32 = -2.5;
const SITAR: f32 = -13.0;
const KOTO: f32 = -8.0;
const CRUNCH: f32 = 0.5;
const CRUNCH_AMP: f32 = -2.0;

/// Notes played on a sound, summed as its voices are, through its amp when it has one.
fn played(sound: &Sound, notes: &[(f32, f32, usize, usize)], frames: usize) -> Vec<f32> {
    let x = notes_at(SR, &sound.patch, notes, frames);
    match sound.amp {
        None => x,
        Some((drive, level)) => play_at::<Amp>(SR, 1, frames, BLOCK, &|port, _, t| match port {
            0 => x[t],
            1 => drive,
            2 => 0.5,
            _ => level,
        })
        .left(),
    }
}

// The rules for every instrument: one note at velocity 0.8 peaks between -14 and -6 dBFS; a chord at
// velocity 0.8 never clips: four notes struck together, G3, B3, D4 and G4 (where their attacks
// line up most), and six strummed, low to high, 12 ms apart, each stay under -1 dBFS.
#[test]
fn levels_suit_a_mix() {
    let mut wrong = vec![];
    for sound in sounds() {
        let name = sound.name;
        let one = db(peak(&played(&sound, &[(sound.pitch, 0.8, 0, s(1.0))], s(1.0))));
        let together: Vec<_> = [55.0, 59.0, 62.0, 67.0].iter().map(|&n| (n, 0.8, 0, s(1.5))).collect();
        let four = db(peak(&played(&sound, &together, s(1.5))));
        let strum: Vec<_> = [0.0, 7.0, 12.0, 16.0, 19.0, 24.0]
            .iter()
            .enumerate()
            .map(|(i, &n)| (sound.pitch + n - 12.0, 0.8, i * s(0.012), s(1.5)))
            .collect();
        let six = db(peak(&played(&sound, &strum, s(1.5))));
        println!("{name:15} one note {one:6.1} dBFS, G3 to G4 together {four:6.1}, six strummed {six:6.1}");
        if !(-14.0..=-6.0).contains(&one) || four >= -1.0 || six >= -1.0 {
            wrong.push(format!("{name}: one note {one:.1} dBFS, four together {four:.1}, six strummed {six:.1}"));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The power, in dB, between `lo` and `hi` Hz against the power at the fundamental `f` (its main lobe).
fn band_against_fundamental(x: &[f32], f: f64, lo: f64, hi: f64) -> f64 {
    let spec = spectrum(x, SR);
    let band: f64 = spec.iter().filter(|s| s.0 >= lo && s.0 <= hi).map(|s| s.1).sum();
    10.0 * band.max(1e-300).log10() - power_at(&spec, f)
}

// PACK-39: a plucked string is bright as it starts, whatever its pluck: a nylon string plucked with
// the flesh of a finger, a harp's, a fingered bass's. Published spectra of plucked strings (Fletcher
// and Rossing, The Physics of Musical Instruments, ch. 9; Erkut, Valimaki et al. on classical guitar
// tones) put the attack's partials from 2 to 5 kHz some 10 to 30 dB under the fundamental on a nylon
// or a steel guitar played mezzo forte near the sound hole, a little less on steel. So in a note's
// first 100 ms (a G3 for the guitars and the harp, an A1 for the bass), the 2 to 5 kHz band holds
// between -32 and -8 dB of the fundamental's power: not muffled, not harsh.
#[test]
fn a_pluck_is_bright_as_it_starts() {
    let mut wrong = vec![];
    for sound in sounds() {
        let (pitch, range) = match sound.name {
            "acoustic" | "nylon" | "harp" | "ukulele" => (55.0, -32.0..=-8.0),
            // An electric's single coil rings near 4.5 kHz, as a real one's does: brighter still.
            "electric" => (55.0, -24.0..=-4.0),
            "bass" | "upright" => (33.0, -45.0..=-15.0),
            _ => continue,
        };
        let x = played(&sound, &[(pitch, 0.8, 0, s(0.5))], s(0.5));
        let f = hz(pitch) as f64;
        let b = band_against_fundamental(&x[..s(0.1)], f, 2_000.0, 5_000.0);
        println!("{:10} 2 to 5 kHz in its first 100 ms: {b:6.1} dB against its fundamental", sound.name);
        if !range.contains(&b) {
            wrong.push(format!("{}: {b:.1} dB, not in {range:?}", sound.name));
        }
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

// PACK-39: brightness and the pick position change the tone, not the loudness: a nylon guitar's
// note at brightness 0 and 1, plucked at 0.08 and 0.3, is as loud (its first half second's RMS)
// within 2 dB of the sound at its defaults, while brightness 1 lifts the 2 to 5 kHz band by over
// 10 dB against brightness 0.
#[test]
fn brightness_and_position_change_the_tone_not_the_loudness() {
    let nylon = sounds().into_iter().find(|x| x.name == "nylon").unwrap();
    let at = |changes: &[(usize, f32)]| {
        let mut p = nylon.patch.clone();
        for &(port, v) in changes {
            p[port] = v;
        }
        let x = notes_at(SR, &p, &[(55.0, 0.8, 0, s(0.6))], s(0.6));
        let spec = spectrum(&x[..s(0.1)], SR);
        let band = 10.0 * spec.iter().filter(|s| s.0 >= 2_000.0 && s.0 <= 5_000.0).map(|s| s.1).sum::<f64>().log10();
        (db(rms(&x[..s(0.5)])), band)
    };
    let (home, _) = at(&[]);
    let mut wrong = vec![];
    for (b, pos) in [(0.0, 0.2), (1.0, 0.2), (0.45, 0.08), (0.45, 0.3), (1.0, 0.08), (0.0, 0.3)] {
        let (level, _) = at(&[(BRIGHTNESS, b), (POSITION, pos)]);
        println!("brightness {b}, position {pos}: {:+.1} dB", level - home);
        if (level - home).abs() > 2.0 {
            wrong.push(format!("brightness {b}, position {pos}: {:+.1} dB", level - home));
        }
    }
    let lift = at(&[(BRIGHTNESS, 1.0)]).1 - at(&[(BRIGHTNESS, 0.0)]).1;
    println!("brightness 0 to 1 lifts 2 to 5 kHz by {lift:.1} dB");
    assert!(lift > 10.0, "brightness lifts 2 to 5 kHz by {lift:.1} dB");
    assert!(wrong.is_empty(), "{wrong:#?}");
}

#[test]
fn no_dc_at_any_setting() {
    for sound in sounds() {
        let x = played(&sound, &[(sound.pitch, 1.0, 0, s(2.0))], s(2.0));
        let m = dc(&x[s(0.3)..]);
        assert!(m.abs() <= 1e-4, "{}: {m:e}", sound.name);
    }
}

// ---------------------------------------------------------------- every voice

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

// PACK-39, ABI-5: a voice allocates nothing while it plays: every pluck, body, course, the buzz and
// the sympathetic strings, a bend, a note struck again, a release, a reset, a note again.
#[test]
fn no_allocation_while_playing() {
    for sr in [44_100.0, 48_000.0, 96_000.0] {
        let mut host = Host::<GuitarString>::new(sr, BLOCK as u32, 2);
        let p = patch(&[(BUZZ, 0.5), (SYMPATHETIC, 0.5), (STIFFNESS, 0.5), (MUTE, 0.2), (WHEEL, 1.0)]);
        let before = counting::here();
        for b in 0..600 {
            for (port, v) in p.iter().enumerate() {
                host.port_mut(port).fill(*v);
            }
            host.port_mut(GATE).fill(if b % 50 < 35 && b % 50 != 20 { 1.0 } else { 0.0 });
            host.port_mut(PITCH).fill(20.0 + (b % 71) as f32);
            host.port_mut(PLUCK).fill((b / 50 % 3) as f32);
            host.port_mut(BODY).fill((b / 30 % 7) as f32);
            host.port_mut(COURSE).fill((b / 70 % 3) as f32);
            host.process(BLOCK as u32);
            if b == 300 {
                host.reset();
            }
        }
        assert_eq!(counting::here() - before, 0, "{sr} Hz: it allocated or freed while it played");
    }
}

/// Every path at once: notes moving, struck again, released, with courses, a bend, the buzz, the
/// sympathetic strings and a body.
fn busy(split: usize) -> Vec<f32> {
    let p = patch(&[(COURSE, OCTAVE), (BUZZ, 0.4), (SYMPATHETIC, 0.5), (STIFFNESS, 0.3), (WHEEL, 0.5)]);
    play::<GuitarString>(s(2.0), split, &move |port, _, t| match port {
        PITCH => 40.0 + ((t / 9_000) % 5) as f32 * 7.0 + 0.5 * ((t % 9_000) as f32 / 9_000.0),
        GATE => (t % 9_000 > 10 && t % 9_000 < 7_000) as i32 as f32,
        PLUCK => ((t / 9_000) % 3) as f32,
        MUTE => ((t / 20_000) % 2) as f32 * 0.5,
        _ => p[port],
    })
    .left()
}

#[test]
fn the_same_bits_whatever_the_blocks_and_every_run() {
    let reference = busy(BLOCK);
    assert!(peak(&reference) > 0.05);
    assert!(busy(BLOCK) == reference, "two runs differ");
    for split in [1, 7, 64] {
        assert!(busy(split) == reference, "blocks of {split} differ");
    }
}

#[test]
fn a_reset_starts_over() {
    let mut p = patch(&[(COURSE, UNISON), (DETUNE, 5.0), (SYMPATHETIC, 0.5), (BUZZ, 0.3)]);
    p[GATE] = 1.0;
    p[PITCH] = 45.0;
    assert_reset_starts_over::<GuitarString>(&p, s(0.3));
}

#[test]
fn silent_until_a_note() {
    let p = patch(&[]);
    let out = play::<GuitarString>(s(0.5), BLOCK, &|port, _, _| if port == GATE { 0.0 } else { p[port] });
    assert!(out.left().iter().all(|&v| v == 0.0) && out.active.iter().all(|a| !a));
}

#[test]
fn extreme_settings_never_make_nan() {
    for sr in [SR, 8_000.0] {
        for set in torture(&patch(&[(COURSE, OCTAVE)]), &[PITCH, GATE]) {
            for pitch in [f32::NAN, -1e9, 0.0, 60.0, 127.0, 1e9] {
                let input = |p: usize, _c: usize, t: usize| match p {
                    GATE => ((t / 700) % 2) as f32,
                    PITCH => pitch,
                    _ => set[p],
                };
                let x = play_at::<GuitarString>(sr, 2, 3_000, BLOCK, &input).left();
                let bad = x.iter().position(|v| !v.is_finite() || v.abs() > 16.0);
                assert_eq!(bad, None, "{set:?} at {pitch}, {sr} Hz: {:?}", bad.map(|b| x[b]));
            }
        }
    }
}

// ---------------------------------------------------------------- the amp

fn amp(sr: f32, input: &dyn Fn(usize) -> f32, drive: f32, tone: f32, frames: usize, split: usize) -> Vec<f32> {
    play_at::<Amp>(sr, 1, frames, split, &|port, _, t| match port {
        0 => input(t),
        1 => drive,
        2 => tone,
        _ => 0.0,
    })
    .left()
}

fn sine(f: f32, a: f32) -> impl Fn(usize) -> f32 {
    move |t| a * (std::f32::consts::TAU * f * t as f32 / SR).sin()
}

// PACK-39: at drive 0 the amp plays its input, bit for bit.
#[test]
fn the_amp_at_drive_0_is_its_input() {
    let x = |t: usize| ((t * 7919) % 1000) as f32 / 1000.0 - 0.5;
    for split in [1, 7, BLOCK] {
        let out = amp(SR, &x, 0.0, 0.5, 5_000, split);
        assert!(out.iter().enumerate().all(|(t, &v)| v == x(t)), "blocks of {split}");
    }
}

// PACK-39: driven, it adds harmonics, odd and even (asymmetric), stays bounded and about as loud,
// and folds little back below them.
#[test]
fn the_amp_drives_without_folding_back() {
    let clean = amp(SR, &sine(220.0, 0.25), 0.0, 0.5, s(1.0), BLOCK);
    let driven = amp(SR, &sine(220.0, 0.25), 24.0, 0.5, s(1.0), BLOCK);
    let spec = spectrum(&driven[s(0.2)..], SR);
    let one = power_at(&spec, 220.0);
    assert!(power_at(&spec, 440.0) - one > -40.0 && power_at(&spec, 660.0) - one > -30.0, "it adds harmonics");
    assert!(
        peak(&driven) < 1.0 && (db(rms(&driven)) - db(rms(&clean))).abs() < 6.0,
        "peak {}, {} dB",
        peak(&driven),
        db(rms(&driven)) - db(rms(&clean))
    );
    for f in [440.0, 1_000.0, 1_760.0] {
        let x = amp(SR, &sine(f, 0.3), 36.0, 1.0, s(1.0), BLOCK);
        let a = alias_db(&x[s(0.2)..], f, SR);
        println!("amp at 36 dB, {f} Hz: {a:.1} dB");
        assert!(a < -60.0, "{f} Hz: {a:.1} dB folded back");
    }
}

#[test]
fn the_amp_is_the_same_whatever_the_blocks_and_safe() {
    let x = sine(330.0, 0.5);
    let whole = amp(SR, &x, 20.0, 0.3, 10_000, BLOCK);
    for split in [1, 7, 64] {
        assert!(amp(SR, &x, 20.0, 0.3, 10_000, split) == whole);
    }
    for v in EXTREMES {
        for (d, t) in [(v, 0.5), (20.0, v)] {
            let out = amp(SR, &|_| v, d, t, 2_000, BLOCK);
            // Driven, it is bounded; at drive 0 it is its input, made safe.
            let most = if clampf(d, 0.0, 48.0) >= 3.0 { 4.0 } else { 1e5 };
            assert!(out.iter().all(|o| o.is_finite() && o.abs() < most), "{v} in, drive {d}, tone {t}");
        }
    }
    let mut host = Host::<Amp>::new(SR, BLOCK as u32, 2);
    let before = counting::here();
    for b in 0..200 {
        host.port_mut(0).fill((b % 3) as f32 * 0.3);
        host.port_mut(1).fill((b % 40) as f32);
        host.port_mut(2).fill(0.5);
        host.process(BLOCK as u32);
    }
    assert_eq!(counting::here() - before, 0, "the amp allocated");
}
