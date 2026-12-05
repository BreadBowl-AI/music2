//! PACK-37: the electric piano's voice: its pitch, the bark that grows with velocity, a soft note's
//! round tone, decay longer low, the damper, the two models, its levels, and what every voice keeps.

use m2_kernel::{Cfg, Host};

use super::*;
use crate::Epiano;

const NAMES: [&str; 12] = ["pitch", "gate", "velocity", "model", "bark", "bell", "decay", "tone", "damper", "thump", "vel_amount", "level"];
const PITCH: usize = 0;
const GATE: usize = 1;
const VELOCITY: usize = 2;
const MODEL: usize = 3;
const BARK: usize = 4;
const BELL: usize = 5;
const DECAY: usize = 6;
const DAMPER: usize = 8;
const THUMP: usize = 9;

fn piano_patch(changes: &[(usize, f32)]) -> Vec<f32> {
    patch("epiano", &NAMES, changes)
}

/// A note held `held` seconds, then let go, `frames` long in all, at `sr`, `split` frames a call.
fn note_at(sr: f32, p: &[f32], pitch: f32, velocity: f32, held: f32, frames: usize, split: usize) -> Vec<f32> {
    let p = p.to_vec();
    let off = (held * sr) as usize;
    play_at::<Epiano>(sr, 1, frames, split, &move |port, _, t| match port {
        PITCH => pitch,
        GATE => (t < off) as u8 as f32,
        VELOCITY => velocity,
        _ => p[port],
    })
    .left()
}

fn note(p: &[f32], pitch: f32, velocity: f32, held: f32, secs: f32) -> Vec<f32> {
    note_at(SR, p, pitch, velocity, held, s(secs), BLOCK)
}

/// The harmonics 2 to 8 against the first, in dB: how much more than a sine it is.
fn bark_db(x: &[f32], f0: f64) -> f64 {
    let spec = spectrum(x, SR);
    let one = power_at(&spec, f0);
    let rest: f64 = (2..=8).map(|h| 10f64.powf(power_at(&spec, h as f64 * f0) / 10.0)).sum();
    10.0 * rest.max(1e-300).log10() - one
}

fn hz(pitch: f32) -> f64 {
    440.0 * 2f64.powf((pitch as f64 - 69.0) / 12.0)
}

// PACK-37: each note plays at its pitch, within a cent, both models, at 44.1, 48 and 96 kHz.
#[test]
fn a_note_plays_at_its_pitch() {
    for sr in [44_100.0, SR, 96_000.0] {
        for model in [0.0, 1.0] {
            for pitch in [28.0, 40.0, 52.0, 60.0, 69.0, 81.0, 93.0, 103.0] {
                let x = note_at(sr, &piano_patch(&[(MODEL, model)]), pitch, 0.5, 2.0, (2.0 * sr) as usize, BLOCK);
                let f0 = hz(pitch);
                let got = phase_hz(&x, sr, (0.3 * sr) as usize, f0);
                assert!(cents(got, f0).abs() < 1.0, "model {model}, {pitch} at {sr}: {} cents", cents(got, f0));
            }
        }
    }
}

// PACK-37: harder is barkier: harmonics grow far faster than the note; nearer the pickup (bark) more.
// A soft tine is round: almost a sine. A soft reed is not: its pickup growls a little even played
// softly, within 6 dB of Greg Sullivan's EP200 (CC BY 3.0), whose A♭2 and E♭3 pp measure −9.0 and
// −10.5 dB here (testnums.py). (Before the second round this held the soft reed round too, under
// −20 dB: the recordings say otherwise.)
#[test]
fn the_bark_grows_with_velocity() {
    for model in [0.0, 1.0] {
        let p = piano_patch(&[(MODEL, model), (BELL, 0.0)]);
        let at = |v: f32| bark_db(&note(&p, 48.0, v, 1.0, 0.5)[s(0.05)..s(0.45)], hz(48.0));
        let (soft, hard) = (at(0.2), at(1.0));
        assert!(hard - soft > 15.0, "model {model}: bark {soft} dB soft, {hard} dB hard");
        if model == 0.0 {
            assert!(soft < -20.0, "the tine: a soft note isn't round: {soft} dB");
        } else {
            assert!((soft + 9.75).abs() < 6.0, "the reed: a soft note's bark is {soft} dB, the EP200's −9.75");
        }
        let near =
            bark_db(&note(&piano_patch(&[(MODEL, model), (BELL, 0.0), (BARK, 1.0)]), 48.0, 1.0, 1.0, 0.5)[s(0.05)..s(0.45)], hz(48.0));
        let far =
            bark_db(&note(&piano_patch(&[(MODEL, model), (BELL, 0.0), (BARK, 0.0)]), 48.0, 1.0, 1.0, 0.5)[s(0.05)..s(0.45)], hz(48.0));
        assert!(near - far > 6.0, "model {model}: bark 1 {near} dB, bark 0 {far} dB");
    }
}

