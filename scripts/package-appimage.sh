#!/usr/bin/env bash
# Package TenebraeMail as a self-contained Linux x86_64 AppImage.
#
# Run from anywhere:
#   scripts/package-appimage.sh
#
# Optional environment variables:
#   QMAKE=/path/to/qmake6
#   TENEBRAE_PREBUILT=1      (reuse existing target/release/tenebraemail)
#   APPIMAGE_VERSION=0.3.0   (override Cargo.toml version)
#   OUT_DIR=/path/to/out     (defaults to target/dist)
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

NAME="tenebraemail"
APP_ID="org.tenebraemail.app"
VERSION="${APPIMAGE_VERSION:-$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)}"
QMAKE="${QMAKE:-$(command -v qmake6 || command -v qmake)}"
export QMAKE

QT_VERSION="$("$QMAKE" -query QT_VERSION)"
QT_PREFIX="$("$QMAKE" -query QT_INSTALL_PREFIX)"
QT_PLUGINS_DIR="$("$QMAKE" -query QT_INSTALL_PLUGINS)"
QT_QML_DIR="$("$QMAKE" -query QT_INSTALL_QML)"
QT_LIBEXEC_DIR="$("$QMAKE" -query QT_INSTALL_LIBEXECS)"
QT_DATA_DIR="$("$QMAKE" -query QT_INSTALL_DATA)"

echo "TenebraeMail ${VERSION}, Qt ${QT_VERSION} from ${QT_PREFIX}"

if [ "${TENEBRAE_PREBUILT:-0}" != "1" ] || [ ! -x "$ROOT/target/release/$NAME" ]; then
    cargo build --release --locked --bin "$NAME"
fi

# Download linuxdeploy + Qt plugin (AppImages themselves; APPIMAGE_EXTRACT_AND_RUN works without FUSE).
TOOLS="$ROOT/target/appimage-tools"
mkdir -p "$TOOLS"
for tool in linuxdeploy linuxdeploy-plugin-qt; do
    file="$TOOLS/$tool-x86_64.AppImage"
    if [ ! -x "$file" ]; then
        curl -fsSL -o "$file" "https://github.com/linuxdeploy/$tool/releases/download/continuous/$tool-x86_64.AppImage"
        chmod +x "$file"
    fi
done

export APPIMAGE_EXTRACT_AND_RUN=1
# Avoid failures with linuxdeploy's bundled older strip on modern .relr.dyn ELF sections.
export NO_STRIP=1

APPDIR="$ROOT/target/AppDir"
rm -rf "$APPDIR"
install -Dm755 "target/release/$NAME" "$APPDIR/usr/bin/$NAME"
install -Dm644 "data/$APP_ID.desktop" "$APPDIR/usr/share/applications/$APP_ID.desktop"
install -Dm644 "crates/tenebraemail-ui/icons/$NAME.svg" "$APPDIR/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg"
if [ -f "data/tenebraemail.notifyrc" ]; then
    install -Dm644 "data/tenebraemail.notifyrc" "$APPDIR/usr/share/knotifications6/tenebraemail.notifyrc"
fi

