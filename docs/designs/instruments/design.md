# Instruments: the ones a serious studio has

| | |
|---|---|
| **Status** | Asked for by the owner on 2026-12-05: "create different instruments like guitars, like xylophones … everything that Logic Pro has that I don't. They should be in its own package, kind of like piano … go wild with it, and just use best practice." The owner gave the green light before bed and left the choices to us (they delegate sound and UI calls). |
| **Written** | 2026-12-05, from `main` at faed56ad |
| **Serves** | the instruments a DAW is expected to have. Gap #22 (the rest of the Sampler) and #49 (SFZ import) limit the recorded half, §5. |

**In short**
- music2 has synths, drums and one recorded piano. A studio like Logic also has **organs, electric pianos, mallets,
  guitars, basses, harps, orchestral strings, brass, woodwinds and world instruments**. This note adds them.
- Each family is **its own pack**, as the piano is. The core and std don't change.
- Two kinds, as Logic does it:
  - **Modelled** (made by maths, like Logic's Vintage B3, Vintage Electric Piano and Sculpture): `@m2/keys`,
    `@m2/mallets`, `@m2/guitars`. Small, so they **ship with music2**, beside `@m2/synths`. Every knob does what the
    real instrument does: drawbars, mallet hardness, pick position.
  - **Recorded** (samples, like Logic's Studio Strings and its sampler library): seven packs from free libraries
    whose recordings are **CC0** (anyone may use them for anything). They are hundreds of MB each, so they stay
    **outside the repo**, as `@m2/grand-piano` does, ready for the registry on R2 when the owner says so.
- Nothing here is published. The bundled packs merge into `main`; the recorded packs wait on the server as folders
  and `.tar.gz` files.

## 1. Why both kinds

| | Modelled | Recorded |
|---|---|---|
| Size | tens of KB of WebAssembly | 100 to 700 MB a pack |
| Sounds real for | plucked and struck things, tonewheel organs, electric pianos: physics that maths copies well | bowed and blown things (violins, horns, flutes): breath and bow noise maths copies badly |
| Expressive | every note is new; velocity changes the tone, not just the level | as good as its recordings; few velocity layers |
| Ships | with music2, works with no download | from the library (R2), later |

So: what maths does well is modelled and ships; what it does badly is recorded and waits for the library. Mallets
and a few keys are in both, as in Logic (its Sculpture and its sampled mallets).

## 2. The modelled packs (ship with music2)

Each follows the packs already built (`@m2/wavetable`, `@m2/synths`): one kernel a voice of the pack's own
([PACK-21](../../architecture.md#packs)), written in Rust in `kernels-src/`, built by `std/build.sh`; named sounds
with good defaults; a `.custom` sound with every knob; presets; a card face; tests written first.

### 2.1 `@m2/keys` — organ, electric piano, clavinet (PACK-37)

| Sound | What it is | The knobs that matter |
|---|---|---|
| **Organ** | A tonewheel organ (the Hammond B3 sound): 9 drawbars, each a sine at one pitch (16′ to 1′), the wheels' leakage, key click | 9 drawbars (0 to 8); percussion (on, 2nd or 3rd harmonic, fast or slow, soft); vibrato and chorus (V1 to C3); key click; drive |
| **Rotary** | The rotating speaker (Leslie) every organ goes through: a horn and a drum spinning at two speeds, speeding up and slowing down | slow or fast, the ramp, the horn and drum balance, drive. Also an effect on its own (category Modulation) |
| **Electric piano** | A struck tine or reed and its pickup (Rhodes, Wurlitzer): the strike, the tine's partials, the pickup's bark when played hard | model (tine, reed); bark; bell; decay; tremolo (stereo, rate, depth) |
| **Clavinet** | A string struck against a pad, through two pickups (the funk sound) | pickup (neck, bridge, both, out of phase); mute; brightness |

Presets: organ Jazz (88 8000 000), Gospel (88 8888 888), Rock (with drive and the fast rotor), Ballad; piano Classic,
Bark, Soft, Wurli, Suitcase; clav Funk, Muted.

### 2.2 `@m2/mallets` — struck bars, tubes and tines (PACK-38)

One **modal** voice: a struck object rings at a few frequencies (its modes), each fading at its own rate. A material
is a list of mode ratios and decays; a mallet is how long it touches (a soft mallet only reaches the low modes); a
resonator tube under a bar makes its first mode louder and longer.

| Sound | Modes | Extra |
|---|---|---|
| **Marimba** | wood bar tuned 1 : 4 : 10 | resonator; soft yarn mallets |
| **Xylophone** | wood bar tuned 1 : 3 : 6 | hard mallets; short |
| **Vibraphone** | aluminium bar 1 : 4 : 10 | motor tremolo; damper (sustain) |
| **Glockenspiel** | steel bar, untuned upper modes | very bright, long |
| **Celesta** | struck plate over a resonator box | soft and round |
| **Tubular bells** | a tube's modes, strike tone an octave down | very long |
| **Kalimba** | plucked tine 1 : 5.4 : 13 | buzz |
| **Steel pan** | a pan's note area: harmonic modes | |
| **Music box** | comb tines, high | short |

Knobs: material (the list), hardness, position (where the bar is hit), decay, resonator, tremolo, brightness.

### 2.3 `@m2/guitars` — plucked strings (PACK-39)

One **waveguide** voice (Karplus–Strong grown up): a delay line the length of the string, a loss filter, stiffness
(dispersion) for steel strings, a fractional delay for exact tuning, the pick position (a comb), the pluck (finger,
pick, slap), and the body's resonances. An electric has no body but a pickup position.

| Sound | | Sound | |
|---|---|---|---|
| **Acoustic guitar** | steel strings, a dreadnought body | **Bass guitar** | finger; **Pick bass**; **Slap bass** |
| **Nylon guitar** | classical, softer, warmer | **Upright bass** | plucked, woody |
| **Electric guitar** | clean, single-coil pickup | **Harp** | long, soft, no body knock |
| **Crunch guitar** | electric through drive | **Banjo** | bright, short, a drum head body |
| **12-string** | doubled courses an octave up | **Mandolin** | doubled courses, bright |
| **Ukulele** | nylon, small body | **Sitar** / **Koto** | sitar's buzzing bridge; koto's bright pluck |

Knobs: pluck (finger, pick, slap), pick position, brightness, decay, stiffness, body (the list), mute (palm mute),
pickup position, drive.

### 2.4 The rules each writes

PACK-37 to PACK-39 in the contract, one a pack, each saying its sounds, its kernel and what is tested; PACK-15 lists ten
bundled packs. Card pictures, if a pack draws its own, take CARD-145 to CARD-149 (keys), CARD-150 to CARD-154
(mallets), CARD-155 to CARD-159 (guitars). Category names, as Logic's library groups them: **Keys**, **Organ**,
**Mallets**, **Guitar**, **Bass**, **Strings**, **Brass**, **Woodwinds**, **Percussion**, **World**.

## 3. The recorded packs (for the library, outside the repo)

Made with what is already built: a generated SFZ for each instrument, `m2 pack import-sfz`, then by hand what the
import can't know (levels, release, voices). Samples as 16-bit WAV at 48 kHz to keep the size down; every pack
checked (`m2 pack check`), installed in a scratch store, played and rendered.

| Pack | Instruments | Source |
|---|---|---|
| `@m2/strings` | violins, violas, cellos (sections), solo violin, double bass: sustain, short and pizzicato; harp | VSCO 2 CE |
| `@m2/brass` | trumpet, French horn, trombone, tuba | VSCO 2 CE |
| `@m2/woodwinds` | flute, piccolo, oboe, clarinet, bassoon, tenor sax, recorders | VSCO 2 CE, VCSL |
| `@m2/orchestral-percussion` | timpani, glockenspiel, xylophone, marimba, vibraphone, tubular bells, gong, cymbals, triangle | VSCO 2 CE, VCSL |
| `@m2/classic-keys` | harpsichord, pipe organ, upright piano | VCSL, VSCO 2 CE |
| `@m2/world` | kalimba, mbira, balafon, dan tranh, harmonica, didgeridoo, ocarina, strumstick | VCSL |
| `@m2/acoustic-guitars` | Karoryfer's Black and Green guitars | Karoryfer (CC0) |

All three sources are CC0: VSCO 2 Community Edition and the Versilian Community Sample Library (Sam Gossner,
Versilian Studios), and Karoryfer Samples' Black and Green Guitars. Each pack's README credits them anyway.

## 4. What it costs the core

Nothing new. The modelled packs use the kernel ABI as the wavetable does; the recorded ones use std's Sampler and
SFZ import as the piano does. A tester's song plays them as it plays `@m2/synths`.

## 5. What this leaves (into gaps.md)

- Recorded instruments are decoded whole into memory (#22): a full orchestra open at once takes GBs. Each pack is cut
  to the articulations and layers that matter; streaming is still #22.
- No crossfades between velocity layers (#22), no legato between notes, no key switches: each articulation is its
  own instrument ("Violins (pizzicato)").
- A held sustained note ends when its recording does unless a loop was found for it.
- Strumming a chord (notes a few ms apart) is a note effect, not built here.
- Guitar amps and cabinets are `@m2/effects`' drive for now; a real amp is its own pack later.

## 6. How it is built

Five tracks at once, each in its own worktree: keys, mallets, guitars (each a bundled pack, tests first), and two for
the recorded packs (the orchestra from VSCO 2 CE; the rest from VCSL and Karoryfer). The bundled packs merge into one
branch, `instruments`, checked once with `ci/check.sh --pr` and the nightly suites, then landed. A demo song plays
every new instrument, rendered for the owner to hear.
