// @music2/web's API (the web player note, track `web-player`; WEB-9 to WEB-13). On static servers
// of its own, a page imports core/web/js/index.mjs and opens templates/starter's web bundle with
// `open`, in headless Chrome with the browser's default autoplay rule (a sound starts only from a
// click or a key press: `--autoplay-policy=user-gesture-required`; the suites before this one turn
// it off). Puppeteer's click is a real input event, so it gives the page user activation; the
// suite's own scripts run with none (CDP's Runtime.evaluate, `userGesture: false`):
//   - a browser without AudioWorkletNode is refused at open, in words; `progress` comes from the
//     Worker, to the whole bundle's bytes; `signal` stops the downloads (a file the server never
//     sends is let go);
//   - the song's name, rate, length, tracks and controls are the manifest's and controls.json's;
//   - play() outside a click is refused in words, and from a click it plays through the worklet;
//   - a setting, an id the song hasn't, a value that isn't a number, a seek to no beat and a loop
//     that isn't one are each refused in words;
//   - a `set` before play() is the app's song with that value: the live stream's f32 frames are
//     those of the same song with the value written by `m2 set`, exported and rendered; a `set`
//     while playing changes the frames from the next block line, none before it;
//   - stop, seek and loop each come back as a state with its beat; a loop's beats stay in it and
//     wrap; the song ends (`ended`) and plays again from beat 0; a seek costs a block, measured
//     against the replay a seek used to be;
//   - render() is the record's file, from the song and from 4 s for 6 s;
//   - a page that isn't cross-origin isolated plays through a MessagePort, the same frames;
//   - a bundle on another origin opens when it sends CORS headers, and is refused in words when not;
//   - after close(), a call is refused in words; no error on the page or in a Worker.
//
//   node e2e/web-player.mjs <root> <home> <m2 cli> <engine>     (the `web` kind)
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import puppeteer from "puppeteer-core";
import { real } from "./chrome.mjs";
import { REPO, bundles, check, counts, record } from "./weblib.mjs";

const [ROOT, , CLI, ENGINE] = process.argv.slice(2);
if (!fs.existsSync(ENGINE ?? "")) {
  check(false, `the engine module is at ${ENGINE}: build it with cargo build --locked --release --target wasm32-unknown-unknown -p m2-web`);
  process.exit(1);
}
const dir = bundles(CLI, path.join(ROOT, "web-player"), ["templates/starter"]);
const STARTER = "templates-starter";
const QUIET = "starter-quiet";
/** The control the suite turns: the song's limiter's level in, a step (not smooth), heard at once. */
const DB = "song.ts#1/@db";

// The app's song with that value: a copy of the starter, its limiter's db written -6 by `m2 set`,
// exported as any bundle is (core/web/bundles.sh's way, with a scratch HOME).
{
  const fx = path.join(ROOT, "web-player", "fx", "starter");
  const home = path.join(ROOT, "web-player", "fx", "home");
  if (fs.existsSync(home)) execFileSync("chmod", ["-R", "u+w", home]);
  fs.rmSync(path.dirname(fx), { recursive: true, force: true });
  fs.mkdirSync(home, { recursive: true });
  fs.cpSync(path.join(REPO, "templates/starter"), fx, { recursive: true });
  const env = { ...process.env, HOME: home, M2_AUDIO: "none", M2_MIDI: "none", M2_STD: path.join(REPO, "std"), M2_PACKS: path.join(REPO, "packs") };
  execFileSync(CLI, ["set", fx, DB, "-6"], { env, stdio: ["ignore", "ignore", "inherit"] });
  execFileSync(CLI, ["export", fx, "--web", path.join(dir, QUIET)], { env, stdio: ["ignore", "ignore", "inherit"] });
  // m2 installs the packs music2 ships into the scratch HOME's store, read-only (PACK-6, PACK-16).
  execFileSync("chmod", ["-R", "u+w", home]);
}
const MANIFEST = JSON.parse(fs.readFileSync(path.join(dir, STARTER, "m2web.json")));
const CONTROLS = JSON.parse(fs.readFileSync(path.join(dir, STARTER, "controls.json")));
const TOTAL = fs.statSync(path.join(dir, STARTER, "m2web.json")).size + MANIFEST.files.reduce((a, f) => a + f.size, 0);
const want = record();

