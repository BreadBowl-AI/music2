//! The web engine's offline render (`docs/designs/live/web-engine.md`, track `runtime-web`; PLAT-3,
//! RENDER-2, RENDER-30): the 26 renders of `e2e/renders.sha256`, each prepared and rendered from
//! files given as bytes, on this one thread with no pool, as the web renders them. Every file they
//! came from is deleted before the first is rendered, and no file is read after: their WAV files
//! are the record's, byte for byte.

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use m2_runtime::PackageSet;
use m2_runtime::export::{Export, Length};
use m2_runtime::files::Files;
use m2_song::{Project, Sha};

/// The songs `e2e/baseline.sh` renders, whole and 6 s from 4 s in.
const SONGS: [&str; 13] = [
    "examples/arp",
    "examples/first-song",
    "examples/resample",
    "examples/sounds",
    "examples/sampler",
    "templates/starter",
    "templates/empty",
    "core/session/tests/fixtures/sampler-regions",
    "core/session/tests/fixtures/meters",
    "core/session/tests/fixtures/clip",
    "core/session/tests/fixtures/vocoder",
    "core/session/tests/fixtures/flanger",
    "core/session/tests/fixtures/grains",
];

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Copy the folder `from` to `to`, every file read and written anew: the store's copies are
/// read-only, and these must go.
fn copy(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for e in std::fs::read_dir(from).unwrap().map(Result::unwrap) {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        if e.file_type().unwrap().is_dir() {
            copy(&src, &dst);
        } else {
            std::fs::write(&dst, std::fs::read(&src).unwrap()).unwrap();
        }
    }
}

/// Every file under `dir`, by its path, into `files`.
fn gather(dir: &Path, files: &mut Files) {
    for e in std::fs::read_dir(dir).unwrap().map(Result::unwrap) {
        match e.file_type().unwrap().is_dir() {
            true => gather(&e.path(), files),
            false => files.insert(e.path(), std::fs::read(e.path()).unwrap()),
        }
    }
}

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
    let record = std::fs::read_to_string(repo().join("e2e/renders.sha256")).unwrap();
    let want = |file: &str| record.lines().find_map(|l| l.split_once("  ").filter(|(_, f)| f.trim() == file).map(|(h, _)| h.to_string()));

    // Everything the renders read, in a folder of their own: std, a store of the packs music2
    // ships, and the songs.
    let root = std::env::temp_dir().join(format!("m2-from-bytes-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let root = root.canonicalize().unwrap();
    for (from, to) in [(repo().join("std"), "std"), (m2_song::pack::test_store(), "store")] {
        copy(&from, &root.join(to));
    }
    for song in SONGS {
        copy(&repo().join(song), &root.join("songs").join(song));
    }

    // Each song built as `m2 render` builds it: its graph, the data it plays, and the packs it was
    // built with. The web has these from the app (Part 2 renders from the IR).
    let mut packages = PackageSet::default().with_store(root.join("store"));
    packages.load(&root.join("std")).unwrap();
    let built: Vec<_> = SONGS
        .iter()
        .map(|song| {
            let project = Project::open(&root.join("songs").join(song)).unwrap_or_else(|d| panic!("{song}: {d:?}"));
            let c = m2_session::compile(&project, &mut packages).unwrap_or_else(|d| panic!("{song}: {d:?}"));
            (*song, project.sample_rate(), c.view.packs(), c.flat.clone(), c.data.clone())
        })
        .collect();

    // Their files gathered as bytes; then every one is deleted.
    let mut files = Files::new();
    gather(&root, &mut files);
    let files = Arc::new(files);
    std::fs::remove_dir_all(&root).unwrap();
    m2_os::fs::watch_reads(count);
    COUNTING.store(true, Ordering::SeqCst);
    let (spawned, threads) = (m2_runtime::threads::spawned(), os_threads());

    // Rendered from the bytes alone, on this thread.
    let mut set = PackageSet::default().with_files(files.clone());
    set.load(&root.join("std")).unwrap();
    let (mut matched, mut differ) = (0, vec![]);
    for (song, rate, packs, flat, data) in &built {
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
    assert_eq!(matched, record.lines().filter(|l| !l.trim().is_empty()).count(), "every render of the record");
    assert_eq!(READS.load(Ordering::SeqCst), 0, "no file is read after the bytes are given");
    assert_eq!(m2_runtime::threads::spawned(), spawned, "the runtime starts no thread");
    assert!(os_threads() <= threads, "nothing starts a thread: {:?} after, {threads:?} before", os_threads());
}
