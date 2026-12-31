<p align="center">
  <img src="crates/tenebraemail-ui/icons/tenebraemail.svg" alt="TenebraeMail Icon" width="112" />
</p>

<h1 align="center">TenebraeMail</h1>

<p align="center">
  A lightweight, cross-platform desktop email client written in <strong>Rust</strong> with native <strong>KDE Frameworks 6 &amp; Kirigami 6</strong> integration for <strong>Linux</strong> and <strong>Windows</strong>.
</p>

> [!CAUTION]
> **AI-Assisted Software — Use with Caution**
> This application was developed with AI assistance (**Antigravity**). While it is tested and functional, it has not undergone a formal independent audit and may still contain bugs or unexpected edge cases. Please use it with caution, especially with important or sensitive mail accounts, and keep backups of critical data.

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
  - **IMAP4rev1**: Implicit TLS & STARTTLS, RFC 6154 Special-Use folders, hierarchical nested folders, two-pass all-folder `STATUS` sync, immediate server-side `UID MOVE` / `EXPUNGE` deletion, Trash emptying, Gmail `All Mail` sibling sync, Sent folder append, Password & XOAUTH2
  - **POP3**: Implicit TLS & STLS, `UIDL` deduplication, configurable "Leave messages on server", remote `DELE` + `QUIT` on permanent delete / Empty Trash, Password & XOAUTH2
  - **JMAP**: RFC 8620 / RFC 8621 over HTTPS with `/.well-known/jmap` discovery, all-folder sync, automatic sender identity/alias discovery (`Identity/get`), and remote flag/Trash/destroy commits (`Email/set`)
  - **SMTP / Submission**: Implicit TLS (port 465) & STARTTLS (port 587), PLAIN/LOGIN & XOAUTH2
  - **Web Authorization (OAuth 2.0 + PKCE)**: Built-in browser sign-in with automatic token refresh for **Google / Gmail**, **Microsoft / Outlook / Office 365**, and custom OAuth 2.0 providers (plus App Password support for Yahoo, Zoho, AOL, Fastmail, and standard IMAP/POP3/JMAP servers)
  - **Provider Auto-Discovery**: Built-in provider presets, RFC 6186 / RFC 8314 / RFC 8620 DNS SRV & MX detection for custom domains (e.g. Fastmail, Google Workspace, Microsoft 365, Zoho, iCloud+), domain autoconfig XML, and Mozilla ISPDB lookup
  - **All-Folder Checking & Per-Account Intervals**: Top-left **Get Messages** button (`F5`) checks all folders, alongside configurable per-account automatic check intervals (`1–1440` minutes or manual-only)

- **Sender Aliases & Multi-Account Composing**
  - **Account Picker on New Message**: When multiple accounts are configured, clicking **New Message** lets you pick which account to compose from
  - **Sender Aliases / Identities**: Automatically discovers aliases and wildcard catch-all domains (`*@domain`) on Fastmail / JMAP accounts (both JMAP and IMAP setups, including custom domains) via `Identity/get`, lets you add/manage custom aliases manually on any account in **Edit Account**, choose or compose from any alias/wildcard domain in the composer's `From:` selector, and automatically selects the matching alias when replying

- **Immediate Action Queue, Undo Grace Period, Multi-Select & Drag-and-Drop**
  - **Configurable Undo Banner (`0–30s`, default `5s`)**: Fading bottom undo banner with live countdown bar (`Ctrl+Z`) that holds **Delete**, **Move**, **Mark as Spam**, **Empty Trash**, **Send Mail**, and flag changes locally in cache before committing to the server. Undoing restores deleted/moved messages straight from cache — or cancels a delayed Send and reopens the Composer with your draft intact. Closing the app executes all pending/staged actions immediately while asking you to wait until they complete
  - **Drag-and-Drop & Context Actions**: Drag single or multi-selected messages directly onto any folder in the sidebar, or use the right-click **Move to…** folder submenu and **Mark as Spam / Not Spam** actions
  - **Infinite Scroll Autoloading**: Automatically loads older messages from the local cache and remote IMAP/JMAP server as you scroll near the bottom of the message list while preserving your scroll position
  - **Multi-Message Selection**: Select multiple emails using **`Ctrl+Click`** (toggle individual messages), **`Shift+Click`** / **`Shift+Up/Down`** (contiguous range), **`Ctrl+A`** (select all), and **`Esc`** (clear selection), with a dedicated bulk-actions bar, right-click context menu, and keyboard shortcuts (`Delete`, `Ctrl+M`, `Ctrl+Shift+S`) across all layouts
  - **Sequential FIFO Action Queue & Exit Safeguard**: Server actions commit sequentially with instant optimistic UI feedback and a live sidebar progress indicator; attempting to exit while actions are pending immediately flushes any remaining undo timers and waits cleanly for completion (with **Keep Open** / **Discard Queue & Exit** overrides)
  - **Empty Trash Confirmation**: Dedicated Trash folder action bar, sidebar Trash button, and right-click context menu — all guarded by a confirmation dialog before permanently removing messages from the server and local cache

