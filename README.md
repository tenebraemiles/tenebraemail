<p align="center">
  <img src="crates/tenebraemail-ui/icons/tenebraemail.svg" alt="TenebraeMail Icon" width="112" />
</p>

<h1 align="center">TenebraeMail</h1>

<p align="center">
  A lightweight, cross-platform desktop email client written in <strong>Rust</strong> with native <strong>KDE Frameworks 6 &amp; Kirigami 6</strong> integration for <strong>Linux</strong> and <strong>Windows</strong>.
</p>

---

## Screenshots

### Classic 3-Column — Tenebrae Obsidian
![TenebraeMail Classic 3-Column in Tenebrae Obsidian theme](docs/screenshots/classic-obsidian.png)

### Horizontal Split (Traditional Single-Line Table) — Breeze Dark with Light Reading Pane
![TenebraeMail Horizontal Split traditional table view](docs/screenshots/horizontal-table.png)

### Classic 3-Column — Breeze Light
![TenebraeMail Classic 3-Column in Breeze Light theme](docs/screenshots/breeze-light.png)

---

## Features

- **Mail Protocols & Account Sign-In**
  - **IMAP4rev1** (Implicit TLS & STARTTLS, RFC 6154 Special-Use folders, hierarchical nested folders, incremental UID sync, Sent folder append, Password & XOAUTH2)
  - **POP3** (Implicit TLS & STLS, `UIDL` deduplication, configurable "Leave messages on server", Password & XOAUTH2)
  - **JMAP** (RFC 8620 / RFC 8621 over HTTPS with `/.well-known/jmap` discovery)
  - **SMTP / Submission** (Implicit TLS port 465 & STARTTLS port 587, PLAIN/LOGIN & XOAUTH2)
  - **Web Authorization (OAuth 2.0 + PKCE)**: Browser sign-in with automatic token refresh for **Google / Gmail**, **Microsoft / Outlook / Office 365**, **Yahoo Mail**, **Zoho Mail**, **AOL Mail**, and custom OAuth 2.0 providers
  - **Provider Auto-Discovery**: Built-in provider presets, Mozilla ISPDB lookup, and standard host conventions
  - **Per-Account Mail Checking**: Dedicated **Get Messages** button (`F5`) plus configurable per-account automatic check intervals (`1–1440` minutes or manual-only)

- **Workspace Layouts & Themes**
  - **Three Layouts**: Switch live between **Classic 3-Column** (card message list), **Horizontal Split**, and **Compact Two-Pane**. Horizontal Split and Compact modes feature a traditional single-line sortable message table with **Subject**, **Correspondents** (with email addresses), **Date**, and **Size**, plus draggable resizable columns.
  - **Reading Pane**: HTML5 rendering (`QtWebEngineQuick`) with Plain Text toggle, **Light / Dark / Theme** background switcher, and remote-image control.
  - **Themes**: Follow **System (KDE / OS Native)**, choose from 7 built-in themes (**Breeze Light**, **Breeze Dark**, **Tenebrae Obsidian**, **Nord**, **Catppuccin Mocha**, **Solarized Light**, **High Contrast Dark**), auto-discovered **KDE Plasma `.colors`** schemes, custom `.toml`/`.json`/`.colors` themes, and custom accent color overrides.
  - **Session Persistence**: Automatically remembers window size/position, maximized state, active layout, column widths, sidebar state, collapsed folders, and last opened account/folder.

- **Mail Composer**
  - Rich HTML & Plain Text mode toggle (generates `multipart/alternative` messages)
  - Full formatting toolbar (`QTextDocument` / `QTextCursor`): Undo/Redo, Font Family & Size, Bold, Italic, Underline, Strikethrough, Inline Code, Text & Highlight Color, Alignment, Bullet/Numbered Lists, Blockquote, Links, Horizontal Rule, Clear Formatting
  - Account/identity selector, To, toggleable CC/BCC/Reply-To, live contact autocomplete, file attachments (picker & drag-and-drop), inline CID images, missing-attachment reminder, priority, read receipts, per-account signatures, Reply / Reply All / Forward threading, and draft auto-save (`Ctrl+S` save, `Ctrl+Enter` send)

- **Local Encrypted Cache**
  - Local SQLite cache encrypted with **XChaCha20-Poly1305** and OS keyring integration (**KDE KWallet / Secret Service** on Linux, **Windows Credential Manager** on Windows) or an optional master password
  - **Configurable Size**: Pick from presets or enter any custom size from **16 MiB to 100 GiB** (`MiB` / `GiB`), with automatic LRU eviction and a low-disk-space warning whenever a chosen limit would leave less than 10% free on the target filesystem

