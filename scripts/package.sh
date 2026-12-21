#!/usr/bin/env bash
# Build the release binary and a self-contained source/doc tarball.
#
#   ./scripts/package.sh            # host target
#   DIST=out ./scripts/package.sh   # custom output directory
#
# The archive contains the `cooler` binary (no USB hardware required for the
# mock/studio paths), the bundled driver plugins under plugins/ (found by the
# host at <bin>/../plugins), README, licenses, changelog and docs.
set -euo pipefail

cd "$(dirname "$0")/.."

./scripts/check-versions.sh

VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n1)"
HOST="$(rustc -vV | sed -n 's/^host: //p')"
NAME="g-master-${VERSION}-${HOST}"
DIST="${DIST:-dist}"

echo "== packaging ${NAME} =="
cargo build --release --locked -p cooler-cli

rm -rf "${DIST:?}/${NAME}"
mkdir -p "${DIST}/${NAME}/bin" "${DIST}/${NAME}/docs"

TARGET_DIR="${CARGO_TARGET_DIR:-target}"
cp "${TARGET_DIR}/release/cooler" "${DIST}/${NAME}/bin/"
./scripts/bundle-plugins.sh "${DIST}/${NAME}/plugins" release
cp README.md CHANGELOG.md NOTICE TRADEMARK.md LICENSE LICENSE-ADDITIONAL-TERMS.md "${DIST}/${NAME}/"
cp -R docs/. "${DIST}/${NAME}/docs/"

tar -C "${DIST}" -czf "${DIST}/${NAME}.tar.gz" "${NAME}"
(
  cd "${DIST}"
  sha256sum "${NAME}.tar.gz" > "${NAME}.tar.gz.sha256"
)

echo "archive: ${DIST}/${NAME}.tar.gz"
echo "sha256:  $(cut -d' ' -f1 "${DIST}/${NAME}.tar.gz.sha256")"
