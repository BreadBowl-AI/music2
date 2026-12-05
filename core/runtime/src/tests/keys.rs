//! PACK-37: `@m2/keys`' own kernels in wasm, as music2's own: the organ (one kernel on the song's
//! notes, ABI-8) through its rotary, the electric piano's voices through its tremolo, and the
//! clavinet's voices, each born and sealed in its sandbox, playing with no heap operation and no
//! growth, and rendering the same bits every time.

use super::*;

/// The notes the tests play: chords, legato lines, a high and a low note, overlapping.
fn notes() -> Value {
    json!({"clips": [{"start": 0, "length": 16, "notes": [
        {"pitch": 48, "start": 0, "length": 2}, {"pitch": 55, "start": 0, "length": 2}, {"pitch": 64, "start": 0, "length": 2},
        {"pitch": 67, "start": 1.5, "length": 1}, {"pitch": 69, "start": 2.25, "length": 0.5}, {"pitch": 96, "start": 3, "length": 0.5},
        {"pitch": 30, "start": 3.25, "length": 2}, {"pitch": 60, "start": 4, "length": 0.25, "velocity": 0.3}]}]})
}

/// The organ on the song's notes, its mod wheel into its rotary, fast.
fn organ_song() -> Ir {
    song(
        json!([
            {"id": "n", "op": "lane", "lane": "notes"},
            {"id": "playing", "op": "time", "of": "playing"},
            {"id": "full", "op": "const", "value": 8},
            {"id": "one", "op": "const", "value": 1},
            {"id": "o", "op": "kernel", "kernel": "@m2/keys:organ", "inputs": {"notes": "n", "d4": "full", "d1": "full", "drive": "one", "playing": "playing"}},
            {"id": "r", "op": "kernel", "kernel": "@m2/keys:rotary", "inputs": {"in": "o", "wheel": "o.wheel", "speed": "one", "playing": "playing"}},
        ]),
        "r",
        json!([{"key": "notes", "kind": "events<note>"}]),
    )
}

/// A voice of `kernel` for each note, on three voices (stolen and reused), its `patch` held.
fn voices_song(kernel: &str, patch: Value, after: Option<&str>) -> Ir {
    let mut inputs = json!({"pitch": "p", "gate": "g", "velocity": "v"});
    let mut body = vec![
        json!({"id": "p", "op": "lane", "lane": "pitch"}),
        json!({"id": "g", "op": "lane", "lane": "gate"}),
        json!({"id": "v", "op": "lane", "lane": "velocity"}),
    ];
    for (i, (k, v)) in patch.as_object().unwrap().iter().enumerate() {
        body.push(json!({"id": format!("c{i}"), "op": "const", "value": v}));
        inputs[k] = json!(format!("c{i}"));
    }
    body.push(json!({"id": "w", "op": "kernel", "kernel": kernel, "inputs": inputs}));
    let mut nodes = vec![
        json!({"id": "n", "op": "lane", "lane": "notes"}),
        json!({"id": "poly", "op": "poly", "events": "n", "voices": 3, "body": {"out": "w", "nodes": body}}),
    ];
    let out = match after {
        Some(k) => {
            nodes.push(json!({"id": "deep", "op": "const", "value": 0.8}));
            nodes.push(json!({"id": "playing", "op": "time", "of": "playing"}));
            nodes.push(json!({"id": "t", "op": "kernel", "kernel": k, "inputs": {"in": "poly", "depth": "deep", "playing": "playing"}}));
            "t"
        }
        None => "poly",
    };
    song(json!(nodes), out, json!([{"key": "notes", "kind": "events<note>"}]))
}

/// Each sound the pack's kernels make, and its song's data.
fn songs() -> Vec<(&'static str, Ir, DataSet, PathBuf)> {
    [
        ("organ", organ_song()),
        ("electric piano", voices_song("@m2/keys:epiano", json!({"bark": 1, "bell": 1}), Some("@m2/keys:tremolo"))),
        ("reed", voices_song("@m2/keys:epiano", json!({"model": 1, "bark": 0.8}), None)),
        ("clavinet", voices_song("@m2/keys:clav", json!({"pickup": 3, "mute": 0.4}), None)),
    ]
    .into_iter()
    .map(|(name, ir)| {
        let (tl, dir) = timeline_for(&ir, &[("data/song/notes.json", notes())]);
        (name, ir, tl, dir)
    })
    .collect()
}

// RENDER-28, ABI-5: each allocates nothing while it plays, and its sandbox, sealed at its birth,
// never grows: chords, legato, notes stolen and reused, releases.
#[test]
fn the_keys_play_in_a_sealed_sandbox_and_allocate_nothing() {
    let pk = own_packages();
    for (name, ir, tl, dir) in songs() {
        let mut r = Renderer::new(&check(&ir, &pk).unwrap_or_else(|e| panic!("{name}: {e:?}")), &tl, &pk, SR).unwrap();
        r.render_block(0).unwrap();
        let (peak, allocs) =
            alloc_count::during(|| (1..1000u64).map(|b| r.render_block(b * BLOCK as u64).unwrap()[0][0].abs()).fold(0.0f32, f32::max));
        assert_eq!(allocs, 0, "{name}: no heap operation in 999 blocks of notes");
        assert!(peak > 0.02, "{name} played: peak {peak}");
        std::fs::remove_dir_all(dir).ok();
    }
}

// RENDER-2: the same song renders the same bits every time.
#[test]
fn the_keys_render_the_same_bits_every_time() {
    let pk = own_packages();
    for (name, ir, tl, dir) in songs() {
        let flat = check(&ir, &pk).unwrap();
        let once = Renderer::new(&flat, &tl, &pk, SR).unwrap().render(4.0).unwrap();
        assert!(peak(&once) > 0.02, "{name} played");
        let again = Renderer::new(&flat, &tl, &pk, SR).unwrap().render(4.0).unwrap();
        assert!(once == again, "{name}: two renders differ");
        std::fs::remove_dir_all(dir).ok();
    }
}
