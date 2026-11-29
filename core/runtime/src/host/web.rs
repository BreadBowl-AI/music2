//! The web's kernel host (the feature `web-host`; the web engine note, section 2, track
//! `web-node`): each sandbox is one `WebAssembly.Instance` the page makes with the browser's own
//! `WebAssembly`, which compiles each module once and runs it as fast as wasmtime does.
//!
//! This file names no platform (PLAT-2): the page's side is the web's shell, `core/web`, whose
//! imports from the page's JavaScript are registered here once as plain functions, [`WebHost`]. A
//! module is a number the page knows it by, an instance another, and an export a third. Every
//! call goes through those functions: none is a dynamic dispatch of the runtime's own.
//!
//! What differs from wasmtime's host:
//! - **One sandbox a package in a plan** (RENDER-32; `docs/designs/live/web-sandboxes.md`): a
//!   browser holds only so many memories (Chrome 133 about 125 in a tab), so every box of one
//!   package in a plan gets a share of one instance ([`Share`]): its own seal and birth cap, the
//!   instance's one memory and one table of assets. The shares take turns through its lock; the
//!   web has one thread anyway.
//! - **Memory.** A module's memory can't be stopped from growing from outside it, so each call
//!   returns the size its memory has after it: a call through a sealed share that grew it, or
//!   one that grew it past a share's birth cap ([`KERNEL_MEMORY`] from where the share began), is
//!   that call's [`Fault::OutOfMemory`], told in the runtime's words. The instance as a whole
//!   grows as far as the browser lets it. Its memory never moves anyway: the page copies in and
//!   out by offset.
//! - **The time limit is the page's watchdog** (WEB-15), not epochs: a browser can't stop a call
//!   on the thread that runs it. std's and music2's own packs' modules run as they run in the app,
//!   with no limit (ABI-11). A module the runtime would check, a stranger's, is compiled only when
//!   the page says it watches ([`watch`]); then every call into it, and its instantiation, tells the
//!   page the box it is for and its limit ([`Mark`]), so the page can stop the Worker past it.
//!   Elsewhere it is refused as it is compiled ([`Unwatched`], WEB-4).
//! - **`m2.asset_read`** is the page's import, served by the runtime's own [`Assets`], the same
//!   for every host: while a call runs, the instance it is in lends its assets to [`asset_read`],
//!   which the page's import calls back into (the engine's export `m2_asset_read`, in `core/web`),
//!   and the page copies what it read into the kernel's memory. One thread: nothing else runs
//!   meanwhile.

// A build with wasmtime too (a workspace's, whose crates ask for both) plays on wasmtime: this
// host is built there, but not chosen ([`crate::host::Host`]).
#![cfg_attr(feature = "wasmtime", allow(dead_code))]

use std::cell::Cell;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};

use crate::KERNEL_MEMORY;
use crate::abi::Call;
use crate::host::{Fault, KernelHost};
use crate::sandbox::Assets;

/// What the page does for the runtime, as plain functions: the web's shell registers them once,
/// before any package loads ([`register`]). Errors are the page's own words (a `CompileError`'s,
/// a trap's message).
#[derive(Clone, Copy)]
pub struct WebHost {
    /// Compile a module's bytes (`WebAssembly.Module`): the number the page keeps it by.
    pub compile: fn(bytes: &[u8]) -> Result<u32, String>,
    /// An instance of module `module` (`WebAssembly.Instance`), its `m2.asset_read` the page's
    /// import, which calls [`asset_read`]: the number the page keeps it by. Its start function
    /// runs with `mark`, as a call does.
    pub instantiate: fn(module: u32, mark: Option<Mark>) -> Result<u32, String>,
    /// The function `name` that `instance` exports: the number the page keeps it by.
    pub export: fn(instance: u32, name: &str) -> Result<u32, String>,
    /// Call export `export` of `instance` with `args` (each an `i32`; one it doesn't take is
    /// ignored): what it returned, and its memory's size then. `mark`, for a call into a stranger's
    /// module: the page marks it for its watchdog while it runs (WEB-15).
    pub call: PageCall,
    /// The size in bytes of `instance`'s memory.
    pub size: fn(instance: u32) -> usize,
    /// Copy `bytes` into `instance`'s memory at `at`.
    pub write: fn(instance: u32, at: usize, bytes: &[u8]),
    /// Copy `instance`'s memory at `at` into `out`.
    pub read: fn(instance: u32, at: usize, out: &mut [u8]),
    /// The runtime holds module `module` no more.
    pub drop_module: fn(module: u32),
    /// The runtime holds instance `instance` no more.
    pub drop_instance: fn(instance: u32),
}

/// The page's `call` ([`WebHost::call`]).
pub type PageCall = fn(instance: u32, export: u32, args: [u32; 4], mark: Option<Mark>) -> Result<Called, String>;