// PACK-37: velocity makes it brighter, not only louder, and louder too.
#[test]
fn harder_is_brighter_and_louder() {
    let p = piano_patch(&[]);
    let soft = note(&p, 60.0, 0.3, 1.0, 0.5);
    let hard = note(&p, 60.0, 1.0, 1.0, 0.5);
    assert!(rms(&hard) > 2.0 * rms(&soft));
    assert!(centroid(&hard[..s(0.3)], SR) > 1.5 * centroid(&soft[..s(0.3)], SR));
}

// PACK-37: the tine's bell partial, near 7 times the note, is there with `bell` and dies in a fraction
// of a second; the fundamental lasts.
#[test]
fn the_bell_rings_and_dies_away() {
    let x = note(&piano_patch(&[(BELL, 1.0)]), 60.0, 0.4, 2.0, 1.5);
    let f0 = hz(60.0);
    let early = spectrum(&x[..s(0.15)], SR);
    let bell = power_between(&early, 5.5 * f0, 7.5 * f0) - power_at(&early, f0);
    assert!(bell > -30.0, "the bell is {bell} dB");
    let late = spectrum(&x[s(1.0)..s(1.4)], SR);
    assert!(power_between(&late, 5.5 * f0, 7.5 * f0) - power_at(&late, f0) < bell - 20.0, "the bell lasts");
    let none = spectrum(&note(&piano_patch(&[(BELL, 0.0)]), 60.0, 0.4, 2.0, 0.15), SR);
    assert!(power_between(&none, 5.5 * f0, 7.5 * f0) - power_at(&none, f0) < bell - 20.0, "bell 0 still rings");
}

// PACK-37: a note dies away, longer low and shorter high: `decay` at middle C, 1.6 times longer an
// octave down.
#[test]
fn decay_is_longer_low() {
    let fall = |pitch: f32| {
        let x = note(&piano_patch(&[(DECAY, 4.0), (BELL, 0.0)]), pitch, 0.3, 4.0, 3.0);
        db(rms(&x[s(2.0)..s(2.5)]) / rms(&x[s(0.5)..s(1.0)]))
    };
    let (low, mid, high) = (fall(48.0), fall(60.0), fall(72.0));
    // At middle C, 60 dB in 4 s: 22.5 dB in 1.5 s.
    assert!((mid + 22.5).abs() < 3.0, "middle C falls {mid} dB in 1.5 s");
    assert!((low / mid - 1.0 / 1.6).abs() < 0.1 && (high / mid - 1.6).abs() < 0.2, "{low} {mid} {high}");
}

// PACK-37: let go, the damper stops it within about 0.2 s with a soft thump, and it ends in exact
// silence; then the voice is not active.
#[test]
fn the_damper_stops_it_in_exact_silence() {
    for model in [0.0, 1.0] {
        let p = piano_patch(&[(MODEL, model), (DAMPER, 0.12)]);
        let x = play_at::<Epiano>(SR, 1, s(1.5), BLOCK, &|port, _, t| match port {
            PITCH => 45.0,
            GATE => (t < s(0.5)) as u8 as f32,
            VELOCITY => 0.9,
            _ => p[port],
        });
        let l = x.left();
        let end = last_sound(&l).unwrap();
        assert!(end < s(0.5) + s(0.3), "model {model}: rings {} ms past the release", (end - s(0.5)) / 48);
        assert!(!x.active[s(1.2)] && x.active[s(0.4)]);
    }
    // The thump: with it, what the release adds below 300 Hz is more than without.
    let with = note(&piano_patch(&[(THUMP, 1.0)]), 72.0, 0.6, 0.5, 0.7);
    let without = note(&piano_patch(&[(THUMP, 0.0)]), 72.0, 0.6, 0.5, 0.7);
    let low = |x: &[f32]| power_between(&spectrum(&x[s(0.5)..s(0.6)], SR), 30.0, 300.0);
    assert!(low(&with) - low(&without) > 6.0, "no thump: {} dB", low(&with) - low(&without));
}

