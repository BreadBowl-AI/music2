// The calls of @m2/guitars (PACK-39), checked as the app's code editor checks songs: each sound bare,
// as + Track adds it, and with its values; Plucked string's menus by name; and the string picture
// (CARD-155), whose dots move a control of the string's length, a share from 0 to 1. A line that
// should fail carries `@ts-expect-error`, so a type that stops refusing it fails the check too.

import { component, ms, port, type Audio, type Events } from "@m2/core";
import { guitar } from "@m2/guitars";
import { string, stringPicture } from "../../../../packs/@m2/guitars/src/pictures";

declare const notes: Events;

export const plucked: Audio[] = [
  guitar.acoustic(notes),
  guitar.acoustic(notes, { position: 0.1, brightness: 0.8, decay: 6, voices: 6 }),
  guitar.nylon(notes, { mute: 0.3 }),
  guitar.electric(notes, { pickup: 0.25 }),
  guitar.crunch(notes, { drive: 24, tone: 0.3, mute: 0.5 }),
  guitar.twelveString(notes, { strum: ms(8) }),
  guitar.bass(notes, { pickup: 0.08, mute: 0.6, voices: 1 }),
  guitar.pickBass(notes),
  guitar.slapBass(notes, { brightness: 0.9 }),
  guitar.upright(notes, { decay: 1.5 }),
  guitar.harp(notes, { release: 3 }),
  guitar.banjo(notes),
  guitar.mandolin(notes, { detune: 5 }),
  guitar.ukulele(notes),
  guitar.sitar(notes, { buzz: 1, sympathetic: 0.8 }),
  guitar.koto(notes, { position: 0.05 }),
  guitar.custom(notes, { pluck: "slap", body: "none", pickup: 0.1, course: "octave", drive: 12 }),
  // @ts-expect-error a body is one of its menu's: dreadnought, classical, small, banjo, harp, upright or none
  guitar.custom(notes, { body: "piano" }),
  // @ts-expect-error the acoustic has no pickup: an electric has
  guitar.acoustic(notes, { pickup: 0.2 }),
  // @ts-expect-error a guitar plays notes, not a sound
  guitar.acoustic(0.5),
];

// The string is drawn along its length, a share from 0 to 1: its dot moves a control in that unit.
export const pictured = [
  component(
    {
      id: "a-string",
      inputs: { notes: port.notes() },
      output: port.audio(),
      controls: {},
      editor: { views: { string: stringPicture() } },
    },
    (n: Events) => guitar.acoustic(n),
    { string: { draw: (v, p) => string(p, v, { position: "position" }), words: () => "" } },
  ),
];
