// @m2/keys/organ: the tonewheel organ (PACK-37), through its rotary speaker.
//
// The organ is the pack's own `@m2/keys:organ` kernel: one tone generator, as a Hammond B3 is, that
// takes the lane's notes itself (not a voice a note), so a chord's keys share its wheels and its
// percussion knows when another key is held. Its sound goes on through `@m2/keys:rotary`, the
// rotating speaker every organ of the kind plays through; the mod wheel switches it fast, as the
// `speed` menu does. An organ has no velocity: a key is on or off.
//
// `organ.vintage` has the knobs an organist reaches for: the nine drawbars (a picture to drag,
// CARD-145), the percussion, the vibrato and chorus, the key click, the drive and the rotor's speed.
// `organ.custom` adds the rest: the wheels' leakage, the rotary's balance, ramp and mics, the level,
// and the setting `rotor` (off plays it dry).
//
// `drive` is how hard the organ drives the rotary's tube amp, the Leslie's, where a rock organ's grit
// comes from (on a B3, its expression pedal and the Leslie's volume set it): the amp is before the
// rotors, so its grit turns with them. Played dry (`rotor: false`), it drives the organ's own preamp.

import { component, control, kernel, port, setting, signature, time, type Audio, type AudioKind, type Events, type Params } from "@m2/core";
import { DRAWBARS, drawbars, drawbarsPicture, drawbarsWords, FOOTAGES } from "./pictures";

/** A drawbar, 0 to 8, labelled by its footage. */
const BAR = (v: number, i: number) => control.scalar(v).range(0, 8).label(FOOTAGES[i]);
/** The jazz organist's 88 8000 000. */
const BARS = { d16: BAR(8, 0), d5: BAR(8, 1), d8: BAR(8, 2), d4: BAR(0, 3), d3: BAR(0, 4), d2: BAR(0, 5), d1_6: BAR(0, 6), d1_3: BAR(0, 7), d1: BAR(0, 8) };
/** The organ's own controls. */
const ORGAN = {
  ...BARS,
  // The percussion: a ping of the 2nd or 3rd harmonic as a key goes down with no other held. Its
  // level is a knob (0 off, 0.5 a B3's soft, 1 its normal), so a preset can set it.
  percussion: control.frac(1).range(0, 1),
  harmonic: control.choice(["second", "third"], "third"),
  decay: control.choice(["fast", "slow"], "fast"),
  // The scanner: vibrato V1 to V3, or chorus C1 to C3 (the vibrato mixed with the sound).
  vibrato: control.choice(["off", "V1", "V2", "V3", "C1", "C2", "C3"], "C3"),
  click: control.frac(0.5).range(0, 1).label("key click"),
  // How hard the organ drives its rotary's tube amp: 0 an organ played at its usual level (a real
  // Leslie's own little grit), 1 driven hard.
  drive: control.frac(0).range(0, 1),
  // The rotary speaker's speed: 0 slow (chorale), 1 fast (tremolo). A knob, so a preset can set it
  // and a lane can move it; the mod wheel switches it fast too.
  speed: control.frac(0).range(0, 1).label("rotor speed"),
};
const DRAWBAR_NAMES = [...DRAWBARS];

/** The organ's sound, through the rotary unless `rotor` is false: `drive` drives the rotary's tube amp,
 * or played dry, the organ's own preamp. */
function play(notes: Events, p: Params, rotor: boolean, rest: { leak?: unknown; balance?: unknown; ramp?: unknown; spread?: unknown; level?: unknown }): Audio {
  const wheels = kernel<AudioKind>("@m2/keys:organ", {
    notes,
    d16: p.d16,
    d5: p.d5,
    d8: p.d8,
    d4: p.d4,
    d3: p.d3,
    d2: p.d2,
    d1_6: p.d1_6,
    d1_3: p.d1_3,
    d1: p.d1,
    percussion: p.percussion,
    harmonic: p.harmonic,
    decay: p.decay,
    vibrato: p.vibrato,
    click: p.click,
    leak: rest.leak as never,
    drive: rotor ? 0 : p.drive,
    level: rest.level as never,
    playing: time.playing,
  });
  if (!rotor) return wheels;
  return kernel("@m2/keys:rotary", {
    in: wheels,
    speed: p.speed,
    wheel: wheels.port("wheel"),
    balance: rest.balance as never,
    ramp: rest.ramp as never,
    drive: p.drive,
    spread: rest.spread as never,
    playing: time.playing,
  });
}

