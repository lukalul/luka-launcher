#!/bin/sh
# Builds the Linux version of the new luka launcher (2026-12-04), run inside WSL/Ubuntu:
#   wsl -d Ubuntu -- sh /mnt/c/<path to this source>/tools/build-linux.sh
# Needs (once): apt install libwebkit2gtk-4.1-dev build-essential pkg-config libssl-dev librsvg2-dev rsync, and Rust
# (rustup). The source is copied to ~/luka-launcher-build (Linux node_modules and a Linux target folder), built
# with `tauri build --no-bundle`, and packed as one folder "luka-launcher" (program "luka" + luka.png):
#   <source>/src-tauri/target/linux/luka-launcher-linux-x64.tar.gz   (the file luka serves to Linux players)
# Players need WebKitGTK 4.1 (libwebkit2gtk-4.1-0), present on current desktop distributions.
set -eu
SRC=$(cd "$(dirname "$0")/.." && pwd)
WORK=$HOME/luka-launcher-build
export PATH="$HOME/.cargo/bin:$PATH"
mkdir -p "$WORK"
# the page (dist/) is built on Windows first (npm run build, or any npx tauri build): it is the same on every OS, and
# WSL 1 cannot run Linux Node. Only the Rust program is built here, as `tauri build` would (custom-protocol = serve dist/).
test -f "$SRC/dist/index.html" || { echo "build the page first on Windows: npm run build"; exit 1; }
rsync -a --delete --exclude node_modules --exclude 'src-tauri/target' --exclude .testhome "$SRC/" "$WORK/"
cd "$WORK/src-tauri"
cargo build --release --features tauri/custom-protocol
cd "$WORK"
OUT=$WORK/pack/luka-launcher
rm -rf "$WORK/pack"
mkdir -p "$OUT"
cp src-tauri/target/release/luka-launcher-next "$OUT/luka"
cp src-tauri/icons/icon.png "$OUT/luka.png"
chmod 755 "$OUT/luka"
mkdir -p "$SRC/src-tauri/target/linux"
tar -C "$WORK/pack" -czf "$SRC/src-tauri/target/linux/luka-launcher-linux-x64.tar.gz" luka-launcher
ls -l "$SRC/src-tauri/target/linux/luka-launcher-linux-x64.tar.gz"
