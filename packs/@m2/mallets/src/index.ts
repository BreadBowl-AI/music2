// @m2/mallets: struck bars, tubes and tines, made by maths (PACK-38). `import { mallets } from "@m2/mallets"`.
//
// - `mallets.marimba`, `.xylophone`, `.vibraphone`, `.glockenspiel`, `.celesta`, `.tubularBells`,
//   `.kalimba`, `.steelPan` and `.musicBox`: the named sounds, each a material with good knobs.
// - `mallets.custom`: the whole voice, every knob out and the material a menu: start here for a
//   sound of your own.
//
// One engine, the pack's own `@m2/mallets:modal` kernel (built from kernels-src/): modal synthesis.
// A struck object rings at a few frequencies, its modes, each fading at its own rate; a material is
// the list of them (a marimba's bar is tuned 1 : 4 : 10). The mallet (`hardness`) reaches the low
// modes, and the higher ones the harder it is and the harder it is played; where it strikes
// (`position`) quiets a mode with a node there. `resonator` is the tube under a marimba's or a
// vibraphone's bar, which makes its note louder; its motor (`tremolo`, `rate`) turns the tubes up and
// down, a vibraphone's pulse. `damper` stops a note when its key is let go (the sustain pedal holds
// it). Every hit is a little different (`variation`), and the same song plays the same bits.
//
// Each sound plays a voice a note, up to `voices`, the quietest let go first when they run out (a
// mallet's notes ring on after their keys). Each card's face (CARD-150 to CARD-152) shows its modes:
// which ring and for how long, and how far the mallet reaches.

import { component, control, kernel, poly, port, setting, signature, time, type Audio, type Events, type Painter, type Params, type Played, type Value } from "@m2/core";
import { type Voice } from "std/dsp";
import { NAMES, type Name } from "./materials";
import { modes, modesPicture, modesWords, type ModeNames } from "./pictures";

/** The voice for a note, with a patch of kernel inputs (see `@m2/mallets:modal` in the pack's `m2pkg.toml`). */
function engine(n: Voice, patch: Record<string, Value>): Audio {
  return kernel("@m2/mallets:modal", { pitch: n.pitch, gate: n.gate, velocity: n.velocity, clock: time.seconds, ...patch });
}

/** A voice a note; when they run out, the quietest gives its voice up first. */
function play(notes: Events, voices: number, voice: (note: Voice) => Audio): Audio {
  return poly(notes, voice, { voices, steal: "quietest" });
}

/** The material's place in the kernel's menu. */
const at = (m: Name) => NAMES.indexOf(m);

// The knobs every sound has, so the same knob turns the same way everywhere.
const HARDNESS = (v: number) => control.frac(v).range(0, 1);
const POSITION = (v: number) => control.frac(v).range(0, 1);
/** How long it rings, as a share of the material's own: 1 is the real instrument. */
const DECAY = (v: number) => control.scalar(v).range(0.1, 4).log();
const BRIGHTNESS = control.bipolar(0).range(-1, 1);
const RESONATOR = (v: number) => control.frac(v).range(0, 1);
const DAMPER = (v: number) => control.frac(v).range(0, 1);
const VARIATION = control.frac(0.5).range(0, 1);
const VEL_SENS = control.frac(0.6).range(0, 1).label("vel sens");
const LEVEL = control.db(0).range(-24, 12);

// The groups of a card (CARD-152).
const MALLET = ["hardness", "position", "variation"] as const;
const LOUDNESS = ["velSens", "level"] as const;

/** The mallet's knobs, with a sound's own defaults. */
const mallet = (hardness: number, position: number) => ({ hardness: HARDNESS(hardness), position: POSITION(position), variation: VARIATION });
/** How it rings, the same on every sound. */
const RINGS = { decay: DECAY(1), brightness: BRIGHTNESS };
const LOUD = { velSens: VEL_SENS, level: LEVEL };
const VOICES = { voices: setting.int(24) };

/** The names the modes picture reads, for a sound of one material (with its resonator, when it has one). */
const named = (material: Name, resonator?: string): ModeNames => ({
  material: { fixed: material },
  hardness: "hardness",
  position: "position",
  decay: "decay",
  brightness: "brightness",
  resonator,
});

/** The body of a named sound of `material`: each knob it has, and 0 (or the kernel's own) for each it hasn't. */
function body(material: Name) {
  return (notes: Events, p: Params): Audio =>
    play(notes, p.voices, (n) =>
      engine(n, {
        material: at(material),
        hardness: p.hardness,
        position: p.position,
        decay: p.decay,
        brightness: p.brightness,
        variation: p.variation,
        resonator: p.resonator ?? 0,
        tremolo: p.tremolo ?? 0,
        rate: p.rate ?? 5,
        damper: p.damper ?? 0,
        buzz: p.buzz ?? 0,
        vel_amount: p.velSens,
        level: p.level,
      }),
    );
}