const isolated = { "Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp" };
const TYPES = { ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm" };
const PAGE = "<!doctype html><title>m2 web-player</title><button id=go>Play</button>";
/** Requests held for good, by path: what `signal` must let go of. */
const held = [];
/** A static server: the page at / (cross-origin isolated) and /plain/ (not), the glue and the engine
 * module at /js/, the bundles at /bundles/ and, at /slow/, the starter with an ir.json never sent.
 * With `cors`, the bundles at /cors/ with Access-Control-Allow-Origin and at /nocors/ without. */
async function server({ cors = false } = {}) {
  const s = http.createServer((req, res) => {
    const url = decodeURIComponent(new URL(req.url, "http://x").pathname);
    const send = (status, headers, body) => res.writeHead(status, headers).end(body);
    if (url.split("/").includes("..")) return send(400, {});
    if (!cors && url === "/") return send(200, { ...isolated, "Content-Type": "text/html" }, PAGE);
    if (!cors && url === "/plain/") return send(200, { "Content-Type": "text/html" }, PAGE);
    if (!cors && url === "/held") return send(200, { ...isolated, "Content-Type": "text/plain" }, String(held.length));
    let file = null;
    let headers = cors ? {} : isolated;
    if (!cors && url === "/js/engine.wasm") file = ENGINE;
    else if (!cors && url.startsWith("/js/")) file = path.join(REPO, "core/web/js", url.slice(4));
    else if (!cors && url.startsWith("/bundles/")) file = path.join(dir, url.slice(9));
    else if (!cors && url.startsWith("/slow/")) {
      if (url.endsWith("/ir.json")) {
        const h = { url, closed: false };
        res.on("close", () => (h.closed = true));
        held.push(h);
        return res.writeHead(200, { ...isolated, "Content-Type": "application/json" });
      }
      file = path.join(dir, url.slice(6));
    } else if (cors && url.startsWith("/cors/")) [file, headers] = [path.join(dir, url.slice(6)), { "Access-Control-Allow-Origin": "*" }];
    else if (cors && url.startsWith("/nocors/")) file = path.join(dir, url.slice(8));
    if (!file || !fs.existsSync(file) || !fs.statSync(file).isFile()) return send(404, headers);
    const body = fs.readFileSync(file);
    send(200, { ...headers, "Content-Type": TYPES[path.extname(file)] ?? "application/octet-stream", "Content-Length": body.length }, body);
  });
  await new Promise((r) => s.listen(0, "127.0.0.1", r));
  return {
    url: `http://127.0.0.1:${s.address().port}`,
    host: `127.0.0.1:${s.address().port}`,
    stop: () =>
      new Promise((r) => {
        s.close(r);
        s.closeAllConnections();
      }),
  };
}
const main = await server();
const other = await server({ cors: true });

const errors = [];
const browser = await puppeteer.launch({ executablePath: real, args: ["--no-sandbox", "--autoplay-policy=user-gesture-required"] });
/** `f(...args)` run in page `p`, its answer: with no user activation, as a script of the page's own
 * runs (puppeteer's evaluate gives one, as a click does). */
const sessions = new Map();
async function ev(p, f, ...args) {
  if (!sessions.has(p)) sessions.set(p, await p.createCDPSession());
  const expression = `(${f.toString()})(...${JSON.stringify(args)})`;
  const r = await sessions.get(p).send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true, userGesture: false });
  if (r.exceptionDetails) throw new Error(r.exceptionDetails.exception?.description ?? r.exceptionDetails.text);
  return r.result.value;
}
/** A page at `at`, its console's errors and its Workers' in `errors`, with the page's helpers. */
async function page(at) {
  const p = await browser.newPage();
  p.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  p.on("pageerror", (e) => errors.push(String(e)));
  p.on("workercreated", (w) => w.on("console", (m) => m.type() === "error" && errors.push(`Worker: ${m.text()}`)));
  await p.goto(at);
  await ev(p, () => {
    // Every state each song tells, and a bounded wait for one.
    globalThis.states = [];
    globalThis.listen = (song) => song.on("state", (s) => globalThis.states.push({ ...s, at: performance.now() }));
    globalThis.until = async (f, ms = 5000) => {
      const t0 = performance.now();
      for (;;) {
        const got = f();
        if (got) return got;
        if (performance.now() - t0 > ms) return null;
        await new Promise((r) => setTimeout(r, 10));
      }
    };
    globalThis.said = (f) => {
      try {
        f();
        return "no refusal";
      } catch (e) {
        return String(e?.message ?? e);
      }
    };
    // What the tap of a song (its engine's Worker, for music2's own suites) gives.
    globalThis.tap = (song) => song[Symbol.for("@music2/web tap")];
  });
  return p;
}
/** Click the page's button, whose handler calls `song.play()` (`twice`, two at once): its answer,
 * "" when it played. */
