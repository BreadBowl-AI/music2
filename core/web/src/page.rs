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
//! 1 as `m2_open` is; `m2_live` (the song ready to play as the app plays it: WEB-11, with the
//! boxes the watchdog stopped left out: WEB-15), `m2_cmd` (a
//! transport command), `m2_set` (a control's cells, WEB-13), `m2_step` (its next block, at
//! `m2_played`, and what it did at `m2_stepped`), `m2_at` (a frame's beat, bar and seconds),
//! `m2_latency` (how late it plays: RENDER-19's `L`), `m2_faults` (the sounds that stopped, WEB-12); `m2_feed_song` (what a page's feeds need of the
//! song) and `m2_feed` (a feed's notes, into the lane's feed half: WEB-14); `m2_feeds`, with
//! `m2_feeds_sending` and `m2_feeds_sending_len`, the song's feeds themselves, in a second
//! instance of this module on the page's thread (WEB-14); `m2_asset_read` and `m2_scratch`, which serve a kernel's
//! `m2.asset_read` while a call into it runs (`host::web::asset_read`); and `m2_reads`, the
//! bundle format, IR version and kernel ABI this engine reads, which the page's loader holds a
//! manifest to before it fetches anything else (WEB-8); `m2_watch` (the page can stop a stranger's
//! call, so one may be compiled) and `m2_slow` (the words of a call it stopped), the watchdog's
//! (WEB-15). `call` and `instantiate` take the call's mark for a stranger's module: its box and
//! its limit, which the page writes where its watchdog looks.

use std::cell::RefCell;
use std::path::Path;
use std::sync::{Arc, Once};

use m2_runtime::export::{Export, Length};
use m2_runtime::files::Files;
use m2_runtime::host::web::{self, Called, Mark, WebHost};

use crate::play::Live;
use crate::{Doing, Feeds, Song};

