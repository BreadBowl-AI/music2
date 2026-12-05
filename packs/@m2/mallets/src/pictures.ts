// @m2/mallets' picture (CARD-150, CARD-151): the modes of middle C as it is struck, worked out from
// the kernel's own sums at the song's rate (./materials), each a bar as loud as it starts and,
// darker over it, as loud as it still is half a second later; the mallet's reach as a faint line,
// with a dot on it that makes the mallet harder (up) or softer (down). Checked against a render of
// the kernel within 0.5 dB (CARD-153).

import { axis, knob, view, type Moves, type Painter, type PictureDecl, type Shape } from "@m2/core";
import { F0, NAMES, type Name, reach, strike, type Strike } from "./materials";

/** The axes: the ratio to the note, 0.25 to 64 on a log scale, and dB, −60 to 0. */
const LO = 0.25;
const HI = 64;
const FLOOR = -60;
/** Where the mallet's dot sits: where its reach is this far down. */
const DOT_DB = -20;

/** A number in plain words: at most two places. */
const figures = (v: number) => String(Math.round(v * 100) / 100);
const dbOf = (a: number, top: number) => Math.max(FLOOR, 20 * Math.log10(Math.max(1e-12, a / top)));

/** The modes picture's declaration (CARD-150). */
export function modesPicture(): PictureDecl<"scalar", "db"> {
  return view.picture({ x: axis.log("scalar", LO, HI), y: axis.lin("db", FLOOR, 0) });
}

/** The names the picture reads: the material (a control's name, or the material itself for a named sound) and each knob. */
export type ModeNames = { material: string | { fixed: Name }; hardness: string; position: string; decay: string; brightness: string; resonator?: string };

/** The strike `v` asks for, or why it can't be drawn. */
function strikeOf(v: { readonly [k: string]: unknown }, names: ModeNames): Strike {
  const num = (k: string | undefined, or: number) => {
    if (k === undefined) return or;
    const x = v[k];
    if (typeof x === "number") return x;
    throw new Error(`its ${k} is set by a cable or worked out by the code, so it can't be drawn`);
  };
  const material = typeof names.material === "string" ? v[names.material] : names.material.fixed;
  if (typeof material !== "string" || !(NAMES as readonly string[]).includes(material)) throw new Error("its material is set by a cable, so it can't be drawn");
  return {
    material: material as Name,
    hardness: num(names.hardness, 0.5),
    position: num(names.position, 0),
    decay: num(names.decay, 1),
    brightness: num(names.brightness, 0),
    resonator: num(names.resonator, 0),
  };
}

/**
 * The modes (CARD-150): each mode under the song's rate, a soft bar as loud as it starts and a main
 * one as loud as it is half a second later, the loudest at 0 dB; the mallet's reach (the faint line
 * `mallet`), and a dot where it is 20 dB down, marked H, that moves the hardness.
 */
export function modes<D>(p: Painter<D, "scalar", "db">, v: { readonly [k: string]: unknown }, names: ModeNames): Shape[] {
  const s = strikeOf(v, names);
  const { modes: heard, tau } = strike(s, p.rate);
  const shown = heard.filter((m) => m.start > 0 && m.ratio >= LO && m.ratio <= HI);
  const top = Math.max(1e-12, ...shown.map((m) => m.start));
  const reachLine: number[] = [];
  for (let i = 0; i <= 96; i++) {
    const x = LO * (HI / LO) ** (i / 96);
    reachLine.push(x, Math.max(FLOOR, 20 * Math.log10((1 + (F0 * x * tau) ** 4) ** -0.625)));
  }
  const dot = Math.min(HI, Math.max(LO, reach(DOT_DB, tau, F0)));
  return [
    p.line(reachLine, { tone: "faint", name: "mallet" }),
    p.bars(shown.flatMap((m) => [m.ratio, dbOf(m.start, top)]), { base: FLOOR, tone: "soft" }),
    p.bars(shown.flatMap((m) => [m.ratio, dbOf(m.later, top)]), { base: FLOOR, tone: "main" }),
    p.handle(dot, DOT_DB, { y: knob(names.hardness), wheel: names.hardness, mark: "H" } as unknown as Moves<D, "scalar", "db">),
  ];
}

/** What `modes` draws, in words (CARD-151). */
export function modesWords(v: { readonly [k: string]: unknown }, names: ModeNames, rate = 48000): string {
  let s: Strike;
  try {
    s = strikeOf(v, names);
  } catch (e) {
    return `The modes of middle C: ${(e as Error).message}`;
  }
  const heard = strike(s, rate).modes.filter((m) => m.start > 0);
  const loudest = [...heard].sort((a, b) => b.start - a.start).slice(0, 3).map((m) => figures(m.ratio));
  const list = loudest.length < 2 ? loudest.join("") : `${loudest.slice(0, -1).join(", ")} and ${loudest[loudest.length - 1]}`;
  const count = heard.length === 1 ? "1 mode" : `${heard.length} modes`;
  return `Middle C struck: ${count}, the loudest at ${list} times the note. The dark part of each is what still rings half a second later. Drag H up for a harder mallet`;
}
