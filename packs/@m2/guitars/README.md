# @m2/guitars

**In short**
- music2's plucked strings, as a pack that ships with music2 and installs into your store when it starts.
- Guitars: Acoustic, Nylon, Electric, Crunch (through an amp) and 12-string. Basses: Bass guitar, Pick bass, Slap bass and Upright bass. A Harp. From around the world: Banjo, Mandolin, Ukulele, Sitar and Koto.
- `guitar.custom` (Plucked string) has every knob. Presets: Bright and Dark (Acoustic guitar), Neck and Bridge (Electric guitar), Muted (Bass guitar).

```ts
import { guitar } from "@m2/guitars";
```

No recordings: every sound is a string worked out as it plays, a model of the real thing (a
digital waveguide, as in Logic's Sculpture or Pianoteq). So every note is new, velocity changes
its tone as well as its level, and a bend moves the string, not a recording.

How it works, in short (the kernel's source, `kernels-src/`, says it in full):

| Part | What it is | Why this way |
|---|---|---|
| The string | A delay line the length of the string, round a loop (Karplus–Strong, grown up as Jaffe and Smith did) | A plucked string is a wave going back and forth: a loop is its physics, cheap and real |
| Tuning | An allpass for the part of a sample the length doesn't fill, worked out at the note's own frequency | In tune within a hundredth of a cent at every note and rate (a plain fractional delay goes flat on high notes) |
| Ring | A loss filter that loses the highs first; `decay` is how long middle C rings, a low note longer | As a real string: the bright attack mellows, the bass rings on |
| Stiffness | Eight allpasses that make a stiff string's upper partials sharp | Steel and bass strings are a little bell-like |
| Pluck | A short pulse (finger wide and soft, pick narrow with a click, slap a thump and a snap), its width and brightness from velocity | Velocity changes the tone, as on the real instrument |
| Pick position | A comb on the pluck: plucked 1/5 of the way along, the 5th harmonic is missing | What makes near the bridge thin and over the sound hole round |
| Body | A bank of resonances run on the pluck before the string (commuted synthesis, Smith; Karjalainen and Välimäki) | Linear, so the order makes no difference, and it runs only while it rings: the body costs a few tenths of a second, not the whole note |
| Pickup | A comb on what the string plays, at the pickup's place, and a single coil's resonance | Neck pickups are round, bridge pickups thin and bright |
| Courses | A second string an octave up (12-string) or in unison (mandolin), plucked a moment later | The shimmer of doubled strings |
| Damper | At note off the string is damped (a hand lifting off), then cut to exact silence under -100 dB | No click, no endless tail |
| Sitar | A bridge the string lies on at the top of its swing (its buzz), and two sympathetic strings an octave and a fifth up | The sitar's buzz and its shimmer |
| Amp | Drive into a smooth, lopsided clip at four times the rate, a speaker's lowpass | One amp for a sound's notes together, so chords crunch as through a real amp |

The guide's page Sounds and effects says what each knob does: `m2 docs sounds` prints it.
