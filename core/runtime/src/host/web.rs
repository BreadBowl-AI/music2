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
//! - **Memory.** A module's memory can't be stopped from growing from outside it, so each call
//!   returns the size its memory has after it, and a sealed memory that grew, or one born past
//!   [`KERNEL_MEMORY`], is that call's [`Fault::OutOfMemory`], told in the runtime's words. The
//!   sandbox's memory never moves anyway: the page copies in and out by offset.
//! - **No time limit** (the note's decision 6): only std's and music2's own packs' modules run, as
//!   they run in the app, with no checks (ABI-11). A module the runtime would check is refused
//!   when it is compiled, so a stranger's code never runs in the page (WEB-4).
//! - **`m2.asset_read`** is the page's import, served by the runtime's own [`Assets`], the same
//!   for every host: while a call runs, the sandbox it is in lends its assets to [`asset_read`],
//!   which the page's import calls back into (the engine's export `m2_asset_read`, in `core/web`),
//!   and the page copies what it read into the kernel's memory. One thread: nothing else runs
//!   meanwhile.

// A build with wasmtime too (a workspace's, whose crates ask for both) plays on wasmtime: this
// host is built there, but not chosen ([`crate::host::Host`]).
#![cfg_attr(feature = "wasmtime", allow(dead_code))]

use std::cell::Cell;
use std::sync::{Arc, OnceLock};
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
    /// import, which calls [`asset_read`]: the number the page keeps it by.
    pub instantiate: fn(module: u32) -> Result<u32, String>,
    /// The function `name` that `instance` exports: the number the page keeps it by.
    pub export: fn(instance: u32, name: &str) -> Result<u32, String>,
    /// Call export `export` of `instance` with `args` (each an `i32`; one it doesn't take is
    /// ignored): what it returned, and its memory's size then.
    pub call: fn(instance: u32, export: u32, args: [u32; 4]) -> Result<Called, String>,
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

/// What a call into a kernel gave: its `i32` result (0 for none), and its memory's size in bytes
/// once it returned.
#[derive(Clone, Copy, Debug)]
pub struct Called {
    pub result: u32,
    pub size: usize,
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
#[derive(Clone)]
pub(crate) struct Module(Arc<Kept>);

pub(crate) struct Kept(u32);

impl Drop for Kept {
    fn drop(&mut self) {
        if let Ok(p) = page() {
            (p.drop_module)(self.0);
        }
    }
}

impl KernelHost for Web {
    type Module = Module;
    type Sandbox = Sandbox;

    fn compile(bytes: &[u8], checked: bool) -> Result<Module> {
        if checked {
            bail!(
                "the web plays only std and music2's own packs until it has a time limit for other packs' code, and this module \
                 isn't one of them (WEB-4)"
            );
        }
        let id = (page()?.compile)(bytes).map_err(|e| anyhow!("{e}"))?;
        Ok(Module(Arc::new(Kept(id))))
    }

    /// None is: [`Web::compile`] refuses a module with the time checks.
    fn checked(_module: &Module) -> bool {
        false
    }

    /// No time limit: no module with the time checks runs here.
    fn instantiate(module: &Module, _limit: Duration) -> Result<Sandbox> {
        let page = page()?;
        let instance = (page.instantiate)(module.0.0).map_err(|e| anyhow!("instantiating: {e}"))?;
        let sandbox = Sandbox { page, instance, _module: module.clone(), assets: Assets::default(), sealed: None };
        if (page.size)(instance) > KERNEL_MEMORY {
            return Err(Fault::OutOfMemory.into());
        }
        Ok(sandbox)
    }
}

/// One sandbox: an instance the page made, its module kept while it lives.
pub(crate) struct Sandbox {
    page: &'static WebHost,
    instance: u32,
    _module: Module,
    assets: Assets,
    /// Its memory's size when it was sealed.
    sealed: Option<usize>,
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        (self.page.drop_instance)(self.instance);
    }
}

impl crate::host::Sandbox for Sandbox {
    type Export = u32;

    fn export(&mut self, name: &str, _call: Call) -> Result<u32> {
        // Its shape was checked from the module's bytes (ABI-3, `crate::abi`).
        (self.page.export)(self.instance, name).map_err(|e| anyhow!("{e}"))
    }

    #[inline]
    fn call(&mut self, f: &u32, args: [u32; 4]) -> Result<u32> {
        let assets: *mut Assets = &mut self.assets;
        LENT.set(Some(assets));
        let done = (self.page.call)(self.instance, *f, args);
        LENT.set(None);
        let failed = FAILED.take();
        match done {
            Ok(Called { result, size }) => match self.sealed {
                Some(sealed) if size != sealed => Err(Fault::OutOfMemory.into()),
                None if size > KERNEL_MEMORY => Err(Fault::OutOfMemory.into()),
                _ => Ok(result),
            },
            // The trap `m2.asset_read` made says why in the runtime's words; any other is the page's.
            Err(e) => Err(failed.unwrap_or_else(|| anyhow!("{e}"))),
        }
    }

    fn limit(&mut self, _limit: Duration) {}

    fn assets(&mut self) -> &mut Assets {
        &mut self.assets
    }

    /// Its size kept: a call after which it differs grew it. Its pages are the page's to touch.
    fn seal(&mut self) -> Result<()> {
        self.sealed = Some((self.page.size)(self.instance));
        Ok(())
    }

    fn size(&self) -> usize {
        (self.page.size)(self.instance)
    }

    #[inline]
    fn write(&mut self, at: usize, bytes: &[u8]) {
        (self.page.write)(self.instance, at, bytes);
    }

    #[inline]
    fn read(&self, at: usize, out: &mut [u8]) {
        (self.page.read)(self.instance, at, out);
    }
}
