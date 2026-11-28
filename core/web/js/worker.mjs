// In short: the web engine in a dedicated Worker (WEB-7; the web engine note, decision 1 and track
// `web-chrome`). A Worker's floats are WebAssembly's own, so the engine gives the app's bits here,
// where the AudioWorklet's thread would flush subnormals. player.mjs starts it and sends it
// messages, each with an `id` its answer carries back ({ id, ... }, or { id, error } in words):
//
//   { op: "load", engine }               the engine module, fetched from its URL
//   { op: "open", bundle, integrity, maxBytes, cache }
//                                        a web bundle, fetched and checked (bundle.mjs, WEB-8), given
//                                        to the engine and opened: answers { song } (the manifest's)
//   { op: "render", from, seconds }      a WAV, as song.render: answers { wav } (transferred)
//   { op: "stream", from, frames, block } the stream of `frames` frames from `from`, pulled `block`
//                                        frames at a time, as the worklet pulls them: answers
//                                        { left, right } (transferred; for tests)
//   { op: "play", from, ring }           the song from `from` into the ring (a SharedArrayBuffer,
//                                        ring.mjs), a block at a time, waiting on the worklet's
//                                        count while the ring is full, until the ring is stopped.
//                                        Answers { filled } once the ring has first filled, then
//                                        { stopped, written, busy } (busy: ms spent in the engine)
//
// While it plays the Worker runs nothing else: the ring's state is how it is told to stop.
import { fetchBundle } from "./bundle.mjs";
import { load } from "./engine.mjs";
import { BLOCK, READ, Ring } from "./ring.mjs";

/** The root every bundle's files are given under. */
const ROOT = "/song";
let engine = null;
let song = null;

const ops = {
  async load({ engine: url }) {
    const answer = await fetch(url);
    if (!answer.ok) throw new Error(`Couldn't fetch the engine, ${url}: ${answer.status} ${answer.statusText}`);
    engine = await load(await answer.arrayBuffer());
    return {};
  },
  async open({ bundle, integrity, maxBytes, cache }) {
    song = null;
    const { manifest, files } = await fetchBundle(bundle, { reads: engine.reads(), integrity, maxBytes, cache });
    engine.forget();
    for (const [path, bytes] of files) engine.give(`${ROOT}/${path}`, bytes);
    song = engine.open(ROOT);
    return { song: manifest.song };
  },
  render({ from, seconds }) {
    const wav = opened().render({ from, seconds });
    return [{ wav }, [wav.buffer]];
  },
  stream({ from, frames, block }) {
    const s = opened().play({ from });
    const left = new Float32Array(frames);
    const right = new Float32Array(frames);
    for (let at = 0; at < frames; at += block) {
      const [l, r] = s.next(Math.min(block, frames - at));
      left.set(l, at);
      right.set(r, at);
    }
    return [{ left, right }, [left.buffer, right.buffer]];
  },
  play({ id, from, ring }) {
    const r = new Ring(ring);
    let busy = 0;
    let filled = false;
    try {
      const s = opened().play({ from });
      for (;;) {
        const now = r.counts();
        if (now.stopped) break;
        if (now.filled && !filled) {
          filled = true;
          postMessage({ id, filled: true });
        }
        if (r.room() < BLOCK) {
          // Full: wait for the worklet to read (it notifies READ), or to be stopped (stop()
          // notifies it too). The time limit only looks again; it is no clock of the play.
          Atomics.wait(r.counts32, READ, now.read | 0, 1000);
          continue;
        }
        const t0 = performance.now();
        const [left, right] = s.next(BLOCK);
        r.write(left, right);
        busy += performance.now() - t0;
      }
    } catch (e) {
      // The worklet plays silence from here, and counts nothing.
      r.stop();
      throw e;
    }
    return { stopped: true, written: r.counts().written, busy };
  },
};

function opened() {
  if (!song) throw new Error("No song is open");
  return song;
}

onmessage = async ({ data }) => {
  const { id, op } = data;
  try {
    if (!ops[op]) throw new Error(`no such message: ${op}`);
    if (op !== "load" && !engine) throw new Error("The engine isn't loaded");
    const got = await ops[op](data);
    const [answer, transfer] = Array.isArray(got) ? got : [got, []];
    postMessage({ id, ...answer }, transfer);
  } catch (e) {
    postMessage({ id, error: String(e?.message ?? e) });
  }
};
