#!/bin/bash
# In short: the 26 renders through the web engine, in Node (PLAT-4; the web engine note, track
# `web-node`). Each song e2e/baseline.sh renders is exported as a web bundle (core/web/bundles.sh:
# `m2 export --web` with a scratch HOME), and given to the engine as bytes by
# core/web/js/render-node.mjs, which renders it whole and 6 s from 4 s in and checks each WAV
# against e2e/renders.sha256.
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
"$REPO/core/web/bundles.sh" "$OUT"
cd "$REPO" && node core/web/js/render-node.mjs "$ENGINE" "$OUT/bundles" e2e/renders.sha256
