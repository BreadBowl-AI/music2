//! PACK-39: `@m2/guitars`' kernels in wasm, as music2's own: a poly of strings (every pluck, a body,
//! an electric's pickup, a course, the sitar's buzz and sympathetic strings) into the amp, born and
//! sealed in their sandboxes, play notes with no heap operation and no growth at 44.1, 48 and 96 kHz,
//! and render the same bits every time.

use super::*;

/// A poly of four strings on the song's notes, each a 12-string's course on a dreadnought with
/// stiffness, a sitar's buzz and sympathetic strings, and a palm mute, into the amp at 18 dB.
fn guitar_song() -> (Ir, DataSet, PathBuf) {
    let body = json!([
        {"id": "p", "op": "lane", "lane": "pitch"},
        {"id": "g", "op": "lane", "lane": "gate"},
        {"id": "v", "op": "lane", "lane": "velocity"},
        {"id": "octave", "op": "const", "value": 1},
        {"id": "half", "op": "const", "value": 0.5},
        {"id": "slap", "op": "const", "value": 2},
        {"id": "s", "op": "kernel", "kernel": "@m2/guitars:string",
         "inputs": {"pitch": "p", "gate": "g", "velocity": "v", "course": "octave", "stiffness": "half", "buzz": "half",
                    "sympathetic": "half", "mute": "half"}},
        {"id": "e", "op": "kernel", "kernel": "@m2/guitars:string",
         "inputs": {"pitch": "p", "gate": "g", "velocity": "v", "pluck": "slap", "body": "octave", "pickup": "half"}},
        {"id": "both", "op": "kernel", "kernel": "std:add", "inputs": {"a": "s", "b": "e"}}
    ]);
    let ir = song(
        json!([
            {"id": "n", "op": "lane", "lane": "notes"},
            {"id": "poly", "op": "poly", "events": "n", "voices": 4, "body": {"out": "both", "nodes": body}},
            {"id": "drive", "op": "const", "value": 18},
            {"id": "amp", "op": "kernel", "kernel": "@m2/guitars:amp", "inputs": {"in": "poly", "drive": "drive"}}
        ]),
        "amp",
        json!([{"key": "notes", "kind": "events<note>"}]),
    );
    let dir = project(&[(
        "data/song/notes.json",
        json!({"clips": [{"start": 0, "length": 16, "notes": [
            {"pitch": 40, "start": 0, "length": 1.5}, {"pitch": 47, "start": 0.02, "length": 2}, {"pitch": 52, "start": 0.04, "length": 1},
            {"pitch": 88, "start": 2, "length": 0.5}, {"pitch": 28, "start": 2.25, "length": 3}, {"pitch": 64, "start": 3, "length": 0.25},
            {"pitch": 64, "start": 3.5, "length": 0.25}, {"pitch": 71, "start": 3.6, "length": 1}]}]}),
    )]);
    let tl = data(&ir, &dir);
    (ir, tl, dir)
}

// RENDER-28, ABI-5: born and sealed, the strings and the amp allocate nothing while they play, at
// every rate: notes struck, stolen and struck again, released and rung out.
#[test]
fn the_guitars_play_in_a_sealed_sandbox_and_allocate_nothing() {
    let (ir, tl, dir) = guitar_song();
    let pk = own_packages();
    let flat = check(&ir, &pk).unwrap_or_else(|e| panic!("{e:?}"));
    for rate in [44_100, 48_000, 96_000] {
        let mut r = Renderer::new(&flat, &tl, &pk, rate).unwrap();
        r.render_block(0).unwrap();
        let blocks = 5 * rate as u64 / BLOCK as u64;
        let (peak, allocs) =
            alloc_count::during(|| (1..blocks).map(|b| r.render_block(b * BLOCK as u64).unwrap()[0][0].abs()).fold(0.0f32, f32::max));
        assert_eq!(allocs, 0, "{rate} Hz: no heap operation in {blocks} blocks");
        assert!(peak > 0.05, "{rate} Hz: it played: peak {peak}");
    }
    std::fs::remove_dir_all(dir).ok();
}

// RENDER-2: the same song renders the same bits every time.
#[test]
fn the_guitars_render_the_same_bits_every_time() {
    let (ir, tl, dir) = guitar_song();
    let pk = own_packages();
    let flat = check(&ir, &pk).unwrap();
    let once = Renderer::new(&flat, &tl, &pk, SR).unwrap().render(5.0).unwrap();
    assert!(peak(&once) > 0.05, "it played");
    let again = Renderer::new(&flat, &tl, &pk, SR).unwrap().render(5.0).unwrap();
    assert!(once == again, "two renders differ");
    std::fs::remove_dir_all(dir).ok();
}