/** The modes picture's code (CARD-150, CARD-151). */
function picture(names: ModeNames) {
  return {
    modes: {
      draw: (v: Played, p: Painter<any, "scalar", "db">) => modes(p, v, names),
      words: (v: Played, h: { readonly rate: number }) => modesWords(v, names, h.rate),
    },
  };
}

/** What every sound's descriptor shares: it plays notes, and its picture is its modes. */
const SHARED = { signature: signature<(notes: Events) => Audio>(), inputs: { notes: port.notes() }, output: port.audio() };
const VIEWS = { modes: modesPicture() };

export const mallets = {
  /** Rosewood bars over tubes, soft yarn mallets: warm and round, a second of ring. */
  marimba: component(
    {
      id: "marimba",
      label: "Marimba",
      ...SHARED,
      controls: { ...mallet(0.4, 0.2), ...RINGS, resonator: RESONATOR(1), ...LOUD },
      settings: VOICES,
      editor: {
        category: "Mallets",
        description: "Wooden bars over tubes, played with soft mallets: warm and round",
        views: VIEWS,
        face: ["modes", "hardness", "position", "decay", "resonator"],
        groups: { Mallet: MALLET, Sound: ["decay", "brightness", "resonator"], Loudness: LOUDNESS },
      },
    },
    body("marimba"),
    picture(named("marimba", "resonator")),
  ),

  /** Hard mallets on wooden bars: bright, dry and short. */
  xylophone: component(
    {
      id: "xylophone",
      label: "Xylophone",
      ...SHARED,
      controls: { ...mallet(0.7, 0.2), ...RINGS, resonator: RESONATOR(1), ...LOUD },
      settings: VOICES,
      editor: {
        category: "Mallets",
        description: "Wooden bars and hard mallets: bright, dry and short",
        views: VIEWS,
        face: ["modes", "hardness", "position", "decay", "resonator"],
        groups: { Mallet: MALLET, Sound: ["decay", "brightness", "resonator"], Loudness: LOUDNESS },
      },
    },
    body("xylophone"),
    picture(named("xylophone", "resonator")),
  ),

  /** Aluminium bars that ring for seconds, a motor's pulse, and a damper the pedal lifts. */
  vibraphone: component(
    {
      id: "vibraphone",
      label: "Vibraphone",
      ...SHARED,
      controls: {
        ...mallet(0.45, 0.25),
        ...RINGS,
        resonator: RESONATOR(1),
        // The motor: how far its discs close the tubes, and how fast they turn.
        tremolo: control.frac(0.5).range(0, 1),
        rate: control.hz(4.5).range(0.5, 12).log(),
        damper: DAMPER(0.3),
        ...LOUD,
      },
      settings: VOICES,
      editor: {
        category: "Mallets",
        description: "Metal bars that ring and pulse, fading soon after a key is let go: hold the pedal to let them ring",
        views: VIEWS,
        face: ["modes", "hardness", "position", "decay", "tremolo", "rate", "damper"],
        groups: { Mallet: MALLET, Sound: ["decay", "brightness", "resonator"], Motor: ["tremolo", "rate", "damper"], Loudness: LOUDNESS },
      },
    },
    body("vibraphone"),
    picture(named("vibraphone", "resonator")),
  ),

  /** Small steel bars and brass mallets: very bright, and long. */
  glockenspiel: component(
    {
      id: "glockenspiel",
      label: "Glockenspiel",
      ...SHARED,
      controls: { ...mallet(0.75, 0.25), ...RINGS, damper: DAMPER(0), ...LOUD },
      settings: VOICES,
      editor: {
        category: "Mallets",
        description: "Small steel bars and hard mallets: bright, glassy and long",
        views: VIEWS,
        face: ["modes", "hardness", "position", "decay", "damper"],
        groups: { Mallet: MALLET, Sound: ["decay", "brightness"], Damper: ["damper"], Loudness: LOUDNESS },
      },
    },
    body("glockenspiel"),
    picture(named("glockenspiel")),
  ),

  /** Steel plates over wooden boxes, felt hammers from a keyboard: soft and round. */
  celesta: component(
    {
      id: "celesta",
      label: "Celesta",
      ...SHARED,
      controls: { ...mallet(0.3, 0.15), ...RINGS, resonator: RESONATOR(1), damper: DAMPER(0.3), ...LOUD },
      settings: VOICES,
      editor: {
        category: "Mallets",
        description: "Steel plates struck by felt hammers: soft, round and sweet, fading soon after a key is let go",
        views: VIEWS,
        face: ["modes", "hardness", "position", "decay", "resonator", "damper"],
        groups: { Mallet: MALLET, Sound: ["decay", "brightness", "resonator"], Damper: ["damper"], Loudness: LOUDNESS },
      },
    },
    body("celesta"),
    picture(named("celesta", "resonator")),
  ),

  /** Long brass tubes: church-like bells that ring for a long time. */
  tubularBells: component(
    {
      id: "tubular-bells",
      label: "Tubular bells",
      ...SHARED,
      controls: { ...mallet(0.6, 0.1), ...RINGS, damper: DAMPER(0), ...LOUD },
      settings: VOICES,
      editor: {
        category: "Mallets",
        description: "Long metal tubes struck at the top: bells that ring for a long time",
        views: VIEWS,
        face: ["modes", "hardness", "position", "decay", "damper"],
        groups: { Mallet: MALLET, Sound: ["decay", "brightness"], Damper: ["damper"], Loudness: LOUDNESS },
      },
    },
    body("tubular bells"),
    picture(named("tubular bells")),
  ),

  /** Steel tines plucked by a thumb, with a little rattle. */
  kalimba: component(
    {
      id: "kalimba",
      label: "Kalimba",
      ...SHARED,
      controls: { ...mallet(0.25, 0.05), ...RINGS, buzz: control.frac(0.3).range(0, 1), ...LOUD },
      settings: VOICES,
      editor: {
        category: "Mallets",
        description: "Metal tines plucked by thumbs, with a little buzz",
        views: VIEWS,
        face: ["modes", "hardness", "position", "decay", "buzz"],
        groups: { Mallet: MALLET, Sound: ["decay", "brightness", "buzz"], Loudness: LOUDNESS },
      },
    },
    body("kalimba"),
    picture(named("kalimba")),
  ),

  /** A steel pan's notes, played with rubber sticks: sweet and singing. */
  steelPan: component(
    {
      id: "steel-pan",
      label: "Steel pan",
      ...SHARED,
      controls: { ...mallet(0.4, 0.25), ...RINGS, ...LOUD },
      settings: VOICES,
      editor: {
        category: "Mallets",
        description: "A steel drum's notes, played with rubber sticks: sweet and singing",
        views: VIEWS,
        face: ["modes", "hardness", "position", "decay"],
        groups: { Mallet: MALLET, Sound: ["decay", "brightness"], Loudness: LOUDNESS },
      },
    },
    body("steel pan"),
    picture(named("steel pan")),
  ),

  /** A music box's comb of steel tines, plucked by pins: high, bright and short. */
  musicBox: component(
    {
      id: "music-box",
      label: "Music box",
      ...SHARED,
      controls: { ...mallet(0.85, 0.05), ...RINGS, ...LOUD },
      settings: VOICES,
      editor: {
        category: "Mallets",
        description: "A comb of tiny metal tines plucked by pins: high, bright and short",
        views: VIEWS,
        face: ["modes", "hardness", "position", "decay"],
        groups: { Mallet: MALLET, Sound: ["decay", "brightness"], Loudness: LOUDNESS },
      },
    },
    body("music box"),
    picture(named("music box")),
  ),

  /** The whole voice, every knob out and the material a menu: start here for a sound of your own. */
  custom: component(
    {
      id: "mallets-custom",
      label: "Mallets",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: {
        material: control.choice(NAMES, "marimba"),
        hardness: HARDNESS(0.5),
        position: POSITION(0.1),
        variation: VARIATION,
        decay: DECAY(1),
        brightness: BRIGHTNESS,
        resonator: RESONATOR(0),
        buzz: control.frac(0).range(0, 1),
        tremolo: control.frac(0).range(0, 1),
        rate: control.hz(5).range(0.5, 12).log(),
        damper: DAMPER(0),
        velSens: VEL_SENS,
        level: LEVEL,
      },
      settings: { voices: setting.int(24) },
      output: port.audio(),
      // The + Track list (PKG-7) puts the ready-made sounds first, and this, with every knob, last.
      editor: {
        category: "Sound design",
        description: "Struck bars, tubes and tines with every knob: the material, the mallet, the resonator and its motor",
        views: { modes: modesPicture() },
        face: ["modes", "material", "hardness", "position", "decay"],
        groups: {
          Mallet: MALLET,
          Sound: ["material", "decay", "brightness", "resonator", "buzz"],
          Motor: ["tremolo", "rate", "damper"],
          Loudness: LOUDNESS,
        },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, {
          material: p.material,
          hardness: p.hardness,
          position: p.position,
          decay: p.decay,
          brightness: p.brightness,
          variation: p.variation,
          resonator: p.resonator,
          tremolo: p.tremolo,
          rate: p.rate,
          damper: p.damper,
          buzz: p.buzz,
          vel_amount: p.velSens,
          level: p.level,
        }),
      ),
    picture({ material: "material", hardness: "hardness", position: "position", decay: "decay", brightness: "brightness", resonator: "resonator" }),
  ),
};
