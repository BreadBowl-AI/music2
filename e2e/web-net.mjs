// How a page fetches a web bundle (the web player note, track `web-net`; NET-7, WEB-8). On a
// static server of its own, cross-origin isolated, a page starts the engine in a Worker
// (core/web/js/player.mjs), which opens templates/starter's web bundle, and variants of it the
// server makes as it answers, each refused in words (or opened) as WEB-8 says:
//   - a changed byte, a file one byte over its size, a file that never ends (stopped soon), one a
//     byte short, a wrong `integrity`, a path with `..` (and the other paths that aren't plain),
//     another format and IR version, a manifest that doesn't read, a bundle over `maxBytes`, an
//     address that isn't https, a redirect, a 404, a server that doesn't answer;
//   - a std that isn't music2's, though the manifest lists its hash, is refused in words (WEB-4);
//   - a gzip-compressed answer opens: its decoded bytes are counted and hashed;
//   - a file named with a space, `#`, `?` and `%` is fetched with each encoded;
//   - each request is a GET with no Cookie (the origin has one) and no Referer;
//   - a second open fetches only the manifest, and nothing with `integrity`; with `cache: false`
//     everything; a cached file that was changed is fetched again.
//
//   node e2e/web-net.mjs <root> <home> <m2 cli> <engine>     (the `web` kind)
import crypto from "node:crypto";
import fs from "node:fs";
import http from "node:http";
import path from "node:path";
import zlib from "node:zlib";
import { REPO, bundles, check, counts, open } from "./weblib.mjs";

const [ROOT, , CLI, ENGINE] = process.argv.slice(2);
if (!fs.existsSync(ENGINE ?? "")) {
  check(false, `the engine module is at ${ENGINE}: build it with cargo build --locked --release --target wasm32-unknown-unknown -p m2-web`);
  process.exit(1);
}
const dir = path.join(bundles(CLI, path.join(ROOT, "web-net"), ["templates/starter"]), "templates-starter");
const MANIFEST = fs.readFileSync(path.join(dir, "m2web.json"));
const listed = JSON.parse(MANIFEST).files;
const N = listed.length;
const sha = (b) => crypto.createHash("sha256").update(b).digest();
const INTEGRITY = `sha256-${sha(MANIFEST).toString("base64")}`;
/** WEB-8's sizes in words, as `m2 export` says them. */
const size = (b) => (b < 1000 ? `${b} bytes` : b < 1e6 ? `${Math.round(b / 1000)} KB` : `${(b / 1e6).toFixed(1).replace(/\.0$/, "")} MB`);
const TOTAL = MANIFEST.length + listed.reduce((a, f) => a + f.size, 0);

