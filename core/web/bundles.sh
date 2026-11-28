#!/bin/bash
# In short: the web bundles of the songs e2e/baseline.sh renders (the web engine note, tracks
# `web-node` and `web-chrome`). Each song is copied and exported by `m2 export --web` with a
# scratch HOME, into <out-dir>/bundles/<name>, named as e2e/renders.sha256 names its renders
# (examples/first-song's is `examples-first-song`). core/web/renders.sh renders them in Node; the
# browser suites web-renders and web-play, in Chrome.
#
#   M2=<m2 binary> core/web/bundles.sh <out-dir> [song...]
#
# M2 is any build of `m2` from this checkout. The songs are paths in this checkout; without any,
# the 13 the record renders. <out-dir> gets the bundles and a log of each export; what was there is
# replaced. Exit 0 only when every song was exported. Written for bash 3.2.
set -eu

REPO=$(cd "$(dirname "$0")/../.." && pwd)
usage() { sed -n '2,12p' "$0" >&2; exit 2; }
[ $# -ge 1 ] || usage
[ -n "${M2:-}" ] && [ -x "$M2" ] || { echo "core/web/bundles.sh: M2 must name an m2 binary" >&2; usage; }
mkdir -p "$1"
OUT=$(cd "$1" && pwd)
shift
# The songs e2e/baseline.sh renders: render-node.mjs fails unless every render of the record is made.
if [ $# -eq 0 ]; then
  set -- examples/arp examples/first-song examples/resample examples/sounds examples/sampler templates/starter templates/empty \
    core/session/tests/fixtures/sampler-regions core/session/tests/fixtures/meters core/session/tests/fixtures/clip \
    core/session/tests/fixtures/vocoder core/session/tests/fixtures/flanger core/session/tests/fixtures/grains
fi
# m2 installs the packs music2 ships into the scratch HOME's store, read-only (PACK-6, PACK-16).
if [ -e "$OUT/home" ]; then chmod -R u+w "$OUT/home"; fi
rm -rf "$OUT/fx" "$OUT/home" "$OUT/bundles"
mkdir -p "$OUT/fx" "$OUT/home" "$OUT/bundles"

for f in "$@"; do
  name=$(echo "$f" | tr / -)
  mkdir -p "$OUT/fx/$(dirname "$f")"
  cp -R "$REPO/$f" "$OUT/fx/$f"
  if ! env HOME="$OUT/home" M2_AUDIO=none M2_MIDI=none M2_STD="$REPO/std" M2_PACKS="$REPO/packs" \
      "$M2" export "$OUT/fx/$f" --web "$OUT/bundles/$name" > "$OUT/export-$name.log" 2>&1; then
    echo "core/web/bundles.sh: m2 export $f --web failed:" >&2
    cat "$OUT/export-$name.log" >&2
    exit 1
  fi
done
chmod -R u+w "$OUT/home"
rm -rf "$OUT/fx" "$OUT/home"
