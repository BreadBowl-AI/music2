// @m2/guitars' own picture (CARD-155): the string the moment it is plucked, from the bridge (left)
// to the nut (right), pulled up at the pick position, with a dot there to drag; a pickup, where a
// sound has one, as a guide line with a dot of its own; and under the string, faint, the first 16
// harmonics the pluck gives, each as tall as the pick position's comb lets it be (PACK-39), so the
// ones a pluck leaves out show as gaps. The kernel's tests hold the string to those gaps
// (`the_pick_position_leaves_out_its_harmonic`, kernels-src/src/tests.rs).

import { axis, view, type Moves, type Painter, type PictureDecl, type Shape } from "@m2/core";

/** A number in plain words: at most two places. */
const figures = (v: number) => String(Math.round(v * 100) / 100);

/** The harmonics drawn under the string. */
export const HARMONICS = 16;
/** How high the pluck pulls the string, and where the harmonics' bars stand and how tall they grow. */
const PULL = 0.6;
const FOOT = -0.95;
const TALL = 0.7;
/** A harmonic this far down (−30 dB) counts as left out. */
const GONE = 10 ** (-30 / 20);

/** The string (CARD-155): across, its length from the bridge (0) to the nut (1); up and down, its swing. */
export function stringPicture(): PictureDecl<"unit01", "bipolar"> {
  return view.picture({ x: axis.lin("unit01", 0, 1), y: axis.lin("bipolar", -1, 1) });
}

/** How much of harmonic `k` a pluck at `position` gives the string: |sin(π k position)|, the pick position's comb. */
export const combAt = (k: number, position: number) => Math.abs(Math.sin(Math.PI * k * position));

/** The first harmonic a pluck at `position` leaves out (under −30 dB), up to the 16th, or 0 for none. */
export function missing(position: number): number {
  for (let k = 2; k <= HARMONICS; k++) if (combAt(k, position) < GONE) return k;
  return 0;
}

/**
 * The names the string picture reads: the pick position, and the pickup when the sound has one. Plain
 * names, so one picture's code serves every sound (each names them the same); each is a share of the
 * string, 0 to 1, as the picture's x axis is.
 */
type StringNames = { position: string; pickup?: string };

/** A number among the values, or null when a cable or the code sets it. */
const num = (v: { readonly [k: string]: unknown }, k: string | undefined) => (k !== undefined && typeof v[k] === "number" ? (v[k] as number) : null);

/**
 * The string (CARD-155): the harmonics faint under it, the string pulled up at the pick position
 * (a straight line from the bridge up to the pluck and down to the nut), a dot there that moves
 * `position` across, and a pickup above 0 as a guide line with a dot (P) that moves it.
 */
export function string<D>(p: Painter<D, "unit01", "bipolar">, v: { readonly [k: string]: unknown }, names: StringNames): Shape[] {
  const at = num(v, names.position);
  if (at === null) throw new Error("its pick position is set by a cable or worked out by the code, so it can't be drawn");
  const position = Math.min(0.5, Math.max(0.02, at));
  const bars: number[] = [];
  for (let k = 1; k <= HARMONICS; k++) bars.push(k / (HARMONICS + 1), FOOT + TALL * combAt(k, position));
  const out: Shape[] = [p.bars(bars, { base: FOOT, tone: "faint" }), p.line([0, 0, position, PULL, 1, 0], { name: "string" })];
  const pickup = num(v, names.pickup);
  if (names.pickup !== undefined && pickup !== null && pickup > 0) {
    out.push(p.mark("x", pickup, "pickup"), p.handle(pickup, 0, { x: names.pickup, mark: "P" } as unknown as Moves<D, "unit01", "bipolar">));
  }
  out.push(p.handle(position, PULL, { x: names.position } as unknown as Moves<D, "unit01", "bipolar">));
  return out;
}

/** What `string` draws, in words. */
export function stringWords(v: { readonly [k: string]: unknown }, names: { position: string; pickup?: string }): string {
  const at = num(v, names.position);
  if (at === null) return "The string as it is plucked: its pick position is set by a cable or the code";
  const position = Math.min(0.5, Math.max(0.02, at));
  const k = missing(position);
  const gap = k === 0 ? "it keeps all its first 16 harmonics" : `its ${ordinal(k)} harmonic is missing`;
  const pickup = num(v, names.pickup);
  const pu = names.pickup === undefined ? "" : pickup === null ? ". Its pickup is set elsewhere" : pickup > 0 ? `. Its pickup is ${figures(pickup)} of the way from the bridge: drag P to move it` : ". It is heard at the bridge";
  return `Plucked ${figures(position)} of the way from the bridge: ${gap}. Drag the dot to move it${pu}`;
}

/** 2nd, 3rd, 5th, 11th. */
function ordinal(k: number): string {
  const teen = k % 100 >= 11 && k % 100 <= 13;
  const end = teen ? "th" : k % 10 === 1 ? "st" : k % 10 === 2 ? "nd" : k % 10 === 3 ? "rd" : "th";
  return `${k}${end}`;
}
