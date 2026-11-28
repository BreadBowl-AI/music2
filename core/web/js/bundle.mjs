// In short: a web bundle fetched and checked (WEB-8, NET-7; the web player note, track `web-net`):
// its manifest, `m2web.json`, then each file it lists, each held to the size and the SHA-256 the
// manifest gives, or refused in plain words that name the file and what was wrong. Runs in a page
// or a Worker (worker.mjs runs it, beside the engine). Each request is a GET with no cookie, no
// referrer and no redirect; a checked file is kept in Cache Storage under its hash, so the next
// open, of this bundle or another on the site, fetches nothing for it.
//
//   const { manifest, files, fetched } = await fetchBundle(url, options)
//     url       the bundle's folder: https://, or http:// to this computer
//     options   reads      { format, ir, abi }: what the engine reads (engine.reads()); required
//               integrity  "sha256-<base64>" of m2web.json, as `m2 export --web` prints it
//               maxBytes   the most bytes the whole bundle may be, as decoded (MAX_BYTES)
//               cache      false: nothing read from Cache Storage, nothing kept (true)
//               signal     an AbortSignal that stops the downloads
//               progress   (done, total) => …, in bytes, as they come
//     files     [path, Uint8Array] pairs, m2web.json's first; fetched: how many requests it made

/** The most a manifest may be: it has no size known before it comes (the starter's is 5 KB). */
export const MANIFEST_LIMIT = 1 << 20;
/** The most a whole bundle may be unless the page says otherwise (WEB-8 says why). */
export const MAX_BYTES = 256_000_000;
/** The Cache Storage that keeps checked files, by hash. */
export const CACHE = "music2-web";
/** A file's place in the cache: its hash alone, at an address that is never fetched. */
const key = (hex) => `https://music2.invalid/sha256/${hex}`;
const MANIFEST = "m2web.json";
const AGAIN = "Export the song again with the music2 that matches this @music2/web, or use the @music2/web that matches the bundle.";

/** A size in words, as `m2 export` says it: `393 KB`, `1.8 MB`. */
export function size(b) {
  if (b < 1000) return `${b} bytes`;
  if (b < 1e6) return `${Math.round(b / 1000)} KB`;
  return `${(b / 1e6).toFixed(1).replace(/\.0$/, "")} MB`;
}

const hex = (b) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");
const sha256 = async (b) => hex(await crypto.subtle.digest("SHA-256", b));
const refused = (words) => new Error(words);

/** NET-7: the bundle's folder, or refused before any request. */
function folder(url) {
  let u;
  try {
    u = new URL(url, globalThis.location?.href);
  } catch {
    throw refused(`The song's address doesn't read as one: ${url}.`);
  }
  if (u.username || u.password) throw refused("The song's address has a name or password in it: music2 sends neither.");
  const here = ["localhost", "127.0.0.1", "[::1]"].includes(u.hostname);
  if (!(u.protocol === "https:" || (u.protocol === "http:" && here))) {
    throw refused("music2 opens songs over https only (or http on this computer, for testing).");
  }
  u.search = "";
  u.hash = "";
  if (!u.pathname.endsWith("/")) u.pathname += "/";
  return u;
}

/** WEB-8 step 3: a path's names, or the words why it is refused. */
function names(path) {
  const parts = path.split("/");
  let depth = 0;
  let leaves = path.startsWith("/");
  let plain = !leaves && !path.includes("\\");
  for (const n of parts) {
    if (n === "" || n === ".") plain = false;
    else if (n === "..") {
      plain = false;
      if (--depth < 0) leaves = true;
    } else depth++;
  }
  if (leaves) throw refused(`The bundle names a file outside its folder (${path}): refused.`);
  if (!plain) throw refused(`The bundle names a file by a path that isn't plain (${path}): refused.`);
  return parts;
}

