#!/usr/bin/env bash
# Keep the workspace version, every bundled plugin manifest and the desktop
# shell in lock-step. Run by CI and by the packaging scripts.
set -euo pipefail
cd "$(dirname "$0")/.."

workspace_version="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
[[ -n "$workspace_version" ]] || { echo "FAIL: no workspace version in Cargo.toml" >&2; exit 1; }

fail=0
found=0
for manifest in plugins/*/plugin.toml; do
  [[ -f "$manifest" ]] || continue
  found=1
  plugin_version="$(sed -n 's/^version = "\(.*\)"/\1/p' "$manifest" | head -n1)"
  if [[ "$plugin_version" != "$workspace_version" ]]; then
    echo "FAIL: $manifest version '$plugin_version' != workspace '$workspace_version'" >&2
    fail=1
  fi
done
[[ "$found" -eq 1 ]] || { echo "FAIL: no plugins/*/plugin.toml found" >&2; exit 1; }

check_file() {
  local label="$1" path="$2" actual
  actual="$(sed -n "$3" "$path" | head -n1)"
  if [[ "$actual" != "$workspace_version" ]]; then
    echo "FAIL: $label version '$actual' != workspace '$workspace_version'" >&2
    fail=1
  fi
}

check_file "apps/desktop/package.json" apps/desktop/package.json 's/.*"version": "\([^"]*\)".*/\1/p'
check_file "apps/desktop/src-tauri/Cargo.toml" apps/desktop/src-tauri/Cargo.toml 's/^version = "\(.*\)"/\1/p'
check_file "apps/desktop/src-tauri/tauri.conf.json" apps/desktop/src-tauri/tauri.conf.json 's/.*"version": "\([^"]*\)".*/\1/p'

if [[ "$fail" -ne 0 ]]; then
  exit 1
fi
echo "OK: workspace, bundled plugins and desktop are all at $workspace_version"
