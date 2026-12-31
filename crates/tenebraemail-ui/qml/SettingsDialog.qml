import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Dialog {
    id: settingsDlg
    required property var controller
    required property var accounts
    property var themes: []
    property var appearanceCfg: ({})
    property var shortcutsCfg: ({})

    property string recordingShortcutKey: ""
    property string shortcutNoticeText: ""

    readonly property var shortcutDefinitions: [
        { key: "new_message", label: "New Message", desc: "Open the mail composer" },
        { key: "get_messages", label: "Get New Messages", desc: "Sync current account for new mail" },
        { key: "reply", label: "Reply", desc: "Reply to the selected email" },
        { key: "reply_all", label: "Reply All", desc: "Reply to all recipients" },
        { key: "forward", label: "Forward", desc: "Forward the selected email" },
        { key: "delete_message", label: "Delete Message", desc: "Move selected email to Trash / delete" },
        { key: "toggle_read", label: "Mark Read / Unread", desc: "Toggle read state of selected email" },
        { key: "toggle_star", label: "Star / Unstar", desc: "Toggle starred flag on selected email" },
        { key: "toggle_pin", label: "Pin / Unpin", desc: "Pin selected email in local cache" },
        { key: "focus_search", label: "Focus Search", desc: "Jump to the message search bar" },
        { key: "next_message", label: "Next Message", desc: "Select the next message in the list" },
        { key: "prev_message", label: "Previous Message", desc: "Select the previous message in the list" },
        { key: "toggle_sidebar", label: "Toggle Folder Sidebar", desc: "Show or hide the left folder panel" },
        { key: "open_settings", label: "Open Settings", desc: "Open TenebraeMail Settings" },
        { key: "quit", label: "Quit Application", desc: "Exit TenebraeMail completely" }
    ]

    function keyEventToSequence(event) {
        var k = event.key
        if (k === Qt.Key_Control || k === Qt.Key_Shift || k === Qt.Key_Alt || k === Qt.Key_Meta || k === Qt.Key_AltGr) {
            return ""
        }
        var parts = []
        if (event.modifiers & Qt.ControlModifier) parts.push("Ctrl")
        if (event.modifiers & Qt.AltModifier) parts.push("Alt")
        if (event.modifiers & Qt.ShiftModifier) parts.push("Shift")
        if (event.modifiers & Qt.MetaModifier) parts.push("Meta")

        var keyName = ""
        if (k >= Qt.Key_F1 && k <= Qt.Key_F12) {
            keyName = "F" + (k - Qt.Key_F1 + 1)
        } else if (k >= Qt.Key_A && k <= Qt.Key_Z) {
            keyName = String.fromCharCode(65 + (k - Qt.Key_A))
        } else if (k >= Qt.Key_0 && k <= Qt.Key_9) {
            keyName = String.fromCharCode(48 + (k - Qt.Key_0))
        } else {
            switch (k) {
                case Qt.Key_Delete: keyName = "Delete"; break
                case Qt.Key_Backspace: keyName = "Backspace"; break
                case Qt.Key_Insert: keyName = "Insert"; break
                case Qt.Key_Home: keyName = "Home"; break
                case Qt.Key_End: keyName = "End"; break
                case Qt.Key_PageUp: keyName = "PgUp"; break
                case Qt.Key_PageDown: keyName = "PgDown"; break
                case Qt.Key_Up: keyName = "Up"; break
                case Qt.Key_Down: keyName = "Down"; break
                case Qt.Key_Left: keyName = "Left"; break
                case Qt.Key_Right: keyName = "Right"; break
                case Qt.Key_Return:
                case Qt.Key_Enter: keyName = "Return"; break
                case Qt.Key_Tab: keyName = "Tab"; break
                case Qt.Key_Space: keyName = "Space"; break
                case Qt.Key_Comma: keyName = ","; break
                case Qt.Key_Period: keyName = "."; break
                case Qt.Key_Slash: keyName = "/"; break
                case Qt.Key_Backslash: keyName = "\\"; break
                case Qt.Key_Semicolon: keyName = ";"; break
                case Qt.Key_Apostrophe: keyName = "'"; break
                case Qt.Key_BracketLeft: keyName = "["; break
                case Qt.Key_BracketRight: keyName = "]"; break
                case Qt.Key_Minus: keyName = "-"; break
                case Qt.Key_Equal: keyName = "="; break
                case Qt.Key_QuoteLeft: keyName = "`"; break
                default:
                    if (event.text && event.text.length === 1 && event.text.charCodeAt(0) >= 33 && event.text.charCodeAt(0) <= 126) {
                        keyName = event.text.toUpperCase()
                    }
                    break
            }
        }
        if (keyName.length === 0) return ""
        parts.push(keyName)
        return parts.join("+")
    }

    function assignShortcut(actionKey, sequence) {
        var next = Object.assign({}, shortcutsCfg)
        var clearedLabel = ""
        if (sequence && sequence.length > 0) {
            var norm = sequence.toLowerCase()
            for (var i = 0; i < shortcutDefinitions.length; i++) {
                var def = shortcutDefinitions[i]
                if (def.key !== actionKey && next[def.key] && next[def.key].toLowerCase() === norm) {
                    next[def.key] = ""
                    clearedLabel = def.label
                }
            }
        }
        next[actionKey] = sequence
        recordingShortcutKey = ""
        shortcutNoticeText = clearedLabel.length > 0
            ? ("Reassigned '" + sequence + "' (unassigned from \"" + clearedLabel + "\").")
            : ""
        controller.updateShortcutsJson(JSON.stringify(next))
    }

    onClosed: {
        recordingShortcutKey = ""
        shortcutNoticeText = ""
    }

    signal editAccountRequested(var acct)
    signal addAccountRequested()

    title: "TenebraeMail Settings"
    modal: true
    closePolicy: recordingShortcutKey.length > 0
                 ? Controls.Popup.NoAutoClose
                 : Controls.Popup.CloseOnEscape
    anchors.centerIn: parent
    width: Math.min(840, parent ? parent.width - 40 : 840)
    height: Math.min(680, parent ? parent.height - 40 : 680)

    property var secCfg: ({})
    property var compCfg: ({})

    property string draftThemeId: "system"
    property string draftCustomAccent: ""
    property string draftLayoutMode: "classic_three_column"
    property string draftDensity: "comfortable"
    property bool draftShowAvatars: true
    property bool draftShowSnippets: true
    property bool draftSidebarVisible: true
    property string draftReaderBg: "theme"
    property bool draftRunInBackground: false
    property int draftBgSyncMins: 5
    property bool draftNotificationsEnabled: true
    property int draftUndoDelaySecs: 5

    onAppearanceCfgChanged: {
        if (appearanceCfg) {
            draftNotificationsEnabled = appearanceCfg.notifications_enabled !== false
            if (appearanceCfg.undo_delay_secs !== undefined && appearanceCfg.undo_delay_secs !== null) {
                draftUndoDelaySecs = Math.max(0, Math.min(30, Number(appearanceCfg.undo_delay_secs)))
            }
        }
    }

    function openSettings(initialTab) {
        try { secCfg = JSON.parse(controller.securityJson) } catch (e) { secCfg = {} }
        try { compCfg = JSON.parse(controller.composerConfigJson) } catch (e) { compCfg = {} }

        draftThemeId = appearanceCfg.theme_id || "system"
        draftCustomAccent = appearanceCfg.custom_accent_color || ""
        draftLayoutMode = appearanceCfg.layout_mode || "classic_three_column"
        draftDensity = appearanceCfg.message_density || "comfortable"
        draftShowAvatars = appearanceCfg.show_avatars !== false
        draftShowSnippets = appearanceCfg.show_snippets !== false
        draftSidebarVisible = appearanceCfg.sidebar_visible !== false
        draftReaderBg = appearanceCfg.reader_background || "theme"
        draftRunInBackground = !!appearanceCfg.run_in_background
        draftBgSyncMins = appearanceCfg.background_sync_interval_mins || 5
        draftNotificationsEnabled = appearanceCfg.notifications_enabled !== false
        draftUndoDelaySecs = (appearanceCfg.undo_delay_secs !== undefined && appearanceCfg.undo_delay_secs !== null)
                             ? Math.max(0, Math.min(30, Number(appearanceCfg.undo_delay_secs)))
                             : 5

        cacheSizeSpin.value = controller.cacheMaxMb
        if (controller.cacheMaxMb >= 1024 && controller.cacheMaxMb % 1024 === 0) {
            customCacheUnitCombo.currentIndex = 1
            customCacheField.text = String(controller.cacheMaxMb / 1024)
        } else {
            customCacheUnitCombo.currentIndex = 0
            customCacheField.text = String(controller.cacheMaxMb)
        }
        refreshCacheDiskCheck(controller.cacheMaxMb)
        blockRemoteCheck.checked = secCfg.block_remote_images !== undefined ? secCfg.block_remote_images : true
        strictTlsCheck.checked = secCfg.strict_tls !== undefined ? secCfg.strict_tls : true
        stripTrackCheck.checked = secCfg.strip_tracking_params !== undefined ? secCfg.strip_tracking_params : true
        attRemindCheck.checked = secCfg.attachment_reminder !== undefined ? secCfg.attachment_reminder : true

        defaultHtmlCheck.checked = compCfg.default_html !== undefined ? compCfg.default_html : true
        defaultReceiptCheck.checked = !!compCfg.request_read_receipt_default
        autoSaveSpin.value = compCfg.auto_save_interval_secs || 30
        masterPassInput.text = ""

        if (initialTab !== undefined && initialTab >= 0 && initialTab < 6) {
            tabBar.currentIndex = initialTab
        }
        recordingShortcutKey = ""
        shortcutNoticeText = ""
        open()
    }

    function applyAppearanceNow() {
        controller.updateAppearanceJson(JSON.stringify({
            theme_id: draftThemeId,
            custom_accent_color: draftCustomAccent.trim().length > 0 ? draftCustomAccent.trim() : null,
            layout_mode: draftLayoutMode,
            message_density: draftDensity,
            show_avatars: draftShowAvatars,
            show_snippets: draftShowSnippets,
            sidebar_visible: draftSidebarVisible,
            reader_background: draftReaderBg,
            run_in_background: draftRunInBackground,
            background_sync_interval_mins: draftBgSyncMins,
            notifications_enabled: draftNotificationsEnabled,
            undo_delay_secs: Math.max(0, Math.min(30, draftUndoDelaySecs))
        }))
    }

    property var cacheDiskCheck: null
    property int pendingCacheApplyMb: 0

    function refreshCacheDiskCheck(requestedMb) {
        var mb = Math.max(16, Math.min(102400, Math.round(requestedMb || controller.cacheMaxMb || 512)))
        try {
            var raw = controller.checkCacheDiskSpaceJson(mb)
            cacheDiskCheck = raw && raw.length > 0 ? JSON.parse(raw) : null
        } catch (e) {
            cacheDiskCheck = null
        }
    }

    function requestApplyCacheSize(requestedMb) {
        var mb = Math.max(16, Math.min(102400, Math.round(requestedMb)))
        refreshCacheDiskCheck(mb)
        if (cacheDiskCheck && cacheDiskCheck.low_space_warning) {
            pendingCacheApplyMb = mb
            lowDiskWarningDialog.open()
        } else {
            controller.applyCacheMaxMb(mb)
            refreshCacheDiskCheck(mb)
        }
    }

    function formatBytes(bytes) {
        if (bytes < 1024) return bytes + " B"
        if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + " KiB"
        return (bytes / (1024 * 1024)).toFixed(2) + " MiB"
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Kirigami.Units.smallSpacing

        Controls.TabBar {
            id: tabBar
            Layout.fillWidth: true
            Controls.TabButton { text: "Themes & Layout" }
            Controls.TabButton { text: "Encrypted Cache" }
            Controls.TabButton { text: "Security & Privacy" }
            Controls.TabButton { text: "Composer" }
            Controls.TabButton { text: "Accounts" }
            Controls.TabButton { text: "Shortcuts" }
        }

        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: tabBar.currentIndex

            // Tab 0: Themes & Workspace Layout
            Controls.ScrollView {
                id: tab0Scroll
                contentWidth: availableWidth
                clip: true
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

                ColumnLayout {
                    width: Math.max(240, Math.min(tab0Scroll.availableWidth, tab0Scroll.width - 18))
                    spacing: Kirigami.Units.largeSpacing

                    // Workspace Layout Section
                    Kirigami.Heading {
                        text: "Workspace Layout"
                        level: 4
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.largeSpacing

                        Repeater {
                            model: [
                                {
                                    key: "classic_three_column",
                                    title: "Classic 3-Column",
                                    desc: "Folders | List | Reading Pane"
                                },
                                {
                                    key: "horizontal_split",
                                    title: "Horizontal Split",
                                    desc: "Folders | List above Reader"
                                },
                                {
                                    key: "compact_two_pane",
                                    title: "Compact Two-Pane",
                                    desc: "Focused List ↔ Full Reader"
                                }
                            ]
                            delegate: Rectangle {
                                required property var modelData
                                Layout.fillWidth: true
                                implicitHeight: 112
                                radius: 8
                                color: settingsDlg.draftLayoutMode === modelData.key
                                       ? Qt.rgba(Kirigami.Theme.highlightColor.r, Kirigami.Theme.highlightColor.g, Kirigami.Theme.highlightColor.b, 0.16)
                                       : Kirigami.Theme.alternateBackgroundColor
                                border.color: settingsDlg.draftLayoutMode === modelData.key
                                              ? Kirigami.Theme.highlightColor
                                              : Kirigami.Theme.disabledTextColor
                                border.width: settingsDlg.draftLayoutMode === modelData.key ? 2 : 1

                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        settingsDlg.draftLayoutMode = modelData.key
                                        settingsDlg.applyAppearanceNow()
                                    }
                                }

                                ColumnLayout {
                                    anchors.fill: parent
                                    anchors.margins: 10
                                    spacing: 6

                                    // Mini wireframe preview of the layout
                                    RowLayout {
                                        Layout.fillWidth: true
                                        Layout.preferredHeight: 42
                                        spacing: 3

                                        // Sidebar block
                                        Rectangle {
                                            Layout.preferredWidth: 18
                                            Layout.fillHeight: true
                                            radius: 3
                                            color: Kirigami.Theme.highlightColor
                                            opacity: 0.45
                                        }

                                        // 3-Column wireframe
                                        RowLayout {
                                            visible: modelData.key === "classic_three_column"
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true
                                            spacing: 3
                                            Rectangle {
                                                Layout.preferredWidth: 34
                                                Layout.fillHeight: true
                                                radius: 3
                                                color: Kirigami.Theme.textColor
                                                opacity: 0.2
                                            }
                                            Rectangle {
                                                Layout.fillWidth: true
                                                Layout.fillHeight: true
                                                radius: 3
                                                color: Kirigami.Theme.textColor
                                                opacity: 0.12
                                            }
                                        }

                                        // Horizontal split wireframe
                                        ColumnLayout {
                                            visible: modelData.key === "horizontal_split"
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true
                                            spacing: 3
                                            Rectangle {
                                                Layout.fillWidth: true
                                                Layout.preferredHeight: 17
                                                radius: 3
                                                color: Kirigami.Theme.textColor
                                                opacity: 0.2
                                            }
                                            Rectangle {
                                                Layout.fillWidth: true
                                                Layout.fillHeight: true
                                                radius: 3
                                                color: Kirigami.Theme.textColor
                                                opacity: 0.12
                                            }
                                        }

                                        // Compact wireframe
                                        Rectangle {
                                            visible: modelData.key === "compact_two_pane"
                                            Layout.fillWidth: true
                                            Layout.fillHeight: true
                                            radius: 3
                                            color: Kirigami.Theme.textColor
                                            opacity: 0.18
                                        }
                                    }

                                    Controls.Label {
                                        text: modelData.title
                                        font.bold: true
                                        Layout.fillWidth: true
                                        elide: Text.ElideRight
                                    }
                                    Controls.Label {
                                        text: modelData.desc
                                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                        opacity: 0.7
                                        Layout.fillWidth: true
                                        elide: Text.ElideRight
                                    }
                                }
                            }
                        }
                    }

                    // Message List Density & View Toggles
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.largeSpacing

                        Controls.Label {
                            text: "Message Density:"
                            font.bold: true
                        }
                        Repeater {
                            model: [
                                { key: "compact", label: "Compact" },
                                { key: "comfortable", label: "Comfortable" },
                                { key: "relaxed", label: "Relaxed" }
                            ]
                            delegate: Controls.Button {
                                required property var modelData
                                text: modelData.label
                                checkable: true
                                checked: settingsDlg.draftDensity === modelData.key
                                onClicked: {
                                    settingsDlg.draftDensity = modelData.key
                                    settingsDlg.applyAppearanceNow()
                                }
                            }
                        }

                        Item { Layout.fillWidth: true }

                        Controls.Label {
                            text: "Reading Pane:"
                            font.bold: true
                        }
                        Repeater {
                            model: [
                                { key: "theme", label: "Theme" },
                                { key: "light", label: "Light" },
                                { key: "dark", label: "Dark" }
                            ]
                            delegate: Controls.Button {
                                required property var modelData
                                text: modelData.label
                                checkable: true
                                checked: settingsDlg.draftReaderBg === modelData.key
                                onClicked: {
                                    settingsDlg.draftReaderBg = modelData.key
                                    settingsDlg.applyAppearanceNow()
                                }
                            }
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.largeSpacing
                        Controls.CheckBox {
                            text: "Show sender avatars"
                            checked: settingsDlg.draftShowAvatars
                            onToggled: {
                                settingsDlg.draftShowAvatars = checked
                                settingsDlg.applyAppearanceNow()
                            }
                        }
                        Controls.CheckBox {
                            text: "Expand sidebar on startup"
                            checked: settingsDlg.draftSidebarVisible
                            onToggled: {
                                settingsDlg.draftSidebarVisible = checked
                                settingsDlg.applyAppearanceNow()
                            }
                        }
                    }

                    Kirigami.Separator { Layout.fillWidth: true }

                    // Background & System Tray Section
                    Kirigami.Heading {
                        text: "Background & System Tray"
                        level: 4
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.largeSpacing

                        Controls.CheckBox {
                            text: "Keep running in the background (show icon in system tray when closed)"
                            checked: settingsDlg.draftRunInBackground
                            Layout.fillWidth: true
                            onToggled: {
                                settingsDlg.draftRunInBackground = checked
                                settingsDlg.applyAppearanceNow()
                            }
                        }
                    }

                    Controls.Label {
                        text: "Automatic mail checking uses each account's configured check interval (configurable under the Accounts tab or Edit Account)."
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: 0.7
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }

                    Kirigami.Separator { Layout.fillWidth: true }

                    // Undo Action Delay Section
                    Kirigami.Heading {
                        text: "Undo Grace Period"
                        level: 4
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.smallSpacing

                        Controls.Label {
                            text: "Undo banner timeout:"
                            font.bold: true
                        }
                        Controls.SpinBox {
                            id: undoDelaySpin
                            from: 0
                            to: 30
                            value: settingsDlg.draftUndoDelaySecs
                            editable: true
                            onValueModified: {
                                settingsDlg.draftUndoDelaySecs = value
                                settingsDlg.applyAppearanceNow()
                            }
                        }
                        Controls.Label {
                            text: undoDelaySpin.value === 0
                                  ? "seconds (Disabled — actions execute immediately)"
                                  : "seconds (0 = off, max 30)"
                            opacity: 0.78
                        }
                    }

                    Controls.Label {
                        text: "Holds delete, move, spam, empty trash, and outgoing email actions in local cache for this duration so you can undo them before they are sent to the server. Closing the app executes all pending actions immediately."
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: 0.7
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }

                    Kirigami.Separator { Layout.fillWidth: true }

                    // Themes Picker Section
                    RowLayout {
                        Layout.fillWidth: true
                        Kirigami.Heading {
                            text: "Color Themes (Built-in, KDE Plasma & Custom)"
                            level: 4
                            Layout.fillWidth: true
                        }
                        Controls.Button {
                            text: "Rescan Themes"
                            icon.name: "view-refresh"
                            onClicked: controller.reloadThemes()
                        }
                    }

                    Flow {
                        Layout.fillWidth: true
                        spacing: 8

                        Repeater {
                            model: settingsDlg.themes
                            delegate: Rectangle {
                                required property var modelData
                                width: 170
                                height: 74
                                radius: 8
                                color: modelData.window_bg
                                border.color: settingsDlg.draftThemeId === modelData.id
                                              ? modelData.accent
                                              : modelData.border
                                border.width: settingsDlg.draftThemeId === modelData.id ? 3 : 1

                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        settingsDlg.draftThemeId = modelData.id
                                        settingsDlg.applyAppearanceNow()
                                    }
                                }

                                ColumnLayout {
                                    anchors.fill: parent
                                    anchors.margins: 8
                                    spacing: 4

                                    RowLayout {
                                        Layout.fillWidth: true
                                        spacing: 4
                                        Rectangle { width: 16; height: 16; radius: 4; color: modelData.sidebar_bg; border.color: modelData.border }
                                        Rectangle { width: 16; height: 16; radius: 4; color: modelData.view_bg; border.color: modelData.border }
                                        Rectangle { width: 16; height: 16; radius: 4; color: modelData.accent }
                                        Item { Layout.fillWidth: true }
                                        Controls.Label {
                                            text: settingsDlg.draftThemeId === modelData.id ? "✓" : ""
                                            color: modelData.accent
                                            font.bold: true
                                        }
                                    }

                                    Controls.Label {
                                        text: modelData.name
                                        color: modelData.text
                                        font.bold: true
                                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                    }

                                    Controls.Label {
                                        text: modelData.source.toUpperCase() + (modelData.is_dark ? " · DARK" : " · LIGHT")
                                        color: modelData.muted_text
                                        font.pointSize: Math.max(7, (Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9) - 1)
                                        Layout.fillWidth: true
                                    }
                                }
                            }
                        }
                    }

                    // Custom Accent Override
                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 6
                        Controls.Label {
                            text: "Accent Override:"
                            font.bold: true
                        }
                        Repeater {
                            model: ["", "#3daee9", "#8b6eff", "#27ae60", "#e67e22", "#e84393", "#e74c3c"]
                            delegate: Rectangle {
                                required property string modelData
                                width: 24
                                height: 24
                                radius: 12
                                color: modelData.length > 0 ? modelData : Kirigami.Theme.alternateBackgroundColor
                                border.color: settingsDlg.draftCustomAccent === modelData
                                              ? Kirigami.Theme.textColor
                                              : Kirigami.Theme.disabledTextColor
                                border.width: settingsDlg.draftCustomAccent === modelData ? 2 : 1

                                Controls.Label {
                                    anchors.centerIn: parent
                                    visible: modelData.length === 0
                                    text: "↺"
                                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                }

                                MouseArea {
                                    anchors.fill: parent
                                    cursorShape: Qt.PointingHandCursor
                                    onClicked: {
                                        settingsDlg.draftCustomAccent = modelData
                                        settingsDlg.applyAppearanceNow()
                                    }
                                }
                            }
                        }
                        Item { Layout.fillWidth: true }
                    }

                    Controls.Label {
                        text: "Custom themes directory (.toml / .json / KDE .colors): " + controller.themesDir
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        font.family: "Monospace"
                        opacity: 0.7
                        wrapMode: Text.WrapAnywhere
                        Layout.fillWidth: true
                    }
                }
            }

            // Tab 1: Encrypted Local Cache
            Controls.ScrollView {
                id: tab1Scroll
                contentWidth: availableWidth
                clip: true
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff
                Kirigami.FormLayout {
                    width: Math.max(240, Math.min(tab1Scroll.availableWidth, tab1Scroll.width - 18))

                    Controls.Label {
                        Kirigami.FormData.label: "Encryption Cipher:"
                        text: controller.cipherName
                        font.bold: true
                    }

                    Controls.Label {
                        Kirigami.FormData.label: "Current Usage:"
                        text: settingsDlg.formatBytes(controller.cacheUsedBytes)
                              + " of " + controller.cacheMaxMb + " MiB"
                              + " (" + controller.cacheMessageCount + " messages, "
                              + controller.cacheBodyCount + " bodies, "
                              + controller.cacheAttachmentCount + " cached attachments)"
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }

                    Controls.ProgressBar {
                        Kirigami.FormData.label: "Fill Level:"
                        Layout.fillWidth: true
                        from: 0
                        to: Math.max(1, controller.cacheMaxMb * 1024 * 1024)
                        value: controller.cacheUsedBytes
                    }

                    Controls.Label {
                        Kirigami.FormData.label: "Filesystem Space:"
                        visible: !!(settingsDlg.cacheDiskCheck && settingsDlg.cacheDiskCheck.disk_info_available)
                        text: {
                            var dc = settingsDlg.cacheDiskCheck
                            if (!dc || !dc.disk_info_available) return ""
                            var availPct = dc.total_bytes > 0
                                           ? ((dc.available_bytes / dc.total_bytes) * 100.0).toFixed(1)
                                           : "0.0"
                            return settingsDlg.formatBytes(dc.available_bytes)
                                   + " free of " + settingsDlg.formatBytes(dc.total_bytes)
                                   + " (" + availPct + "% available) at " + dc.cache_path
                        }
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: 0.78
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }

                    Kirigami.InlineMessage {
                        Layout.fillWidth: true
                        type: Kirigami.MessageType.Warning
                        visible: !!(settingsDlg.cacheDiskCheck && settingsDlg.cacheDiskCheck.low_space_warning)
                        text: (settingsDlg.cacheDiskCheck && settingsDlg.cacheDiskCheck.warning_message)
                              ? settingsDlg.cacheDiskCheck.warning_message
                              : ""
                    }

                    RowLayout {
                        Kirigami.FormData.label: "Maximum Cache Size:"
                        Layout.fillWidth: true

                        Controls.Slider {
                            id: cacheSlider
                            Layout.fillWidth: true
                            from: 16
                            to: 4096
                            stepSize: 16
                            value: Math.min(4096, cacheSizeSpin.value)
                            onMoved: {
                                cacheSizeSpin.value = Math.round(value)
                                customCacheUnitCombo.currentIndex = 0
                                customCacheField.text = String(cacheSizeSpin.value)
                                settingsDlg.refreshCacheDiskCheck(cacheSizeSpin.value)
                            }
                        }

                        Controls.SpinBox {
                            id: cacheSizeSpin
                            from: 16
                            to: 102400
                            stepSize: 32
                            editable: true
                            value: controller.cacheMaxMb
                            onValueModified: {
                                customCacheUnitCombo.currentIndex = 0
                                customCacheField.text = String(value)
                                settingsDlg.refreshCacheDiskCheck(value)
                            }
                        }

                        Controls.Label {
                            text: "MiB"
                            opacity: 0.75
                        }
                    }

                    RowLayout {
                        Kirigami.FormData.label: "Quick Presets:"
                        spacing: 6
                        Repeater {
                            model: [128, 256, 512, 1024, 2048, 4096]
                            delegate: Controls.Button {
                                required property int modelData
                                text: modelData >= 1024 ? ((modelData / 1024) + " GiB") : (modelData + " MiB")
                                flat: true
                                onClicked: {
                                    cacheSizeSpin.value = modelData
                                    if (modelData >= 1024 && modelData % 1024 === 0) {
                                        customCacheUnitCombo.currentIndex = 1
                                        customCacheField.text = String(modelData / 1024)
                                    } else {
                                        customCacheUnitCombo.currentIndex = 0
                                        customCacheField.text = String(modelData)
                                    }
                                    settingsDlg.refreshCacheDiskCheck(modelData)
                                }
                            }
                        }
                    }

                    RowLayout {
                        Kirigami.FormData.label: "Custom Size:"
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.smallSpacing

                        function parsedCustomMb() {
                            var raw = parseFloat(customCacheField.text.replace(",", "."))
                            if (isNaN(raw) || raw <= 0) {
                                return -1
                            }
                            var mb = customCacheUnitCombo.currentIndex === 1
                                     ? Math.round(raw * 1024)
                                     : Math.round(raw)
                            return Math.max(16, Math.min(102400, mb))
                        }

                        function previewCustomSizeInput() {
                            var mb = parsedCustomMb()
                            if (mb > 0) {
                                settingsDlg.refreshCacheDiskCheck(mb)
                            }
                        }

                        function applyCustomSizeInput() {
                            var mb = parsedCustomMb()
                            if (mb <= 0) {
                                return
                            }
                            cacheSizeSpin.value = mb
                            settingsDlg.requestApplyCacheSize(mb)
                        }

                        Controls.TextField {
                            id: customCacheField
                            Layout.preferredWidth: 130
                            placeholderText: "e.g. 750 or 10"
                            text: String(controller.cacheMaxMb)
                            inputMethodHints: Qt.ImhFormattedNumbersOnly
                            validator: DoubleValidator {
                                bottom: 1
                                top: 102400
                                decimals: 2
                                notation: DoubleValidator.StandardNotation
                            }
                            onTextEdited: parent.previewCustomSizeInput()
                            onAccepted: parent.applyCustomSizeInput()
                        }

                        Controls.ComboBox {
                            id: customCacheUnitCombo
                            model: ["MiB", "GiB"]
                            currentIndex: 0
                            Layout.preferredWidth: 78
                            onActivated: parent.previewCustomSizeInput()
                        }

                        Controls.Button {
                            text: "Set Custom Size"
                            icon.name: "dialog-ok-apply"
                            onClicked: parent.applyCustomSizeInput()
                        }

                        Controls.Label {
                            text: "16 MiB – 100 GiB"
                            font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                            opacity: 0.65
                        }
                    }

                    RowLayout {
                        Kirigami.FormData.label: "Actions:"
                        spacing: Kirigami.Units.smallSpacing

                        Controls.Button {
                            text: "Apply Size Limit"
                            icon.name: "dialog-ok-apply"
                            highlighted: true
                            onClicked: settingsDlg.requestApplyCacheSize(cacheSizeSpin.value)
                        }

                        Controls.Button {
                            text: "Compact Database"
                            icon.name: "archive-insert"
                            onClicked: controller.compactCache()
                        }

                        Controls.Button {
                            text: "Clear Mail Cache"
                            icon.name: "edit-clear-all"
                            onClicked: controller.clearCache()
                        }
                    }

                    Controls.Label {
                        text: "When cached emails exceed your chosen limit, TenebraeMail automatically evicts least-recently-used attachments and bodies while preserving pinned messages."
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: 0.7
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }
                }
            }

            // Tab 2: Security & Privacy
            Controls.ScrollView {
                id: tab2Scroll
                contentWidth: availableWidth
                clip: true
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff
                Kirigami.FormLayout {
                    width: Math.max(240, Math.min(tab2Scroll.availableWidth, tab2Scroll.width - 18))

                    Controls.Label {
                        Kirigami.FormData.label: "Config Directory:"
                        text: controller.configPath
                        font.family: "Monospace"
                        wrapMode: Text.WrapAnywhere
                        Layout.fillWidth: true
                    }

                    Controls.Label {
                        Kirigami.FormData.label: "Credential Storage:"
                        text: controller.keyringBackend
                        font.bold: true
                        wrapMode: Text.Wrap
                        Layout.fillWidth: true
                    }

                    Controls.CheckBox {
                        id: blockRemoteCheck
                        Kirigami.FormData.label: "Privacy:"
                        text: "Block remote images & tracking pixels by default"
                    }

                    Controls.CheckBox {
                        id: stripTrackCheck
                        text: "Strip UTM / tracking query parameters from links"
                    }

                    Controls.CheckBox {
                        id: strictTlsCheck
                        Kirigami.FormData.label: "Transport Security:"
                        text: "Enforce strict TLS 1.2/1.3 certificate & hostname verification"
                    }

                    Controls.CheckBox {
                        id: attRemindCheck
                        text: "Warn when mentioning attachments with none attached"
                    }

                    Controls.Button {
                        text: "Save Security Settings"
                        icon.name: "security-high"
                        highlighted: true
                        onClicked: {
                            controller.updateSecurityJson(JSON.stringify({
                                block_remote_images: blockRemoteCheck.checked,
                                strict_tls: strictTlsCheck.checked,
                                strip_tracking_params: stripTrackCheck.checked,
                                master_password_enabled: !!settingsDlg.secCfg.master_password_enabled,
                                attachment_reminder: attRemindCheck.checked
                            }))
                        }
                    }

                    Kirigami.Separator {
                        Kirigami.FormData.isSection: true
                        Kirigami.FormData.label: "Master Password Lock (Argon2id)"
                    }

                    RowLayout {
                        Kirigami.FormData.label: "New Master Password:"
                        Layout.fillWidth: true
                        Controls.TextField {
                            id: masterPassInput
                            Layout.fillWidth: true
                            echoMode: TextInput.Password
                            placeholderText: "Minimum 8 characters…"
                        }
                        Controls.Button {
                            text: "Protect Vault"
                            icon.name: "lock"
                            enabled: masterPassInput.text.length >= 8
                            onClicked: {
                                if (controller.setMasterPassword(masterPassInput.text)) {
                                    masterPassInput.text = ""
                                }
                            }
                        }
                    }
                }
            }

            // Tab 3: Composer Defaults
            Controls.ScrollView {
                id: tab3Scroll
                contentWidth: availableWidth
                clip: true
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff
                Kirigami.FormLayout {
                    width: Math.max(240, Math.min(tab3Scroll.availableWidth, tab3Scroll.width - 18))

                    Controls.CheckBox {
                        id: defaultHtmlCheck
                        Kirigami.FormData.label: "Default Format:"
                        text: "Compose in Rich HTML mode (automatically sends multipart/alternative plain + HTML)"
                    }

                    Controls.CheckBox {
                        id: defaultReceiptCheck
                        text: "Request read receipt (Disposition-Notification-To) by default"
                    }

                    Controls.SpinBox {
                        id: autoSaveSpin
                        Kirigami.FormData.label: "Auto-Save Interval (sec):"
                        from: 10
                        to: 300
                        stepSize: 5
                        value: 30
                    }

                    Controls.Button {
                        text: "Save Composer Preferences"
                        icon.name: "dialog-ok-apply"
                        highlighted: true
                        onClicked: {
                            controller.updateComposerConfigJson(JSON.stringify({
                                default_html: defaultHtmlCheck.checked,
                                default_font_family: settingsDlg.compCfg.default_font_family || "Sans Serif",
                                default_font_size: settingsDlg.compCfg.default_font_size || 11,
                                auto_save_interval_secs: autoSaveSpin.value,
                                spellcheck_enabled: true,
                                request_read_receipt_default: defaultReceiptCheck.checked
                            }))
                        }
                    }
                }
            }

            // Tab 4: Accounts Management
            ColumnLayout {
                spacing: Kirigami.Units.smallSpacing

                // Global & bulk desktop notifications card
                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: notifHeaderCol.implicitHeight + Kirigami.Units.largeSpacing * 2
                    radius: 6
                    color: Kirigami.Theme.alternateBackgroundColor
                    border.color: Kirigami.Theme.disabledTextColor
                    border.width: 1

                    ColumnLayout {
                        id: notifHeaderCol
                        anchors.fill: parent
                        anchors.margins: Kirigami.Units.largeSpacing
                        spacing: Kirigami.Units.smallSpacing

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: Kirigami.Units.smallSpacing

                            Controls.CheckBox {
                                id: globalNotificationsCheck
                                Layout.fillWidth: true
                                text: "Enable desktop notifications for new mail"
                                checked: settingsDlg.draftNotificationsEnabled
                                onToggled: {
                                    settingsDlg.draftNotificationsEnabled = checked
                                    settingsDlg.applyAppearanceNow()
                                }
                            }

                            Controls.Button {
                                text: "Enable All"
                                icon.name: "notifications"
                                enabled: settingsDlg.accounts.length > 0 || !settingsDlg.draftNotificationsEnabled
                                onClicked: {
                                    settingsDlg.draftNotificationsEnabled = true
                                    controller.setAllNotificationsEnabled(true)
                                }
                            }

                            Controls.Button {
                                text: "Disable All"
                                icon.name: "notifications-disabled"
                                enabled: settingsDlg.accounts.length > 0 || settingsDlg.draftNotificationsEnabled
                                onClicked: {
                                    settingsDlg.draftNotificationsEnabled = false
                                    controller.setAllNotificationsEnabled(false)
                                }
                            }
                        }

                        Controls.Label {
                            Layout.fillWidth: true
                            text: settingsDlg.draftNotificationsEnabled
                                  ? "Toggle notifications globally above or individually per account below."
                                  : "All desktop notifications are currently muted. Re-enable above or check any account below."
                            font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                            opacity: 0.72
                            wrapMode: Text.Wrap
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    Controls.Label {
                        text: "Configured Mail Accounts"
                        font.bold: true
                        Layout.fillWidth: true
                    }
                    Controls.Button {
                        text: "Add Account"
                        icon.name: "list-add"
                        highlighted: true
                        onClicked: settingsDlg.addAccountRequested()
                    }
                }

                ListView {
                    id: accountsListView
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    model: settingsDlg.accounts
                    Controls.ScrollBar.vertical: Controls.ScrollBar {
                        id: accountsListScrollBar
                        policy: Controls.ScrollBar.AsNeeded
                    }

                    Kirigami.PlaceholderMessage {
                        anchors.centerIn: parent
                        visible: settingsDlg.accounts.length === 0
                        icon.name: "mail-folder-inbox"
                        text: "No accounts configured yet"
                        explanation: "Add an IMAP, POP3, or JMAP account (including Web OAuth 2.0) to sync and send mail."
                    }

                    delegate: Controls.ItemDelegate {
                        required property var modelData
                        width: Math.max(
                            200,
                            accountsListView.width - (accountsListScrollBar.visible
                                ? Math.max(14, Math.ceil(accountsListScrollBar.width)) + 2
                                : 0)
                        )
                        contentItem: RowLayout {
                            ColumnLayout {
                                Layout.fillWidth: true
                                Controls.Label {
                                    text: (modelData.display_name ? modelData.display_name + " — " : "") + modelData.email
                                    font.bold: true
                                }
                                Controls.Label {
                                    text: modelData.incoming_protocol.toUpperCase()
                                          + " (" + (modelData.incoming_host || modelData.jmap_url || "") + ")"
                                          + (modelData.auth_method === "o_auth2" ? " · Web OAuth 2.0" : "")
                                          + (modelData.smtp_host ? " · SMTP (" + modelData.smtp_host + ")" : "")
                                          + ((modelData.check_interval_secs && modelData.check_interval_secs > 0)
                                             ? (" · Check every " + Math.max(1, Math.round(modelData.check_interval_secs / 60)) + " min")
                                             : " · Manual check only")
                                          + (!settingsDlg.draftNotificationsEnabled
                                             ? " · Notifications muted (all off)"
                                             : (modelData.notifications_enabled === false ? " · Notifications off" : ""))
                                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                    opacity: 0.7
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                            }
                            Controls.CheckBox {
                                text: "Notify"
                                checked: modelData.notifications_enabled !== false
                                opacity: settingsDlg.draftNotificationsEnabled ? 1.0 : 0.55
                                Controls.ToolTip.visible: hovered
                                Controls.ToolTip.text: settingsDlg.draftNotificationsEnabled
                                    ? "Enable or disable desktop notifications for this account"
                                    : "Global notifications are off — check this to re-enable notifications for this account"
                                onToggled: controller.setAccountNotificationsEnabled(modelData.id, checked)
                            }
                            Controls.Label {
                                text: "Check (min):"
                                font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                opacity: 0.75
                            }
                            Controls.SpinBox {
                                from: 0
                                to: 1440
                                editable: true
                                value: (modelData.check_interval_secs && modelData.check_interval_secs > 0)
                                       ? Math.max(1, Math.round(modelData.check_interval_secs / 60))
                                       : 0
                                textFromValue: function(val, locale) {
                                    return val === 0 ? "Manual" : String(val)
                                }
                                valueFromText: function(txt, locale) {
                                    var t = txt.trim().toLowerCase()
                                    if (t === "manual" || t === "off" || t === "0") return 0
                                    var n = parseInt(t, 10)
                                    return isNaN(n) ? 0 : Math.max(0, Math.min(1440, n))
                                }
                                Controls.ToolTip.visible: hovered
                                Controls.ToolTip.text: "Automatic check interval in minutes (0 = Manual only)"
                                onValueModified: controller.setAccountCheckInterval(modelData.id, value)
                            }
                            Controls.Button {
                                text: "Edit"
                                icon.name: "document-edit"
                                onClicked: settingsDlg.editAccountRequested(modelData)
                            }
                            Controls.Button {
                                text: "Remove"
                                icon.name: "edit-delete"
                                onClicked: controller.deleteAccount(modelData.id)
                            }
                        }
                    }
                }
            }

            // Tab 5: Keyboard Shortcuts
            ColumnLayout {
                spacing: Kirigami.Units.smallSpacing

                // Hidden key capture target active while recording a new shortcut
                Item {
                    id: shortcutKeyCatcher
                    width: 0
                    height: 0
                    focus: settingsDlg.recordingShortcutKey.length > 0
                    Keys.onPressed: function(event) {
                        if (settingsDlg.recordingShortcutKey.length === 0) return
                        event.accepted = true
                        if (event.key === Qt.Key_Escape) {
                            settingsDlg.recordingShortcutKey = ""
                            return
                        }
                        var seq = settingsDlg.keyEventToSequence(event)
                        if (seq.length > 0) {
                            settingsDlg.assignShortcut(settingsDlg.recordingShortcutKey, seq)
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    Controls.Label {
                        text: "Keyboard Shortcuts"
                        font.bold: true
                        Layout.fillWidth: true
                    }
                    Controls.Button {
                        text: "Reset All to Defaults"
                        icon.name: "edit-undo"
                        onClicked: {
                            settingsDlg.recordingShortcutKey = ""
                            settingsDlg.shortcutNoticeText = ""
                            controller.resetShortcuts()
                        }
                    }
                }

                Controls.Label {
                    text: "Click any shortcut button and press the desired key combination to customize it. Press Esc to cancel, or click Clear to disable."
                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                    opacity: 0.72
                    wrapMode: Text.Wrap
                    Layout.fillWidth: true
                }

                Kirigami.InlineMessage {
                    Layout.fillWidth: true
                    type: Kirigami.MessageType.Information
                    visible: settingsDlg.shortcutNoticeText.length > 0
                    text: settingsDlg.shortcutNoticeText
                }

                ListView {
                    id: shortcutsListView
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    clip: true
                    model: settingsDlg.shortcutDefinitions
                    Controls.ScrollBar.vertical: Controls.ScrollBar {
                        id: shortcutsScrollBar
                        policy: Controls.ScrollBar.AsNeeded
                    }

                    delegate: Controls.ItemDelegate {
                        required property var modelData
                        readonly property bool isRecording: settingsDlg.recordingShortcutKey === modelData.key
                        readonly property string currentSeq: (settingsDlg.shortcutsCfg && settingsDlg.shortcutsCfg[modelData.key])
                            ? settingsDlg.shortcutsCfg[modelData.key]
                            : ""
                        width: Math.max(
                            200,
                            shortcutsListView.width - (shortcutsScrollBar.visible
                                ? Math.max(14, Math.ceil(shortcutsScrollBar.width)) + 2
                                : 0)
                        )
                        hoverEnabled: false

                        contentItem: RowLayout {
                            spacing: Kirigami.Units.smallSpacing

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 1
                                Controls.Label {
                                    text: modelData.label
                                    font.bold: true
                                }
                                Controls.Label {
                                    text: modelData.desc
                                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                    opacity: 0.7
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                            }

                            Controls.Button {
                                text: isRecording
                                      ? "Press keys… (Esc)"
                                      : (currentSeq.length > 0 ? currentSeq : "Not set")
                                highlighted: isRecording
                                Layout.preferredWidth: 160
                                font.family: isRecording ? Kirigami.Theme.defaultFont.family : "Monospace"
                                onClicked: {
                                    if (isRecording) {
                                        settingsDlg.recordingShortcutKey = ""
                                    } else {
                                        settingsDlg.shortcutNoticeText = ""
                                        settingsDlg.recordingShortcutKey = modelData.key
                                        shortcutKeyCatcher.forceActiveFocus()
                                    }
                                }
                            }

                            Controls.ToolButton {
                                icon.name: "edit-clear"
                                enabled: currentSeq.length > 0
                                Controls.ToolTip.visible: hovered
                                Controls.ToolTip.text: "Clear shortcut"
                                onClicked: settingsDlg.assignShortcut(modelData.key, "")
                            }
                        }
                    }
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            Item { Layout.fillWidth: true }
            Controls.Button {
                text: "Close"
                onClicked: settingsDlg.close()
            }
        }
    }

    Controls.Dialog {
        id: lowDiskWarningDialog
        title: "Low Disk Space Warning"
        modal: true
        anchors.centerIn: parent
        width: Math.min(500, settingsDlg.width - 40)

        contentItem: ColumnLayout {
            width: lowDiskWarningDialog.availableWidth
            spacing: Kirigami.Units.largeSpacing

            RowLayout {
                Layout.fillWidth: true
                spacing: Kirigami.Units.largeSpacing

                Kirigami.Icon {
                    source: "dialog-warning"
                    Layout.preferredWidth: 36
                    Layout.preferredHeight: 36
                    Layout.alignment: Qt.AlignTop
                }

                Controls.Label {
                    Layout.fillWidth: true
                    wrapMode: Text.Wrap
                    text: (settingsDlg.cacheDiskCheck && settingsDlg.cacheDiskCheck.warning_message)
                          ? settingsDlg.cacheDiskCheck.warning_message
                          : "The selected cache size would leave less than 10% free space on the filesystem."
                }
            }

            Controls.Label {
                Layout.fillWidth: true
                wrapMode: Text.Wrap
                opacity: 0.78
                font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                text: "Keeping at least 10% of the filesystem free helps prevent performance degradation and system instability. Are you sure you want to apply this limit?"
            }
        }

        footer: Item {
            implicitWidth: lowDiskBtnRow.implicitWidth + Kirigami.Units.largeSpacing * 2
            implicitHeight: lowDiskBtnRow.implicitHeight + Kirigami.Units.largeSpacing * 2

            RowLayout {
                id: lowDiskBtnRow
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing
                spacing: Kirigami.Units.smallSpacing
                Item { Layout.fillWidth: true }
                Controls.Button {
                    text: "Cancel"
                    highlighted: true
                    onClicked: lowDiskWarningDialog.close()
                }
                Controls.Button {
                    text: "Apply Anyway"
                    icon.name: "dialog-warning"
                    onClicked: {
                        lowDiskWarningDialog.close()
                        controller.applyCacheMaxMb(settingsDlg.pendingCacheApplyMb)
                        settingsDlg.refreshCacheDiskCheck(settingsDlg.pendingCacheApplyMb)
                    }
                }
            }
        }
    }
}