// PACK-37: the reed is another instrument: shorter, and its pickup growls with its 2nd and 3rd
// harmonics both strong, each within 6 dB of Greg Sullivan's EP200's A♭3 played ff (CC BY 3.0): −2.1
// and −1.6 dB against the note over 0.05 to 0.5 s (testnums.py). (Before the second round this held
// the 2nd over the 3rd; the recordings near A3 say otherwise: the EP200's A♭3 ff and f and D♭4 ff,
// and the 200A's F♯3, all have the 3rd as strong as the 2nd or stronger.)
#[test]
fn the_reed_is_a_wurlitzer() {
    let tine = note(&piano_patch(&[(MODEL, 0.0)]), 57.0, 0.9, 3.0, 3.0);
    let reed = note(&piano_patch(&[(MODEL, 1.0)]), 57.0, 0.9, 3.0, 3.0);
    let fall = |x: &[f32]| db(rms(&x[s(2.0)..s(2.5)]) / rms(&x[s(0.2)..s(0.7)]));
    assert!(fall(&reed) < fall(&tine) - 6.0, "the reed falls {} dB, the tine {}", fall(&reed), fall(&tine));
    let spec = spectrum(&reed[s(0.05)..s(0.5)], SR);
    let f0 = hz(57.0);
    let one = power_at(&spec, f0);
    for (k, want) in [(2.0, -2.1), (3.0, -1.6)] {
        let got = power_at(&spec, k * f0) - one;
        assert!((got - want).abs() < 6.0, "the reed's harmonic {k} is {got:.1} dB, the EP200's {want}");
    }
}

// PACK-37: a high note hard folds nothing back below its fundamental (it runs at twice the rate). With
// no bell, all it plays is the note's harmonics, so all below the note is folded.
#[test]
fn a_high_note_folds_nothing_back() {
    for sr in [44_100.0, SR] {
        let x = note_at(sr, &piano_patch(&[(BARK, 1.0), (BELL, 0.0)]), 100.0, 1.0, 1.0, (1.0 * sr) as usize, BLOCK);
        let spec = spectrum(&x[(0.01 * sr) as usize..], sr);
        let f0 = hz(100.0);
        let below = power_between(&spec, 40.0, 0.9 * f0) - power_at(&spec, f0);
        assert!(below < -70.0, "at {sr}: {below} dB folded below the note");
    }
}

// PACK-37: one note at velocity 0.8 peaks between −14 and −6 dBFS; four at once under 0 dBFS.
#[test]
fn levels() {
    let p = piano_patch(&[]);
    let one = peak(&note(&p, 60.0, 0.8, 1.0, 1.0));
    assert!((-14.0..-6.0).contains(&db(one)), "one note peaks at {} dBFS", db(one));
    let chord: Vec<Vec<f32>> = [48.0, 55.0, 60.0, 64.0].iter().map(|&k| note(&p, k, 0.8, 1.0, 1.0)).collect();
    let sum: Vec<f32> = (0..chord[0].len()).map(|i| chord.iter().map(|c| c[i]).sum()).collect();
    assert!(peak(&sum) < 1.0, "a chord peaks at {} dBFS", db(peak(&sum)));
}

// Design §7: the keyboard plays evenly: each key's note at velocity 0.8 peaks within 6 dB of middle C's,
// both models, from E1 to G7.
#[test]
fn levels_are_even_across_the_keyboard() {
    for model in [0.0, 1.0] {
        let p = piano_patch(&[(MODEL, model)]);
        let c = db(peak(&note(&p, 60.0, 0.8, 1.0, 1.0)));
        for key in (28..104).step_by(6) {
            let got = db(peak(&note(&p, key as f32, 0.8, 1.0, 1.0)));
            assert!((got - c).abs() < 6.0, "model {model}, key {key}: peaks at {got:.1} dBFS, middle C at {c:.1}");
        }
    }
}