# Bundle licenses and third-party notices inside the AppImage.
DOC="$APPDIR/usr/share/doc/$NAME"
install -Dm644 LICENSE "$DOC/LICENSE"
[ -f THIRD-PARTY-NOTICES.md ] && install -Dm644 THIRD-PARTY-NOTICES.md "$DOC/THIRD-PARTY-NOTICES.md"
mkdir -p "$DOC/licenses"
cat > "$DOC/licenses/Qt-and-KDE.txt" <<EOF
Qt ${QT_VERSION} (https://www.qt.io) is used under the GNU Lesser General Public License
version 3 (LGPL-3.0). Qt's source code is available from https://download.qt.io/official_releases/qt/.
KDE Frameworks 6 and Kirigami 6 (https://invent.kde.org/frameworks) are used under LGPL-2.0+/2.1+/3.0+.
The bundled libraries are unmodified and can be replaced with compatible builds.
EOF

# Pre-copy KDE Kirigami / QQC2 desktop QML modules if present so linuxdeploy resolves their shared libs too.
if [ -d "$QT_QML_DIR/org/kde" ]; then
    mkdir -p "$APPDIR/usr/qml/org/kde"
    for mod in kirigami desktop qqc2desktopstyle private; do
        if [ -d "$QT_QML_DIR/org/kde/$mod" ]; then
            cp -a "$QT_QML_DIR/org/kde/$mod" "$APPDIR/usr/qml/org/kde/"
        fi
    done
fi

# Copy QtWebEngine helper binary & resource packs when built with QtWebEngineQuick.
if [ -x "$QT_LIBEXEC_DIR/QtWebEngineProcess" ]; then
    install -Dm755 "$QT_LIBEXEC_DIR/QtWebEngineProcess" "$APPDIR/usr/libexec/QtWebEngineProcess"
fi
if [ -d "$QT_DATA_DIR/resources" ]; then
    mkdir -p "$APPDIR/usr/resources"
    cp -a "$QT_DATA_DIR/resources/." "$APPDIR/usr/resources/"
fi
if [ -d "$QT_DATA_DIR/translations/qtwebengine_locales" ]; then
    mkdir -p "$APPDIR/usr/translations/qtwebengine_locales"
    cp -a "$QT_DATA_DIR/translations/qtwebengine_locales/." "$APPDIR/usr/translations/qtwebengine_locales/"
fi

# Copy Breeze icon theme fallback so icons work on non-KDE desktops too.
if [ -d "/usr/share/icons/breeze" ]; then
    mkdir -p "$APPDIR/usr/share/icons"
    cp -a "/usr/share/icons/breeze" "$APPDIR/usr/share/icons/"
fi

# AppRun hook for bundled Breeze icons and QtWebEngine helper/resources.
mkdir -p "$APPDIR/apprun-hooks"
cat > "$APPDIR/apprun-hooks/tenebraemail-hook.sh" <<'EOF'
#!/bin/sh
export XDG_DATA_DIRS="${APPDIR}/usr/share:${XDG_DATA_DIRS:-/usr/local/share:/usr/share}"
if [ -x "${APPDIR}/usr/libexec/QtWebEngineProcess" ]; then
    export QTWEBENGINEPROCESS_PATH="${APPDIR}/usr/libexec/QtWebEngineProcess"
fi
if [ -d "${APPDIR}/usr/resources" ]; then
    export QTWEBENGINE_RESOURCES_PATH="${APPDIR}/usr/resources"
fi
if [ -d "${APPDIR}/usr/translations/qtwebengine_locales" ]; then
    export QTWEBENGINE_LOCALES_PATH="${APPDIR}/usr/translations/qtwebengine_locales"
fi
EOF
chmod +x "$APPDIR/apprun-hooks/tenebraemail-hook.sh"

export QML_SOURCES_PATHS="$ROOT/crates/tenebraemail-ui/qml"
EXTRA_PLATFORMS=""
for p in libqwayland.so libqwayland-generic.so libqwayland-egl.so; do
    if [ -f "$QT_PLUGINS_DIR/platforms/$p" ]; then
        EXTRA_PLATFORMS="${EXTRA_PLATFORMS:+$EXTRA_PLATFORMS;}$p"
    fi
done
if [ -n "$EXTRA_PLATFORMS" ]; then
    export EXTRA_PLATFORM_PLUGINS="$EXTRA_PLATFORMS"
fi
export EXTRA_QT_MODULES="svg"
export LINUXDEPLOY_OUTPUT_VERSION="$VERSION"
export ARCH="x86_64"

echo "Detected EXTRA_PLATFORM_PLUGINS=${EXTRA_PLATFORM_PLUGINS:-<default>}"

OUT="${OUT_DIR:-$ROOT/target/dist}"
mkdir -p "$OUT"
cd "$OUT"
rm -f ./*.AppImage

"$TOOLS/linuxdeploy-x86_64.AppImage" --appdir "$APPDIR" \
    --desktop-file "$APPDIR/usr/share/applications/$APP_ID.desktop" \
    --icon-file "$APPDIR/usr/share/icons/hicolor/scalable/apps/$APP_ID.svg" \
    --plugin qt \
    --output appimage

BUILT_IMG="$(ls -1 ./*.AppImage | head -n 1)"
TARGET_IMG="$OUT/$NAME-$VERSION-x86_64.AppImage"
if [ "$(realpath "$BUILT_IMG")" != "$(realpath -m "$TARGET_IMG")" ]; then
    mv "$BUILT_IMG" "$TARGET_IMG"
fi
chmod +x "$TARGET_IMG"
ls -lh "$TARGET_IMG"
echo "wrote $TARGET_IMG"
