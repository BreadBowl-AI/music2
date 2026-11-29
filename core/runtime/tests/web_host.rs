//! In short: the web's kernel host (RENDER-32; the web engine note, track `web-node`) driven on
//! this machine. The page's part, which in a browser is `core/web/js/engine.mjs` over the
//! browser's `WebAssembly`, is played here by a stand-in over wasmtime ([`page`]): it is given to
//! the runtime as the same plain functions (`m2_runtime::host::web::WebHost`) and serves each
//! kernel's `m2.asset_read` through the runtime's own `host::web::asset_read`, as the glue does. So
//! these tests check the runtime's side of the web host: that a song plays the same bits through
//! it, that a memory which grows where it may not is that call's fault in the runtime's words, that
//! a pack the runtime would check is compiled only where the page watches it, each call into it
//! then telling the page its box and its limit (WEB-15), a box left out is never called, and that
//! a plan holds one sandbox a package there (RENDER-32; `docs/designs/live/web-sandboxes.md`), with
//! the same bits.
//!
//! Run by `cargo test -p m2-runtime --no-default-features --features web-host --test web_host`
//! (the first part of `ci/pr.sh rust`, and `ci/check.sh`). Built with wasmtime, the runtime's own
//! host, only the tests that hold a hash run (`a_song_plays_the_same_bits_through_either_host` and
//! the two of the sandboxes a package), on wasmtime: so the bits they hold are wasmtime's, checked
//! by every `cargo test`.
#![cfg(any(feature = "wasmtime", feature = "web-host"))]

use std::path::{Path, PathBuf};

use m2_ir::Ir;
use m2_runtime::PackageSet;
use m2_runtime::Renderer;
use m2_song::{DataSet, Sha};
use serde_json::json as j;

/// The page's part of the web host, over wasmtime: what `core/web/js/engine.mjs` does with the
/// browser's `WebAssembly`. Each thread has its own page, as each test runs on its own.
#[cfg(all(feature = "web-host", not(feature = "wasmtime")))]
mod page {
    use std::cell::{Cell, RefCell};

    use m2_runtime::host::web::{self, Called, Mark, WebHost};
    use wasmtime::{Caller, Engine, Extern, Func, Instance, Memory, Module, Store};

    struct Page {
        engine: Engine,
        modules: Vec<Option<Module>>,
        instances: Vec<Option<Kernel>>,
    }

    /// An instance, its memory, and its exports by the number the runtime knows each by.
    struct Kernel {
        store: Store<()>,
        instance: Instance,
        memory: Memory,
        exports: Vec<(String, Func)>,
    }