/** WEB-8 step 2: the manifest's fields, each of its kind, and the versions the engine reads. */
function read(bytes, reads) {
  let m;
  try {
    m = JSON.parse(new TextDecoder("utf-8", { fatal: true }).decode(bytes));
  } catch (e) {
    throw refused(`${MANIFEST} doesn't read: it isn't JSON (${e?.message ?? e}).`);
  }
  const bad = (what) => refused(`${MANIFEST} doesn't read: ${what}.`);
  if (m === null || typeof m !== "object" || Array.isArray(m)) throw bad("it isn't an object");
  const who = typeof m.music2 === "string" ? ` (music2 ${m.music2} wrote it)` : "";
  for (const [field, words] of [
    ["format", (got, want) => `This bundle is format ${got}${who}; this @music2/web reads format ${want}.`],
    ["ir", (got, want) => `This bundle's graph is IR version ${got}${who}; this @music2/web reads IR version ${want}.`],
    ["abi", (got, want) => `This bundle's kernels are kernel ABI version ${got}${who}; this @music2/web reads kernel ABI version ${want}.`],
  ]) {
    if (!Number.isSafeInteger(m[field])) throw bad(`its ${field} isn't a whole number`);
    if (m[field] !== reads[field]) throw refused(`${words(m[field], reads[field])} ${AGAIN}`);
  }
  if (typeof m.music2 !== "string") throw bad("its music2 isn't the version that wrote it");
  const s = m.song;
  if (s === null || typeof s !== "object") throw bad("its song isn't an object");
  if (typeof s.name !== "string") throw bad("its song has no name");
  if (!Number.isSafeInteger(s.sample_rate) || s.sample_rate <= 0) throw bad("its song's sample_rate isn't a whole number above 0");
  if (typeof s.seconds !== "number" || !(s.seconds >= 0)) throw bad("its song's seconds isn't a number of seconds");
  for (const list of ["tracks", "packs", "credits", "files"]) {
    if (!Array.isArray(m[list])) throw bad(`its ${list} isn't a list`);
  }
  m.files.forEach((f, i) => {
    if (f === null || typeof f !== "object" || typeof f.path !== "string") throw bad(`files[${i}] has no path`);
    if (!Number.isSafeInteger(f.size) || f.size < 0) throw bad(`the size of ${f.path} isn't a whole number of bytes`);
    if (typeof f.sha256 !== "string" || !/^sha256:[0-9a-f]{64}$/.test(f.sha256)) throw bad(`the sha256 of ${f.path} isn't "sha256:" and 64 hex digits`);
  });
  return m;
}

/** The page's `integrity` as hex, or refused. */
function pinned(integrity) {
  const raw = /^sha256-([A-Za-z0-9+/]{43}=)$/.exec(String(integrity));
  const bytes = raw && Uint8Array.from(atob(raw[1]), (c) => c.charCodeAt(0));
  if (!bytes || bytes.length !== 32) {
    throw refused("The page's integrity isn't one music2 reads: it is sha256- and m2web.json's SHA-256 in base64, as m2 export --web prints it.");
  }
  return hex(bytes);
}

export async function fetchBundle(url, { reads, integrity, maxBytes = MAX_BYTES, cache = true, signal, progress } = {}) {
  if (!reads) throw new Error("fetchBundle needs `reads`, what the engine reads (engine.reads())");
  if (!globalThis.crypto?.subtle) {
    throw refused("This page isn't a secure context (https), so the browser gives it no SHA-256 to check the song's files with.");
  }
  const base = folder(url);
  const host = base.host;
  const want = integrity === undefined || integrity === null ? null : pinned(integrity);
  if (!Number.isSafeInteger(maxBytes) || maxBytes <= 0) throw refused("maxBytes is the most bytes the page allows the bundle: a whole number above 0.");
  const stop = new AbortController();
  const stopped = () => refused("Opening the song was stopped.");
  if (signal?.aborted) throw stopped();
  const abort = () => stop.abort();
  signal?.addEventListener("abort", abort, { once: true });
  try {
    return await fetchAll({ base, host, want, maxBytes, cache, reads, signal, progress, stop, stopped });
  } finally {
    signal?.removeEventListener("abort", abort);
  }
}