#[link(wasm_import_module = "m2host")]
unsafe extern "C" {
    fn compile(bytes: *const u8, len: usize) -> i32;
    fn instantiate(module: u32, node: i32, limit_ms: u32) -> i32;
    fn export(instance: u32, name: *const u8, len: usize) -> i32;
    fn call(instance: u32, export: u32, a: u32, b: u32, c: u32, d: u32, out: *mut u32, node: i32, limit_ms: u32) -> i32;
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

/// A call's mark as the page takes it (WEB-15): its box's node, -1 for none, and its limit in
/// milliseconds, 0 for a call that isn't marked (std's, music2's own packs').
fn marked(mark: Option<Mark>) -> (i32, u32) {
    match mark {
        Some(m) => (m.node.map_or(-1, |n| n as i32), (m.limit.as_millis() as u32).max(1)),
        None => (-1, 0),
    }
}

/// The page's functions, as the runtime's web host takes them.
const PAGE: WebHost = WebHost {
    // SAFETY (each): the page reads and writes only the bytes it is told, in this module's memory,
    // during the call; the numbers are its own.
    compile: |b| id(unsafe { compile(b.as_ptr(), b.len()) }),
    instantiate: |m, mark| {
        let (node, limit) = marked(mark);
        id(unsafe { instantiate(m, node, limit) })
    },
    export: |i, name| id(unsafe { export(i, name.as_ptr(), name.len()) }),
    call: |i, f, [a, b, c, d], mark| {
        let mut out = [0u32; 2];
        let (node, limit) = marked(mark);
        match unsafe { call(i, f, a, b, c, d, out.as_mut_ptr(), node, limit) } {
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
    /// The song as the app plays it (WEB-11), and what its last block and its last look said.
    static LIVE: RefCell<Option<Live>> = const { RefCell::new(None) };
    static STEP: RefCell<[f64; 6]> = const { RefCell::new([0.0; 6]) };
    static AT: RefCell<[f64; 3]> = const { RefCell::new([0.0; 3]) };
    /// The song's feeds, in the instance on the page's thread (WEB-14).
    static FEEDS: RefCell<Option<Feeds>> = const { RefCell::new(None) };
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
    LIVE.set(None);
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
    LIVE.set(None);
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

/// Make the song opened ready to play as the app plays it, stopped at its start (WEB-11), each box
/// of the `len` nodes at `left_out` (`u32`s, an [`m2_alloc`] buffer of `4 * len` bytes, which this
/// takes) left out (WEB-15): 0, or 1 with the words why not in [`m2_out`]. [`m2_cmd`], [`m2_set`]
/// and [`m2_step`] then play it.
///
/// # Safety
/// `left_out` is from `m2_alloc(4 * len)`, filled, and not given back already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn m2_live(left_out: *mut u8, len: usize) -> u32 {
    start();
    LIVE.set(None);
    let bytes = unsafe { taken(left_out, 4 * len) };
    let nodes: Vec<u32> = bytes.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
    out(SONG.with_borrow(|s| match s {
        Some(s) => s.live(&nodes).map(|l| LIVE.set(Some(l))).map(|()| vec![]),
        None => Err(anyhow::anyhow!("no song is open")),
    }))
}

/// Whether this page can stop a call into a stranger's module (WEB-15): `on` 1 when its Worker
/// shares the watchdog's mark with the page's thread (a cross-origin isolated page). Only then is
/// one compiled (WEB-4). Before any song opens.
#[unsafe(no_mangle)]
pub extern "C" fn m2_watch(on: u32) {
    start();
    web::watch(on != 0);
}

/// The words of the call the watchdog stopped (WEB-15) into node `node`'s box (-1 for no box's)
/// while the Worker was `doing` it (0 opening the song, 1 rendering, 2 playing), in [`m2_out`] (in
/// ABI-7's words, [`Song::slow`]): 0, or 1 with the words why there are none.
#[unsafe(no_mangle)]
pub extern "C" fn m2_slow(node: i32, doing: u32) -> u32 {
    let doing = match doing {
        0 => Doing::Open,
        1 => Doing::Render,
        _ => Doing::Play,
    };
    out(SONG.with_borrow(|s| match s {
        Some(s) => Ok(s.slow(u32::try_from(node).ok(), doing).into_bytes()),
        None => Err(anyhow::anyhow!("no song is open")),
    }))
}

/// A transport command for the song playing, at its next block line (RENDER-9): `kind` 0 play,
/// 1 stop, 2 seek to beat `a`, 3 loop from beat `a` to beat `b`, 4 no loop. 0, or 1 when nothing
/// is ready to play.
#[unsafe(no_mangle)]
pub extern "C" fn m2_cmd(kind: u32, a: f64, b: f64) -> u32 {
    use m2_runtime::Cmd;
    let cmd = match kind {
        0 => Cmd::Play,
        1 => Cmd::Stop,
        2 => Cmd::Seek(a),
        3 => Cmd::Loop(Some((a, b))),
        _ => Cmd::Loop(None),
    };
    let done = LIVE.with_borrow_mut(|l| match l {
        Some(l) => {
            l.cmd(cmd);
            Ok(())
        }
        None => Err(anyhow::anyhow!("nothing is ready to play")),
    });
    out(done.map(|()| vec![]))
}

/// Write `value` to the cells of the control whose IR origin is the JSON in `origin` (an
/// [`m2_alloc`] buffer, which this takes), as the app writes a `SetCell` (WEB-13): 0, or 1 with
/// the words why not in [`m2_out`].
///
/// # Safety
/// `origin` is from `m2_alloc(len)`, filled, and not given back already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn m2_set(origin: *mut u8, len: usize, value: f64) -> u32 {
    let text = unsafe { taken(origin, len) };
    let done = serde_json::from_slice::<m2_ir::Origin>(&text).map_err(anyhow::Error::from).and_then(|o| {
        LIVE.with_borrow_mut(|l| match l {
            Some(l) => l.set(&o, value),
            None => Err(anyhow::anyhow!("nothing is ready to play")),
        })
    });
    out(done.map(|()| vec![]))
}

/// The song's next block, as the app's engine plays it: 0, its frames at [`m2_played`] (planar,
/// 128 lefts then 128 rights) and what it did at [`m2_stepped`]; or 1 with the words in
/// [`m2_out`].
#[unsafe(no_mangle)]
pub extern "C" fn m2_step() -> u32 {
    let done = LIVE.with_borrow_mut(|l| {
        let Some(l) = l else { anyhow::bail!("nothing is ready to play") };
        let (frames, step) = l.step();
        PLAYED.with_borrow_mut(|out| {
            out.resize(2 * frames.len(), 0.0);
            let (left, right) = out.split_at_mut(frames.len());
            for ((l, r), [a, b]) in left.iter_mut().zip(right.iter_mut()).zip(frames.iter()) {
                (*l, *r) = (*a, *b);
            }
        });
        let (start, end) = step.looping.unwrap_or((f64::NAN, f64::NAN));
        STEP.set([step.line as f64, step.heard as f64, f64::from(u8::from(step.playing)), f64::from(u8::from(step.ended)), start, end]);
        Ok(())
    });
    match done {
        Ok(()) => 0,
        Err(e) => out(Err(e)),
    }
}

/// What the last [`m2_step`] did, six `f64`s: the transport's frame at its block line, the frame
/// heard after it, playing (1 or 0), stopped at the song's end (1 or 0), and the loop's start and
/// end beats (NaN for none).
#[unsafe(no_mangle)]
pub extern "C" fn m2_stepped() -> *const f64 {
    STEP.with_borrow(|s| s.as_ptr())
}

/// The beat, the bar (from 1) and the seconds of the song's frame `frame`, three `f64`s; NaN when
/// nothing is ready to play.
#[unsafe(no_mangle)]
pub extern "C" fn m2_at(frame: f64) -> *const f64 {
    let at = LIVE.with_borrow(|l| match l {
        Some(l) => {
            let (beat, bar, seconds) = l.at(frame.max(0.0) as u64);
            [beat, bar as f64, seconds]
        }
        None => [f64::NAN; 3],
    });
    AT.set(at);
    AT.with_borrow(|a| a.as_ptr())
}

/// How late the song ready to play is, in frames: its latency `L` (RENDER-19). 0 when no song is
/// ready to play.
#[unsafe(no_mangle)]
pub extern "C" fn m2_latency() -> u32 {
    LIVE.with_borrow(|l| l.as_ref().map_or(0, Live::latency))
}

/// The sounds that stopped since the last call (WEB-12), as JSON in [`m2_out`]: a list of
/// `{"code", "words"}`. Their number.
#[unsafe(no_mangle)]
pub extern "C" fn m2_faults() -> u32 {
    let faults = LIVE.with_borrow(|l| l.as_ref().map(Live::faults).unwrap_or_default());
    let n = faults.len() as u32;
    let list: Vec<serde_json::Value> =
        faults.into_iter().map(|(code, words)| serde_json::json!({ "code": code, "words": words })).collect();
    OUT.set(serde_json::to_vec(&list).unwrap_or_default());
    n
}

/// What the page's feeds need of the song opened ([`Song::for_feeds`], WEB-14), as JSON in
/// [`m2_out`]: 0, or 1 with the words why not.
#[unsafe(no_mangle)]
pub extern "C" fn m2_feed_song() -> u32 {
    out(SONG.with_borrow(|s| match s {
        Some(s) => Ok(s.for_feeds().to_string().into_bytes()),
        None => Err(anyhow::anyhow!("no song is open")),
    }))
}

/// The Worker's half of a feed (WEB-14, FEED-2): play the notes in `notes` (`len` bytes, four
/// little-endian `f64`s a note: pitch, start in song beats, length, velocity) as the feed of the
/// lane `meta` names (JSON, `{"feed", "lane"}`), from the next block line ([`Live::feed`]). Both
/// are [`m2_alloc`] buffers, which this takes. 0 with `{"heard", "silent"}` in [`m2_out`], or 1
/// with the words why not.
///
/// # Safety
/// Each buffer is from `m2_alloc` of its length, filled, and not given back already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn m2_feed(meta: *mut u8, meta_len: usize, notes: *mut u8, len: usize) -> u32 {
    let (meta, notes) = unsafe { (taken(meta, meta_len), taken(notes, len)) };
    let numbers: Vec<f64> = notes.as_chunks::<8>().0.iter().map(|b| f64::from_le_bytes(*b)).collect();
    let notes: Vec<m2_song::Note> = numbers
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&[pitch, start, length, velocity]| m2_song::Note { pitch, start, length, velocity })
        .collect();
    let done = serde_json::from_slice::<serde_json::Value>(&meta).map_err(anyhow::Error::from).and_then(|m| {
        let (feed, lane) = (m["feed"].as_str().unwrap_or_default(), m["lane"].as_str().unwrap_or_default());
        LIVE.with_borrow_mut(|l| match l {
            Some(l) => {
                let (heard, silent) = l.feed(feed, lane, &notes);
                Ok(serde_json::json!({"heard": heard, "silent": silent}).to_string().into_bytes())
            }
            None => Err(anyhow::anyhow!("nothing is ready to play")),
        })
    });
    out(done)
}

