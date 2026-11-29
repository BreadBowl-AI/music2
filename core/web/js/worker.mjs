// In short: the web engine in a dedicated Worker (WEB-7; the web engine note, decision 1 and track
// `web-chrome`). A Worker's floats are WebAssembly's own, so the engine gives the app's bits here,
// where the AudioWorklet's thread would flush subnormals. The song plays as the app plays it, by
// its live engine (WEB-11): transport commands at the next block line, a control's cells written
// as a SetCell (WEB-13). player.mjs starts it and sends it messages, each with an `id` its answer
// carries back ({ id, ... }, or { id, error } in words):
//
//   { op: "load", engine }               the engine module, fetched from its URL
//   { op: "open", bundle, integrity, maxBytes, cache }
//                                        a web bundle, fetched and checked (bundle.mjs, WEB-8), given
//                                        to the engine and opened, ready to play: answers { song,
//                                        manifest, controls, latency } (latency: how late it
//                                        plays, in frames, RENDER-19). Meanwhile { id, progress: [done,
//                                        total] }, in bytes, as they come
//   { op: "abort", of }                  stops the open `of`: "Opening the song was stopped."
//   { op: "render", from, seconds }      a WAV, as song.render: answers { wav } (transferred)
//   { op: "stream", from, frames, block } the offline render's stream of `frames` frames from
//                                        `from` s, pulled `block` frames at a time: answers
//                                        { left, right } (transferred; for tests)
//   { op: "play", ring | port, frames, play, seek, from }
//                                        the song as it plays, into the ring (a SharedArrayBuffer,
//                                        ring.mjs) or a MessagePort to the worklet, `frames` long,
//                                        a block at a time, waiting on the worklet while it is
//                                        full, until "end"; `seek` (a beat, or `from` seconds) and
//                                        `play` are its first block's commands. Answers { filled } once the ring
//                                        has first filled, then, at the end, { stopped, written,
//                                        busy } (busy: ms spent in the engine)
//   { op: "end" }                        ends the play: the ring stopped
//   { op: "cmd", cmd, beat, start, end } a transport command ("play", "stop", "seek", "loop"; a
//                                        loop without `start` is none), at the next block line;
//                                        with no play running, applied at once, by a block
//                                        rendered while stopped. Answers {}
//   { op: "set", origin, value }         a control's cells: answers { at }, the frame of the play
//                                        (its ring's count) whose block line it is heard from
//   { op: "feeds" }                      what a page's feeds need of the song (WEB-14): answers
//                                        { song }: its arrangement, rate and the parts that aren't
//                                        tracks
//   { op: "feed", feed, lane, notes }    a feed's notes (a Float64Array, four numbers a note)
//                                        into its lane's feed half at the next block line (FEED-2,
//                                        WEB-14): answers { heard, silent, at }, `heard` false when
//                                        the lane plays nowhere, `at` as set's
//   { op: "capture", frames }            the next `frames` frames the play makes, as they go into
//                                        the ring: answers { left, right, from }, `from` the
//                                        play's frame it starts at (for tests)
//
// And, unasked: { event: "state", state } for each command applied (`why`: play, stop, seek,
// loop), the song's end (ended) and, while it plays, once every 100 ms of song heard (time);
// { event: "fault", fault } for each sound that stopped (WEB-12); and, while the stream runs, once
// every 50 ms of song the worklet reads, { event: "heard", heard: { beat, playing, loop, cmds } }:
// where it is heard, and how many transport commands were applied by then (WEB-14).
import { fetchBundle } from "./bundle.mjs";
import { load } from "./engine.mjs";
import { BLOCK, PortWriter, Shared } from "./ring.mjs";

/** The root every bundle's files are given under. */
const ROOT = "/song";
const CMDS = { play: 0, stop: 1, seek: 2, loop: 3 };
let engine = null;
let song = null;
let live = null;
let rate = 48000;
/** The opens under way, by id: what stops each. */
const opening = new Map();
/** The play running: its ring's writer. */
let playing = null;
/** Frames the play running has made (its ring's count), and the commands given since the last
 * block. */
