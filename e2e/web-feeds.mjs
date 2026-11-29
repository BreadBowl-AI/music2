// Feeds in a page (the web player note, section 6, track `web-feeds`; FEED-8, WEB-14): an agent plays
// a track of a song in a web page through `@music2/web`'s relay, `song.feeds`, in feed/1's words.
// On a static server of its own (weblib.mjs), a page imports core/web/js/index.mjs and opens
// examples/first-song's web bundle, in headless Chrome:
//   - the feed/1 fixture (crates/server/tests/fixtures/feed-protocol.json, the one the app's routes
//     run in feed_protocol_tests.rs) through the relay: each answer has every field feed/1 names, of
//     its type, and none it doesn't; each value the fixture names; each refusal its words; the
//     musician's Play is the page's play(). The app's envelope, `session`, and Keep aren't feed/1
//     (FEED-8): a page's Song is its session, and a page keeps what played with `played()`;
//   - a feed's `low`, `empty` and `jump` each come once, from the page's own look, as the app's;
//   - a put while the song plays lands on its beats in the Worker's output: the frames are those of
//     the same song with those notes written into its lane file, exported and streamed, bit for
//     bit; and `played()` gives the notes that played, as a lane file writes them;
//   - a song's feed calls refused in words, and after close().
//
//   node e2e/web-feeds.mjs <root> <home> <m2 cli> <engine>     (the `web` kind)
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { REPO, bundles, check, counts, open, serve } from "./weblib.mjs";

const [ROOT, , CLI, ENGINE] = process.argv.slice(2);
if (!fs.existsSync(ENGINE ?? "")) {
  check(false, `the engine module is at ${ENGINE}: build it with cargo build --locked --release --target wasm32-unknown-unknown -p m2-web`);
  process.exit(1);
}
const FIXTURE = JSON.parse(fs.readFileSync(path.join(REPO, "crates/server/tests/fixtures/feed-protocol.json"), "utf8"));
const SONG = "examples-first-song";
const FED = "first-song-fed";
/** The notes the suite puts on the bass while it plays: each between two of the bass's own notes,
 * no clip note starting or ending within a block of it. */
const PUT = [
  { pitch: 57, start: 9.2, length: 0.2 },
  { pitch: 52, start: 11.2, length: 0.2 },
  { pitch: 60, start: 13.2, length: 0.2 },
];
const BPM = FIXTURE.song.bpm;
const RATE = 48000;
/** The frame of beat `b` at the song's one tempo. */
const frameOf = (b) => Math.round(((b * 60) / BPM) * RATE);

const dir = bundles(CLI, path.join(ROOT, "web-feeds"), ["examples/first-song"]);
// The same song with PUT written into its bass's clip (which starts at beat 0), exported as any
// bundle is (core/web/bundles.sh's way, with a scratch HOME).
{
  const fx = path.join(ROOT, "web-feeds", "fx", "first-song");
  const home = path.join(ROOT, "web-feeds", "fx", "home");
  if (fs.existsSync(home)) execFileSync("chmod", ["-R", "u+w", home]);
  fs.rmSync(path.dirname(fx), { recursive: true, force: true });
  fs.mkdirSync(home, { recursive: true });
  fs.cpSync(path.join(REPO, "examples/first-song"), fx, { recursive: true });
  const file = path.join(fx, "data/bass/notes.json");
  const lane = JSON.parse(fs.readFileSync(file, "utf8"));
  if (lane.clips.length !== 1 || lane.clips[0].start !== 0) throw new Error("first-song's bass has one clip, from beat 0");
  lane.clips[0].notes.push(...PUT.map((n) => ({ ...n, velocity: 0.8 })));
  lane.clips[0].notes.sort((a, b) => a.start - b.start);
  fs.writeFileSync(file, JSON.stringify(lane, null, 2));
  const env = { ...process.env, HOME: home, M2_AUDIO: "none", M2_MIDI: "none", M2_STD: path.join(REPO, "std"), M2_PACKS: path.join(REPO, "packs") };
  execFileSync(CLI, ["export", fx, "--web", path.join(dir, FED)], { env, stdio: ["ignore", "ignore", "inherit"] });
  // m2 installs the packs music2 ships into the scratch HOME's store, read-only (PACK-6, PACK-16).
  execFileSync("chmod", ["-R", "u+w", home]);
}

