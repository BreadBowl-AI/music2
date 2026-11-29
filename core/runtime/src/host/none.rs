//! No kernel host: a build with neither the `wasmtime` feature nor `web-host`. It runs no kernel:
//! every module is refused when it is loaded, in words. So the runtime builds with none of its
//! features.

use std::time::Duration;

use anyhow::{Result, bail};

use crate::abi::Call;
use crate::host::KernelHost;
use crate::sandbox::Assets;

pub(crate) struct NoHost;

/// No module: none is ever compiled.
#[derive(Clone)]
pub(crate) enum NoModule {}

/// No sandbox: none is ever made.
pub(crate) enum NoSandbox {}

/// No export: none is ever found.
#[derive(Clone)]
pub(crate) enum NoExport {}

impl KernelHost for NoHost {
    type Module = NoModule;
    type Sandbox = NoSandbox;
    type Share = ();

    fn compile(_bytes: &[u8], _checked: bool) -> Result<NoModule> {
        bail!(
            "this build of music2 has no kernel host, so it plays no kernels: build m2-runtime with its `wasmtime` feature, or on the web with `web-host`"
        )
    }

    fn checked(module: &NoModule) -> bool {
        match *module {}
    }

    fn instantiate(module: &NoModule, _limit: Duration, _share: Option<&mut ()>, _node: Option<u32>) -> Result<NoSandbox> {
        match *module {}
    }
}

impl crate::host::Sandbox for NoSandbox {
    type Export = NoExport;

    fn export(&mut self, _name: &str, _call: Call) -> Result<NoExport> {
        match *self {}
    }

    fn call(&mut self, _f: &NoExport, _args: [u32; 4]) -> Result<u32> {
        match *self {}
    }

    fn limit(&mut self, _limit: Duration) {
        match *self {}
    }

    fn assets<R>(&mut self, _f: impl FnOnce(&mut Assets) -> R) -> R {
        match *self {}
    }

    fn seal(&mut self) -> Result<()> {
        match *self {}
    }

    fn size(&self) -> usize {
        match *self {}
    }

    fn memory_id(&self) -> usize {
        match *self {}
    }

    fn write(&mut self, _at: usize, _bytes: &[u8]) {
        match *self {}
    }

    fn read(&self, _at: usize, _out: &mut [u8]) {
        match *self {}
    }
}
