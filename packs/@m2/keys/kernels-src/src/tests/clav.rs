//! PACK-37: the clavinet's voice: its pitch, velocity's brightness, its pickups, the mute, the
//! key-off and its thunk, its levels, and what every voice keeps.

use m2_kernel::{Cfg, Host};

use super::*;
use crate::Clav;

const NAMES: [&str; 10] = ["pitch", "gate", "velocity", "pickup", "mute", "brightness", "decay", "thunk", "vel_amount", "level"];
const PITCH: usize = 0;
const GATE: usize = 1;
const VELOCITY: usize = 2;
const PICKUP: usize = 3;
const MUTE: usize = 4;
const DECAY: usize = 6;
const THUNK: usize = 7;

fn clav_patch(changes: &[(usize, f32)]) -> Vec<f32> {
    patch("clav", &NAMES, changes)
}

fn note_at(sr: f32, p: &[f32], pitch: f32, velocity: f32, held: f32, frames: usize, split: usize) -> Played {
    let p = p.to_vec();
    let off = (held * sr) as usize;
    play_at::<Clav>(sr, 1, frames, split, &move |port, _, t| match port {
        PITCH => pitch,
        GATE => (t < off) as u8 as f32,
        VELOCITY => velocity,
        _ => p[port],
    })
}

fn note(p: &[f32], pitch: f32, velocity: f32, held: f32, secs: f32) -> Vec<f32> {
    note_at(SR, p, pitch, velocity, held, s(secs), BLOCK).left()
}

fn hz(pitch: f32) -> f64 {
    440.0 * 2f64.powf((pitch as f64 - 69.0) / 12.0)
}

// PACK-37: each note plays at its pitch, within a cent, across the keyboard, at 44.1, 48 and 96 kHz,
// whatever the mute.
#[test]
fn a_note_plays_at_its_pitch() {
    for sr in [44_100.0, SR, 96_000.0] {
        for mute in [0.0, 1.0] {
            for pitch in [29.0, 36.0, 45.0, 53.0, 60.0, 69.0, 77.0, 84.0, 89.0] {
                let x = note_at(sr, &clav_patch(&[(MUTE, mute), (PICKUP, 0.0)]), pitch, 0.7, 1.0, (0.8 * sr) as usize, BLOCK).left();
                let f0 = hz(pitch);
                let got = phase_hz(&x, sr, (0.05 * sr) as usize, f0);
                assert!(cents(got, f0).abs() < 1.0, "{pitch} at {sr}, mute {mute}: {} cents", cents(got, f0));
            }
        }
    }
}

// PACK-37: harder is louder and brighter.
#[test]
fn harder_is_brighter_and_louder() {
    let p = clav_patch(&[]);
    let soft = note(&p, 55.0, 0.3, 1.0, 0.4);
    let hard = note(&p, 55.0, 1.0, 1.0, 0.4);
    assert!(rms(&hard) > 2.0 * rms(&soft));
    assert!(centroid(&hard[..s(0.2)], SR) > 1.3 * centroid(&soft[..s(0.2)], SR));
}

// PACK-37: the bridge pickup is brighter than the neck's, and both out of phase thinner still: the
// fundamental far under its upper harmonics.
#[test]
fn each_pickup_has_its_sound() {
    let at = |pickup: f32| note(&clav_patch(&[(PICKUP, pickup)]), 48.0, 0.8, 1.0, 0.5)[s(0.02)..].to_vec();
    let (neck, bridge, both, out) = (at(0.0), at(1.0), at(2.0), at(3.0));
    assert!(centroid(&bridge, SR) > 1.2 * centroid(&neck, SR));
    let fundamental = |x: &[f32]| {
        let spec = spectrum(x, SR);
        power_at(&spec, hz(48.0)) - power_between(&spec, 20.0, 20_000.0)
    };
    assert!(fundamental(&out) < fundamental(&both) - 6.0, "out of phase keeps its fundamental");
    for x in [&neck, &bridge, &both, &out] {
        assert!(rms(x) > 0.01);
    }
}

// PACK-37: the mute shortens it and dulls it.
#[test]
fn the_mute_damps_it() {
    let at = |mute: f32| note(&clav_patch(&[(MUTE, mute), (DECAY, 3.0)]), 52.0, 0.8, 2.0, 1.0);
    let (open, muted) = (at(0.0), at(1.0));
    let fall = |x: &[f32]| db(rms(&x[s(0.6)..s(0.8)]) / rms(&x[s(0.02)..s(0.1)]));
    assert!(fall(&muted) < fall(&open) - 10.0, "muted falls {} dB, open {}", fall(&muted), fall(&open));
    assert!(centroid(&muted[s(0.05)..s(0.3)], SR) < 0.8 * centroid(&open[s(0.05)..s(0.3)], SR));
}

