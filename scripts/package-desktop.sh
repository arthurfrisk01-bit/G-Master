#!/usr/bin/env bash
# Build the G-Master Windows desktop app and its installer on Linux.
#
#   ./scripts/package-desktop.sh            # full installer + portable zip
#   ./scripts/package-desktop.sh --no-installer
#
# Requirements (all live under .tools/, not in the repo):
#   - Rust with the x86_64-pc-windows-msvc target and cargo-xwin
#   - LLVM (clang-cl, lld-link, llvm-rc) and NSIS (makensis)
#   - pnpm + Node for the frontend build, Python 3 for ZIP packaging
#
# The script is intentionally explicit about every step: a release must be
# reproducible from a clean checkout plus the tool cache.
set -euo pipefail
cd "$(dirname "$0")/.."

ROOT="$PWD"
TOOLS="${GMASTER_TOOLS:-$ROOT/.tools}"
TARGET="x86_64-pc-windows-msvc"
./scripts/check-versions.sh
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
DIST="${DIST:-$ROOT/dist}"
STAGE="$DIST/G-Master-${VERSION}-windows-x64"
BUNDLER="pnpm"

say() { printf '\n== %s\n' "$1"; }

# --- toolchain -------------------------------------------------------------
export CARGO_HOME="${CARGO_HOME:-$ROOT/.cargo-home}"
export XWIN_CACHE_DIR="${XWIN_CACHE_DIR:-$TOOLS/xwin-cache}"
export XDG_CACHE_HOME="${XDG_CACHE_HOME:-$TOOLS/cache}"
export NSISDIR="${NSISDIR:-$TOOLS/root/usr/share/nsis}"
export PATH="$TOOLS/root/usr/lib/llvm-21/bin:/usr/lib/llvm-21/bin:$CARGO_HOME/bin:$TOOLS/root/usr/bin:$HOME/.cargo/bin:$PATH"
export CARGO_XWIN=1
mkdir -p "$DIST" "$XDG_CACHE_HOME"

if ! command -v cargo >/dev/null; then
  echo "error: cargo not found" >&2
  exit 1
fi
if ! command -v makensis >/dev/null && [[ "${1:-}" != "--no-installer" ]]; then
  echo "error: makensis not found (install nsis or set GMASTER_TOOLS)" >&2
  exit 1
fi

# --- frontend --------------------------------------------------------------
say "frontend"
CI=true $BUNDLER --dir apps/desktop install --frozen-lockfile
$BUNDLER --dir apps/desktop build

# --- product binaries ------------------------------------------------------
say "desktop shell (${TARGET})"
# `custom-protocol` is what makes tauri embed `dist/` into the exe. Without it
# the binary is a dev build that navigates to http://localhost:1420 and the
# installed app shows "localhost refused the connection".
cargo xwin build --release --locked --target "$TARGET" \
  --features custom-protocol \
  --manifest-path apps/desktop/src-tauri/Cargo.toml

say "cli runtime (${TARGET})"
cargo xwin build --release --locked --target "$TARGET" -p cooler-cli

# --- staging ---------------------------------------------------------------
say "staging ${STAGE}"
rm -rf "$STAGE"
mkdir -p "$STAGE/bin" "$STAGE/plugins" "$STAGE/docs" "$STAGE/redist"
# Guard against shipping a dev build. In a production build tauri embeds the
# Vite bundle, so the exe contains the hashed entry file name; a dev build
# embeds nothing and loads http://localhost:1420 at runtime — an early
# installer shipped such a binary and the window only said "localhost refused
# the connection". Checking the asset name (not the dev URL, which is always
# part of the embedded config) is what distinguishes the two.
GUI_EXE="apps/desktop/src-tauri/target/${TARGET}/release/g-master.exe"
ASSET_JS="$(basename "$(ls apps/desktop/dist/assets/index-*.js | head -n1)")"
if [[ -z "$ASSET_JS" ]] || ! grep -qa "$ASSET_JS" "$GUI_EXE"; then
  echo "error: $GUI_EXE does not embed the frontend (${ASSET_JS:-no built asset}); build with --features custom-protocol" >&2
  exit 1
fi
cp "$GUI_EXE" "$STAGE/bin/"
cp "target/${TARGET}/release/cooler.exe" "$STAGE/bin/"
cp README.md CHANGELOG.md NOTICE TRADEMARK.md LICENSE LICENSE-ADDITIONAL-TERMS.md "$STAGE/"
cp -R docs/. "$STAGE/docs/"

say "bundled driver plugins"
./scripts/bundle-plugins.sh "$STAGE/plugins" release "$TARGET"

# The host looks for bundled plugins at <exe dir>/../plugins. Keeping the
# binaries in bin/ is what makes that resolve to the staged plugins/ directory;
# a flat layout would silently ship a plugin the host never discovers.
[[ -f "$STAGE/plugins/deepcool.spartacus/plugin.toml" ]] \
  || { echo "error: bundled plugin missing from $STAGE/plugins" >&2; exit 1; }
[[ -f "$STAGE/bin/g-master.exe" && -f "$STAGE/bin/cooler.exe" ]] \
  || { echo "error: binaries missing from $STAGE/bin" >&2; exit 1; }

# WebView2 bootstrapper: cached, never committed. If the network is down the
# installer is still produced and the check degrades to a runtime message.
WEBVIEW2="$TOOLS/redist/MicrosoftEdgeWebview2Setup.exe"
if [[ ! -f "$WEBVIEW2" ]]; then
  mkdir -p "$(dirname "$WEBVIEW2")"
  curl -fSL --retry 3 -o "$WEBVIEW2.part" \
    "https://go.microsoft.com/fwlink/p/?LinkId=2124703" || true
  if [[ -s "$WEBVIEW2.part" ]]; then mv "$WEBVIEW2.part" "$WEBVIEW2"; else rm -f "$WEBVIEW2.part"; fi
fi
if [[ -f "$WEBVIEW2" ]]; then
  cp "$WEBVIEW2" "$STAGE/redist/"
else
  echo "warning: WebView2 bootstrapper unavailable; installer will warn at runtime" >&2
fi

# --- installer -------------------------------------------------------------
if [[ "${1:-}" != "--no-installer" ]]; then
  say "NSIS installer"
  VI_VERSION="${VERSION%%-*}.0"
  makensis -V2 \
    -DVERSION="$VERSION" \
    -DVI_VERSION="$VI_VERSION" \
    -DSOURCE_DIR="$STAGE" \
    -DOUT_FILE="$DIST/G-Master-${VERSION}-Setup-x64.exe" \
    apps/desktop/installer/installer.nsi
fi

say "portable archive"
python3 -m zipfile -c "$STAGE.zip" "$STAGE"
python3 -m zipfile -t "$STAGE.zip"

say "checksums"
(cd "$DIST" && sha256sum "G-Master-${VERSION}-Setup-x64.exe" "G-Master-${VERSION}-windows-x64.zip" \
  > "G-Master-${VERSION}-windows-x64.sha256" 2>/dev/null || true)

ls -lh "$DIST" | tail -6
