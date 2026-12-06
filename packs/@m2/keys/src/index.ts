// @m2/keys: music2's vintage keyboards, modelled (PACK-37). Import them from here:
// `import { organ, rotary, epiano, clav } from "@m2/keys"`.
//
// - `organ`: a tonewheel organ through its rotary speaker, `organ.vintage`, and `organ.custom` with
//   every knob (./organ).
// - `rotary`: the rotating speaker as an effect on its own (./organ).
// - `epiano`: an electric piano with its tremolo: `epiano.vintage` (a tine), `epiano.reed` (a reed)
//   and `epiano.custom` (./epiano).
// - `clav`: a clavinet: `clav.vintage` and `clav.custom` (./clav).
//
// Each plays the pack's own kernels (`@m2/keys:organ`, `rotary`, `epiano`, `tremolo`, `clav`,
// built from kernels-src/). Nothing is recorded: each is made by maths from how the real one works.

export { clav } from "./clav";
export { epiano } from "./epiano";
export { organ, rotary } from "./organ";