// PACK-37: let go, the yarn damps it within about 60 ms with a thunk, and it ends in exact silence.
#[test]
fn the_key_off_thunks_and_ends_in_exact_silence() {
    let x = note_at(SR, &clav_patch(&[]), 45.0, 0.9, 0.5, s(1.0), BLOCK);
    let l = x.left();
    let end = last_sound(&l).unwrap();
    assert!(end < s(0.5) + s(0.25), "rings {} ms past the release", (end - s(0.5)) / 48);
    assert!(x.active[s(0.4)] && !x.active[s(0.9)]);
    let with = note(&clav_patch(&[(THUNK, 1.0)]), 64.0, 0.6, 0.3, 0.5);
    let without = note(&clav_patch(&[(THUNK, 0.0)]), 64.0, 0.6, 0.3, 0.5);
    let low = |x: &[f32]| power_between(&spectrum(&x[s(0.3)..s(0.36)], SR), 30.0, 250.0);
    assert!(low(&with) - low(&without) > 6.0, "no thunk: {} dB", low(&with) - low(&without));
}

// PACK-37: one note peaks between −14 and −6 dBFS; four at once under 0 dBFS.
#[test]
fn levels() {
    let p = clav_patch(&[]);
    let one = peak(&note(&p, 60.0, 0.8, 1.0, 1.0));
    assert!((-14.0..-6.0).contains(&db(one)), "one note peaks at {} dBFS", db(one));
    let chord: Vec<Vec<f32>> = [48.0, 55.0, 60.0, 64.0].iter().map(|&k| note(&p, k, 0.8, 1.0, 1.0)).collect();
    let sum: Vec<f32> = (0..chord[0].len()).map(|i| chord.iter().map(|c| c[i]).sum()).collect();
    assert!(peak(&sum) < 1.0, "a chord peaks at {} dBFS", db(peak(&sum)));
}

// Design §7: the keyboard plays evenly: each key's note at velocity 0.8, over the D6's F1 to E6, peaks
// within 4 dB of middle C's.
#[test]
fn levels_are_even_across_the_keyboard() {
    let p = clav_patch(&[]);
    let c = db(peak(&note(&p, 60.0, 0.8, 1.0, 1.0)));
    for key in (29..89).step_by(6) {
        let got = db(peak(&note(&p, key as f32, 0.8, 1.0, 1.0)));
        assert!((got - c).abs() < 4.0, "key {key}: peaks at {got:.1} dBFS, middle C at {c:.1}");
    }
}