async function click(p, song = "song", twice = false) {
  await ev(p, (song, twice) => {
    globalThis.played = null;
    document.querySelector("#go").onclick = () => {
      const s = globalThis[song];
      globalThis.played = Promise.all(twice ? [s.play(), s.play()] : [s.play()]).then(
        () => "",
        (e) => String(e?.message ?? e),
      );
    };
  }, song, twice);
  await p.click("#go");
  return ev(p, () => globalThis.until(() => globalThis.played, 5000).then(() => globalThis.played));
}
/** The first frame at which two runs of frames differ, comparing `n` of them: -1 when none does. */
const differ = `(a, b, n, ao = 0, bo = 0) => {
  for (let i = 0; i < n; i++) if (Object.is(a[0][ao + i], b[0][bo + i]) === false || Object.is(a[1][ao + i], b[1][bo + i]) === false) return i;
  return -1;
}`;

try {
  const p = await page(`${main.url}/`);
  const scope = await ev(p, () => ({ isolated: globalThis.crossOriginIsolated, activation: navigator.userActivation?.isActive }));
  check(scope.isolated && scope.activation === false, `the page is cross-origin isolated, and has no user activation before a click (${JSON.stringify(scope)})`);

  // WEB-9: what a browser must have, refused before anything is fetched.
  const noWorklet = await ev(p, async () => {
    const saved = globalThis.AudioWorkletNode;
    delete globalThis.AudioWorkletNode;
    try {
      const { open } = await import("/js/index.mjs");
      await open("/bundles/templates-starter/");
      return "it opened";
    } catch (e) {
      return String(e?.message ?? e);
    } finally {
      globalThis.AudioWorkletNode = saved;
    }
  });
  check(noWorklet === "This browser can't play music2 songs: it has no AudioWorklet.", `a browser without AudioWorkletNode is refused at open: "${noWorklet}"`);

  // WEB-9: `signal` stops the downloads in the Worker; `progress` comes from it.
  const stopped = await ev(p, async () => {
    const { open } = await import("/js/index.mjs");
    const c = new AbortController();
    const was = new AbortController();
    was.abort();
    const before = await open("/bundles/templates-starter/", { signal: was.signal }).then(
      () => "it opened",
      (e) => String(e?.message ?? e),
    );
    // ir.json never comes: only the signal can end this open. Aborted once the server holds it.
    const opening = open("/slow/templates-starter/", { cache: false, signal: c.signal }).then(
      () => "it opened",
      (e) => String(e?.message ?? e),
    );
    for (let i = 0; i < 500 && (await (await fetch("/held")).text()) === "0"; i++) await new Promise((r) => setTimeout(r, 10));
    c.abort();
    const during = await opening;
    return { before, during };
  });
  const letGo = await new Promise((r) => {
    const t0 = Date.now();
    const look = () => (held.length && held.every((h) => h.closed) ? r(true) : Date.now() - t0 > 5000 ? r(false) : setTimeout(look, 10));
    look();
  });
  check(stopped.before === "Opening the song was stopped." && stopped.during === "Opening the song was stopped.", `an aborted signal stops the open, before it and during the downloads, in words: ${JSON.stringify(stopped)}`);
  check(letGo, `the download the signal stopped is let go by the Worker (${held.length} held, ${held.filter((h) => h.closed).length} closed)`);

  const opened = await ev(p, async () => {
    const { open } = await import("/js/index.mjs");
    const progress = [];
    try {
      globalThis.song = await open("/bundles/templates-starter/", { cache: false, progress: (done, total) => progress.push([done, total]) });
      globalThis.listen(globalThis.song);
      const s = globalThis.song;
      return { name: s.name, sampleRate: s.sampleRate, seconds: s.seconds, tracks: s.tracks, controls: s.controls, progress };
    } catch (e) {
      return { error: String(e?.message ?? e) };
    }
  });
  check(!opened.error, `the starter's bundle opens through @music2/web's open${opened.error ? `: ${opened.error}` : ""}`);
  const last = opened.progress?.at(-1) ?? [];
  check(
    opened.progress?.length > 1 && last[0] === TOTAL && last[1] === TOTAL && opened.progress.every(([d], i, a) => i === 0 || d >= a[i - 1][0]),
    `progress comes from the Worker as the bytes come, to the whole bundle's ${TOTAL}: ${opened.progress?.length} calls, the last ${JSON.stringify(last)}`,
  );
  const meta = opened.name === MANIFEST.song.name && opened.sampleRate === MANIFEST.song.sample_rate && opened.seconds === MANIFEST.song.seconds;
  check(meta, `its name, rate and length are the manifest's: ${opened.name}, ${opened.sampleRate} Hz, ${opened.seconds} s`);
  const tracksSame = JSON.stringify(opened.tracks) === JSON.stringify(MANIFEST.tracks.map(({ key, label, lanes, feed }) => ({ key, label, lanes, feed })));
  check(tracksSame, `its tracks are the manifest's: ${opened.tracks?.map((t) => t.key).join(", ")}`);
  const fields = ({ id, label, unit, value, range, log, default: d }) => ({ id, label, unit, value, range, log, default: d });
  const controlsSame = JSON.stringify(opened.controls) === JSON.stringify(CONTROLS.controls.map(fields));
  check(controlsSame && opened.controls.length > 0, `its controls are controls.json's ${CONTROLS.controls.length}, each id, label, unit, value, range, log and default`);

  // WEB-10, WEB-11, WEB-13: what is refused in words.
  const refused = await ev(p, async () => {
    const s = globalThis.song;
    const play = await s.play().then(
      () => "it played",
      (e) => String(e?.message ?? e),
    );
    return {
      play,
      setting: globalThis.said(() => s.set("tracks/bass.ts#1/@voices", 8)),
      unknown: globalThis.said(() => s.set("tracks/bass.ts#9/@cutoff", 600)),
      word: globalThis.said(() => s.set("tracks/bass.ts#3/0", "abc")),
      nan: globalThis.said(() => s.set("tracks/bass.ts#3/0", Number.NaN)),
      seek: globalThis.said(() => s.seek(-1)),
      loop: globalThis.said(() => s.loop({ start: 4, end: 2 })),
      states: globalThis.states.length,
    };
  });
  check(refused.play === "The browser starts sound only after a click or a key press on the page: call play() from one.", `play() outside a click is refused in words: "${refused.play}"`);
  check(refused.setting === "`voices` decides what is built, so changing it needs the song's code, which a web bundle doesn't carry.", `a setting is refused in words: "${refused.setting}"`);
  check(refused.unknown === "This song has no control tracks/bass.ts#9/@cutoff.", `an id the song hasn't is refused in words: "${refused.unknown}"`);
  check(
    refused.word === "tracks/bass.ts#3/0 takes a number, not abc." && refused.nan === "tracks/bass.ts#3/0 takes a number, not NaN.",
    `a value that isn't a number is refused in words: "${refused.word}", "${refused.nan}"`,
  );
  check(refused.seek === "seek takes a beat: a number, 0 or more, not -1.", `a seek to no beat is refused in words: "${refused.seek}"`);
  check(refused.loop === "A loop is { start, end } in beats, 0 or more, with start before end; or null for none.", `a loop that isn't one is refused in words: "${refused.loop}"`);
  check(refused.states === 0, `nothing refused moved the transport: ${refused.states} states`);

  // WEB-13: the same song with the value written in its code, rendered by its own engine: the frames
  // the set must give, and the starter's own.
  const FRAMES = 8 * 48000;
  const ref = await ev(p, async (frames) => {
    const { open } = await import("/js/index.mjs");
    try {
      const q = await open("/bundles/starter-quiet/");
      globalThis.quiet = await globalThis.tap(q).stream({ from: 0, frames });
      await q.close();
      globalThis.plain = await globalThis.tap(globalThis.song).stream({ from: 0, frames });
      return "";
    } catch (e) {
      return String(e?.message ?? e);
    }
  }, FRAMES);
  check(ref === "", `the song with ${DB} written -6 by m2 set renders in its own Worker${ref ? `: ${ref}` : ""}`);

  // A set before play(), then play() from a click: the live stream from its first frame.
  const CAPTURE = 4 * 48000;
  await ev(p, 
    (db, frames) => {
      globalThis.song.set(db, -6);
      globalThis.first = globalThis.tap(globalThis.song).capture(frames);
    },
    DB,
    CAPTURE,
  );
  const played = await click(p);
  check(played === "", `play() from a click plays${played ? `: ${played}` : ""}`);
  const start = await ev(p, async (differ) => {
    const d = eval(differ);
    const play = await globalThis.until(() => globalThis.states.find((s) => s.why === "play"));
    const time = await globalThis.until(() => globalThis.states.find((s) => s.why === "time"), 3000);
    const [left, right, from] = await globalThis.first;
    return {
      play,
      time,
      context: globalThis.tap(globalThis.song).context?.state,
      from,
      quiet: d([left, right], globalThis.quiet, left.length),
      plain: d([left, right], globalThis.plain, left.length),
      sounds: left.some((x) => x !== 0),
      value: globalThis.song.controls.find((c) => c.id === "song.ts#1/@db").value,
    };
  }, differ);
  check(start.play?.playing === true && start.play.beat === 0 && start.play.bar === 1, `the state says play, at beat 0 of bar 1: ${JSON.stringify(start.play)}`);
  check(start.time?.playing === true && start.time.beat > 0 && start.time.isolated === true, `then where it is heard, isolated: ${JSON.stringify(start.time)}`);
  check(start.context === "running", `its AudioContext runs: ${start.context}`);
  check(start.from === 0 && start.sounds && start.quiet === -1, `with ${DB} set to -6 before play(), the live stream's first ${CAPTURE} frames are the f32 frames of the song with -6 written by m2 set${start.quiet === -1 ? "" : `: frame ${start.quiet} differs`}`);
  check(start.plain >= 0 && start.value === -6, `and not the starter's own (frame ${start.plain} differs); the control's value is the one set: ${start.value}`);

  // A set while it plays: heard from the next block line, and not a frame before.
  const mid = await ev(p, 
    async (db, differ) => {
      const d = eval(differ);
      const t = globalThis.tap(globalThis.song);
      await globalThis.until(() => globalThis.states.filter((s) => s.why === "time").at(-1)?.seconds > 1.5);
      const capture = t.capture(48000);
      // Once the worklet has played on from there, the capture holds frames from before the set.
      const told = globalThis.states.length;
      await globalThis.until(() => globalThis.states.slice(told).some((s) => s.why === "time"));
      const read = t.state().read;
      globalThis.song.set(db, 0);
      const { at } = await t.lastSet;
      const [left, right, from] = await capture;
      const before = at - from;
      const n = Math.min(left.length - before, 128);
      return {
        at,
        from,
        read,
        same: d([left, right], globalThis.quiet, before, 0, from),
        next: d([left, right], globalThis.quiet, n, before, at),
        block: at % 128,
      };
    },
    DB,
    differ,
  );
  check(mid.at > mid.from && mid.block === 0 && mid.same === -1, `a set while playing is heard at a block line, ${mid.at} (frame ${mid.at - mid.from} of the capture): every frame before it is as before`);
  check(mid.next >= 0 && mid.next < 128, `and the block from that line changes: its frame ${mid.next} differs`);
  const latency = ((mid.at - mid.read) / 48000) * 1000;
  // The Worker is never more than the ring's 4,096 frames ahead of the worklet, and a set lands at
  // the next block line it makes.
  check(mid.at > mid.read && mid.at - mid.read <= 4096 + 128, `measured: the set reached the engine ${mid.at - mid.read} frames ahead of what the worklet was playing (${latency.toFixed(1)} ms, the ring between them)`);

  // WEB-11, WEB-12: stop, seek and loop, each as a state with its beat.
  const moves = await ev(p, async () => {
    const s = globalThis.song;
    const next = (why, from) => globalThis.until(() => globalThis.states.slice(from).find((x) => x.why === why));
    let n = globalThis.states.length;
    s.stop();
    const stop = await next("stop", n);
    n = globalThis.states.length;
    let t0 = performance.now();
    s.seek(8);
    const seekStopped = await next("seek", n);
    const stoppedMs = performance.now() - t0;
    // The replay a seek used to be: the stream from 12.4 s (beat 24), made again from 0. Measured
    // while stopped, as it holds the Worker.
    t0 = performance.now();
    await globalThis.tap(s).stream({ from: 12.4, frames: 128 });
    const replay = performance.now() - t0;
    return { stop, seekStopped, stoppedMs, replay };
  });
  check(moves.stop?.playing === false && moves.stop.beat > 0, `stop() comes back as a state, stopped, at its beat: ${JSON.stringify(moves.stop)}`);
  check(moves.seekStopped?.playing === false && Math.abs(moves.seekStopped.beat - 8) < 1e-3, `seek(8) while stopped comes back at beat 8: ${JSON.stringify(moves.seekStopped)}`);
  const again = await click(p);
  const moving = await ev(p, async () => {
    const s = globalThis.song;
    const next = (why, from) => globalThis.until(() => globalThis.states.slice(from).find((x) => x.why === why));
    const play = await next("play", globalThis.states.findLastIndex((x) => x.why === "seek"));
    await globalThis.until(() => globalThis.states.filter((x) => x.why === "time").at(-1)?.beat > 9);
    let n = globalThis.states.length;
    const t0 = performance.now();
    s.seek(24);
    const seek = await next("seek", n);
    const ms = performance.now() - t0;
    n = globalThis.states.length;
    s.loop({ start: 4, end: 8 });
    const loop = await next("loop", n);
    s.seek(5);
    await next("seek", n);
    // What the worklet plays reaches the seek a ring later: from the first beat heard in the loop.
    const m = globalThis.states.length;
    await new Promise((r) => setTimeout(r, 3000));
    const heard = globalThis.states.slice(m).filter((x) => x.why === "time").map((x) => x.beat);
    const times = heard.slice(Math.max(0, heard.findIndex((b) => b >= 4 && b < 8)));
    n = globalThis.states.length;
    s.loop(null);
    const off = await next("loop", n);
    return { play, seek, ms, loop, times, off };
  });
  check(again === "" && moving.play?.playing === true && Math.abs(moving.play.beat - 8) < 1e-3, `play() from a click plays from the beat it was sought to: ${JSON.stringify(moving.play)}`);
  check(moving.seek?.playing === true && Math.abs(moving.seek.beat - 24) < 1e-3, `seek(24) while playing comes back at beat 24: ${JSON.stringify(moving.seek)}`);
  check(
    Number.isFinite(moving.ms) && Number.isFinite(moves.replay),
    `measured: a seek to ${moving.seek?.seconds?.toFixed(2)} s is a jump, ${moving.ms?.toFixed(1)} ms to its state (${moves.stoppedMs?.toFixed(1)} ms stopped); a replay up to 12.4 s took ${moves.replay?.toFixed(1)} ms`,
  );
  check(JSON.stringify(moving.loop?.loop) === JSON.stringify({ start: 4, end: 8 }), `loop({ start: 4, end: 8 }) comes back as the engine's loop: ${JSON.stringify(moving.loop)}`);
  const wraps = moving.times.filter((b, i, a) => i > 0 && b < a[i - 1]).length;
  check(
    moving.times.length > 10 && moving.times.every((b) => b >= 4 - 1e-9 && b < 8) && wraps >= 1,
    `3 s in the loop: every beat heard is in it, and it wrapped ${wraps} times (${moving.times.length} times told, from ${Math.min(...moving.times).toFixed(2)} to ${Math.max(...moving.times).toFixed(2)})`,
  );
  check(moving.off?.loop === null, `loop(null) turns it off: ${JSON.stringify(moving.off?.loop)}`);

  // WEB-11: the song ends where m2 render ends it, and plays again from the start.
  const ending = await ev(p, async () => {
    const s = globalThis.song;
    const t = globalThis.states.filter((x) => x.why === "time").at(-1);
    const end = (s.seconds * t.beat) / t.seconds;
    const n = globalThis.states.length;
    s.seek(end - 2);
    const ended = await globalThis.until(() => globalThis.states.slice(n).find((x) => x.why === "ended"), 15000);
    return { ended, end };
  });
  check(
    ending.ended?.playing === false && ending.ended.seconds >= opened.seconds && ending.ended.seconds < opened.seconds + 10.1,
    `past its last clip's end (beat ${ending.end?.toFixed(2)}) the song ends: ${JSON.stringify(ending.ended)}`,
  );
  const afterEnd = await click(p);
  const fromStart = await ev(p, () => globalThis.until(() => globalThis.states.findLast((x) => x.why === "play" && x.at > globalThis.states.findLast((y) => y.why === "ended").at)));
  check(afterEnd === "" && fromStart?.beat === 0, `play() after the end plays from beat 0: ${JSON.stringify(fromStart)}`);
  const underruns = await ev(p, async () => {
    globalThis.song.stop();
    return globalThis.states.at(-1).underruns;
  });
  check(Number.isInteger(underruns), `the state counts underruns: ${underruns} so far (judged in web-play, nightly)`);

  // WEB-13: render() is the record's file.
  const rendered = await ev(p, async () => {
    const hex = async (b) => [...new Uint8Array(await crypto.subtle.digest("SHA-256", b))].map((x) => x.toString(16).padStart(2, "0")).join("");
    try {
      const whole = await globalThis.song.render();
      const part = await globalThis.song.render({ from: 4, seconds: 6 });
      const wav = whole.wav();
      return { whole: await hex(await wav.arrayBuffer()), part: await hex(await part.wav().arrayBuffer()), type: wav.type, frames: [whole.left.length, whole.right.length, part.left.length] };
    } catch (e) {
      return { error: String(e?.message ?? e) };
    }
  });
  check(rendered.whole === want.get(`${STARTER}.wav`) && rendered.type === "audio/wav", `render() is the record's ${STARTER}.wav${rendered.error ? `: ${rendered.error}` : ""} (${rendered.whole?.slice(0, 12)})`);
  check(rendered.part === want.get(`${STARTER}-from4-for6.wav`) && rendered.frames?.[2] === 6 * 48000, `render({ from: 4, seconds: 6 }) is the record's, ${rendered.frames?.[2]} frames a channel (${rendered.part?.slice(0, 12)})`);

  // WEB-9: after close(), every call is refused.
  const closed = await ev(p, async () => {
    const s = globalThis.song;
    await s.close();
    return {
      set: globalThis.said(() => s.set("song.ts#1/@db", 0)),
      play: await s.play().then(
        () => "it played",
        (e) => String(e?.message ?? e),
      ),
    };
  });
  check(closed.set === "This song is closed." && closed.play === "This song is closed.", `after close(), a call is refused in words: ${JSON.stringify(closed)}`);

  // WEB-10: a page that isn't cross-origin isolated plays through a MessagePort.
  const plain = await page(`${main.url}/plain/`);
  const port = await ev(plain, async () => {
    const { open } = await import("/js/index.mjs");
    globalThis.song = await open("/bundles/templates-starter/");
    globalThis.listen(globalThis.song);
    globalThis.first = globalThis.tap(globalThis.song).capture(2 * 48000);
    globalThis.plain = await globalThis.tap(globalThis.song).stream({ from: 0, frames: 2 * 48000 });
    return { isolated: globalThis.crossOriginIsolated, sab: typeof SharedArrayBuffer };
  });
  // Two play() calls at once, the stream not started yet: both play.
  const portPlayed = await click(plain, "song", true);
  const portGot = await ev(plain, async (differ) => {
    const d = eval(differ);
    const [left, right] = await globalThis.first;
    await globalThis.until(() => globalThis.states.filter((s) => s.why === "time").at(-1)?.seconds > 1, 5000);
    const times = globalThis.states.filter((s) => s.why === "time");
    globalThis.song.stop();
    await globalThis.song.close();
    return { same: d([left, right], globalThis.plain, left.length), times: times.length, last: times.at(-1) };
  }, differ);
  check(port.isolated === false && port.sab === "undefined", `the second page isn't cross-origin isolated: ${JSON.stringify(port)}`);
  check(portPlayed === "", `two play() calls from one click, before the stream has started, both play${portPlayed ? `: ${portPlayed}` : ""}`);
  check(portGot.last?.isolated === false && portGot.last.seconds > 1, `it plays through a MessagePort, the state saying isolated: false: ${JSON.stringify(portGot.last)}`);
  check(portGot.same === -1, `the same frames: its stream's first 2 s are the offline render's${portGot.same === -1 ? "" : `: frame ${portGot.same} differs`}`);

  // A bundle on another origin: opened with CORS headers, refused in words without.
  const cross = await ev(p, async (base) => {
    const { open } = await import("/js/index.mjs");
    const tryOpen = (url) =>
      open(url, { cache: false }).then(
        async (s) => {
          await s.close();
          return s.name;
        },
        (e) => String(e?.message ?? e),
      );
    return { cors: await tryOpen(`${base}/cors/templates-starter/`), nocors: await tryOpen(`${base}/nocors/templates-starter/`) };
  }, other.url);
  check(cross.cors === MANIFEST.song.name, `a bundle on another origin that sends CORS headers opens: ${cross.cors}`);
  check(
    cross.nocors === `Couldn't fetch m2web.json from ${other.host}: the server didn't answer, or it doesn't let this page read it (CORS).`,
    `one that doesn't is refused in words: "${cross.nocors}"`,
  );
  // The CORS refusal is the browser's own console error; nothing else may be.
  const rest = errors.filter((e) => !/blocked by CORS policy|net::ERR_FAILED/.test(e));
  check(rest.length === 0, `no other error on the pages or in their Workers${rest.length ? `: ${rest.join(" | ")}` : ""}`);
} finally {
  await browser.close();
  await main.stop();
  await other.stop();
}
const { pass, fail } = counts();
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
