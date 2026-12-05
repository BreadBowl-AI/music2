// @m2/guitars: music2's plucked strings, modelled (PACK-39). `import { guitar } from "@m2/guitars"`.
//
// Every sound here is one engine, the pack's own `@m2/guitars:string` kernel (built from
// kernels-src/): a plucked string as a digital waveguide, a delay line the string's length round a
// loop that loses its highs first, tuned to the cent; the pluck (finger, pick or slap) and where it
// is plucked; the body's resonances (a dreadnought, a classical guitar, a small body, a banjo's head,
// a harp's soundboard, an upright bass) or, for an electric, a pickup; a second string in each
// course (a 12-string's octave, a mandolin's pair); a palm mute; a sitar's buzzing bridge and its
// sympathetic strings. No recording: every note is played new, and velocity changes its tone, not
// only its level. The electric guitars' drive is the pack's own amp, `@m2/guitars:amp`, run on the
// voices together, as a real amp hears a chord.
//
// Each named sound is that engine with a patch of plain numbers and a few knobs; `guitar.custom`
// has every knob. The kernel smooths its own knobs, so none here is `.smooth()`. `voices: 1` plays
// one note at a time, and a note that starts while the last is held is a hammer-on: the string
// rings on at the new note, unplucked.
//
// Every card's face (CARD-155) is the string, plucked, with a dot at the pick position to drag (and
// for an electric its pickup), its first harmonics faint under it: the ones the pluck leaves out
// show as gaps.

import { component, control, kernel, poly, port, setting, signature, type Audio, type Events, type Painter, type Params, type Played, type Value } from "@m2/core";
import { mono, type Voice } from "std/dsp";
import { string, stringPicture, stringWords } from "./pictures";

/** The menus' options, in the kernel's order (the pack's `m2pkg.toml`). */
export const PLUCKS = ["finger", "pick", "slap"] as const;
export const BODIES = ["none", "dreadnought", "classical", "small", "banjo", "harp", "upright"] as const;
export const COURSES = ["single", "octave", "unison"] as const;
const [FINGER, PICK, SLAP] = [0, 1, 2];
const [NONE, DREADNOUGHT, CLASSICAL, SMALL, BANJO, HARP, UPRIGHT] = [0, 1, 2, 3, 4, 5, 6];
const [OCTAVE, UNISON] = [1, 2];

/** One string for a note, with a patch of kernel inputs. The mod wheel adds a vibrato. */
function engine(n: Voice, patch: Record<string, Value>): Audio {
  return kernel("@m2/guitars:string", { pitch: n.pitch, gate: n.gate, velocity: n.velocity, wheel: n.modWheel, ...patch });
}

/** One note at a time (a hammer-on: the string rings on at the new note) when `voices` is 1, else one string per note. */
function play(notes: Events, voices: number, voice: (note: Voice) => Audio): Audio {
  return voices === 1 ? mono(notes, voice) : poly(notes, voice, { voices });
}

/** The amp, on the voices together: at drive 0 it plays them as they are. `level` is in dB. */
function amp(x: Audio, drive: Value, tone: Value, level: Value = 0): Audio {
  return kernel("@m2/guitars:amp", { in: x, drive, tone, level });
}

// Ranges the sounds share, so the same knob turns the same way everywhere.
const POSITION = (v: number) => control.frac(v).range(0.02, 0.5).label("pick position");
const BRIGHTNESS = (v: number) => control.frac(v).range(0, 1);
const DECAY = (s: number) => control.secs(s).range(0.2, 30).log();
const RELEASE = (s: number) => control.secs(s).range(0.005, 5).log();
const MUTE = (v: number) => control.frac(v).range(0, 1).label("palm mute");
const PICKUP = (v: number) => control.frac(v).range(0.02, 0.5);
const DRIVE = (db: number) => control.db(db).range(0, 48);
const VEL_SENS = (v: number) => control.frac(v).range(0, 1).label("vel sens");

/** The string picture's code (CARD-155), the same for every sound: its pick position, and an electric's pickup. */
const STRING = {
  draw: (v: Played, p: Painter<any, "unit01", "bipolar">) => string(p, v, { position: "position" }),
  words: (v: Played) => stringWords(v, { position: "position" }),
};
const ELECTRIC = {
  draw: (v: Played, p: Painter<any, "unit01", "bipolar">) => string(p, v, { position: "position", pickup: "pickup" }),
  words: (v: Played) => stringWords(v, { position: "position", pickup: "pickup" }),
};
/** The cards' groups: how it sounds, then how long it rings and how it answers velocity. */
const SOUND = ["position", "brightness", "mute"] as const;

