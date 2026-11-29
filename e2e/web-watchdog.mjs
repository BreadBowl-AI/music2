// The watchdog (the web player note, section 7, track `web-watchdog`; WEB-4, WEB-15): a page plays a
// song with a stranger's pack whose kernel never returns once it hears its note. On a static server
// of its own (weblib.mjs), a cross-origin isolated page imports core/web/js/index.mjs and opens a web
// bundle of examples/first-song with a track more, Spinner: `@test/spin`'s spin
// (core/session/tests/fixtures/packs/spin, a pack in a folder, so a stranger's) over a pluck whose
// one note is at beat 8. In headless Chrome:
//   - `m2 export --web` puts the stranger's pack in the bundle, and names its sound in
//     controls.json's `sounds`;
//   - the song plays, a control set, a loop on and a feed open on the bass with notes put ahead;
//     at beat 8 the spin never returns: the page stops the Worker no sooner than the live limit
//     (100 ms) after it first saw the call, and the page's own thread is never held meanwhile
//     (its event loop's delay is measured);
//   - `fault` comes once, `sound.too-slow` in ABI-7's words naming the sound and its pack;
//   - a new Worker plays on from where the song was, the loop and the control as they were, the
//     feed's notes sent again: its frames are, bit for bit, those of the same song without the
//     spin's note and with the feed's notes written into the bass's lane file, sought to the same
//     beat, the same control set and the same loop on: the song goes on without that sound;
//   - render() reaches the spin's note too: it is refused in ABI-7's words after the offline limit
//     (5 s), and the song plays on in another new Worker;
//   - a page that isn't cross-origin isolated has no watchdog, and refuses the song in words.
// Measured and printed: the call's time from first seen to stopped, the stop to the new Worker
// playing, and the page's event loop's longest delay.
//
//   node e2e/web-watchdog.mjs <root> <home> <m2 cli> <engine>     (the `web` kind)
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { REPO, check, counts, open, serve } from "./weblib.mjs";

const [ROOT, , CLI, ENGINE] = process.argv.slice(2);
if (!fs.existsSync(ENGINE ?? "")) {
  check(false, `the engine module is at ${ENGINE}: build it with cargo build --locked --release --target wasm32-unknown-unknown -p m2-web`);
  process.exit(1);
}
const SPIN = path.join(REPO, "core/session/tests/fixtures/packs/spin");
/** The feed's notes on the bass, as web-feeds puts them: each between two of the bass's own notes. */
const PUT = [
  { pitch: 57, start: 9.2, length: 0.2 },
  { pitch: 52, start: 11.2, length: 0.2 },
  { pitch: 60, start: 13.2, length: 0.2 },
];
/** A control of the bass, and the value the page sets it to. */
const CONTROL = "tracks/bass.ts#8/@drive";
const VALUE = 9;
const LOOP = { start: 0, end: 32 };
const WORDS = "Spin on Spinner, from @test/spin, took too long and was stopped. It stays silent until the song is opened again. The rest of the song plays on.";
const RENDER_WORDS = "Spin on Spinner, from @test/spin, took too long and was stopped, so the file wasn't made.";
const PLAIN_WORDS =
  "This song plays @test/spin, which isn't one of music2's own packs. A page plays other packs' code only when it can stop a sound that takes too long, and for that the page must be cross-origin isolated (served with Cross-Origin-Opener-Policy: same-origin and Cross-Origin-Embedder-Policy: require-corp).";
const RATE = 48000;
/** The new Worker's frames compared: 6 s, past the feed's notes. */
const FRAMES = 6 * RATE;