/// What a call into a kernel gave: its `i32` result (0 for none), and its memory's size in bytes
/// once it returned.
#[derive(Clone, Copy, Debug)]
pub struct Called {
    pub result: u32,
    pub size: usize,
}

/// What a call into a stranger's module tells the page, for its watchdog (WEB-15): the box the
/// call is for, by its node in its plan's graph (ABI-7's box; none for a call that is no box's, as
/// the module's check when its package loads), and the call's limit (ABI-6: live or offline).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    pub node: Option<u32>,
    pub limit: Duration,
}

/// A stranger's module, on a page that can't stop it: refused as it is compiled (WEB-4). The page's
/// engine says which pack, in words.
#[derive(Debug)]
pub struct Unwatched;

impl std::fmt::Display for Unwatched {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(
            "this page can't stop another pack's code that takes too long, so it runs none: it isn't cross-origin isolated (WEB-4, \
             WEB-15)",
        )
    }
}

impl std::error::Error for Unwatched {}

/// Whether the page this thread runs for can stop a call into a stranger's module (WEB-15): only
/// then is one compiled. Off until the page says so; a cross-origin isolated page's Worker turns it
/// on, as it shares the watchdog's mark with the page's thread.
pub fn watch(on: bool) {
    WATCHED.set(on);
}

static PAGE: OnceLock<WebHost> = OnceLock::new();

/// Give the runtime the page's functions: once a process. A second call changes nothing.
pub fn register(host: WebHost) {
    let _ = PAGE.set(host);
}

fn page() -> Result<&'static WebHost> {
    PAGE.get().context("the page hasn't given the engine its kernel host yet (m2_runtime::host::web::register)")
}

thread_local! {
    /// Whether the page watches ([`watch`]).
    static WATCHED: Cell<bool> = const { Cell::new(false) };
    /// The assets of the sandbox whose call runs now, lent for that call alone ([`asset_read`]).
    static LENT: Cell<Option<*mut Assets>> = const { Cell::new(None) };
    /// Why the page's `m2.asset_read` failed in the call that runs now: that call's error.
    static FAILED: Cell<Option<anyhow::Error>> = const { Cell::new(None) };
}

/// `m2.asset_read(handle, channel, frame, dst, frames) -> frames read` for the kernel whose call
/// runs now, whose memory is `size` bytes: [`Assets::read`]'s frames, into `scratch` (made
/// `4 * frames` bytes long), which the page copies into the kernel's memory at `dst`. An error is
/// the kernel's trap, and its call's error.
pub fn asset_read((handle, channel, frame, dst, frames): (u32, u32, u32, u32, u32), size: usize, scratch: &mut Vec<u8>) -> Result<u32> {
    let mut read = || {
        let Some(assets) = LENT.get() else { bail!("m2.asset_read with no call into a kernel running") };
        // SAFETY: `assets` is the sandbox's own, lent by `Sandbox::call` for this call alone,
        // which holds that sandbox (`&mut self`) and doesn't touch it until the call returns. One
        // thread: nothing else can reach it meanwhile.
        let assets = unsafe { &mut *assets };
        let window = assets.window(dst, frames, size)?;
        scratch.clear();
        scratch.resize(window.len(), 0);
        assets.fill((handle, channel, frame), scratch)
    };
    read().inspect_err(|e| FAILED.set(Some(anyhow!("{e:#}"))))
}

/// The web host.
pub(crate) struct Web;

/// A module, as the page keeps it: let go when the last sandbox of it and its package are gone.
/// With the time checks when it is a stranger's (ABI-11): each call into it is marked (WEB-15).
#[derive(Clone)]
pub(crate) struct Module(Arc<Kept>, bool);

pub(crate) struct Kept(u32);

impl Drop for Kept {
    fn drop(&mut self) {
        if let Ok(p) = page() {
            (p.drop_module)(self.0);
        }
    }
}

/// One plan's instances, one a module (RENDER-32): every later sandbox of that package in the plan
/// is a share of it.
#[derive(Default)]
pub(crate) struct Share(Vec<(u32, Arc<Instance>)>);

/// An instance the page made, and its one memory: every share of it, a box's [`Sandbox`], enters it
/// through its lock, one at a time. Let go when its last share is.
pub(crate) struct Instance {
    page: &'static WebHost,
    id: u32,
    _module: Module,
    state: Mutex<Held>,
}

/// What an instance's shares keep together: its memory's size after the last call into it, and its
/// one table of assets, so a handle names one audio in it whichever share's state reads it (ABI-5:
/// sandbox-wide data may be found by an asset's handle, as the wavetable's shelf is).
struct Held {
    size: usize,
    assets: Assets,
}

impl Instance {
    fn held(&self) -> std::sync::MutexGuard<'_, Held> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

impl Drop for Instance {
    fn drop(&mut self) {
        (self.page.drop_instance)(self.id);
    }
}

impl KernelHost for Web {
    type Module = Module;
    type Sandbox = Sandbox;
    type Share = Share;

