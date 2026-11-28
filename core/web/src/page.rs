//! The engine module's exports and its imports from the page (the web engine note, decision 2:
//! hand-written glue, no `wasm-bindgen`). The page's side is `js/engine.mjs`.
//!
//! **Imports**, module `m2host`: what the page does with the browser's `WebAssembly` for the
//! runtime's web kernel host ([`m2_runtime::host::web::WebHost`]), each a plain function over
//! numbers and this module's memory: `compile`, `instantiate`, `export`, `call`, `size`, `write`,
//! `read`, `drop_module`, `drop_instance`; `error`, the words of the last one that failed (each
//! returns -1 then); and `panic`, which throws the engine's panic message as a JavaScript error. A
//! memory's size goes in 64 KiB pages, so 4 GiB fits a `u32`.
//!
//! **Exports**: `m2_alloc` and `m2_free` (buffers the page writes into); `m2_give` (a file's path
//! and bytes), `m2_forget` (every file and the song); `m2_open` (the bundle at a path, read from
//! the files given) and `m2_render` (the song from a time, whole or for some seconds), each 0 when
//! it worked and 1 with the words why not; `m2_out` and `m2_out_len` (what the last of those gave:
//! a WAV's bytes, or the words); `m2_play` (the song from a time, as a stream: WEB-7) and
//! `m2_next` (its next frames, planar `f32` at `m2_played`: the lefts, then the rights), each 0 or
//! 1 as `m2_open` is; `m2_asset_read` and `m2_scratch`, which serve a kernel's
//! `m2.asset_read` while a call into it runs (`host::web::asset_read`); and `m2_reads`, the
//! bundle format, IR version and kernel ABI this engine reads, which the page's loader holds a
//! manifest to before it fetches anything else (WEB-8).

use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Once};

use m2_runtime::export::{Export, Length};
use m2_runtime::files::Files;
use m2_runtime::host::web::{self, Called, WebHost};

use crate::Song;

#[link(wasm_import_module = "m2host")]
unsafe extern "C" {
    fn compile(bytes: *const u8, len: usize) -> i32;
    fn instantiate(module: u32) -> i32;
    fn export(instance: u32, name: *const u8, len: usize) -> i32;
    fn call(instance: u32, export: u32, a: u32, b: u32, c: u32, d: u32, out: *mut u32) -> i32;
    fn size(instance: u32) -> u32;
    fn write(instance: u32, at: usize, bytes: *const u8, len: usize);
    fn read(instance: u32, at: usize, out: *mut u8, len: usize);
    fn drop_module(module: u32);
    fn drop_instance(instance: u32);
    fn error(out: *mut u8, cap: usize) -> usize;
    fn panic(message: *const u8, len: usize);
}

/// The words the page gave for the import that just failed.
fn said() -> String {
    // SAFETY: the page copies at most `cap` bytes to `out`.
    let n = unsafe { error(std::ptr::null_mut(), 0) };
    let mut words = vec![0; n];
    unsafe { error(words.as_mut_ptr(), n) };
    String::from_utf8_lossy(&words).into_owned()
}

fn id(got: i32) -> Result<u32, String> {
    u32::try_from(got).map_err(|_| said())
}

/// Bytes in `pages` of 64 KiB: past what a `usize` holds here, the most it holds.
fn bytes(pages: u32) -> usize {
    (pages as usize).saturating_mul(65536)
}

/// The page's functions, as the runtime's web host takes them.
const PAGE: WebHost = WebHost {
    // SAFETY (each): the page reads and writes only the bytes it is told, in this module's memory,
    // during the call; the numbers are its own.
    compile: |b| id(unsafe { compile(b.as_ptr(), b.len()) }),
    instantiate: |m| id(unsafe { instantiate(m) }),
    export: |i, name| id(unsafe { export(i, name.as_ptr(), name.len()) }),
    call: |i, f, [a, b, c, d]| {
        let mut out = [0u32; 2];
        match unsafe { call(i, f, a, b, c, d, out.as_mut_ptr()) } {
            0 => Ok(Called { result: out[0], size: bytes(out[1]) }),
            _ => Err(said()),
        }
    },
    size: |i| bytes(unsafe { size(i) }),
    write: |i, at, b| unsafe { write(i, at, b.as_ptr(), b.len()) },
    read: |i, at, out| unsafe { read(i, at, out.as_mut_ptr(), out.len()) },
    drop_module: |m| unsafe { drop_module(m) },
    drop_instance: |i| unsafe { drop_instance(i) },
};

