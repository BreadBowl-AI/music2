// @m2/keys/clav: the clavinet (PACK-37), a voice a note.
//
// Each note is a voice of the pack's own `@m2/keys:clav` kernel: a string struck by a hammer pad
// against its anvil, heard by two pickups. Harder is louder and brighter. `pickup` is which: the
// neck's is warm, the bridge's bright, both together full, and both out of phase thin and funky.
// `mute` damps the strings, for the short, choked funk sound. Let go, the tangent leaves the
// string, which drops three semitones as its yarn stops it, with a little thunk, as a D6's does.
//
// `clav.vintage` has the knobs that matter; `clav.custom` adds the decay, the thunk, velocity's
// reach and the level.

import { component, control, kernel, poly, port, setting, signature, type Audio, type Events, type Params } from "@m2/core";
import { note, notePicture, noteWords } from "./pictures";

const SOUND = {
  pickup: control.choice(["neck", "bridge", "both", "out of phase"], "both"),
  mute: control.frac(0).range(0, 1),
  brightness: control.frac(0.6).range(0, 1),
};

function play(notes: Events, p: Params, more: { decay?: unknown; thunk?: unknown; velSens?: unknown; level?: unknown }): Audio {
  return poly(
    notes,
    (n) =>
      kernel("@m2/keys:clav", {
        pitch: n.pitch,
        gate: n.gate,
        velocity: n.velocity,
        pickup: p.pickup,
        mute: p.mute,
        brightness: p.brightness,
        decay: more.decay as never,
        thunk: more.thunk as never,
        vel_amount: more.velSens as never,
        level: more.level as never,
      }),
    { voices: p.voices },
  );
}

const NOTE = { note: { draw: (_v: any, p: any) => note(p), words: () => noteWords() } };

export const clav = {
  /** A vintage clavinet: a struck string and two pickups, the funk keyboard. */
  vintage: component(
    {
      id: "clav",
      label: "Clavinet",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: SOUND,
      settings: { voices: setting.int(12) },
      output: port.audio(),
      editor: {
        category: "Keys",
        description: "A vintage clavinet: a struck string through two pickups, bright and funky; mute it for the choked sound",
        views: { note: notePicture() },
        face: ["note", "pickup", "mute", "brightness"],
      },
    },
    (notes: Events, p: Params): Audio => play(notes, p, {}),
    NOTE,
  ),

  /** The clavinet with every knob out. */
  custom: component(
    {
      id: "clav-custom",
      label: "Clavinet, every knob",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: {
        ...SOUND,
        // How long a note rings at middle C, held, unmuted: a D6's open string rings long (25 s).
        decay: control.secs(25).range(0.3, 40).log(),
        thunk: control.frac(0.5).range(0, 1),
        velSens: control.frac(0.8).range(0, 1).label("vel sens"),
        level: control.db(0).range(-24, 12),
      },
      settings: { voices: setting.int(12) },
      output: port.audio(),
      editor: {
        category: "Sound design",
        description: "The clavinet with every knob: its decay, the key-off thunk, velocity's reach",
        views: { note: notePicture() },
        face: ["note", "pickup", "mute", "brightness"],
        groups: { Sound: ["pickup", "mute", "brightness", "decay"], Loudness: ["thunk", "velSens", "level"] },
      },
    },
    (notes: Events, p: Params): Audio => play(notes, p, p),
    NOTE,
  ),
};
