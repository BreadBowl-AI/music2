// The same bits (the web player note, section 5, track `web-bits`; RENDER-33, RENDER-19, WEB-7,
// WEB-10, WEB-11). On a static server of its own, a page opens each of the 13 songs of
// e2e/renders.sha256 from its web bundle (core/web/bundles.sh: `m2 export --web`) through
// @music2/web's `open`, in headless Chrome, and:
//   - play() from beat 0 gives the offline render's f32 bits, bit for bit, for its first 10 s (the
//     whole song when it is shorter): the frames the engine's Worker writes into the ring, captured
//     there, before the worklet and the browser's resampling. Live is the render shifted by the
//     song's latency L, as the engine reports it (RENDER-19): its first L frames are silence;
//   - the offline render's stream from 0 is the record's WAV, each sample as its 24 bits hold it;
//   - render() and render({ from: 4, seconds: 6 }) are the record's two files (26 checks);
//   - all of that on a cross-origin isolated page (the ring a SharedArrayBuffer), and the live
//     check again on one that isn't (a MessagePort, WEB-10).
// They play four at a time, each in its own Worker, through one AudioContext the page makes. Only
// the captured frames are judged, never the clock: a busy machine that underruns changes none.
//
//   node e2e/web-bits.mjs <root> <home> <m2 cli> <engine>     (the `web` kind)
import fs from "node:fs";
import path from "node:path";
import { bundles, check, counts, open, record, serve } from "./weblib.mjs";

const [ROOT, , CLI, ENGINE] = process.argv.slice(2);
if (!fs.existsSync(ENGINE ?? "")) {
  check(false, `the engine module is at ${ENGINE}: build it with cargo build --locked --release --target wasm32-unknown-unknown -p m2-web`);
  process.exit(1);
}
const dir = bundles(CLI, path.join(ROOT, "web-bits"));
const names = fs.readdirSync(dir).sort();
const want = record();
/** How much of each song is played live: 10 s, or the whole song when it is shorter. */
const SECONDS = 10;
/** How many songs play at once, each its own Worker: a tab holds about 125 WebAssembly memories
 * (gap 64), and 13 at once, with their sandboxes, ran out of them in one run. */
const AT_ONCE = 4;
/** How long a batch may take to play its 10 s: a bound on the wait, not a speed. */
const PLAY_MS = 120_000;
const server = await serve({ engine: ENGINE, bundles: dir });
const errors = [];
const { browser, page } = await open(server.url, errors);

/** On page `p`: the songs, `AT_ONCE` at a time (a page script each), each opened, played from beat 0
 * and captured; then each capture held against the offline stream from 0, bit for bit, past the
 * song's latency, for 10 s or the song's whole render (its length, `lengths`, as the isolated run
 * measured it). With `renders`, each stream against its WAV too, and the two renders' SHA-256. */
async function run(p, renders, lengths = {}) {
  const out = { songs: {}, playMs: [] };
  for (let b = 0; b < names.length && !out.error; b += AT_ONCE) {
    const got = await batch(p, names.slice(b, b + AT_ONCE), renders, lengths);
    Object.assign(out.songs, got.songs);
    out.playMs.push(got.playMs);
    [out.isolated, out.error] = [got.isolated, got.error];
  }
  await p.evaluate(async () => {
    for (const c of globalThis.contexts?.values() ?? []) await c.close();
  });
  return out;
}

