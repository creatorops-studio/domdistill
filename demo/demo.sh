#!/bin/sh
# Demo: distill the sample page end to end. Run from the repo root:
#   ./demo/demo.sh
# Requires a debug or release build: cargo build (or cargo build --release)
set -e
BIN="${BIN:-./target/debug/domdistill}"
if [ ! -x "$BIN" ]; then
  echo "building first..."
  cargo build --quiet
fi
cd "$(dirname "$0")/.."
echo "\$ domdistill validate examples/page.html"
"$BIN" validate examples/page.html
echo
echo "\$ domdistill list-actions examples/page.html | head -12"
"$BIN" list-actions examples/page.html | head -12
echo
echo "\$ domdistill distill examples/page.html --format tree --budget 500 | head -30"
"$BIN" distill examples/page.html --format tree --budget 500 | head -30
echo
echo "\$ domdistill benchmark | head -20"
"$BIN" benchmark | head -20