    thread_local! {
        static PAGE: RefCell<Page> = RefCell::new(Page {
            engine: {
                let mut config = wasmtime::Config::new();
                config.cranelift_nan_canonicalization(false);
                config.wasm_relaxed_simd(false);
                Engine::new(&config).unwrap()
            },
            modules: vec![],
            instances: vec![],
        });
        /// Before each call to an export whose name ends so, its memory grows by this many pages,
        /// as a kernel's own `memory.grow` would: what the tests make go wrong.
        static GROW: Cell<Option<(&'static str, u64)>> = const { Cell::new(None) };
        /// Each call and instantiation since [`marked`] last took them: the export's name (the
        /// module's number for an instantiation) and what the runtime marked it with (WEB-15).
        static MARKS: RefCell<Vec<(String, Option<Mark>)>> = const { RefCell::new(vec![]) };
    }

    /// The calls since the last look, each by its export's name, with its mark.
    pub fn marked() -> Vec<(String, Option<Mark>)> {
        MARKS.with_borrow_mut(std::mem::take)
    }

    /// Calls to an export whose name ends with `suffix` first grow its memory by `pages`.
    pub fn grow(suffix: &'static str, pages: u64) {
        GROW.with(|g| g.set(Some((suffix, pages))));
    }

    fn compile(bytes: &[u8]) -> Result<u32, String> {
        PAGE.with_borrow_mut(|p| {
            let m = Module::new(&p.engine, bytes).map_err(|e| format!("{e:#}"))?;
            p.modules.push(Some(m));
            Ok(p.modules.len() as u32 - 1)
        })
    }

    fn instantiate(module: u32, mark: Option<Mark>) -> Result<u32, String> {
        MARKS.with_borrow_mut(|m| m.push((format!("module {module}"), mark)));
        PAGE.with_borrow_mut(|p| {
            let m = p.modules[module as usize].clone().expect("a module not dropped");
            let mut store = Store::new(&p.engine, ());
            let imports: Vec<Extern> = m.imports().map(|_| Func::wrap(&mut store, asset_read).into()).collect();
            let instance = Instance::new(&mut store, &m, &imports).map_err(|e| format!("{e:#}"))?;
            let memory = instance.get_memory(&mut store, "memory").ok_or("no memory")?;
            p.instances.push(Some(Kernel { store, instance, memory, exports: vec![] }));
            Ok(p.instances.len() as u32 - 1)
        })
    }

    /// `m2.asset_read`, as the glue serves it: the runtime fills its scratch, and the page copies
    /// that into the kernel's memory at `dst`.
    fn asset_read(mut caller: Caller<'_, ()>, handle: u32, channel: u32, frame: u32, dst: u32, frames: u32) -> wasmtime::Result<u32> {
        let memory = caller.get_export("memory").and_then(Extern::into_memory).expect("its memory");
        let size = memory.data_size(&caller);
        let mut scratch = vec![];
        let got = web::asset_read((handle, channel, frame, dst, frames), size, &mut scratch).map_err(wasmtime::Error::from_anyhow)?;
        memory.data_mut(&mut caller)[dst as usize..dst as usize + scratch.len()].copy_from_slice(&scratch);
        Ok(got)
    }

    fn export(instance: u32, name: &str) -> Result<u32, String> {
        PAGE.with_borrow_mut(|p| {
            let k = p.instances[instance as usize].as_mut().expect("an instance not dropped");
            let f = k.instance.get_func(&mut k.store, name).ok_or_else(|| format!("no export `{name}`"))?;
            k.exports.push((name.to_string(), f));
            Ok(k.exports.len() as u32 - 1)
        })
    }

    fn call(instance: u32, export: u32, args: [u32; 4], mark: Option<Mark>) -> Result<Called, String> {
        // Taken out while it runs: the kernel's `m2.asset_read` reaches the runtime, never the page.
        let mut k = PAGE.with_borrow_mut(|p| p.instances[instance as usize].take().expect("an instance not dropped"));
        let (name, f) = k.exports[export as usize].clone();
        MARKS.with_borrow_mut(|m| m.push((name.clone(), mark)));
        if let Some((suffix, pages)) = GROW.with(Cell::get)
            && name.ends_with(suffix)
        {
            k.memory.grow(&mut k.store, pages).map_err(|e| format!("{e:#}"))?;
        }
        let ty = f.ty(&k.store);
        let params: Vec<wasmtime::Val> = ty.params().zip(args).map(|(_, a)| wasmtime::Val::I32(a as i32)).collect();
        let mut results = vec![wasmtime::Val::I32(0); ty.results().len()];
        let done = f.call(&mut k.store, &params, &mut results).map_err(|e| format!("{e:#}"));
        let size = k.memory.data_size(&k.store);
        PAGE.with_borrow_mut(|p| p.instances[instance as usize] = Some(k));
        done?;
        Ok(Called { result: results.first().and_then(wasmtime::Val::i32).unwrap_or(0) as u32, size })
    }

    fn size(instance: u32) -> usize {
        PAGE.with_borrow(|p| {
            let k = p.instances[instance as usize].as_ref().expect("an instance not dropped");
            k.memory.data_size(&k.store)
        })
    }

    fn write(instance: u32, at: usize, bytes: &[u8]) {
        PAGE.with_borrow_mut(|p| {
            let k = p.instances[instance as usize].as_mut().expect("an instance not dropped");
            k.memory.data_mut(&mut k.store)[at..at + bytes.len()].copy_from_slice(bytes);
        })
    }

    fn read(instance: u32, at: usize, out: &mut [u8]) {
        PAGE.with_borrow(|p| {
            let k = p.instances[instance as usize].as_ref().expect("an instance not dropped");
            out.copy_from_slice(&k.memory.data(&k.store)[at..at + out.len()]);
        })
    }

    fn drop_module(module: u32) {
        PAGE.with_borrow_mut(|p| p.modules[module as usize] = None);
    }

    fn drop_instance(instance: u32) {
        PAGE.with_borrow_mut(|p| p.instances[instance as usize] = None);
    }

    /// The instances this page holds now: each a sandbox of kernels, with its one memory.
    pub fn instances() -> usize {
        PAGE.with_borrow(|p| p.instances.iter().filter(|k| k.is_some()).count())
    }

    /// This page, given to the runtime: once a process, every thread's its own.
    pub fn open() {
        static ONCE: std::sync::Once = std::sync::Once::new();
        ONCE.call_once(|| {
            web::register(WebHost { compile, instantiate, export, call, size, write, read, drop_module, drop_instance });
        });
    }
}

fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn std_set() -> PackageSet {
    #[cfg(all(feature = "web-host", not(feature = "wasmtime")))]
    page::open();
    let mut set = PackageSet::default();
    set.load(&repo().join("std")).unwrap();
    set
}

/// A song of std's kernels: a saw through the state-variable filter, a chorus and a pan, and a sine
/// added: kernels that keep state, several in one sandbox, each with its own block.
fn song() -> Ir {
    let c = |id: &str, value: f64| j!({"id": id, "op": "const", "value": value, "origin": {"site": 0}});
    let k = |id: &str, kernel: &str, inputs: serde_json::Value| j!({"id": id, "op": "kernel", "kernel": kernel, "inputs": inputs});
    let nodes = j!([
        c("f", 110.0),
        c("g", 330.0),
        c("cut", 900.0),
        c("q", 3.0),
        k("s", "std:saw", j!({"freq": "f"})),
        k("svf", "std:svf", j!({"in": "s", "cutoff": "cut", "q": "q"})),
        k("ch", "std:chorus", j!({"in": "svf.lp"})),
        k("o", "std:sine", j!({"freq": "g"})),
        k("p", "std:pan", j!({"in": "o"})),
        k("out", "std:add", j!({"a": "ch", "b": "p"})),
    ]);
    serde_json::from_value(j!({"ir": m2_ir::IR_VERSION, "root": {"module": "song", "export": "out"},
        "modules": [{"key": "song", "nodes": nodes, "exports": {"out": "out"}}]}))
    .unwrap()
}

/// Half a second of `ir` at 48 kHz.
fn render(ir: &Ir, set: &PackageSet) -> anyhow::Result<Vec<[f32; 2]>> {
    let flat = m2_ir::check(ir, set).unwrap_or_else(|e| panic!("{e:?}"));
    Renderer::new(&flat, &DataSet::empty(), set, 48_000)?.render(0.5)
}

/// The SHA-256 of `song()`'s half second, as wasmtime plays it.
const BITS: &str = "9edb36bb056e32558dca58bd8eaddd138c46cf15c09a037480d3fe08fba84107";

#[test]
fn a_song_plays_the_same_bits_through_either_host() {
    let out = render(&song(), &std_set()).unwrap();
    assert!(out.iter().any(|f| f[0].abs() > 0.1), "it sounds");
    let bytes: Vec<u8> = out.iter().flat_map(|f| f.iter().flat_map(|s| s.to_le_bytes())).collect();
    assert_eq!(Sha::of(&bytes).hex(), BITS);
}

#[cfg(all(feature = "web-host", not(feature = "wasmtime")))]
#[test]
fn a_sealed_memory_that_grows_is_that_calls_fault() {
    let set = std_set();
    page::grow("saw_process", 1);
    let e = render(&song(), &set).map(drop).unwrap_err();
    page::grow("", 0);
    assert_eq!(format!("{e:#}"), "song/s ran out of memory: a sound may use up to 256 MB");
}

#[cfg(all(feature = "web-host", not(feature = "wasmtime")))]
#[test]
fn a_kernel_past_its_birth_cap_says_it_ran_out_on_the_web() {
    let set = std_set();
    // 4,097 pages past what it has: over 256 MiB, as it is born.
    page::grow("saw_new", 4097);
    let e = render(&song(), &set).map(drop).unwrap_err();
    page::grow("", 0);
    assert_eq!(format!("{e:#}"), "song/s ran out of memory: a sound may use up to 256 MB");
    assert!(e.downcast_ref::<m2_runtime::OutOfMemory>().is_some());
}

// WEB-4: a page that can't stop a stranger's code (it isn't cross-origin isolated, so it has no
// watchdog) compiles none: music2's own effects from a folder with no listing, a pack whose bytes
// no record names, which the runtime runs with the time checks (ABI-11), are refused as they load.
#[cfg(all(feature = "web-host", not(feature = "wasmtime")))]
#[test]
fn a_pack_that_would_be_checked_is_refused_unwatched() {
    let mut set = std_set();
    m2_runtime::host::web::watch(false);
    let e = set.load_pack(&repo().join("packs/@m2/effects"), "@m2/effects").map(drop).unwrap_err();
    assert!(e.chain().any(|c| c.is::<m2_runtime::host::web::Unwatched>()), "{e:#}");
    let said = format!("{e:#}");
    assert!(
        said.ends_with(
            "this page can't stop another pack's code that takes too long, so it runs none: it isn't cross-origin isolated \
             (WEB-4, WEB-15)"
        ),
        "{said}"
    );
}

/// A song of a saw through `@m2/effects`' bitcrusher (`cr`), added to a sine: one box of a
/// stranger's code (the effects from their folder, with no listing) among std's. With `left`, the
/// crusher's sound is silence (a sine at 0 Hz), as a box left out plays.
#[cfg(all(feature = "web-host", not(feature = "wasmtime")))]
fn crushed(left: bool) -> Ir {
    let c = |id: &str, value: f64| j!({"id": id, "op": "const", "value": value, "origin": {"site": 0}});
    let k = |id: &str, kernel: &str, inputs: serde_json::Value| j!({"id": id, "op": "kernel", "kernel": kernel, "inputs": inputs});
    let nodes = j!([
        c("f", 110.0),
        c("g", 330.0),
        c("zero", 0.0),
        k("s", "std:saw", j!({"freq": "f"})),
        k("cr", "@m2/effects:bitcrush", j!({"in": "s"})),
        k("o", "std:sine", j!({"freq": "g"})),
        k("still", "std:sine", j!({"freq": "zero"})),
        k("out", "std:add", j!({"a": if left { "still" } else { "cr" }, "b": "o"})),
    ]);
    serde_json::from_value(j!({"ir": m2_ir::IR_VERSION, "root": {"module": "song", "export": "out"},
        "modules": [{"key": "song", "nodes": nodes, "exports": {"out": "out"}}]}))
    .unwrap()
}

/// std, and `@m2/effects` from its folder (a stranger's, to the runtime: checked), on a page that
/// watches (WEB-15).
#[cfg(all(feature = "web-host", not(feature = "wasmtime")))]
fn watched_set() -> PackageSet {
    let mut set = std_set();
    m2_runtime::host::web::watch(true);
    set.load_pack(&repo().join("packs/@m2/effects"), "@m2/effects").unwrap_or_else(|e| panic!("{e:#}"));
    set
}

// WEB-15, ABI-6: where the page watches, a stranger's module is compiled, and every call into it
// tells the page the box it is for (its node in the graph) and its limit: offline 5 s, at a birth
// and in an offline render; 100 ms for a live plan's calls once it is born. std's calls tell none.
#[cfg(all(feature = "web-host", not(feature = "wasmtime")))]
#[test]
fn a_strangers_calls_tell_their_box_and_limit() {
    use m2_runtime::host::web::Mark;
    use std::time::Duration;
    let set = watched_set();
    let loading = page::marked();
    assert!(
        loading.iter().any(|(_, m)| *m == Some(Mark { node: None, limit: Duration::from_secs(5) })),
        "the module's check as it loads is no box's, with the offline limit: {loading:?}"
    );
    let ir = crushed(false);
    let flat = m2_ir::check(&ir, &set).unwrap_or_else(|e| panic!("{e:?}"));
    let cr = flat.nodes.iter().position(|n| n.name == "song/cr").unwrap() as u32;
    let offline = Some(Mark { node: Some(cr), limit: Duration::from_secs(5) });
    let live = Some(Mark { node: Some(cr), limit: Duration::from_millis(100) });

    let mut r = Renderer::new(&flat, &DataSet::empty(), &set, 48_000).unwrap();
    let born = page::marked();
    assert!(born.iter().any(|(n, m)| n == "bitcrush_new" && *m == offline), "its birth, offline: {born:?}");
    r.render(0.1).unwrap();
    let rendered = page::marked();
    assert!(rendered.iter().any(|(n, _)| n == "bitcrush_process"), "{rendered:?}");
    for (name, mark) in &rendered {
        match name.starts_with("bitcrush") {
            true => assert_eq!(*mark, offline, "{name}: the crusher's box, offline"),
            false => assert_eq!(*mark, None, "{name}: std's calls tell nothing"),
        }
    }

    let mut r = Renderer::new_live(&flat, &DataSet::empty(), &set, 48_000).unwrap();
    let born = page::marked();
    assert!(born.iter().any(|(n, m)| n == "bitcrush_new" && *m == offline), "a live plan's births are offline: {born:?}");
    r.render(0.1).unwrap();
    for (name, mark) in &page::marked() {
        match name.starts_with("bitcrush") {
            true => assert_eq!(*mark, live, "{name}: the crusher's box, live, once born"),
            false => assert_eq!(*mark, None, "{name}: std's calls tell nothing"),
        }
    }
    m2_runtime::host::web::watch(false);
}

// WEB-15: a box the watchdog stopped is left out of the next Worker's plan: built, never called
// again, and silent from the first block, so the song is the one whose box plays silence.
#[cfg(all(feature = "web-host", not(feature = "wasmtime")))]
#[test]
fn a_box_left_out_is_never_called_and_silent() {
    let set = watched_set();
    let ir = crushed(false);
    let flat = m2_ir::check(&ir, &set).unwrap_or_else(|e| panic!("{e:?}"));
    let cr = flat.nodes.iter().position(|n| n.name == "song/cr").unwrap();
    let mut r = Renderer::new_live(&flat, &DataSet::empty(), &set, 48_000).unwrap();
    r.leave_out(cr);
    page::marked();
    let out = r.render(0.5).unwrap();
    let called: Vec<String> = page::marked().into_iter().filter(|(n, _)| n.starts_with("bitcrush")).map(|(n, _)| n).collect();
    assert_eq!(called, Vec::<String>::new(), "the box left out is never called");
    let quiet = crushed(true);
    let flat = m2_ir::check(&quiet, &set).unwrap_or_else(|e| panic!("{e:?}"));
    let want = Renderer::new_live(&flat, &DataSet::empty(), &set, 48_000).unwrap().render(0.5).unwrap();
    assert!(out.iter().any(|f| f[0].abs() > 0.1), "the rest sounds");
    assert_eq!(hash(&out), hash(&want), "the song with its sound silent, bit for bit");
    m2_runtime::host::web::watch(false);
}

/// std and the packs music2 ships whose kernels the tests of the sandboxes a package play, installed
/// as the app installs them (the tests' store): music2's own, so the web compiles them (WEB-4).
fn own_set() -> PackageSet {
    let mut set = std_set();
    for (name, dir) in m2_song::pack::test_packs() {
        if name == "@m2/effects" || name == "@m2/wavetable" {
            set.load_pack(&dir, &name).unwrap_or_else(|e| panic!("{name}: {e:#}"));
        }
    }
    set
}

/// A project folder of its own holding `files` (each a path and its bytes), with a manifest.
fn project(files: &[(&str, Vec<u8>)]) -> PathBuf {
    static N: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("m2-web-host-test-{}-{n}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = "[project]\nname = \"t\"\nformat = 1\nsample_rate = 48000\n\n[dependencies]\n\"@m2/core\" = \"2\"\n";
    std::fs::write(dir.join("music2.toml"), manifest).unwrap();
    std::fs::write(dir.join("song.ts"), "").unwrap();
    for (name, bytes) in files {
        let p = dir.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, bytes).unwrap();
    }
    dir
}

/// A wavetable of 16 frames as a mono 48 kHz WAV: each a cycle with `step` more harmonics than the
/// one before.
fn table(step: usize) -> Vec<u8> {
    let mut wav = std::io::Cursor::new(vec![]);
    let spec = hound::WavSpec { channels: 1, sample_rate: 48_000, bits_per_sample: 32, sample_format: hound::SampleFormat::Float };
    let mut w = hound::WavWriter::new(&mut wav, spec).unwrap();
    for i in 0..16 * 2048 {
        let (frame, x) = (i / 2048, (i % 2048) as f64 / 2048.0);
        let s: f64 = (1..=step * (frame + 1)).map(|h| (std::f64::consts::TAU * h as f64 * x).sin() / h as f64).sum();
        w.write_sample((s * 0.5) as f32).unwrap();
    }
    w.finalize().unwrap();
    wav.into_inner()
}

/// An instrument of three voices of `@m2/wavetable:voice` on the notes lane `lane`, its oscillator
/// A playing the project's `file`, with eight unison voices.
fn wavetable(id: &str, lane: &str, file: &str) -> Vec<serde_json::Value> {
    let body = j!([
        {"id": "p", "op": "lane", "lane": "pitch"},
        {"id": "g", "op": "lane", "lane": "gate"},
        {"id": "v", "op": "lane", "lane": "velocity"},
        {"id": "w", "op": "kernel", "kernel": "@m2/wavetable:voice", "assets": [file], "values": [0, 2, 0, -1, 8],
         "inputs": {"pitch": "p", "gate": "g", "velocity": "v"}}
    ]);
    vec![
        j!({"id": format!("{id}_n"), "op": "lane", "lane": lane}),
        j!({"id": id, "op": "poly", "events": format!("{id}_n"), "voices": 3, "body": {"out": "w", "nodes": body}}),
    ]
}

/// A song of `nodes`, its output `out`, with notes lanes `a` and `b`, and its project: the notes,
/// and two wavetables, `a.wav` and `b.wav`, which differ.
fn with_notes(nodes: Vec<serde_json::Value>, out: &str) -> (Ir, DataSet, PathBuf) {
    let ir: Ir = serde_json::from_value(j!({"ir": m2_ir::IR_VERSION, "root": {"module": "song", "export": "out"},
        "modules": [{"key": "song", "nodes": nodes, "exports": {"out": out},
            "lanes": [{"key": "a", "kind": "events<note>"}, {"key": "b", "kind": "events<note>"}]}]}))
    .unwrap();
    let notes = |pitches: [u8; 3]| {
        j!({"clips": [{"start": 0, "length": 4, "notes": [
            {"pitch": pitches[0], "start": 0, "length": 1.5}, {"pitch": pitches[1], "start": 0.25, "length": 0.5},
            {"pitch": pitches[2], "start": 0.5, "length": 0.75}]}]})
        .to_string()
        .into_bytes()
    };
    let dir = project(&[
        ("data/song/a.json", notes([45, 57, 64])),
        ("data/song/b.json", notes([52, 60, 67])),
        ("assets/a.wav", table(1)),
        ("assets/b.wav", table(3)),
    ]);
    let (data, problems) = m2_song::Project::open(&dir).unwrap().data(&m2_runtime::decls(&ir), None);
    assert!(problems.iter().all(|d| d.severity != m2_song::Severity::Error), "{problems:?}");
    (ir, data, dir)
}

/// The SHA-256 of `frames`' samples, little-endian `f32`s.
fn hash(frames: &[[f32; 2]]) -> String {
    let bytes: Vec<u8> = frames.iter().flat_map(|f| f.iter().flat_map(|s| s.to_le_bytes())).collect();
    Sha::of(&bytes).hex()
}

/// The SHA-256 of the half second [`every_state_of_a_package_shares_one_sandbox_on_the_web`]'s
/// song plays, as wasmtime plays it, each box in a sandbox of its own.
const SHARED_BITS: &str = "9f2be4d73a0ff0af89471d100a98505e5966ff54898d418ebdac083b20bece86";

/// The SHA-256 of the half second [`two_wavetables_reading_two_files_play_their_own_tables`]'s
/// song plays, as wasmtime plays it, each instrument in a sandbox of its own.
const TABLES_BITS: &str = "efba24a765d9e6dfd5c15e0caf0f3fa8cf91910c30c282049b45b307c8918efc";

// RENDER-32, RENDER-33: on the web a plan holds one sandbox a package, whatever its boxes: std's
// kernels outside instruments (a saw through the filter and the chorus, a sine through a pan),
// `@m2/effects`' tremolo on their sum, and two instruments of `@m2/wavetable`. Its bits are the ones
// wasmtime plays with each box in a sandbox of its own: a state's results never depend on its
// neighbours.
#[test]
fn every_state_of_a_package_shares_one_sandbox_on_the_web() {
    let set = own_set();
    let c = |id: &str, value: f64| j!({"id": id, "op": "const", "value": value, "origin": {"site": 0}});
    let k = |id: &str, kernel: &str, inputs: serde_json::Value| j!({"id": id, "op": "kernel", "kernel": kernel, "inputs": inputs});
    let mut nodes = vec![
        c("f", 110.0),
        c("g", 330.0),
        c("cut", 900.0),
        c("q", 3.0),
        k("s", "std:saw", j!({"freq": "f"})),
        k("svf", "std:svf", j!({"in": "s", "cutoff": "cut", "q": "q"})),
        k("ch", "std:chorus", j!({"in": "svf.lp"})),
        k("o", "std:sine", j!({"freq": "g"})),
        k("p", "std:pan", j!({"in": "o"})),
        k("sum", "std:add", j!({"a": "ch", "b": "p"})),
        k("tr", "@m2/effects:tremolo", j!({"in": "sum"})),
        k("keys", "std:add", j!({"a": "ka", "b": "kb"})),
        k("out", "std:add", j!({"a": "tr", "b": "keys"})),
    ];
    nodes.extend(wavetable("ka", "a", "a.wav"));
    nodes.extend(wavetable("kb", "b", "b.wav"));
    let (ir, data, dir) = with_notes(nodes, "out");
    let flat = m2_ir::check(&ir, &set).unwrap_or_else(|e| panic!("{e:?}"));
    let mut r = Renderer::new(&flat, &data, &set, 48_000).unwrap();
    // 9 kernels outside instruments, 8 of std's and the tremolo, and the two instruments' pools.
    #[cfg(feature = "wasmtime")]
    assert_eq!(r.sandboxes(), 11, "the app: a sandbox a box");
    #[cfg(not(feature = "wasmtime"))]
    {
        assert_eq!(r.sandboxes(), 3, "the web: a sandbox a package, std, @m2/effects and @m2/wavetable");
        assert_eq!(page::instances(), 3, "the page holds an instance a package");
    }
    let out = r.render(0.5).unwrap();
    assert!(out.iter().any(|f| f[0].abs() > 0.1), "it sounds");
    assert_eq!(hash(&out), SHARED_BITS);
    std::fs::remove_dir_all(dir).ok();
}

// ABI-5, RENDER-32: two wavetable instruments, A reading `a.wav` and B `b.wav`, in one sandbox on
// the web play the tables each plays in a sandbox of its own. The wavetable's shelf keeps a file's
// table by its asset handle, so the sandbox numbers its assets once for all its states: with a
// table for each box, both files would be handle 0, and B would play A's table.
#[test]
fn two_wavetables_reading_two_files_play_their_own_tables() {
    let set = own_set();
    let mut nodes = wavetable("ka", "a", "a.wav");
    nodes.extend(wavetable("kb", "b", "b.wav"));
    nodes.push(j!({"id": "out", "op": "kernel", "kernel": "std:add", "inputs": {"a": "ka", "b": "kb"}}));
    let (ir, data, dir) = with_notes(nodes, "out");
    let flat = m2_ir::check(&ir, &set).unwrap_or_else(|e| panic!("{e:?}"));
    let mut r = Renderer::new(&flat, &data, &set, 48_000).unwrap();
    #[cfg(not(feature = "wasmtime"))]
    assert_eq!(page::instances(), 2, "the page holds an instance a package, std and @m2/wavetable");
    let out = r.render(0.5).unwrap();
    assert!(out.iter().any(|f| f[0].abs() > 0.05), "it sounds");
    assert_eq!(hash(&out), TABLES_BITS);
    std::fs::remove_dir_all(dir).ok();
}
