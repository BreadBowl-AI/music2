// In short: a web bundle fetched (WEB-1, WEB-2; the web engine note, track `web-chrome`): its
// manifest, `m2web.json`, then each file it lists, each held to the size and the SHA-256 the
// manifest gives (`crypto.subtle`), or refused in words. Runs in a page or a Worker. The loader
// with paths, limits, `integrity` and a cache is track `web-net`'s (web-player.md); this is the
// least the engine needs to be given what the app plays.
//
//   const { manifest, files } = await fetchBundle(url)   files: [path, Uint8Array] pairs,
//                                                        m2web.json's among them

const hex = (b) => [...new Uint8Array(b)].map((x) => x.toString(16).padStart(2, "0")).join("");

async function get(url) {
  const answer = await fetch(url);
  if (!answer.ok) throw new Error(`Couldn't fetch ${url}: ${answer.status} ${answer.statusText}`);
  return new Uint8Array(await answer.arrayBuffer());
}

export async function fetchBundle(url) {
  const base = new URL(url.endsWith("/") ? url : `${url}/`, globalThis.location?.href);
  const bytes = await get(new URL("m2web.json", base));
  const manifest = JSON.parse(new TextDecoder().decode(bytes));
  const files = await Promise.all(
    (manifest.files ?? []).map(async ({ path, size, sha256 }) => {
      const b = await get(new URL(path, base));
      if (b.length !== size) throw new Error(`${path} isn't the file the bundle lists: it is ${b.length} bytes, not ${size}`);
      const got = `sha256:${hex(await crypto.subtle.digest("SHA-256", b))}`;
      if (got !== sha256) throw new Error(`${path} isn't the file the bundle lists: its SHA-256 is ${got.slice(7)}, not ${sha256.slice(7)}`);
      return [path, b];
    }),
  );
  return { manifest, files: [["m2web.json", bytes], ...files] };
}