/** Steps 2 to 6, once the address is checked: the downloads `stop` stops. */
async function fetchAll({ base, host, want, maxBytes, cache, reads, signal, progress, stop, stopped }) {

  let store = null;
  if (cache && globalThis.caches) {
    try {
      store = await caches.open(CACHE);
    } catch {
      store = null; // No cache here (a private window, a full disk): every file is fetched.
    }
  }
  /** The file kept under `hex`, checked again (by its size too, unless null): its bytes, or null. */
  const kept = async (hex, bytes) => {
    if (!store) return null;
    try {
      const answer = await store.match(key(hex));
      if (!answer) return null;
      const b = new Uint8Array(await answer.arrayBuffer());
      if ((bytes === null || b.length === bytes) && (await sha256(b)) === hex) return b;
      await store.delete(key(hex));
    } catch {
      // A cache that can't be read is passed by.
    }
    return null;
  };
  const keep = async (hex, b) => {
    if (!store) return;
    try {
      await store.put(key(hex), new Response(b, { headers: { "Content-Type": "application/octet-stream" } }));
    } catch {
      // A cache that can't be written (a full disk) is passed by.
    }
  };

  let done = 0;
  let total = 0;
  let fetched = 0;
  /** `name`, at `at`, as its decoded bytes: `exact` of them, or at most `limit` when that's null. */
  const get = async (name, at, { exact = null, limit = exact, fresh = false } = {}) => {
    let answer;
    try {
      fetched++;
      answer = await fetch(at, {
        method: "GET",
        credentials: "omit",
        referrerPolicy: "no-referrer",
        redirect: "manual",
        cache: fresh ? "no-cache" : "default",
        signal: stop.signal,
      });
    } catch (e) {
      if (signal?.aborted) throw stopped();
      if (stop.signal.aborted) throw e;
      throw refused(`Couldn't fetch ${name} from ${host}: the server didn't answer, or it doesn't let this page read it (CORS).`);
    }
    if (answer.type === "opaqueredirect" || (answer.status >= 300 && answer.status < 400)) {
      throw refused(`Couldn't fetch ${name} from ${host}: the server sends it elsewhere (a redirect), and music2 fetches only from the bundle's own address.`);
    }
    if (!answer.ok) throw refused(`Couldn't fetch ${name} from ${host}: the server answered ${answer.status}${answer.statusText ? ` ${answer.statusText}` : ""}.`);
    // NET-7: counted on the decoded bytes, as they come, and stopped as soon as it is over.
    const reader = answer.body.getReader();
    const chunks = [];
    let got = 0;
    const out = exact === null ? null : new Uint8Array(exact);
    try {
      for (;;) {
        const { done: end, value } = await reader.read();
        if (end) break;
        if (got + value.length > limit) {
          reader.cancel().catch(() => {});
          throw refused(exact === null ? `${name} is bigger than a manifest may be (${size(limit)}).` : `${name} is bigger than the bundle says.`);
        }
        if (out) out.set(value, got);
        else chunks.push(value);
        got += value.length;
        done += value.length;
        progress?.(done, total);
      }
    } catch (e) {
      if (signal?.aborted) throw stopped();
      if (stop.signal.aborted || !(e instanceof TypeError)) throw e;
      throw refused(`Couldn't fetch ${name} from ${host}: the server stopped sending it.`);
    }
    if (out) {
      if (got < exact) throw refused(`${name} is smaller than the bundle says: the host cut it short, or a copy is half written. Export it again.`);
      return out;
    }
    const all = new Uint8Array(got);
    let o = 0;
    for (const c of chunks) {
      all.set(c, o);
      o += c.length;
    }
    return all;
  };

  // Step 2: the manifest, from the cache when the page pinned it, else asked again.
  let bytes = want ? await kept(want, null) : null;
  if (!bytes) {
    bytes = await get(MANIFEST, new URL(MANIFEST, base), { limit: MANIFEST_LIMIT, fresh: true });
    const hash = await sha256(bytes);
    if (want && hash !== want) throw refused(`${MANIFEST} isn't the file this page asked for: its hash differs.`);
    await keep(hash, bytes);
  }
  const manifest = read(bytes, reads);

  // Step 3: the paths, each name encoded, all before any file is fetched.
  const seen = new Set([MANIFEST]);
  const wanted = manifest.files.map((f) => {
    const parts = names(f.path);
    if (seen.has(f.path)) throw refused(`The bundle names ${f.path} twice: refused.`);
    seen.add(f.path);
    const at = new URL(parts.map(encodeURIComponent).join("/"), base);
    if (at.origin !== base.origin || !at.pathname.startsWith(base.pathname) || at.search || at.hash) {
      throw refused(`The bundle names a file outside its folder (${f.path}): refused.`);
    }
    return { ...f, at, hex: f.sha256.slice(7) };
  });

  // Step 4: the limit.
  total = bytes.length + wanted.reduce((a, f) => a + f.size, 0);
  if (total > maxBytes) throw refused(`The bundle is ${size(total)}; this page allows ${size(maxBytes)}.`);
  done = bytes.length;
  progress?.(done, total);

  // Steps 5 and 6: each file, from the cache or fetched, its hash checked, then kept. The first
  // refusal stops the others.
  const files = await Promise.all(
    wanted.map(async (f) => {
      try {
        const cached = await kept(f.hex, f.size);
        if (cached) {
          done += f.size;
          progress?.(done, total);
          return [f.path, cached];
        }
        const b = await get(f.path, f.at, { exact: f.size });
        if ((await sha256(b)) !== f.hex) {
          throw refused(`${f.path} isn't the file the bundle names: its hash differs. The host changed it, or a copy is half written. Export it again.`);
        }
        await keep(f.hex, b);
        return [f.path, b];
      } catch (e) {
        stop.abort();
        throw e;
      }
    }),
  );
  return { manifest, files: [[MANIFEST, bytes], ...files], fetched };
}
