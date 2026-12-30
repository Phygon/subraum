#!/bin/sh
# Collects the licence texts that belong to a binary into a directory.
# Needs: cargo install cargo-about --locked --features cli
set -eu

out=${1:?usage: licenses.sh DIRECTORY}
mkdir -p "$out"
out=$(cd "$out" && pwd)
cd "$(dirname "$0")/.."
cp LICENSE assets/fonts/*.txt "$out"
cargo about generate --locked --fail about.hbs -o "$out/dependencies.html"
