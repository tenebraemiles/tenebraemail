#!/bin/sh
# Build a Fedora RPM package from this source tree. Writes target/dist/tenebraemail-*.rpm.
# Run on Fedora (or inside a fedora:latest container) with build dependencies installed.
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

NAME=tenebraemail
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
RPMBUILD_DIR="$ROOT/target/rpmbuild"
OUT="$ROOT/target/dist"

export QMAKE="${QMAKE:-$(command -v qmake6 || command -v qmake)}"
echo "Building $NAME $VERSION (Fedora RPM) with $QMAKE"

cargo build --release --locked --bin "$NAME"

rm -rf "$RPMBUILD_DIR"
mkdir -p "$RPMBUILD_DIR"/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS} "$OUT"

cp "packaging/fedora/${NAME}.spec" "$RPMBUILD_DIR/SPECS/${NAME}.spec"

rpmbuild \
    --define "_topdir $RPMBUILD_DIR" \
    --define "_version $VERSION" \
    --define "_binary_path $ROOT/target/release/$NAME" \
    --define "_src_root $ROOT" \
    -bb "$RPMBUILD_DIR/SPECS/${NAME}.spec"

rm -f "$OUT"/*.rpm
cp "$RPMBUILD_DIR"/RPMS/*/*.rpm "$OUT"/
ls -lh "$OUT"/*.rpm