// RENDER-2, ABI-5: the same bits whatever its blocks, a reset starts over, nothing allocates while it
// plays, no sound without a note, and no NaN at any extreme.
#[test]
fn what_every_voice_keeps() {
    let p = piano_patch(&[(BARK, 0.9)]);
    let play = |split: usize| {
        let p = p.clone();
        play_at::<Epiano>(SR, 1, s(1.0), split, &move |port, _, t| match port {
            PITCH => {
                if t < s(0.4) {
                    50.0
                } else {
                    62.0
                }
            }
            GATE => (t < s(0.7) && t != s(0.4)) as u8 as f32,
            VELOCITY => {
                if t < s(0.4) {
                    0.9
                } else {
                    0.4
                }
            }
            MODEL => (t > s(0.5)) as u8 as f32,
            _ => p[port],
        })
        .left()
    };
    let whole = play(BLOCK);
    assert!(peak(&whole) > 0.05);
    for split in [1, 7, 64] {
        assert!(play(split) == whole, "split {split} differs");
    }
    let mut on = p.clone();
    on[PITCH] = 52.0;
    on[GATE] = 1.0;
    assert_reset_starts_over::<Epiano>(&on, s(0.2));
    let mut host = Host::<Epiano>::of(Cfg::new(SR, BLOCK, 1));
    let before = counting::here();
    for b in 0..400 {
        for (port, v) in on.iter().enumerate() {
            host.port_mut(port).fill(*v);
        }
        host.port_mut(GATE).fill(if b % 100 < 60 { 1.0 } else { 0.0 });
        host.port_mut(PITCH).fill(30.0 + (b % 61) as f32);
        host.port_mut(MODEL).fill((b / 100 % 2) as f32);
        host.process(BLOCK as u32);
        if b == 200 {
            host.reset();
        }
    }
    assert_eq!(counting::here() - before, 0, "it allocated or freed while it played");
    let quiet = play_at::<Epiano>(SR, 1, s(0.3), BLOCK, &|port, _, _| if port == GATE { 0.0 } else { p[port] }).left();
    assert!(quiet.iter().all(|&v| v == 0.0));
    for set in torture(&p, &[PITCH, GATE]) {
        for pitch in [f32::NAN, -1e9, 0.0, 60.0, 200.0] {
            let set2 = set.clone();
            let x = play_at::<Epiano>(SR, 1, s(0.1), BLOCK, &move |port, _, t| match port {
                PITCH => pitch,
                GATE => (t < s(0.05)) as u8 as f32,
                _ => set2[port],
            })
            .left();
            assert!(x.iter().all(|v| v.is_finite()) && peak(&x) < 8.0, "{set:?} at {pitch}: {}", peak(&x));
        }
    }
}

// ---------------------------------------------------------------- against the recordings (design §7)
//
// Each number below is measured on a recording of the real instrument with this file's own
// measurements (the track's analysis, testnums.py; the recordings aren't in the repo): the tine's on
// jRhodes3d, a 1977 Rhodes Mark I Stage 73 recorded from its harp by Jeff Learman (CC BY 4.0,
// github.com/sfzinstruments/jlearman.jRhodes3d); the reed's on Greg Sullivan's Wurlitzer EP200
// (CC BY 3.0, github.com/sfzinstruments/GregSullivan.E-Pianos) and OldBassMan's Wurlitzer 200A
// (CC BY 4.0, freesound.org/people/OldBassMan/packs/5726). jRhodes3d's softest layer plays here as
// velocity 0.3 (its swing is the hardest's 0.12, as velocity squared puts it), the others at their
// layer's middle; the EP200's layers at theirs (pp 0.15, mp 0.41, f 0.64, ff 0.88).

/// Harmonics `ks` against the note, in dB, over `a` to `b` seconds.
fn harmonics(x: &[f32], f0: f64, a: f32, b: f32, ks: &[f64]) -> Vec<f64> {
    let spec = spectrum(&x[s(a)..s(b)], SR);
    let one = power_at(&spec, f0);
    ks.iter().map(|&k| power_at(&spec, k * f0) - one).collect()
}

