#!/usr/bin/env node
// In short: the web engine's offline renders in Node (the web engine note, track `web-node`;
// PLAT-4). It loads the engine (`m2-web` built for wasm32-unknown-unknown) through the glue in
// engine.mjs, gives it each web bundle's files as bytes, renders each song whole and 6 s from 4 s
// in, as e2e/baseline.sh renders them, and checks each WAV's SHA-256 against the record. Then it
// plays each from 0 and counts the WebAssembly instances the page holds for it: one a package, no
// more than its compiled modules (RENDER-32: on the web a plan holds one sandbox a package, as a
// browser holds only so many memories; the note docs/designs/live/web-sandboxes.md).
//
//   node core/web/js/render-node.mjs <engine.wasm> <bundles> <record>
//
//   <engine.wasm>  the engine module: target/wasm32-unknown-unknown/release/m2_web.wasm
//   <bundles>      a folder of web bundles (`m2 export <song> --web`), each named as the record
//                  names its renders: examples/first-song's is `examples-first-song`
//   <record>       e2e/renders.sha256
//
// It prints a line per render (OK, DIFFERS or FAILED, and the time it took) and per song played (its
// sandboxes), then the count, and exits 0 only when every render of the record was made and each
// matches it, and no song holds more sandboxes than modules. Node's own modules only.

import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { performance } from "node:perf_hooks";

import { load } from "./engine.mjs";

const [enginePath, bundles, recordPath] = process.argv.slice(2);
if (!enginePath || !bundles || !recordPath) {
  console.error("usage: node core/web/js/render-node.mjs <engine.wasm> <bundles> <record>");
  process.exit(2);
}

/** The record: each render's file name and its SHA-256. */
const record = new Map();
for (const line of readFileSync(recordPath, "utf8").split("\n")) {
  const at = line.indexOf("  ");
  if (at > 0) record.set(line.slice(at + 2).trim(), line.slice(0, at));
}

/** Every file under `dir`, by its path relative to it, `/`-separated. */
function files(dir, under = dir, out = []) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) files(p, under, out);
    else out.push([relative(under, p).split(sep).join("/"), p]);
  }
  return out;
}

const sha = (bytes) => createHash("sha256").update(bytes).digest("hex");

const started = performance.now();
const engine = await load(readFileSync(enginePath));
const loaded = performance.now() - started;
let matched = 0;
const made = new Set();
const differ = [];
const crowded = [];
for (const name of readdirSync(bundles).sort()) {
  const root = `/${name}`;
  engine.forget();
  for (const [rel, p] of files(join(bundles, name))) engine.give(`${root}/${rel}`, readFileSync(p));
  let song;
  try {
    song = engine.open(root);
  } catch (e) {
    console.log(`FAILED   ${name}: ${e.message}`);
    differ.push(`${name}.wav`, `${name}-from4-for6.wav`);
    continue;
  }
  for (const [suffix, opts] of [["", {}], ["-from4-for6", { from: 4, seconds: 6 }]]) {
    const file = `${name}${suffix}.wav`;
    const t0 = performance.now();
    let wav;
    try {
      wav = song.render(opts);
    } catch (e) {
      differ.push(file);
      console.log(`FAILED   ${file}: ${e.message}`);
      continue;
    }
    const ms = performance.now() - t0;
    const got = sha(wav);
    made.add(file);
    const want = record.get(file);
    if (want === got) {
      matched += 1;
      console.log(`OK       ${file}  ${ms.toFixed(0)} ms`);
    } else {
      differ.push(file);
      console.log(`DIFFERS  ${file}  ${got}, the record ${want ?? "none"}  ${ms.toFixed(0)} ms`);
    }
  }
  // Played from 0: the stream's plan, built, holds every sandbox it plays with.
  try {
    song.play({});
    const { modules, kernels } = engine.held();
    const ok = kernels <= modules;
    if (!ok) crowded.push(name);
    console.log(`${ok ? "OK      " : "CROWDED "} ${name}: ${kernels} sandboxes of kernels, of ${modules} modules`);
  } catch (e) {
    crowded.push(name);
    console.log(`FAILED   ${name} played: ${e.message}`);
  }
}
const took = ((performance.now() - started) / 1000).toFixed(1);
console.log(`engine loaded in ${loaded.toFixed(0)} ms; ${made.size} renders in ${took} s`);
console.log(`${matched} of ${record.size} match ${recordPath}`);
const missing = [...record.keys()].filter((f) => !made.has(f) && !differ.includes(f));
if (missing.length) console.log(`not made: ${missing.join(", ")}`);
if (crowded.length) console.log(`more sandboxes than modules: ${crowded.join(", ")}`);
if (differ.length || missing.length || crowded.length || matched !== record.size) process.exit(1);
