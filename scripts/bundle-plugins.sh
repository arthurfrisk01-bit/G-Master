#!/usr/bin/env bash
# Build every bundled driver plugin and stage it into a plugins directory.
#
#   ./scripts/bundle-plugins.sh <dest> [release|debug] [target-triple]
#
# Used by package.sh / install.sh (release) and for development (debug):
#   ./scripts/bundle-plugins.sh plugins debug   # 把二进制放进 plugins/<id>/bin/
#
# A bundled plugin is a directory under plugins/ with plugin.toml and a Rust
# crate in driver/. The crate's package and bin name are read from its
# Cargo.toml; the manifest's `executable` decides the file name inside bin/.
# On Windows targets the executable gets `.exe` and the staged manifest is
# rewritten to point at it (gm_plugin::resolve_executable takes the path
# literally, so the manifest must name the real file).
set -euo pipefail
cd "$(dirname "$0")/.."

DEST="${1:?usage: bundle-plugins.sh <dest> [release|debug] [target]}"
PROFILE="${2:-release}"
TARGET="${3:-}"
TARGET_DIR="${CARGO_TARGET_DIR:-target}"

cargo_cmd=(cargo build)
# Cross-compiling from Linux: cargo-xwin wraps the MSVC toolchain the same way
# `cargo build` would on Windows, so callers only have to set CARGO_XWIN=1.
if [[ "${CARGO_XWIN:-0}" == "1" ]]; then
  cargo_cmd=(cargo xwin build)
fi

cargo_flags=(--locked)
[[ "$PROFILE" == release ]] && cargo_flags+=(--release)
out_dir="${TARGET_DIR}/${PROFILE}"
if [[ -n "$TARGET" ]]; then
  cargo_flags+=(--target "$TARGET")
  out_dir="${TARGET_DIR}/${TARGET}/${PROFILE}"
fi
exe=""
[[ "${TARGET:-$(rustc -vV | sed -n 's/^host: //p')}" == *windows* ]] && exe=".exe"

for manifest in plugins/*/plugin.toml; do
  dir="$(dirname "$manifest")"
  id="$(basename "$dir")"
  [[ -f "$dir/driver/Cargo.toml" ]] || continue
  package="$(sed -n 's/^name = "\(.*\)"/\1/p' "$dir/driver/Cargo.toml" | head -n1)"
  executable="$(sed -n 's/^executable = "\(.*\)"/\1/p' "$manifest" | head -n1)"
  [[ -n "$package" && -n "$executable" ]] || { echo "skip $id: no package/executable" >&2; continue; }

  echo "== plugin ${id}: building ${package} (${PROFILE}${TARGET:+, $TARGET})"
  "${cargo_cmd[@]}" "${cargo_flags[@]}" -p "$package"

  stage="${DEST}/${id}"
  mkdir -p "${stage}/$(dirname "$executable")"
  target_exe="${executable%.exe}${exe}"
  cp "${out_dir}/${package}${exe}" "${stage}/${target_exe}"
  chmod 755 "${stage}/${target_exe}"
  if [[ "$(cd "$stage" && pwd -P)" != "$(cd "$dir" && pwd -P)" ]]; then
    cp "$manifest" "${stage}/plugin.toml"
    [[ -f "$dir/README.md" ]] && cp "$dir/README.md" "${stage}/README.md"
  fi
  if [[ "$target_exe" != "$executable" ]]; then
    sed -i "s|^executable = \"${executable}\"|executable = \"${target_exe}\"|" "${stage}/plugin.toml"
  fi
  echo "   -> ${stage}/${target_exe}"
done