/// The hammer's knock: the power from 5 to 16 kHz over the first 20 ms against the note's over 30
/// to 80 ms, each a sample.
fn knock_db(x: &[f32], f0: f64) -> f64 {
    let a = &x[..s(0.02)];
    let b = &x[s(0.03)..s(0.08)];
    let each = |n: usize| 10.0 * ((1usize << (usize::BITS - 1 - n.leading_zeros())) as f64).log10();
    power_between(&spectrum(a, SR), 5000.0, 16000.0) - each(a.len()) - (power_at(&spectrum(b, SR), f0) - each(b.len()))
}

/// The note's time to −60 dB, from its power over half a second at `a` and at `b`.
fn note_t60(x: &[f32], f0: f64, a: f32, b: f32) -> f64 {
    let at = |t: f32| power_at(&spectrum(&x[s(t)..s(t + 0.5)], SR), f0);
    -60.0 * (b - a) as f64 / (at(b) - at(a))
}

// Design §7: a hard low tine barks with its 2nd and 3rd harmonics above the note, a soft one is round,
// and the treble stays nearly a sine, each key and velocity within 6 dB of jRhodes3d's.
#[test]
fn the_tine_barks_as_a_rhodes_does() {
    // (key, velocity, harmonics 2 and 3 against the note, dB, as jRhodes3d's)
    let cases = [
        (45.0, 0.945, [11.0, 7.6]),
        (45.0, 0.661, [-1.0, -2.0]),
        (45.0, 0.3, [-21.6, -27.4]),
        (62.0, 0.945, [5.2, 2.8]),
        (62.0, 0.661, [-9.1, -12.7]),
        (62.0, 0.3, [-21.7, -34.5]),
        (76.0, 0.945, [-15.1, -18.9]),
        (76.0, 0.3, [-35.9, -60.2]),
        (86.0, 0.819, [-26.1, -44.7]),
    ];
    for (key, v, want) in cases {
        let x = note(&piano_patch(&[]), key, v, 2.0, 0.5);
        let b = if key < 60.0 { 0.4 } else { 0.2 };
        let got = harmonics(&x, hz(key), 0.02, b, &[2.0, 3.0]);
        for (k, (g, w)) in got.iter().zip(want).enumerate() {
            assert!((g - w).abs() < 6.0, "key {key} at {v}: harmonic {} is {g:.1} dB, jRhodes3d's {w}", k + 2);
        }
    }
}

// Design §7: a hard note's bark fades in its first second, as its swing loses more each cycle than a
// small one does: the 2nd harmonic against the note falls as jRhodes3d's, within 4 dB.
#[test]
fn a_hard_notes_bark_fades_as_a_rhodes_does() {
    // (key, the later window's end, how far the 2nd harmonic falls from the first window to it)
    for (key, end, fall) in [(62.0, 1.4, 12.0), (45.0, 1.8, 6.5)] {
        let x = note(&piano_patch(&[]), key, 0.945, 3.0, 2.0);
        let b = if key < 60.0 { 0.4 } else { 0.2 };
        let early = harmonics(&x, hz(key), 0.02, b, &[2.0])[0];
        let late = harmonics(&x, hz(key), 1.0, end, &[2.0])[0];
        assert!((early - late - fall).abs() < 4.0, "key {key}: the 2nd falls {:.1} dB, jRhodes3d's {fall}", early - late);
    }
}