/** The drawbars' picture's code: its percussion switch hollows the 1′. */
const DRAWN = {
  drawbars: { draw: (v: any, p: any) => drawbars(p, v, "percussion"), words: (v: any) => drawbarsWords(v, "percussion") },
};

export const organ = {
  /** A tonewheel organ through its rotary speaker: drawbars, percussion, vibrato and chorus, the rotor's speed. */
  vintage: component(
    {
      id: "organ",
      label: "Organ",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: ORGAN,
      output: port.audio(),
      editor: {
        category: "Organ",
        description: "A tonewheel organ through its rotary speaker: nine drawbars, percussion, vibrato and chorus. No velocity, as the real one",
        views: { drawbars: drawbarsPicture() },
        face: ["drawbars", "percussion", "vibrato", "speed", "drive"],
        groups: {
          Drawbars: DRAWBAR_NAMES,
          Percussion: ["percussion", "harmonic", "decay"],
          Sound: ["vibrato", "click", "drive", "speed"],
        },
      },
    },
    (notes: Events, p: Params): Audio => play(notes, p, true, {}),
    DRAWN,
  ),

  /** The organ with every knob out: its wheels' leakage, the rotary's balance, ramp and mics, the level. */
  custom: component(
    {
      id: "organ-custom",
      label: "Organ, every knob",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: {
        ...ORGAN,
        // A little of each held wheel's neighbours, as a real tone generator leaks.
        leak: control.frac(0.3).range(0, 1),
        // The rotary: horn (1) or drum (−1) alone, or both (0); how slowly the rotors change speed
        // (1 is a real one's); how far apart its two mics are.
        balance: control.bipolar(0).range(-1, 1),
        ramp: control.scalar(1).range(0.25, 4).log(),
        spread: control.frac(0.9).range(0, 1).label("mic spread"),
        level: control.db(0).range(-24, 12),
      },
      // Off, the organ plays dry, with no rotary.
      settings: { rotor: setting.bool(true) },
      output: port.audio(),
      editor: {
        category: "Sound design",
        description: "The tonewheel organ and its rotary speaker with every knob: leakage, the rotors' balance, ramp and mics",
        views: { drawbars: drawbarsPicture() },
        face: ["drawbars", "percussion", "vibrato", "speed", "drive"],
        groups: {
          Drawbars: DRAWBAR_NAMES,
          Percussion: ["percussion", "harmonic", "decay"],
          Sound: ["vibrato", "click", "leak", "drive", "level"],
          Rotary: ["speed", "balance", "ramp", "spread"],
        },
      },
    },
    (notes: Events, p: Params): Audio => play(notes, p, p.rotor !== false, p),
    DRAWN,
  ),
};

/**
 * The rotary speaker as an effect on its own (PACK-37): its tube amp (`drive`), then split at 800 Hz, a
 * horn and a drum turning, slow (chorale) or fast (tremolo), heard by two mics. Put it after anything:
 * an organ, a guitar, a voice.
 */
export const rotary = component(
  {
    id: "rotary",
    label: "Rotary",
    signature: signature<(x: Audio) => Audio>(),
    inputs: { in: port.audio() },
    controls: {
      // 0 slow (chorale), 1 fast (tremolo).
      speed: control.frac(0).range(0, 1),
      balance: control.bipolar(0).range(-1, 1),
      // How hard its tube amp is driven: 0 an organ at its usual level, 1 hard.
      drive: control.frac(0).range(0, 1),
      ramp: control.scalar(1).range(0.25, 4).log(),
      spread: control.frac(0.9).range(0, 1).label("mic spread"),
    },
    output: port.audio(),
    editor: {
      category: "Modulation",
      description: "A rotating speaker: a horn and a drum spinning slow or fast, the organ's swirl",
      face: ["speed", "balance", "drive"],
    },
  },
  (x: Audio, { speed, balance, drive, ramp, spread }: Params) =>
    kernel("@m2/keys:rotary", { in: x, speed, balance, drive, ramp, spread, playing: time.playing }),
);