/// The host given to the runtime, and panics told to the page: once, before anything else.
fn start() {
    static START: Once = Once::new();
    START.call_once(|| {
        web::register(PAGE);
        std::panic::set_hook(Box::new(|info| {
            let words = info.to_string();
            // SAFETY: the page reads `len` bytes at `message`, then throws.
            unsafe { panic(words.as_ptr(), words.len()) }
        }));
    });
}

thread_local! {
    static FILES: RefCell<Files> = RefCell::new(Files::new());
    static SONG: RefCell<Option<Song>> = const { RefCell::new(None) };
    /// The song playing, as a stream, and its last frames: as rendered, and planar for the page.
    static PLAYING: RefCell<Option<Export>> = const { RefCell::new(None) };
    static FRAMES: RefCell<Vec<[f32; 2]>> = const { RefCell::new(Vec::new()) };
    static PLAYED: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
    static OUT: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
    static SCRATCH: RefCell<Vec<u8>> = const { RefCell::new(Vec::new()) };
}

/// A buffer of `len` bytes for the page to fill, to be given back with [`m2_free`], or to a call
/// that takes it.
#[unsafe(no_mangle)]
pub extern "C" fn m2_alloc(len: usize) -> *mut u8 {
    Box::into_raw(vec![0u8; len].into_boxed_slice()).cast()
}

/// The buffer [`m2_alloc`] made of `len` bytes at `ptr`, back.
///
/// # Safety
/// `ptr` is from `m2_alloc(len)`, and not given back already.
unsafe fn taken(ptr: *mut u8, len: usize) -> Vec<u8> {
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(ptr, len)) }.into_vec()
}

/// Give back a buffer [`m2_alloc`] made for `len` bytes.
///
/// # Safety
/// `ptr` is from `m2_alloc(len)`, and not given back already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn m2_free(ptr: *mut u8, len: usize) {
    drop(unsafe { taken(ptr, len) });
}

/// The file at `path` holds `bytes`: two buffers of [`m2_alloc`]'s, which this takes.
///
/// # Safety
/// Each buffer is from `m2_alloc` of its length, filled, and not given back already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn m2_give(path: *mut u8, path_len: usize, bytes: *mut u8, len: usize) {
    start();
    let (p, b) = unsafe { (taken(path, path_len), taken(bytes, len)) };
    FILES.with_borrow_mut(|f| f.insert(String::from_utf8_lossy(&p).into_owned(), b));
}

/// Forget every file given, and the song.
#[unsafe(no_mangle)]
pub extern "C" fn m2_forget() {
    PLAYING.set(None);
    SONG.set(None);
    FILES.set(Files::new());
}

/// Open the bundle at `root` (an [`m2_alloc`] buffer, which this takes), from the files given: 0, or 1
/// with the words why not in [`m2_out`].
///
/// # Safety
/// `root` is from `m2_alloc(len)`, filled, and not given back already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn m2_open(root: *mut u8, len: usize) -> u32 {
    start();
    let root = String::from_utf8_lossy(&unsafe { taken(root, len) }).into_owned();
    PLAYING.set(None);
    SONG.set(None);
    let files = Arc::new(FILES.with_borrow(Files::clone));
    out(Song::open(files, Path::new(&root)).map(|s| SONG.set(Some(s))).map(|()| vec![]))
}

/// Render the song opened from `from` seconds: for `seconds`, or when that is below 0 the whole
/// song, as `m2 render` ends it. 0 with the WAV's bytes in [`m2_out`], or 1 with the words why not.
#[unsafe(no_mangle)]
pub extern "C" fn m2_render(from: f64, seconds: f64) -> u32 {
    start();
    let length = if seconds < 0.0 { Length::Song } else { Length::Seconds(seconds) };
    out(SONG.with_borrow(|s| match s {
        Some(s) => s.render(from, length),
        None => Err(anyhow::anyhow!("no song is open")),
    }))
}

