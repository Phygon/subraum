#!/bin/sh
# Installs Subraum for the current user, or removes it with --uninstall.
# Builds it first, unless it comes with a binary as in a release archive.
# PREFIX changes the target directory (default: ~/.local).
set -eu

usage="Usage: install.sh [--uninstall | --help]

Installs Subraum to ~/.local, or the directory in PREFIX.

  --uninstall  remove it again, settings are kept
  -h, --help   show this help"

# Checked first, a typo must not start a build or an installation.
case "$#:${1:-}" in
0: | 1:--uninstall) ;;
1:-h | 1:--help)
    echo "$usage"
    exit 0
    ;;
*)
    printf 'install.sh: invalid arguments: %s\n\n%s\n' "$*" "$usage" >&2
    exit 2
    ;;
esac

cd "$(dirname "$0")/.."
prefix=${PREFIX:-$HOME/.local}
data=$prefix/share
binary=$prefix/bin/subraum
entry=$data/applications/subraum.desktop
icons=$data/icons/hicolor
docs=$data/doc/subraum
sizes="16 24 32 48 64 128 256 512"

refresh() {
    command -v update-desktop-database >/dev/null &&
        update-desktop-database -q "$data/applications" || true
    # Only a theme directory with an index can have a cache.
    [ -f "$icons/index.theme" ] && command -v gtk-update-icon-cache >/dev/null &&
        gtk-update-icon-cache -q "$icons" || true
}

if [ "${1:-}" = --uninstall ]; then
    rm -f "$binary" "$entry" "$icons/scalable/apps/subraum.svg"
    for size in $sizes; do
        rm -f "$icons/${size}x$size/apps/subraum.png"
    done
    for file in LICENSE DejaVu-LICENSE.txt Antonio-OFL.txt dependencies.html; do
        rm -f "$docs/$file"
    done
    rmdir "$docs" 2>/dev/null || true
    refresh
    echo "Removed Subraum from $prefix. Settings are kept."
    exit 0
fi

if [ -x subraum ]; then
    built=subraum
else
    command -v cargo >/dev/null || PATH=$HOME/.cargo/bin:$PATH
    cargo build --release --locked
    built=${CARGO_TARGET_DIR:-target}/release/subraum
fi

install -Dm755 "$built" "$binary"
for size in $sizes; do
    install -Dm644 "assets/icon-$size.png" "$icons/${size}x$size/apps/subraum.png"
done
install -Dm644 assets/icon.svg "$icons/scalable/apps/subraum.svg"
# Launchers may not have ~/.local/bin in their PATH.
mkdir -p "$data/applications"
sed "s|^Exec=subraum |Exec=\"$binary\" |" assets/linux/subraum.desktop >"$entry"
refresh
if [ -d licenses ]; then
    for file in licenses/*; do
        install -Dm644 "$file" "$docs/${file#licenses/}"
    done
elif cargo about --version >/dev/null 2>&1; then
    scripts/licenses.sh "$docs"
else
    echo "Licence texts skipped, cargo-about is not installed."
fi
echo "Installed Subraum to $prefix."
