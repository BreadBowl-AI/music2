//! PACK-37: the rotary's tube amp, the Leslie's, which an organ drives: the sums and differences of
//! its wheels the amp adds (its products), measured as the drive track's analysis measured them on
//! recordings of a real organ through a Leslie (`products`), the same notes at the same drawbars.

use m2_kernel::{Cfg, Event, Host, Kernel};

use super::*;
use crate::{Organ, Rotary};

/// The organ's inputs, in manifest order, and the drawbars' first.
const ORGAN: [&str; 19] = [
    "notes",
    "d16",
    "d5",
    "d8",
    "d4",
    "d3",
    "d2",
    "d1_6",
    "d1_3",
    "d1",
    "percussion",
    "harmonic",
    "decay",
    "vibrato",
    "click",
    "leak",
    "drive",
    "level",
    "playing",
];
const BARS: usize = 1;
const PERCUSSION: usize = 10;
const VIBRATO: usize = 13;
const LEAK: usize = 15;
const ROTARY: [&str; 8] = ["in", "speed", "wheel", "balance", "ramp", "drive", "spread", "playing"];
const SPEED: usize = 1;
const BALANCE: usize = 3;
const RAMP: usize = 4;
const DRIVE: usize = 5;
const SPREAD: usize = 6;

/// The B3's gear ratios, C to B, and each drawbar's footage in semitones over the key's 8′.
const RATIO: [f64; 12] = [
    85.0 / 104.0,
    71.0 / 82.0,
    67.0 / 73.0,
    105.0 / 108.0,
    103.0 / 100.0,
    84.0 / 77.0,
    74.0 / 64.0,
    98.0 / 80.0,
    96.0 / 74.0,
    88.0 / 64.0,
    67.0 / 46.0,
    108.0 / 70.0,
];
const FOOTAGE: [i32; 9] = [-12, 7, 0, 12, 19, 24, 28, 31, 36];

/// Wheel `n`'s frequency (1 to 91), from the gears.
fn wheel_hz(n: i32) -> f64 {
    20.0 * RATIO[((n - 1) % 12) as usize] * 2f64.powi((n - 1) / 12 + 1)
}

/// The wheel drawbar `b` of key `k` plays, folded into 1 to 91.
fn wheel_of(k: i32, b: usize) -> i32 {
    let mut w = k - 23 + FOOTAGE[b];
    while w < 1 {
        w += 12;
    }
    while w > 91 {
        w -= 12;
    }
    w
}

// ---------------------------------------------------------------- the products, measured

/// Where the products are read: from 60 Hz to 6 kHz.
const LO: f64 = 60.0;
const HI: f64 = 6000.0;
/// The Kaiser window's (β 20) main lobe, in bins each way.
const LOBE: f64 = 7.0;

/// The frequencies of the wheels `keys` play at the drawbars `bars` (each once).
fn wheels(keys: &[i32], bars: &[u8; 9]) -> Vec<f64> {
    let mut w: Vec<i32> = keys.iter().flat_map(|&k| (0..9).filter(|&b| bars[b] > 0).map(move |b| wheel_of(k, b))).collect();
    w.sort();
    w.dedup();
    w.into_iter().map(wheel_hz).collect()
}

/// The sums and differences of two wheels and of three, rounded to a thousandth of a hertz, each kept
/// if more than `gap` of itself and `hz` from every wheel and every product kept before it (the
/// two's first), between `LO` and `HI`.
fn candidates(base: &[f64], gap: f64, hz: f64) -> (Vec<f64>, Vec<f64>) {
    let n = base.len();
    let mut two = vec![];
    for i in 0..n {
        for j in i..n {
            two.extend([base[i] + base[j], (base[i] - base[j]).abs()]);
        }
    }
    let mut three = vec![];
    for i in 0..n {
        for j in i..n {
            for k in j..n {
                let (a, b, c) = (base[i], base[j], base[k]);
                three.extend([a + b + c, (a + b - c).abs(), (a - b + c).abs(), (-a + b + c).abs()]);
            }
        }
    }
    let mut taken = base.to_vec();
    let mut keep = |v: Vec<f64>| {
        let mut v: Vec<f64> = v.into_iter().map(|f| (f * 1000.0).round() / 1000.0).collect();
        v.sort_by(f64::total_cmp);
        v.dedup();
        let mut out = vec![];
        for f in v {
            if (LO..=HI).contains(&f) && taken.iter().all(|&t| (f - t).abs() > (gap * t).max(hz)) {
                out.push(f);
                taken.push(f);
            }
        }
        out
    };
    let two = keep(two);
    let three = keep(three);
    (two, three)
}

