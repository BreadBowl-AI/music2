// The calls of @m2/keys (PACK-37), checked as the app's code editor checks songs: each sound bare, as
// + Track adds it, and with its values; the rotary as + Effect adds it. A line that should fail
// carries `@ts-expect-error`, so a type that stops refusing it fails the check too.

import { type Audio, type Events } from "@m2/core";
import { clav, epiano, organ, rotary } from "@m2/keys";

declare const x: Audio;
declare const notes: Events;

export const keys: Audio[] = [
  organ.vintage(notes),
  organ.vintage(notes, { d16: 8, d5: 8, d8: 8, d4: 0, percussion: 0.5, harmonic: "second", decay: "slow", vibrato: "V3", speed: 1 }),
  organ.custom(notes, { leak: 0, balance: -0.5, ramp: 2, spread: 1, drive: 0.3, level: -3, rotor: false }),
  // @ts-expect-error the rotary's drive is the organ's drive, one knob
  organ.custom(notes, { rotorDrive: 0.3 }),
  epiano.vintage(notes),
  epiano.reed(notes, { bark: 0.8, depth: 0.3 }),
  epiano.vintage(notes, { model: "reed", bell: 0.2, decay: 4, tone: 0.6, rate: 5 }),
  epiano.custom(notes, { velSens: 0.5, damper: 0.2, thump: 0, stereo: false, level: 2, voices: 8 }),
  clav.vintage(notes),
  clav.vintage(notes, { pickup: "out of phase", mute: 0.5, brightness: 0.9 }),
  clav.custom(notes, { decay: 2, thunk: 1, velSens: 0.4, level: -2 }),
  rotary(x),
  rotary(x, { speed: 1, balance: 0.3, drive: 0.4, ramp: 0.5, spread: 0.6 }),
  // @ts-expect-error an organ has no velocity knob: a key is on or off
  organ.vintage(notes, { velSens: 0.5 }),
  // @ts-expect-error the electric piano's models are tine and reed
  epiano.vintage(notes, { model: "piano" }),
  // @ts-expect-error a pickup is one of four
  clav.vintage(notes, { pickup: "middle" }),
  // @ts-expect-error the rotary takes a sound, not notes
  rotary(notes),
];
