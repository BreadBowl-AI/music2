// @m2/mallets' materials and the sums of its kernel, `@m2/mallets:modal`, that its picture draws
// (CARD-150): the same tables and the same sums as kernels-src/src/materials.rs and lib.rs, so the
// picture is what the voice plays (CARD-153 checks it against a render).

/** Where a mode is loud along the object: a bar free at both ends, a tube (the same, struck at its end), a tine held at one end, a steel pan's note. */
export type Shape = "bar" | "tube" | "tine" | "pan";

/** A mode: its ratio to the note, its level in dB, its share of the material's decay. */
export type Mode = readonly [ratio: number, db: number, share: number];

/** A material: its modes, its shape, its decay at middle C (seconds) and how it falls with frequency. */
export type Material = { readonly modes: readonly Mode[]; readonly shape: Shape; readonly t60: number; readonly alpha: number };

/** The materials, in the order of the kernel's `material` menu. */
export const NAMES = ["marimba", "xylophone", "vibraphone", "glockenspiel", "celesta", "tubular bells", "kalimba", "steel pan", "music box"] as const;
export type Name = (typeof NAMES)[number];

/** Each material's modes, as kernels-src/src/materials.rs has them (the sources and the reasons are there). */
export const MATERIALS: Readonly<Record<Name, Material>> = {
  marimba: { modes: [[1, 0, 1], [4, -6, 0.6], [10, -12, 0.45], [17.6, -20, 0.35], [27, -28, 0.3]], shape: "bar", t60: 0.93, alpha: 1 },
  xylophone: { modes: [[1, 0, 1], [3, -4, 0.7], [6, -10, 0.5], [10.2, -16, 0.4], [14.8, -22, 0.35]], shape: "bar", t60: 1.2, alpha: 1 },
  vibraphone: { modes: [[1, 0, 1], [4, -8, 0.35], [10, -16, 0.2], [17.6, -24, 0.15], [27.4, -30, 0.12]], shape: "bar", t60: 12, alpha: 0.7 },
  glockenspiel: { modes: [[1, 0, 1], [2.71, -3, 0.6], [5.15, -8, 0.45], [8.43, -14, 0.35], [12.1, -20, 0.3], [16.1, -26, 0.25]], shape: "bar", t60: 6, alpha: 0.5 },
  celesta: { modes: [[1, 0, 1], [2.76, -14, 0.4], [5.4, -22, 0.3], [8.93, -30, 0.25]], shape: "bar", t60: 3, alpha: 0.6 },
  "tubular bells": {
    modes: [[0.2239, -36, 1], [0.617, -24, 1], [1.209, -12, 0.9], [2, 0, 1], [2.976, -2, 0.85], [4, -4, 0.7], [5.17, -8, 0.6], [6.45, -13, 0.5], [7.8, -18, 0.45], [9.25, -24, 0.4]],
    shape: "tube",
    t60: 20,
    alpha: 0.6,
  },
  kalimba: { modes: [[1, 0, 1], [5.4, -10, 0.25], [13, -20, 0.15]], shape: "tine", t60: 2.5, alpha: 0.6 },
  "steel pan": { modes: [[1, 0, 1], [2, -3, 0.8], [3, -9, 0.6], [4, -15, 0.5], [5, -21, 0.4], [6, -27, 0.35]], shape: "pan", t60: 1.6, alpha: 0.5 },
  "music box": { modes: [[1, 0, 1], [6.27, -8, 0.3], [17.55, -16, 0.2], [34.39, -24, 0.15]], shape: "tine", t60: 3, alpha: 0.7 },
};

// The kernel's constants (lib.rs).
/** Middle C, in Hz. */
export const F0 = 261.62558;
const SOFTEST = 0.004;
const HARDEST = 0.00006;
const SHORTEST = 0.00004;
const LONGEST = 0.012;
const CONTACT_VELOCITY = -0.5;
const TUBE = 3;
const TUBE_SHORTER = 0.2;
const TUBE_Q = 25;
const TUBE_THIRD = 0.5;
const TILT = 4;
const NYQUIST = 0.45;
const TOP = 20000;

const clamp = (x: number, lo: number, hi: number) => Math.min(hi, Math.max(lo, x));

/** The mode at the note: the loudest (0 dB). */
export const noteMode = (m: Material) => Math.max(0, m.modes.findIndex((x) => x[1] === 0));

/** A mallet's contact time, in seconds, for `hardness` and `velocity`. */
export function contact(hardness: number, velocity: number): number {
  const t = SOFTEST * (HARDEST / SOFTEST) ** clamp(hardness, 0, 1);
  return clamp(t * (Math.max(velocity, 1e-3) / 0.8) ** CONTACT_VELOCITY, SHORTEST, LONGEST);
}