const ODD = { path: "assets/odd #1?%.txt", body: Buffer.from("a name with a space, a # and a ?\n") };
/** A manifest changed by `f`. */
const edited = (f) => {
  const m = JSON.parse(MANIFEST);
  f(m);
  return Buffer.from(JSON.stringify(m));
};
/** Each variant: what its manifest is, and what it does to a file's answer. */
const VARIANTS = {
  good: {},
  gzip: { gzip: true },
  changed: { file: (p, b) => (p === "ir.json" ? Buffer.concat([Buffer.from([b[0] ^ 1]), b.subarray(1)]) : b) },
  bigger: { file: (p, b) => (p === "ir.json" ? Buffer.concat([b, Buffer.from(" ")]) : b) },
  shorter: { file: (p, b) => (p === "ir.json" ? b.subarray(0, b.length - 1) : b) },
  endless: { endless: "ir.json" },
  gone: { file: (p, b) => (p === "ir.json" ? null : b) },
  odd: { manifest: edited((m) => m.files.push({ path: ODD.path, size: ODD.body.length, sha256: `sha256:${sha(ODD.body).toString("hex")}` })) },
  format2: { manifest: edited((m) => Object.assign(m, { format: 2, music2: "0.5.0" })) },
  ir3: { manifest: edited((m) => Object.assign(m, { ir: 3, music2: "0.6.0" })) },
  notjson: { manifest: Buffer.from(`${MANIFEST.toString().slice(0, 100)}`) },
  nofiles: { manifest: edited((m) => (m.files = "every file")) },
  redirect: { redirect: true },
};
// std with a custom section added to its module (still a valid module, as apps/m2/tests/export.rs's
// a_changed_std_is_refused makes it), and a manifest that lists it: every hash right, but not std
// as music2 ships it (WEB-4).
const STD = listed.find((f) => f.path.endsWith("/std.wasm")).path;
const OTHER_STD = Buffer.concat([fs.readFileSync(path.join(dir, STD)), Buffer.from([0, 2, 1, 0x78])]);
VARIANTS.otherstd = {
  manifest: edited((m) => Object.assign(m.files.find((f) => f.path === STD), { size: OTHER_STD.length, sha256: `sha256:${sha(OTHER_STD).toString("hex")}` })),
  file: (p, b) => (p === STD ? OTHER_STD : b),
};
const PATHS = {
  dotdot: ["../x.wav", "The bundle names a file outside its folder (../x.wav): refused."],
  inner: ["data/../../x.wav", "The bundle names a file outside its folder (data/../../x.wav): refused."],
  absolute: ["/etc/passwd", "The bundle names a file outside its folder (/etc/passwd): refused."],
  empty: ["data//x.json", "The bundle names a file by a path that isn't plain (data//x.json): refused."],
  backslash: ["data\\x.json", "The bundle names a file by a path that isn't plain (data\\x.json): refused."],
  dot: ["./ir.json", "The bundle names a file by a path that isn't plain (./ir.json): refused."],
  twice: ["ir.json", "The bundle names ir.json twice: refused."],
};
for (const [name, [p]] of Object.entries(PATHS)) {
  VARIANTS[name] = { manifest: edited((m) => m.files.push({ path: p, size: 1, sha256: `sha256:${"0".repeat(64)}` })) };
}

// The server: the page, the glue, the engine, and the bundle's variants at /b/<variant>/; each
// request under /b/ and /probe logged with its headers.
const isolated = { "Cross-Origin-Opener-Policy": "same-origin", "Cross-Origin-Embedder-Policy": "require-corp" };
const TYPES = { ".mjs": "text/javascript", ".json": "application/json", ".wasm": "application/wasm" };
const log = [];
const server = http.createServer((req, res) => {
  const raw = new URL(req.url, "http://x").pathname;
  const url = decodeURIComponent(raw);
  if (url.startsWith("/b/") || url === "/probe") log.push({ raw, method: req.method, headers: req.headers });
  const send = (status, headers, body) => res.writeHead(status, { ...isolated, ...headers }).end(body);
  if (url === "/") return send(200, { "Content-Type": "text/html" }, "<!doctype html><title>m2 web-net</title>");
  if (url === "/probe") return send(200, {}, "");
  if (url.startsWith("/js/")) return file(path.join(REPO, "core/web/js", path.basename(url)));
  if (url === "/engine.wasm") return file(ENGINE);
  const [, , variant, ...rest] = url.split("/");
  const v = VARIANTS[variant];
  if (!v) return send(404, {});
  const at = rest.join("/");
  if (v.redirect) return send(302, { Location: `/b/good/${rest.map(encodeURIComponent).join("/")}` });
  let body;
  if (at === "m2web.json") body = v.manifest ?? MANIFEST;
  else if (at === ODD.path && variant === "odd") body = ODD.body;
  else if (listed.some((f) => f.path === at)) body = fs.readFileSync(path.join(dir, at));
  else return send(404, {});
  if (v.file) body = v.file(at, body);
  if (body === null) return send(404, {});
  const type = TYPES[path.extname(at)] ?? "application/octet-stream";
  if (v.endless === at) {
    // As much as it is let send: the page must stop it soon after its size.
    const sent = (log.at(-1).sent = { bytes: 0, closed: false });
    sent.ended = new Promise((r) => res.on("close", () => r((sent.closed = true))));
    res.writeHead(200, { ...isolated, "Content-Type": type });
    const chunk = Buffer.alloc(65536, 32);
    const more = () => {
      while (!sent.closed && sent.bytes < 256 << 20) {
        sent.bytes += chunk.length;
        if (!res.write(chunk)) return res.once("drain", more);
      }
      res.end();
    };
    return more();
  }
  if (v.gzip) {
    const z = zlib.gzipSync(body);
    log.at(-1).gzip = true;
    return send(200, { "Content-Type": type, "Content-Encoding": "gzip", "Content-Length": z.length }, z);
  }
  send(200, { "Content-Type": type, "Content-Length": body.length }, body);

  function file(f) {
    if (!fs.existsSync(f)) return send(404, {});
    const b = fs.readFileSync(f);
    send(200, { "Content-Type": TYPES[path.extname(f)] ?? "application/octet-stream", "Content-Length": b.length }, b);
  }
});
await new Promise((r) => server.listen(0, "127.0.0.1", r));
const BASE = `http://127.0.0.1:${server.address().port}`;
const HOST = `127.0.0.1:${server.address().port}`;
// A port nothing answers on.
const closed = await new Promise((r) => {
  const s = http.createServer().listen(0, "127.0.0.1", () => {
    const port = s.address().port;
    s.close(() => r(port));
  });
});

