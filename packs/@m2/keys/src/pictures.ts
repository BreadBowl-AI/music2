// @m2/keys' own pictures (CARD-145, CARD-146): the organ's nine drawbars to drag, and one note of the
// electric piano or the clavinet as it really sounds, measured by music2 (`p.hit`, CARD-80).

import { axis, view, type Painter, type PictureDecl, type Shape, type Tone } from "@m2/core";

// ---------------------------------------------------------------- drawbars

/** The drawbars' controls, 16′ to 1′, and each one's footage as an organist says it. */
export const DRAWBARS = ["d16", "d5", "d8", "d4", "d3", "d2", "d1_6", "d1_3", "d1"] as const;
export const FOOTAGES = ["16′", "5⅓′", "8′", "4′", "2⅔′", "2′", "1⅗′", "1⅓′", "1′"] as const;
/**
 * Each drawbar's tone, as the B3 colours them: the two that sound below the note (16′ and 5⅓′) are
 * brown, soft; the octaves of the note (8′, 4′, 2′, 1′) white, main; the others (2⅔′, 1⅗′, 1⅓′)
 * black, faint.
 */
const TONES: readonly Tone[] = ["soft", "soft", "main", "main", "faint", "main", "faint", "faint", "main"];

/** Where the footages' words go, under the bars. */
const UNDER = -0.7;

/** The drawbars (CARD-145): nine bars across a bare axis, each 0 to 8 up, with room under for their names. */
export function drawbarsPicture(): PictureDecl<"scalar", "scalar"> {
  return view.picture({ x: axis.lin("scalar", 0.4, 9.6, { bare: true }), y: axis.lin("scalar", -1.2, 8) });
}

type Drawbar = (typeof DRAWBARS)[number];

/** A drawbar's setting, 0 to 8, or null when a cable or the code sets it. */
function bar(v: { readonly [k: string]: unknown }, name: Drawbar): number | null {
  const x = v[name];
  return typeof x === "number" ? Math.min(8, Math.max(0, x)) : null;
}

/**
 * The drawbars' shapes (CARD-145): each a bar as high as it is pulled out, in its tone, its footage
 * under it, and a dot at its top that moves it up and down. While the percussion is on the 1′ is
 * drawn hollow: the organ takes its contact for the percussion, so it is silent.
 */
export function drawbars<D>(p: Painter<D, "scalar", "scalar">, v: { readonly [k: string]: unknown }, percussion: string): Shape[] {
  const out: Shape[] = [];
  const perc = v[percussion];
  const quiet = typeof perc === "number" && perc > 0;
  DRAWBARS.forEach((name, i) => {
    const x = i + 1;
    const y = bar(v, name);
    if (y !== null && y > 0) out.push(p.bars([x, y], { tone: TONES[i] }));
    out.push(p.label(x, UNDER, FOOTAGES[i]));
    out.push(p.handle(x, y, { y: name as never, ...(quiet && name === "d1" ? { off: true } : {}) }));
  });
  return out;
}

/** The registration as an organist reads it: 88 8000 000. */
export function registration(v: { readonly [k: string]: unknown }): string {
  const n = DRAWBARS.map((name) => {
    const y = bar(v, name);
    return y === null ? "?" : String(Math.round(y));
  });
  return `${n.slice(0, 2).join("")} ${n.slice(2, 6).join("")} ${n.slice(6).join("")}`;
}

/** What `drawbars` draws, in words. */
export function drawbarsWords(v: { readonly [k: string]: unknown }, percussion: string): string {
  const perc = v[percussion];
  const quiet = typeof perc === "number" && perc > 0 ? " The 1′ is silent while the percussion is on." : "";
  return `Drawbars ${registration(v)}: drag one up or down to pull it out or push it in.${quiet}`;
}

// ---------------------------------------------------------------- one note

/** The note a picture plays: middle C. */
export const NOTE = 60;
/** The most a note's picture shows up and down: a note at its defaults peaks near a third of it. */
const NOTE_RANGE = 0.8;
/** How long a note's picture holds it. */
const HELD = 1;

/** One note (CARD-146): its sound across, a second of it, as a waveform. */
export function notePicture(): PictureDecl<"seconds", "bipolar"> {
  return view.picture({ x: axis.time(HELD), y: axis.lin("bipolar", -NOTE_RANGE, NOTE_RANGE) });
}

/** One note's shapes (CARD-146): middle C held a second, measured, and a place over it a click plays. */
export function note(p: Painter<any, "seconds", "bipolar">): Shape[] {
  return [p.hit({ note: NOTE, seconds: HELD }), p.play([0, -NOTE_RANGE, HELD, NOTE_RANGE], { note: NOTE })];
}

/** What `note` draws, in words. */
export const noteWords = () => "Middle C as this sound plays it, held a second. Click it to hear it";
