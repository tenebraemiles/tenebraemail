import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami

Rectangle {
    id: viewer
    required property var controller
    required property var messageDetail
    property var activeTheme: null
    property var appearanceCfg: ({ reader_background: "theme" })
    property bool compactMode: false

    Kirigami.Theme.colorSet: Kirigami.Theme.View
    Kirigami.Theme.inherit: false
    Kirigami.Theme.backgroundColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.window_bg
    Kirigami.Theme.alternateBackgroundColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.alternate_bg
    Kirigami.Theme.textColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.text
    Kirigami.Theme.disabledTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.muted_text
    Kirigami.Theme.highlightColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.accent
    Kirigami.Theme.highlightedTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.accent_text

    signal backRequested()

    property bool showPlainOnly: false
    property string pendingAttachmentId: ""
    property string readerBgMode: (appearanceCfg && appearanceCfg.reader_background)
                                  ? appearanceCfg.reader_background
                                  : "theme"

    property color effectiveBodyBg: {
        if (readerBgMode === "light") return "#ffffff"
        if (readerBgMode === "dark") return "#16181d"
        return (activeTheme && !activeTheme.follow_system)
               ? activeTheme.view_bg
               : Kirigami.Theme.backgroundColor
    }

    property color effectiveBodyText: {
        if (readerBgMode === "light") return "#1b1e20"
        if (readerBgMode === "dark") return "#eceef2"
        return (activeTheme && !activeTheme.follow_system)
               ? activeTheme.text
               : Kirigami.Theme.textColor
    }

    property bool effectiveBodyIsDark: {
        if (readerBgMode === "light") return false
        if (readerBgMode === "dark") return true
        if (activeTheme && !activeTheme.follow_system) return !!activeTheme.is_dark
        return Kirigami.Theme.backgroundColor.r < 0.45
    }

    function cycleReaderBackground() {
        var next = "light"
        if (readerBgMode === "theme") {
            next = effectiveBodyIsDark ? "light" : "dark"
        } else if (readerBgMode === "light") {
            next = "dark"
        } else {
            next = "theme"
        }
        controller.applyReaderBackground(next)
    }

    color: (activeTheme && !activeTheme.follow_system) ? activeTheme.view_bg : Kirigami.Theme.backgroundColor

    function formatAddressList(list) {
        if (!list || list.length === 0) return ""
        var out = []
        for (var i = 0; i < list.length; i++) {
            var a = list[i]
            out.push((a.name && a.name.length > 0) ? (a.name + " <" + a.address + ">") : a.address)
        }
        return out.join(", ")
    }

    function formatSize(bytes) {
        if (bytes < 1024) return bytes + " B"
        if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + " KiB"
        return (bytes / (1024 * 1024)).toFixed(1) + " MiB"
    }

    FolderDialog {
        id: saveDirDialog
        title: "Choose folder to save attachment"
        onAccepted: {
            if (viewer.pendingAttachmentId.length > 0) {
                controller.saveAttachmentToDir(viewer.pendingAttachmentId, selectedFolder.toString())
                viewer.pendingAttachmentId = ""
            }
        }
    }

    Kirigami.PlaceholderMessage {
        anchors.centerIn: parent
        width: parent.width - Kirigami.Units.largeSpacing * 4
        visible: !viewer.messageDetail
        icon.name: "internet-mail"
        text: "Select a message to read"
        explanation: "All messages are decrypted locally on demand from your encrypted SQLite cache."
    }

    ColumnLayout {
        anchors.fill: parent
        visible: !!viewer.messageDetail
        spacing: 0

        // Action Toolbar
        Controls.ToolBar {
            Layout.fillWidth: true
            RowLayout {
                anchors.fill: parent
                spacing: 4

                Controls.ToolButton {
                    visible: viewer.compactMode
                    text: "Back"
                    icon.name: "go-previous"
                    onClicked: viewer.backRequested()
                }

                Kirigami.Separator {
                    visible: viewer.compactMode
                    Layout.fillHeight: true
                }

                Controls.ToolButton {
                    text: "Reply"
                    icon.name: "mail-reply-sender"
                    onClicked: controller.prepareCompose("reply", controller.selectedAccountId, viewer.messageDetail.envelope.id)
                }
                Controls.ToolButton {
                    text: "Reply All"
                    icon.name: "mail-reply-all"
                    onClicked: controller.prepareCompose("reply_all", controller.selectedAccountId, viewer.messageDetail.envelope.id)
                }
                Controls.ToolButton {
                    text: "Forward"
                    icon.name: "mail-forward"
                    onClicked: controller.prepareCompose("forward", controller.selectedAccountId, viewer.messageDetail.envelope.id)
                }

                Kirigami.Separator { Layout.fillHeight: true }

                Controls.ToolButton {
                    icon.name: (viewer.messageDetail && viewer.messageDetail.envelope.flags.seen)
                               ? "mail-mark-unread" : "mail-mark-read"
                    Controls.ToolTip.text: "Toggle Read / Unread"
                    Controls.ToolTip.visible: hovered
                    onClicked: controller.toggleRead(viewer.messageDetail.envelope.id)
                }
                Controls.ToolButton {
                    icon.name: (viewer.messageDetail && viewer.messageDetail.envelope.flags.flagged)
                               ? "starred-symbolic" : "non-starred-symbolic"
                    Controls.ToolTip.text: "Star / Flag"
                    Controls.ToolTip.visible: hovered
                    onClicked: controller.toggleStarred(viewer.messageDetail.envelope.id)
                }
                Controls.ToolButton {
                    icon.name: "pin"
                    checkable: true
                    checked: viewer.messageDetail ? viewer.messageDetail.envelope.is_pinned : false
                    Controls.ToolTip.text: "Pin in encrypted cache (exempt from LRU eviction)"
                    Controls.ToolTip.visible: hovered
                    onClicked: controller.togglePinned(viewer.messageDetail.envelope.id)
                }
                Controls.ToolButton {
                    icon.name: "edit-delete"
                    Controls.ToolTip.text: "Move to Trash / Delete"
                    Controls.ToolTip.visible: hovered
                    onClicked: {
                        controller.deleteMessage(viewer.messageDetail.envelope.id)
                        if (viewer.compactMode) viewer.backRequested()
                    }
                }

                Item { Layout.fillWidth: true }

                Controls.ToolButton {
                    text: viewer.readerBgMode === "light"
                          ? "Light"
                          : (viewer.readerBgMode === "dark" ? "Dark" : "Theme")
                    icon.name: viewer.readerBgMode === "light"
                               ? "weather-clear-symbolic"
                               : (viewer.readerBgMode === "dark"
                                  ? "weather-clear-night-symbolic"
                                  : "color-management")
                    Controls.ToolTip.text: "Toggle Reading Pane Background (Light / Dark / Match Theme)"
                    Controls.ToolTip.visible: hovered
                    onClicked: viewer.cycleReaderBackground()
                }

                Controls.ToolButton {
                    visible: viewer.messageDetail && viewer.messageDetail.raw_html_available
                    text: viewer.showPlainOnly ? "HTML" : "Plain Text"
                    icon.name: "text-x-generic"
                    onClicked: viewer.showPlainOnly = !viewer.showPlainOnly
                }
            }
        }

        // Header Card
        Rectangle {
            Layout.fillWidth: true
            implicitHeight: headerCol.implicitHeight + Kirigami.Units.largeSpacing * 2
            color: (viewer.activeTheme && !viewer.activeTheme.follow_system)
                   ? viewer.activeTheme.alternate_bg
                   : Kirigami.Theme.alternateBackgroundColor

            ColumnLayout {
                id: headerCol
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing
                spacing: 4

                // Emoji-safe wrapped subject heading (prevents giant phantom ascent from bitmap emoji fonts)
                Item {
                    id: subjectHeadingBox
                    Layout.fillWidth: true
                    property string cleanedSubject: {
                        if (!viewer.messageDetail || !viewer.messageDetail.envelope || !viewer.messageDetail.envelope.subject) {
                            return ""
                        }
                        return String(viewer.messageDetail.envelope.subject)
                            .replace(/[\u0000-\u001F\u007F-\u009F\u00AD\u200B-\u200F\u2028\u2029\uFEFF]+/g, " ")
                            .replace(/\s+/g, " ")
                            .trim()
                    }
                    property string displayText: viewer.messageDetail
                        ? (cleanedSubject.length > 0 ? cleanedSubject : "(No Subject)")
                        : ""
                    property bool noSubject: !!viewer.messageDetail
                        && (cleanedSubject.length === 0 || cleanedSubject.toLowerCase() === "(no subject)")
                    property int laidLines: 1

                    FontMetrics {
                        id: headingFm
                        font: subjectHeadingText.font
                    }
                    property int lineStep: Math.max(22, Math.ceil(headingFm.height * 1.2))
                    implicitHeight: viewer.messageDetail ? (lineStep * Math.max(1, laidLines) + 4) : 0
                    clip: true

                    // Self-calibrating probe measuring phantom bitmap emoji ascent on this system (0 for vector emoji).
                    Controls.Label {
                        id: headingEmojiProbe
                        visible: false
                        font: subjectHeadingText.font
                        text: "A\uD83D\uDDA4"
                        textFormat: Text.PlainText
                    }
                    property real phantomTop: Math.max(0, headingEmojiProbe.baselineOffset - headingFm.ascent)

                    Kirigami.Heading {
                        id: subjectHeadingText
                        width: parent.width
                        text: subjectHeadingBox.displayText
                        textFormat: Text.PlainText
                        font.italic: subjectHeadingBox.noSubject
                        opacity: subjectHeadingBox.noSubject ? 0.72 : 1.0
                        level: 2
                        wrapMode: Text.Wrap
                        onLineLaidOut: function(line) {
                            var targetTop = line.number * subjectHeadingBox.lineStep + 2
                            if (line.height > subjectHeadingBox.lineStep * 1.5 && subjectHeadingBox.phantomTop > 0) {
                                line.y = targetTop - subjectHeadingBox.phantomTop
                            } else {
                                line.y = targetTop
                            }
                            if (line.isLast) {
                                subjectHeadingBox.laidLines = line.number + 1
                            }
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    Item {
                        Layout.fillWidth: true
                        FontMetrics { id: fromLineFm; font: fromLineLabel.font }
                        implicitHeight: Math.max(18, Math.ceil(fromLineFm.height) + 2)
                        clip: true
                        Controls.Label {
                            id: fromLineLabel
                            anchors.left: parent.left
                            anchors.right: parent.right
                            anchors.baseline: parent.verticalCenter
                            anchors.baselineOffset: Math.round((fromLineFm.ascent - fromLineFm.descent) / 2)
                            text: "From: " + (viewer.messageDetail ? viewer.formatAddressList(viewer.messageDetail.envelope.from) : "")
                            textFormat: Text.PlainText
                            font.bold: true
                            elide: Text.ElideRight
                            maximumLineCount: 1
                            wrapMode: Text.NoWrap
                        }
                    }
                    Controls.Label {
                        text: viewer.messageDetail ? new Date(viewer.messageDetail.envelope.date).toLocaleString() : ""
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: 0.75
                    }
                }

                Controls.Label {
                    visible: viewer.messageDetail && viewer.messageDetail.envelope.to.length > 0
                    text: "To: " + (viewer.messageDetail ? viewer.formatAddressList(viewer.messageDetail.envelope.to) : "")
                    textFormat: Text.PlainText
                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                    opacity: 0.8
                    wrapMode: Text.Wrap
                    Layout.fillWidth: true
                }

                Controls.Label {
                    visible: viewer.messageDetail && viewer.messageDetail.envelope.cc.length > 0
                    text: "CC: " + (viewer.messageDetail ? viewer.formatAddressList(viewer.messageDetail.envelope.cc) : "")
                    textFormat: Text.PlainText
                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                    opacity: 0.8
                    wrapMode: Text.Wrap
                    Layout.fillWidth: true
                }

                // Security Badges Row (TLS / SPF / DKIM / DMARC)
                RowLayout {
                    spacing: 6
                    Layout.topMargin: 4
                    visible: !!viewer.messageDetail

                    Repeater {
                        model: {
                            if (!viewer.messageDetail) return []
                            var sec = viewer.messageDetail.envelope.security
                            var badges = []
                            if (sec.tls_encrypted) badges.push({ label: "TLS Encrypted", ok: true })
                            if (sec.spf) badges.push({ label: "SPF: " + sec.spf, ok: sec.spf === "pass" })
                            if (sec.dkim) badges.push({ label: "DKIM: " + sec.dkim, ok: sec.dkim === "pass" })
                            if (sec.dmarc) badges.push({ label: "DMARC: " + sec.dmarc, ok: sec.dmarc === "pass" })
                            return badges
                        }
                        delegate: Rectangle {
                            required property var modelData
                            radius: 4
                            color: modelData.ok ? Qt.rgba(0.15, 0.65, 0.35, 0.18) : Qt.rgba(0.85, 0.45, 0.1, 0.18)
                            border.color: modelData.ok ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.neutralTextColor
                            border.width: 1
                            implicitWidth: badgeLbl.implicitWidth + 12
                            implicitHeight: 20

                            Controls.Label {
                                id: badgeLbl
                                anchors.centerIn: parent
                                text: modelData.label
                                font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                color: modelData.ok ? Kirigami.Theme.positiveTextColor : Kirigami.Theme.neutralTextColor
                            }
                        }
                    }
                }
            }
        }

        // Privacy Banner when remote images are blocked
        Kirigami.InlineMessage {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            type: Kirigami.MessageType.Information
            visible: viewer.messageDetail ? viewer.messageDetail.has_blocked_remote_images : false
            text: "Remote images were blocked to protect your privacy from tracking pixels."
            actions: [
                Kirigami.Action {
                    text: "Load Remote Images"
                    icon.name: "view-preview"
                    onTriggered: controller.selectMessage(viewer.messageDetail.envelope.id, true)
                }
            ]
        }

        // Attachments Strip
        Flow {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing
            spacing: 6
            visible: viewer.messageDetail && viewer.messageDetail.attachments && viewer.messageDetail.attachments.length > 0

            Repeater {
                model: viewer.messageDetail ? viewer.messageDetail.attachments : []
                delegate: Controls.Button {
                    required property var modelData
                    icon.name: "mail-attachment"
                    text: modelData.filename + " (" + viewer.formatSize(modelData.size_bytes) + ")"
                    enabled: modelData.is_cached
                    Controls.ToolTip.text: modelData.is_cached ? "Click to save attachment" : "Attachment evicted from cache"
                    Controls.ToolTip.visible: hovered
                    onClicked: {
                        viewer.pendingAttachmentId = modelData.id
                        saveDirDialog.open()
                    }
                }
            }
        }

        Kirigami.Separator { Layout.fillWidth: true }

        // Sanitized Message Body Viewer (QtWebEngine HTML5 sandboxed renderer + styled Plain/Fallback viewer)
        Rectangle {
            id: bodyContainer
            Layout.fillWidth: true
            Layout.fillHeight: true
            color: viewer.effectiveBodyBg

            property bool useWebEngineHtml: (typeof tenebraeWebEngineEnabled !== "undefined" && tenebraeWebEngineEnabled)
                                            && !viewer.showPlainOnly
                                            && !!(viewer.messageDetail && viewer.messageDetail.html_body_sanitized)

            Loader {
                id: htmlWebLoader
                anchors.fill: parent
                // Instantiate WebEngineView ONLY for the visible viewer pane and keep it warm
                // across account/message switches instead of destroying & cold-spawning Chromium.
                active: viewer.visible && (typeof tenebraeWebEngineEnabled !== "undefined" && tenebraeWebEngineEnabled)
                visible: active && bodyContainer.useWebEngineHtml
                source: active ? "qrc:/qt/qml/org/tenebraemail/app/qml/HtmlWebView.qml" : ""

                Binding {
                    target: htmlWebLoader.item
                    property: "controller"
                    value: viewer.controller
                    when: htmlWebLoader.status === Loader.Ready
                }
                Binding {
                    target: htmlWebLoader.item
                    property: "messageId"
                    value: (viewer.messageDetail && viewer.messageDetail.envelope)
                           ? viewer.messageDetail.envelope.id : ""
                    when: htmlWebLoader.status === Loader.Ready
                }
                Binding {
                    target: htmlWebLoader.item
                    property: "htmlContent"
                    value: (bodyContainer.useWebEngineHtml && viewer.messageDetail && viewer.messageDetail.html_body_sanitized)
                           ? viewer.messageDetail.html_body_sanitized : ""
                    when: htmlWebLoader.status === Loader.Ready
                }
                Binding {
                    target: htmlWebLoader.item
                    property: "allowRemoteImages"
                    value: viewer.messageDetail ? !viewer.messageDetail.has_blocked_remote_images : false
                    when: htmlWebLoader.status === Loader.Ready
                }
                Binding {
                    target: htmlWebLoader.item
                    property: "bodyBg"
                    value: viewer.effectiveBodyBg
                    when: htmlWebLoader.status === Loader.Ready
                }
                Binding {
                    target: htmlWebLoader.item
                    property: "bodyText"
                    value: viewer.effectiveBodyText
                    when: htmlWebLoader.status === Loader.Ready
                }
                Binding {
                    target: htmlWebLoader.item
                    property: "linkColor"
                    value: Kirigami.Theme.highlightColor
                    when: htmlWebLoader.status === Loader.Ready
                }
                Binding {
                    target: htmlWebLoader.item
                    property: "darkCanvas"
                    value: viewer.effectiveBodyIsDark
                    when: htmlWebLoader.status === Loader.Ready
                }
            }

            Controls.ScrollView {
                id: bodyScrollView
                anchors.fill: parent
                visible: !bodyContainer.useWebEngineHtml
                clip: true
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff
                background: Rectangle {
                    color: viewer.effectiveBodyBg
                }

                TextEdit {
                    id: bodyViewer
                    width: Math.max(120, Math.min(bodyScrollView.availableWidth, bodyScrollView.width - 18))
                    padding: Kirigami.Units.largeSpacing
                    readOnly: true
                    selectByMouse: true
                    wrapMode: TextEdit.Wrap
                    color: viewer.effectiveBodyText
                    selectedTextColor: Kirigami.Theme.highlightedTextColor
                    selectionColor: Kirigami.Theme.highlightColor
                    textFormat: (!bodyContainer.useWebEngineHtml && viewer.visible && !viewer.showPlainOnly && viewer.messageDetail && viewer.messageDetail.html_body_sanitized)
                                ? TextEdit.RichText
                                : TextEdit.PlainText
                    text: {
                        // Never parse huge HTML emails in QTextDocument while hidden or while WebEngine is active!
                        if (!viewer.visible || bodyContainer.useWebEngineHtml || !viewer.messageDetail) return ""
                        if (!viewer.showPlainOnly && viewer.messageDetail.html_body_sanitized) {
                            return viewer.messageDetail.html_body_sanitized
                        }
                        return viewer.messageDetail.text_body || "(Message body was evicted from cache — sync again to re-download)"
                    }
                    onLinkActivated: function(link) {
                        controller.openExternalUrl(link)
                    }
                }
            }
        }
    }
}
