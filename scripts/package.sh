#!/bin/sh
# Packs a release build into a Linux archive: package.sh NAME creates
# dist/NAME.tar.gz. Needs cargo-about, see licenses.sh.
set -eu

name=${1:?usage: package.sh NAME}
cd "$(dirname "$0")/.."
root=dist/$name
mkdir -p "$root/scripts" "$root/assets/linux"

install -m755 "${CARGO_TARGET_DIR:-target}/release/subraum" "$root/subraum"
strip "$root/subraum"
cp README.md LICENSE "$root"
cp scripts/install.sh "$root/scripts"
cp assets/icon.svg assets/icon-*.png "$root/assets"
cp assets/linux/subraum.desktop "$root/assets/linux"
scripts/licenses.sh "$root/licenses"
tar -C dist -czf "dist/$name.tar.gz" "$name"
