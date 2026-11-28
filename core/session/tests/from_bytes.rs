//! The web engine's offline render (`docs/designs/live/web-engine.md`, track `runtime-web`; PLAT-3,
//! RENDER-2, RENDER-30): the 26 renders of `e2e/renders.sha256`, each prepared and rendered from
//! files given as bytes, on this one thread with no pool, as the web renders them. Every file they
//! came from is deleted before the first is rendered, and no file is read after: their WAV files
//! are the record's, byte for byte.

mod bytes;

use std::io::Cursor;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use m2_runtime::PackageSet;
use m2_runtime::export::{Export, Length};
use m2_song::Sha;

/// Reads of a file's bytes in place (`m2_os::fs::read_at`) once they are counted.
static READS: AtomicUsize = AtomicUsize::new(0);
static COUNTING: AtomicBool = AtomicBool::new(false);

fn count(_: &std::fs::File, _: usize) -> std::io::Result<()> {
    if COUNTING.load(Ordering::SeqCst) {
        READS.fetch_add(1, Ordering::SeqCst);
    }
    Ok(())
}

/// The threads this process has now, where the OS says (Linux's `/proc`); none elsewhere.
fn os_threads() -> Option<usize> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    status.lines().find_map(|l| l.strip_prefix("Threads:")).and_then(|n| n.trim().parse().ok())
}

#[test]
fn the_renders_from_bytes_are_the_renders() {
    let record = bytes::record();
    let want = |file: &str| record.iter().find(|(f, _)| f == file).map(|(_, h)| h.clone());

    // The songs built natively, every file they read gathered as bytes; then every one is deleted.
    let (root, files, built) = bytes::prepare("from-bytes");
    m2_os::fs::watch_reads(count);
    COUNTING.store(true, Ordering::SeqCst);
    let (spawned, threads) = (m2_runtime::threads::spawned(), os_threads());

    // Rendered from the bytes alone, on this thread.
    let mut set = PackageSet::default().with_files(files.clone());
    set.load(&root.join("std")).unwrap();
    let (mut matched, mut differ) = (0, vec![]);
    for bytes::Built { song, rate, packs, flat, data } in &built {
        let view = set.view_of(packs).unwrap_or_else(|e| panic!("{song}: {e:#}"));
        let seen = set.viewing(&view);
        for (from, length, suffix) in [(0.0, Length::Song, ""), (4.0, Length::Seconds(6.0), "-from4-for6")] {
            let file = format!("{}{suffix}.wav", song.replace('/', "-"));
            let mut wav = Cursor::new(vec![]);
            let made = Export::new(flat, data, &seen, *rate, from, length).and_then(|e| e.write(&mut wav, |_| {}));
            made.unwrap_or_else(|e| panic!("{file}: {e:#}"));
            let got = Sha::of(wav.get_ref()).hex();
            match want(&file) {
                Some(w) if w == got => matched += 1,
                w => differ.push(format!("{file}: {got}, the record {}", w.unwrap_or_else(|| "none".into()))),
            }
        }
    }
    COUNTING.store(false, Ordering::SeqCst);
    assert!(differ.is_empty(), "{matched} match; differ: {differ:#?}");
    assert_eq!(matched, record.len(), "every render of the record");
    assert_eq!(READS.load(Ordering::SeqCst), 0, "no file is read after the bytes are given");
    assert_eq!(m2_runtime::threads::spawned(), spawned, "the runtime starts no thread");
    assert!(os_threads() <= threads, "nothing starts a thread: {:?} after, {threads:?} before", os_threads());
}
