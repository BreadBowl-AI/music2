# Instruments: the ones a serious studio has

| | |
|---|---|
| **Status** | Asked for by the owner on 2026-12-05: "create different instruments like guitars, like xylophones … everything that Logic Pro has that I don't. They should be in its own package, kind of like piano … go wild with it, and just use best practice." The owner gave the green light before bed and left the choices to us (they delegate sound and UI calls). Changed after the owner listened (§7): the mallets and guitars are recorded now, and the keys are tuned against recordings of the real instruments. |
| **Written** | 2026-12-05, from `main` at faed56ad |
| **Serves** | the instruments a DAW is expected to have. Gap #22 (the rest of the Sampler) and #49 (SFZ import) limit the recorded half, §5. |

**In short**
- music2 has synths, drums and one recorded piano. A studio like Logic also has **organs, electric pianos, mallets,
  guitars, basses, harps, orchestral strings, brass, woodwinds and world instruments**. This note adds them.
- Each family is **its own pack**, as the piano is. The core and std don't change.
- Two kinds, as Logic does it:
  - **Modelled** (made by maths, like Logic's Vintage B3 and Vintage Clav): `@m2/keys`, the organ, its rotary
    speaker, the electric pianos and the clavinet. Small, so it **ships with music2**, beside `@m2/synths`. Every
    knob does what the real instrument does: drawbars, bark, pickups. Each sound is tuned against recordings of the
    real instrument (§7).
  - **Recorded** (samples, like Logic's Studio Strings and its sampler library): everything acoustic, mallets and
    guitars too, from free libraries whose recordings are **CC0** or **CC-BY** (anyone may use them; CC-BY asks
    for a credit). They are hundreds of MB each, so they stay **outside the repo**, as `@m2/grand-piano` does,
    ready for the registry on R2 when the owner says so.
- Nothing here is published. The bundled packs merge into `main`; the recorded packs wait on the server as folders
  and `.tar.gz` files.

## 1. Why both kinds

| | Modelled | Recorded |
|---|---|---|
| Size | tens of KB of WebAssembly | 100 to 700 MB a pack |
| Sounds real for | tonewheel organs, electric pianos, clavinets: electric instruments of few parts, once tuned against recordings | acoustic instruments: a guitar's body, a marimba's bar and its room, a bow, a breath hold more than a short model copies |
| Expressive | every note is new; velocity changes the tone, not just the level | as good as its recordings; few velocity layers |
| Ships | with music2, works with no download | from the library (R2), later |

So: what maths does well is modelled and ships; what it does badly is recorded and waits for the library. This note
first put plucked and struck things on the modelled side; heard, they weren't good enough (§7).

## 2. The modelled pack (ships with music2)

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

### 2.2 Modelled mallets and guitars: dropped

The first round also built `@m2/mallets` (a modal voice: marimba, xylophone, vibraphone, glockenspiel, celesta,
tubular bells, kalimba, steel pan, music box; PACK-38) and `@m2/guitars` (a waveguide string and an amp: guitars,
basses, harp, banjo, mandolin, ukulele, sitar, koto; PACK-39). They passed their tests (pitch, decay, level), but the
owner heard them, and they didn't sound like the real instruments. They are taken out before they ship. Their code
stays in the history of branch `instruments` (at a1a3b892), for a synth like Logic's Sculpture one day. The
instruments come back recorded (§3).

### 2.3 The rules

PACK-37 in the contract says the keys' sounds, kernels and what is tested; PACK-15 lists eight bundled packs. The
keys' card pictures are CARD-145 to CARD-149. PACK-38, PACK-39 and CARD-150 to CARD-159 were the dropped packs': they
are withdrawn, and their numbers aren't used again. Category names, as Logic's library groups them: **Keys**,
**Organ**, **Mallets**, **Guitar**, **Bass**, **Strings**, **Brass**, **Woodwinds**, **Percussion**, **World**.

## 3. The recorded packs (for the library, outside the repo)

Made with what is already built: a generated SFZ for each instrument, `m2 pack import-sfz`, then by hand what the
import can't know (levels, release, voices). Samples as 16-bit WAV at 48 kHz to keep the size down; every pack
checked (`m2 pack check`), installed in a scratch store, played and rendered.

| Pack | Instruments | Source |
|---|---|---|
| `@m2/strings` | violins, violas, cellos (sections), solo violin, double bass: sustain, short and pizzicato; harp | VSCO 2 CE |
| `@m2/brass` | trumpet, French horn, trombone, tuba | VSCO 2 CE |
| `@m2/woodwinds` | flute, piccolo, oboe, clarinet, bassoon, tenor sax, recorders | VSCO 2 CE, VCSL |
| `@m2/orchestral-percussion` | timpani, the orchestra's drums and cymbals, gong, triangle | VSCO 2 CE, VCSL |
| `@m2/mallets` | marimba, xylophone, vibraphone, glockenspiel, tubular bells, celesta, steel pan | VSCO 2 CE or VCSL (the better of each), Neil Bickford's celesta (CC0), Jeff Learman's jSteelDrum (Unlicense) |
| `@m2/classic-keys` | harpsichord, pipe organ, upright piano | VCSL, VSCO 2 CE |
| `@m2/world` | kalimba, mbira, balafon, dan tranh, harmonica, didgeridoo, ocarina, strumstick, sitar | VCSL; the sitar from the Discord SFZ GM bank (CC0) |
| `@m2/hollow-body-guitars` | Karoryfer's Black and Green guitars | Karoryfer (CC0) |
| `@m2/guitars` | steel-string, nylon, electric and 12-string guitars, banjo, ukulele | Meta's steel and nylon guitars, FreePats (FSBS Clean, ukulele), ganjo (all CC0) |
| `@m2/basses` | bass guitar (a hollow-body, played with fingers), bright bass (a solid-body), pick bass, upright bass | Karoryfer Samples (CC0) |

All three sources are CC0: VSCO 2 Community Edition and the Versilian Community Sample Library (Sam Gossner,
Versilian Studios), and Karoryfer Samples' Black and Green Guitars. Each pack's README credits them anyway. The
second round's sources (§7) are CC0 or CC-BY; each pack's README names them and their licences.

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

## 7. The second round, after the owner listened

The owner heard the first round on a listening page and said the modelled instruments "don't sound very good". The
cause: each was checked by numbers (pitch, decay, level), never side by side with a recording of the real
instrument. So:

- **Mallets and guitars are recorded.** Free recordings (CC0 or public domain) for what VSCO 2 CE and VCSL don't
  have: steel-string, nylon and electric guitars, basses, banjo, ukulele, sitar, celesta, steel pan. The 12-string
  is the steel guitar doubled, as no recording was found. None could be found for a mandolin, a music box, a koto
  or a slap bass whose licence lets us share it (gaps.md). One of each instrument, in its family's pack (§3), so
  the browser never shows two marimbas.
- **The keys are tuned against recordings.** For each sound (the organ, the rotary, the two electric pianos, the
  clavinet): recordings of the real instrument at several notes and velocities. Measured on both: the partials over
  time, the attack, the noises (key click, thump, release), how velocity changes the tone, and for the rotary its
  speeds and how fast it changes. The model changes until they match. Tests keep the recording's numbers (not the
  recording) and how close the model must be.
- **The ears decide.** Each keys sound is rendered beside its recording, the same notes, for the owner to hear
  before it ships.
