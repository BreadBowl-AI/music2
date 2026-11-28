//! In short: the web's kernel host (RENDER-32; the web engine note, track `web-node`) driven on
//! this machine. The page's part, which in a browser is `core/web/js/engine.mjs` over the
//! browser's `WebAssembly`, is played here by a stand-in over wasmtime ([`page`]): it is given to
//! the runtime as the same plain functions (`m2_runtime::host::web::WebHost`) and serves each
//! kernel's `m2.asset_read` through the runtime's own `host::web::asset_read`, as the glue does. So
//! these tests check the runtime's side of the web host: that a song plays the same bits through
//! it, that a memory which grows where it may not is that call's fault in the runtime's words, and
//! that a pack the runtime would check isn't compiled at all.
//!
//! Run by `cargo test -p m2-runtime --no-default-features --features web-host --test web_host`
//! (the first part of `ci/pr.sh rust`, and `ci/check.sh`). Built with wasmtime, the runtime's own
//! host, only [`a_song_plays_the_same_bits_through_either_host`] runs, on wasmtime: so the bits it
//! holds are wasmtime's, checked by every `cargo test`.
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

    use m2_runtime::host::web::{self, Called, WebHost};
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

    fn instantiate(module: u32) -> Result<u32, String> {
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

    fn call(instance: u32, export: u32, args: [u32; 4]) -> Result<Called, String> {
        // Taken out while it runs: the kernel's `m2.asset_read` reaches the runtime, never the page.
        let mut k = PAGE.with_borrow_mut(|p| p.instances[instance as usize].take().expect("an instance not dropped"));
        let (name, f) = k.exports[export as usize].clone();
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

#[cfg(all(feature = "web-host", not(feature = "wasmtime")))]
#[test]
fn a_pack_that_would_be_checked_is_refused_on_the_web() {
    // music2's own effects, from a folder with no listing: a pack whose bytes no record names,
    // which the runtime runs with the time checks (ABI-11), which the web hasn't got yet.
    let mut set = std_set();
    let e = set.load_pack(&repo().join("packs/@m2/effects"), "@m2/effects").map(drop).unwrap_err();
    let said = format!("{e:#}");
    assert!(
        said.ends_with(
            "the web plays only std and music2's own packs until it has a time limit for other packs' code, \
             and this module isn't one of them (WEB-4)"
        ),
        "{said}"
    );
}