// The fixture's rules, as feed_protocol_tests.rs reads them.
/** The value at `p` (fields and list indexes, by dots), if there is one. */
const at = (v, p) => p.split(".").reduce((x, k) => (x === undefined || x === null ? undefined : x[/^\d+$/.test(k) ? Number(k) : k]), v);
/** Whether `v` is `want`: numbers as numbers. */
const same = (v, want) => (typeof v === "number" && typeof want === "number" ? Math.abs(v - want) < 1e-9 : JSON.stringify(v) === JSON.stringify(want));
/** What is wrong with `v` as the shape `spec`, at `place`: a field missing, of another type, or one
 * feed/1 doesn't name (the app's envelope, `session`, is no field of a page's). */
function misfits(v, spec, place, out) {
  const answers = FIXTURE.answers;
  if (typeof spec === "string") {
    const t = spec.replace(/\?$/, "");
    const fits = { string: typeof v === "string", number: typeof v === "number", bool: typeof v === "boolean", "string|null": typeof v === "string" || v === null }[t];
    if (fits === undefined) return misfits(v, answers[t], place, out);
    if (!fits) out.push(`${place} is ${JSON.stringify(v)}, not a ${t}`);
  } else if (Array.isArray(spec)) {
    if (!Array.isArray(v)) return out.push(`${place} is ${JSON.stringify(v)}, not a list`);
    v.forEach((item, i) => misfits(item, spec[0], `${place}.${i}`, out));
  } else {
    if (typeof v !== "object" || v === null || Array.isArray(v)) return out.push(`${place} is ${JSON.stringify(v)}, not an object`);
    for (const [k, t] of Object.entries(spec)) {
      if (k in v) misfits(v[k], t, `${place}.${k}`, out);
      else if (!(typeof t === "string" && t.endsWith("?"))) out.push(`${place} has no \`${k}\``);
    }
    for (const k of Object.keys(v)) if (!(k in spec)) out.push(`${place} has \`${k}\`, which feed/1 doesn't name`);
  }
}
/** A put's notes, as the fixture's `many` makes them. */
const many = (m) => Array.from({ length: m.count }, (_, i) => ({ pitch: (m.pitch ?? 0) + i * (m.pitch_step ?? 0), start: (m.start ?? 0) + i * (m.step ?? 0), length: m.length }));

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
    globalThis.sleep = (ms) => new Promise((r) => setTimeout(r, ms));
    globalThis.tap = (song) => song[Symbol.for("@music2/web tap")];
    globalThis.message = (e) => String(e?.message ?? e);
  });

  // 1. The feed/1 fixture through the page's relay.
  const steps = FIXTURE.steps.map((s) => (s.many ? { ...s, body: { ...s.body, notes: many(s.many) } } : s));
  const ran = await ev(async (song, steps) => {
    const { open } = await import("/js/index.mjs");
    const s = await open(`/bundles/${song}/`);
    globalThis.song = s;
    globalThis.states = [];
    s.on("state", (x) => globalThis.states.push(x));
    if (typeof s.feeds?.handle !== "function") return { error: `the song has no relay: song.feeds is ${typeof s.feeds}` };
    globalThis.told = [];
    s.feeds.on((e) => globalThis.told.push(e));
    const out = [];
    for (const step of steps) {
      if (step.musician) {
        await s.play();
        const heard = await globalThis.until(() => globalThis.states.find((x) => x.why === "time" && x.beat >= step.musician.play_to));
        out.push({ played: heard?.beat ?? null });
        continue;
      }
      const n = globalThis.told.length;
      const answer = await s.feeds.handle(step.act, step.body);
      out.push({ answer, told: globalThis.told.slice(n).filter((e) => e.why === answer.why) });
    }
    return { out };
  }, SONG, steps);
  if (ran.error) check(false, ran.error);
  for (const [n, step] of (ran.out ? FIXTURE.steps : []).entries()) {
    const say = `fixture step ${n} (${step.say})`;
    const got = ran.out[n];
    if (step.musician) {
      check(got.played !== null, `${say}: the page plays, and the playhead passes beat ${step.musician.play_to} (heard at ${got.played})`);
      continue;
    }
    const v = got.answer;
    const wrong = [];
    const words = step.refused ?? step.refused_starting;
    if (words !== undefined) {
      misfits(v, "refusal", "the refusal", wrong);
      const said = v?.error ?? "";
      if (!(step.refused !== undefined ? said === words : said.startsWith(words))) wrong.push(`refused in the words ${JSON.stringify(said)}, not ${JSON.stringify(words)}`);
      check(wrong.length === 0, `${say}: refused in feed/1's words${wrong.length ? `: ${wrong.join("; ")}` : ` "${said}"`}`);
      continue;
    }
    if (v?.error !== undefined) {
      check(false, `${say}: refused: ${v.error}`);
      continue;
    }
    misfits(v, step.answer, step.answer, wrong);
    for (const [p, want] of Object.entries(step.is ?? {})) if (!same(at(v, p), want)) wrong.push(`\`${p}\` is ${JSON.stringify(at(v, p))}, not ${JSON.stringify(want)}`);
    for (const p of step.absent ?? []) if (at(v, p) !== undefined) wrong.push(`\`${p}\` is ${JSON.stringify(at(v, p))}; it is absent here`);
    if (step.lock_ahead_seconds_at_least !== undefined) {
      const ahead = ((v.lock - v.playhead) * 60) / BPM;
      if (!(ahead >= step.lock_ahead_seconds_at_least - 1e-9)) wrong.push(`the lock is ${ahead.toFixed(4)} s past the playhead, not at least ${step.lock_ahead_seconds_at_least} s`);
    }
    if (step.told && JSON.stringify(got.told) !== JSON.stringify([v])) wrong.push(`the event with its \`why\` isn't the answer, once: told ${JSON.stringify(got.told)}`);
    check(wrong.length === 0, `${say}: the app's answer${wrong.length ? `: ${wrong.join("; ")}` : ""}`);
  }
  console.log("note  not run: the app's envelope (`session`, the last check of feed_protocol_tests.rs) and Keep are the app's, not feed/1 (FEED-8): a page's Song is its session, and it keeps what played with played()");

  // 2. low, empty and jump, each once, from the page's own look.
  const looked = await ev(async () => {
    const s = globalThis.song;
    if (typeof s.feed !== "function") return { error: "the song has no feed()" };
    const next = (why, from) => globalThis.until(() => globalThis.states.slice(from).find((x) => x.why === why));
    let n = globalThis.states.length;
    s.stop();
    await next("stop", n);
    n = globalThis.states.length;
    s.seek(0);
    await next("seek", n);
    const keys = await s.feed("keys", { lowBars: 1, writer: "the suite" });
    const whys = [];
    for (const why of ["low", "empty", "jump", "closed"]) keys.on(why, (x) => whys.push({ ...x, at: performance.now() }));
    const all = [];
    keys.on("state", (x) => all.push(x));
    const put = await keys.put(0, 8, []);
    await s.play();
    const empty = await globalThis.until(() => whys.find((x) => x.why === "empty"), 8000);
    await globalThis.sleep(300);
    const before = whys.length;
    s.seek(0);
    const jump = await globalThis.until(() => whys.slice(before).find((x) => x.why === "jump"), 2000);
    // Less than a bar from beat 0: the buffer is the 8 beats written again, so nothing else is said.
    await globalThis.sleep(400);
    const afterSeek = whys.slice(before).map((x) => x.why);
    const m = whys.length;
    s.stop();
    const stopJump = await globalThis.until(() => whys.slice(m).find((x) => x.why === "jump"), 2000);
    await globalThis.sleep(300);
    const afterStop = whys.slice(m).map((x) => x.why);
    const status = keys.status();
    await keys.close();
    return { put, whys: whys.slice(0, before), afterSeek, afterStop, empty, jump, stopJump, status, all: all.length, closed: whys.at(-1)?.why };
  });
  if (looked.error) check(false, looked.error);
  else {
    const named = looked.whys.map((x) => x.why);
    const low = looked.whys.filter((x) => x.why === "low");
    const empty = looked.whys.filter((x) => x.why === "empty");
    check(looked.put?.ok === true && looked.put.written_to === 8, `a rest from beat 0 to 8 is put on the keys, stopped: ${JSON.stringify(looked.put)}`);
    check(
      low.length === 1 && low[0].buffer.beats < low[0].low_mark.beats && low[0].playhead > 4 - 1e-9 && low[0].playhead < 5,
      `\`low\` comes once, as the buffer drops under the low mark of a bar: ${JSON.stringify(low.map((x) => [x.playhead, x.buffer.beats, x.low_mark.beats]))}`,
    );
    check(
      empty.length === 1 && empty[0].playhead >= 8 - 1e-9 && empty[0].playhead < 9 && empty[0].empties === 1 && named.indexOf("low") < named.indexOf("empty"),
      `\`empty\` comes once, after it, as the playhead reaches written to, counted: ${JSON.stringify(empty.map((x) => [x.playhead, x.empties]))}`,
    );
    check(named.filter((w) => w === "jump").length === 0, `no \`jump\` while it played on: ${named.join(", ")}`);
    check(looked.afterSeek.join(",") === "jump", `a seek while it plays: \`jump\` once, and nothing else: ${looked.afterSeek.join(", ")}`);
    check(looked.afterStop.join(",") === "jump" && looked.stopJump?.playing === false, `Stop: \`jump\` once, stopped: ${looked.afterStop.join(", ")}`);
    check(looked.status?.feed === "keys" && looked.status.writer === "the suite" && looked.status.empties === 1, `status() is the feed's state, its writer the one it was opened with: ${JSON.stringify(looked.status)}`);
    check(looked.closed === "closed" && looked.all > named.length, `on("state") hears every state told (${looked.all}), and close() says closed`);
  }

  // 3. A put while it plays lands on its beats: the frames of the song with those notes written in.
  const FRAMES = frameOf(14.5);
  const landed = await ev(
    async (song, fed, notes, frames, nine) => {
      const { open } = await import("/js/index.mjs");
      await globalThis.song.close();
      const s = await open(`/bundles/${song}/`);
      globalThis.song = s;
      globalThis.states = [];
      s.on("state", (x) => globalThis.states.push(x));
      const f = await open(`/bundles/${fed}/`);
      const want = await globalThis.tap(f).stream({ from: 0, frames });
      await f.close();
      const plain = await globalThis.tap(s).stream({ from: 0, frames });
      const bass = await s.feed("bass");
      const capture = globalThis.tap(s).capture(frames);
      await s.play();
      const heard = await globalThis.until(() => globalThis.states.find((x) => x.why === "time" && x.beat >= 2));
      const put = await bass.put(8, 16, notes);
      const [left, right, from] = await capture;
      const differ = (a, b) => {
        for (let i = 0; i < a[0].length; i++) if (!Object.is(a[0][i], b[0][i]) || !Object.is(a[1][i], b[1][i])) return i;
        return -1;
      };
      await globalThis.until(() => globalThis.states.some((x) => x.why === "time" && x.beat > 13.5), 3000);
      const played = bass.played();
      s.stop();
      return { heard: heard?.beat, put, from, fed: differ([left, right], want), plain: differ([left, right], plain), sounds: left.some((x) => x !== 0), played, nine };
    },
    SONG,
    FED,
    PUT,
    FRAMES,
    frameOf(9.2),
  );
  check(landed.put?.ok === true && landed.put.taken === 3 && landed.put.late === 0 && landed.put.lock < 9.2, `a put from beat 8 to 16 while it plays at beat ${landed.heard?.toFixed(2)}: all three notes taken, none late (${JSON.stringify(landed.put)})`);
  check(landed.from === 0 && landed.sounds && landed.fed === -1, `the Worker's first ${FRAMES} frames are those of the song with the notes written into its lane file, bit for bit${landed.fed === -1 ? "" : `: frame ${landed.fed} differs`}`);
  check(
    landed.plain >= landed.nine && landed.plain < landed.nine + 128,
    `and not the song's own from the first note's beat on: the first frame that differs is ${landed.plain}, beat 9.2 is frame ${landed.nine}`,
  );
  const note = ({ pitch, start, length, velocity }) => [pitch, start, length, velocity];
  const want = PUT.map((n) => note({ ...n, velocity: 0.8 }));
  const keys = landed.played?.every((n) => Object.keys(n).sort().join() === "length,pitch,start,velocity");
  check(keys && JSON.stringify(landed.played.map(note)) === JSON.stringify(want), `played() gives what played on the feed, as a lane file's notes: ${JSON.stringify(landed.played)}`);

  // 4. Refusals in words, and a closed song.
  const refused = await ev(async () => {
    const s = globalThis.song;
    const said = (p) => p.then(() => "no refusal", globalThis.message);
    const noTrack = await said(s.feed("drums"));
    const twice = await said(s.feed("bass"));
    const keep = await s.feeds.handle("keep", { feed: "bass" });
    await s.close();
    const closed = await s.feeds.handle("status", {});
    const feed = await said(s.feed("keys"));
    return { noTrack, twice, keep, closed, feed };
  });
  check(refused.noTrack === "The song has no track `drums`: `m2 check` lists its tracks and their lanes.", `song.feed refuses in feed/1's words: "${refused.noTrack}"`);
  check(refused.twice === "bass already has a feed open: close it first, or write to it.", `a second feed on a track is refused: "${refused.twice}"`);
  check(refused.keep?.error === "Keep is the app's, not feed/1's: a page keeps what played with feed.played().", `the relay refuses an act feed/1 hasn't, Keep: ${JSON.stringify(refused.keep)}`);
  check(refused.closed?.error === "This song is closed." && refused.feed === "This song is closed.", `after close(), the relay and feed() are refused: ${JSON.stringify(refused.closed)}, "${refused.feed}"`);
  check(errors.length === 0, `no error on the page or in its Worker${errors.length ? `: ${errors.join(" | ")}` : ""}`);
} finally {
  await browser.close();
  await server.stop();
}
const { pass, fail } = counts();
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