/** One batch of songs played at once on page `p`, as `run` says. */
async function batch(p, names, renders, lengths) {
  return p.evaluate(
    async (batch, SECONDS, PLAY_MS, renders, lengths) => {
      const hex = async (b) => [...new Uint8Array(await crypto.subtle.digest("SHA-256", b))].map((x) => x.toString(16).padStart(2, "0")).join("");
      const tap = (song) => song[Symbol.for("@music2/web tap")];
      const bits = (a) => new Uint32Array(a.buffer, a.byteOffset, a.length);
      const { open } = await import("/js/index.mjs");
      const out = { isolated: globalThis.crossOriginIsolated, songs: {} };
      globalThis.contexts ??= new Map();
      const contexts = globalThis.contexts;
      const songs = new Map();
      /** The page's own AudioContext at `rate`, running (the suite's Chrome lets sound start
       * without a click), one for every song at that rate. */
      const context = async (rate) => {
        if (!contexts.has(rate)) contexts.set(rate, new AudioContext({ sampleRate: rate }));
        await contexts.get(rate).resume();
        return contexts.get(rate);
      };
      try {
        for (const name of batch) {
          const m = await (await fetch(`/bundles/${name}/m2web.json`)).json();
          const rate = m.song.sample_rate;
          const song = await open(`/bundles/${name}/`, { context: await context(rate) });
          const states = [];
          song.on("state", (s) => states.push(s));
          const late = tap(song).latency;
          if (!Number.isInteger(late) || late < 0) throw new Error(`the engine doesn't tell how late ${name} is: ${late}`);
          songs.set(name, { song, states, late, rate });
        }
        // Each capture armed before its play: from the play's first frame, its latency and 10 s.
        for (const name of batch) {
          const s = songs.get(name);
          s.live = tap(s.song).capture(s.late + SECONDS * s.rate);
        }
        await Promise.all(batch.map((name) => songs.get(name).song.play()));
        const t0 = performance.now();
        let timer;
        const bound = new Promise((_, no) => (timer = setTimeout(() => no(new Error(`${batch.join(", ")} didn't play ${SECONDS} s in ${PLAY_MS / 1000} s`)), PLAY_MS)));
        await Promise.race([Promise.all(batch.map((name) => songs.get(name).live)), bound]);
        clearTimeout(timer);
        out.playMs = performance.now() - t0;
        for (const name of batch) {
          const s = songs.get(name);
          s.song.stop();
          const [left, right, from] = await s.live;
          const got = { late: s.late, rate: s.rate, from, captured: left.length, play: s.states.find((x) => x.why === "play") };
          let whole = null;
          if (renders) {
            whole = new Uint8Array(await (await s.song.render()).wav().arrayBuffer());
            const part = await s.song.render({ from: 4, seconds: 6 });
            Object.assign(got, { whole: await hex(whole), part: await hex(await part.wav().arrayBuffer()) });
          }
          // The song's whole render, in frames: 24-bit stereo after the WAV's header.
          const view = whole && new DataView(whole.buffer);
          let at = 12;
          if (view) {
            while (at + 8 <= view.byteLength && String.fromCharCode(...whole.subarray(at, at + 4)) !== "data") at += 8 + view.getUint32(at + 4, true);
            at += 8;
            got.length = (view.byteLength - at) / 6;
          } else got.length = lengths[name];
          const frames = Math.min(SECONDS * s.rate, got.length);
          got.frames = frames;
          const [sl, sr] = await tap(s.song).stream({ from: 0, frames });
          // Bit for bit: each sample's 32 bits, -0 and NaN's too.
          const [ll, lr, el, er] = [bits(left), bits(right), bits(sl), bits(sr)];
          got.differ = -1;
          for (let i = 0; i < frames && got.differ < 0; i++) if (ll[s.late + i] !== el[i] || lr[s.late + i] !== er[i]) got.differ = i;
          got.early = 0;
          for (let i = 0; i < s.late; i++) if (left[i] !== 0 || right[i] !== 0) got.early++;
          got.peak = 0;
          for (let i = 0; i < frames; i++) got.peak = Math.max(got.peak, Math.abs(sl[i]), Math.abs(sr[i]));
          if (view) {
            // The stream's samples as the WAV holds them (hound's 24-bit writer): clipped at
            // 0 dBFS, times 8,388,607 in f32, rounded half away from zero; against its bytes.
            const held = (x) => {
              const q = Math.fround(Math.min(1, Math.max(-1, x)) * 8388607);
              return q < 0 ? -Math.round(-q) : Math.round(q);
            };
            const int24 = (o) => view.getUint8(o) | (view.getUint8(o + 1) << 8) | (view.getInt8(o + 2) << 16);
            got.wavDiffer = -1;
            for (let i = 0; i < frames && got.wavDiffer < 0; i++) if (held(sl[i]) !== int24(at + 6 * i) || held(sr[i]) !== int24(at + 6 * i + 3)) got.wavDiffer = i;
          }
          out.songs[name] = got;
          await s.song.close();
          songs.delete(name);
        }
      } catch (e) {
        out.error = String(e?.message ?? e);
      } finally {
        for (const s of songs.values()) await s.song.close();
      }
      return out;
    },
    names,
    SECONDS,
    PLAY_MS,
    renders,
    lengths,
  );
}

