// What the web engine's suites share (web-renders, web-play, web-bits; the web engine note, track
// `web-chrome`): the songs' web bundles, made by core/web/bundles.sh; a static server on this
// computer, cross-origin isolated (COOP and COEP), serving the glue (core/web/js), the engine
// module and the bundles; and headless Chrome on a blank page of it. Node's own modules and
// puppeteer-core only.
//
//   /                  a blank page
//   /plain/            a blank page that isn't cross-origin isolated (no COOP, no COEP)
//   /js/<file>         core/web/js
//   /engine.wasm       the engine module (m2-web built for wasm32-unknown-unknown); also at
//                      /js/engine.wasm, beside the glue, where @music2/web's index.mjs loads it
//   /bundles/<name>/   a bundle
//   /changed/<name>/   the same bundle, the first byte of its ir.json changed (a file that isn't
//                      the one its manifest lists)
import { execFileSync } from "node:child_process";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import { fileURLToPath } from "node:url";
import puppeteer from "puppeteer-core";
import { real } from "./chrome.mjs";

/** This checkout: the glue served is the one the engine was built with. */
export const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");

let pass = 0;
let fail = 0;
/** One PASS or FAIL line, as run.mjs counts them. */
export const check = (ok, what) => {
  console.log(`${ok ? "PASS" : "FAIL"}  ${what}`);
  ok ? pass++ : fail++;
  return ok;
};
export const counts = () => ({ pass, fail });

/** The bundles of `songs` (paths in this checkout; all 13 of the record without), in `<out>/bundles`. */
export function bundles(cli, out, songs = []) {
  execFileSync("bash", [path.join(REPO, "core/web/bundles.sh"), out, ...songs], {
    env: { ...process.env, M2: cli },
    stdio: ["ignore", "inherit", "inherit"],
  });
  return path.join(out, "bundles");
}

const TYPES = { ".mjs": "text/javascript", ".js": "text/javascript", ".json": "application/json", ".wasm": "application/wasm" };

/** The server: its base URL, and `stop`. */
export async function serve({ engine, bundles: dir }) {
  const isolated = { "Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp" };
  const server = http.createServer((req, res) => {
    const url = decodeURIComponent(new URL(req.url, "http://x").pathname);
    if (url.split("/").includes("..")) return res.writeHead(400, isolated).end();
    if (url === "/") return res.writeHead(200, { ...isolated, "Content-Type": "text/html" }).end("<!doctype html><title>m2 web</title>");
    if (url === "/plain/") return res.writeHead(200, { "Content-Type": "text/html" }).end("<!doctype html><title>m2 web</title>");
    let file = null;
    let changed = false;
    if (url.startsWith("/js/")) file = path.join(REPO, "core/web/js", url.slice(4));
    else if (url === "/engine.wasm") file = engine;
    // Where @music2/web's index.mjs loads it from: beside itself (WEB-9).
    if (url === "/js/engine.wasm") file = engine;
    else if (url.startsWith("/bundles/")) file = path.join(dir, url.slice(9));
    else if (url.startsWith("/changed/")) [file, changed] = [path.join(dir, url.slice(9)), url.endsWith("/ir.json")];
    if (!file || !fs.existsSync(file) || !fs.statSync(file).isFile()) return res.writeHead(404, isolated).end();
    const body = fs.readFileSync(file);
    if (changed) body[0] ^= 1;
    res.writeHead(200, { ...isolated, "Content-Type": TYPES[path.extname(file)] ?? "application/octet-stream", "Content-Length": body.length });
    res.end(body);
  });
  await new Promise((r) => server.listen(0, "127.0.0.1", r));
  const stop = () =>
    new Promise((r) => {
      server.close(r);
      server.closeAllConnections();
    });
  return { url: `http://127.0.0.1:${server.address().port}`, stop };
}

/** Headless Chrome on the server's blank page, sound allowed without a click. Its console's
 * errors go to `errors`. */
export async function open(base, errors = []) {
  const browser = await puppeteer.launch({ executablePath: real, args: ["--no-sandbox", "--autoplay-policy=no-user-gesture-required"] });
  const page = await browser.newPage();
  page.on("console", (m) => m.type() === "error" && errors.push(m.text()));
  page.on("pageerror", (e) => errors.push(String(e)));
  page.on("workercreated", (w) => w.on("console", (m) => m.type() === "error" && errors.push(`Worker: ${m.text()}`)));
  await page.goto(`${base}/`);
  return { browser, page };
}

/** The record's SHA-256 of each render, by its file name. */
export function record() {
  const out = new Map();
  for (const line of fs.readFileSync(path.join(REPO, "e2e/renders.sha256"), "utf8").split("\n")) {
    const at = line.indexOf("  ");
    if (at > 0) out.set(line.slice(at + 2).trim(), line.slice(0, at));
  }
  return out;
}
