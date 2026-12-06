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

// PACK-37: once at speed, the horn turns at 0.67 Hz slow and 6.6 fast, the drum at 0.67 and 5.95:
// each mic hears its level rise and fall that often. Measured: the horn's 6.6 fast on two recordings
// of a Hammond through a Leslie (Wikimedia Commons, public domain: LeslieCabinetSlowFastSlow.ogg 6.59
// Hz, LezlieCabinetSequence.ogg 6.60 and 6.61 Hz; 6.75 before, which they contradict); its 0.67 slow
// and the drum's 5.95 fast as Herrera, Hanson and Abel measured a Leslie 122 ("Discrete Time
// Emulation of the Leslie Speaker", AES 127th Convention, 2009: 0.672 and 5.955 Hz; the recordings'
// slow horn turned slower still, about 0.52 Hz, and 0.80 before was faster than both); the drum's
// 0.67 slow as John Fisher measured a Leslie 147 (HammondWiki, LeslieRotationSpeed: 40 RPM).
#[test]
fn the_rotors_turn_at_their_speeds() {
    for (hz, slow, fast) in [(4000.0, 0.67, 6.6), (150.0, 0.67, 5.95)] {
        for (speed, want) in [(0.0, slow), (1.0, fast)] {
            // Past the drum's slowest ramp, then 20 s to measure.
            let x = side(&through(&rotary_patch(&[(SPEED, speed), (RAMP, 0.25)]), hz, s(25.0), BLOCK), 0);
            let got = wobble_hz(&x[s(5.0)..], SR, 0.4, 9.0);
            assert!((got / want - 1.0).abs() < 0.02, "{hz} Hz at speed {speed}: turns at {got} Hz, not {want}");
        }
    }
}

// PACK-37: the horn heads for a new speed in about a second, the drum over seconds, as on the
// recording LeslieCabinetSlowFastSlow.ogg (Wikimedia Commons, public domain): its rotors' rates over
// time, fitted, put the horn 90% of the way from slow to fast in 1.25 s and back in 1.48 s, and the
// drum in about 7.3 s up (its median rate turn by turn) and 6.6 s down (both from noisier data).
// Before, the horn did it in 0.37 and 0.74 s and the drum came down in 3.2 s (Herrera et al.'s time
// constants), which that recording contradicts. Times `ramp`; each within 2%, as before.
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
    for (rotor, up, down) in [(Rotor::horn(), 1.25, 1.48), (Rotor::drum(), 7.3, 6.6)] {
        for ramp in [1.0, 2.0] {
            let (u, d) = (ninety(rotor, true, ramp), ninety(rotor, false, ramp));
            assert!((u / (up * ramp) - 1.0).abs() < 0.02, "up in {u} s, not {}", up * ramp);
            assert!((d / (down * ramp) - 1.0).abs() < 0.02, "down in {d} s, not {}", down * ramp);
        }
    }
    assert!(Rotor::horn().fast > 6.5 && Rotor::drum().slow < 0.7);
}

// ---------------------------------------------------------------- against the recordings
// Two recordings of a Hammond through a Leslie, public domain on Wikimedia Commons:
// LeslieCabinetSlowFastSlow.ogg (a chord held, the rotors slow, fast from 3.8 s, slow from 13.6 s)
// and LezlieCabinetSequence.ogg (a chord, fast three times). Measured on both sides of each by the
// organ track's analysis, as these tests measure (`band_swing`, `pitch_swing`). The chord the tests
// play in is that recording's: its partials, at their levels (dB under its strongest).

/// LeslieCabinetSlowFastSlow.ogg's chord, its first 3.4 s (slow): Hz and dB under the strongest.
const CHORD: [(f32, f32); 14] = [
    (73.37, 0.0),
    (146.74, -7.5),
    (220.11, -12.7),
    (293.52, -23.7),
    (440.09, -20.0),
    (587.32, -11.3),
    (660.72, -30.4),
    (879.82, -15.3),
    (1174.36, -22.2),
    (1317.61, -21.6),
    (1761.52, -19.7),
    (2348.73, -30.4),
    (2639.58, -34.7),
    (3519.38, -36.4),
];

/// That chord (peaking near 0.35) through the rotary set `p`, `secs` long: both sides.
fn chord_through(p: &[f32], secs: f32) -> (Vec<f32>, Vec<f32>) {
    let p = p.to_vec();
    let x = play_at::<Rotary>(SR, 1, s(secs), BLOCK, &move |port, _, t| {
        if port != IN {
            return p[port];
        }
        let t = t as f32 / SR;
        CHORD.iter().enumerate().map(|(i, &(f, l))| 0.12 * 10f32.powf(l / 20.0) * (std::f32::consts::TAU * f * t + i as f32).sin()).sum()
    });
    (side(&x, 0), side(&x, 1))
}