/// What the amp added to a held sound of `keys` at `bars`: the power at the sums and differences of
/// two of their wheels, and at those of three that two don't reach, each in dB against the wheels'
/// own power. Each is read over 1.5% of itself or the window's main lobe, whichever is wider, and
/// kept 3% or two lobes from every wheel (the rotor's Doppler spreads a partial about 1%); on `x`'s
/// first power-of-two samples (Kaiser, β 20), as the analysis read the recordings.
fn products(x: &[f32], keys: &[i32], bars: &[u8; 9]) -> (f64, f64) {
    let spec = spectrum(x, SR);
    let lobe = LOBE * spec[1].0;
    let at = |c: f64| spec.iter().filter(|s| (s.0 - c).abs() <= (0.015 * c).max(lobe)).map(|s| s.1).sum::<f64>();
    let base = wheels(keys, bars);
    let own: f64 = base.iter().filter(|&&c| (LO..=HI).contains(&c)).map(|&c| at(c)).sum();
    let (two, three) = candidates(&base, 0.03, 2.0 * lobe);
    let db = |p: f64| 10.0 * (p / own).max(1e-30).log10();
    (db(two.iter().map(|&c| at(c)).sum()), db(three.iter().map(|&c| at(c)).sum()))
}

// ---------------------------------------------------------------- the organ through its rotary

/// The organ holding `keys` from the start at `bars` (no percussion, no vibrato), `secs` long: its
/// sound, mono.
fn organ(keys: &[i32], bars: &[u8; 9], secs: f32) -> Vec<f32> {
    organ_leak(keys, bars, secs, 0.3)
}

/// The same, its wheels leaking `leak` (0.3 by default).
fn organ_leak(keys: &[i32], bars: &[u8; 9], secs: f32, leak: f32) -> Vec<f32> {
    let mut changes: Vec<(usize, f32)> = (0..9).map(|b| (BARS + b, bars[b] as f32)).collect();
    changes.extend([(PERCUSSION, 0.0), (VIBRATO, 0.0), (LEAK, leak)]);
    let p = patch("organ", &ORGAN, &changes);
    let mut host = Host::<Organ>::of(Cfg::new(SR, BLOCK, 1));
    let ons: Vec<Event> = keys
        .iter()
        .enumerate()
        .map(|(i, &k)| Event::On { frame: 0, id: i as u32, pitch: k as f32, velocity: 0.8, from_pitch: None })
        .collect();
    let mut out = vec![];
    for b in 0..s(secs) / BLOCK {
        host.events(0, if b == 0 { &ons } else { &[] });
        for (port, &v) in p.iter().enumerate().skip(1) {
            host.port_mut(port).fill(v);
        }
        host.process(BLOCK as u32);
        out.extend_from_slice(&host.port_mut(Organ::INPUTS)[..BLOCK]);
    }
    out
}

/// `x` through the rotary at `drive`, slow (or fast), its two sides mixed to one.
fn leslie(x: &[f32], drive: f32, speed: f32) -> Vec<f32> {
    let p = patch("rotary", &ROTARY, &[(SPEED, speed), (RAMP, 0.25), (DRIVE, drive)]);
    let x = x.to_vec();
    let n = x.len();
    let out = play_at::<Rotary>(SR, 1, n, BLOCK, &move |port, _, t| if port == 0 { x[t] } else { p[port] });
    out.main().iter().map(|f| 0.5 * (f[0] + f[1])).collect()
}

/// The organ holding `keys` at `bars` through the rotary at `drive`, slow: the products of its held
/// sound from 0.3 s, over `n` samples.
fn played(keys: &[i32], bars: &[u8; 9], drive: f32, n: usize) -> (f64, f64) {
    let x = leslie(&organ(keys, bars, 0.4 + n as f32 / SR), drive, 0.0);
    products(&x[s(0.3)..s(0.3) + n], keys, bars)
}

/// R2's twelve notes, 00 8880 000: each one's products, their median.
fn r2(drive: f32) -> (f64, f64) {
    let keys = [43, 50, 52, 53, 55, 62, 64, 65, 67, 74, 76, 77];
    let v: Vec<(f64, f64)> = keys.iter().map(|&k| played(&[k], &[0, 0, 8, 8, 8, 0, 0, 0, 0], drive, 1 << 15)).collect();
    (median(&v.iter().map(|p| p.0).collect::<Vec<_>>()), median(&v.iter().map(|p| p.1).collect::<Vec<_>>()))
}