let made = 0;
let given = [];
/** The last blocks made, [end, heard after it, playing, loop, applied], to place what the worklet
 * reads. */
const history = [];
let told = 0;
/** Where the worklet was when its place was last told to the page's feeds (WEB-14). */
let toldFeeds = 0;
/** The transport commands applied so far, the song's end's Stop among them: the page's feeds pass
 * over a place told from before the last command they sent (WEB-14). */
let applied = 0;
let underruns = 0;
let capture = null;

/** A state, as WEB-12 says it, at transport frame `frame`. */
function state(why, frame, s) {
  const { beat, bar, seconds } = live.at(frame);
  return { why, playing: s.playing, beat, bar, seconds, loop: s.loop, underruns };
}

/** One block of the song: into the ring and the capture, and the states it gives. */
function block(writer) {
  const s = live.step();
  for (const why of given) postMessage({ event: "state", state: state(why, s.line, s) });
  applied += given.length;
  given = [];
  if (s.ended) {
    applied += 1;
    postMessage({ event: "state", state: state("ended", s.line, s) });
  }
  // A block rendered while no play runs goes nowhere, and counts as no frame of a play.
  if (!writer) return;
  writer.write(s.left, s.right);
  if (capture) {
    const n = Math.min(BLOCK, capture.left.length - capture.at);
    capture.left.set(s.left.subarray(0, n), capture.at);
    capture.right.set(s.right.subarray(0, n), capture.at);
    capture.at += n;
    if (capture.at === capture.left.length) {
      const { id, left, right, from } = capture;
      capture = null;
      postMessage({ id, left, right, from }, [left.buffer, right.buffer]);
    }
  }
  made += BLOCK;
  history.push([made, s.heard, s.playing, s.loop, applied]);
  if (history.length > 1024) history.splice(0, history.length - 1024);
  if (made % (16 * BLOCK) === 0) for (const fault of live.faults()) postMessage({ event: "fault", fault });
}

/** While it plays, where the worklet is: a `time` state once every 100 ms of song it has read;
 * and, for the page's feeds, once every 50 ms, stopped or not (WEB-14). */
function look(read) {
  if (read - toldFeeds >= rate / 20) {
    toldFeeds = read;
    const h = history.find(([end]) => end > read);
    if (h) {
      const [end, heard, playing, loop, cmds] = h;
      const frame = playing ? Math.max(0, heard - (end - read)) : heard;
      postMessage({ event: "heard", heard: { beat: live.at(frame).beat, playing, loop, cmds } });
    }
  }
  if (read - told < rate / 10) return;
  told = read;
  const h = history.find(([end]) => end > read);
  if (!h || !h[2]) return;
  const [end, heard, , loop] = h;
  postMessage({ event: "state", state: state("time", Math.max(0, heard - (end - read)), { playing: true, loop }) });
}

/** A transport command for the next block line, told once applied. */
function command({ cmd, beat, start, end }) {
  if (cmd === "loop" && start === undefined) live.cmd(4);
  else live.cmd(CMDS[cmd], cmd === "seek" ? beat : start, end);
  given.push(cmd);
}

function opened() {
  if (!song) throw new Error("No song is open");
  return song;
}

