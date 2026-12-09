#!/usr/bin/env bash
# Install the `cooler` binary into a prefix (default: ~/.local).
#
#   ./scripts/install.sh                 # ~/.local/bin/cooler + ~/.local/plugins/
#   PREFIX=/usr/local ./scripts/install.sh  # system-wide (may need sudo)
#
# Bundled driver plugins go to ${PREFIX}/plugins, which the host finds next to
# the binary (<bin>/../plugins). User plugins with the same id still win.
set -euo pipefail

cd "$(dirname "$0")/.."
PREFIX="${PREFIX:-$HOME/.local}"
BIN_DIR="${PREFIX}/bin"

echo "== building cooler (release) =="
cargo build --release --locked -p cooler-cli

install -d "${BIN_DIR}"
install -m 755 "${CARGO_TARGET_DIR:-target}/release/cooler" "${BIN_DIR}/cooler"
./scripts/bundle-plugins.sh "${PREFIX}/plugins" release

echo "installed: ${BIN_DIR}/cooler"
echo "plugins:   ${PREFIX}/plugins"
echo
echo "next:"
echo "  ${BIN_DIR}/cooler config init     # 生成 ~/.config/g-master/config.toml"
echo "  ${BIN_DIR}/cooler doctor          # 自检（应报告已注册的驱动插件）"
echo "  ${BIN_DIR}/cooler web --open      # 打开 Studio 控制台"
