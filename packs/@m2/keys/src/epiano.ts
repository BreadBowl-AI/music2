// @m2/keys/epiano: the electric piano (PACK-37), a voice a note through its tremolo.
//
// Each note is a voice of the pack's own `@m2/keys:epiano` kernel: a hammer strikes a tine (model
// `tine`, a Rhodes) or a reed (`reed`, a Wurlitzer), and its pickup turns the swing into sound.
// Played softly it is round; played hard it barks, its pickup driven into harmonics. Velocity is
// the whole instrument: harder is louder, brighter and barkier. `bark` is how near the pickup sits,
// `bell` how loud the tine's bell rings. Each is tuned against recordings of the real one (a Rhodes
// Mark I, a Wurlitzer EP200 and 200A): how far each key swings, its bell, its decay, the hammer's
// knock. Then `@m2/keys:tremolo`, its amp's tremolo: a pan from side to side (a Suitcase's), or with
// `stereo` off, the level up and down (a Wurlitzer 200A's, which the reed plays, at its 6 Hz).
//
// `epiano.vintage` (a tine) and `epiano.reed` (a reed) have the knobs that matter; `epiano.custom`
// adds velocity's reach, the damper, its thump, the tremolo's stereo switch and the level.

import { component, control, kernel, poly, port, setting, signature, time, type Audio, type Events, type Params } from "@m2/core";
import { note, notePicture, noteWords } from "./pictures";

const SOUND = {
  model: control.choice(["tine", "reed"], "tine"),
  bark: control.frac(0.5).range(0, 1),
  bell: control.frac(0.5).range(0, 1),
  // The time a note takes to die away at middle C: longer low, shorter high. A Rhodes rings 19 s
  // (its recording's), a Wurlitzer a little over a third of that.
  decay: control.secs(19).range(0.5, 40).log(),
  // The amp's treble.
  tone: control.frac(0.5).range(0, 1),
  // The tremolo: how often it moves and how far (0 is none).
  rate: control.hz(4.5).range(1, 10).log().label("tremolo rate"),
  depth: control.frac(0).range(0, 1).label("tremolo depth"),
};

/** The piano's voices, then its tremolo. */
function play(notes: Events, p: Params, more: { velSens?: unknown; damper?: unknown; thump?: unknown; stereo?: unknown; level?: unknown }): Audio {
  const keys = poly(
    notes,
    (n) =>
      kernel("@m2/keys:epiano", {
        pitch: n.pitch,
        gate: n.gate,
        velocity: n.velocity,
        model: p.model,
        bark: p.bark,
        bell: p.bell,
        decay: p.decay,
        tone: p.tone,
        damper: more.damper as never,
        thump: more.thump as never,
        vel_amount: more.velSens as never,
        level: more.level as never,
      }),
    { voices: p.voices },
  );
  return kernel("@m2/keys:tremolo", { in: keys, rate: p.rate, depth: p.depth, stereo: more.stereo as never, playing: time.playing });
}

const NOTE = { note: { draw: (_v: any, p: any) => note(p), words: () => noteWords() } };

/**
 * A named electric piano: the tine's (a Rhodes) or the reed's (a Wurlitzer), as its model starts. The
 * reed's tremolo is a 200A's: the level up and down, 6 Hz by its service manual.
 */
function named(id: string, label: string, model: "tine" | "reed", description: string) {
  const reed = model === "reed";
  return component(
    {
      id,
      label,
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: {
        ...SOUND,
        model: control.choice(["tine", "reed"], model),
        ...(reed ? { rate: control.hz(6).range(1, 10).log().label("tremolo rate") } : {}),
      },
      settings: { voices: setting.int(16) },
      output: port.audio(),
      editor: {
        category: "Keys",
        description,
        views: { note: notePicture() },
        face: ["note", "model", "bark", "bell", "depth"],
        groups: { Sound: ["model", "bark", "bell", "decay", "tone"], Tremolo: ["rate", "depth"] },
      },
    },
    (notes: Events, p: Params): Audio => play(notes, p, reed ? { stereo: 0 } : {}),
    NOTE,
  );
}

export const epiano = {
  /** A vintage electric piano, a struck tine (a Rhodes Mark I): round when soft, barking when hard, with tremolo. */
  vintage: named("epiano", "Electric Piano", "tine", "A vintage electric piano, a struck tine (Rhodes): round when soft, barking when hard, with tremolo"),

  /**
   * The same piano starting as a struck reed (a Wurlitzer 200A): shorter, reedier, growling when hard,
   * its tremolo the 200A's. Its own sound, as a preset holds numbers only and can't pick the model
   * (FMT-22).
   */
  reed: named("epiano-reed", "Reed Piano", "reed", "A vintage electric piano, a struck reed (Wurlitzer): short and reedy, growling when hard"),

  /** The electric piano with every knob out. */
  custom: component(
    {
      id: "epiano-custom",
      label: "Electric Piano, every knob",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: {
        ...SOUND,
        // How much velocity changes it: at 0 every note plays as a hard one.
        velSens: control.frac(0.8).range(0, 1).label("vel sens"),
        // The damper: how fast a note stops when let go, and its thump.
        damper: control.secs(0.12).range(0.03, 1).log(),
        thump: control.frac(0.5).range(0, 1),
        stereo: control.bool(true),
        level: control.db(0).range(-24, 12),
      },
      settings: { voices: setting.int(16) },
      output: port.audio(),
      editor: {
        category: "Sound design",
        description: "The electric piano with every knob: velocity's reach, the damper and its thump, the tremolo's stereo",
        views: { note: notePicture() },
        face: ["note", "model", "bark", "bell", "depth"],
        groups: {
          Sound: ["model", "bark", "bell", "decay", "tone"],
          Tremolo: ["rate", "depth", "stereo"],
          Loudness: ["velSens", "damper", "thump", "level"],
        },
      },
    },
    (notes: Events, p: Params): Audio => play(notes, p, p),
    NOTE,
  ),
};