// Design §7: the tine's bell, its second mode, is quiet and short: 7.33 times the note at D4 (and
// 6.52 at D6, 6.31 at G6), about 40 dB under the note over the first 0.1 s of a soft D4, and gone by
// half a second; each within 0.1 of jRhodes3d's ratio and 6 dB of its level.
#[test]
fn the_bell_is_a_rhodes_bell() {
    // (key, the bell's ratio, its power against the note over 0 to 0.1 s, and over 0.4 to 0.5 s)
    for (key, ratio, early, late) in
        [(62.0, 7.328, -40.5, -60.2), (65.0, 7.481, -39.9, -46.4), (86.0, 6.52, -53.9, -80.1), (91.0, 6.31, -59.7, -80.4)]
    {
        let x = note(&piano_patch(&[]), key, 0.3, 2.0, 1.0);
        let f0 = hz(key);
        // The strongest partial between 5.5 and 8 times the note in the first 40 ms.
        let spec = spectrum(&x[..s(0.04)], SR);
        let found = spec.iter().filter(|p| p.0 > 5.5 * f0 && p.0 < 8.0 * f0).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0 / f0;
        assert!((found - ratio).abs() < 0.1, "key {key}: the bell at {found:.3} times the note, jRhodes3d's {ratio}");
        let at = |a: f32, b: f32| {
            let spec = spectrum(&x[s(a)..s(b)], SR);
            power_at(&spec, ratio * f0) - power_at(&spec, f0)
        };
        assert!((at(0.0, 0.1) - early).abs() < 6.0, "key {key}: the bell {:.1} dB, jRhodes3d's {early}", at(0.0, 0.1));
        assert!(at(0.4, 0.5) < late + 6.0, "key {key}: half a second on, the bell {:.1} dB, jRhodes3d's {late}", at(0.4, 0.5));
    }
}

// Design §7: a Rhodes rings long: each note's time to −60 dB (a soft one's, its swing small) within a
// quarter of jRhodes3d's: 34 s at A2, 23 s at D3, 19.5 s at D4, 14 s at B4, 4 s at G6.
#[test]
fn a_rhodes_rings_as_long_as_jrhodes3d() {
    for (key, b, want) in [(45.0, 4.0, 34.2), (50.0, 4.0, 23.4), (62.0, 4.0, 19.5), (71.0, 4.0, 14.1), (91.0, 3.0, 4.0)] {
        let x = note(&piano_patch(&[]), key, 0.3, 5.0, b + 0.5);
        let got = note_t60(&x, hz(key), 1.0, b);
        assert!((got / want - 1.0).abs() < 0.25, "key {key}: {got:.1} s to −60 dB, jRhodes3d's {want}");
    }
}

// Design §7: the hammer knocks: the noise above 5 kHz in a note's first 20 ms, against the note,
// within 8 dB of the recordings', louder the harder.
#[test]
fn the_hammer_knocks_as_the_recordings_do() {
    // (model, key, velocity, the knock in dB: jRhodes3d's, then the EP200's)
    for (model, key, v, want) in [
        (0.0, 62.0, 0.945, -44.0),
        (0.0, 62.0, 0.661, -47.6),
        (0.0, 62.0, 0.3, -56.6),
        (0.0, 45.0, 0.945, -51.1),
        (1.0, 61.0, 0.882, -38.1),
        (1.0, 61.0, 0.638, -48.9),
    ] {
        let x = note(&piano_patch(&[(MODEL, model)]), key, v, 1.0, 0.2);
        let got = knock_db(&x, hz(key));
        assert!((got - want).abs() < 8.0, "model {model}, key {key} at {v}: the knock {got:.1} dB, the recording's {want}");
    }
}

// Design §7: the reed growls as a Wurlitzer does: its 2nd and 3rd harmonics against the note, each key
// and velocity within 8 dB of the EP200's.
#[test]
fn the_reed_growls_as_a_wurlitzer_does() {
    let cases = [
        (47.0, 0.882, [12.5, 10.7]),
        (47.0, 0.638, [0.6, 3.5]),
        (44.0, 0.15, [-18.6, -10.0]),
        (61.0, 0.882, [0.0, 0.5]),
        (61.0, 0.638, [-9.7, -2.7]),
        (61.0, 0.15, [-17.0, -19.7]),
        (79.0, 0.882, [-18.7, -23.8]),
    ];
    for (key, v, want) in cases {
        let x = note(&piano_patch(&[(MODEL, 1.0)]), key, v, 2.0, 0.5);
        let b = if key < 60.0 { 0.4 } else { 0.2 };
        let got = harmonics(&x, hz(key), 0.02, b, &[2.0, 3.0]);
        for (k, (g, w)) in got.iter().zip(want).enumerate() {
            assert!((g - w).abs() < 8.0, "key {key} at {v}: harmonic {} is {g:.1} dB, the EP200's {w}", k + 2);
        }
    }
}