/// R3's and R4's chords (one organ, one day): D3 D4 A4 at R3's drawbars and at R4's, and R4's
/// A2 A3 E4 G4, its 16′ the lowest A; and R5's C3 G3 C4 at 00 8888 000.
const R3_BARS: [u8; 9] = [8, 2, 8, 5, 5, 5, 0, 2, 3];
const R4_BARS: [u8; 9] = [8, 2, 6, 5, 6, 6, 0, 2, 2];
const R5_BARS: [u8; 9] = [0, 0, 8, 8, 8, 8, 0, 0, 0];

fn near(got: (f64, f64), want: (f64, f64), within: (f64, f64), what: &str) {
    assert!(
        (got.0 - want.0).abs() <= within.0 && (got.1 - want.1).abs() <= within.1,
        "{what}: the amp adds {:.1} dB at the sums and differences of two wheels and {:.1} at those of three; the recording {:.1} and {:.1}",
        got.0,
        got.1,
        want.0,
        want.1
    );
}

// PACK-37: at its rest (drive 0), the Leslie's amp adds to a chord what the real ones add, measured
// as `products` reads it on recordings of a Hammond through a Leslie, the rotors slow: R5's C minor
// chord (Maximilian Schönherr's C-Moll.ogg, Wikimedia Commons, CC BY-SA 3.0) −22.0 dB at the sums
// and differences of two wheels and −26.1 at those of three, each within 3 dB; R4's A chord
// (LezlieCabinetSequence.ogg, public domain), four keys and its lowest bass, −14.2 and −33.5, within
// 4; its D chord, on R4 (three takes: −26.5 to −28.6) and on R3 (LeslieCabinetSlowFastSlow.ogg,
// public domain, the same organ that day: −29.4), −28.0 within 5 (the amp gives it 4.5 dB more than
// they do). On R4 the A chord got 12.5 dB more than the D chord at about the same loudness (1.5 dB
// apart): the amp overloads in the bass first and the bass makes the highs gargle (its strongest
// product is G6 less A2). The amp gives it 5.6 dB more, so this holds more than 4. Before, the amp was
// 17 to 26 dB short at the sums and differences of three wheels, and gave the A chord no more than the
// D chord.
#[test]
fn at_rest_the_amp_adds_what_a_real_leslies_does() {
    near(played(&[48, 55, 60], &R5_BARS, 0.0, 1 << 16), (-22.0, -26.1), (3.0, 3.0), "R5's chord");
    let a = played(&[45, 57, 64, 67], &R4_BARS, 0.0, 1 << 15);
    near(a, (-14.2, -33.5), (4.0, 4.0), "R4's A chord");
    for (bars, n) in [(&R4_BARS, 1 << 14), (&R3_BARS, 1 << 16)] {
        let d = played(&[50, 62, 69], bars, 0.0, n);
        assert!(
            (d.0 + 28.0).abs() <= 5.0,
            "the D chord: the amp adds {:.1} dB at the sums and differences of two wheels; R3 and R4 −28.0",
            d.0
        );
        assert!(a.0 - d.0 > 4.0, "the A chord gets only {:.1} dB more than the D chord", a.0 - d.0);
    }
}

// PACK-37: a single note through it, as R2's twelve notes (hammondman's, freesound pack 18844, CC0,
// slow): −30.2 dB at the sums and differences of two wheels, −38.5 at those of three (medians). R2's
// organist played 4.5 dB hotter than R3's, R4's and R5's: drive 0.19. Each within 3 dB. Before, the
// three's were 22 dB short.
#[test]
fn a_note_gets_what_a_real_leslie_gives_it() {
    near(r2(4.5 / 24.0), (-30.2, -38.5), (3.0, 3.0), "R2's notes");
}