/// Play the song opened from `from` seconds, replaying up to there first: 0, and [`m2_next`] gives
/// its frames; or 1 with the words why not in [`m2_out`]. What played before stops.
#[unsafe(no_mangle)]
pub extern "C" fn m2_play(from: f64) -> u32 {
    start();
    PLAYING.set(None);
    out(SONG.with_borrow(|s| match s {
        Some(s) => s.play(from).map(|e| PLAYING.set(Some(e))).map(|()| vec![]),
        None => Err(anyhow::anyhow!("no song is open")),
    }))
}

/// The next `frames` frames of the song playing, with the offline render's bits (RENDER-33): 0,
/// with them at [`m2_played`], planar (`frames` lefts, then `frames` rights); or 1 with the words
/// why not in [`m2_out`].
#[unsafe(no_mangle)]
pub extern "C" fn m2_next(frames: usize) -> u32 {
    let made = PLAYING.with_borrow_mut(|p| {
        let Some(p) = p else { anyhow::bail!("nothing is playing") };
        FRAMES.with_borrow_mut(|f| {
            f.resize(frames, [0.0; 2]);
            p.next(f)?;
            PLAYED.with_borrow_mut(|out| {
                out.resize(2 * frames, 0.0);
                let (l, r) = out.split_at_mut(frames);
                for ((l, r), [a, b]) in l.iter_mut().zip(r.iter_mut()).zip(f.iter()) {
                    (*l, *r) = (*a, *b);
                }
            });
            Ok(())
        })
    });
    match made {
        Ok(()) => 0,
        Err(e) => out(Err(e)),
    }
}

/// Where the last [`m2_next`] put its frames.
#[unsafe(no_mangle)]
pub extern "C" fn m2_played() -> *const f32 {
    PLAYED.with_borrow(|p| p.as_ptr())
}

/// Where the last [`m2_open`], [`m2_render`] or [`m2_play`], or an [`m2_next`] that failed, put what
/// it gave, and how many bytes.
#[unsafe(no_mangle)]
pub extern "C" fn m2_out() -> *const u8 {
    OUT.with_borrow(|o| o.as_ptr())
}

#[unsafe(no_mangle)]
pub extern "C" fn m2_out_len() -> usize {
    OUT.with_borrow(Vec::len)
}

/// `done`'s bytes, or its error's words, into [`m2_out`]: 0, or 1 for the words.
fn out(done: anyhow::Result<Vec<u8>>) -> u32 {
    let (status, bytes) = match done {
        Ok(b) => (0, b),
        Err(e) => (1, format!("{e:#}").into_bytes()),
    };
    OUT.set(bytes);
    status
}

/// A kernel's `m2.asset_read(handle, channel, frame, dst, frames)`, its memory `pages` of 64 KiB:
/// the frames read, with what to copy to `dst` in [`m2_scratch`] (`4 * frames` bytes); or -1,
/// and the call fails, in the runtime's words.
#[unsafe(no_mangle)]
pub extern "C" fn m2_asset_read(handle: u32, channel: u32, frame: u32, dst: u32, frames: u32, pages: u32) -> i32 {
    SCRATCH.with_borrow_mut(|s| match web::asset_read((handle, channel, frame, dst, frames), bytes(pages), s) {
        Ok(got) => got as i32,
        Err(_) => -1,
    })
}

/// What this engine reads: the bundle's `format`, the IR's version and the kernel ABI's, three
/// `u32`s (WEB-2's `format`, `ir` and `abi`).
static READS: [u32; 3] = [crate::FORMAT as u32, m2_ir::IR_VERSION, m2_runtime::packages::KERNEL_ABI];

/// Where [`READS`] is: the page reads the format, IR version and ABI this engine reads there.
#[unsafe(no_mangle)]
pub extern "C" fn m2_reads() -> *const u32 {
    READS.as_ptr()
}

/// Where the last [`m2_asset_read`] put its frames.
#[unsafe(no_mangle)]
pub extern "C" fn m2_scratch() -> *const u8 {
    SCRATCH.with_borrow(|s| s.as_ptr())
}