// The songs, exported as core/web/bundles.sh exports, with a scratch HOME: the spinning one, and the
// quiet one (no note for the spin; the feed's notes in the bass's lane file).
const out = path.join(ROOT, "web-watchdog");
const dir = path.join(out, "bundles");
const home = path.join(out, "home");
if (fs.existsSync(home)) execFileSync("chmod", ["-R", "u+w", home]);
fs.rmSync(out, { recursive: true, force: true });
fs.mkdirSync(home, { recursive: true });
const env = { ...process.env, HOME: home, M2_AUDIO: "none", M2_MIDI: "none", M2_STD: path.join(REPO, "std"), M2_PACKS: path.join(REPO, "packs") };
function song(name, { spins, fed }) {
  const fx = path.join(out, "fx", name);
  fs.cpSync(path.join(REPO, "examples/first-song"), fx, { recursive: true });
  fs.writeFileSync(
    path.join(fx, "tracks/spin.ts"),
    'import { track } from "@m2/core";\nimport { pluck } from "@m2/synths";\nimport { spin } from "@test/spin";\n\n' +
      'export default track("spin", { name: "Spinner" }, ({ lane }) => spin(pluck(lane.notes("notes"))));\n',
  );
  let code = fs.readFileSync(path.join(fx, "song.ts"), "utf8");
  code = code.replace('import kick from "./tracks/kick";', 'import kick from "./tracks/kick";\nimport spin from "./tracks/spin";');
  code = code.replace("      keys: { in: keys.out, db: db(-5), pan: -0.25 },", "      keys: { in: keys.out, db: db(-5), pan: -0.25 },\n      spin: spin.out,");
  if (!code.includes("spin: spin.out")) throw new Error("first-song's song.ts changed: the suite adds the spin to its mixer");
  fs.writeFileSync(path.join(fx, "song.ts"), code);
  fs.appendFileSync(path.join(fx, "music2.toml"), `"@test/spin" = { path = ${JSON.stringify(SPIN)} }\n`);
  const notes = spins ? [{ pitch: "C4", start: 8, length: 1, velocity: 0.8 }] : [];
  fs.mkdirSync(path.join(fx, "data/spin"), { recursive: true });
  fs.writeFileSync(path.join(fx, "data/spin/notes.json"), JSON.stringify({ clips: [{ id: "s5p1n0aa", start: 0, length: 16, notes }] }));
  if (fed) {
    const file = path.join(fx, "data/bass/notes.json");
    const lane = JSON.parse(fs.readFileSync(file, "utf8"));
    if (lane.clips.length !== 1 || lane.clips[0].start !== 0) throw new Error("first-song's bass has one clip, from beat 0");
    lane.clips[0].notes.push(...PUT.map((n) => ({ ...n, velocity: 0.8 })));
    lane.clips[0].notes.sort((a, b) => a.start - b.start);
    fs.writeFileSync(file, JSON.stringify(lane, null, 2));
  }
  execFileSync(CLI, ["export", fx, "--web", path.join(dir, name)], { env, stdio: ["ignore", "ignore", "inherit"] });
}
let exported = null;
try {
  song("spinning", { spins: true, fed: false });
  song("quiet", { spins: false, fed: true });
} catch (e) {
  exported = String(e?.message ?? e);
} finally {
  // m2 installs the packs music2 ships into the scratch HOME's store, read-only (PACK-6, PACK-16).
  execFileSync("chmod", ["-R", "u+w", home]);
}
const bundled = (f) => fs.existsSync(path.join(dir, "spinning", f));
check(exported === null && bundled("packs/@test/spin/0.1.0/k.wasm"), `m2 export --web puts the stranger's pack in the bundle${exported ? `: ${exported}` : ""}`);
if (exported !== null) process.exit(1);
const sounds = JSON.parse(fs.readFileSync(path.join(dir, "spinning", "controls.json"), "utf8")).sounds;
check(sounds?.length === 1 && sounds[0].words === "Spin on Spinner, from @test/spin," && sounds[0].node.startsWith("spin/"), `controls.json names its sound as ABI-7's words do: ${JSON.stringify(sounds)}`);

