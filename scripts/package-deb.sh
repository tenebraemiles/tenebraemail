#!/bin/sh
# Build a Debian/Ubuntu .deb package from this source tree with full KDE Frameworks 6 integration.
# Writes target/dist/tenebraemail-<version>-<distro>-<arch>.deb.
#
# Usage:
#   scripts/package-deb.sh               # auto-detects distro tag from /etc/os-release
#   scripts/package-deb.sh debian13      # explicit distro tag
#   scripts/package-deb.sh ubuntu26.04
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
cd "$ROOT"

NAME=tenebraemail
APP_ID=org.tenebraemail.app
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
ARCH=$(dpkg --print-architecture)

if [ -n "${1:-}" ]; then
    DISTRO="$1"
elif [ -r /etc/os-release ]; then
    DISTRO=$(. /etc/os-release && printf '%s%s' "${ID:-linux}" "${VERSION_ID:-}")
else
    DISTRO="deb"
fi

export QMAKE="${QMAKE:-$(command -v qmake6 || command -v qmake)}"
echo "Building $NAME $VERSION ($DISTRO, $ARCH) with $QMAKE"

cargo build --release --locked --bin "$NAME"
cargo test --release --locked --workspace

STAGE="$ROOT/target/deb-stage"
OUT="$ROOT/target/dist"
rm -rf "$STAGE"
mkdir -p "$STAGE/DEBIAN" "$OUT"

install -Dm755 "target/release/$NAME" "$STAGE/usr/bin/$NAME"
install -Dm644 "data/$APP_ID.desktop" "$STAGE/usr/share/applications/$APP_ID.desktop"
command -v desktop-file-validate >/dev/null 2>&1 && desktop-file-validate "$STAGE/usr/share/applications/$APP_ID.desktop" || true
install -Dm644 "data/$NAME.notifyrc" "$STAGE/usr/share/knotifications6/$NAME.notifyrc"
install -Dm644 "crates/tenebraemail-ui/icons/$NAME.svg" "$STAGE/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"

if command -v rsvg-convert >/dev/null 2>&1; then
    for size in 16 22 24 32 48 64 128 256; do
        src="crates/tenebraemail-ui/icons/$NAME.svg"
        [ "$size" -le 24 ] && src="crates/tenebraemail-ui/icons/$NAME-tray.svg"
        install -d "$STAGE/usr/share/icons/hicolor/${size}x${size}/apps"
        rsvg-convert -w "$size" -h "$size" "$src" -o "$STAGE/usr/share/icons/hicolor/${size}x${size}/apps/$APP_ID.png"
    done
fi

DOC="$STAGE/usr/share/doc/$NAME"
install -Dm644 LICENSE "$DOC/copyright"
[ -f THIRD-PARTY-NOTICES.md ] && install -Dm644 THIRD-PARTY-NOTICES.md "$DOC/THIRD-PARTY-NOTICES.md"

# Compute exact shared-library dependencies (Qt 6, KF6, glibc, etc.) via dpkg-shlibdeps when available.
SHLIB_DEPS=""
if command -v dpkg-shlibdeps >/dev/null 2>&1; then
    SHLIBS_TMP="$ROOT/target/deb-shlibs"
    rm -rf "$SHLIBS_TMP"
    mkdir -p "$SHLIBS_TMP/debian"
    cat > "$SHLIBS_TMP/debian/control" <<EOF
Source: $NAME
Maintainer: TenebraeMail Contributors <https://github.com/tenebraemiles/tenebraemail>

Package: $NAME
Architecture: $ARCH
Description: Lightweight desktop email client
EOF
    SHLIB_DEPS=$(cd "$SHLIBS_TMP" && dpkg-shlibdeps -O "$STAGE/usr/bin/$NAME" | sed -n 's/^shlibs:Depends=//p')
    rm -rf "$SHLIBS_TMP"
fi

QML_DEPS="qml6-module-qtcore, qml6-module-qtquick, qml6-module-qtquick-controls, qml6-module-qtquick-dialogs, qml6-module-qtquick-layouts, qml6-module-qtquick-templates, qml6-module-qtquick-window, qml6-module-org-kde-kirigami, qt6-svg-plugins, qt6-wayland, hicolor-icon-theme"
if [ -n "$SHLIB_DEPS" ]; then
    ALL_DEPS="$SHLIB_DEPS, $QML_DEPS"
else
    ALL_DEPS="$QML_DEPS"
fi

INSTALLED_KB=$(du -sk "$STAGE/usr" | awk '{print $1}')

cat > "$STAGE/DEBIAN/control" <<EOF
Package: $NAME
Version: $VERSION-1~$DISTRO
Section: mail
Priority: optional
Architecture: $ARCH
Installed-Size: $INSTALLED_KB
Depends: $ALL_DEPS
Recommends: qml6-module-org-kde-desktop, breeze-icon-theme
Maintainer: TenebraeMail Contributors <https://github.com/tenebraemiles/tenebraemail>
Homepage: https://github.com/tenebraemiles/tenebraemail
Description: Lightweight desktop email client (Qt Quick, KDE Frameworks 6, Rust)
 TenebraeMail is a lightweight cross-platform desktop email client written in
 Rust with KDE Frameworks 6 and Kirigami 6 integration, supporting IMAP4rev1,
 POP3, JMAP, SMTP, OAuth 2.0 browser sign-in, customizable themes and layouts,
 a full mail composer, configurable encrypted local cache, and system tray.
EOF

DEB_FILE="$OUT/${NAME}-${VERSION}-${DISTRO}-${ARCH}.deb"
rm -f "$DEB_FILE"
if command -v fakeroot >/dev/null 2>&1; then
    fakeroot dpkg-deb --build --root-owner-group "$STAGE" "$DEB_FILE"
else
    dpkg-deb --build --root-owner-group "$STAGE" "$DEB_FILE"
fi
ls -lh "$DEB_FILE"