// RENDER-2, ABI-5: the same bits whatever its blocks, a reset starts over, nothing allocates while it
// plays, no sound without a note, and no NaN at any extreme.
#[test]
fn what_every_voice_keeps() {
    let p = clav_patch(&[(MUTE, 0.3)]);
    let play = |split: usize| {
        let p = p.clone();
        play_at::<Clav>(SR, 1, s(1.0), split, &move |port, _, t| match port {
            PITCH => {
                if t < s(0.4) {
                    40.0
                } else {
                    67.0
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
            PICKUP => (t / s(0.25)) as f32,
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
    assert_reset_starts_over::<Clav>(&on, s(0.2));
    let mut host = Host::<Clav>::of(Cfg::new(SR, BLOCK, 1));
    let before = counting::here();
    for b in 0..400 {
        for (port, v) in on.iter().enumerate() {
            host.port_mut(port).fill(*v);
        }
        host.port_mut(GATE).fill(if b % 50 < 30 { 1.0 } else { 0.0 });
        host.port_mut(PITCH).fill(20.0 + (b % 80) as f32);
        host.process(BLOCK as u32);
        if b == 200 {
            host.reset();
        }
    }
    assert_eq!(counting::here() - before, 0, "it allocated or freed while it played");
    let quiet = play_at::<Clav>(SR, 1, s(0.3), BLOCK, &|port, _, _| if port == GATE { 0.0 } else { p[port] }).left();
    assert!(quiet.iter().all(|&v| v == 0.0));
    for set in torture(&p, &[PITCH, GATE]) {
        for pitch in [f32::NAN, -1e9, 0.0, 60.0, 200.0] {
            let set2 = set.clone();
            let x = play_at::<Clav>(SR, 1, s(0.1), BLOCK, &move |port, _, t| match port {
                PITCH => pitch,
                GATE => (t < s(0.05)) as u8 as f32,
                _ => set2[port],
            })
            .left();
            assert!(x.iter().all(|v| v.is_finite()) && peak(&x) < 8.0, "{set:?} at {pitch}: {}", peak(&x));
        }
    }
}

// ---------------------------------------------------------------- against the real instrument (design §7)
//
// Measured on Markus Ruffing's recording of a Hohner Clavinet D6 (Wikimedia Commons,
// File:Hohner_Clavinet_D6.ogg, free to use) with the track's analysis, and from Gabrielli,
// Välimäki, Penttinen, Squartini and Bilbao, "A digital waveguide-based approach for Clavinet
// modeling and synthesis", EURASIP J. Adv. Signal Process. 2013:103 (open access), who measured a D6.

/// The power at `f` over half a second from `t`, dB.
fn power_from(x: &[f32], t: f32, f: f64) -> f64 {
    power_at(&spectrum(&x[s(t)..s(t + 0.5)], SR), f)
}

// Design §7: unmuted, a D6's string rings long, its upper partials dying first: in the recording a
// held F3–B3–D4–F4 chord's D4 falls 60 dB in 29.5 s and its F4 in 19.6 s (each within 40 % here), and
// the partial near 2.1 kHz falls 18.8 dB a second (here at least 10).
#[test]
fn an_open_string_rings_as_a_d6s() {
    for (key, want) in [(62.0, 29.5), (65.0, 19.6)] {
        let x = note(&clav_patch(&[]), key, 0.8, 4.5, 4.5);
        let f0 = hz(key);
        let got = -60.0 * 3.0 / (power_from(&x, 3.5, f0) - power_from(&x, 0.5, f0));
        assert!((got / want - 1.0).abs() < 0.4, "key {key}: {got:.1} s to −60 dB, the D6's {want}");
    }
    let x = note(&clav_patch(&[]), 65.0, 0.8, 4.5, 4.5);
    let f6 = 6.0 * hz(65.0);
    let fall = (power_from(&x, 2.0, f6) - power_from(&x, 0.5, f6)) / 1.5;
    assert!(fall < -10.0, "F4's 6th partial falls {fall:.1} dB a second, the D6's −18.8");
}

// Design §7: let go, the tangent leaves the string, which drops three semitones (Gabrielli et al.
// §2.3.1: "three semitones for the whole keyboard") as the yarn damps it: in the recording a released
// note falls 18 to 20 dB in its first 40 ms (here within 6 dB of 19).
#[test]
fn the_key_off_drops_three_semitones_as_a_d6s() {
    // The level at `f` over 5 to 85 ms after the release (a Hann window, so the note and the note
    // three semitones down are each heard alone).
    let level = |x: &[f32], f: f64| {
        let (from, n) = (s(1.005), s(0.08));
        let (mut re, mut im) = (0.0, 0.0);
        for i in 0..n {
            let w = 0.5 - 0.5 * (std::f64::consts::TAU * i as f64 / n as f64).cos();
            let a = std::f64::consts::TAU * f * i as f64 / SR as f64;
            re += w * x[from + i] as f64 * a.cos();
            im += w * x[from + i] as f64 * a.sin();
        }
        10.0 * (re * re + im * im).max(1e-300).log10()
    };
    for key in [57.0, 69.0, 81.0] {
        let x = note(&clav_patch(&[]), key, 0.8, 1.0, 1.5);
        let f0 = hz(key);
        let (lo, hi) = (level(&x, f0 * 2f64.powf(-3.0 / 12.0)), level(&x, f0));
        assert!(lo > hi + 6.0, "key {key}: after the release, three semitones down {lo:.1} dB, the note {hi:.1}");
        let fall = db(rms(&x[s(1.03)..s(1.04)]) / rms(&x[s(0.98)..s(0.99)])) as f64;
        assert!((fall + 19.0).abs() < 6.0, "key {key}: the release falls {fall:.1} dB in 40 ms, the D6's −19");
    }
}

// Design §7: "The second partial always has a magnitude more than 3 dB higher than the first"
// (Gabrielli et al. §2.3.4), both pickups on, across the keyboard.
#[test]
fn its_second_partial_is_over_its_first() {
    for key in [41.0, 53.0, 62.0] {
        let x = note(&clav_patch(&[]), key, 0.8, 1.0, 0.5);
        let f0 = hz(key);
        let spec = spectrum(&x[s(0.02)..s(0.4)], SR);
        let over = power_at(&spec, 2.0 * f0) - power_at(&spec, f0);
        assert!(over > 3.0, "key {key}: the 2nd partial {over:.1} dB over the 1st");
    }
}
