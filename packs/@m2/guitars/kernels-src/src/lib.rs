//! The kernels of the pack `@m2/guitars`, its own sound code (PACK-21, PACK-39): the plucked
//! string's voice (`string`) and the electric guitars' amp (`amp`), each called by the pack's id,
//! `kernel("@m2/guitars:string", …)`. Port order must match the pack's `m2pkg.toml`. Written with
//! std's kit and blocks (`m2_kernel`, `m2_dsp`), built with std's kernels by `std/build.sh` into
//! `packs/@m2/guitars/kernels/guitars.wasm` (ABI-10). This folder is no part of the pack (PACK-20):
//! only the module built from it is.
//!
//! The string is one kernel a voice: a whole instrument in one place costs far less than the same
//! sound built from small kernels. It smooths its own continuous controls, reads them on its own
//! control clock (never the host's blocks), and ends in exact silence.

use m2_kernel::abi;

abi!();

mod amp;
mod body;
mod waveguide;

pub use amp::Amp;
pub use waveguide::*;

#[cfg(test)]
mod tests;
