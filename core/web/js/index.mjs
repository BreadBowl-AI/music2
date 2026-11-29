// In short: @music2/web, a music2 song in a web page (WEB-9 to WEB-14; the web player note,
// sections 1 and 6). `open` fetches a song's web bundle (what `m2 export --web` writes) and starts
// music2's engine in a Worker; the Song it gives plays, stops, seeks, loops, sets a knob and
// renders, and tells what happened; an agent plays a track live through its feeds (feeds.mjs). It
// loads its own files from beside this one, and the bundle from the URL given; nothing else.
// Types: index.d.ts.
//
//   import { open } from "@music2/web";
//   const song = await open("https://example.com/songs/starter/", { integrity: "sha256-…" });
//   button.onclick = () => song.play();
//   song.set("song.ts#1/@db", -6);
import { DOING } from "./engine.mjs";
import { feedsOf } from "./feeds.mjs";
import { player } from "./player.mjs";

/** What the suites reach a song's engine by (music2's own, not the API). */
const TAP = Symbol.for("@music2/web tap");
/** The ring between the Worker and the worklet, in frames (85 ms at 48 kHz): the feeds' lock is
 * two of it (WEB-14). */
const RING = 4096;
const ENGINE = new URL("./engine.wasm", import.meta.url);
const fail = (words) => new Error(words);

/** WEB-9: what a browser must have to play a song, the first it lacks. */
function lacking() {
  if (typeof WebAssembly !== "object") return "WebAssembly";
  if (typeof Worker !== "function") return "Worker";
  if (typeof AudioWorkletNode !== "function" || typeof AudioContext !== "function") return "AudioWorklet";
  return null;
}

/** The song at `url`, a web bundle's folder, opened and ready to play. */
export async function open(url, { integrity, maxBytes, cache, context, signal, progress } = {}) {
  const missing = lacking();
  if (missing) throw fail(`This browser can't play music2 songs: it has no ${missing}.`);
  if (signal?.aborted) throw fail("Opening the song was stopped.");
  const p = await player({ engine: ENGINE });
  try {
    await p.open(url, { integrity, maxBytes, cache, signal, progress });
  } catch (e) {
    // WEB-15: a sound too slow to get ready, which the watchdog stopped: said by a new Worker,
    // which opens the song without building it.
    const words = e.stuck ? await p.restart({ live: false }).then(() => p.slow(e.stuck.box, DOING.OPEN)).catch(() => null) : null;
    p.close();
    throw words ? fail(words) : e;
  }
  return song(p, context ?? null);
}

