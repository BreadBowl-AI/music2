# @m2/keys

**In short**
- music2's vintage keyboards, as a pack that ships with music2 and installs into your store when it starts.
- Each is modelled: made by maths from how the real one works, with no recording, so it is small and every note is new.
- `organ`: a tonewheel organ (the Hammond B3 sound) through its rotary speaker. `rotary`: that speaker as an effect on its own.
- `epiano`: an electric piano, a struck tine (Rhodes) or reed (Wurlitzer), with its tremolo. `clav`: a clavinet, the funk keyboard.

```ts
import { clav, epiano, organ, rotary } from "@m2/keys";
```

| Sound | Call | What it is |
|---|---|---|
| Organ | `organ.vintage(notes)` | Nine drawbars (drag them on the card), percussion, vibrato and chorus, key click, drive (how hard it drives the rotary's amp: the grit), the rotor's speed |
| Organ, every knob | `organ.custom(notes)` | Adds leakage, the rotary's balance, ramp and mics, the level; the setting `rotor: false` plays it dry |
| Rotary | `rotary(x)` | A rotating speaker: a horn and a drum spinning slow or fast |
| Electric Piano | `epiano.vintage(notes)` | A tine: round when soft, barking when hard, a bell on top, tremolo |
| Reed Piano | `epiano.reed(notes)` | The same piano starting as a reed: shorter, reedier, growling when hard |
| Electric Piano, every knob | `epiano.custom(notes)` | Adds velocity's reach, the damper and its thump, the tremolo's stereo, the level |
| Clavinet | `clav.vintage(notes)` | A struck string and two pickups (neck, bridge, both, out of phase), the mute |
| Clavinet, every knob | `clav.custom(notes)` | Adds the decay, the key-off thunk, velocity's reach, the level |

Presets: the Organ's Jazz, Gospel, Rock and Ballad; the Electric Piano's Classic, Bark, Soft and Suitcase; the Clavinet's Funk and Muted.

Its sound code is its own kernels (`@m2/keys:organ`, `rotary`, `epiano`, `tremolo`, `clav`) in `kernels/keys.wasm`, built from `kernels-src/` by `std/build.sh`. The guide's page Sounds and effects says what each knob does: `m2 docs sounds` prints it. The rules it keeps are PACK-37 and CARD-145 to CARD-147 in `docs/architecture.md`.

## Why it is made this way

- **The organ is one machine, not a voice a note.** A tonewheel organ has 91 wheels that all keys share. The kernel takes the lane's notes itself, so two keys on one wheel play it once, louder, in phase (the B3's "compression"), and the percussion knows whether another key is held: it plays only when you lift every key first (single-trigger), as the real one. A voice a note could do neither. Velocity does nothing, and the sustain pedal holds nothing: a real organ has neither.
- **The wheels are tuned by the B3's gears**, not equal temperament: each note's gear ratio (85/104 for C, 88/64 for A, …) times its motor's 20 turns a second. A4 is 440 Hz; others are up to 0.7 cents off. That slight out-of-tune is part of the sound. Drawbars past the top wheel fold back an octave, as the real top keys do. Each wheel has a little of its octave in it, 44 dB down, and a pushed-in drawbar still leaks a little, as on a real organ (`leak`).
- **The key click is the contacts themselves.** Each key has nine contacts that close one by one over its first 4 ms, and each chatters, shut and open at random, for about a millisecond as it first touches: the wheels' own sines switched hard in and out. That is a real organ's click (a tonewheel organ recorded dry from its line out shows exactly that: clusters of spikes over 4 ms), not a noise added on top. `click` 0 closes them softly (no click), 0.5 is a real organ's, 1 chatters twice as long.
- **Percussion and the rotor's speed are knobs, not switches.** A preset holds numbers only, so a switch couldn't be set by one. Percussion 0 is off, 0.5 is a B3's soft, 1 its normal. Speed 0 is slow (chorale), 1 fast (tremolo); the mod wheel turns it fast too, as Logic's B3 does.
- **The rotary is measured on recordings of a real Leslie**: its horn turns 6.6 times a second fast and gets there in about a second, the heavy drum takes about seven; how far each one's level and pitch swing, the two mics' picture and the cabinet's colour (a woofer that booms near 230 Hz, a horn that sings near 1.7 kHz and passes little above 4 kHz) all come from those recordings, and the horn's beam from a measured horn. The swirl is the horn's Doppler shift, its beam sweeping past each mic, and a reflection off the cabinet turning the other way.
- **An organ's grit is its Leslie's amp.** A rock organ sounds dirty because it drives the tube amp in the Leslie's cabinet hard, so the organ's `drive` drives the rotary's amp, not the organ. The amp sits before the speakers, so its grit turns with the horn and the drum. It is a push-pull amp (mostly odd harmonics) whose bass gives out first: a chord with a low bass gets dirtier sooner, and its highs gargle. At `drive` 0 it adds what a real Leslie adds to an organ played at its usual level, measured on four recordings; the Rock preset drives it hard (0.65). No free recording of a Leslie driven that hard exists, so the top of the knob follows the tube amp's curve.
- **Clocks wait while the song is stopped and silent.** The organ's wheels, the rotary's rotors and the piano's tremolo move while the song plays or while sound is in them. So live playback from the start is the export bit for bit, and a key tried on a stopped song still spins the rotor.
- **The electric piano's bark is its pickup.** The tine swings across a magnetic pickup's field set a little off-centre: a small swing is a round sine, a big one passes the field's sharp middle fast and barks with sharp pulses. Velocity sets the swing, so harder is louder, brighter and barkier, never only louder. Each pickup's curve was read out of a real one's recordings (the sound of one swing, added up over time, draws it), and how far each key swings, and where it rests, was measured key by key: the bass swings far and barks with every harmonic to the 40th, nearly as bright as the recording; the treble stays nearly a sine. Its bell rings as the recording's, key by key (strong at B4, faint at A5); the hammer knocks; a note rings long (19 s at middle C). It runs at twice the song's rate, so the bark's harmonics never fold back into a low buzz. The Wurlitzer's reed has an electrostatic pickup instead: its curve peaks where the reed lies in the pickup's slot, with a shoulder to one side, and the amp's input dulls it above 1.5 kHz and thins it below 146 Hz, as both recorded Wurlitzers show. It growls with its 2nd and 3rd harmonics even played softly, as a real one does, and its tremolo is a 200A's (the level up and down, 6 Hz).
- **The clavinet is a waveguide string** tuned within a cent by an allpass solved exactly for each note. Its two pickups hear the string where they sit (a comb); out of phase, the bridge's is matched to the neck's so the lows cancel: the thin funk sound. Unmuted, a string rings long, as a D6's does; the mute shortens it and dulls it after the pickups (a dulling inside the string would pull a muted low note flat). Let go, the tangent leaves the string, which drops three semitones as its yarn stops it: the D6's key-off.
- **Tuned against recordings of the real instruments**, which stay out of the pack (only numbers measured from them are in its code and tests): jRhodes3d, a 1977 Rhodes Mark I Stage 73 by Jeff Learman (CC BY 4.0, github.com/sfzinstruments/jlearman.jRhodes3d); Greg Sullivan's Wurlitzer EP200 (CC BY 3.0, github.com/sfzinstruments/GregSullivan.E-Pianos); OldBassMan's Wurlitzer 200A (CC BY 4.0, freesound.org/people/OldBassMan/packs/5726); Markus Ruffing's Hohner Clavinet D6 (Wikimedia Commons, free to use); and Gabrielli et al.'s measurements of a D6 (EURASIP J. Adv. Signal Process. 2013:103).
