//! PACK-37: the rotary speaker: its rotors' speeds and ramps, the mod wheel, its Doppler shift, its
//! crossover and balance, its mics, its clock, and what every kernel guarantees.

use m2_kernel::Cfg;

use super::*;
use crate::Rotary;
use crate::rotary::Rotor;

const NAMES: [&str; 8] = ["in", "speed", "wheel", "balance", "ramp", "drive", "spread", "playing"];
const IN: usize = 0;
const SPEED: usize = 1;
const WHEEL: usize = 2;
const BALANCE: usize = 3;
const RAMP: usize = 4;
const SPREAD: usize = 6;
const PLAYING: usize = 7;

fn rotary_patch(changes: &[(usize, f32)]) -> Vec<f32> {
    patch("rotary", &NAMES, changes)
}

/// A sine at `hz` (0.3 high) through the rotary, from the first sample, `frames` long.
fn through(p: &[f32], hz: f32, frames: usize, split: usize) -> Played {
    let p = p.to_vec();
    play_at::<Rotary>(SR, 1, frames, split, &move |port, _, t| {
        if port == IN { 0.3 * (std::f32::consts::TAU * hz * t as f32 / SR).sin() } else { p[port] }
    })
}

fn side(x: &Played, c: usize) -> Vec<f32> {
    x.main().iter().map(|f| f[c]).collect()
}

// PACK-37: once at speed, the horn turns at 0.80 Hz slow and 6.75 fast, the drum at 0.67 and 5.83:
// each mic hears its level rise and fall that often.
#[test]
fn the_rotors_turn_at_their_speeds() {
    for (hz, slow, fast) in [(4000.0, 0.80, 6.75), (150.0, 0.67, 5.83)] {
        for (speed, want) in [(0.0, slow), (1.0, fast)] {
            // Past the drum's slowest ramp, then 20 s to measure.
            let x = side(&through(&rotary_patch(&[(SPEED, speed), (RAMP, 0.25)]), hz, s(25.0), BLOCK), 0);
            let got = wobble_hz(&x[s(5.0)..], SR, 0.4, 9.0);
            assert!((got / want - 1.0).abs() < 0.02, "{hz} Hz at speed {speed}: turns at {got} Hz, not {want}");
        }
    }
}

// PACK-37: the horn heads for a new speed in a fraction of a second, the drum over seconds: time
// constants 0.16 s up and 0.32 s down for the horn, 4.1 s up and 1.4 s down for the drum, times ramp.
#[test]
fn the_horn_ramps_faster_than_the_drum() {
    let ninety = |mut r: Rotor, fast: bool, ramp: f32| {
        let (from, to) = if fast { (r.slow, r.fast) } else { (r.fast, r.slow) };
        let speed = fast as u8 as f32;
        r.hz = from;
        let mut t = 0.0;
        while (r.hz - from).abs() < 0.9 * (to - from).abs() {
            r.step(speed, ramp, 0.001);
            t += 0.001;
        }
        t
    };
    let ln10 = 10f32.ln();
    for (rotor, up, down) in [(Rotor::horn(), 0.161, 0.321), (Rotor::drum(), 4.127, 1.371)] {
        for ramp in [1.0, 2.0] {
            let (u, d) = (ninety(rotor, true, ramp), ninety(rotor, false, ramp));
            assert!((u / (ln10 * up * ramp) - 1.0).abs() < 0.02, "up in {u} s");
            assert!((d / (ln10 * down * ramp) - 1.0).abs() < 0.02, "down in {d} s");
        }
    }
    assert!(Rotor::horn().fast > 6.7 && Rotor::drum().slow < 0.7);
}

// PACK-37: the mod wheel at half or more turns it fast, as the speed menu does.
#[test]
fn the_wheel_turns_it_fast() {
    let x = side(&through(&rotary_patch(&[(WHEEL, 0.6), (RAMP, 0.25)]), 4000.0, s(6.0), BLOCK), 0);
    let got = wobble_hz(&x[s(2.0)..], SR, 0.4, 9.0);
    assert!((got - 6.75).abs() < 0.2, "the wheel: {got} Hz");
}

// PACK-37: the horn's turn moves its pitch (the Doppler shift), by its swing times how fast it turns:
// fast (±76 Hz at 4 kHz), much of a 4 kHz sine is more than 20 Hz from it; slow (±9 Hz), little.
#[test]
fn the_horn_shifts_the_pitch() {
    let spread_of = |speed: f32| {
        let x = side(&through(&rotary_patch(&[(SPEED, speed), (RAMP, 0.25), (SPREAD, 0.0)]), 4000.0, s(8.0), BLOCK), 0);
        let spec = spectrum(&x[s(4.0)..], SR);
        // The share of the power more than 20 Hz from 4 kHz.
        let all = power_between(&spec, 3700.0, 4300.0);
        let out = 10f64.powf(power_between(&spec, 3700.0, 3980.0) / 10.0) + 10f64.powf(power_between(&spec, 4020.0, 4300.0) / 10.0);
        10.0 * out.log10() - all
    };
    let (fast, slow) = (spread_of(1.0), spread_of(0.0));
    assert!(fast > -3.0, "fast spreads only {fast} dB of it");
    assert!(slow < -20.0, "slow spreads {slow} dB of it");
}

