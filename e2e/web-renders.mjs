// The web engine in Chrome (the web engine note, track `web-chrome`; WEB-7, PLAT-4, RENDER-33).
// On a static server of its own, cross-origin isolated, a page starts the engine in a dedicated
// Worker (core/web/js/player.mjs), which fetches each of the 13 songs' web bundles, checks every
// file against its manifest's SHA-256, and:
//   - renders it whole and 6 s from 4 s in: each WAV is e2e/renders.sha256's (24 checks);
//   - streams it from 4 s in for 6 s, in 128-frame blocks, as it plays: each of those samples is
//     the offline render's, as its WAV holds them (12 checks);
//   - but examples/sounds, which needs more sandboxes of kernels than a Chrome tab holds, is
//     refused in words (docs/gaps.md #64);
// and a bundle with a changed byte is refused in words; and the worklet that copies the ring to
// the speakers keeps every bit, subnormals too, on its thread, which flushes them (an
// OfflineAudioContext, so no clock is judged).
//
//   node e2e/web-renders.mjs <root> <home> <m2 cli> <engine>     (the `web` kind)
import fs from "node:fs";
import path from "node:path";
import { bundles, check, counts, open, record, serve } from "./weblib.mjs";

const [ROOT, , CLI, ENGINE] = process.argv.slice(2);
if (!fs.existsSync(ENGINE ?? "")) {
  check(false, `the engine module is at ${ENGINE}: build it with cargo build --locked --release --target wasm32-unknown-unknown -p m2-web`);
  process.exit(1);
}
const dir = bundles(CLI, path.join(ROOT, "web"));
const names = fs.readdirSync(dir).sort();
const want = record();
// What a Chrome tab can't play yet, and why (docs/gaps.md #64): each sandbox of kernels is a
// WebAssembly memory, and Chrome 133 holds about 125 in a tab; examples/sounds needs 139. Its two
// renders are refused in words instead, until the web packs states into fewer sandboxes.
const TOO_MANY = new Set(["examples-sounds"]);
const server = await serve({ engine: ENGINE, bundles: dir });
const errors = [];
const { browser, page } = await open(server.url, errors);
try {
  const scope = await page.evaluate(() => ({ isolated: globalThis.crossOriginIsolated, sab: typeof SharedArrayBuffer === "function" }));
  check(scope.isolated && scope.sab, `the page is cross-origin isolated, with SharedArrayBuffer (${JSON.stringify(scope)})`);

  const loaded = await page.evaluate(async () => {
    try {
      const { player } = await import("/js/player.mjs");
      globalThis.p = await player({ engine: "/engine.wasm" });
      return "";
    } catch (e) {
      return String(e?.message ?? e);
    }
  });
  check(loaded === "", `the engine loads in a Worker${loaded ? `: ${loaded}` : ""}`);

  for (const name of names) {
    const t0 = Date.now();
    const got = await page.evaluate(async (name) => {
      const hex = async (b) => [...new Uint8Array(await crypto.subtle.digest("SHA-256", b))].map((x) => x.toString(16).padStart(2, "0")).join("");
      try {
        const song = await globalThis.p.open(`/bundles/${name}/`);
        const whole = await globalThis.p.render({});
        const part = await globalThis.p.render({ from: 4, seconds: 6 });
        // The stream, 6 s from 4 s in, in the blocks a worklet asks for.
        const frames = Math.round(6 * song.sample_rate);
        const [left, right] = await globalThis.p.stream({ from: 4, frames, block: 128 });
        // Each sample as the WAV holds it (hound's 24-bit writer): clipped at 0 dBFS, times
        // 8,388,607 in f32, rounded half away from zero; held against the WAV's own bytes.
        const view = new DataView(part.buffer, part.byteOffset, part.byteLength);
        let at = 12;
        while (at + 8 <= view.byteLength && String.fromCharCode(...part.subarray(at, at + 4)) !== "data") at += 8 + view.getUint32(at + 4, true);
        at += 8;
        const held = (s) => {
          const p = Math.fround(Math.min(1, Math.max(-1, s)) * 8388607);
          return p < 0 ? -Math.round(-p) : Math.round(p);
        };
        const int24 = (o) => (view.getUint8(o) | (view.getUint8(o + 1) << 8) | (view.getInt8(o + 2) << 16));
        let differ = -1;
        const inWav = (view.byteLength - at) / 6;
        for (let i = 0; i < frames && differ < 0; i++) {
          if (held(left[i]) !== int24(at + 6 * i) || held(right[i]) !== int24(at + 6 * i + 3)) differ = i;
        }
        return { whole: await hex(whole), part: await hex(part), frames, inWav, differ, left: left.length };
      } catch (e) {
        return { error: String(e?.message ?? e) };
      }
    }, name);
    const ms = Date.now() - t0;
    if (TOO_MANY.has(name)) {
      const words = /no more WebAssembly memories, and each sandbox of kernels needs one/.test(got.error ?? "");
      check(words, `${name} needs more sandboxes than a Chrome tab holds, and is refused in words: ${got.error ?? "it rendered"}`);
      continue;
    }
    if (got.error) {
      check(false, `${name}: ${got.error}`);
      continue;
    }
    for (const [file, sha] of [[`${name}.wav`, got.whole], [`${name}-from4-for6.wav`, got.part]]) {
      check(want.get(file) === sha, `${file} from a Chrome Worker is the record's${want.get(file) === sha ? "" : `: ${sha}, the record ${want.get(file) ?? "none"}`}`);
    }
    const same = got.differ < 0 && got.left === got.frames && got.inWav === got.frames;
    check(same, `${name}: the stream from 4 s, 128 frames at a time, is the offline render's ${got.frames} frames (${ms} ms for the three)${same ? "" : `: frame ${got.differ} differs, ${got.left} streamed, ${got.inWav} in the WAV`}`);
  }

  const changed = await page.evaluate(async () => {
    try {
      // Not from the cache, which holds the starter's true ir.json by its hash (WEB-8).
      await globalThis.p.open("/changed/templates-starter/", { cache: false });
      return "it opened";
    } catch (e) {
      return String(e?.message ?? e);
    }
  });
  check(changed === "ir.json isn't the file the bundle names: its hash differs. The host changed it, or a copy is half written. Export it again.", `a bundle with a changed byte is refused in words: "${changed}"`);

  // The worklet's copy on its own thread: a ring holding subnormals, every bit pattern of a few,
  // and ordinary samples, played by an OfflineAudioContext through the worklet; what reaches the
  // destination is the ring's, bit for bit.
  const copied = await page.evaluate(async () => {
    try {
      return await copy();
    } catch (e) {
      return { error: String(e?.message ?? e) };
    }
    async function copy() {
    const { ring, Ring, BLOCK } = await import("/js/ring.mjs");
    const frames = 8 * BLOCK;
    const bits = [new Uint32Array(frames), new Uint32Array(frames)];
    for (let i = 0; i < frames; i++) {
      bits[0][i] = i % 2 ? 1 + i * 4099 : 0x3e800000 + i; // a subnormal (below 2^-126), or about 0.25
      bits[1][i] = i % 3 ? 0x80000000 | (0x7fffff - i) : 0x3f000000 - i; // a negative subnormal, or about 0.5
    }
    const sides = bits.map((b) => new Float32Array(b.buffer));
    const sab = ring(frames);
    new Ring(sab).write(sides[0], sides[1]);
    const ctx = new OfflineAudioContext(2, frames, 48000);
    await ctx.audioWorklet.addModule("/js/worklet.mjs");
    const node = new AudioWorkletNode(ctx, "m2-ring", { numberOfInputs: 0, outputChannelCount: [2], processorOptions: { ring: sab } });
    node.connect(ctx.destination);
    const out = await ctx.startRendering();
    let differ = 0;
    let subnormals = 0;
    for (const c of [0, 1]) {
      const got = new Uint32Array(out.getChannelData(c).slice().buffer);
      for (let i = 0; i < frames; i++) {
        if (got[i] !== bits[c][i]) differ++;
        if ((bits[c][i] & 0x7f800000) === 0) subnormals++;
      }
    }
    return { differ, subnormals, frames };
    }
  });
  check(!copied.error && copied.differ === 0 && copied.subnormals > 0, `the worklet copies the ring to the speakers bit for bit${copied.error ? `: ${copied.error}` : `: ${copied.subnormals} subnormals of ${2 * copied.frames} samples, ${copied.differ} differ`}`);

  check(errors.length === 0, `no error on the page or in its Worker${errors.length ? `: ${errors.join(" | ")}` : ""}`);
} finally {
  await browser.close();
  await server.stop();
}
const { pass, fail } = counts();
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
