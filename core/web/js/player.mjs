// In short: the page's side of the web engine (WEB-7, WEB-10; the web engine note, track
// `web-chrome`). It starts the engine in a dedicated Worker (worker.mjs), and plays through a ring
// that the AudioWorklet (worklet.mjs) copies to the speakers: a SharedArrayBuffer (ring.mjs) in a
// cross-origin isolated page, a MessagePort between the Worker and the worklet in another. The API
// `@music2/web` gives a page, index.mjs, is built on this one; the suites drive both.
//
//   const p = await player({ engine })        the engine module's URL; the Worker loads it
//   const song = await p.open(url, options)   a web bundle, fetched and checked in the Worker
//                                             (bundle.mjs, WEB-8; options: integrity, maxBytes,
//                                             cache, signal, progress), ready to play: the
//                                             manifest's `song` ({ name, sample_rate, seconds });
//                                             p.manifest and p.controls are its files', and
//                                             p.latency how late it plays, in frames (RENDER-19)
//   const wav = await p.render({ from, seconds })  a WAV's bytes, as `m2 render` writes it
//   const [left, right] = await p.stream({ from, frames, block })  the offline render's frames
//   await p.start({ context, frames, play, seek, from })  the song's live stream through `context`
//                                             (an AudioContext at the song's rate), the ring
//                                             `frames` long (4096: 85 ms at 48 kHz), its first
//                                             block seeking to beat `seek` (or `from` seconds) and
//                                             playing, as asked; once the ring has first filled
//   await p.play({ context, from, frames })   p.start, from `from` seconds, playing
//   p.cmd(cmd, { beat, start, end })          a transport command: "play", "stop", "seek" (beat),
//                                             "loop" (start and end beats; neither for none)
//   await p.set(origin, value)                a control's cells: { at }, the play's frame its
//                                             block line is
//   const [left, right, from] = await p.capture(frames)  the next frames the play makes
//   await p.feedSong()                        what a page's feeds need of the song (WEB-14)
//   await p.feed(feed, lane, notes)           a feed's notes into its lane's feed half, at the
//                                             next block line: { heard, silent, at }
//   p.on(f)                                   f({ event: "state", state } | { event: "fault",
//                                             fault } | { event: "heard", heard }) for each the
//                                             Worker tells; returns the off
//   p.state()                                 { written, read, underruns, filled, stopped } of a
//                                             SharedArrayBuffer ring (null with a MessagePort)
//   p.isolated, p.context, p.streaming        the play's kind, its context, and whether it runs
//   await p.stop()                            the stream ended: { written, busy }, the frames the
//                                             Worker wrote and the ms it spent in the engine
//   p.close()                                 the Worker ended
//
// The watchdog (WEB-15). In a cross-origin isolated page the Worker shares a mark with this thread
// (engine.mjs's MARK): each call into a stranger's module writes its box and its limit there. While
// the Worker holds one, this thread looks every 10 ms; a call still running, by the same count, for
// its limit since it first saw it is stuck, and the Worker is stopped (`terminate()`): every
// answer awaited fails with an Error whose `stuck` says what was stopped, the stream's worklet is
// let go, and each `p.onStuck` listener is told:
//
//   p.onStuck(f)                              f({ box, limit, doing, seen, stopped, beat, playing,
//                                             taken, sent, streaming }): the box (its node, -1 for
//                                             none), what the Worker did (engine.mjs's DOING), when
//                                             the call was first seen and when the Worker was
//                                             stopped (this thread's ms), where the transport was
//                                             after the last block (its beat, playing), the
//                                             commands it had applied of those sent ([{ cmd, beat,
//                                             start, end }]), and whether a stream ran
//   await p.restart({ leftOut, live })        a new Worker, the same bundle opened in it again (from
//                                             the cache), each box of `leftOut` left out; not built
//                                             when `live` is false. Nothing plays until start()
//   await p.slow(box, doing)                  the words of a call the watchdog stopped, by the
//                                             Worker's engine, in ABI-7's words
//   p.stops                                   each stop's { … } as above, for the suites
import { MARK } from "./engine.mjs";
import { Ring, ring } from "./ring.mjs";

const here = (file) => new URL(file, import.meta.url).href;
/** How often the watchdog looks, in ms: ABI-6's tick. */
const LOOK = 10;