// Design §7: a Wurlitzer rings shorter than a Rhodes, and its treble longer than a Rhodes' falls off:
// each note's time to −60 dB within 30 % of OldBassMan's 200A (played at an unknown velocity: 0.6
// here): 9.6 s at D3, 8.2 s at D4, 4.7 s at D5 and at D6.
#[test]
fn a_wurlitzer_rings_as_long_as_a_200a() {
    for (key, want) in [(50.0, 9.6), (62.0, 8.2), (74.0, 4.7), (86.0, 4.7)] {
        let x = note(&piano_patch(&[(MODEL, 1.0)]), key, 0.6, 6.0, 5.5);
        let got = note_t60(&x, hz(key), 1.0, 5.0);
        assert!((got / want - 1.0).abs() < 0.3, "key {key}: {got:.1} s to −60 dB, the 200A's {want}");
    }
}

// ---------------------------------------------------------------- the second round's second pass (design §7)
//
// Each number is measured on the recordings named above with this file's measures (the track's analysis,
// testnums2.py). The pickups' curves are read out of the recordings themselves: a period of a note's sound,
// integrated, against its tine's or reed's swing, traces the pickup's curve (invert2.py).

/// The power from `lo` to `hi` Hz against the note's, over 0.05 to 0.5 s, in dB.
fn band_db(x: &[f32], f0: f64, lo: f64, hi: f64) -> f64 {
    let spec = spectrum(&x[s(0.05)..s(0.5)], SR);
    power_between(&spec, lo, hi) - power_at(&spec, f0)
}

// Design §7: a hard low tine is as bright as jRhodes3d's: its pickup's field has a sharp core (the pole's
// chisel tip, near the tine) in a broad one (the magnet's body), so a big swing's pulses are sharp. The power
// from 1.6 to 4.5 kHz against the note within 8 dB of the recording's: F1 +6.1 dB at velocity 0.945 and −13.4
// at 0.819, B1 −18.3 at 0.819. (The first round's single bump, 1 / (1 + u²), left F1 16 to 22 dB under.)
#[test]
fn a_hard_low_tine_is_as_bright_as_jrhodes3ds() {
    for (key, v, want) in [(29.0, 0.945, 6.1), (29.0, 0.819, -13.4), (35.0, 0.819, -18.3)] {
        let x = note(&piano_patch(&[]), key, v, 2.0, 0.6);
        let got = band_db(&x, hz(key), 1600.0, 4500.0);
        assert!((got - want).abs() < 8.0, "key {key} at {v}: 1.6 to 4.5 kHz {got:.1} dB against the note, jRhodes3d's {want}");
    }
}

// Design §7: the soft bass plays as loud as the middle: at velocity 0.3, F1's, B1's and E2's level over the
// first half second against D4's within 4 dB of jRhodes3d's, whose layers were each recorded level across the
// keys: +1.8, +2.3 and +3.1 dB. (The first round's F1 and B1 were 4.5 and 8.4 dB under D4.)
#[test]
fn the_soft_bass_plays_as_loud_as_the_middle() {
    let p = piano_patch(&[]);
    let level = |key: f32| db(rms(&note(&p, key, 0.3, 1.0, 0.6)[..s(0.5)])) as f64;
    let mid = level(62.0);
    for (key, want) in [(29.0, 1.8), (35.0, 2.3), (40.0, 3.1)] {
        let got = level(key) - mid;
        assert!((got - want).abs() < 4.0, "key {key} at 0.3: {got:.1} dB against D4, jRhodes3d's {want}");
    }
}

// Design §7: the bell is as loud as jRhodes3d's key by key, soft and hard: B4's strong, at 7.16 times the
// note, A5's faint, D6's −33.6 dB played hard (the first round's was 10 dB under), C7's −79 dB; its power
// against the note over the first 0.1 s within 6 dB of the recording's.
#[test]
fn the_bell_is_as_loud_as_jrhodes3ds_key_by_key() {
    // (key, velocity, the bell's ratio, its power against the note, dB)
    for (key, v, ratio, want) in [
        (71.0, 0.3, 7.157, -24.0),
        (71.0, 0.819, 7.157, -26.2),
        (81.0, 0.819, 7.016, -63.9),
        (86.0, 0.819, 6.52, -33.6),
        (96.0, 0.819, 6.313, -79.2),
    ] {
        let x = note(&piano_patch(&[]), key, v, 2.0, 0.2);
        let spec = spectrum(&x[..s(0.1)], SR);
        let got = power_at(&spec, ratio * hz(key)) - power_at(&spec, hz(key));
        assert!((got - want).abs() < 6.0, "key {key} at {v}: the bell {got:.1} dB, jRhodes3d's {want}");
    }
}

