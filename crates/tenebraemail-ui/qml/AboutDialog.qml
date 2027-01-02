import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Dialog {
    id: aboutDlg
    required property var controller

    title: "About TenebraeMail"
    modal: true
    anchors.centerIn: parent
    width: Math.min(540, parent ? parent.width - 40 : 540)
    height: Math.min(480, parent ? parent.height - 40 : 480)

    readonly property string repoUrl: "https://github.com/tenebraemiles/tenebraemail"
    readonly property string licenseUrl: "https://www.gnu.org/licenses/gpl-3.0.html"

    function openAbout() {
        aboutTabBar.currentIndex = 0
        open()
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Kirigami.Units.largeSpacing

        // Header with icon, name, version, and tagline
        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.largeSpacing

            Image {
                source: "qrc:/icons/tenebraemail.svg"
                sourceSize.width: 128
                sourceSize.height: 128
                smooth: true
                mipmap: true
                fillMode: Image.PreserveAspectFit
                Layout.preferredWidth: 68
                Layout.preferredHeight: 68
                Layout.alignment: Qt.AlignVCenter
            }

            ColumnLayout {
                Layout.fillWidth: true
                spacing: 2

                RowLayout {
                    spacing: Kirigami.Units.smallSpacing
                    Kirigami.Heading {
                        text: "TenebraeMail"
                        level: 1
                    }
                    Rectangle {
                        radius: 4
                        color: Kirigami.Theme.highlightColor
                        implicitWidth: verLabel.implicitWidth + 12
                        implicitHeight: verLabel.implicitHeight + 4
                        Layout.alignment: Qt.AlignVCenter
                        Controls.Label {
                            id: verLabel
                            anchors.centerIn: parent
                            text: "v" + (controller.appVersion || "0.4.6")
                            color: Kirigami.Theme.highlightedTextColor
                            font.bold: true
                            font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        }
                    }
                }

                Controls.Label {
                    text: "Lightweight cross-platform desktop email client written in Rust with native KDE Frameworks 6 & Kirigami 6 integration."
                    wrapMode: Text.Wrap
                    opacity: 0.82
                    Layout.fillWidth: true
                }
            }
        }

        Controls.TabBar {
            id: aboutTabBar
            Layout.fillWidth: true
            Controls.TabButton { text: "About" }
            Controls.TabButton { text: "Components" }
            Controls.TabButton { text: "License" }
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: aboutTabBar.currentIndex

            // Tab 0: About
            Controls.ScrollView {
                id: aboutTab0Scroll
                contentWidth: availableWidth
                clip: true
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

                ColumnLayout {
                    width: Math.max(200, Math.min(aboutTab0Scroll.availableWidth, aboutTab0Scroll.width - 18))
                    spacing: Kirigami.Units.smallSpacing * 1.5

                    Controls.Label {
                        text: "TenebraeMail brings IMAP4rev1, POP3, JMAP, SMTP, OAuth 2.0 browser sign-in, customizable themes and layouts, a full-featured mail composer, an encrypted local cache, and native desktop tray integration into a fast, lightweight client for Linux and Windows."
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }

                    Kirigami.Separator { Layout.fillWidth: true }

                    Kirigami.FormLayout {
                        Layout.fillWidth: true

                        Controls.Label {
                            Kirigami.FormData.label: "Version:"
                            text: controller.appVersion || "0.4.6"
                            font.bold: true
                        }
                        Controls.Label {
                            Kirigami.FormData.label: "Author:"
                            text: "TenebraeMail Contributors"
                        }
                        Controls.Label {
                            Kirigami.FormData.label: "Source Code:"
                            text: "<a href=\"" + aboutDlg.repoUrl + "\">" + aboutDlg.repoUrl + "</a>"
                            textFormat: Text.RichText
                            onLinkActivated: function(link) { controller.openExternalUrl(link) }
                            MouseArea {
                                anchors.fill: parent
                                acceptedButtons: Qt.NoButton
                                cursorShape: parent.hoveredLink ? Qt.PointingHandCursor : Qt.ArrowCursor
                            }
                        }
                        Controls.Label {
                            Kirigami.FormData.label: "Copyright:"
                            text: "Copyright © TenebraeMail Contributors"
                        }
                    }
                }
            }

            // Tab 1: Components & Runtime Info
            Controls.ScrollView {
                id: aboutTab1Scroll
                contentWidth: availableWidth
                clip: true
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

                Kirigami.FormLayout {
                    width: Math.max(200, Math.min(aboutTab1Scroll.availableWidth, aboutTab1Scroll.width - 18))

                    Controls.Label {
                        Kirigami.FormData.label: "Core Engine:"
                        text: "Rust (Tokio, rustls, rusqlite/SQLite, mail-parser, mail-builder, lettre, async-imap, reqwest, chacha20poly1305, argon2, ammonia, keyring)"
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }
                    Controls.Label {
                        Kirigami.FormData.label: "Interface:"
                        text: (typeof tenebraeKf6Enabled !== "undefined" && tenebraeKf6Enabled)
                              ? "Qt 6 + KDE Frameworks 6 (Kirigami, KCoreAddons, KI18n, KIconThemes, KNotifications, KStatusNotifierItem, Breeze Icons) via KDAB CXX-Qt"
                              : "Qt 6 + Kirigami 6 via KDAB CXX-Qt"
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }
                    Controls.Label {
                        Kirigami.FormData.label: "HTML Viewer:"
                        text: (typeof tenebraeWebEngineEnabled !== "undefined" && tenebraeWebEngineEnabled)
                              ? "QtWebEngineQuick (sandboxed, JS disabled)"
                              : "Qt Quick Rich Text fallback"
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }
                    Controls.Label {
                        Kirigami.FormData.label: "Graphics:"
                        text: (typeof tenebraeGraphicsBackend !== "undefined" && tenebraeGraphicsBackend)
                              ? tenebraeGraphicsBackend
                              : "GPU Hardware Accelerated"
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }
                    Controls.Label {
                        Kirigami.FormData.label: "Cache Encryption:"
                        text: controller.cipherName
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }
                    Controls.Label {
                        Kirigami.FormData.label: "Credential Store:"
                        text: controller.keyringBackend
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }
                    Controls.Label {
                        Kirigami.FormData.label: "Config Directory:"
                        text: controller.configPath
                        font.family: "Monospace"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        wrapMode: Text.WrapAnywhere
                        Layout.fillWidth: true
                    }
                }
            }

            // Tab 2: License
            Controls.ScrollView {
                id: aboutTab2Scroll
                contentWidth: availableWidth
                clip: true
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

                ColumnLayout {
                    width: Math.max(200, Math.min(aboutTab2Scroll.availableWidth, aboutTab2Scroll.width - 18))
                    spacing: Kirigami.Units.smallSpacing

                    Controls.Label {
                        text: "GNU General Public License v3.0 or later (GPL-3.0-or-later)"
                        font.bold: true
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }

                    Controls.Label {
                        text: "TenebraeMail is free software: you can redistribute it and/or modify it under the terms of the GNU General Public License as published by the Free Software Foundation, either version 3 of the License, or (at your option) any later version.\n\nThis program is distributed in the hope that it will be useful, but WITHOUT ANY WARRANTY; without even the implied warranty of MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE. See the GNU General Public License for more details."
                        wrapMode: Text.Wrap
                        opacity: 0.85
                        Layout.fillWidth: true
                    }

                    Controls.Label {
                        text: "Full license text: <a href=\"" + aboutDlg.licenseUrl + "\">gnu.org/licenses/gpl-3.0.html</a>"
                        textFormat: Text.RichText
                        onLinkActivated: function(link) { controller.openExternalUrl(link) }
                    }

                    Controls.Label {
                        text: "Third-party credits & full license texts (Qt 6, KDE Frameworks 6, Kirigami 6, Breeze Icons, CXX-Qt, SQLite, and all compiled Rust crates): <a href=\"" + aboutDlg.repoUrl + "/blob/main/THIRD-PARTY-NOTICES.md\">THIRD-PARTY-NOTICES.md</a> (also included in installed packages)."
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        textFormat: Text.RichText
                        onLinkActivated: function(link) { controller.openExternalUrl(link) }
                        opacity: 0.78
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Controls.Button {
                text: "GitHub Repository"
                icon.name: "internet-web-browser"
                flat: true
                onClicked: controller.openExternalUrl(aboutDlg.repoUrl)
            }
            Item { Layout.fillWidth: true }
            Controls.Button {
                text: "Close"
                highlighted: true
                onClicked: aboutDlg.close()
            }
        }
    }
}