export const guitar = {
  /** A steel-string acoustic, a dreadnought, picked: bright, full, ringing. */
  acoustic: component(
    {
      id: "guitar-acoustic",
      label: "Acoustic guitar",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { position: POSITION(0.16), brightness: BRIGHTNESS(0.5), mute: MUTE(0), decay: DECAY(5), velSens: VEL_SENS(0.6) },
      settings: { voices: setting.int(8) },
      output: port.audio(),
      editor: {
        category: "Guitar",
        description: "A steel-string acoustic guitar, picked: bright, full and ringing",
        views: { string: stringPicture() },
        face: ["string", "position", "brightness", "decay"],
        groups: { Sound: [...SOUND], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: PICK, body: DREADNOUGHT, stiffness: 0.08, position: p.position, brightness: p.brightness, mute: p.mute, decay: p.decay, vel_amount: p.velSens, level: -6.5 }),
      ),
    { string: STRING },
  ),

  /** A classical guitar, nylon strings played with the fingers: soft, round and warm. */
  nylon: component(
    {
      id: "guitar-nylon",
      label: "Nylon guitar",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { position: POSITION(0.2), brightness: BRIGHTNESS(0.45), mute: MUTE(0), decay: DECAY(3), velSens: VEL_SENS(0.65) },
      settings: { voices: setting.int(8) },
      output: port.audio(),
      editor: {
        category: "Guitar",
        description: "A classical guitar's nylon strings, played with the fingers: soft and warm",
        views: { string: stringPicture() },
        face: ["string", "position", "brightness", "decay"],
        groups: { Sound: [...SOUND], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: FINGER, body: CLASSICAL, position: p.position, brightness: p.brightness, mute: p.mute, decay: p.decay, vel_amount: p.velSens, level: -1 }),
      ),
    { string: STRING },
  ),

  /** A clean electric: a single-coil pickup, no body. */
  electric: component(
    {
      id: "guitar-electric",
      label: "Electric guitar",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { pickup: PICKUP(0.12), position: POSITION(0.18), brightness: BRIGHTNESS(0.5), mute: MUTE(0), decay: DECAY(5), velSens: VEL_SENS(0.6) },
      settings: { voices: setting.int(8) },
      output: port.audio(),
      editor: {
        category: "Guitar",
        description: "A clean electric guitar: its pickup near the bridge is bright, near the neck round",
        views: { string: stringPicture() },
        face: ["string", "pickup", "brightness", "mute"],
        groups: { Sound: ["pickup", ...SOUND], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: PICK, body: NONE, pickup: p.pickup, stiffness: 0.05, position: p.position, brightness: p.brightness, mute: p.mute, decay: p.decay, vel_amount: p.velSens, level: -2.5 }),
      ),
    { string: ELECTRIC },
  ),

  /** An electric through a driven amp: the rock rhythm sound. */
  crunch: component(
    {
      id: "guitar-crunch",
      label: "Crunch guitar",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: {
        pickup: PICKUP(0.08),
        position: POSITION(0.15),
        drive: DRIVE(20),
        tone: control.frac(0.5).range(0, 1).label("amp tone"),
        mute: MUTE(0),
        decay: DECAY(6),
        velSens: VEL_SENS(0.4),
      },
      settings: { voices: setting.int(8) },
      output: port.audio(),
      editor: {
        category: "Guitar",
        description: "An electric guitar through a driven amp: crunchy chords and riffs; palm mute for chugs",
        views: { string: stringPicture() },
        face: ["string", "drive", "tone", "mute"],
        groups: { Sound: ["pickup", "position", "mute"], Amp: ["drive", "tone"], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      amp(
        play(notes, p.voices, (n) =>
          engine(n, { pluck: PICK, body: NONE, pickup: p.pickup, stiffness: 0.05, position: p.position, brightness: 0.6, mute: p.mute, decay: p.decay, vel_amount: p.velSens, level: 0.5 }),
        ),
        p.drive,
        p.tone,
        // A driven amp packs a note's sound denser, so as loud a peak is louder to the ear.
        -2,
      ),
    { string: ELECTRIC },
  ),

  /** A 12-string: each course a string and its octave, struck a moment apart. */
  twelveString: component(
    {
      id: "guitar-12-string",
      label: "12-string guitar",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: {
        position: POSITION(0.16),
        brightness: BRIGHTNESS(0.55),
        mute: MUTE(0),
        strum: control.ms(6).range(0, 30).label("course strum"),
        decay: DECAY(5),
        velSens: VEL_SENS(0.6),
      },
      settings: { voices: setting.int(8) },
      output: port.audio(),
      editor: {
        category: "Guitar",
        description: "A 12-string guitar: each note with its octave above, shimmering",
        views: { string: stringPicture() },
        face: ["string", "position", "brightness", "strum"],
        groups: { Sound: [...SOUND, "strum"], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, {
          pluck: PICK,
          body: DREADNOUGHT,
          course: OCTAVE,
          detune: 2,
          strum: p.strum,
          stiffness: 0.08,
          position: p.position,
          brightness: p.brightness,
          mute: p.mute,
          decay: p.decay,
          vel_amount: p.velSens,
          level: -11,
        }),
      ),
    { string: STRING },
  ),

  /** An electric bass played with the fingers: round and deep. */
  bass: component(
    {
      id: "guitar-bass",
      label: "Bass guitar",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { pickup: PICKUP(0.15), position: POSITION(0.2), brightness: BRIGHTNESS(0.45), mute: MUTE(0), decay: DECAY(5), velSens: VEL_SENS(0.5) },
      settings: { voices: setting.int(4) },
      output: port.audio(),
      editor: {
        category: "Bass",
        description: "An electric bass played with the fingers: round, deep and warm",
        views: { string: stringPicture() },
        face: ["string", "pickup", "brightness", "mute"],
        groups: { Sound: ["pickup", ...SOUND], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: FINGER, body: NONE, pickup: p.pickup, stiffness: 0.2, position: p.position, brightness: p.brightness, mute: p.mute, decay: p.decay, vel_amount: p.velSens, level: -2 }),
      ),
    { string: ELECTRIC },
  ),

  /** An electric bass played with a pick: brighter, with a click on each note. */
  pickBass: component(
    {
      id: "guitar-pick-bass",
      label: "Pick bass",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { pickup: PICKUP(0.12), position: POSITION(0.15), brightness: BRIGHTNESS(0.55), mute: MUTE(0), decay: DECAY(4), velSens: VEL_SENS(0.5) },
      settings: { voices: setting.int(4) },
      output: port.audio(),
      editor: {
        category: "Bass",
        description: "An electric bass played with a pick: punchy, with a click on each note",
        views: { string: stringPicture() },
        face: ["string", "pickup", "brightness", "mute"],
        groups: { Sound: ["pickup", ...SOUND], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: PICK, body: NONE, pickup: p.pickup, stiffness: 0.2, position: p.position, brightness: p.brightness, mute: p.mute, decay: p.decay, vel_amount: p.velSens, level: -4 }),
      ),
    { string: ELECTRIC },
  ),

  /** A slapped bass: the thumb's thump and the string snapping on the frets. */
  slapBass: component(
    {
      id: "guitar-slap-bass",
      label: "Slap bass",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { pickup: PICKUP(0.1), position: POSITION(0.12), brightness: BRIGHTNESS(0.7), mute: MUTE(0), decay: DECAY(3), velSens: VEL_SENS(0.55) },
      settings: { voices: setting.int(4) },
      output: port.audio(),
      editor: {
        category: "Bass",
        description: "A slapped bass: the thumb's thump and the string snapping on the frets",
        views: { string: stringPicture() },
        face: ["string", "pickup", "brightness", "mute"],
        groups: { Sound: ["pickup", ...SOUND], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: SLAP, body: NONE, pickup: p.pickup, stiffness: 0.25, position: p.position, brightness: p.brightness, mute: p.mute, decay: p.decay, vel_amount: p.velSens, level: -3 }),
      ),
    { string: ELECTRIC },
  ),

  /** An upright (double) bass, plucked: woody, short and deep. */
  upright: component(
    {
      id: "guitar-upright-bass",
      label: "Upright bass",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { position: POSITION(0.25), brightness: BRIGHTNESS(0.25), mute: MUTE(0), decay: DECAY(2), velSens: VEL_SENS(0.6) },
      settings: { voices: setting.int(4) },
      output: port.audio(),
      editor: {
        category: "Bass",
        description: "An upright bass, plucked: woody, warm and short, for jazz walking lines",
        views: { string: stringPicture() },
        face: ["string", "position", "brightness", "decay"],
        groups: { Sound: [...SOUND], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: FINGER, body: UPRIGHT, stiffness: 0.05, position: p.position, brightness: p.brightness, mute: p.mute, decay: p.decay, vel_amount: p.velSens, level: 0 }),
      ),
    { string: STRING },
  ),

  /** A concert harp: soft plucks that ring on, long after each note. */
  harp: component(
    {
      id: "guitar-harp",
      label: "Harp",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { position: POSITION(0.3), brightness: BRIGHTNESS(0.5), decay: DECAY(4.5), release: RELEASE(0.8).label("ring after"), velSens: VEL_SENS(0.6) },
      settings: { voices: setting.int(16) },
      output: port.audio(),
      editor: {
        category: "Strings",
        description: "A concert harp: soft plucks that ring on after each note, for arpeggios and glissandos",
        views: { string: stringPicture() },
        face: ["string", "position", "brightness", "release"],
        groups: { Sound: ["position", "brightness"], Ring: ["decay", "release", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: FINGER, body: HARP, position: p.position, brightness: p.brightness, decay: p.decay, release: p.release, vel_amount: p.velSens, level: -1 }),
      ),
    { string: STRING },
  ),

  /** A five-string banjo: bright, twangy and short, its strings over a drum head. */
  banjo: component(
    {
      id: "guitar-banjo",
      label: "Banjo",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { position: POSITION(0.12), brightness: BRIGHTNESS(0.75), mute: MUTE(0), decay: DECAY(1.5), velSens: VEL_SENS(0.55) },
      settings: { voices: setting.int(8) },
      output: port.audio(),
      editor: {
        category: "World",
        description: "A banjo: bright, twangy and short, its strings over a drum head",
        views: { string: stringPicture() },
        face: ["string", "position", "brightness", "decay"],
        groups: { Sound: [...SOUND], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: PICK, body: BANJO, stiffness: 0.05, position: p.position, brightness: p.brightness, mute: p.mute, decay: p.decay, vel_amount: p.velSens, level: -7 }),
      ),
    { string: STRING },
  ),

  /** A mandolin: pairs of strings in unison, bright and quick. */
  mandolin: component(
    {
      id: "guitar-mandolin",
      label: "Mandolin",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: {
        position: POSITION(0.14),
        brightness: BRIGHTNESS(0.7),
        detune: control.scalar(3).range(0, 20).label("pair detune (cents)"),
        decay: DECAY(1.8),
        velSens: VEL_SENS(0.55),
      },
      settings: { voices: setting.int(8) },
      output: port.audio(),
      editor: {
        category: "World",
        description: "A mandolin: each note a pair of strings in unison, bright and quick, for tremolo picking",
        views: { string: stringPicture() },
        face: ["string", "position", "brightness", "detune"],
        groups: { Sound: ["position", "brightness", "detune"], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, {
          pluck: PICK,
          body: SMALL,
          course: UNISON,
          detune: p.detune,
          strum: 0.002,
          stiffness: 0.05,
          position: p.position,
          brightness: p.brightness,
          decay: p.decay,
          vel_amount: p.velSens,
          level: -9,
        }),
      ),
    { string: STRING },
  ),

  /** A ukulele: nylon strings on a small body, sweet and short. */
  ukulele: component(
    {
      id: "guitar-ukulele",
      label: "Ukulele",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { position: POSITION(0.22), brightness: BRIGHTNESS(0.45), mute: MUTE(0), decay: DECAY(2), velSens: VEL_SENS(0.6) },
      settings: { voices: setting.int(8) },
      output: port.audio(),
      editor: {
        category: "World",
        description: "A ukulele: nylon strings on a small body, sweet and short",
        views: { string: stringPicture() },
        face: ["string", "position", "brightness", "decay"],
        groups: { Sound: [...SOUND], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: FINGER, body: SMALL, position: p.position, brightness: p.brightness, mute: p.mute, decay: p.decay, vel_amount: p.velSens, level: -2.5 }),
      ),
    { string: STRING },
  ),

  /** A sitar: its curved bridge buzzes, and its sympathetic strings ring along. */
  sitar: component(
    {
      id: "guitar-sitar",
      label: "Sitar",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: {
        position: POSITION(0.14),
        buzz: control.frac(0.7).range(0, 1),
        sympathetic: control.frac(0.6).range(0, 1).label("sympathetic strings"),
        decay: DECAY(6),
        velSens: VEL_SENS(0.55),
      },
      settings: { voices: setting.int(6) },
      output: port.audio(),
      editor: {
        category: "World",
        description: "A sitar: its curved bridge buzzes, and its sympathetic strings shimmer along",
        views: { string: stringPicture() },
        face: ["string", "buzz", "sympathetic", "position"],
        groups: { Sound: ["position", "buzz", "sympathetic"], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: PICK, body: DREADNOUGHT, position: p.position, brightness: 0.55, buzz: p.buzz, sympathetic: p.sympathetic, decay: p.decay, vel_amount: p.velSens, level: -13 }),
      ),
    { string: STRING },
  ),

  /** A koto: silk strings plucked near the bridge with a pick: bright and clear. */
  koto: component(
    {
      id: "guitar-koto",
      label: "Koto",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: { position: POSITION(0.08), brightness: BRIGHTNESS(0.75), decay: DECAY(3), velSens: VEL_SENS(0.6) },
      settings: { voices: setting.int(8) },
      output: port.audio(),
      editor: {
        category: "World",
        description: "A koto: strings plucked near the bridge, bright and clear",
        views: { string: stringPicture() },
        face: ["string", "position", "brightness", "decay"],
        groups: { Sound: ["position", "brightness"], Ring: ["decay", "velSens"] },
      },
    },
    (notes: Events, p: Params): Audio =>
      play(notes, p.voices, (n) =>
        engine(n, { pluck: PICK, body: CLASSICAL, position: p.position, brightness: p.brightness, decay: p.decay, vel_amount: p.velSens, level: -8 }),
      ),
    { string: STRING },
  ),

  /** The whole string, every knob out: start here for a plucked sound of your own. */
  custom: component(
    {
      id: "guitar-custom",
      label: "Plucked string",
      signature: signature<(notes: Events) => Audio>(),
      inputs: { notes: port.notes() },
      controls: {
        // The pluck, where, how bright; the string's ring and stiffness.
        pluck: control.choice(PLUCKS, "pick"),
        position: POSITION(0.18),
        brightness: BRIGHTNESS(0.5),
        decay: DECAY(4),
        stiffness: control.frac(0).range(0, 1),
        mute: MUTE(0),
        release: RELEASE(0.12),
        // The body, or none: then the pickup, from the bridge (0: a piezo in the bridge), and the amp.
        body: control.choice(BODIES, "dreadnought"),
        pickup: control.frac(0).range(0, 0.5),
        drive: DRIVE(0),
        tone: control.frac(0.5).range(0, 1).label("amp tone"),
        // A second string in each course, its detune and how late it is plucked.
        course: control.choice(COURSES, "single"),
        detune: control.scalar(0).range(0, 50).label("detune (cents)"),
        strum: control.ms(4).range(0, 30).label("course strum"),
        // The sitar's bridge and its sympathetic strings.
        buzz: control.frac(0).range(0, 1),
        sympathetic: control.frac(0).range(0, 1).label("sympathetic strings"),
        velSens: VEL_SENS(0.6),
        // As loud as the Acoustic guitar, which it starts as.
        level: control.db(-6.5).range(-24, 12),
      },
      settings: { voices: setting.int(8) },
      output: port.audio(),
      // The + Track list (PKG-7) puts the ready-made sounds first, and this, with every knob, last.
      editor: {
        category: "Sound design",
        description: "The plucked string with every knob: pluck, body, pickup, courses, buzz and an amp",
        views: { string: stringPicture() },
        face: ["string", "pluck", "body", "position", "brightness", "decay"],
        groups: {
          Pluck: ["pluck", "position", "brightness", "velSens"],
          String: ["decay", "stiffness", "mute", "release"],
          Body: ["body", "pickup", "drive", "tone"],
          Course: ["course", "detune", "strum"],
          Sitar: ["buzz", "sympathetic"],
        },
      },
    },
    (notes: Events, p: Params): Audio =>
      amp(
        play(notes, p.voices, (n) =>
          engine(n, {
            pluck: p.pluck,
            position: p.position,
            brightness: p.brightness,
            decay: p.decay,
            stiffness: p.stiffness,
            body: p.body,
            pickup: p.pickup,
            mute: p.mute,
            course: p.course,
            detune: p.detune,
            strum: p.strum,
            buzz: p.buzz,
            sympathetic: p.sympathetic,
            release: p.release,
            vel_amount: p.velSens,
            level: p.level,
          }),
        ),
        p.drive,
        p.tone,
      ),
    { string: ELECTRIC },
  ),
};
