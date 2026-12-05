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
// A soft note is round: almost a sine.
#[test]
fn the_bark_grows_with_velocity() {
    for model in [0.0, 1.0] {
        let p = piano_patch(&[(MODEL, model), (BELL, 0.0)]);
        let at = |v: f32| bark_db(&note(&p, 48.0, v, 1.0, 0.5)[s(0.05)..s(0.45)], hz(48.0));
        let (soft, hard) = (at(0.2), at(1.0));
        assert!(hard - soft > 15.0, "model {model}: bark {soft} dB soft, {hard} dB hard");
        assert!(soft < -20.0, "model {model}: a soft note isn't round: {soft} dB");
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

// PACK-37: the reed is another instrument: shorter, and its pickup's bark is mostly the 2nd harmonic.
#[test]
fn the_reed_is_a_wurlitzer() {
    let tine = note(&piano_patch(&[(MODEL, 0.0)]), 57.0, 0.9, 3.0, 3.0);
    let reed = note(&piano_patch(&[(MODEL, 1.0)]), 57.0, 0.9, 3.0, 3.0);
    let fall = |x: &[f32]| db(rms(&x[s(2.0)..s(2.5)]) / rms(&x[s(0.2)..s(0.7)]));
    assert!(fall(&reed) < fall(&tine) - 6.0, "the reed falls {} dB, the tine {}", fall(&reed), fall(&tine));
    let spec = spectrum(&reed[s(0.05)..s(0.5)], SR);
    let f0 = hz(57.0);
    assert!(power_at(&spec, 2.0 * f0) > power_at(&spec, 3.0 * f0), "the reed's 2nd under its 3rd");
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