// PACK-37: split at 800 Hz: balance −1 is the drum alone (a 4 kHz sine is gone), 1 the horn alone
// (a 100 Hz one is).
#[test]
fn balance_picks_the_horn_or_the_drum() {
    let level = |hz: f32, balance: f32| rms(&side(&through(&rotary_patch(&[(BALANCE, balance)]), hz, s(1.0), BLOCK), 0)[s(0.5)..]);
    assert!(db(level(4000.0, -1.0) / level(4000.0, 0.0)) < -20.0);
    assert!(db(level(100.0, 1.0) / level(100.0, 0.0)) < -20.0);
    assert!((db(level(1000.0, 0.0) / 0.212) as f64).abs() < 6.0, "a sine comes out about as loud as it went in");
}

// PACK-37: the two mics hear it differently, spread apart; at spread 0 they are one.
#[test]
fn two_mics_spread_apart() {
    let x = through(&rotary_patch(&[(SPREAD, 0.0)]), 3000.0, s(1.0), BLOCK);
    assert!(side(&x, 0) == side(&x, 1));
    let x = through(&rotary_patch(&[]), 3000.0, s(1.0), BLOCK);
    let (l, r) = (side(&x, 0), side(&x, 1));
    assert!(l.iter().zip(&r).filter(|(a, b)| a != b).count() > s(0.5));
}

// PACK-37: a silent input ends in exact silence, and then it is not active; nothing that isn't a
// number gets in.
#[test]
fn silence_ends_in_exact_silence() {
    let p = rotary_patch(&[(SPEED, 1.0), (DRIVE, 1.0)]);
    let x = play_at::<Rotary>(SR, 2, s(1.0), BLOCK, &|port, c, t| match port {
        IN if t < s(0.2) => [0.5, 0.3][c] * (t as f32 * 0.05).sin() + if t == 300 { f32::NAN } else { 0.0 },
        IN => 0.0,
        _ => p[port],
    });
    let l = side(&x, 0);
    assert!(peak(&l[..s(0.2)]) > 0.01 && l.iter().all(|v| v.is_finite()));
    let end = last_sound(&l).unwrap();
    assert!(end < s(0.3), "it rings until {end}");
    assert!(x.active[s(0.1)] && !x.active[s(0.9)]);
}

const DRIVE: usize = 5;

// PACK-37, RENDER-33: its rotors wait while the song is stopped and nothing comes in: a sound after a
// second of that plays as one at once, bit for bit; while the song plays, they turn.
#[test]
fn its_rotors_wait_while_stopped_and_silent() {
    let run = |playing: f32, from: usize| {
        let p = rotary_patch(&[(PLAYING, playing)]);
        let x = play_at::<Rotary>(SR, 1, from + s(0.5), BLOCK, &move |port, _, t| match port {
            IN if t >= from => 0.3 * ((t - from) as f32 * 0.07).sin(),
            IN => 0.0,
            _ => p[port],
        });
        side(&x, 0)[from..].to_vec()
    };
    let now = run(0.0, 0);
    assert!(run(0.0, s(1.0)) == now, "they turned while stopped and silent");
    assert!(run(1.0, s(1.0)) != now, "they stood still while the song played");
}

// RENDER-2: the same bits from run to run and whatever its blocks; ABI-5: a reset starts over, and
// nothing allocates while it plays.
#[test]
fn deterministic_reset_and_no_allocation() {
    let p = rotary_patch(&[(SPEED, 1.0), (DRIVE, 0.5)]);
    let play = |split: usize| {
        let p = p.clone();
        play_at::<Rotary>(SR, 2, s(1.0), split, &move |port, c, t| match port {
            IN => [0.3, 0.2][c] * ((t as f32) * [0.03, 0.11][c]).sin(),
            SPEED => (t > s(0.5)) as u8 as f32,
            _ => p[port],
        })
        .main()
        .to_vec()
    };
    let whole = play(BLOCK);
    assert!(play(BLOCK) == whole);
    for split in [1, 7, 64] {
        assert!(play(split) == whole, "split {split} differs");
    }
    let mut on = p.clone();
    on[IN] = 0.25;
    assert_reset_starts_over::<Rotary>(&on, s(0.2));
    let mut host = m2_kernel::Host::<Rotary>::of(Cfg::new(SR, BLOCK, 2));
    let before = counting::here();
    for b in 0..400 {
        for (port, v) in on.iter().enumerate() {
            host.port_mut(port).fill(*v);
        }
        host.port_mut(SPEED).fill((b / 100 % 2) as f32);
        host.process(BLOCK as u32);
        if b == 200 {
            host.reset();
        }
    }
    assert_eq!(counting::here() - before, 0, "it allocated or freed while it played");
}

#[test]
fn extreme_controls_never_make_nan() {
    for set in torture(&rotary_patch(&[]), &[IN]) {
        for sr in [SR, 8_000.0] {
            let set2 = set.clone();
            let x = play_at::<Rotary>(sr, 2, (0.1 * sr) as usize, BLOCK, &move |port, _, t| {
                if port == IN { 0.5 * (t as f32 * 0.1).sin() } else { set2[port] }
            });
            let l: Vec<f32> = x.main().iter().flat_map(|f| *f).collect();
            assert!(l.iter().all(|v| v.is_finite()) && peak(&l) < 4.0, "{set:?}: {}", peak(&l));
        }
    }
}