const errors = [];
const { browser, page } = await open(BASE, errors);
/** Open `url` in the Worker with `options`: { song } or { error }, and the requests it made. */
async function opening(url, options) {
  const from = log.length;
  const got = await page.evaluate(
    async (url, options) => {
      try {
        return { song: await globalThis.p.open(url, options) };
      } catch (e) {
        return { error: String(e?.message ?? e) };
      }
    },
    url,
    options,
  );
  // Only this bundle's requests: a refused open may leave others of its own on the way.
  const under = new URL(url).pathname;
  return { ...got, asked: log.slice(from).filter((a) => a.raw.startsWith(under)) };
}
const said = (got) => (got.error ? `"${got.error}"` : `it opened (${got.song?.name})`);
try {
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

  // The origin has a cookie, and a page's own fetch sends it and a Referer: the loader's mustn't.
  await page.evaluate(() => (document.cookie = "m2secret=1; path=/"));
  const from = log.length;
  await page.evaluate(() => fetch("/probe"));
  const probe = log[from]?.headers ?? {};
  check(/m2secret=1/.test(probe.cookie ?? "") && Boolean(probe.referer), `the page's own fetch sends the origin's cookie and a Referer (${JSON.stringify({ cookie: probe.cookie, referer: probe.referer })})`);

  // NET-7, WEB-8 step 6: the cache.
  let got = await opening(`${BASE}/b/good/`, { integrity: INTEGRITY });
  check(got.song?.name === "Starter beat" && got.asked.length === N + 1, `the starter's bundle opens with its integrity, fetching its ${N + 1} files: ${said(got)}, ${got.asked.length} requests`);
  got = await opening(`${BASE}/b/good/`, { integrity: INTEGRITY });
  check(got.song?.name === "Starter beat" && got.asked.length === 0, `a second open with the integrity fetches nothing: ${said(got)}, ${got.asked.length} requests`);
  got = await opening(`${BASE}/b/good/`);
  check(got.song?.name === "Starter beat" && got.asked.length === 1 && got.asked[0].raw === "/b/good/m2web.json", `a second open without it fetches only m2web.json: ${said(got)}, ${got.asked.map((a) => a.raw).join(" ")}`);
  got = await opening(`${BASE}/b/good/`, { cache: false });
  check(got.song && got.asked.length === N + 1, `with cache: false, every file is fetched: ${said(got)}, ${got.asked.length} requests`);
  const ir = listed.find((f) => f.path === "ir.json").sha256.slice(7);
  const tampered = await page.evaluate(async (hex) => {
    const c = await caches.open("music2-web");
    const key = `https://music2.invalid/sha256/${hex}`;
    if (!(await c.match(key))) return false;
    await c.put(key, new Response("not the graph"));
    return true;
  }, ir);
  got = await opening(`${BASE}/b/good/`);
  check(tampered && got.song && got.asked.map((a) => a.raw).join(" ") === "/b/good/m2web.json /b/good/ir.json", `a cached file that was changed is fetched again: ${said(got)}, ${tampered ? got.asked.map((a) => a.raw).join(" ") : "ir.json wasn't in the cache"}`);

  // WEB-8 step 2: the integrity, the format, the fields.
  got = await opening(`${BASE}/b/good/`, { integrity: `sha256-${sha(Buffer.from("another")).toString("base64")}` });
  check(got.error === "m2web.json isn't the file this page asked for: its hash differs." && got.asked.length === 1, `a wrong integrity is refused in words, before any other fetch: ${said(got)}`);
  got = await opening(`${BASE}/b/format2/`, { cache: false });
  check(got.error === "This bundle is format 2 (music2 0.5.0 wrote it); this @music2/web reads format 1. Export the song again with the music2 that matches this @music2/web, or use the @music2/web that matches the bundle.", `another format is refused in words: ${said(got)}`);
  got = await opening(`${BASE}/b/ir3/`, { cache: false });
  check(got.error === "This bundle's graph is IR version 3 (music2 0.6.0 wrote it); this @music2/web reads IR version 2. Export the song again with the music2 that matches this @music2/web, or use the @music2/web that matches the bundle.", `another IR version is refused in words: ${said(got)}`);
  got = await opening(`${BASE}/b/notjson/`, { cache: false });
  check(/^m2web\.json doesn't read: it isn't JSON/.test(got.error ?? ""), `a manifest that isn't JSON is refused in words: ${said(got)}`);
  got = await opening(`${BASE}/b/nofiles/`, { cache: false });
  check(got.error === "m2web.json doesn't read: its files isn't a list.", `a manifest whose files isn't a list is refused in words: ${said(got)}`);

  // WEB-8 step 3: the paths, before any file is fetched.
  for (const [name, [p, words]] of Object.entries(PATHS)) {
    got = await opening(`${BASE}/b/${name}/`, { cache: false });
    check(got.error === words && got.asked.length === 1, `a path ${JSON.stringify(p)} is refused in words before any file is fetched: ${said(got)}, ${got.asked.length} requests`);
  }
  got = await opening(`${BASE}/b/odd/`, { cache: false });
  const odd = got.asked.map((a) => a.raw).filter((r) => r.startsWith("/b/odd/assets/"));
  check(got.song && odd.join() === "/b/odd/assets/odd%20%231%3F%25.txt", `a name with a space, #, ? and % is fetched with each encoded: ${said(got)}, ${odd.join(" ")}`);

  // WEB-8 step 4: the limits.
  got = await opening(`${BASE}/b/good/`, { cache: false, maxBytes: 100000 });
  check(got.error === `The bundle is ${size(TOTAL)}; this page allows 100 KB.` && got.asked.length === 1, `a bundle over maxBytes is refused in words before any file is fetched: ${said(got)}`);
  got = await opening(`${BASE}/b/bigger/`, { cache: false });
  check(got.error === "ir.json is bigger than the bundle says.", `a file a byte over its size is refused in words: ${said(got)}`);
  got = await opening(`${BASE}/b/endless/`, { cache: false });
  const sent = got.asked.find((a) => a.sent)?.sent;
  // The page has stopped reading by now; the server hears it close a moment later (5 s at most).
  if (sent) await Promise.race([sent.ended, new Promise((r) => setTimeout(r, 5000))]);
  check(got.error === "ir.json is bigger than the bundle says." && sent?.closed && sent.bytes < 16 << 20, `a file that never ends is refused in words, and stopped soon: ${said(got)}, ${sent ? `${sent.bytes} bytes sent, ${sent.closed ? "closed" : "still open"}` : "not asked"}`);
  got = await opening(`${BASE}/b/shorter/`, { cache: false });
  check(got.error === "ir.json is smaller than the bundle says: the host cut it short, or a copy is half written. Export it again.", `a file a byte short is refused in words: ${said(got)}`);

  // WEB-8 step 5: the hashes; NET-7: decoded bytes.
  got = await opening(`${BASE}/b/changed/`, { cache: false });
  check(got.error === "ir.json isn't the file the bundle names: its hash differs. The host changed it, or a copy is half written. Export it again.", `a changed byte is refused in words: ${said(got)}`);
  got = await opening(`${BASE}/b/otherstd/`, { cache: false });
  const version = STD.split("/")[2];
  check(got.error === `This bundle's std (std ${version}) isn't std as music2 ships it: its m2pkg.toml or its kernels changed. A web page trusts only std as music2 ships it, by its hash. Export the song again with the std that came with music2.`, `a std that isn't music2's, every hash in the manifest right, is refused in words (WEB-4): ${said(got)}`);
  got = await opening(`${BASE}/b/gzip/`, { cache: false });
  const zipped = got.asked.filter((a) => a.gzip).length;
  check(got.song && got.asked.length === N + 1 && zipped === N + 1, `a bundle the host compresses (Content-Encoding: gzip) opens: its decoded bytes counted and hashed: ${said(got)}, ${zipped} of ${got.asked.length} answers compressed`);

  // NET-7: the address, the answers.
  got = await opening("https://user:secret@example.com/songs/starter/");
  check(got.error === "The song's address has a name or password in it: music2 sends neither." && got.asked.length === 0, `an address with a password in it is refused in words: ${said(got)}`);
  got = await opening("http://example.com/songs/starter/");
  check(got.error === "music2 opens songs over https only (or http on this computer, for testing).", `an http address of another computer is refused in words: ${said(got)}`);
  got = await opening(`${BASE}/b/redirect/`, { cache: false });
  check(got.error === `Couldn't fetch m2web.json from ${HOST}: the server sends it elsewhere (a redirect), and music2 fetches only from the bundle's own address.` && got.asked.length === 1, `a redirect is refused in words, and not followed: ${said(got)}, ${got.asked.map((a) => a.raw).join(" ")}`);
  got = await opening(`${BASE}/b/none/`, { cache: false });
  check(got.error === `Couldn't fetch m2web.json from ${HOST}: the server answered 404 Not Found.`, `a bundle that isn't there is refused in words: ${said(got)}`);
  got = await opening(`${BASE}/b/gone/`, { cache: false });
  check(got.error === `Couldn't fetch ir.json from ${HOST}: the server answered 404 Not Found.`, `a file that isn't there is refused in words: ${said(got)}`);
  got = await opening(`http://127.0.0.1:${closed}/songs/starter/`);
  check(got.error === `Couldn't fetch m2web.json from 127.0.0.1:${closed}: the server didn't answer, or it doesn't let this page read it (CORS).`, `a server that doesn't answer is refused in words: ${said(got)}`);

  // NET-7: every request the loader made.
  const asked = log.filter((a) => a.raw.startsWith("/b/"));
  const bad = asked.filter((a) => a.method !== "GET" || a.headers.cookie !== undefined || a.headers.referer !== undefined);
  check(asked.length > 0 && bad.length === 0, `each of the loader's ${asked.length} requests is a GET with no Cookie and no Referer${bad.length ? `: ${bad.map((a) => `${a.method} ${a.raw} ${JSON.stringify({ cookie: a.headers.cookie, referer: a.headers.referer })}`).join(", ")}` : ""}`);

  // A refused fetch is the browser's console error ("Failed to load resource"); nothing else is.
  const other = errors.filter((e) => !/Failed to load resource|net::ERR_/.test(e));
  check(other.length === 0, `no other error on the page or in its Worker${other.length ? `: ${other.join(" | ")}` : ""}`);
} finally {
  await browser.close();
  await new Promise((r) => {
    server.close(r);
    server.closeAllConnections();
  });
}
const { pass, fail } = counts();
console.log(`\n${pass} passed, ${fail} failed`);
process.exit(fail ? 1 : 0);