/** How hard a mallet whose contact lasts `tau` strikes a mode at `f` Hz: `(1 + (f tau)^4)^-0.625`. */
export function mallet(f: number, tau: number): number {
  return (1 + (f * tau) ** 4) ** -0.625;
}

/** The ratio to the note at which a mallet of contact `tau` is `db` down, at the note `f`. */
export function reach(db: number, tau: number, f: number): number {
  return ((10 ** (-db / 20 / 0.625) - 1) ** 0.25) / (tau * f);
}

/** What a resonator tuned to the note's mode adds to a mode at `ratio` times it, at 1. */
export function tube(ratio: number): number {
  const peak = (x: number) => 1 / (1 + (TUBE_Q * (x - 1)) ** 2);
  return peak(ratio) + TUBE_THIRD * peak(ratio / 3);
}

/** `β L` of a free bar's first modes and of a tine's (held at one end). */
const FREE = [4.7300407, 7.8532046, 10.9956078, 14.1371655, 17.2787596];
const HELD = [1.8751041, 4.6940911, 7.8547574, 10.9955407, 14.1371684];

/** How loud mode `k` (at `ratio`) of a shape is struck at `position`, from −1 to 1. */
export function shape(s: Shape, k: number, ratio: number, position: number): number {
  const p = clamp(position, 0, 1);
  if (s === "bar" || s === "tube") {
    const x = s === "bar" ? 0.5 - 0.5 * p : 0.5 * p;
    const b = FREE[k] ?? ((2 * k + 3) * Math.PI) / 2;
    const sg = (Math.cosh(b) - Math.cos(b)) / (Math.sinh(b) - Math.sin(b));
    return 0.5 * (Math.cosh(b * x) + Math.cos(b * x) - sg * (Math.sinh(b * x) + Math.sin(b * x)));
  }
  if (s === "tine") {
    const x = 1 - 0.8 * p;
    const b = HELD[k] ?? ((2 * k + 1) * Math.PI) / 2;
    const sg = (Math.cosh(b) + Math.cos(b)) / (Math.sinh(b) + Math.sin(b));
    return 0.5 * (Math.cosh(b * x) - Math.cos(b * x) - sg * (Math.sinh(b * x) - Math.sin(b * x)));
  }
  const n = Math.max(1, Math.round(ratio));
  return n % 2 === 1 ? Math.cos((n * Math.PI * p) / 2) : Math.sin((n * Math.PI * p) / 2);
}

/** Mode `k`'s fall to −60 dB, in seconds, at `f` Hz. */
export function t60(m: Material, k: number, f: number, decay: number, resonator: number): number {
  const [ratio, , share] = m.modes[k];
  const t = clamp(decay * m.t60 * (F0 / Math.max(f, 1)) ** m.alpha * share, 0.005, 60);
  return t * (1 - TUBE_SHORTER * resonator * tube(ratio / m.modes[noteMode(m)][0]));
}

/** A mode's gain for its frequency at the rate `sr`: 1, falling to 0 over the tenth below the highest a mode may be. */
export function belowNyquist(f: number, sr: number): number {
  const top = Math.min(NYQUIST * sr, TOP);
  return clamp((top - f) / (0.1 * top), 0, 1);
}

/** What a picture draws a strike from: the material and the knobs that shape it. */
export type Strike = { material: Name; hardness: number; position: number; decay: number; brightness: number; resonator: number };

/** A mode as middle C struck at velocity 0.8, with no variation, plays it: its ratio, its level as it starts and half a second later (as amplitudes), and its fall. */
export type Heard = { ratio: number; start: number; later: number; t60: number };

/** Middle C struck at velocity 0.8 with no variation, at the rate `sr`: each mode the kernel plays, and the mallet's contact. */
export function strike(s: Strike, sr: number): { modes: Heard[]; tau: number } {
  const m = MATERIALS[s.material];
  const tau = contact(s.hardness, 0.8);
  const note = m.modes[noteMode(m)][0];
  const res = clamp(s.resonator, 0, 1);
  const modes = m.modes.map(([ratio, db], k): Heard => {
    const f = F0 * ratio;
    const g =
      10 ** (db / 20) *
      Math.abs(shape(m.shape, k, ratio, s.position)) *
      Math.min(TILT, (ratio / note) ** clamp(s.brightness, -1, 1)) *
      mallet(f, tau) *
      (1 + res * TUBE * tube(ratio / note)) *
      belowNyquist(f, sr);
    const t = t60(m, k, f, clamp(s.decay, 0.1, 4), res);
    return { ratio, start: g, later: g * 10 ** (-3 * (0.5 / t)), t60: t };
  });
  return { modes, tau };
}