/// The page's half of the feeds (WEB-14), in the instance on the page's thread: one request, the
/// JSON in `req` (an [`m2_alloc`] buffer, which this takes), at `at` milliseconds on the page's
/// clock. `{"op": "new", …}` makes the song's feeds ([`Feeds::new`]); every other op is
/// [`Feeds::ask`]'s. 0 with the answer's JSON in [`m2_out`], or 1 with the words why not. The
/// notes of a send are at [`m2_feeds_sending`].
///
/// # Safety
/// `req` is from `m2_alloc(len)`, filled, and not given back already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn m2_feeds(req: *mut u8, len: usize, at: f64) -> u32 {
    start();
    let text = unsafe { taken(req, len) };
    let at = std::time::Duration::from_secs_f64(at.max(0.0) / 1000.0);
    let done = serde_json::from_slice::<serde_json::Value>(&text).map_err(anyhow::Error::from).and_then(|req| {
        if req["op"] == "new" {
            FEEDS.set(Some(Feeds::new(&req)?));
            return Ok(b"{}".to_vec());
        }
        FEEDS.with_borrow_mut(|f| match f {
            Some(f) => Ok(f.ask(&req, at)?.to_string().into_bytes()),
            None => Err(anyhow::anyhow!("the song's feeds aren't made")),
        })
    });
    out(done)
}

/// Where the notes of the feeds' last send are, four `f64`s a note, and how many numbers.
#[unsafe(no_mangle)]
pub extern "C" fn m2_feeds_sending() -> *const f64 {
    FEEDS.with_borrow(|f| f.as_ref().map_or(std::ptr::null(), |f| f.sending().as_ptr()))
}

#[unsafe(no_mangle)]
pub extern "C" fn m2_feeds_sending_len() -> usize {
    FEEDS.with_borrow(|f| f.as_ref().map_or(0, |f| f.sending().len()))
}

/// Where the last [`m2_next`] or [`m2_step`] put its frames.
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
