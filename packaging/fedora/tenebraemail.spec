Name:           tenebraemail
Version:        %{?_version}%{!?_version:0.4.5}
Release:        1%{?dist}
Summary:        Lightweight desktop email client in Rust with KDE Frameworks 6

License:        GPL-3.0-or-later
URL:            https://github.com/tenebraemiles/tenebraemail

Requires:       qt6-qtbase
Requires:       qt6-qtdeclarative
Requires:       qt6-qtsvg
Requires:       qt6-qtwebengine
Requires:       kf6-kirigami
Requires:       kf6-kcoreaddons
Requires:       kf6-ki18n
Requires:       kf6-kiconthemes
Requires:       kf6-knotifications
Requires:       kf6-kstatusnotifieritem
Requires:       kf6-qqc2-desktop-style
Requires:       breeze-icon-theme

%global debug_package %{nil}

%description
TenebraeMail is a lightweight cross-platform desktop email client written in
Rust with native KDE Frameworks 6 and Kirigami 6 integration. It supports
IMAP4rev1, POP3, JMAP, SMTP, OAuth 2.0 browser sign-in, custom themes and
layouts, a rich mail composer, configurable encrypted local caching, and
background system tray integration.

%install
install -Dm755 "%{_binary_path}" "%{buildroot}%{_bindir}/tenebraemail"
install -Dm644 "%{_src_root}/data/org.tenebraemail.app.desktop" \
  "%{buildroot}%{_datadir}/applications/org.tenebraemail.app.desktop"
install -Dm644 "%{_src_root}/data/icons/hicolor/scalable/apps/org.tenebraemail.app.svg" \
  "%{buildroot}%{_datadir}/icons/hicolor/scalable/apps/org.tenebraemail.app.svg"
install -Dm644 "%{_src_root}/data/tenebraemail.notifyrc" \
  "%{buildroot}%{_datadir}/knotifications6/tenebraemail.notifyrc"
install -Dm644 "%{_src_root}/LICENSE" \
  "%{buildroot}%{_licensedir}/%{name}/LICENSE"
install -Dm644 "%{_src_root}/THIRD-PARTY-NOTICES.md" \
  "%{buildroot}%{_licensedir}/%{name}/THIRD-PARTY-NOTICES.md"

%files
%license LICENSE THIRD-PARTY-NOTICES.md
%{_bindir}/tenebraemail
%{_datadir}/applications/org.tenebraemail.app.desktop
%{_datadir}/icons/hicolor/scalable/apps/org.tenebraemail.app.svg
%{_datadir}/knotifications6/tenebraemail.notifyrc