export async function player({ engine }) {
  const url = new URL(engine, globalThis.location?.href).href;
  // WEB-15: the mark, where the page may share memory with its Worker.
  const mark = globalThis.crossOriginIsolated === true && typeof SharedArrayBuffer === "function" ? new SharedArrayBuffer(MARK.BYTES) : null;
  const marks = mark && new Int32Array(mark, 0, 6);
  const beats = mark && new Float64Array(mark, 0, MARK.BYTES / 8);
  let worker = null;
  /** The answers awaited, by id; and the end of a play, once it has filled. */
  const waiting = new Map();
  const ending = new Map();
  const listeners = new Set();
  const stuckers = new Set();
  const stops = [];
  let next = 0;
  let broke = null;
  /** The transport commands sent to this Worker, in order, as its count of them applied counts. */
  let sent = [];
  /** The bundle open, as it was asked for: a new Worker opens it again. */
  let asked = null;
  let watching = null;
  const fail = (e) => {
    broke = e;
    for (const m of [waiting, ending]) {
      for (const f of m.values()) f.reject(e);
      m.clear();
    }
  };
  /** A new Worker, which every message goes to from now on. */
  const spawn = () => {
    const w = new Worker(here("./worker.mjs"), { type: "module" });
    w.onmessage = ({ data }) => {
      if (w !== worker) return;
      if (data.event) {
        for (const f of listeners) f(data);
        return;
      }
      const first = waiting.get(data.id);
      if (data.progress) return first?.progress?.(...data.progress);
      const last = ending.get(data.id);
      const [to, from] = first ? [first, waiting] : last ? [last, ending] : [];
      if (!to) return;
      from.delete(data.id);
      if (data.error) to.reject(new Error(data.error));
      else to.resolve(data);
    };
    w.onerror = (e) => w === worker && fail(new Error(`The engine's Worker stopped: ${e.message ?? e}`));
    if (marks) marks.fill(0);
    [worker, broke, sent] = [w, null, []];
  };
  const ask = (message, transfer = [], progress = null) =>
    new Promise((resolve, reject) => {
      if (broke) return reject(broke);
      const id = ++next;
      waiting.set(id, { resolve, reject, progress });
      worker.postMessage({ ...message, id }, transfer);
    });

  spawn();
  await ask({ op: "load", engine: url, mark });
  /** Each context's worklet module, added once. */
  const added = new WeakMap();
  let song = null;
  let playing = null;

  // WEB-15: the watchdog's look, every LOOK ms while the Worker opens a song (a sandbox's birth
  // may run a stranger's code), and while it holds a stranger's module.
  const watch = () => {
    if (!marks || watching) return;
    watching = { calls: -1, since: 0, timer: setInterval(look, LOOK) };
  };
  /** An open is done: the watchdog looks on only if the Worker holds a stranger's module. */
  const opened = (got) => {
    if (!got.strangers) unwatch();
  };
  const unwatch = () => {
    if (watching) clearInterval(watching.timer);
    watching = null;
  };
  function look() {
    const now = performance.now();
    const [calls, box, limit] = [Atomics.load(marks, MARK.CALLS), Atomics.load(marks, MARK.BOX), Atomics.load(marks, MARK.LIMIT)];
    if (box === 0 || calls !== watching.calls) {
      [watching.calls, watching.since] = [box === 0 ? -1 : calls, now];
      return;
    }
    if (now - watching.since >= limit) stuck({ box: box < 0 ? -1 : box - 1, limit, doing: Atomics.load(marks, MARK.DOING), seen: watching.since });
  }
  /** The Worker stopped by the watchdog: everything awaited fails, saying so. */
  function stuck(info) {
    unwatch();
    worker.terminate();
    info.stopped = performance.now();
    info.beat = beats[MARK.BEAT];
    info.playing = Atomics.load(marks, MARK.PLAYING) === 1;
    info.taken = Atomics.load(marks, MARK.TAKEN);
    info.sent = sent;
    info.streaming = playing !== null;
    if (playing) {
      playing.node.disconnect();
      playing = null;
    }
    const e = new Error("A sound took too long and was stopped.");
    e.stuck = info;
    fail(e);
    stops.push(info);
    for (const f of stuckers) f(info);
  }

  return {
    stops,
    onStuck(f) {
      stuckers.add(f);
      return () => stuckers.delete(f);
    },
    async restart({ leftOut = [], live = true } = {}) {
      spawn();
      await ask({ op: "load", engine: url, mark });
      watch();
      opened(await ask({ op: "open", ...asked, leftOut, live }));
    },
    async slow(box, doing) {
      return (await ask({ op: "slow", node: box, doing })).words;
    },
    manifest: null,
    controls: null,
    latency: null,
    get isolated() {
      return playing ? playing.ring !== null : globalThis.crossOriginIsolated === true;
    },
    get context() {
      return playing?.context ?? null;
    },
    get streaming() {
      return playing !== null;
    },
    async open(url, { integrity, maxBytes, cache, signal, progress } = {}) {
      if (playing) await this.stop();
      song = null;
      if (signal?.aborted) throw new Error("Opening the song was stopped.");
      const id = next + 1;
      const abort = () => worker.postMessage({ op: "abort", of: id });
      signal?.addEventListener("abort", abort, { once: true });
      try {
        const bundle = new URL(url, globalThis.location?.href).href;
        sent = [];
        watch();
        const got = await ask({ op: "open", bundle, integrity, maxBytes, cache }, [], progress);
        [song, this.manifest, this.controls, this.latency] = [got.song, got.manifest, got.controls, got.latency];
        asked = { bundle, integrity, maxBytes, cache };
        opened(got);
      } catch (e) {
        if (!e.stuck) unwatch();
        throw e;
      } finally {
        signal?.removeEventListener("abort", abort);
      }
      return song;
    },
    async render({ from = 0, seconds } = {}) {
      return (await ask({ op: "render", from, seconds })).wav;
    },
    async stream({ from = 0, frames, block = 128 }) {
      const { left, right } = await ask({ op: "stream", from, frames, block });
      return [left, right];
    },
    async start({ context, frames = 4096, play = false, seek, from }) {
      if (!song) throw new Error("No song is open");
      if (playing) throw new Error("The song is playing already");
      if (context.sampleRate !== song.sample_rate) {
        throw new Error(`The song plays at ${song.sample_rate} Hz, and this AudioContext runs at ${context.sampleRate} Hz: make it with { sampleRate: ${song.sample_rate} }`);
      }
      // WEB-7's ring where the page may share memory, else a MessagePort (WEB-10).
      const shared = globalThis.crossOriginIsolated === true && typeof SharedArrayBuffer === "function";
      if (!added.has(context)) added.set(context, context.audioWorklet.addModule(here("./worklet.mjs")));
      await added.get(context);
      const sab = shared ? ring(frames) : null;
      if (!shared && !(frames >= 256 && (frames & (frames - 1)) === 0)) throw new Error(`a ring holds a power of two frames, 256 or more, not ${frames}`);
      const node = new AudioWorkletNode(context, "m2-ring", { numberOfInputs: 0, outputChannelCount: [2], processorOptions: shared ? { ring: sab } : { frames } });
      let port = null;
      if (!shared) {
        const channel = new MessageChannel();
        node.port.postMessage({ port: channel.port2 }, [channel.port2]);
        port = channel.port1;
      }
      node.connect(context.destination);
      const id = next + 1;
      const filled = ask({ op: "play", ring: sab, port, frames, play, seek, from }, port ? [port] : []);
      if (Number.isFinite(from) && from > 0) sent.push({ cmd: "seek" });
      else if (Number.isFinite(seek)) sent.push({ cmd: "seek", beat: seek });
      if (play) sent.push({ cmd: "play" });
      const ended = new Promise((resolve, reject) => ending.set(id, { resolve, reject }));
      // A Worker the watchdog stopped ends no play: nothing waits for this then.
      ended.catch(() => {});
      playing = { node, ring: sab ? new Ring(sab) : null, ended, context };
      try {
        await filled;
      } catch (e) {
        ending.delete(id);
        node.disconnect();
        playing = null;
        throw e;
      }
    },
    async play({ context, from = 0, frames = 4096 }) {
      if (playing) await this.stop();
      return this.start({ context, frames, play: true, from });
    },
    cmd(cmd, { beat, start, end } = {}) {
      const asking = ask({ op: "cmd", cmd, beat, start, end });
      if (!broke) sent.push({ cmd, beat, start, end });
      return asking;
    },
    set(origin, value) {
      return ask({ op: "set", origin, value });
    },
    async feedSong() {
      return (await ask({ op: "feeds" })).song;
    },
    feed(feed, lane, notes) {
      return ask({ op: "feed", feed, lane, notes }, [notes.buffer]);
    },
    async capture(frames) {
      const { left, right, from } = await ask({ op: "capture", frames });
      return [left, right, from];
    },
    on(f) {
      listeners.add(f);
      return () => listeners.delete(f);
    },
    state() {
      return playing?.ring?.counts() ?? null;
    },
    async stop() {
      if (!playing) return null;
      const { node, ring: r, ended } = playing;
      playing = null;
      if (r) r.stop();
      worker.postMessage({ op: "end" });
      try {
        const { written, busy } = await ended;
        return { written, busy };
      } finally {
        node.disconnect();
      }
    },
    close() {
      unwatch();
      worker.terminate();
    },
  };
}
