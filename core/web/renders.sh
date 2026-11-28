#!/bin/bash
# In short: the 26 renders through the web engine, in Node (PLAT-4; the web engine note, track
# `web-node`). Each song e2e/baseline.sh renders is copied, exported as a web bundle by `m2 export
# --web` with a scratch HOME, and given to the engine as bytes by core/web/js/render-node.mjs,
# which renders it whole and 6 s from 4 s in and checks each WAV against e2e/renders.sha256.
#
#   M2=<m2 binary> ENGINE=<m2_web.wasm> core/web/renders.sh <out-dir>
#
# M2 is any build of `m2` from this checkout; ENGINE is the engine module, built by
#   cargo build --locked --release --target wasm32-unknown-unknown -p m2-web
# (<target>/wasm32-unknown-unknown/release/m2_web.wasm). <out-dir> gets the bundles and the logs;
# what was there is replaced. Needs Node 24. Exit 0 only when all 26 match. Written for bash 3.2.
set -eu

REPO=$(cd "$(dirname "$0")/../.." && pwd)
usage() { sed -n '2,13p' "$0" >&2; exit 2; }
[ $# -eq 1 ] || usage
[ -n "${M2:-}" ] && [ -x "$M2" ] || { echo "core/web/renders.sh: M2 must name an m2 binary" >&2; usage; }
[ -n "${ENGINE:-}" ] && [ -f "$ENGINE" ] || { echo "core/web/renders.sh: ENGINE must name the engine module" >&2; usage; }
ENGINE=$(cd "$(dirname "$ENGINE")" && pwd)/$(basename "$ENGINE")
mkdir -p "$1"
OUT=$(cd "$1" && pwd)
# m2 installs the packs music2 ships into the scratch HOME's store, read-only (PACK-6, PACK-16).
if [ -e "$OUT/home" ]; then chmod -R u+w "$OUT/home"; fi
rm -rf "$OUT/fx" "$OUT/home" "$OUT/bundles"
mkdir -p "$OUT/fx" "$OUT/home" "$OUT/bundles"

# The songs e2e/baseline.sh renders: render-node.mjs fails unless every render of the record is made.
for f in examples/arp examples/first-song examples/resample examples/sounds examples/sampler templates/starter templates/empty \
  core/session/tests/fixtures/sampler-regions core/session/tests/fixtures/meters core/session/tests/fixtures/clip \
  core/session/tests/fixtures/vocoder core/session/tests/fixtures/flanger core/session/tests/fixtures/grains; do
  name=$(echo "$f" | tr / -)
  mkdir -p "$OUT/fx/$(dirname "$f")"
  cp -R "$REPO/$f" "$OUT/fx/$f"
  if ! env HOME="$OUT/home" M2_AUDIO=none M2_MIDI=none M2_STD="$REPO/std" M2_PACKS="$REPO/packs" \
      "$M2" export "$OUT/fx/$f" --web "$OUT/bundles/$name" > "$OUT/export-$name.log" 2>&1; then
    echo "core/web/renders.sh: m2 export $f --web failed:" >&2
    cat "$OUT/export-$name.log" >&2
    exit 1
  fi
done
chmod -R u+w "$OUT/home"
rm -rf "$OUT/fx" "$OUT/home"
cd "$REPO" && node core/web/js/render-node.mjs "$ENGINE" "$OUT/bundles" e2e/renders.sha256