// Design §7: a hard low reed is as bright as the EP200's: its capacitance against the reed's place has a sharp
// peak where the reed lies in the plate's slot, so a big swing's pulses are sharp. The power from 2 to 6 kHz
// against the note within 10 dB of the recording's: A1 ff −2.4 dB, C2 ff −1.7, B2 ff −5.0. (The first round's
// were 25 to 37 dB under.)
#[test]
fn a_hard_low_reed_is_as_bright_as_the_ep200s() {
    for (key, want) in [(33.0, -2.4), (36.0, -1.7), (47.0, -5.0)] {
        let x = note(&piano_patch(&[(MODEL, 1.0)]), key, 0.882, 2.0, 0.6);
        let got = band_db(&x, hz(key), 2000.0, 6000.0);
        assert!((got - want).abs() < 10.0, "key {key} ff: 2 to 6 kHz {got:.1} dB against the note, the EP200's {want}");
    }
}

// Design §7: the reed's 2nd harmonic doesn't drop out: on every other key from D3 to D5, at velocities 0.3, 0.5,
// 0.7 and 0.9, it stays above −30 dB against the note (the EP200's and the 200A's lowest there: −28.2 dB, G♭4 mp).
// (The first round's fell into notches: −36 dB at D4 at 0.6, where the 200A's is +6.8. Between the velocities
// played here it can still dip: gaps.md.)
#[test]
fn the_reeds_second_harmonic_never_drops_out() {
    let p = piano_patch(&[(MODEL, 1.0)]);
    for key in (50..=74).step_by(2) {
        for v in [0.3, 0.5, 0.7, 0.9] {
            let x = note(&p, key as f32, v, 2.0, 0.45);
            let b = if key < 60 { 0.4 } else { 0.2 };
            let got = harmonics(&x, hz(key as f32), 0.02, b, &[2.0])[0];
            assert!(got > -30.0, "key {key} at {v}: harmonic 2 is {got:.1} dB");
        }
    }
}

// Design §7: the reed is voiced on both Wurlitzers, the EP200 and OldBassMan's 200A: the 200A's nine notes from
// D2 to D5 (played at an unknown velocity, 0.7 here, where its waveforms fit best) have their 2nd and 3rd
// harmonics within 7 dB of the model's on average (5.8 dB; the first pass's: 8.7 dB, voiced on the EP200 alone), as
// the EP200's do theirs (the_reed_growls_as_a_wurlitzer_does). The two disagree at D4: the 200A's 2nd is +6.8
// dB, the EP200's D♭4 f −9.7.
#[test]
fn the_reed_sits_close_to_the_200a_too() {
    // (key, harmonics 2 and 3 against the note, dB, as the 200A's)
    let cases = [
        (38.0, [9.5, 6.8]),
        (42.0, [5.4, 7.2]),
        (50.0, [3.8, 3.3]),
        (54.0, [-8.8, -2.3]),
        (58.0, [5.5, -6.2]),
        (62.0, [6.8, -12.0]),
        (66.0, [0.5, -2.0]),
        (70.0, [-8.6, -19.7]),
        (74.0, [-15.7, -27.0]),
    ];
    let mut off = vec![];
    for (key, want) in cases {
        let x = note(&piano_patch(&[(MODEL, 1.0)]), key, 0.7, 2.0, 0.5);
        let b = if key < 60.0 { 0.4 } else { 0.2 };
        let got = harmonics(&x, hz(key), 0.02, b, &[2.0, 3.0]);
        off.extend(got.iter().zip(want).map(|(g, w)| (g - w).abs()));
    }
    let mean = off.iter().sum::<f64>() / off.len() as f64;
    assert!(mean < 7.0, "the 200A's harmonics 2 and 3 are {mean:.1} dB off on average: {off:.1?}");
}
