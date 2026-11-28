// In short: the page's side of the web engine (WEB-7; the web engine note, track `web-chrome`).
// It starts the engine in a dedicated Worker (worker.mjs), and plays through a ring in a
// SharedArrayBuffer (ring.mjs) that the AudioWorklet (worklet.mjs) copies to the speakers. The
// API `@music2/web` gives a page is track `web-player`'s (web-player.md); this is what it builds on.
//
//   const p = await player({ engine })        the engine module's URL; the Worker loads it
//   const song = await p.open(url, options)   a web bundle, fetched and checked in the Worker
//                                             (bundle.mjs, WEB-8; options: integrity, maxBytes,
//                                             cache): the manifest's `song` ({ name, sample_rate,
//                                             seconds })
//   const wav = await p.render({ from, seconds })  a WAV's bytes, as `m2 render` writes it
//   const [left, right] = await p.stream({ from, frames, block })  the stream's frames (tests)
//   await p.play({ context, from, frames })   plays through `context` (an AudioContext at the
//                                             song's rate) from `from` s, the ring `frames` long
//                                             (4096: 85 ms at 48 kHz); once the ring has filled
//   p.state()                                 { written, read, underruns, filled, stopped }
//   await p.stop()                            { written, busy }: frames the Worker wrote, and the
//                                             ms it spent in the engine
//   p.close()                                 the Worker ended
//
// A page that isn't cross-origin isolated has no SharedArrayBuffer; its `MessagePort` path is
// track `web-player`'s, so `play` refuses it in words for now.
import { Ring, ring } from "./ring.mjs";

const here = (file) => new URL(file, import.meta.url).href;

export async function player({ engine }) {
  const worker = new Worker(here("./worker.mjs"), { type: "module" });
  /** The answers awaited, by id; and the end of a play, once it has filled. */
  const waiting = new Map();
  const ending = new Map();
  let next = 0;
  let broke = null;
  worker.onmessage = ({ data }) => {
    const first = waiting.get(data.id);
    const last = ending.get(data.id);
    const [to, from] = first ? [first, waiting] : last ? [last, ending] : [];
    if (!to) return;
    from.delete(data.id);
    if (data.error) to.reject(new Error(data.error));
    else to.resolve(data);
  };
  worker.onerror = (e) => {
    broke = new Error(`The engine's Worker stopped: ${e.message ?? e}`);
    for (const m of [waiting, ending]) {
      for (const f of m.values()) f.reject(broke);
      m.clear();
    }
  };
  const ask = (message, transfer = []) =>
    new Promise((resolve, reject) => {
      if (broke) return reject(broke);
      const id = ++next;
      waiting.set(id, { resolve, reject });
      worker.postMessage({ ...message, id }, transfer);
    });

  await ask({ op: "load", engine: new URL(engine, globalThis.location?.href).href });
  /** Each context's worklet module, added once. */
  const added = new WeakMap();
  let song = null;
  let playing = null;

  return {
    async open(url, { integrity, maxBytes, cache } = {}) {
      if (playing) await this.stop();
      song = null;
      song = (await ask({ op: "open", bundle: new URL(url, globalThis.location?.href).href, integrity, maxBytes, cache })).song;
      return song;
    },
    async render({ from = 0, seconds } = {}) {
      return (await ask({ op: "render", from, seconds })).wav;
    },
    async stream({ from = 0, frames, block = 128 }) {
      const { left, right } = await ask({ op: "stream", from, frames, block });
      return [left, right];
    },
    async play({ context, from = 0, frames = 4096 }) {
      if (!song) throw new Error("No song is open");
      if (playing) await this.stop();
      if (!globalThis.crossOriginIsolated || typeof SharedArrayBuffer !== "function") {
        throw new Error("This page isn't cross-origin isolated (COOP and COEP headers), so it has no SharedArrayBuffer; playing without one isn't built yet");
      }
      if (context.sampleRate !== song.sample_rate) {
        throw new Error(`The song plays at ${song.sample_rate} Hz, and this AudioContext runs at ${context.sampleRate} Hz: make it with { sampleRate: ${song.sample_rate} }`);
      }
      if (!added.has(context)) added.set(context, context.audioWorklet.addModule(here("./worklet.mjs")));
      await added.get(context);
      const sab = ring(frames);
      const node = new AudioWorkletNode(context, "m2-ring", { numberOfInputs: 0, outputChannelCount: [2], processorOptions: { ring: sab } });
      node.connect(context.destination);
      const id = next + 1;
      const filled = ask({ op: "play", from, ring: sab });
      const ended = new Promise((resolve, reject) => ending.set(id, { resolve, reject }));
      playing = { node, ring: new Ring(sab), ended };
      try {
        await filled;
      } catch (e) {
        ending.delete(id);
        node.disconnect();
        playing = null;
        throw e;
      }
    },
    state() {
      return playing?.ring.counts() ?? null;
    },
    async stop() {
      if (!playing) return null;
      const { node, ring: r, ended } = playing;
      playing = null;
      r.stop();
      try {
        const { written, busy } = await ended;
        return { written, busy };
      } finally {
        node.disconnect();
      }
    },
    close() {
      worker.terminate();
    },
  };
}
