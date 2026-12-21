#!/usr/bin/env bash
# 构建可部署到 Linux x86_64 的静态 gm-market 发布包。
#
# 用法（在仓库任意位置）：
#   services/market/deploy/package.sh
#
# 依赖：Rust 工具链、x86_64-unknown-linux-musl target、musl 工具链（musl-gcc）。
# 产物：
#   dist/gm-market-<version>-linux-x64.tar.gz
#   dist/gm-market-<version>-linux-x64.tar.gz.sha256
set -euo pipefail

ROOT="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/../../.." && pwd)"
MARKET="$ROOT/services/market"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$MARKET/Cargo.toml" | head -n1)"
TARGET="x86_64-unknown-linux-musl"
OUT="$ROOT/dist"
NAME="gm-market-${VERSION}-linux-x64"

if [[ -z "$VERSION" ]]; then
  echo "无法读取 gm-market 版本" >&2
  exit 1
fi
if ! command -v cargo >/dev/null 2>&1; then
  export PATH="$HOME/.cargo/bin:$PATH"
fi
if ! cargo --version >/dev/null 2>&1; then
  echo "未找到 cargo" >&2
  exit 1
fi

cd "$MARKET"
cargo build --release --locked --target "$TARGET"

STAGE="$OUT/$NAME"
rm -rf "$STAGE"
mkdir -p "$STAGE"
install -m 0755 "$MARKET/target/$TARGET/release/gm-market" "$STAGE/gm-market"
install -m 0644 "$MARKET/deploy/g-master.teacross.cc.conf" "$STAGE/g-master.teacross.cc.conf"
install -m 0644 "$MARKET/deploy/gm-market.service" "$STAGE/gm-market.service"
install -m 0644 "$MARKET/deploy/gm-market.env.example" "$STAGE/gm-market.env.example"
install -m 0755 "$MARKET/deploy/install.sh" "$STAGE/install.sh"

tar -C "$OUT" -czf "$OUT/$NAME.tar.gz" "$NAME"
(cd "$OUT" && sha256sum "$NAME.tar.gz" > "$NAME.tar.gz.sha256")

echo "产物：$OUT/$NAME.tar.gz"
echo "校验：$OUT/$NAME.tar.gz.sha256"
