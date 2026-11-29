# A song in your web page

**In short**
- `@music2/web` plays a music2 song in a web page you write: open, play, stop, seek, loop, turn a knob, render a WAV, and let an agent play a track live.
- It plays the song's **web bundle**, the folder `m2 export <song> --web <folder>` writes ([Export for a web page](songs.md#export-for-a-web-page)). Put that folder on any web host, over https.
- It sounds like the app: the same engine, the same sounds, the same bits as `m2 render`.
- It isn't on npm yet. Copy its files from music2's code into your site (below).
- A browser starts sound only after a click or a key press. Call `play()` from one.
- A song with someone else's pack plays only on a page served with the two headers for shared memory: then the page can stop that pack's sound if it hangs ([below](#when-a-sound-takes-too-long)).

This page is for people who make web pages. The words a page uses:

| Word | Meaning |
|---|---|
| bundle | the folder `m2 export --web` writes: one song, ready for a page |
| beat | a quarter note, counted from the song's start (beat 0) |
| control | a knob of the song: a number it plays, like a filter's cutoff (`m2 controls` lists them) |
| setting | a choice that decides what is built, like a synth's voices: a page can't change one |
| CORS | headers a web host sends so a page on another site may read its files |
| cross-origin isolated | a page served with two headers (COOP and COEP); it gets shared memory |
| stranger's pack | a pack that isn't std or one of music2's own: someone else's code |

## Get @music2/web

It is plain JavaScript files and music2's engine, built from music2's code. In a checkout of music2:

```bash
cargo build --locked --release --target wasm32-unknown-unknown -p m2-web
mkdir -p mysite/music2-web
cp core/web/js/{index.mjs,index.d.ts,player.mjs,worker.mjs,worklet.mjs,ring.mjs,engine.mjs,bundle.mjs,feeds.mjs} mysite/music2-web/
cp target/wasm32-unknown-unknown/release/m2_web.wasm mysite/music2-web/engine.wasm
```

Keep the files together: `index.mjs` loads the others from beside itself. They must be on the same site as your page (a browser starts a Worker only from its own site). `index.d.ts` gives your editor the types.

## Put the song on the web

```bash
m2 export ~/Music/music2/"My song" --web mysite/songs/my-song
```

It prints `integrity sha256-…`: give that to `open`, and the page plays exactly these files or none.

| The host must | Why |
|---|---|
| serve https (http works only for `localhost`, to test) | music2 opens songs over https only |
| serve the folder at the address you give, with no redirect | music2 never follows one: give the address the files are at, ending in `/` |
| serve `.mjs` files as `text/javascript` | browsers load modules only so |
| send `Access-Control-Allow-Origin` on the bundle's files, when the bundle is on another site than the page | without it the browser hides the files from the page (CORS) |

The bundle may be on another site; `@music2/web` itself may not.

**Shared memory.** Serve the page with `Cross-Origin-Opener-Policy: same-origin` and `Cross-Origin-Embedder-Policy: require-corp`, and the engine hands sound to the speakers through shared memory. Without them it uses messages instead. Both play the same sound; `state.isolated` says which. With the two headers, every file from another site needs CORS (or `Cross-Origin-Resource-Policy`), images too. A song that plays a stranger's pack needs the two headers ([below](#when-a-sound-takes-too-long)).

**Content-Security-Policy.** A strict policy may block the engine: it needs `'wasm-unsafe-eval'` to run WebAssembly and `worker-src 'self'`. Not tested yet.

## A page

```html
<!doctype html>
<button id="play">Play</button> <button id="stop">Stop</button>
<input id="cutoff" type="range" min="200" max="4000" value="420">
<span id="where"></span>
<script type="module">
  import { open } from "./music2-web/index.mjs";
  const $ = (id) => document.getElementById(id);
  const song = await open("https://example.com/songs/my-song/", {
    integrity: "sha256-…", // what m2 export printed
    progress: (done, total) => ($("where").textContent = `${Math.round((100 * done) / total)}%`),
  });
  song.on("state", (s) => ($("where").textContent = `bar ${s.bar}, beat ${s.beat.toFixed(1)}`));
  $("play").onclick = () => song.play().catch((e) => alert(e.message));
  $("stop").onclick = () => song.stop();
  $("cutoff").oninput = () => song.set("tracks/bass.ts#3/0", Number($("cutoff").value));
</script>
```

`tracks/bass.ts#3/0` is a control's id: `song.controls` lists them all, with each one's label, unit and range.

## What a song does

| Call | What it does |
|---|---|
| `open(url, options)` | fetches the bundle, checks every file's hash, and starts the engine. Options: `integrity`, `maxBytes` (256 MB unless given), `cache` (keep files by hash; true unless given), `context` (your own `AudioContext`, at the song's rate), `signal` (an `AbortSignal` that stops the downloads), `progress(done, total)` |
| `song.name`, `sampleRate`, `seconds` | the song's name, its rate in Hz, and its length to the last clip's end |
| `song.tracks` | each track: `key`, `label`, `lanes`, and `feed` (the notes lane a feed plays, or null) |
| `song.controls` | each knob: `id`, `label`, `unit`, `value`, `range`, `log`, `default` |
| `song.play()` | plays from where the song is; from a click or a key press only. After the song ended, from the start |
| `song.stop()` | stops; sounds ring out, as in the app |
| `song.seek(beat)` | goes to a beat, playing or not; at once, wherever it is |
| `song.loop({ start, end })` | loops between two beats; `loop(null)` stops looping |
| `song.set(id, value)` | turns a knob, in its unit; heard at once (about 0.1 s: the sound the engine has made ahead) |
| `song.render({ from, seconds })` | the WAV `m2 render` writes (seconds, as its `--from` and `--seconds`; the whole song without): `{ left, right, wav() }`. Your knob turns don't reach it: it renders the song as the bundle has it |
| `song.on("state", f)` | tells `f` each change: `{ why, playing, beat, bar, seconds, loop, underruns, isolated }` |
| `song.on("fault", f)` | tells `f` a sound that stopped while it played: `{ code, words }`; the rest plays on ([a sound that takes too long](#when-a-sound-takes-too-long)) |
| `song.close()` | stops and lets the engine go |

`why` in a state is `play`, `stop`, `seek` or `loop` (a call the engine has done), `ended` (the song played to its end and stopped), or `time` (where it is heard, ten times a second while it plays). `underruns` counts moments the speakers wanted sound the engine hadn't made yet: a busy computer, heard as a click.

A song with no loop ends like `m2 render` ends it: after the last clip, once it has been silent for half a second (10 s at most).

## Let an agent play

An agent can play a track of the song live: it writes notes a few bars ahead of the playhead, and the page plays them, as in the app ([Playing live](live.md)). The messages are the app's, the [feed protocol](feed-protocol.md) (`feed/1`). The agent, its model and the connection to it are yours: `@music2/web` calls no model and opens no connection.

| Word | Meaning |
|---|---|
| feed | one track's notes, written live, named by its track (`bass`) |
| relay | your page's code that passes messages between your agent and the song |
| put | one write: "the notes from beat 16 to beat 24 are these" |
| `low` | the event that says: write the next bars now |

**Pass your agent's messages through.** `song.feeds` takes each message and gives the answer the app would give. Here the agent is on the other end of a WebSocket:

```js
const relay = song.feeds;
relay.on((event) => socket.send(JSON.stringify(event)));            // each feed event, to the agent
socket.onmessage = async (m) => {
  const { id, act, body } = JSON.parse(m.data);                     // act: open, put, status, close
  socket.send(JSON.stringify({ id, answer: await relay.handle(act, body) }));
};
```

The bodies are the app's without `session`: `{"track": "bass", "low_bars": 4, "as": "Claude"}` opens, `{"feed": "bass", "from": 16, "to": 24, "notes": [{"pitch": "A1", "start": 16, "length": 0.5}], "as": "Claude"}` puts. A refusal comes back as `{"error": "<words>"}`, never thrown. The play button stays yours: an agent can't press Play.

**Or play from your own code.** `song.feed` opens one feed:

```js
const bass = await song.feed("bass", { lowBars: 2, writer: "my bot" });
bass.on("low", async (s) => {
  const from = s.written_to;
  await bass.put(from, from + 8, notesFor(from)); // your notes, `start` in song beats
});
```

| Call | What it does |
|---|---|
| `song.feeds.handle(act, body)` | one `feed/1` message: its answer (refusals as `{ error }`) |
| `song.feeds.on(f)` | tells `f` each feed's state: `{ t: "feed", feed, why, playhead, written_to, buffer, … }` |
| `song.feed(track, { lowBars, writer })` | opens a feed on the track's notes lane (low mark: 4 bars unless given) |
| `feed.put(from, to, notes)` | the notes from beat `from` to before `to` are these (an empty list is a rest) |
| `feed.status()` | its state now |
| `feed.on(why, f)` | `low`, `empty`, `jump` or `closed`; or `state` for every state |
| `feed.played()` | the notes that played, as a lane file writes them: keep them as you like |
| `feed.close()` | ends its notes at once |

Notes reach the sound about 0.17 s after a put: a note that starts sooner is left out and counted as `late`. The app's **Keep what played** isn't on a page, as a page has no song files: `played()` gives you the notes instead.

## When a sound takes too long

A stranger's pack is someone else's code. If its sound hangs (it never finishes its work), the page stops it, as the app does. This needs the two headers for shared memory ([above](#put-the-song-on-the-web)): without them a page refuses the song.

| What happens | How long |
|---|---|
| the page sees the sound is stuck, and stops the engine | 0.1 s after the sound began its work (5 s while it renders a WAV) |
| a new engine starts, and the song goes on from where you heard it, without that sound | about 0.05 s more |
| `song.on("fault")` tells you which sound, once: "Spin on Spinner, from @test/spin, took too long and was stopped. It stays silent until the song is opened again. The rest of the song plays on." | |

- Everything you set goes on: each knob you turned, the loop, Play or Stop, and every feed with its notes.
- The page itself never waits: your buttons and animations go on while the engine starts again.
- Each time, the sound stops for a moment, about 0.15 s. The app silences just the one sound; a page stops it all for that moment.
- That sound stays silent until you open the song again (`open`).
- `render()` that reaches a stuck sound fails: "Spin on Spinner, from @test/spin, took too long and was stopped, so the file wasn't made." The song plays on.
- std's sounds and music2's own packs' are never stopped: they are music2's own code, tested with it.

## When it says no

Each refusal is an `Error` with these words; `set`, `seek` and `loop` throw at once, the others reject.

| When | Words |
|---|---|
| the browser lacks what it needs | "This browser can't play music2 songs: it has no AudioWorklet." (or WebAssembly, or Worker) |
| `play()` outside a click or a key press | "The browser starts sound only after a click or a key press on the page: call play() from one." |
| your `context` runs at another rate | "The song plays at 48000 Hz, and this AudioContext runs at 44100 Hz: make it with { sampleRate: 48000 }" |
| `set` on a setting | "\`voices\` decides what is built, so changing it needs the song's code, which a web bundle doesn't carry." |
| `set` on an id the song hasn't | "This song has no control tracks/bass.ts#9/@cutoff." |
| `set` with a value that isn't a number | "tracks/bass.ts#3/0 takes a number, not abc." |
| `seek` to no beat | "seek takes a beat: a number, 0 or more, not -1." |
| `loop` with no range | "A loop is { start, end } in beats, 0 or more, with start before end; or null for none." |
| a call after `close()` | "This song is closed." |
| a stranger's pack, on a page without the two headers | "This song plays @alice/felt-piano, which isn't one of music2's own packs. A page plays other packs' code only when it can stop a sound that takes too long, and for that the page must be cross-origin isolated (served with Cross-Origin-Opener-Policy: same-origin and Cross-Origin-Embedder-Policy: require-corp)." |
| a stranger's sound too slow to get ready, as the song opens | "Spin on Spinner, from @test/spin, took too long to get ready and was stopped, so the song didn't open." |
| a feed message the song refuses | the [feed protocol's words](feed-protocol.md#refusals), as `{ error }` from the relay, thrown by `song.feed` and a feed's calls |
| `signal` aborted | "Opening the song was stopped." |
| the host doesn't answer, or sends no CORS headers | "Couldn't fetch m2web.json from example.com: the server didn't answer, or it doesn't let this page read it (CORS)." |
| a redirect | "Couldn't fetch m2web.json from example.com: the server sends it elsewhere (a redirect), and music2 fetches only from the bundle's own address." |
| `integrity` differs | "m2web.json isn't the file this page asked for: its hash differs." |
| a file changed on the host | "assets/kick.wav isn't the file the bundle names: its hash differs. The host changed it, or a copy is half written. Export it again." |

## What it can't do yet

- Change a setting or the song's code: export the song again from the app.
- Play a song with a CLAP plugin ([Export for a web page](songs.md#export-for-a-web-page)), or a stranger's pack on a page without the two headers for shared memory.
- Play at another rate than the song's: make your `AudioContext` with `{ sampleRate: song.sampleRate }`, or give none.
- `render()` while the song plays holds the engine, so the sound stops for that long.
- Chrome is the browser it is tested in; Firefox and Safari aren't tried yet.