/** The checks of one page's run. */
function judged(got, isolated) {
  const where = isolated ? "isolated, through the shared ring" : "not isolated, through a MessagePort";
  check(got.isolated === isolated && !got.error, `the page is ${isolated ? "" : "not "}cross-origin isolated, and its 13 songs played${got.error ? `: ${got.error}` : ` (each batch's capture: ${got.playMs.map((ms) => (ms / 1000).toFixed(1)).join(", ")} s)`}`);
  for (const name of names) {
    const s = got.songs[name];
    if (!s) {
      check(false, `${name}: no run`);
      continue;
    }
    const same = s.from === 0 && s.captured === s.late + SECONDS * s.rate && s.frames > 0 && s.differ === -1 && s.early === 0 && s.play?.beat === 0 && s.play.isolated === isolated;
    const sound = s.peak > 0 || name === "templates-empty";
    check(
      same && sound,
      `${name}: live from beat 0, ${where}, is the offline render's f32 bits for ${(s.frames / s.rate).toFixed(2)} s (of its ${(s.length / s.rate).toFixed(2)} s), once shifted by its latency, ${s.late} frames` +
        (same ? "" : `: from frame ${s.from}, ${s.captured} captured, frame ${s.differ} differs, ${s.early} early frames not silent, play at ${JSON.stringify(s.play)}`) +
        (sound ? "" : ": silent"),
    );
    if (!isolated) continue;
    const wav = s.wavDiffer === -1;
    check(wav, `${name}: that stream from 0 is the record's WAV, each sample as its 24 bits hold it${wav ? "" : `: frame ${s.wavDiffer} differs`}`);
    for (const [file, sha] of [[`${name}.wav`, s.whole], [`${name}-from4-for6.wav`, s.part]]) {
      check(want.get(file) === sha, `${file}, from song.render(), is the record's${want.get(file) === sha ? "" : `: ${sha}, the record ${want.get(file) ?? "none"}`}`);
    }
  }
}

try {
  const isolated = await run(page, true);
  judged(isolated, true);
  const late = names.filter((n) => isolated.songs[n]?.late > 0);
  check(late.length > 0, `a song is late, so the shift is tested: ${late.map((n) => `${n}, ${isolated.songs[n].late} frames`).join("; ") || "none"}`);

  const plain = await browser.newPage();
  plain.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  plain.on("pageerror", (e) => errors.push(String(e)));
  plain.on("workercreated", (w) => w.on("console", (m) => m.type() === "error" && errors.push(`Worker: ${m.text()}`)));
  await plain.goto(`${server.url}/plain/`);
  const lengths = Object.fromEntries(names.map((n) => [n, isolated.songs[n]?.length]));
  judged(await run(plain, false, lengths), false);

  check(errors.length === 0, `no error on the pages or in their Workers${errors.length ? `: ${errors.join(" | ")}` : ""}`);
} finally {
  await browser.close();
  await server.stop();
}
const { pass, fail } = counts();
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
