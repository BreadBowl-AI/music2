//! PACK-37: the electric piano's tremolo: its rate, stereo or not, depth 0 bit for bit, its clock,
//! and what every kernel guarantees.

use m2_kernel::{Cfg, Host};

use super::*;
use crate::Tremolo;

const NAMES: [&str; 5] = ["in", "rate", "depth", "stereo", "playing"];
const IN: usize = 0;
const RATE: usize = 1;
const DEPTH: usize = 2;
const STEREO: usize = 3;
const PLAYING: usize = 4;

fn tremolo_patch(changes: &[(usize, f32)]) -> Vec<f32> {
    patch("tremolo", &NAMES, changes)
}

/// A steady 440 Hz sine through it, mono in.
fn through(p: &[f32], frames: usize, split: usize) -> (Vec<f32>, Vec<f32>) {
    let p = p.to_vec();
    let x = play_at::<Tremolo>(SR, 1, frames, split, &move |port, _, t| {
        if port == IN { 0.3 * (std::f32::consts::TAU * 440.0 * t as f32 / SR).sin() } else { p[port] }
    });
    (x.main().iter().map(|f| f[0]).collect(), x.main().iter().map(|f| f[1]).collect())
}

// PACK-37: it moves `rate` times a second: stereo, the two sides turn up and down in turn (a pan);
// not, both together.
#[test]
fn it_moves_at_its_rate() {
    for rate in [1.5, 4.5, 9.0] {
        let (l, r) = through(&tremolo_patch(&[(RATE, rate), (DEPTH, 1.0)]), s(10.0), BLOCK);
        let got = wobble_hz(&l, SR, 0.5, 12.0);
        assert!((got / rate as f64 - 1.0).abs() < 0.01, "rate {rate}: {got} Hz");
        let quarter = (SR / rate / 2.0) as usize;
        assert!(db(rms(&l[..quarter]) / rms(&r[..quarter])).abs() > 3.0, "stereo: its sides move in turn");
        let both: f64 = l.iter().zip(&r).map(|(a, b)| (a * a + b * b) as f64).sum::<f64>() / l.len() as f64;
        // Both sides at unity: twice the input's power.
        let centre = 0.09;
        assert!((10.0 * (both / centre).log10()).abs() < 1.5, "a pan keeps its power: {} dB", 10.0 * (both / centre).log10());
    }
    let (l, r) = through(&tremolo_patch(&[(DEPTH, 0.5), (STEREO, 0.0)]), s(3.0), BLOCK);
    assert!(l == r);
    let env: Vec<f32> = l.chunks(144).map(|c| c.iter().fold(0.0f32, |m, v| m.max(v.abs()))).collect();
    let (lo, hi) = env.iter().fold((1.0f32, 0.0f32), |(a, b), &v| (a.min(v), b.max(v)));
    assert!((lo / hi - 0.5).abs() < 0.03, "depth 0.5 dips to half: {}", lo / hi);
}

// PACK-37: at depth 0 it plays its input bit for bit, both sides of a stereo input.
#[test]
fn depth_0_plays_its_input_bit_for_bit() {
    let p = tremolo_patch(&[(DEPTH, 0.0)]);
    let x =
        play_at::<Tremolo>(SR, 2, s(0.5), BLOCK, &|port, c, t| if port == IN { [0.3, -0.2][c] * (t as f32 * 0.01).sin() } else { p[port] });
    for (t, f) in x.main().iter().enumerate() {
        assert_eq!(*f, [0.3 * (t as f32 * 0.01).sin(), -0.2 * (t as f32 * 0.01).sin()]);
    }
}

// PACK-37, RENDER-33: its sine waits while the song is stopped and nothing comes in.
#[test]
fn it_waits_while_stopped_and_silent() {
    let run = |playing: f32, from: usize| {
        let p = tremolo_patch(&[(DEPTH, 1.0), (PLAYING, playing)]);
        let x = play_at::<Tremolo>(SR, 1, from + s(0.5), BLOCK, &move |port, _, t| match port {
            IN if t >= from => 0.3 * ((t - from) as f32 * 0.07).sin(),
            IN => 0.0,
            _ => p[port],
        });
        x.main()[from..].to_vec()
    };
    let now = run(0.0, 0);
    assert!(run(0.0, s(1.0)) == now);
    assert!(run(1.0, s(1.0)) != now);
}

// RENDER-2, ABI-5: the same bits whatever its blocks, a reset starts over, nothing allocates, no NaN.
#[test]
fn what_every_kernel_keeps() {
    let p = tremolo_patch(&[(DEPTH, 0.7)]);
    let whole = through(&p, s(1.0), BLOCK);
    for split in [1, 7, 64] {
        assert!(through(&p, s(1.0), split) == whole);
    }
    let mut on = p.clone();
    on[IN] = 0.25;
    assert_reset_starts_over::<Tremolo>(&on, s(0.2));
    let mut host = Host::<Tremolo>::of(Cfg::new(SR, BLOCK, 2));
    let before = counting::here();
    for b in 0..200 {
        for (port, v) in on.iter().enumerate() {
            host.port_mut(port).fill(*v);
        }
        host.port_mut(STEREO).fill((b % 2) as f32);
        host.process(BLOCK as u32);
    }
    assert_eq!(counting::here() - before, 0);
    for set in torture(&p, &[IN]) {
        let set2 = set.clone();
        let x = play_at::<Tremolo>(SR, 2, s(0.1), BLOCK, &move |port, _, t| if port == IN { (t as f32 * 0.1).sin() } else { set2[port] });
        assert!(x.main().iter().flatten().all(|v| v.is_finite() && v.abs() < 2.0), "{set:?}");
    }
}