/** The Song of player `p`, which has a bundle open. */
function song(p, given) {
  const m = p.manifest;
  const listed = p.controls.controls ?? [];
  const controls = listed.map(({ id, label, unit, value, range, log, default: d }) => ({ id, label, unit, value, range, log, default: d }));
  const origins = new Map(listed.map((c, i) => [c.id, { origin: c.origin, shown: controls[i] }]));
  const settings = new Map((p.controls.settings ?? []).map((s) => [s.id, s]));
  const listeners = { state: new Set(), fault: new Set() };
  let context = given;
  let made = false;
  let closed = false;
  /** The song ended, and no seek since: the next play() is from beat 0 (WEB-11). */
  let ended = false;
  let lastSet = null;
  /** The stream's start, while it starts: a second play() waits for it. */
  let starting = null;
  const sampleRate = m.song.sample_rate;
  const tracks = m.tracks.map(({ key, label, lanes, feed }) => ({ key, label, lanes, feed }));
  // WEB-14: the song's feeds, on this thread.
  const feeds = feedsOf({ player: p, engine: ENGINE, tracks, ring: RING / sampleRate });
  // WEB-15: what a new Worker is given when the watchdog stopped one: each control's value set,
  // the loop sent, and the boxes left out.
  const sets = new Map();
  let looped = null;
  const leftOut = [];
  /** While a new Worker takes the song on: what the page's calls wait for. */
  let recovering = null;
  /** The suites' capture of the next new Worker's stream, from its first frame. */
  let armed = null;
  p.onStuck((info) => {
    const r = recover(info).finally(() => {
      if (recovering === r) recovering = null;
    });
    recovering = r;
    r.catch(() => {});
  });
  /** A new Worker after the watchdog stopped one (WEB-15): the song as it was, the sound left out. */
  async function recover(info) {
    if (info.doing === DOING.OPEN) {
      // A new Worker's sandbox took too long to be born: the song can't be built again here, so
      // it stops, and says why (ABI-7: at a birth, the plan isn't made).
      await p.restart({ live: false });
      const words = await p.slow(info.box, DOING.OPEN);
      for (const f of listeners.fault) f({ code: "sound.too-slow", words });
      return;
    }
    const live = info.doing !== DOING.RENDER;
    if (live && info.box >= 0 && !leftOut.includes(info.box)) leftOut.push(info.box);
    await p.restart({ leftOut });
    if (closed) return;
    info.words = await p.slow(info.box, live ? DOING.PLAY : DOING.RENDER);
    if (live) for (const f of listeners.fault) f({ code: "sound.too-slow", words: info.words });
    // Where the song was: a seek the old Worker hadn't applied, else where its last block left it;
    // and Play or Stop the same.
    const unapplied = info.sent.slice(info.taken);
    const seek = unapplied.filter((c) => c.cmd === "seek" && c.beat !== undefined).at(-1);
    const moved = unapplied.filter((c) => c.cmd === "play" || c.cmd === "stop").at(-1);
    const playing = moved ? moved.cmd === "play" : info.playing && !ended;
    for (const { origin, value } of sets.values()) await p.set(origin, value);
    let sent = 0;
    if (looped) {
      await p.cmd("loop", looped);
      sent++;
    }
    await p.cmd("seek", { beat: seek ? seek.beat : info.beat });
    sent++;
    // The feeds go on: each sent to the new Worker, as the app sends a feed to a new plan.
    feeds.restarted(sent + (info.streaming && playing ? 1 : 0));
    await feeds.resend();
    if (info.streaming && !closed) {
      if (armed) {
        p.capture(armed.frames).then(armed.resolve, armed.reject);
        armed = null;
      }
      await p.start({ context, frames: RING, play: playing });
    }
    info.resumed = performance.now();
  }
  /** `f` once no new Worker is being made. */
  const after = (f) => (recovering ? recovering.then(f, f) : f());

  p.on(({ event, state, fault, heard }) => {
    if (event === "heard") return feeds.heard(heard);
    if (event === "state") {
      if (state.why === "ended") {
        ended = true;
        feeds.moved("ended");
      }
      const s = { ...state, isolated: p.isolated };
      for (const f of listeners.state) f(s);
    } else if (event === "fault") for (const f of listeners.fault) f(fault);
  });
  const open = () => {
    if (closed) throw fail("This song is closed.");
  };
  // Once a song is open, its Worker refuses neither: it fails only when it has stopped, which
  // `play` and `render` say.
  const cmd = (c, args) => after(() => p.cmd(c, args)).catch(() => {});
  /** A transport command, told to the feeds as it is sent (WEB-14). */
  const move = (c, args = {}) => {
    if (c === "loop") looped = args.start === undefined ? null : { start: args.start, end: args.end };
    feeds.moved(c, { beat: args.beat, loop: c === "loop" ? (args.start === undefined ? null : args) : undefined });
    cmd(c, args);
  };

  const s = {
    name: m.song.name,
    sampleRate,
    seconds: m.song.seconds,
    tracks,
    controls,

    async play() {
      open();
      // WEB-10: the autoplay rule, decided now, while the click that called this is still on.
      const running = context?.state === "running";
      if (!running && navigator.userActivation && !navigator.userActivation.isActive) {
        throw fail("The browser starts sound only after a click or a key press on the page: call play() from one.");
      }
      if (!context) {
        context = new AudioContext({ sampleRate: s.sampleRate, latencyHint: "playback" });
        made = true;
      }
      const resumed = running ? null : context.resume();
      await recovering?.catch(() => {});
      const fromStart = ended;
      ended = false;
      if (p.streaming || starting) {
        // The stream runs, or is starting: its next block line plays.
        await starting;
        if (fromStart) move("seek", { beat: 0 });
        move("play");
      } else {
        if (fromStart) feeds.moved("seek", { beat: 0 });
        feeds.moved("play");
        starting = p.start({ context, frames: RING, play: true, seek: fromStart ? 0 : undefined });
        try {
          await starting;
        } catch (e) {
          // The watchdog stopped the Worker as the stream started: the new one plays it (WEB-15).
          if (!e.stuck) throw e;
          await recovering;
        } finally {
          starting = null;
        }
      }
      await resumed;
    },
    stop() {
      open();
      move("stop");
    },
    seek(beat) {
      open();
      if (typeof beat !== "number" || !Number.isFinite(beat) || beat < 0) throw fail(`seek takes a beat: a number, 0 or more, not ${String(beat)}.`);
      ended = false;
      move("seek", { beat });
    },
    loop(range) {
      open();
      if (range === null) return move("loop");
      const { start, end } = range ?? {};
      const beat = (b) => typeof b === "number" && Number.isFinite(b) && b >= 0;
      if (!beat(start) || !beat(end) || !(start < end)) throw fail("A loop is { start, end } in beats, 0 or more, with start before end; or null for none.");
      move("loop", { start, end });
    },
    set(control, value) {
      open();
      const c = origins.get(control);
      if (!c) {
        const setting = settings.get(control);
        if (setting) throw fail(`\`${setting.slot}\` decides what is built, so changing it needs the song's code, which a web bundle doesn't carry.`);
        throw fail(`This song has no control ${control}.`);
      }
      if (typeof value !== "number" || !Number.isFinite(value)) throw fail(`${control} takes a number, not ${String(value)}.`);
      c.shown.value = value;
      sets.set(control, { origin: c.origin, value });
      lastSet = after(() => p.set(c.origin, value));
      lastSet.catch(() => {});
    },
    async render({ from = 0, seconds } = {}) {
      open();
      await recovering?.catch(() => {});
      let bytes;
      try {
        bytes = await p.render({ from, seconds });
      } catch (e) {
        if (!e.stuck) throw e;
        // WEB-15: the watchdog stopped it; the new Worker says why, in ABI-7's words.
        await recovering;
        throw fail(e.stuck.words);
      }
      const [left, right] = samples(bytes);
      return { left, right, wav: () => new Blob([bytes], { type: "audio/wav" }) };
    },
    /** WEB-14: a feed on `track`, opened by the page: a Feed. */
    feed(track, options) {
      if (closed) return Promise.reject(fail("This song is closed."));
      return feeds.feed(track, options);
    },
    /** WEB-14: feed/1 for a relay. */
    feeds: feeds.relay,
    on(event, f) {
      open();
      const set = listeners[event];
      if (!set) throw fail(`A song tells "state" and "fault", not "${event}".`);
      set.add(f);
      return () => set.delete(f);
    },
    async close() {
      if (closed) return;
      closed = true;
      feeds.close();
      await recovering?.catch(() => {});
      await starting?.catch(() => {});
      if (p.streaming) await p.stop();
      p.close();
      if (made) await context.close();
    },
  };
  Object.defineProperty(s, TAP, {
    value: {
      stream: (o) => p.stream(o),
      capture: (frames) => p.capture(frames),
      state: () => p.state(),
      /** How late the song plays, in frames: live from beat 0, its first `latency` frames are
       * silence, and the render's follow (RENDER-19, RENDER-33). */
      latency: p.latency,
      get lastSet() {
        return lastSet;
      },
      get context() {
        return context;
      },
      /** WEB-15: each stop of the watchdog's, with its times. */
      get stops() {
        return p.stops;
      },
      /** WEB-15: the next new Worker's stream, `frames` from its first. */
      captureRestart(frames) {
        return new Promise((resolve, reject) => (armed = { frames, resolve, reject }));
      },
      get recovering() {
        return recovering;
      },
    },
  });
  return s;
}

/** A 24-bit stereo WAV's samples, as numbers from -1 to 1: one Float32Array a channel. */
function samples(bytes) {
  const view = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  let at = 12;
  const tag = (o) => String.fromCharCode(bytes[o], bytes[o + 1], bytes[o + 2], bytes[o + 3]);
  while (at + 8 <= view.byteLength && tag(at) !== "data") at += 8 + view.getUint32(at + 4, true);
  const start = at + 8;
  const frames = Math.floor(Math.min(view.getUint32(at + 4, true), view.byteLength - start) / 6);
  const left = new Float32Array(frames);
  const right = new Float32Array(frames);
  const int24 = (o) => view.getUint8(o) | (view.getUint8(o + 1) << 8) | (view.getInt8(o + 2) << 16);
  for (let i = 0; i < frames; i++) {
    left[i] = int24(start + 6 * i) / 8388607;
    right[i] = int24(start + 6 * i + 3) / 8388607;
  }
  return [left, right];
}
