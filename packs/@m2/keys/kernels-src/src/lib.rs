//! The kernels of the pack `@m2/keys`, its own sound code (PACK-21, PACK-37): a tonewheel organ
//! (`organ`), its rotating speaker (`rotary`), an electric piano's voice (`epiano`) and its tremolo
//! (`tremolo`), and a clavinet's voice (`clav`), each called by the pack's id,
//! `kernel("@m2/keys:organ", …)`. Port order must match the pack's `m2pkg.toml`. Written with std's
//! kit and blocks (`m2_kernel`, `m2_dsp`), built with std's kernels by `std/build.sh` into
//! `packs/@m2/keys/kernels/keys.wasm` (ABI-10). This folder is no part of the pack (PACK-20): only
//! the module built from it is.
//!
//! Each is modelled, made by maths from how the real instrument works, with no recording. The organ
//! is one tone generator that takes the lane's notes itself (ABI-8), as a tonewheel organ is one
//! machine all its keys share; the piano and the clavinet are one voice a note. Each reads times
//! when a note starts or on its own control clock (never the host's blocks), and ends in exact
//! silence.

use m2_kernel::abi;

abi!();

mod clav;
mod epiano;
mod organ;
mod ring;
mod rotary;
mod tremolo;

pub use clav::Clav;
pub use epiano::Epiano;
pub use organ::Organ;
pub use rotary::Rotary;
pub use tremolo::Tremolo;

#[cfg(test)]
mod tests;
