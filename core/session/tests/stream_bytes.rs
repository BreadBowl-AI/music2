//! The web's stream (WEB-7, RENDER-33; the web engine note, track `web-chrome`): what a page plays
//! is the offline render. Each of the 26 renders of `e2e/renders.sha256` is made twice from files
//! given as bytes, on this one thread: once as the offline render makes it (`Export`'s frames in
//! the chunks `export::write` asks for), and once streamed with `Export::next` in blocks of 1 to
//! 4,096 frames, as a player pulls them. Both give the same `f32` bits, and the stream's file is the
//! record's.

mod bytes;

use std::io::Cursor;

use m2_runtime::PackageSet;
use m2_runtime::export::{self, Export, Length, Out};
use m2_song::Sha;

/// The block sizes the stream is pulled in, in turn: a device's odd sizes and the engine's own.
const BLOCKS: [usize; 9] = [128, 1, 127, 129, 333, 4096, 512, 64, 1000];

/// Render `export` as `length` says into a 24-bit WAV, as `Export::write` does, each chunk that
/// asks for pulled from the stream in `blocks`' sizes in turn: its bytes and every frame.
fn streamed(mut export: Export, span: (u64, u64), rate: u32, length: Length, blocks: &[usize]) -> (Vec<u8>, Vec<[f32; 2]>) {
    let mut wav = Cursor::new(vec![]);
    let mut frames = vec![];
    let mut sizes = blocks.iter().cycle();
    let mut out = Out::new(&mut wav, rate, false, None).unwrap();
    let mut next = |chunk: &mut [[f32; 2]]| {
        let mut at = 0;
        while at < chunk.len() {
            let n = (*sizes.next().unwrap()).min(chunk.len() - at);
            export.next(&mut chunk[at..at + n])?;
            at += n;
        }
        frames.extend_from_slice(chunk);
        Ok(())
    };
    export::write(&mut out, length, span, rate, &mut next, &mut |_| {}).unwrap();
    out.finish().unwrap();
    (wav.into_inner(), frames)
}

#[test]
fn the_streams_from_bytes_are_the_renders() {
    let record = bytes::record();
    let (root, files, built) = bytes::prepare("stream-bytes");
    let mut set = PackageSet::default().with_files(files);
    set.load(&root.join("std")).unwrap();

    let (mut matched, mut differ) = (0, vec![]);
    for bytes::Built { song, rate, packs, flat, data } in &built {
        let view = set.view_of(packs).unwrap_or_else(|e| panic!("{song}: {e:#}"));
        let seen = set.viewing(&view);
        for (from, length, suffix) in [(0.0, Length::Song, ""), (4.0, Length::Seconds(6.0), "-from4-for6")] {
            let file = format!("{}{suffix}.wav", song.replace('/', "-"));
            let span = export::bounds(data, *rate, from, length).unwrap();
            let start = || Export::new(flat, data, &seen, *rate, from, length).unwrap_or_else(|e| panic!("{file}: {e:#}"));
            // The offline render's frames: each chunk `write` asks for, whole, as `Export::write`
            // renders it.
            let (offline, rendered) = streamed(start(), span, *rate, length, &[export::CHUNK]);
            let (wav, played) = streamed(start(), span, *rate, length, &BLOCKS);
            assert_eq!(offline, wav, "{file}: the stream's file is the offline render's");
            let bits = |f: &[[f32; 2]]| f.iter().flat_map(|s| s.map(f32::to_bits)).collect::<Vec<_>>();
            assert_eq!(rendered.len(), played.len(), "{file}: as many frames");
            if let Some(i) = bits(&rendered).iter().zip(bits(&played)).position(|(a, b)| *a != b) {
                panic!("{file}: the stream's sample {i} isn't the offline render's");
            }
            let got = Sha::of(&wav).hex();
            match record.iter().find(|(f, _)| *f == file) {
                Some((_, w)) if *w == got => matched += 1,
                w => differ.push(format!("{file}: {got}, the record {}", w.map_or("none", |(_, h)| h))),
            }
        }
    }
    assert!(differ.is_empty(), "{matched} match; differ: {differ:#?}");
    assert_eq!(matched, record.len(), "every render of the record");
}