- **Background Operation & KDE Frameworks 6 Integration**
  - Optional **Keep running in the background** mode with a native **KDE `KStatusNotifierItem`** system tray icon on Linux/Plasma (and `QSystemTrayIcon` on Windows), complete with unread indicator, quick actions (**Show/Hide**, **Check for New Mail**, **New Message**, **Quit**), and native desktop notifications (`KNotifications`).

---

## Configuration & Cache Locations

| Platform | Configuration Directory | Default Cache Database |
|----------|------------------------|------------------------|
| **Linux** | `$HOME/.config/tenebraemail/` (or `$XDG_CONFIG_HOME/tenebraemail/`) | `$HOME/.config/tenebraemail/cache/mail_cache.db` |
| **Windows** | `%APPDATA%\tenebraemail\` | `%APPDATA%\tenebraemail\cache\mail_cache.db` |

---

## Download & Installation

Pre-built packages are published on the [GitHub Releases](https://github.com/tenebraemiles/tenebraemail/releases) page for:

- **Arch Linux** (`tenebraemail-*-x86_64.pkg.tar.zst`):
  ```bash
  sudo pacman -U tenebraemail-*-x86_64.pkg.tar.zst
  ```
- **Debian (Trixie / latest stable)** (`tenebraemail_*_debian-trixie_amd64.deb`):
  ```bash
  sudo apt install ./tenebraemail_*_debian-trixie_amd64.deb
  ```
- **Ubuntu (26.04 LTS / latest)** (`tenebraemail_*_ubuntu-latest_amd64.deb`):
  ```bash
  sudo apt install ./tenebraemail_*_ubuntu-latest_amd64.deb
  ```
- **Fedora** (`tenebraemail-*.x86_64.rpm`):
  ```bash
  sudo dnf install ./tenebraemail-*.x86_64.rpm
  ```
- **Windows 11** (`tenebraemail-*-windows11-x64.zip`):
  Extract the archive and run `tenebraemail.exe`.

---

## Building from Source

### Prerequisites

- **Rust** toolchain (`1.88+`) & `cargo`
- **C++17 compiler** (`g++` / `clang++` on Linux, MSVC on Windows)
- **Qt 6** (`Qt6Core`, `Qt6Gui`, `Qt6Widgets`, `Qt6Qml`, `Qt6Quick`, `Qt6QuickControls2`, `Qt6Svg`, optional `Qt6WebEngineQuick`) with `qmake6` in `PATH`
- **KDE Frameworks 6** (`Kirigami`, `KCoreAddons`, `KI18n`, `KIconThemes`, `KNotifications`, `KStatusNotifierItem`, `qqc2-desktop-style`, `breeze-icons`)
  - **Arch Linux**:
    ```bash
    sudo pacman -S qt6-base qt6-declarative qt6-svg qt6-webengine kirigami kcoreaddons ki18n kiconthemes knotifications kstatusnotifieritem qqc2-desktop-style breeze-icons
    ```
  - **Debian / Ubuntu (latest)**:
    ```bash
    sudo apt install qt6-base-dev qt6-declarative-dev qt6-svg-dev qt6-webengine-dev libkirigami-dev libkf6coreaddons-dev libkf6i18n-dev libkf6iconthemes-dev libkf6notifications-dev libkf6statusnotifieritem-dev qml6-module-org-kde-desktop breeze-icon-theme
    ```
  - **Fedora**:
    ```bash
    sudo dnf install qt6-qtbase-devel qt6-qtdeclarative-devel qt6-qtsvg-devel qt6-qtwebengine-devel kf6-kirigami-devel kf6-kcoreaddons-devel kf6-ki18n-devel kf6-kiconthemes-devel kf6-knotifications-devel kf6-kstatusnotifieritem-devel kf6-qqc2-desktop-style breeze-icon-theme
    ```
  - **Windows 11**: Install Qt 6 + KDE Frameworks 6 via [KDE Craft](https://community.kde.org/Craft) (or Qt 6 SDK) and add `qmake6.exe` to `PATH` (optionally setting `KF6_PREFIX`).

### Build, Test & Local User Install

```bash
# Run tests
cargo test --workspace

# Run directly from source
cargo run --bin tenebraemail

# Build release binary and install into ~/.local (binary, icons, desktop entry, KDE notifications)
scripts/install-user.sh

# Uninstall from ~/.local
scripts/install-user.sh --uninstall
```

Additional packaging scripts are available under `scripts/` (`package-deb.sh`, `package-fedora.sh`, `package-appimage.sh`, `package-windows.ps1`, `make-windows-icon.ps1`, and `third_party_notices.py`).

## License

GNU General Public License v3.0 or later — see [LICENSE](LICENSE).
