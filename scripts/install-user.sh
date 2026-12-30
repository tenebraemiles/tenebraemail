#!/bin/sh
# Install tenebraemail for the current user: binary, application icons, notifications, and launcher entry.
#
#   scripts/install-user.sh            # build (release) and install into ~/.local
#   scripts/install-user.sh --uninstall
#
# Installs:
#   ~/.local/bin/tenebraemail
#   ~/.local/share/icons/hicolor/{scalable,16x16,22x22,24x24,32x32,48x48,64x64,128x128,256x256}/apps/org.tenebraemail.app.*
#   ~/.local/share/applications/org.tenebraemail.app.desktop
#   ~/.local/share/knotifications6/tenebraemail.notifyrc
set -eu

ROOT=$(cd "$(dirname "$0")/.." && pwd)
PREFIX=${PREFIX:-"$HOME/.local"}
BIN_DIR="$PREFIX/bin"
ICON_DIR="$PREFIX/share/icons/hicolor"
APP_DIR="$PREFIX/share/applications"
NOTIFY_DIR="$PREFIX/share/knotifications6"
NAME=tenebraemail
APP_ID=org.tenebraemail.app
PNG_SIZES="16 22 24 32 48 64 128 256"

refresh_caches() {
    command -v gtk-update-icon-cache >/dev/null 2>&1 && gtk-update-icon-cache -q -t "$ICON_DIR" 2>/dev/null || true
    command -v update-desktop-database >/dev/null 2>&1 && update-desktop-database -q "$APP_DIR" 2>/dev/null || true
    command -v kbuildsycoca6 >/dev/null 2>&1 && kbuildsycoca6 >/dev/null 2>&1 || true
}

if [ "${1:-}" = "--uninstall" ]; then
    rm -f "$BIN_DIR/$NAME" "$APP_DIR/$APP_ID.desktop" "$NOTIFY_DIR/$NAME.notifyrc" "$ICON_DIR/scalable/apps/$APP_ID.svg"
    for size in $PNG_SIZES; do
        rm -f "$ICON_DIR/${size}x${size}/apps/$APP_ID.png"
    done
    refresh_caches
    echo "Uninstalled $NAME from $PREFIX"
    exit 0
fi

cargo build --release --manifest-path "$ROOT/Cargo.toml" --bin "$NAME"

install -Dm755 "$ROOT/target/release/$NAME" "$BIN_DIR/$NAME"
install -Dm644 "$ROOT/crates/tenebraemail-ui/icons/$NAME.svg" "$ICON_DIR/scalable/apps/$APP_ID.svg"

# Pre-rendered PNGs (small sizes use the tray-optimized drawing), when an SVG renderer is available.
if command -v rsvg-convert >/dev/null 2>&1; then
    for size in $PNG_SIZES; do
        src="$ROOT/crates/tenebraemail-ui/icons/$NAME.svg"
        [ "$size" -le 24 ] && src="$ROOT/crates/tenebraemail-ui/icons/$NAME-tray.svg"
        mkdir -p "$ICON_DIR/${size}x${size}/apps"
        rsvg-convert -w "$size" -h "$size" "$src" -o "$ICON_DIR/${size}x${size}/apps/$APP_ID.png"
    done
else
    echo "note: rsvg-convert not found; installing only the scalable icon" >&2
fi

# Point the launcher at the installed binary so it works even if ~/.local/bin isn't on PATH.
mkdir -p "$APP_DIR"
sed "s|^Exec=.*|Exec=$BIN_DIR/$NAME %u|" "$ROOT/data/$APP_ID.desktop" > "$APP_DIR/$APP_ID.desktop"
chmod 644 "$APP_DIR/$APP_ID.desktop"

install -Dm644 "$ROOT/data/$NAME.notifyrc" "$NOTIFY_DIR/$NAME.notifyrc"

refresh_caches
echo "Installed $NAME into $PREFIX"
