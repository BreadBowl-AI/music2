//! PACK-38: `@m2/mallets`' own kernel in wasm, as music2's own: born and sealed in its voices'
//! sandbox, it plays notes of every material (the motor, the damper, the buzz, voices stolen and
//! reused) with no heap operation and no growth, and renders the same bits every time.

use super::*;

/// A poly of three voices of the modal voice of `material` on the song's notes, the motor and the
/// damper on, the buzz, the song's seconds its clock.
fn mallets_song(material: usize) -> (Ir, DataSet, PathBuf) {
    let body = json!([
        {"id": "p", "op": "lane", "lane": "pitch"},
        {"id": "g", "op": "lane", "lane": "gate"},
        {"id": "v", "op": "lane", "lane": "velocity"},
        {"id": "s", "op": "time", "of": "seconds"},
        {"id": "m", "op": "const", "value": material, "unit": "choice<marimba|xylophone|vibraphone|glockenspiel|celesta|tubular bells|kalimba|steel pan|music box>"},
        {"id": "half", "op": "const", "value": 0.5},
        {"id": "one", "op": "const", "value": 1},
        {"id": "w", "op": "kernel", "kernel": "@m2/mallets:modal",
         "inputs": {"pitch": "p", "gate": "g", "velocity": "v", "material": "m", "resonator": "one", "tremolo": "half",
                    "damper": "half", "buzz": "half", "clock": "s"}}
    ]);
    let ir = song(
        json!([{"id": "n", "op": "lane", "lane": "notes"}, {"id": "poly", "op": "poly", "events": "n", "voices": 3, "body": {"out": "w", "nodes": body}}]),
        "poly",
        json!([{"key": "notes", "kind": "events<note>"}]),
    );
    let notes: Vec<Value> =
        (0..18).map(|i| json!({"pitch": 40 + (i * 7) % 50, "start": i as f64 * 0.5, "length": 0.4 + (i % 3) as f64})).collect();
    let dir = project(&[("data/song/notes.json", json!({"clips": [{"start": 0, "length": 16, "notes": notes}]}))]);
    let tl = data(&ir, &dir);
    (ir, tl, dir)
}

// RENDER-28, ABI-5: the voice allocates nothing while it plays, and its sandbox, sealed at its birth,
// never grows: 18 notes on 3 voices (stolen and reused), of each material.
#[test]
fn the_mallets_play_in_a_sealed_sandbox_and_allocate_nothing() {
    let pk = own_packages();
    for material in 0..9 {
        let (ir, tl, dir) = mallets_song(material);
        let mut r = Renderer::new(&check(&ir, &pk).unwrap(), &tl, &pk, SR).unwrap();
        r.render_block(0).unwrap();
        let (peak, allocs) =
            alloc_count::during(|| (1..2000u64).map(|b| r.render_block(b * BLOCK as u64).unwrap()[0][0].abs()).fold(0.0f32, f32::max));
        assert_eq!(allocs, 0, "material {material}: no heap operation in 1999 blocks of notes");
        assert!(peak > 0.01, "material {material}: it played: peak {peak}");
        std::fs::remove_dir_all(dir).ok();
    }
}

// RENDER-2, PACK-38: the same song renders the same bits every time: every hit's variation comes from
// its note and the song's time, never from anything that changes between runs.
#[test]
fn the_mallets_render_the_same_bits_every_time() {
    let (ir, tl, dir) = mallets_song(2);
    let pk = own_packages();
    let flat = check(&ir, &pk).unwrap();
    let once = Renderer::new(&flat, &tl, &pk, SR).unwrap().render(6.0).unwrap();
    assert!(peak(&once) > 0.01, "it played");
    let again = Renderer::new(&flat, &tl, &pk, SR).unwrap().render(6.0).unwrap();
    assert!(once == again, "two renders differ");
    std::fs::remove_dir_all(dir).ok();
}
