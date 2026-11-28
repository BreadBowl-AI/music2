// The web engine playing in real time (the web engine note, track `web-chrome`; WEB-7). On a
// static server of its own, cross-origin isolated, a page plays templates/starter's web bundle for
// 30 s through a real-time AudioContext at 48 kHz: the engine streams it in a dedicated Worker into
// a SharedArrayBuffer ring, and the AudioWorklet copies the ring to the speakers (headless Chrome's
// own output, which needs no device). It counts the underruns: the blocks the worklet needed once
// the ring had first filled, and the ring didn't hold. Nightly: it judges speed (a Worker isn't
// real-time, so a busy machine underruns with correct code).
//
//   node e2e/web-play.mjs <root> <home> <m2 cli> <engine>     (the `web` kind)
//
// To measure, the environment may set M2_PLAY_SECONDS (30), M2_PLAY_RING (the ring's frames, 4096)
// and M2_PLAY_UNDERRUNS (the most it allows; the note's row says why this many).
import fs from "node:fs";
import path from "node:path";
import { bundles, check, counts, open, serve } from "./weblib.mjs";

const [ROOT, , CLI, ENGINE] = process.argv.slice(2);
const SECONDS = Number(process.env.M2_PLAY_SECONDS ?? 30);
const MOST = Number(process.env.M2_PLAY_UNDERRUNS ?? 0);
const RING = Number(process.env.M2_PLAY_RING ?? 4096);
if (!fs.existsSync(ENGINE ?? "")) {
  check(false, `the engine module is at ${ENGINE}: build it with cargo build --locked --release --target wasm32-unknown-unknown -p m2-web`);
  process.exit(1);
}
const dir = bundles(CLI, path.join(ROOT, "web"), ["templates/starter"]);
const server = await serve({ engine: ENGINE, bundles: dir });
const errors = [];
const { browser, page } = await open(server.url, errors);
try {
  const scope = await page.evaluate(() => ({ isolated: globalThis.crossOriginIsolated, sab: typeof SharedArrayBuffer === "function" }));
  check(scope.isolated && scope.sab, `the page is cross-origin isolated, with SharedArrayBuffer (${JSON.stringify(scope)})`);

  const ctx = await page.evaluate(async () => {
    const { player } = await import("/js/player.mjs");
    globalThis.p = await player({ engine: "/engine.wasm" });
    globalThis.ctx = new AudioContext({ sampleRate: 48000 });
    await globalThis.ctx.resume();
    const t = globalThis.ctx.currentTime;
    const t0 = performance.now();
    while (globalThis.ctx.currentTime === t && performance.now() - t0 < 5000) await new Promise((r) => setTimeout(r, 20));
    return { state: globalThis.ctx.state, rate: globalThis.ctx.sampleRate, moved: globalThis.ctx.currentTime > t, base: globalThis.ctx.baseLatency };
  });
  check(ctx.state === "running" && ctx.rate === 48000 && ctx.moved, `a real-time AudioContext runs in headless Chrome at 48 kHz, its clock moving (${JSON.stringify(ctx)})`);

  const started = await page.evaluate(async (frames) => {
    try {
      const song = await globalThis.p.open("/bundles/templates-starter/");
      await globalThis.p.play({ context: globalThis.ctx, from: 0, frames });
      return { song, at: performance.now(), clock: globalThis.ctx.currentTime, state: globalThis.p.state() };
    } catch (e) {
      return { error: String(e?.message ?? e) };
    }
  }, RING);
  check(!started.error && started.state.filled, `starter plays from 0, the ring of ${RING} frames first filled by the Worker${started.error ? `: ${started.error}` : ""}`);

  // The play, read every 100 ms until 30 s of it have gone through the worklet, for 45 s at most.
  const want = SECONDS * 48000;
  const t0 = Date.now();
  let state = started.state ?? { read: 0, underruns: 0 };
  while (!started.error && state.read < want && Date.now() - t0 < (SECONDS + 15) * 1000) {
    await new Promise((r) => setTimeout(r, 100));
    state = await page.evaluate(() => globalThis.p.state());
  }
  const end = await page.evaluate(() => ({ at: performance.now(), clock: globalThis.ctx.currentTime }));
  const wall = (end.at - (started.at ?? end.at)) / 1000;
  const clock = end.clock - (started.clock ?? end.clock);
  check(state.read >= want, `${SECONDS} s of starter went through the worklet: ${(state.read / 48000).toFixed(2)} s in ${wall.toFixed(2)} s`);
  check(Math.abs(clock - wall) < 0.05 * SECONDS, `in real time: the context's clock moved ${clock.toFixed(2)} s while the page's moved ${wall.toFixed(2)} s`);
  const blocks = Math.round(state.read / 128);
  check(state.underruns <= MOST, `underruns after the ring first filled: ${state.underruns} of ${blocks} blocks, at most ${MOST}`);

  const stopped = await page.evaluate(async () => {
    try {
      return await globalThis.p.stop();
    } catch (e) {
      return { error: String(e?.message ?? e) };
    }
  });
  check(!stopped.error && stopped.written >= state.read, `the Worker stops when told, having written ${stopped.written} frames; it was busy ${((100 * stopped.busy) / (wall * 1000)).toFixed(1)}% of the time (${stopped.busy?.toFixed(0)} ms in the engine)`);
  check(errors.length === 0, `no error on the page or in its Worker${errors.length ? `: ${errors.join(" | ")}` : ""}`);
} finally {
  await browser.close();
  await server.stop();
}
const { pass, fail } = counts();
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
