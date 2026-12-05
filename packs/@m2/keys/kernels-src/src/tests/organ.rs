//! PACK-37: the organ, one tone generator all its keys share: its wheels' pitches by the B3's gear
//! ratios, foldback, drawbars, shared wheels, the percussion, the click, the release, no velocity,
//! the mod wheel, its clock, and what every kernel guarantees.

use m2_kernel::{Cfg, Event, Host, Kernel};

use super::*;
use crate::Organ;

const NAMES: [&str; 19] = [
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
const D16: usize = 1;
const D8: usize = 3;
const D4: usize = 4;
const D1: usize = 9;
const PERCUSSION: usize = 10;
const HARMONIC: usize = 11;
const DECAY: usize = 12;
const VIBRATO: usize = 13;
const CLICK: usize = 14;
const LEAK: usize = 15;
const DRIVE: usize = 16;
const PLAYING: usize = 18;

/// The B3's gear ratios, C to B: a wheel's frequency is its note's ratio × 20 turns a second × its teeth.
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

/// Wheel `n`'s frequency (1 to 91), worked out here from the B3's gears, not from the kernel.
fn wheel_hz(n: i32) -> f64 {
    let (c, o) = ((n - 1) % 12, (n - 1) / 12);
    20.0 * RATIO[c as usize] * 2f64.powi(o + 1)
}

/// The organ's patch: the manifest's defaults with `changes`.
fn organ_patch(changes: &[(usize, f32)]) -> Vec<f32> {
    patch("organ", &NAMES, changes)
}

/// A plain patch: only the drawbars given, no percussion, vibrato, click, leak or drive.
fn plain(bars: &[(usize, f32)]) -> Vec<f32> {
    let mut c = vec![(D16, 0.0), (2, 0.0), (D8, 0.0), (PERCUSSION, 0.0), (VIBRATO, 0.0), (CLICK, 0.0), (LEAK, 0.0), (DRIVE, 0.0)];
    c.extend_from_slice(bars);
    organ_patch(&c)
}

/// A key: its pitch, the frame it goes down and the frame it comes up.
#[derive(Clone, Copy)]
struct Key(f32, usize, usize);

/// What the organ played: its sound, its wheel output, and whether it was active after each block.
struct Out {
    sound: Vec<f32>,
    wheel: Vec<f32>,
    active: Vec<bool>,
}

/// The organ at `sr`, in blocks of `block`, playing `keys` and the MIDI `midi`, `inputs` held.
fn play_organ(sr: f32, block: usize, inputs: &[f32], keys: &[Key], midi: &[(usize, [u8; 3])], frames: usize) -> Out {
    play_with(Host::<Organ>::of(Cfg::new(sr, block, 1)), block, inputs, keys, midi, frames).0
}

fn play_with(
    mut host: Host<Organ>,
    block: usize,
    inputs: &[f32],
    keys: &[Key],
    midi: &[(usize, [u8; 3])],
    frames: usize,
) -> (Out, Host<Organ>) {
    let mut out = Out { sound: vec![], wheel: vec![], active: vec![] };
    let mut t = 0;
    let mut allocs = 0;
    while t < frames {
        let n = block.min(frames - t);
        let mut evs = vec![];
        for &(at, bytes) in midi {
            if (t..t + n).contains(&at) {
                evs.push((at, 0, Event::Midi { frame: at - t, bytes }));
            }
        }
        for (id, k) in keys.iter().enumerate() {
            if (t..t + n).contains(&k.2) {
                evs.push((k.2, 1, Event::Off { frame: k.2 - t, id: id as u32, velocity: 0.5 }));
            }
            if (t..t + n).contains(&k.1) {
                evs.push((k.1, 2, Event::On { frame: k.1 - t, id: id as u32, pitch: k.0, velocity: 0.8, from_pitch: None }));
            }
        }
        // At one frame: controllers, then Offs, then Ons (RENDER-14).
        evs.sort_by_key(|e| (e.0, e.1));
        host.events(0, &evs.iter().map(|e| e.2).collect::<Vec<_>>());
        for (p, &v) in inputs.iter().enumerate().skip(1) {
            host.port_mut(p).fill(v);
        }
        let before = counting::here();
        host.process(n as u32);
        allocs += counting::here() - before;
        out.sound.extend_from_slice(&host.port_mut(Organ::INPUTS)[..n]);
        out.wheel.extend_from_slice(&host.port_mut(Organ::INPUTS + 1)[..n]);
        out.active.extend((0..n).map(|_| host.active()));
        t += n;
    }
    assert_eq!(allocs, 0, "it allocated or freed while it played");
    (out, host)
}

/// One key held for `secs`, at 48 kHz.
fn held(inputs: &[f32], pitch: f32, secs: f32) -> Vec<f32> {
    play_organ(SR, BLOCK, inputs, &[Key(pitch, 0, s(secs) + 1)], &[], s(secs)).sound
}

/// The frequency of a sine, from the times it crosses zero going up, over all of `x`.
fn measured_hz(x: &[f32], sr: f32) -> f64 {
    let ups: Vec<f64> = (1..x.len())
        .filter(|&i| x[i - 1] < 0.0 && x[i] >= 0.0)
        .map(|i| (i - 1) as f64 + x[i - 1] as f64 / (x[i - 1] - x[i]) as f64)
        .collect();
    assert!(ups.len() > 10, "too few cycles to measure");
    sr as f64 * (ups.len() - 1) as f64 / (ups[ups.len() - 1] - ups[0])
}

// ---------------------------------------------------------------- the wheels

// PACK-37: each wheel plays at its gear ratio's frequency, within 0.05 cents, measured, across the
// keyboard and at 44.1, 48 and 96 kHz; A4 is 440 Hz, and none is more than 0.71 cents from equal
// temperament.
#[test]
fn each_wheel_plays_its_gear_ratio() {
    for sr in [44_100.0, SR, 96_000.0] {
        for key in [24, 31, 36, 45, 57, 64, 69, 80, 90, 96] {
            let x = play_organ(sr, BLOCK, &plain(&[(D8, 8.0)]), &[Key(key as f32, 0, usize::MAX)], &[], (1.2 * sr) as usize).sound;
            let wheel = key - 23;
            let f = measured_hz(&x[(0.2 * sr) as usize..], sr);
            let c = cents(f, wheel_hz(wheel));
            assert!(c.abs() < 0.05, "key {key} at {sr}: {f} Hz, {c} cents from wheel {wheel}'s {}", wheel_hz(wheel));
            let et = 440.0 * 2f64.powf((key as f64 - 69.0) / 12.0);
            assert!(cents(f, et).abs() < 0.72, "key {key}: {} cents from equal temperament", cents(f, et));
        }
    }
    assert!((wheel_hz(46) - 440.0).abs() < 1e-9);
}

// PACK-37: a drawbar past the top wheel folds back an octave at a time (the 1' of the top C), a 16'
// below the bottom wheel folds up, and a key past 24 to 108 plays as the key an octave at a time
// into them.
#[test]
fn drawbars_fold_back_at_the_ends() {
    let top = held(&plain(&[(D1, 8.0)]), 96.0, 1.0);
    // 96 − 23 + 36 = 109, folded to 97, then 85.
    assert!(cents(measured_hz(&top[s(0.2)..], SR), wheel_hz(85)).abs() < 0.05);
    let bottom = held(&plain(&[(D16, 8.0)]), 24.0, 1.5);
    // 24 − 23 − 12 = −11, folded to 1.
    assert!(cents(measured_hz(&bottom[s(0.2)..], SR), wheel_hz(1)).abs() < 0.05);
    let low = held(&plain(&[(D8, 8.0)]), 10.0, 1.0);
    assert!(cents(measured_hz(&low[s(0.2)..], SR), wheel_hz(34 - 23)).abs() < 0.05, "key 10 plays as key 34");
    let high = held(&plain(&[(D8, 8.0)]), 120.0, 1.0);
    assert!(cents(measured_hz(&high[s(0.2)..], SR), wheel_hz(108 - 23)).abs() < 0.05, "key 120 plays as key 108");
}

// PACK-37: each drawbar plays its own footage, and each step down from 8 is 3 dB; 0 is silent.
#[test]
fn each_drawbar_plays_its_footage_3_db_a_step() {
    let offsets = [-12, 7, 0, 12, 19, 24, 28, 31, 36];
    for (b, o) in offsets.iter().enumerate() {
        let x = held(&plain(&[(1 + b, 8.0)]), 48.0, 1.0);
        let f = measured_hz(&x[s(0.2)..], SR);
        assert!(cents(f, wheel_hz(48 - 23 + o)).abs() < 0.05, "drawbar {} plays wheel {}: {f} Hz", NAMES[1 + b], 48 - 23 + o);
    }
    let full = rms(&held(&plain(&[(D8, 8.0)]), 60.0, 0.5)[s(0.1)..]);
    for n in [7.0, 5.0, 2.0, 1.0] {
        let x = rms(&held(&plain(&[(D8, n)]), 60.0, 0.5)[s(0.1)..]);
        // Each step halves its power: 3.01 dB.
        let want = 10.0 * 0.5f32.log10() * (8.0 - n);
        assert!((db(x / full) - want).abs() < 0.05, "drawbar at {n}: {} dB, not {want}", db(x / full));
    }
    assert!(held(&plain(&[(D8, 0.0)]), 60.0, 0.5).iter().all(|&v| v == 0.0), "all drawbars in is silence");
}

// PACK-37: two keys that reach one wheel play it once, louder, in phase: the 4' of C3 and the 8' of
// C4 are one wheel, so together it is 6 dB up.
#[test]
fn two_keys_on_one_wheel_add_in_phase() {
    let p = plain(&[(D8, 8.0), (D4, 8.0)]);
    let one = play_organ(SR, BLOCK, &plain(&[(D8, 8.0)]), &[Key(60.0, 0, usize::MAX)], &[], s(0.6)).sound;
    let both = play_organ(SR, BLOCK, &p, &[Key(48.0, 0, usize::MAX), Key(60.0, 0, usize::MAX)], &[], s(0.6)).sound;
    let f = wheel_hz(60 - 23);
    let at = |x: &[f32]| power_at(&spectrum(&x[s(0.1)..], SR), f);
    assert!((at(&both) - at(&one) - 6.02).abs() < 0.1, "{} dB louder", at(&both) - at(&one));
}

// PACK-37: a wheel's neighbours leak in, about 45 dB down, times `leak`; none without it.
#[test]
fn a_held_wheel_leaks_its_neighbours() {
    let f = wheel_hz(60 - 23);
    let partner = wheel_hz(60 - 23 + 48);
    let spec = |leak: f32| spectrum(&held(&plain(&[(D8, 8.0), (LEAK, leak)]), 60.0, 1.0)[s(0.1)..], SR);
    let full = spec(1.0);
    let leaked = power_at(&full, partner) - power_at(&full, f);
    assert!((-55.0..-35.0).contains(&leaked), "its compartment's partner {leaked} dB");
    let none = spec(0.0);
    assert!(power_at(&none, partner) - power_at(&none, f) < -120.0, "no leak without it");
}

// ---------------------------------------------------------------- percussion

/// The percussion alone (every drawbar in) on `key`, `harmonic` 0 second, 1 third.
fn percussion(harmonic: f32, decay: f32, keys: &[Key], frames: usize) -> Vec<f32> {
    let p = plain(&[(PERCUSSION, 1.0), (HARMONIC, harmonic), (DECAY, decay)]);
    play_organ(SR, BLOCK, &p, keys, &[], frames).sound
}

// PACK-37: the percussion plays only its harmonic, the 4' wheel or the 2⅔', and falls to −60 dB in
// 1 s (fast) or 4 s (slow).
#[test]
fn percussion_plays_only_its_harmonic() {
    let (second, third) = (wheel_hz(60 - 23 + 12), wheel_hz(60 - 23 + 19));
    for (h, on, off) in [(0.0, second, third), (1.0, third, second)] {
        let x = percussion(h, 0.0, &[Key(60.0, 0, usize::MAX)], s(0.3));
        let spec = spectrum(&x[s(0.01)..], SR);
        let gap = power_at(&spec, on) - power_at(&spec, off);
        assert!(gap > 60.0, "harmonic {h}: only {gap} dB over the other");
        assert!(power_at(&spec, on) - power_at(&spec, wheel_hz(60 - 23)) > 60.0, "nothing at the note itself");
    }
    for (decay, secs) in [(0.0, 1.0), (1.0, 4.0)] {
        let x = percussion(1.0, decay, &[Key(60.0, 0, usize::MAX)], s(1.2 * secs));
        let (start, end) = (rms(&x[s(0.02)..s(0.04)]), rms(&x[s(secs - 0.01)..s(secs + 0.01)]));
        let fell = db(end / start);
        assert!((-63.0..-57.0).contains(&fell), "decay {decay}: {fell} dB in {secs} s");
    }
}

// PACK-37: single-trigger: a key that goes down while another is held joins the percussion where it
// is; with every key up, the next one starts it at full again.
#[test]
fn percussion_is_single_trigger() {
    let f = wheel_hz(67 - 23 + 19);
    let at = |x: &[f32], from: f32| power_at(&spectrum(&x[s(from)..s(from + 0.05)], SR), f);
    // G4 at 0.5 s while C4 is held: its percussion starts 30 dB down (fast falls 60 dB in 1 s).
    let legato = percussion(1.0, 0.0, &[Key(60.0, 0, usize::MAX), Key(67.0, s(0.5), usize::MAX)], s(0.6));
    // G4 at 0.5 s, C4 let go at 0.3 s: a fresh start.
    let fresh = percussion(1.0, 0.0, &[Key(60.0, 0, s(0.3)), Key(67.0, s(0.5), usize::MAX)], s(0.6));
    let gap = at(&fresh, 0.5) - at(&legato, 0.5);
    assert!((25.0..35.0).contains(&gap), "a legato key's percussion {gap} dB under a fresh one");
    // Keys down together (a chord) all get it.
    let chord = percussion(1.0, 0.0, &[Key(60.0, 0, usize::MAX), Key(67.0, 0, usize::MAX)], s(0.1));
    let alone = percussion(1.0, 0.0, &[Key(67.0, 0, usize::MAX)], s(0.1));
    assert!((at(&chord, 0.0) - at(&alone, 0.0)).abs() < 0.5);
}

// PACK-37: while the percussion is on, the 1' is silent; its level is the knob's (0.5, a B3's soft, is
// 6 dB under 1, its normal), and the drawbars play 3 dB times it down.
#[test]
fn percussion_takes_the_1_foot_and_sets_the_levels() {
    let one_foot = |perc: f32| {
        let spec = spectrum(&held(&plain(&[(D1, 8.0), (PERCUSSION, perc), (HARMONIC, 1.0)]), 48.0, 0.5)[s(0.01)..], SR);
        power_at(&spec, wheel_hz(48 - 23 + 36)) - power_at(&spec, wheel_hz(48 - 23 + 19))
    };
    assert!(one_foot(0.0) > 100.0, "the 1' is silent with the percussion off");
    assert!(one_foot(0.3) < -100.0, "the 1' plays while the percussion is on: {} dB", one_foot(0.3));
    let level = |perc: f32| rms(&percussion_at(perc)[s(0.01)..s(0.03)]);
    assert!((db(level(0.5) / level(1.0)) + 6.02).abs() < 0.1, "half is {} dB", db(level(0.5) / level(1.0)));
    let bars = |perc: f32| {
        let x = held(&plain(&[(D8, 8.0), (PERCUSSION, perc), (HARMONIC, 1.0)]), 60.0, 0.5);
        power_at(&spectrum(&x[s(0.1)..], SR), wheel_hz(60 - 23))
    };
    for perc in [0.5, 1.0] {
        assert!((bars(perc) - bars(0.0) + 3.01 * perc as f64).abs() < 0.1, "percussion {perc} takes {} dB", bars(0.0) - bars(perc));
    }
}

fn percussion_at(level: f32) -> Vec<f32> {
    let p = plain(&[(PERCUSSION, level), (HARMONIC, 1.0)]);
    play_organ(SR, BLOCK, &p, &[Key(60.0, 0, usize::MAX)], &[], s(0.1)).sound
}

// ---------------------------------------------------------------- click and release

// PACK-37: the key click is short: at `click` 1 its highs (above about 6 kHz) come within 35 dB of
// the note's whole power in its first 4 ms, and are gone, 90 dB under it, by 10 ms; at 0 there is
// none, the note fading in with nothing high in it 60 dB under it. Never a low thump: what it adds
// is high.
#[test]
fn the_key_click_is_short() {
    let x = |click: f32| held(&plain(&[(D8, 8.0), (CLICK, click)]), 60.0, 0.3);
    let (on, off) = (x(1.0), x(0.0));
    let note = 20.0 * (rms(&on[s(0.1)..s(0.2)]) as f64).log10();
    let click = highs_db(&on, 0, s(0.004)) - note;
    assert!(click > -35.0, "click 1: its highs {click} dB under the note");
    assert!(highs_db(&on, s(0.01), s(0.02)) - note < -90.0, "the click is still there at 10 ms");
    let none = highs_db(&off, 0, s(0.004)) - note;
    assert!(none < -60.0, "click 0: its highs only {none} dB under the note");
    // What the click adds below 120 Hz is far under what it adds above 1 kHz: no thump. On C6, so
    // what the faster start adds about the note itself (its 1 kHz, give or take 250 Hz) is not low.
    let x = |click: f32| held(&plain(&[(D8, 8.0), (CLICK, click)]), 84.0, 0.3);
    let (on, off) = (x(1.0), x(0.0));
    // The difference, in the middle of a window long enough to tell 120 Hz from 0.
    let diff: Vec<f32> = std::iter::repeat_n(0.0, 4096).chain(on.iter().zip(&off).map(|(a, b)| a - b).take(4096)).collect();
    let spec = spectrum(&diff, SR);
    let (low, high) = (power_between(&spec, 20.0, 120.0), power_between(&spec, 1000.0, 10_000.0));
    assert!(low < high - 10.0, "the click thumps: {low} dB low, {high} dB high");
}

// PACK-37: let go, a key fades over 10 ms with no click, and the organ ends in exact silence; while
// a key is held or its sound rings it is active, then not.
#[test]
fn a_release_ends_in_exact_silence_with_no_click() {
    for vibrato in [0.0, 6.0] {
        let p = plain(&[(D16, 8.0), (D8, 8.0), (4 + 1, 8.0), (CLICK, 1.0), (VIBRATO, vibrato)]);
        let o = play_organ(SR, BLOCK, &p, &[Key(60.0, 0, s(0.5))], &[], s(1.0));
        let x = &o.sound;
        assert!(peak(&x[..s(0.5)]) > 0.05);
        let end = last_sound(x).expect("it sounded");
        assert!(end < s(0.5) + s(0.025), "vibrato {vibrato}: the release ends at {} ms", (end as f32 - s(0.5) as f32) / 48.0);
        assert!(highs_db(x, s(0.5), s(0.51)) < highs_db(x, s(0.48), s(0.5)) + 3.0, "the release clicks");
        assert!(o.active[s(0.45)] && !o.active[s(0.9)]);
    }
    assert!(play_organ(SR, BLOCK, &organ_patch(&[]), &[], &[], s(0.3)).sound.iter().all(|&v| v == 0.0), "no key, no sound");
}

// ---------------------------------------------------------------- against the recordings
// R1: a Hammond M-100's "flute" C (C5, MIDI 72), recorded dry from its line out (freesound 244711 by
// Olichite, CC0): a tonewheel organ's wheels and contacts with no speaker or room. Its registration,
// from its partials: the 2⅔′ strongest, the 1⅗′ 4.1 dB and the 8′ 7.5 dB under it. R2: twelve notes of
// a real organ through a Leslie turning slow (freesound pack 18844 by hammondman, CC0), the 8′, 4′
// and 2⅔′ about even. Measured by the organ track's analysis as these tests measure (`click_of`,
// `power_at`).

/// R1's registration: the 8′ at 5, the 2⅔′ at 8, the 1⅗′ at 7, the rest in, as the organ opens.
fn r1(changes: &[(usize, f32)]) -> Vec<f32> {
    let mut c = vec![(D16, 0.0), (2, 0.0), (D8, 5.0), (D4, 0.0), (5, 8.0), (6, 0.0), (7, 7.0), (8, 0.0), (D1, 0.0)];
    c.extend_from_slice(&[(PERCUSSION, 0.0), (VIBRATO, 0.0), (DRIVE, 0.0)]);
    c.extend_from_slice(changes);
    organ_patch(&c)
}

// PACK-37: the key click is as loud and as short as R1's: its level above 6 kHz peaks 7.4 dB under the
// steady note's and stays within 20 dB of that for 4.0 ms. Over five presses (the wheels' phases
// differ each time), the median within 4 dB and between 2 and 7 ms. Before, it peaked 24.7 dB under:
// a noise burst, where the real click is the wheels' own sound switched hard by bouncing contacts.
#[test]
fn the_key_click_is_as_loud_and_short_as_a_real_ones() {
    let keys: Vec<Key> = (0..5).map(|i| Key(72.0, s(0.2 + 0.9 * i as f32), s(0.2 + 0.9 * i as f32 + 0.6))).collect();
    let x = play_organ(SR, BLOCK, &r1(&[]), &keys, &[], s(4.8)).sound;
    let (peaks, lengths): (Vec<f64>, Vec<f64>) = keys.iter().map(|k| click_of(&x, SR, k.1)).unzip();
    let (peak, length) = (median(&peaks), median(&lengths));
    assert!((peak + 7.4).abs() < 4.0, "the click peaks {peak:.1} dB against the note, R1's -7.4 ({peaks:?})");
    assert!((2.0..=7.0).contains(&length), "the click lasts {length:.1} ms, R1's 4.0 ({lengths:?})");
}

// PACK-37: a drawbar pushed in still leaks its contact's wheel as R1's do, at `leak`'s opening: on
// R1, the 5⅓′, 2′ and 1′ (all in) sound 51.5, 54.0 and 49.3 dB under the 2⅔′; here each within 4 dB of
// their mean, 51.6. A wheel's neighbours leak less: R1's F♯6 beside its G6, 57.2 dB under; under 55.
#[test]
fn a_pushed_in_drawbar_leaks_as_a_real_ones() {
    let x = held(&r1(&[(D8, 0.0), (7, 0.0)]), 72.0, 1.0);
    let spec = spectrum(&x[s(0.2)..], SR);
    let at = |w: i32| power_at(&spec, wheel_hz(w));
    let g6 = at(72 - 23 + 19);
    for (name, w) in [("5 1/3'", 72 - 23 + 7), ("2'", 72 - 23 + 24), ("1'", 72 - 23 + 36)] {
        let leak = at(w) - g6;
        assert!((leak + 51.6).abs() < 4.0, "the {name} leaks {leak:.1} dB under the 2 2/3', R1's -51.6");
    }
    for w in [72 - 23 + 18, 72 - 23 + 20] {
        assert!(at(w) - g6 < -55.0, "wheel {w} beside it leaks {:.1} dB", at(w) - g6);
    }
}

// PACK-37: a wheel has a little of its octave, as R1's: its E7 (the 1⅗′) has 43.9 dB under it at E8,
// which is no drawbar of that key; within 3 dB.
#[test]
fn a_wheel_has_a_little_of_its_octave() {
    let x = held(&r1(&[(D8, 0.0), (5, 0.0), (7, 8.0)]), 72.0, 1.0);
    let spec = spectrum(&x[s(0.2)..], SR);
    let e7 = 72 - 23 + 28;
    let octave = power_at(&spec, wheel_hz(e7 + 12)) - power_at(&spec, wheel_hz(e7));
    assert!((octave + 43.9).abs() < 3.0, "its octave is {octave:.1} dB under it, R1's -43.9");
}

// PACK-37: through the rotary turning slow, the click is as R2's: its level above 6 kHz peaks a median
// 35.9 dB under the steady note over R2's twelve notes (from -25.8 to -46.0), here within 6 dB over
// the same notes. The real horn passes little above 6 kHz, so the click it plays is far quieter than
// R1's dry one.
#[test]
fn through_the_rotary_the_click_is_as_a_real_ones() {
    let notes = [43.0, 50.0, 52.0, 53.0, 55.0, 62.0, 64.0, 65.0, 67.0, 74.0, 76.0, 77.0];
    let keys: Vec<Key> = notes.iter().enumerate().map(|(i, &p)| Key(p, s(0.2 + 0.8 * i as f32), s(0.2 + 0.8 * i as f32 + 0.6))).collect();
    let p = organ_patch(&[(D16, 0.0), (2, 0.0), (D8, 8.0), (D4, 8.0), (5, 8.0), (PERCUSSION, 0.0), (VIBRATO, 0.0)]);
    let dry = play_organ(SR, BLOCK, &p, &keys, &[], s(10.0)).sound;
    let rot = super::patch("rotary", &["in", "speed", "wheel", "balance", "ramp", "drive", "spread", "playing"], &[]);
    let x = play_at::<crate::Rotary>(SR, 1, dry.len(), BLOCK, &|port, _, t| if port == 0 { dry[t] } else { rot[port] });
    let wet: Vec<f32> = x.main().iter().map(|f| 0.5 * (f[0] + f[1])).collect();
    let peaks: Vec<f64> = keys.iter().map(|k| click_of(&wet, SR, k.1).0).collect();
    let peak = median(&peaks);
    assert!((peak + 35.9).abs() < 6.0, "through the rotary the click peaks {peak:.1} dB against the note, R2's -35.9 ({peaks:?})");
}

// ---------------------------------------------------------------- velocity, wheel, clock

// PACK-37: an organ has no velocity: a key played softly sounds as one played hard, bit for bit.
#[test]
fn velocity_changes_nothing() {
    let play = |v: f32| {
        let mut host = Host::<Organ>::of(Cfg::new(SR, BLOCK, 1));
        let p = organ_patch(&[]);
        let mut out = vec![];
        for b in 0..100 {
            let evs: Vec<Event> =
                if b == 0 { vec![Event::On { frame: 3, id: 1, pitch: 60.0, velocity: v, from_pitch: None }] } else { vec![] };
            host.events(0, &evs);
            for (port, &x) in p.iter().enumerate().skip(1) {
                host.port_mut(port).fill(x);
            }
            host.process(BLOCK as u32);
            out.extend_from_slice(&host.port_mut(Organ::INPUTS)[..BLOCK]);
        }
        out
    };
    assert!(play(0.1) == play(1.0));
}

// PACK-37: the lane's mod wheel comes out as `wheel`, 0 to 1, from its frame on.
#[test]
fn the_mod_wheel_comes_out() {
    let o = play_organ(SR, BLOCK, &organ_patch(&[]), &[], &[(1000, [0xB0, 1, 127]), (2000, [0xB3, 1, 0]), (3000, [0xB0, 7, 99])], s(0.1));
    assert!(o.wheel[..1000].iter().all(|&w| w == 0.0));
    assert!(o.wheel[1000..2000].iter().all(|&w| w == 1.0));
    assert!(o.wheel[2000..].iter().all(|&w| w == 0.0), "another controller moves nothing");
}

// PACK-37, RENDER-33: its clock waits while the song is stopped and it is silent: a key played after
// a second of that sounds as one played at once, bit for bit; while the song plays, the wheels turn.
#[test]
fn its_clock_waits_while_stopped_and_silent() {
    let p = |playing: f32| organ_patch(&[(PLAYING, playing)]);
    let late = |playing: f32| play_organ(SR, BLOCK, &p(playing), &[Key(60.0, s(1.0), s(1.3))], &[], s(1.5)).sound[s(1.0)..].to_vec();
    let now = play_organ(SR, BLOCK, &p(0.0), &[Key(60.0, 0, s(0.3))], &[], s(0.5)).sound;
    assert!(late(0.0) == now, "it moved while stopped and silent");
    assert!(late(1.0) != now, "its wheels stood still while the song played");
}

// ---------------------------------------------------------------- levels

// PACK-37: one key at the defaults peaks between −16 and −6 dBFS (an organ's sound is its chords: a
// key is three wheels, a chord of four plays as loud as @m2/synths' pad); four, every drawbar out
// and driven, stay under 0 dBFS.
#[test]
fn levels() {
    let one = peak(&held(&organ_patch(&[]), 60.0, 1.0));
    assert!((-16.0..-6.0).contains(&db(one)), "one key peaks at {} dBFS", db(one));
    let all: Vec<(usize, f32)> = (1..10).map(|b| (b, 8.0)).chain([(DRIVE, 1.0), (PERCUSSION, 0.0)]).collect();
    let chord = [48.0, 55.0, 60.0, 64.0].map(|k| Key(k, 0, usize::MAX));
    let x = play_organ(SR, BLOCK, &organ_patch(&all), &chord, &[], s(2.0)).sound;
    assert!(peak(&x) < 1.0, "a chord peaks at {} dBFS", db(peak(&x)));
}

// ---------------------------------------------------------------- what every kernel keeps

/// A phrase with every path: chords, legato, percussion, click, vibrato, drive, the wheel.
fn phrase(sr: f32, block: usize) -> Out {
    let p = organ_patch(&[(4, 6.0), (D1, 4.0), (DRIVE, 0.6), (LEAK, 1.0)]);
    let keys =
        [Key(48.0, 0, s(0.4)), Key(55.0, 100, s(0.6)), Key(64.0, s(0.3), s(0.9)), Key(100.0, s(0.5), s(0.7)), Key(30.0, s(0.65), s(1.0))];
    play_organ(sr, block, &p, &keys, &[(s(0.2), [0xB0, 1, 90])], s(1.2))
}

// RENDER-2, ABI-8: the same bits from run to run and whatever the most frames a call has.
#[test]
fn deterministic_whatever_the_block_size() {
    let whole = phrase(SR, BLOCK).sound;
    assert!(peak(&whole) > 0.05);
    assert!(phrase(SR, BLOCK).sound == whole, "two runs differ");
    for block in [16, 64] {
        assert!(phrase(SR, block).sound == whole, "blocks of {block} differ");
    }
}

// ABI-5: no allocation while it plays (checked in every call `play_with` makes), and a reset starts
// over in place.
#[test]
fn a_reset_starts_over_and_nothing_allocates() {
    let p = organ_patch(&[(DRIVE, 0.5)]);
    let keys = [Key(60.0, 10, s(0.2)), Key(64.0, 200, s(0.25))];
    let (first, mut host) = play_with(Host::<Organ>::of(Cfg::new(SR, BLOCK, 1)), BLOCK, &p, &keys, &[], s(0.3));
    host.reset();
    let (again, _) = play_with(host, BLOCK, &p, &keys, &[], s(0.3));
    assert!(first.sound == again.sound, "a reset doesn't start over");
}

// A control at any extreme makes no NaN and nothing absurd.
#[test]
fn extreme_controls_never_make_nan() {
    let keys = [Key(60.0, 0, s(0.05)), Key(f32::NAN, 10, s(0.06)), Key(1e9, 20, s(0.07)), Key(-5.0, 30, s(0.08))];
    for set in torture(&organ_patch(&[]), &[0]) {
        for sr in [SR, 8_000.0] {
            let x = play_organ(sr, BLOCK, &set, &keys, &[], (0.1 * sr) as usize).sound;
            assert!(x.iter().all(|v| v.is_finite()) && peak(&x) < 4.0, "{set:?} at {sr}: peak {}", peak(&x));
        }
    }
}
