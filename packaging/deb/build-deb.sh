#!/usr/bin/env bash
set -euo pipefail

VERSION="${1:?Usage: build-deb.sh <version> <distro-tag> <binary-path> <out-dir>}"
DISTRO_TAG="${2:?missing distro-tag}"
BIN_PATH="${3:?missing binary-path}"
OUT_DIR="${4:?missing out-dir}"

ARCH="$(dpkg --print-architecture)"
STAGE="$(mktemp -d)"
trap 'rm -rf "$STAGE"' EXIT

mkdir -p \
  "$STAGE/DEBIAN" \
  "$STAGE/usr/bin" \
  "$STAGE/usr/share/applications" \
  "$STAGE/usr/share/icons/hicolor/scalable/apps" \
  "$STAGE/usr/share/knotifications6" \
  "$STAGE/usr/share/doc/tenebraemail"

install -m755 "$BIN_PATH" "$STAGE/usr/bin/tenebraemail"
install -m644 data/org.tenebraemail.app.desktop \
  "$STAGE/usr/share/applications/org.tenebraemail.app.desktop"
install -m644 data/icons/hicolor/scalable/apps/org.tenebraemail.app.svg \
  "$STAGE/usr/share/icons/hicolor/scalable/apps/org.tenebraemail.app.svg"
install -m644 data/tenebraemail.notifyrc \
  "$STAGE/usr/share/knotifications6/tenebraemail.notifyrc"
install -m644 LICENSE "$STAGE/usr/share/doc/tenebraemail/copyright"
install -m644 THIRD-PARTY-NOTICES.md "$STAGE/usr/share/doc/tenebraemail/THIRD-PARTY-NOTICES.md"

INSTALLED_KB="$(du -sk "$STAGE/usr" | awk '{print $1}')"

cat > "$STAGE/DEBIAN/control" <<EOF
Package: tenebraemail
Version: ${VERSION}-1
Section: mail
Priority: optional
Architecture: ${ARCH}
Installed-Size: ${INSTALLED_KB}
Maintainer: TenebraeMail Contributors <noreply@tenebraemail.org>
Homepage: https://github.com/tenebraemiles/tenebraemail
Depends: libqt6core6t64 | libqt6core6, libqt6gui6 | libqt6gui6t64, libqt6widgets6 | libqt6widgets6t64, libqt6qml6, libqt6quick6, libqt6quickcontrols2-6, libqt6svg6, libqt6webenginequick6, qml6-module-org-kde-kirigami, qml6-module-org-kde-desktop, libkf6coreaddons6, libkf6i18n6, libkf6iconthemes6, libkf6notifications6, libkf6statusnotifieritem6, breeze-icon-theme
Description: Lightweight desktop email client in Rust with KDE Frameworks 6
 TenebraeMail is a lightweight cross-platform email client written in Rust
 with KDE Frameworks 6 and Kirigami 6 integration, supporting IMAP, POP3,
 JMAP, SMTP, OAuth 2.0 browser sign-in, customizable themes and layouts,
 a full mail composer, encrypted local cache, and system tray support.
EOF

mkdir -p "$OUT_DIR"
OUT_DEB="${OUT_DIR}/tenebraemail_${VERSION}_${DISTRO_TAG}_${ARCH}.deb"
dpkg-deb --build --root-owner-group "$STAGE" "$OUT_DEB"
echo "Built $OUT_DEB"