- **Workspace Layouts, Navigation & Themes**
  - **Three Layouts**: Switch live between **Classic 3-Column** (clean Sender & Subject list), **Horizontal Split**, and **Compact Two-Pane**. Horizontal Split and Compact modes feature a traditional single-line sortable message table (**Subject**, **Correspondents** with email addresses, **Date**, **Size**) with draggable resizable columns
  - **Clean KDE Menu & About Dialog**: Consolidated hamburger menu in the sidebar header for Layout, Settings, Shortcuts, **About TenebraeMail**, and Quit, plus an **Edit Account** button right beside the account switcher
  - **Reading Pane**: HTML5 rendering (`QtWebEngineQuick`) with Plain Text toggle, **Light / Dark / Theme** background switcher, and remote-image control
  - **Themes**: Follow **System (KDE / OS Native)**, pick from 7 built-in themes (**Breeze Light**, **Breeze Dark**, **Tenebrae Obsidian**, **Nord**, **Catppuccin Mocha**, **Solarized Light**, **High Contrast Dark**), auto-discovered **KDE Plasma `.colors`** schemes, custom `.toml`/`.json`/`.colors` themes, and custom accent color overrides
  - **Session Persistence**: Remembers window size/position, maximized state, active layout, column widths, sidebar state, collapsed folders, and last opened account/folder

- **Customizable Keyboard Shortcuts**
  - Interactive shortcut recorder in **Settings → Shortcuts** for 15 core actions (`New Message`, `Get New Messages`, `Reply`, `Reply All`, `Forward`, `Delete Message`, `Mark Read / Unread`, `Star / Unstar`, `Pin / Unpin`, `Focus Search`, `Next / Previous Message`, `Toggle Sidebar`, `Open Settings`, `Quit`), with automatic conflict reassignment and one-click **Reset All to Defaults**

- **Mail Composer**
  - Rich HTML & Plain Text mode toggle (sends `multipart/alternative` messages)
  - Full formatting toolbar (`QTextDocument` / `QTextCursor`): Undo/Redo, Font Family & Size, Bold, Italic, Underline, Strikethrough, Inline Code, Text & Highlight Color, Alignment, Bullet/Numbered Lists, Blockquote, Links, Horizontal Rule, Clear Formatting
  - Account & alias `From:` selector, To, toggleable CC/BCC/Reply-To, live contact autocomplete, file attachments (picker & drag-and-drop), inline CID images, missing-attachment reminder, priority, read receipts, per-account signatures, Reply / Reply All / Forward threading, **Save / Delete / Cancel** close & discard confirmation, remote Drafts folder syncing (IMAP & JMAP), delayed Undo Send, and draft auto-save (`Ctrl+S` save, `Ctrl+Enter` send)

- **Local Encrypted Cache**
  - Local SQLite cache encrypted with **XChaCha20-Poly1305** and OS keyring integration (**KDE KWallet / Secret Service** on Linux, **Windows Credential Manager** on Windows) or an optional master password
  - **Configurable Size**: Choose from presets or enter any custom limit from **16 MiB to 100 GiB** (`MiB` / `GiB`), with automatic LRU eviction and a low-disk-space warning whenever a chosen size would leave less than 10% free on the target filesystem

- **Notifications, Background Mode & KDE Frameworks 6 Integration**
  - **Per-Account & Global Notifications**: Enable or disable desktop notifications globally (**Enable All** / **Disable All** / master switch) or individually per account in **Settings → Accounts** and **Edit Account**
  - **Background & System Tray**: Optional **Keep running in the background** mode with a native **KDE `KStatusNotifierItem`** system tray icon on Linux/Plasma (and `QSystemTrayIcon` on Windows), unread indicator, quick actions (**Show/Hide**, **Check for New Mail**, **New Message**, **Quit**), and native desktop notifications (`KNotifications`)

