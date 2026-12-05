# @m2/mallets

**In short**
- music2's mallet instruments, made by maths (no recordings), as a pack that ships with music2 and installs into your store when it starts.
- Nine sounds: Marimba, Xylophone, Vibraphone, Glockenspiel, Celesta, Tubular bells, Kalimba, Steel pan and Music box. And `mallets.custom` (Mallets), with every knob and the material a menu.
- Presets: Soft mallets and Hard mallets (Marimba), Motor off and Fast motor (Vibraphone), Soft mallets (Xylophone, Glockenspiel), No buzz (Kalimba).

```ts
import { mallets } from "@m2/mallets";

mallets.marimba(lane.notes("notes"), { hardness: 0.6 });
```

## How it works

A struck bar rings at a few frequencies at once, its **modes**, each fading at its own speed. This is
called modal synthesis (Logic's Sculpture and Pianoteq work this way). Every sound here plays one
voice of the pack's own kernel, `@m2/mallets:modal`, in `kernels/mallets.wasm`:

| Knob | What it does |
|---|---|
| `hardness` | How hard the mallet is. A soft mallet touches the bar for longer (up to 4 ms) and only reaches the low modes; a hard one (down to 0.06 ms) reaches the high ones and adds a click. Playing harder also makes the touch shorter, so velocity changes the tone, not just the level. |
| `position` | Where the bar is struck: 0 its usual place (a bar's middle, a tine's tip), 1 the far end. A mode that does not move at that spot (a node) goes quiet: a bar struck dead centre has no second mode. |
| `decay` | How long it rings, times the real instrument's. Low notes ring longer, as on the real one. |
| `brightness` | Tilts the upper modes up or down, up to 6 dB an octave. |
| `resonator` | The tube under a marimba's or vibraphone's bar: its note up to 12 dB louder. |
| `tremolo`, `rate` | The vibraphone's motor: discs in the tubes turn its note up and down. Every note of a song pulses together, as on the real one. |
| `damper` | Stops a note when its key is let go (0 lets it ring). The sustain pedal holds it. |
| `buzz` | A kalimba's rattle. |
| `variation` | Every hit is a little different, so a roll never sounds like a machine. The same song always plays the same. |

## Why these numbers

The mode ratios and decays are measured ones, from Thomas Rossing, *Science of Percussion
Instruments* (2000), and Neville Fletcher and Thomas Rossing, *The Physics of Musical Instruments*
(1998), rounded:

| Sound | Modes (times the note) | Why |
|---|---|---|
| Marimba | 1 : 4 : 10 : 17.6 : 27 | the bar is carved out underneath so its first three modes are tuned two octaves, then three octaves and a third apart |
| Xylophone | 1 : 3 : 6 : 10.2 : 14.8 | tuned to a twelfth; harder and shorter |
| Vibraphone | 1 : 4 : 10 : 17.6 : 27.4 | aluminium, tuned like the marimba; metal rings far longer than wood |
| Glockenspiel | 1 : 2.71 : 5.15 : 8.43 : 12.1 : 16.1 | a plain steel bar: its upper modes are not tuned, which makes it glassy |
| Celesta | 1 : 2.76 : 5.40 : 8.93 | steel plates over wooden boxes, struck by felt hammers: mostly its note |
| Tubular bells | 0.22 … 2 : 2.98 : 4 … | a tube's modes; the ear hears a note an octave below mode 4, so that is the note played |
| Kalimba | 1 : 5.4 : 13 | a tine held at one end: its modes are far apart |
| Steel pan | 1 : 2 : 3 : 4 : 5 : 6 | each note area is hammered so its modes are in tune with each other |
| Music box | 1 : 6.27 : 17.55 : 34.4 | a tiny tine of a steel comb, plucked by a pin |

- **Decay.** Mode k fades 60 dB in `decay × T × (261.6 Hz / its frequency)^α × its share`. Wood loses
  its high modes fastest (α 1: the same Q, about 110, at every mode); metals keep them longer (α 0.5
  to 0.7). The marimba's middle C rings about a second; the vibraphone's twelve.
- **The mallet.** A mallet's blow is a pulse of force shaped by Hertz's law of contact. Its spectrum
  is flat up to about 1 / its contact time, then falls 15 dB an octave. The kernel uses that smooth
  curve, not the pulse's exact shape, whose dips would silence one mode at one velocity and not the
  next.
- **The resonator.** Rossing measured that a tube makes the bar's note louder but gives up its
  energy faster, so the note's own fade is a little shorter (up to a fifth). It is heard longer all
  the same, being louder. A tube closed at its foot also sounds at three times its note, which a
  xylophone's second mode (tuned to 3) shares, so that one is louder too.
- **A chord.** Each new note starts its modes a pitch-set part of its period in, fading in over its
  mallet's touch, so a chord's notes struck together don't all start on one peak. A struck bar is a
  few pure tones, which a chord's notes line up now and then: a 4-note chord peaks about 11 dB above
  one note.
- **Loudness.** The nine sounds are matched in loudness (within 3 LU on the same phrase), so one can
  replace another in a mix. A short, dry marimba peaks higher for the same loudness than a bell that
  rings for ten seconds, so a marimba's note peaks near −11 dBFS and a bell's near −19.
- **The damper.** The Vibraphone and the Celesta fade a quarter of a second after a key is let go
  (`damper` 0.3), as a player half down on the pedal plays: a note written in a clip rings a little
  past its end instead of stopping dead.

The source of the kernel is `kernels-src/` (not part of the pack): `lib.rs` the voice, `materials.rs`
the tables, `tests.rs` its tests. The guide's page Sounds and effects says what each sound is for:
`m2 docs sounds` prints it.