// PACK-37: the horn's level swings as the recordings' does as it turns: above 1.2 kHz, from its 5th
// to its 95th percentile, 5.1 to 6.1 dB fast (mean 5.9, six sides) and 6.0 to 7.1 dB slow (mean 6.7,
// four); the drum's, from 80 to 500 Hz, 3.8 to 5.1 dB fast (mean 4.7) and 3.6 to 4.2 dB slow (mean
// 3.9). Each within 1.5 dB of the mean. Before, the horn swung 10.4 dB fast and 12.3 slow.
#[test]
fn the_rotors_swing_the_level_as_a_real_ones_do() {
    for (speed, horn, drum) in [(1.0, 5.9, 4.7), (0.0, 6.7, 3.9)] {
        // Past the drum's ramp, then a few turns at slow.
        let (l, r) = chord_through(&rotary_patch(&[(SPEED, speed), (RAMP, 0.25)]), 9.0);
        for x in [&l, &r] {
            let tail = &x[s(4.0)..];
            let (h, d) = (band_swing(tail, SR, 1200.0, 6000.0), band_swing(tail, SR, 80.0, 500.0));
            assert!((h - horn).abs() < 1.5, "speed {speed}: the horn swings {h:.1} dB, the recordings {horn}");
            assert!((d - drum).abs() < 1.5, "speed {speed}: the drum swings {d:.1} dB, the recordings {drum}");
        }
    }
}

// PACK-37: fast, the horn's Doppler shift swings a partial's pitch as on the recordings: their A6
// (1761.5 Hz), alone in a band about it, 39.8 to 44.6 cents from its 5th to its 95th percentile
// (mean 42.4, six sides); within 8 cents. Before, 68 cents.
#[test]
fn the_horn_shifts_the_pitch_as_a_real_one_does() {
    let x = side(&through(&rotary_patch(&[(SPEED, 1.0), (RAMP, 0.25), (BALANCE, 1.0)]), 1761.5, s(5.0), BLOCK), 0);
    let swing = pitch_swing(&x[s(2.0)..], SR);
    assert!((swing - 42.4).abs() < 8.0, "it swings {swing:.1} cents, the recordings 42.4");
}

// PACK-37: the two mics hear the horn's beam half a turn or a little less apart, as on the recordings
// (the lag between their two sides' horn levels: 0.45 and 0.45 to 0.50 of a turn on the first, 0.35
// and 0.42 on the second), and the two sides' highs alike only by chance, where the cabinet makes
// them differ: above 1.2 kHz they correlated 0.00 to 0.11, and from 500 Hz to 1.2 kHz 0.04 to 0.26
// (a band's sides, through `butter4`). Below 500 Hz the recordings' two sides differ more than a
// cabinet can make them (0.31 to 0.85): their room's, which no cabinet has, so not tested here.
#[test]
fn the_mics_hear_it_as_on_the_recordings() {
    for (speed, rate) in [(1.0, 6.6), (0.0, 0.67)] {
        let (l, r) = chord_through(&rotary_patch(&[(SPEED, speed), (RAMP, 0.25)]), 9.0);
        let (l, r) = (&l[s(4.0)..], &r[s(4.0)..]);
        let (hl, hr) = (band_level(l, SR, 1200.0, 6000.0), band_level(r, SR, 1200.0, 6000.0));
        let (ml, mr) = (hl.iter().sum::<f64>() / hl.len() as f64, hr.iter().sum::<f64>() / hr.len() as f64);
        let half = (500.0 / rate) as i64;
        let at = |k: i64| -> f64 {
            (0..hl.len() as i64)
                .filter(|&i| i + k >= 0 && i + k < hr.len() as i64)
                .map(|i| (hl[i as usize] - ml) * (hr[(i + k) as usize] - mr))
                .sum()
        };
        let lag = (-half..=half).map(|k| (k, at(k))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap().0;
        let turns = (lag as f64 * rate / 1000.0).abs();
        assert!((0.33..=0.5).contains(&turns), "speed {speed}: the mics hear the horn {turns:.2} of a turn apart");
        let correlation = |lo: f64, hi: f64| {
            let band = |x: &[f32]| butter4(&butter4(x, SR, lo, true), SR, hi, false);
            let (a, b) = (band(l), band(r));
            let (ma, mb) =
                (a.iter().map(|&v| v as f64).sum::<f64>() / a.len() as f64, b.iter().map(|&v| v as f64).sum::<f64>() / b.len() as f64);
            let cov: f64 = a.iter().zip(&b).map(|(&x, &y)| (x as f64 - ma) * (y as f64 - mb)).sum();
            let var = |x: &[f32], m: f64| x.iter().map(|&v| (v as f64 - m).powi(2)).sum::<f64>();
            cov / (var(&a, ma) * var(&b, mb)).sqrt()
        };
        let (high, middle) = (correlation(1200.0, 6000.0), correlation(500.0, 1200.0));
        assert!((-0.15..=0.25).contains(&high), "speed {speed}: above 1.2 kHz the two sides correlate {high:.2}");
        assert!((-0.1..=0.45).contains(&middle), "speed {speed}: from 500 Hz to 1.2 kHz the two sides correlate {middle:.2}");
    }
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