---

## Configuration & Cache Locations

| Platform | Configuration Directory | Default Cache Database |
|----------|------------------------|------------------------|
| **Linux** | `$HOME/.config/tenebraemail/` (or `$XDG_CONFIG_HOME/tenebraemail/`) | `$HOME/.config/tenebraemail/cache/mail_cache.db` |
| **Windows** | `%APPDATA%\tenebraemail\` | `%APPDATA%\tenebraemail\cache\mail_cache.db` |

---

## Download & Installation

Pre-built packages are published on the [GitHub Releases](https://github.com/tenebraemiles/tenebraemail/releases) page for:

- **Linux AppImage (Universal x86_64)** (`tenebraemail-*-x86_64.AppImage`):
  ```bash
  chmod +x tenebraemail-*-x86_64.AppImage
  ./tenebraemail-*-x86_64.AppImage
  ```
- **Arch Linux** (`tenebraemail-*-x86_64.pkg.tar.zst`):
  ```bash
  sudo pacman -U tenebraemail-*-x86_64.pkg.tar.zst
  ```
- **Debian 13 (Trixie)** (`tenebraemail_*_debian-13_amd64.deb`):
  ```bash
  sudo apt install ./tenebraemail_*_debian-13_amd64.deb
  ```
- **Ubuntu 26.04** (`tenebraemail_*_ubuntu-26.04_amd64.deb`):
  ```bash
  sudo apt install ./tenebraemail_*_ubuntu-26.04_amd64.deb
  ```
- **Fedora 45** (`tenebraemail-*.fc45.x86_64.rpm`):
  ```bash
  sudo dnf install ./tenebraemail-*.fc45.x86_64.rpm
  ```
- **Windows 11 Installer** (`tenebraemail-*-windows11-x64-setup.exe`):
  Run the installer and follow the setup wizard (supports both per-user and system-wide installation, Start Menu / Desktop shortcuts, and native notifications).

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
  - **Debian 13 / Ubuntu 26.04**:
    ```bash
    sudo apt install qt6-base-dev qt6-declarative-dev qt6-svg-dev qt6-webengine-dev libkirigami-dev libkf6coreaddons-dev libkf6i18n-dev libkf6iconthemes-dev libkf6notifications-dev libkf6statusnotifieritem-dev qml6-module-org-kde-desktop breeze-icon-theme
    ```
  - **Fedora 45**:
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

---

## Credits & Third-Party Libraries

TenebraeMail is built on the work of the open-source community, including:

- **Qt 6** (*The Qt Company Ltd. and contributors*) — LGPL-3.0-only / GPL-2.0-only / GPL-3.0-only
- **KDE Frameworks 6** (*KDE Community*: Kirigami, KCoreAddons, KI18n, KIconThemes, KNotifications, KStatusNotifierItem, qqc2-desktop-style, Breeze Icons) — LGPL-2.0-or-later / LGPL-2.1-or-later / LGPL-3.0-or-later
- **CXX-Qt** (*KDAB*) — MIT OR Apache-2.0
- **SQLite** (*SQLite Consortium*) — Public Domain
- **Rust Ecosystem Crates** — including Tokio, rustls, rusqlite, mail-parser, mail-builder, lettre, async-imap, reqwest, ammonia, RustCrypto (`chacha20poly1305`, `argon2`, `sha2`, `hkdf`), keyring, serde, chrono, tracing, and their transitive dependencies (MIT, Apache-2.0, BSD, ISC, Zlib, 0BSD, Unicode-3.0, CDLA-Permissive-2.0, MPL-2.0)

All frameworks, libraries, and compiled crates are compatible with **GPL-3.0-or-later**. The complete list of dependencies, copyright notices, and verbatim license texts is maintained in [THIRD-PARTY-NOTICES.md](THIRD-PARTY-NOTICES.md) (generated by `scripts/third_party_notices.py`) and bundled with all release packages.

## License

GNU General Public License v3.0 or later (`GPL-3.0-or-later`) — see [LICENSE](LICENSE).