// PACK-37: the amp is before the crossover and the rotors, as in a Leslie's cabinet: the products of
// a driven low chord (every wheel under 900 Hz) above 1.2 kHz turn with the horn (their level rises
// and falls 6.6 times a second, fast), and with the horn off (balance −1) those above 2 kHz are gone
// (the drum's woofer passes little there: more than 25 dB down).
#[test]
fn the_amp_is_before_the_rotors() {
    let x = organ(&[50, 62, 69], &[8, 8, 8, 8, 0, 0, 0, 0, 0], 9.0);
    let run = |balance: f32| {
        let p = patch("rotary", &ROTARY, &[(SPEED, 1.0), (RAMP, 0.25), (DRIVE, 0.6), (BALANCE, balance)]);
        let x = x.clone();
        let out = play_at::<Rotary>(SR, 1, x.len(), BLOCK, &move |port, _, t| if port == 0 { x[t] } else { p[port] });
        out.main().iter().map(|f| f[0]).collect::<Vec<f32>>()
    };
    let both = run(0.0);
    let high = butter4(&both[s(4.0)..], SR, 1200.0, true);
    let rate = wobble_hz(&high, SR, 0.4, 9.0);
    assert!((rate - 6.6).abs() < 0.2, "the products above 1.2 kHz rise and fall {rate:.2} times a second");
    let above = |x: &[f32]| power_between(&spectrum(&x[s(4.0)..], SR), 2000.0, 6000.0);
    let drum = run(-1.0);
    let fall = above(&both) - above(&drum);
    assert!(fall > 25.0, "with the horn off, the products above 2 kHz fall only {fall:.1} dB");
}

// PACK-37: harder is grittier: from drive 0 to 1 a chord's products rise step by step, and driven
// all the way the sums and differences of three wheels are within 15 dB of the wheels themselves (the
// 122's push-pull amp clipped hard: mostly odd products). No recording of a Leslie driven that hard is
// free to use; this holds the amp's curve to what a tube amp does.
#[test]
fn harder_is_grittier() {
    let at = |drive: f32| played(&[48, 55, 60], &R5_BARS, drive, 1 << 15);
    let mut last = at(0.0);
    for drive in [0.25, 0.5, 0.75, 1.0] {
        let now = at(drive);
        assert!(now.0 > last.0 && now.1 > last.1, "drive {drive}: {now:?}, under {last:?}");
        last = now;
    }
    assert!(last.1 > -15.0, "driven all the way the threes' products are {:.1} dB", last.1);
}

// Prints the products the amp adds to R2's notes, R4's D and A chords, R3's and R5's chords, drive by
// drive, beside the recordings', for tuning it: `--ignored --nocapture`.
#[test]
#[ignore]
fn drive_table() {
    for i in 0..=20 {
        let drive = i as f32 * 0.05;
        let n2 = r2(drive);
        let d = played(&[50, 62, 69], &R4_BARS, drive, 1 << 14);
        let a = played(&[45, 57, 64, 67], &R4_BARS, drive, 1 << 15);
        let r3 = played(&[50, 62, 69], &R3_BARS, drive, 1 << 16);
        let r5 = played(&[48, 55, 60], &R5_BARS, drive, 1 << 16);
        eprintln!(
            "drive {drive:.2}: R2 notes {:6.1} {:6.1} | R4 D {:6.1} {:6.1} | R4 A {:6.1} {:6.1} | R3 D {:6.1} {:6.1} | R5 C {:6.1} {:6.1}",
            n2.0, n2.1, d.0, d.1, a.0, a.1, r3.0, r3.1, r5.0, r5.1
        );
    }
    eprintln!("recordings: R2 notes  -30.2  -38.5 | R4 D  -26.7  -53.8 | R4 A  -14.2  -33.5 | R3 D  -29.4  -55.7 | R5 C  -22.0  -26.1");
}

// The bar's "no aliasing": the amp's clip is anti-aliased (m2-dsp's antiderivative clip), so a key
// driven as the Rock preset drives it (0.65), 88 8800 000, folds back no more than the polysynth's
// saws may: −70 dB at C5 and C6 and −55 at C7 (A-weighted, against its harmonics). With no leakage and
// the mics together (spread 0), so neither the wheels' neighbours nor the rotor's own sidebands count
// as folding. Measured: −79, −74 and −60; at drive 1, C7 folds back −45.
#[test]
fn driven_it_folds_little_back() {
    for (key, limit) in [(72, -70.0), (84, -70.0), (96, -55.0)] {
        let x = organ_leak(&[key], &[8, 8, 8, 8, 0, 0, 0, 0, 0], 1.6, 0.0);
        let p = patch("rotary", &ROTARY, &[(DRIVE, 0.65), (SPREAD, 0.0)]);
        let out = play_at::<Rotary>(SR, 1, x.len(), BLOCK, &move |port, _, t| if port == 0 { x[t] } else { p[port] });
        let y: Vec<f32> = out.main().iter().map(|f| f[0]).collect();
        // The registration's partials are the harmonics of half the key's pitch (its 16′).
        let f0 = 440.0 * 2f32.powf((key as f32 - 69.0) / 12.0) / 2.0;
        let a = alias_db(&y[s(0.5)..], f0, SR);
        assert!(a <= limit, "key {key} at drive 0.65 folds back {a:.1} dB");
    }
}
