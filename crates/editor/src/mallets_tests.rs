//! `@m2/mallets` as a song plays it (PACK-38): its sounds, played from a clip as a composer writes
//! them, sit together in a mix, and the damped ones ring a little past each note's end, as a player
//! half down on the pedal lets them (a clip can't hold the sustain pedal, gaps #24).

use m2_runtime::Renderer;

use crate::testing::{Fixture, MANIFEST};

/// The named sounds, by their calls.
const SOUNDS: [&str; 9] =
    ["marimba", "xylophone", "vibraphone", "glockenspiel", "celesta", "tubularBells", "kalimba", "steelPan", "musicBox"];

/// `seconds` of a song whose track `t` plays `mallets.<call>` from the notes `notes` (a clip's
/// JSON notes), at 120 bpm: its frames, left and right one after the other.
fn played(call: &str, notes: &str, seconds: f64) -> Vec<f32> {
    let f = Fixture::new();
    f.write("music2.toml", format!("{MANIFEST}\"@m2/mallets\" = \"1\"\n"));
    f.write(
        "song.ts",
        format!(
            "import {{ song, track }} from '@m2/core';\nimport {{ mallets }} from '@m2/mallets';\nconst t = track('t', ({{ lane }}) => mallets.{call}(lane.notes('notes')));\nexport default song(() => t.out);\n"
        ),
    );
    f.write("data/t/notes.json", format!("{{\"clips\": [{{\"start\": 0, \"length\": 16, \"notes\": [{notes}]}}]}}"));
    let s = f.open();
    assert!(s.draft_errors.is_empty(), "{:?}", s.draft_errors);
    let rev = s.accepted();
    let mut r = Renderer::new(&rev.compiled.flat, &rev.compiled.data, &s.packages, rev.project.sample_rate()).unwrap();
    let mut out = vec![[0.0f32; 2]; (seconds * rev.project.sample_rate() as f64) as usize];
    r.process(&mut out).unwrap();
    out.into_iter().flatten().collect()
}

/// A line, a chord and a line again, from C4 to C6, at velocity 0.8: the same notes for each sound.
fn phrase() -> String {
    let mut notes = vec![];
    for (i, p) in [60, 64, 67, 72, 76, 79, 84, 79, 76, 72].iter().enumerate() {
        notes.push(format!("{{\"pitch\": {p}, \"start\": {}, \"length\": 0.5, \"velocity\": 0.8}}", i as f64 * 0.5));
    }
    for p in [65, 69, 72, 77] {
        notes.push(format!("{{\"pitch\": {p}, \"start\": 5, \"length\": 2, \"velocity\": 0.8}}"));
    }
    notes.join(", ")
}

// PACK-38: on the same notes, each sound is within 3 LU of the others (integrated, as `m2 listen`
// measures it), so swapping one mallet for another keeps a mix's balance.
#[test]
fn the_mallets_sit_within_3_lu_of_each_other() {
    let notes = phrase();
    let loud: Vec<(&str, f64)> =
        SOUNDS.iter().map(|&c| (c, crate::library::preview::loudness(&played(c, &notes, 6.0)).unwrap_or(f64::NEG_INFINITY))).collect();
    for (c, l) in &loud {
        println!("{c}: {l:.1} LUFS");
    }
    let most = loud.iter().map(|x| x.1).fold(f64::MIN, f64::max);
    let least = loud.iter().map(|x| x.1).fold(f64::MAX, f64::min);
    assert!(most - least <= 3.0, "{:.1} LU apart: {loud:?}", most - least);
}

// PACK-38: a damped sound (the Vibraphone, the Celesta) rings a little past a note's end, as a
// player half down on the pedal lets it, and is still stopped soon after: not dead at the note's end,
// and not ringing on.
#[test]
fn a_damped_mallet_rings_a_little_past_its_note() {
    for call in ["vibraphone", "celesta"] {
        // C5 held a beat (0.5 s), then nothing.
        let x = played(call, "{\"pitch\": 72, \"start\": 0, \"length\": 1, \"velocity\": 0.8}", 2.5);
        let rms = |from: f64, to: f64| {
            let (a, b) = ((from * 48_000.0) as usize * 2, (to * 48_000.0) as usize * 2);
            (x[a..b].iter().map(|v| (*v as f64).powi(2)).sum::<f64>() / (b - a) as f64).sqrt()
        };
        let db = |v: f64| 20.0 * v.max(1e-12).log10();
        let (held, after, later) = (rms(0.4, 0.5), rms(0.55, 0.6), rms(1.5, 1.7));
        println!("{call}: {:.1} dB 50 to 100 ms after its end, {:.1} dB a second after", db(after / held), db(later / held));
        assert!(db(after / held) > -25.0, "{call} stops dead at its note's end: {:.1} dB 50 ms on", db(after / held));
        assert!(db(later / held) < -50.0, "{call} rings on a second after its note: {:.1} dB", db(later / held));
    }
}
