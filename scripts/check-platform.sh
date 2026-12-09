#!/usr/bin/env bash
# Platform-invariant guards (AGENTS.md hard rules 3/4, status.md §4 V1 conditions 2/3).
#
#   ./scripts/check-platform.sh
#
# 1. Core crates must not depend on any driver plugin crate.
# 2. No file under crates/ may mention the bundled example driver (V1 condition 3:
#    drivers are fully externalized). Its code lives in plugins/; the allow-list
#    is empty and must stay empty. Adding an entry needs a human.
set -euo pipefail
cd "$(dirname "$0")/.."

fail=0

echo "== platform crates have no driver-plugin dependencies"
# Core three (V1 condition 2) plus the host and CLI: a driver plugin crate may
# only be built as its own executable, never linked into the platform.
platform=(-p gm-core -p gm-runtime -p gm-render -p gm-host -p gm-sidecar -p gm-plugin -p cooler-cli)
if ! tree="$(cargo tree "${platform[@]}" -e normal,dev,build --prefix none)"; then
  echo "FAIL: cargo tree failed" >&2
  fail=1
elif grep -E '^deepcool-(spartacus|assassin-v)' <<<"$tree"; then
  echo "FAIL: a platform crate depends on a driver plugin crate" >&2
  fail=1
fi

echo "== crates/ never mention the bundled example driver"
allow=()
pattern='spartacus|assassin|l086|h623|deepcool|mystique|0x3633|480x854'
while IFS= read -r f; do
  ok=0
  for a in "${allow[@]+"${allow[@]}"}"; do [[ "$f" == "$a"* ]] && ok=1; done
  if [[ $ok == 0 ]]; then
    echo "FAIL: $f mentions the example driver" >&2
    fail=1
  fi
done < <(grep -rliE "$pattern" crates || true)

echo "== no raw captures or vendor binaries tracked"
if git ls-files | grep -E '\.(pcap|pcapng|exe|jsc|asar)$|^tools/vendor/'; then
  echo "FAIL: raw evidence/binaries are tracked (AGENTS.md rule 6)" >&2
  fail=1
fi

[[ $fail == 0 ]] && echo "OK"
exit $fail