const server = await serve({ engine: ENGINE, bundles: dir });
const errors = [];
const { browser, page } = await open(server.url, errors);
/** `f(...args)` in the page: its answer. */
const ev = (f, ...args) => page.evaluate(f, ...args);
try {
  await ev(() => {
    globalThis.until = async (f, ms = 5000) => {
      const t0 = performance.now();
      for (;;) {
        const got = f();
        if (got) return got;
        if (performance.now() - t0 > ms) return null;
        await new Promise((r) => setTimeout(r, 5));
      }
    };
    globalThis.tap = (song) => song[Symbol.for("@music2/web tap")];
    globalThis.message = (e) => String(e?.message ?? e);
    // The page's event loop: its longest delay past a 5 ms timer's, from here on.
    globalThis.lag = 0;
    let last = performance.now();
    setInterval(() => {
      const now = performance.now();
      globalThis.lag = Math.max(globalThis.lag, now - last - 5);
      last = now;
    }, 5);
  });

  // 1. The spin's note stops the Worker; a new one plays on without it.
  const played = await ev(
    async (control, value, loop, notes, frames) => {
      const { open } = await import("/js/index.mjs");
      const s = await open("/bundles/spinning/");
      globalThis.song = s;
      const [states, faults] = [[], []];
      globalThis.states = states;
      globalThis.faults = faults;
      s.on("state", (x) => states.push({ ...x, at: performance.now() }));
      s.on("fault", (f) => faults.push({ ...f, at: performance.now() }));
      s.set(control, value);
      s.loop(loop);
      const bass = await s.feed("bass");
      globalThis.bass = bass;
      const put = await bass.put(8, 16, notes);
      const restarted = globalThis.tap(s).captureRestart(frames);
      globalThis.lag = 0;
      await s.play();
      const fault = await globalThis.until(() => faults[0], 20000);
      if (!fault) return { error: `no fault in 20 s; the states: ${JSON.stringify(states.slice(-3))}` };
      const [left, right, from] = await restarted;
      globalThis.got = { left, right };
      const lag = globalThis.lag;
      const stop = globalThis.tap(s).stops[0];
      const after = states.filter((x) => x.at > fault.at);
      const time = await globalThis.until(() => states.find((x) => x.at > fault.at && x.why === "time" && x.beat > 21), 10000);
      return {
        put,
        fault,
        from,
        lag,
        stop: { box: stop.box, limit: stop.limit, doing: stop.doing, beat: stop.beat, detect: stop.stopped - stop.seen, restart: stop.resumed - stop.stopped, gap: stop.resumed - stop.seen },
        after: after.slice(0, 4).map(({ why, beat, playing, loop }) => ({ why, beat, playing, loop })),
        time: time && { beat: time.beat, playing: time.playing, loop: time.loop },
        played: bass.played(),
        status: bass.status(),
        faults: faults.length,
        control: s.controls.find((c) => c.id === control)?.value,
      };
    },
    CONTROL,
    VALUE,
    LOOP,
    PUT,
    FRAMES,
  );
  if (played.error) check(false, played.error);
  else {
    check(played.put?.ok === true && played.put.taken === 3, `a feed on the bass, three notes put ahead of the playhead: ${JSON.stringify(played.put)}`);
    check(played.fault.code === "sound.too-slow" && played.fault.words === WORDS, `fault: ${played.fault.code}, "${played.fault.words}"`);
    const { stop } = played;
    check(stop.limit === 100 && stop.detect >= 100, `the Worker is stopped no sooner than the live limit (${stop.limit} ms) after the call was first seen: ${stop.detect.toFixed(1)} ms`);
    check(played.lag < 500, `the page's own thread is never held: its event loop's longest delay was ${played.lag.toFixed(1)} ms`);
    console.log(`      measured: the call stopped ${stop.detect.toFixed(1)} ms after it was first seen; the new Worker played ${stop.restart.toFixed(1)} ms after the stop (${stop.gap.toFixed(1)} ms from first seen); the page's longest event-loop delay ${played.lag.toFixed(1)} ms`);
    const seek = played.after.find((x) => x.why === "seek");
    check(seek && Math.abs(seek.beat - 8) < 0.25 && Math.abs(seek.beat - stop.beat) < 1e-9, `the new Worker takes the song on where it was: a seek to beat ${seek?.beat?.toFixed(3)} (the spin's note is at 8)`);
    check(
      played.after.some((x) => x.why === "loop" && x.loop?.start === LOOP.start && x.loop?.end === LOOP.end) && played.time?.playing === true && played.time.loop?.end === LOOP.end,
      `the loop is on, and it plays on: ${JSON.stringify(played.after)}, then ${JSON.stringify(played.time)}`,
    );
    check(played.faults === 1, `fault came once (${played.faults})`);
    const pitches = played.played.map((n) => n.pitch).join(",");
    check(pitches === "57,52,60" && played.status?.feed === "bass", `the feed played on after the stop: played() gives ${pitches}, status ${played.status?.feed}`);
    check(played.control === VALUE && played.from === 0, `the control is still ${played.control}`);

    // The quiet song, sought to the same beat, the same control and loop: the same frames.
    const quiet = await ev(
      async (control, value, loop, beat, frames) => {
        const got = globalThis.got;
        const { open } = await import("/js/index.mjs");
        const q = await open("/bundles/quiet/");
        q.set(control, value);
        q.loop(loop);
        q.seek(beat);
        const capture = globalThis.tap(q).capture(frames);
        await q.play();
        const [left, right, from] = await capture;
        await q.close();
        let differ = -1;
        for (let i = 0; i < frames && differ < 0; i++) if (!Object.is(left[i], got.left[i]) || !Object.is(right[i], got.right[i])) differ = i;
        return { from, differ, sounds: left.some((x) => Math.abs(x) > 0.01) };
      },
      CONTROL,
      VALUE,
      LOOP,
      seek?.beat ?? 8,
      FRAMES,
    );
    check(
      quiet.from === 0 && quiet.sounds && quiet.differ === -1,
      `the new Worker's first ${FRAMES} frames are those of the song without the spin's note, the feed's notes in its lane file, bit for bit${quiet.differ === -1 ? "" : `: frame ${quiet.differ} differs`}`,
    );
  }

  // 2. render() reaches the spin's note too: refused after the offline limit, and the song plays on.
  const rendered = await ev(async () => {
    const s = globalThis.song;
    const t0 = performance.now();
    const said = await s.render().then(() => "rendered", globalThis.message);
    const took = performance.now() - t0;
    const at = performance.now();
    const time = await globalThis.until(() => globalThis.states.find((x) => x.at > at && x.why === "time" && x.playing), 5000);
    const short = await s.render({ from: 0, seconds: 2 }).then((r) => r.left.length, globalThis.message);
    const stops = globalThis.tap(s).stops.map((x) => ({ limit: x.limit, doing: x.doing, detect: x.stopped - x.seen }));
    await s.close();
    return { said, took, time: time && { beat: time.beat }, short, stops, faults: globalThis.faults.length };
  });
  check(rendered.said === RENDER_WORDS, `render() is refused: "${rendered.said}"`);
  const second = rendered.stops[1];
  check(second?.limit === 5000 && second.detect >= 5000 && rendered.took >= 5000, `after the offline limit (${second?.limit} ms): stopped ${second?.detect?.toFixed(0)} ms after it was first seen`);
  check(rendered.time !== null && rendered.faults === 1, `the song plays on in a new Worker (heard at beat ${rendered.time?.beat?.toFixed(2)}), and no fault is told for it`);
  check(rendered.short === 2 * RATE, `a render that doesn't reach the note is made: ${rendered.short} frames`);

  // 3. A page that isn't cross-origin isolated has no watchdog: the stranger's pack is refused.
  const plain = await browser.newPage();
  await plain.goto(`${server.url}/plain/`);
  const refused = await plain.evaluate(async () => {
    const { open } = await import("/js/index.mjs");
    const said = await open("/bundles/spinning/").then(() => "opened", (e) => String(e?.message ?? e));
    return { isolated: globalThis.crossOriginIsolated, said };
  });
  check(refused.isolated === false && refused.said === PLAIN_WORDS, `a page that isn't cross-origin isolated refuses it: "${refused.said}"`);
  check(errors.length === 0, `no error on the page or in its Worker${errors.length ? `: ${errors.join(" | ")}` : ""}`);
} finally {
  await browser.close();
  await server.stop();
}
const { pass, fail } = counts();
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