    /// A stranger's module only where the page watches ([`watch`]); else [`Unwatched`].
    fn compile(bytes: &[u8], checked: bool) -> Result<Module> {
        if checked && !WATCHED.get() {
            return Err(Unwatched.into());
        }
        let id = (page()?.compile)(bytes).map_err(|e| anyhow!("{e}"))?;
        Ok(Module(Arc::new(Kept(id)), checked))
    }

    fn checked(module: &Module) -> bool {
        module.1
    }

    /// With a plan's `share`, a share of the instance the plan made of `module` before, else a new
    /// instance, which the plan's later sandboxes of it share. A stranger's is marked with `node`
    /// and `limit` (WEB-15), each call until [`crate::host::Sandbox::limit`] gives another.
    fn instantiate(module: &Module, limit: Duration, share: Option<&mut Share>, node: Option<u32>) -> Result<Sandbox> {
        let key = module.0.0;
        let mark = module.1.then_some(Mark { node, limit });
        let made = share.as_ref().and_then(|s| s.0.iter().find(|(m, _)| *m == key)).map(|(_, i)| i.clone());
        if let Some(instance) = made {
            let born = instance.held().size;
            return Ok(Sandbox { instance, born, sealed: false, mark });
        }
        let page = page()?;
        let id = (page.instantiate)(key, mark).map_err(|e| anyhow!("instantiating: {e}"))?;
        let size = (page.size)(id);
        let held = Held { size, assets: Assets::default() };
        let instance = Arc::new(Instance { page, id, _module: module.clone(), state: Mutex::new(held) });
        if size > KERNEL_MEMORY {
            return Err(Fault::OutOfMemory.into());
        }
        if let Some(share) = share {
            share.0.push((key, instance.clone()));
        }
        Ok(Sandbox { instance, born: 0, sealed: false, mark })
    }
}

/// One box's sandbox: a share of an instance the page made, with its own seal and birth cap
/// (RENDER-32). Alone in its instance unless a plan's [`Share`] made others of it.
pub(crate) struct Sandbox {
    instance: Arc<Instance>,
    /// The instance's size when this share was made (0 for the share that made it): its births may
    /// grow it by [`KERNEL_MEMORY`] from there.
    born: usize,
    sealed: bool,
    /// What each call into it tells the page, when its module is a stranger's (WEB-15).
    mark: Option<Mark>,
}

impl crate::host::Sandbox for Sandbox {
    type Export = u32;

    fn export(&mut self, name: &str, _call: Call) -> Result<u32> {
        // Its shape was checked from the module's bytes (ABI-3, `crate::abi`).
        (self.instance.page.export)(self.instance.id, name).map_err(|e| anyhow!("{e}"))
    }

    /// A call that leaves the memory another size than the call before left it grew it: past the
    /// seal, or past this share's birth cap, that is its [`Fault::OutOfMemory`].
    #[inline]
    fn call(&mut self, f: &u32, args: [u32; 4]) -> Result<u32> {
        let instance = &*self.instance;
        let mut held = instance.held();
        let before = held.size;
        let assets: *mut Assets = &mut held.assets;
        LENT.set(Some(assets));
        let done = (instance.page.call)(instance.id, *f, args, self.mark);
        LENT.set(None);
        let failed = FAILED.take();
        match done {
            Ok(Called { result, size }) => {
                held.size = size;
                if (self.sealed && size != before) || (!self.sealed && size.saturating_sub(self.born) > KERNEL_MEMORY) {
                    return Err(Fault::OutOfMemory.into());
                }
                Ok(result)
            }
            Err(e) => {
                held.size = (instance.page.size)(instance.id);
                // The trap `m2.asset_read` made says why in the runtime's words; any other is the page's.
                Err(failed.unwrap_or_else(|| anyhow!("{e}")))
            }
        }
    }

    fn limit(&mut self, limit: Duration) {
        if let Some(m) = &mut self.mark {
            m.limit = limit;
        }
    }

    fn assets<R>(&mut self, f: impl FnOnce(&mut Assets) -> R) -> R {
        f(&mut self.instance.held().assets)
    }

    /// From now on a call through it may not grow the memory. Its pages are the page's to touch.
    fn seal(&mut self) -> Result<()> {
        self.sealed = true;
        Ok(())
    }

    fn size(&self) -> usize {
        (self.instance.page.size)(self.instance.id)
    }

    fn memory_id(&self) -> usize {
        self.instance.id as usize
    }

    #[inline]
    fn write(&mut self, at: usize, bytes: &[u8]) {
        (self.instance.page.write)(self.instance.id, at, bytes);
    }

    #[inline]
    fn read(&self, at: usize, out: &mut [u8]) {
        (self.instance.page.read)(self.instance.id, at, out);
    }
}