const ops = {
  async load({ engine: url }) {
    const answer = await fetch(url);
    if (!answer.ok) throw new Error(`Couldn't fetch the engine, ${url}: ${answer.status} ${answer.statusText}`);
    engine = await load(await answer.arrayBuffer());
    return {};
  },
  async open({ id, bundle, integrity, maxBytes, cache }) {
    if (playing) throw new Error("A song is playing: end it first");
    song = null;
    live = null;
    const stop = new AbortController();
    opening.set(id, stop);
    try {
      const progress = (done, total) => postMessage({ id, progress: [done, total] });
      const { manifest, files } = await fetchBundle(bundle, { reads: engine.reads(), integrity, maxBytes, cache, signal: stop.signal, progress });
      engine.forget();
      for (const [path, bytes] of files) engine.give(`${ROOT}/${path}`, bytes);
      song = engine.open(ROOT);
      live = song.live();
      rate = manifest.song.sample_rate;
      [made, given, told, toldFeeds, applied, underruns, capture] = [0, [], 0, 0, 0, 0, null];
      history.length = 0;
      const controls = files.find(([p]) => p === "controls.json")?.[1];
      return { song: manifest.song, manifest, controls: controls ? JSON.parse(new TextDecoder().decode(controls)) : { controls: [] }, latency: live.latency() };
    } finally {
      opening.delete(id);
    }
  },
  abort({ of }) {
    opening.get(of)?.abort();
    return {};
  },
  render({ from, seconds }) {
    const wav = opened().render({ from, seconds });
    return [{ wav }, [wav.buffer]];
  },
  stream({ from, frames, block: size }) {
    const s = opened().play({ from });
    const left = new Float32Array(frames);
    const right = new Float32Array(frames);
    for (let at = 0; at < frames; at += size) {
      const [l, r] = s.next(Math.min(size, frames - at));
      left.set(l, at);
      right.set(r, at);
    }
    return [{ left, right }, [left.buffer, right.buffer]];
  },
  async play({ id, ring, port, frames, play, seek, from }) {
    opened();
    if (playing) throw new Error("The song is playing already");
    const writer = ring ? new Shared(ring) : new PortWriter(port, frames);
    playing = writer;
    [made, told, toldFeeds] = [0, 0, 0];
    history.length = 0;
    if (capture?.at === 0) capture.from = 0;
    if (Number.isFinite(from) && from > 0) seek = live.at(Math.round(from * rate)).beat;
    if (Number.isFinite(seek)) command({ cmd: "seek", beat: seek });
    if (play) command({ cmd: "play" });
    let busy = 0;
    let filled = false;
    try {
      for (;;) {
        const now = writer.counts();
        if (now.stopped) break;
        underruns = now.underruns;
        look(now.read);
        if (now.filled && !filled) {
          filled = true;
          postMessage({ id, filled: true });
        }
        if (writer.room() < BLOCK) {
          // Full: wait for the worklet to read, or to be stopped. Messages are heard meanwhile.
          await writer.wait();
          continue;
        }
        const t0 = performance.now();
        block(writer);
        busy += performance.now() - t0;
      }
    } catch (e) {
      // The worklet plays silence from here, and counts nothing.
      writer.stop();
      throw e;
    } finally {
      playing = null;
    }
    return { stopped: true, written: writer.counts().written, busy };
  },
  end() {
    playing?.stop();
    return {};
  },
  cmd(m) {
    opened();
    command(m);
    // No play running: the engine runs a block while stopped, so the command is applied now.
    if (!playing) block(null);
    return {};
  },
  feeds() {
    return { song: opened().forFeeds() };
  },
  feed({ feed, lane, notes }) {
    opened();
    return { ...live.feed(feed, lane, notes), at: made };
  },
  set({ origin, value }) {
    opened();
    live.set(origin, value);
    return { at: made };
  },
  capture({ id, frames }) {
    opened();
    capture = { id, left: new Float32Array(frames), right: new Float32Array(frames), at: 0, from: made };
    return null;
  },
};

onmessage = async ({ data }) => {
  const { id, op } = data;
  try {
    if (!ops[op]) throw new Error(`no such message: ${op}`);
    if (op !== "load" && !engine) throw new Error("The engine isn't loaded");
    const got = await ops[op](data);
    // A capture answers once it is full.
    if (got === null) return;
    const [answer, transfer] = Array.isArray(got) ? got : [got, []];
    postMessage({ id, ...answer }, transfer);
  } catch (e) {
    postMessage({ id, error: String(e?.message ?? e) });
  }
};
