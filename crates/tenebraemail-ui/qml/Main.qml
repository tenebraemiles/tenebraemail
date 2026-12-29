import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami
import org.tenebraemail.app

Kirigami.ApplicationWindow {
    id: root
    title: "TenebraeMail"
    width: 1280
    height: 820
    minimumWidth: 820
    minimumHeight: 560
    visible: true

    palette.window: (!root.activeTheme || root.activeTheme.follow_system) ? Kirigami.Theme.backgroundColor : root.activeTheme.window_bg
    palette.windowText: (!root.activeTheme || root.activeTheme.follow_system) ? Kirigami.Theme.textColor : root.activeTheme.text
    palette.base: (!root.activeTheme || root.activeTheme.follow_system) ? Kirigami.Theme.backgroundColor : root.activeTheme.view_bg
    palette.alternateBase: (!root.activeTheme || root.activeTheme.follow_system) ? Kirigami.Theme.alternateBackgroundColor : root.activeTheme.alternate_bg
    palette.text: (!root.activeTheme || root.activeTheme.follow_system) ? Kirigami.Theme.textColor : root.activeTheme.text
    palette.button: (!root.activeTheme || root.activeTheme.follow_system) ? Kirigami.Theme.alternateBackgroundColor : root.activeTheme.alternate_bg
    palette.buttonText: (!root.activeTheme || root.activeTheme.follow_system) ? Kirigami.Theme.textColor : root.activeTheme.text
    palette.highlight: (!root.activeTheme || root.activeTheme.follow_system) ? Kirigami.Theme.highlightColor : root.activeTheme.accent
    palette.highlightedText: (!root.activeTheme || root.activeTheme.follow_system) ? Kirigami.Theme.highlightedTextColor : root.activeTheme.accent_text
    palette.placeholderText: (!root.activeTheme || root.activeTheme.follow_system) ? Kirigami.Theme.disabledTextColor : root.activeTheme.muted_text

    property var accountsList: safeParse(mailController.accountsJson, [])
    property var foldersList: safeParse(mailController.foldersJson, [])
    property var messagesList: safeParse(mailController.messagesJson, [])
    property var draftsList: safeParse(mailController.draftsJson, [])
    property var currentMessage: safeParse(mailController.currentMessageJson, null)
    property var themesList: safeParse(mailController.themesJson, [])
    property var oauthProvidersList: safeParse(mailController.oauthProvidersJson, [])
    property var activeTheme: safeParse(mailController.activeThemeJson, {
        id: "system",
        name: "System",
        follow_system: true,
        is_dark: false,
        window_bg: "#eff0f1",
        view_bg: "#fcfcfc",
        alternate_bg: "#f2f3f5",
        sidebar_bg: "#e7e9ec",
        text: "#232629",
        muted_text: "#6c737a",
        accent: "#3daee9",
        accent_text: "#ffffff",
        border: "#cfd4d9",
        positive: "#27ae60",
        warning: "#f67400",
        negative: "#da4453"
    })
    property var appearanceCfg: safeParse(mailController.appearanceJson, {
        theme_id: "system",
        custom_accent_color: null,
        layout_mode: "classic_three_column",
        message_density: "comfortable",
        show_avatars: true,
        show_snippets: true,
        sidebar_visible: true,
        reader_background: "theme",
        run_in_background: false,
        background_sync_interval_mins: 5
    })
    property bool compactShowingReader: false
    property bool explicitQuit: false
    property var collapsedFolders: ({})

    property int inboxUnreadCount: {
        for (var i = 0; i < foldersList.length; i++) {
            if (foldersList[i].role === "inbox") {
                return foldersList[i].unread_count || 0
            }
        }
        return 0
    }

    property string currentAccountEmail: {
        for (var i = 0; i < accountsList.length; i++) {
            if (accountsList[i].id === mailController.selectedAccountId) {
                return (accountsList[i].email || "").toLowerCase()
            }
        }
        return ""
    }

    property string currentFolderRole: {
        for (var i = 0; i < foldersList.length; i++) {
            if (foldersList[i].id === mailController.selectedFolderId) {
                return foldersList[i].role || ""
            }
        }
        return ""
    }

    function showAndFocusMainWindow() {
        if (root.visibility === Window.Minimized) {
            root.showNormal()
        } else if (!root.visible) {
            root.show()
        }
        root.raise()
        root.requestActivate()
    }

    function quitCompletely() {
        root.explicitQuit = true
        saveStateTimer.stop()
        persistWindowStateNow()
        if (typeof tenebraeTray !== "undefined" && tenebraeTray) {
            tenebraeTray.quitApplication()
        } else {
            Qt.quit()
        }
    }

    // Persisted window & splitter state
    property bool stateRestored: false
    property int savedNormalWidth: 1280
    property int savedNormalHeight: 820
    property int savedNormalX: -1
    property int savedNormalY: -1
    property int savedSidebarWidth: 252
    property bool savedSidebarOpen: true
    property int savedListWidth: 360
    property int savedListHeight: 280
    property int savedComposerWidth: 920
    property int savedComposerHeight: 700
    property int savedTableCorrespWidth: 280
    property int savedTableDateWidth: 132
    property int savedTableSizeWidth: 72

    function applySavedWindowState(ws) {
        if (!ws || stateRestored) return
        if (ws.width && ws.width >= 820) {
            savedNormalWidth = ws.width
            root.width = ws.width
        }
        if (ws.height && ws.height >= 560) {
            savedNormalHeight = ws.height
            root.height = ws.height
        }
        if (ws.x !== null && ws.x !== undefined) {
            savedNormalX = ws.x
            root.x = ws.x
        }
        if (ws.y !== null && ws.y !== undefined) {
            savedNormalY = ws.y
            root.y = ws.y
        }
        if (ws.sidebar_width && ws.sidebar_width >= 180) {
            savedSidebarWidth = ws.sidebar_width
        }
        if (ws.sidebar_open !== undefined) {
            savedSidebarOpen = !!ws.sidebar_open
        }
        if (ws.message_list_width && ws.message_list_width >= 220) {
            savedListWidth = ws.message_list_width
        }
        if (ws.message_list_height && ws.message_list_height >= 140) {
            savedListHeight = ws.message_list_height
        }
        if (ws.composer_width && ws.composer_width >= 680) {
            savedComposerWidth = ws.composer_width
        }
        if (ws.composer_height && ws.composer_height >= 480) {
            savedComposerHeight = ws.composer_height
        }
        if (ws.table_correspondents_width && ws.table_correspondents_width >= 120) {
            savedTableCorrespWidth = ws.table_correspondents_width
        }
        if (ws.table_date_width && ws.table_date_width >= 80) {
            savedTableDateWidth = ws.table_date_width
        }
        if (ws.table_size_width && ws.table_size_width >= 52) {
            savedTableSizeWidth = ws.table_size_width
        }
        if (ws.collapsed_folders && ws.collapsed_folders.length > 0) {
            var map = {}
            for (var i = 0; i < ws.collapsed_folders.length; i++) {
                map[ws.collapsed_folders[i]] = true
            }
            collapsedFolders = map
        }
        if (ws.maximized === true) {
            root.visibility = Window.Maximized
        }
        stateRestored = true
    }

    function scheduleStateSave() {
        if (!stateRestored) return
        saveStateTimer.restart()
    }

    function persistWindowStateNow() {
        if (!stateRestored) return
        var isMax = (root.visibility === Window.Maximized || root.visibility === Window.FullScreen)
        var collapsedArr = Object.keys(collapsedFolders)
        var payload = {
            width: Math.round(savedNormalWidth),
            height: Math.round(savedNormalHeight),
            x: savedNormalX >= 0 ? Math.round(savedNormalX) : null,
            y: savedNormalY >= 0 ? Math.round(savedNormalY) : null,
            maximized: isMax,
            sidebar_open: savedSidebarOpen,
            sidebar_width: Math.round(savedSidebarWidth),
            message_list_width: Math.round(savedListWidth),
            message_list_height: Math.round(savedListHeight),
            last_account_id: mailController.selectedAccountId.length > 0 ? mailController.selectedAccountId : null,
            last_folder_id: mailController.selectedFolderId.length > 0 ? mailController.selectedFolderId : null,
            collapsed_folders: collapsedArr,
            composer_width: Math.round(savedComposerWidth),
            composer_height: Math.round(savedComposerHeight),
            table_correspondents_width: Math.round(savedTableCorrespWidth),
            table_date_width: Math.round(savedTableDateWidth),
            table_size_width: Math.round(savedTableSizeWidth)
        }
        mailController.saveWindowStateJson(JSON.stringify(payload))
    }

    Timer {
        id: saveStateTimer
        interval: 450
        repeat: false
        onTriggered: root.persistWindowStateNow()
    }

    onWidthChanged: {
        if (stateRestored && visibility === Window.Windowed) {
            savedNormalWidth = width
            scheduleStateSave()
        }
    }
    onHeightChanged: {
        if (stateRestored && visibility === Window.Windowed) {
            savedNormalHeight = height
            scheduleStateSave()
        }
    }
    onXChanged: {
        if (stateRestored && visibility === Window.Windowed) {
            savedNormalX = x
            scheduleStateSave()
        }
    }
    onYChanged: {
        if (stateRestored && visibility === Window.Windowed) {
            savedNormalY = y
            scheduleStateSave()
        }
    }
    onVisibilityChanged: {
        if (stateRestored) {
            scheduleStateSave()
        }
    }
    onClosing: function(close) {
        saveStateTimer.stop()
        persistWindowStateNow()
        if (root.appearanceCfg && root.appearanceCfg.run_in_background && !root.explicitQuit) {
            close.accepted = false
            root.hide()
        }
    }

    // Bind native KDE KStatusNotifierItem / QSystemTrayIcon to "Keep running in background" setting
    Binding {
        target: (typeof tenebraeTray !== "undefined") ? tenebraeTray : null
        property: "enabled"
        value: !!(root.appearanceCfg && root.appearanceCfg.run_in_background)
        when: typeof tenebraeTray !== "undefined" && tenebraeTray !== null
    }

    Binding {
        target: (typeof tenebraeTray !== "undefined") ? tenebraeTray : null
        property: "unreadCount"
        value: root.inboxUnreadCount
        when: typeof tenebraeTray !== "undefined" && tenebraeTray !== null
    }

    Connections {
        target: (typeof tenebraeTray !== "undefined") ? tenebraeTray : null
        ignoreUnknownSignals: true
        function onToggleWindowRequested() {
            if (root.visible && root.visibility !== Window.Minimized) {
                root.hide()
            } else {
                root.showAndFocusMainWindow()
            }
        }
        function onSyncRequested() {
            mailController.syncCurrentAccount()
        }
        function onComposeRequested() {
            root.showAndFocusMainWindow()
            mailController.prepareCompose("new", mailController.selectedAccountId, "")
        }
        function onQuitRequested() {
            root.quitCompletely()
        }
    }

    // Per-account automatic mail check scheduler (runs both in foreground and background)
    property var accountLastCheckMs: ({})

    Timer {
        id: accountCheckTimer
        running: !mailController.vaultLocked && root.accountsList.length > 0
        repeat: true
        interval: 30000
        onTriggered: {
            if (mailController.isSyncing) return
            var now = Date.now()
            var map = Object.assign({}, root.accountLastCheckMs)
            for (var i = 0; i < root.accountsList.length; i++) {
                var acc = root.accountsList[i]
                if (!acc || acc.enabled === false) continue
                var intervalSecs = (acc.check_interval_secs !== undefined && acc.check_interval_secs !== null)
                                   ? Number(acc.check_interval_secs)
                                   : 300
                if (intervalSecs <= 0) continue
                var last = map[acc.id]
                if (last === undefined) {
                    // Initialize baseline on first tick after startup sync
                    map[acc.id] = now
                    continue
                }
                if ((now - last) >= intervalSecs * 1000) {
                    map[acc.id] = now
                    root.accountLastCheckMs = map
                    mailController.syncAccountById(acc.id, true)
                    return
                }
            }
            root.accountLastCheckMs = map
        }
    }

    function isFolderCollapsed(fullPath) {
        return !!collapsedFolders[fullPath]
    }

    function toggleFolderCollapse(fullPath) {
        var next = Object.assign({}, collapsedFolders)
        if (next[fullPath]) {
            delete next[fullPath]
        } else {
            next[fullPath] = true
        }
        collapsedFolders = next
        scheduleStateSave()
    }

    function isFolderHiddenByCollapse(folder) {
        if (!folder || !folder.parent_path) return false
        var parts = folder.parent_path.split("/")
        var prefix = ""
        for (var i = 0; i < parts.length; i++) {
            prefix = prefix.length === 0 ? parts[i] : (prefix + "/" + parts[i])
            if (collapsedFolders[prefix]) return true
        }
        return false
    }

    property var systemFoldersList: {
        var out = []
        for (var i = 0; i < foldersList.length; i++) {
            if (foldersList[i].role !== "custom" && foldersList[i].depth === 0) {
                out.push(foldersList[i])
            }
        }
        return out
    }

    property var customFoldersList: {
        var out = []
        for (var i = 0; i < foldersList.length; i++) {
            if (foldersList[i].role === "custom" || foldersList[i].depth > 0) {
                out.push(foldersList[i])
            }
        }
        return out
    }

    // Apply custom Kirigami theme colors when not following KDE/OS system theme
    Kirigami.Theme.inherit: !activeTheme || activeTheme.follow_system
    Kirigami.Theme.backgroundColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.window_bg
    Kirigami.Theme.alternateBackgroundColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.alternate_bg
    Kirigami.Theme.textColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.text
    Kirigami.Theme.disabledTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.muted_text
    Kirigami.Theme.highlightColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.accent
    Kirigami.Theme.highlightedTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.accent_text
    Kirigami.Theme.positiveTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.positive
    Kirigami.Theme.neutralTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.warning
    Kirigami.Theme.negativeTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.negative

    function safeParse(str, fallback) {
        if (!str || str.length === 0) return fallback
        try {
            return JSON.parse(str)
        } catch (e) {
            return fallback
        }
    }

    function formatBytes(bytes) {
        if (bytes < 1024) return bytes + " B"
        if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + " KiB"
        return (bytes / (1024 * 1024)).toFixed(1) + " MiB"
    }

    function folderIcon(role, hasChildren, isExpanded) {
        switch (role) {
        case "inbox": return "mail-folder-inbox"
        case "starred": return "starred-symbolic"
        case "important": return "emblem-important-symbolic"
        case "sent": return "mail-folder-sent"
        case "drafts": return "document-edit"
        case "trash": return "user-trash"
        case "junk": return "mail-mark-junk"
        case "archive": return "folder-tar"
        default:
            if (hasChildren) return isExpanded ? "folder-open" : "folder"
            return "folder-mail"
        }
    }

    MailController {
        id: mailController

        onSelectedAccountIdChanged: root.scheduleStateSave()
        onSelectedFolderIdChanged: root.scheduleStateSave()
        onWindowStateJsonChanged: {
            if (!root.stateRestored) {
                root.applySavedWindowState(root.safeParse(windowStateJson, null))
            }
        }
        onAppearanceJsonChanged: {
            if (root.appearanceCfg.layout_mode !== "compact_two_pane") {
                root.compactShowingReader = false
            }
        }

        onToastMessage: function(message, isError) {
            root.showPassiveNotification(message, isError ? 5000 : 3000)
        }

        onComposeReady: function(draftJson) {
            var draft = root.safeParse(draftJson, null)
            if (draft) {
                composerWindow.openDraft(draft)
            }
        }

        onMessageSentOk: function(_msgId) {
            composerWindow.close()
        }

        onAutodiscoverResult: function(providerJson) {
            accountDialog.applyAutodiscover(root.safeParse(providerJson, null))
        }

        onConnectionTestResult: function(success, details) {
            accountDialog.showTestResult(success, details)
        }

        onWebAuthStarted: function(authorizeUrl) {
            accountDialog.onWebAuthBrowserOpened(authorizeUrl)
        }

        onWebAuthCompleted: function(success, tokenBundleJson, message) {
            accountDialog.onWebAuthFinished(success, tokenBundleJson, message)
        }
    }

    Component.onCompleted: {
        mailController.initialize()
        if (!root.stateRestored) {
            root.applySavedWindowState(root.safeParse(mailController.windowStateJson, null))
        }
        if (mailController.vaultLocked) {
            vaultDialog.open()
        }
    }

    Connections {
        target: mailController
        function onVaultLockedChanged() {
            if (mailController.vaultLocked) {
                vaultDialog.open()
            } else {
                vaultDialog.close()
            }
        }
    }

    Shortcut {
        sequences: [StandardKey.New]
        onActivated: mailController.prepareCompose("new", mailController.selectedAccountId, "")
    }

    Shortcut {
        sequence: "F5"
        onActivated: mailController.syncCurrentAccount()
    }

    Shortcut {
        sequences: [StandardKey.Quit]
        onActivated: root.quitCompletely()
    }

    globalDrawer: Kirigami.OverlayDrawer {
        id: sidebarDrawer
        edge: Qt.LeftEdge
        modal: root.width < Kirigami.Units.gridUnit * 48
        drawerOpen: !modal && root.savedSidebarOpen
        width: root.savedSidebarWidth
        leftPadding: 0
        rightPadding: 0
        topPadding: 0
        bottomPadding: 0

        Kirigami.Theme.inherit: !root.activeTheme || root.activeTheme.follow_system
        Kirigami.Theme.backgroundColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.sidebar_bg
        Kirigami.Theme.alternateBackgroundColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.alternate_bg
        Kirigami.Theme.textColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.text
        Kirigami.Theme.disabledTextColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.muted_text
        Kirigami.Theme.highlightColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.accent
        Kirigami.Theme.highlightedTextColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.accent_text

        background: Rectangle {
            color: (!root.activeTheme || root.activeTheme.follow_system)
                   ? Kirigami.Theme.backgroundColor
                   : root.activeTheme.sidebar_bg

            // Crisp straight-line resize handle on the right edge of the sidebar
            Item {
                id: sidebarResizer
                anchors.top: parent.top
                anchors.bottom: parent.bottom
                anchors.right: parent.right
                width: 5
                z: 10

                Rectangle {
                    anchors.top: parent.top
                    anchors.bottom: parent.bottom
                    anchors.right: parent.right
                    width: (sidebarDragArea.containsMouse || sidebarDragArea.pressed) ? 2 : 1
                    color: (sidebarDragArea.containsMouse || sidebarDragArea.pressed)
                           ? Kirigami.Theme.highlightColor
                           : ((root.activeTheme && !root.activeTheme.follow_system)
                              ? root.activeTheme.border
                              : Kirigami.Theme.disabledTextColor)
                    opacity: (sidebarDragArea.containsMouse || sidebarDragArea.pressed) ? 0.95 : 0.45
                }

                MouseArea {
                    id: sidebarDragArea
                    anchors.fill: parent
                    hoverEnabled: true
                    cursorShape: Qt.SplitHCursor
                    property real startGlobalX: 0
                    property int startWidth: 252
                    onPressed: function(mouse) {
                        startGlobalX = mapToGlobal(mouse.x, mouse.y).x
                        startWidth = root.savedSidebarWidth
                    }
                    onPositionChanged: function(mouse) {
                        if (!pressed) return
                        var curX = mapToGlobal(mouse.x, mouse.y).x
                        var nextW = Math.round(Math.max(180, Math.min(520, startWidth + (curX - startGlobalX))))
                        if (nextW !== root.savedSidebarWidth) {
                            root.savedSidebarWidth = nextW
                            root.scheduleStateSave()
                        }
                    }
                }
            }
        }

        contentItem: ColumnLayout {
            spacing: 0

            Kirigami.Theme.inherit: !root.activeTheme || root.activeTheme.follow_system
            Kirigami.Theme.backgroundColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.sidebar_bg
            Kirigami.Theme.alternateBackgroundColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.alternate_bg
            Kirigami.Theme.textColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.text
            Kirigami.Theme.disabledTextColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.muted_text
            Kirigami.Theme.highlightColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.accent
            Kirigami.Theme.highlightedTextColor: (!root.activeTheme || root.activeTheme.follow_system) ? undefined : root.activeTheme.accent_text

            // Header & Account switcher
            ColumnLayout {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing * 2
                spacing: Kirigami.Units.smallSpacing

                RowLayout {
                    Layout.fillWidth: true
                    Image {
                        source: "qrc:/icons/tenebraemail.svg"
                        sourceSize.width: 64
                        sourceSize.height: 64
                        smooth: true
                        mipmap: true
                        fillMode: Image.PreserveAspectFit
                        Layout.preferredWidth: Kirigami.Units.iconSizes.medium
                        Layout.preferredHeight: Kirigami.Units.iconSizes.medium
                    }
                    Kirigami.Heading {
                        text: "TenebraeMail"
                        level: 3
                        Layout.fillWidth: true
                    }
                    Controls.ToolButton {
                        icon.name: "view-split-left-right"
                        Controls.ToolTip.text: "Switch Layout & Theme"
                        Controls.ToolTip.visible: hovered
                        onClicked: quickViewMenu.open()

                        Controls.Menu {
                            id: quickViewMenu
                            Controls.MenuItem {
                                text: "Layout: Classic 3-Column"
                                checkable: true
                                checked: root.appearanceCfg.layout_mode === "classic_three_column"
                                onTriggered: mailController.applyLayoutMode("classic_three_column")
                            }
                            Controls.MenuItem {
                                text: "Layout: Horizontal Split (Top/Bottom)"
                                checkable: true
                                checked: root.appearanceCfg.layout_mode === "horizontal_split"
                                onTriggered: mailController.applyLayoutMode("horizontal_split")
                            }
                            Controls.MenuItem {
                                text: "Layout: Compact Two-Pane"
                                checkable: true
                                checked: root.appearanceCfg.layout_mode === "compact_two_pane"
                                onTriggered: mailController.applyLayoutMode("compact_two_pane")
                            }
                            Controls.MenuSeparator {}
                            Controls.Menu {
                                title: "Quick Theme"
                                Repeater {
                                    model: root.themesList.slice(0, 10)
                                    delegate: Controls.MenuItem {
                                        required property var modelData
                                        text: modelData.name
                                        checkable: true
                                        checked: root.appearanceCfg.theme_id === modelData.id
                                        onTriggered: mailController.applyTheme(modelData.id)
                                    }
                                }
                            }
                            Controls.MenuSeparator {}
                            Controls.MenuItem {
                                text: "All Themes & Layout Options…"
                                icon.name: "preferences-desktop-theme"
                                onTriggered: settingsDialog.openSettings(0)
                            }
                            Controls.MenuItem {
                                text: "Quit TenebraeMail"
                                icon.name: "application-exit"
                                onTriggered: root.quitCompletely()
                            }
                        }
                    }
                    Controls.ToolButton {
                        icon.name: "configure"
                        Controls.ToolTip.text: "Settings, Themes & Encrypted Cache"
                        Controls.ToolTip.visible: hovered
                        onClicked: settingsDialog.openSettings(0)
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: Kirigami.Units.smallSpacing

                    Controls.Button {
                        text: mailController.isSyncing ? "Checking…" : "Get Messages"
                        icon.name: "mail-receive"
                        enabled: !mailController.isSyncing
                        Layout.fillWidth: true
                        Controls.ToolTip.text: "Check for new messages (F5)"
                        Controls.ToolTip.visible: hovered
                        onClicked: {
                            var map = Object.assign({}, root.accountLastCheckMs)
                            map[mailController.selectedAccountId] = Date.now()
                            root.accountLastCheckMs = map
                            mailController.syncCurrentAccount()
                        }
                    }

                    Controls.Button {
                        text: "New Message"
                        icon.name: "mail-message-new"
                        highlighted: true
                        Layout.fillWidth: true
                        Controls.ToolTip.text: "Compose a new email (Ctrl+N)"
                        Controls.ToolTip.visible: hovered
                        onClicked: mailController.prepareCompose("new", mailController.selectedAccountId, "")
                    }
                }

                // Account Picker
                RowLayout {
                    Layout.fillWidth: true
                    Controls.ComboBox {
                        id: accountCombo
                        Layout.fillWidth: true
                        model: {
                            var items = []
                            for (var i = 0; i < root.accountsList.length; i++) {
                                var acc = root.accountsList[i]
                                var dname = (acc.display_name || "").trim()
                                items.push({
                                    id: acc.id,
                                    label: dname.length > 0 ? dname : (acc.email || ""),
                                    email: acc.email || ""
                                })
                            }
                            if (items.length === 0) {
                                items.push({ id: "local", label: "Local Welcome Mailbox", email: "" })
                            }
                            return items
                        }
                        textRole: "label"
                        Controls.ToolTip.visible: hovered && currentIndex >= 0 && currentIndex < model.length && model[currentIndex].email.length > 0
                        Controls.ToolTip.text: (currentIndex >= 0 && currentIndex < model.length) ? model[currentIndex].email : ""
                        currentIndex: {
                            for (var i = 0; i < model.length; i++) {
                                if (model[i].id === mailController.selectedAccountId) return i
                            }
                            return 0
                        }
                        onActivated: function(idx) {
                            if (idx >= 0 && idx < model.length) {
                                root.compactShowingReader = false
                                mailController.selectAccount(model[idx].id)
                            }
                        }
                    }
                    Controls.ToolButton {
                        icon.name: "document-edit"
                        enabled: {
                            for (var i = 0; i < root.accountsList.length; i++) {
                                if (root.accountsList[i].id === mailController.selectedAccountId) return true
                            }
                            return false
                        }
                        Controls.ToolTip.text: "Edit Current Account"
                        Controls.ToolTip.visible: hovered
                        onClicked: {
                            for (var i = 0; i < root.accountsList.length; i++) {
                                if (root.accountsList[i].id === mailController.selectedAccountId) {
                                    accountDialog.openEdit(root.accountsList[i])
                                    return
                                }
                            }
                        }
                    }
                    Controls.ToolButton {
                        icon.name: "list-add"
                        Controls.ToolTip.text: "Add Mail Account (Web OAuth2 / IMAP / POP3 / JMAP)"
                        Controls.ToolTip.visible: hovered
                        onClicked: accountDialog.openNew()
                    }
                }
            }

            Kirigami.Separator { Layout.fillWidth: true }

            // Folders List
            Controls.ScrollView {
                id: folderScrollView
                Layout.fillWidth: true
                Layout.fillHeight: true
                contentWidth: availableWidth
                Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

                ColumnLayout {
                    width: Math.max(120, Math.min(folderScrollView.availableWidth, folderScrollView.width - 18))
                    spacing: 2

                    Controls.Label {
                        text: "MAILBOX"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        font.bold: true
                        opacity: 0.6
                        Layout.leftMargin: Kirigami.Units.largeSpacing
                        Layout.topMargin: Kirigami.Units.smallSpacing
                    }

                    // Primary System Folders (Inbox, Starred, Important, Drafts, Sent, All Mail/Archive, Spam, Trash)
                    Repeater {
                        model: root.systemFoldersList
                        delegate: Controls.ItemDelegate {
                            required property var modelData
                            Layout.fillWidth: true
                            highlighted: modelData.id === mailController.selectedFolderId
                            Controls.ToolTip.text: modelData.full_path || modelData.name
                            Controls.ToolTip.visible: hovered
                            Controls.ToolTip.delay: 600
                            onClicked: {
                                root.compactShowingReader = false
                                mailController.selectFolder(modelData.id)
                            }

                            contentItem: RowLayout {
                                spacing: Kirigami.Units.smallSpacing
                                Kirigami.Icon {
                                    source: root.folderIcon(modelData.role, false, false)
                                    Layout.preferredWidth: Kirigami.Units.iconSizes.small
                                    Layout.preferredHeight: Kirigami.Units.iconSizes.small
                                }
                                Controls.Label {
                                    text: modelData.name
                                    font.bold: modelData.unread_count > 0
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                                Rectangle {
                                    visible: modelData.unread_count > 0
                                    color: Kirigami.Theme.highlightColor
                                    radius: height / 2
                                    implicitWidth: Math.max(sysUnreadText.implicitWidth + 10, 20)
                                    implicitHeight: 18
                                    Controls.Label {
                                        id: sysUnreadText
                                        anchors.centerIn: parent
                                        text: modelData.unread_count
                                        color: Kirigami.Theme.highlightedTextColor
                                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                        font.bold: true
                                    }
                                }
                            }
                        }
                    }

                    // Hierarchical Labels & Nested Subfolders
                    Kirigami.Separator {
                        visible: root.customFoldersList.length > 0
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.smallSpacing
                    }

                    Controls.Label {
                        visible: root.customFoldersList.length > 0
                        text: "FOLDERS & LABELS"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        font.bold: true
                        opacity: 0.6
                        Layout.leftMargin: Kirigami.Units.largeSpacing
                        Layout.topMargin: Kirigami.Units.smallSpacing
                    }

                    Repeater {
                        model: root.customFoldersList
                        delegate: Controls.ItemDelegate {
                            required property var modelData
                            property bool isHidden: root.isFolderHiddenByCollapse(modelData)
                            property bool isExpanded: !root.isFolderCollapsed(modelData.full_path)

                            visible: !isHidden
                            Layout.fillWidth: true
                            Layout.preferredHeight: isHidden ? 0 : implicitHeight
                            leftPadding: Kirigami.Units.smallSpacing + (modelData.depth * 16)
                            highlighted: modelData.selectable && modelData.id === mailController.selectedFolderId
                            Controls.ToolTip.text: (modelData.full_path || modelData.name).replace(/\//g, " / ")
                            Controls.ToolTip.visible: hovered
                            Controls.ToolTip.delay: 500
                            onClicked: {
                                if (!modelData.selectable) {
                                    root.toggleFolderCollapse(modelData.full_path)
                                } else {
                                    root.compactShowingReader = false
                                    mailController.selectFolder(modelData.id)
                                }
                            }

                            contentItem: RowLayout {
                                spacing: 4

                                // Subtle hierarchy guide bar for nested subfolders
                                Rectangle {
                                    visible: modelData.depth > 0
                                    Layout.preferredWidth: 2
                                    Layout.preferredHeight: 16
                                    radius: 1
                                    color: Kirigami.Theme.disabledTextColor
                                    opacity: 0.4
                                }

                                // Expand / collapse chevron for parent folders with children
                                Controls.ToolButton {
                                    visible: modelData.has_children
                                    icon.name: isExpanded ? "go-down-symbolic" : "go-next-symbolic"
                                    implicitWidth: 20
                                    implicitHeight: 20
                                    padding: 0
                                    onClicked: root.toggleFolderCollapse(modelData.full_path)
                                }

                                Item {
                                    visible: !modelData.has_children
                                    Layout.preferredWidth: 14
                                    Layout.preferredHeight: 1
                                }

                                Kirigami.Icon {
                                    source: root.folderIcon(modelData.role, modelData.has_children, isExpanded)
                                    Layout.preferredWidth: Kirigami.Units.iconSizes.small
                                    Layout.preferredHeight: Kirigami.Units.iconSizes.small
                                    opacity: modelData.selectable ? 1.0 : 0.75
                                }

                                Controls.Label {
                                    text: modelData.name
                                    font.bold: modelData.unread_count > 0 || (modelData.has_children && modelData.depth === 0)
                                    font.italic: !modelData.selectable
                                    opacity: modelData.selectable ? 1.0 : 0.85
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }

                                Rectangle {
                                    visible: modelData.unread_count > 0
                                    color: Kirigami.Theme.highlightColor
                                    radius: height / 2
                                    implicitWidth: Math.max(customUnreadText.implicitWidth + 10, 20)
                                    implicitHeight: 18
                                    Controls.Label {
                                        id: customUnreadText
                                        anchors.centerIn: parent
                                        text: modelData.unread_count
                                        color: Kirigami.Theme.highlightedTextColor
                                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                        font.bold: true
                                    }
                                }
                            }
                        }
                    }

                    // Local Encrypted Drafts section
                    Kirigami.Separator {
                        visible: root.draftsList.length > 0
                        Layout.fillWidth: true
                        Layout.topMargin: Kirigami.Units.smallSpacing
                    }

                    Controls.Label {
                        visible: root.draftsList.length > 0
                        text: "SAVED DRAFTS (" + root.draftsList.length + ")"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        font.bold: true
                        opacity: 0.6
                        Layout.leftMargin: Kirigami.Units.largeSpacing
                        Layout.topMargin: Kirigami.Units.smallSpacing
                    }

                    Repeater {
                        model: root.draftsList
                        delegate: Controls.ItemDelegate {
                            required property var modelData
                            Layout.fillWidth: true
                            onClicked: composerWindow.openDraft(modelData)

                            contentItem: RowLayout {
                                spacing: Kirigami.Units.smallSpacing
                                Kirigami.Icon {
                                    source: "document-edit"
                                    Layout.preferredWidth: Kirigami.Units.iconSizes.small
                                    Layout.preferredHeight: Kirigami.Units.iconSizes.small
                                }
                                Controls.Label {
                                    text: modelData.subject && modelData.subject.length > 0
                                          ? modelData.subject
                                          : "(Untitled Draft)"
                                    elide: Text.ElideRight
                                    Layout.fillWidth: true
                                }
                                Controls.ToolButton {
                                    icon.name: "edit-delete"
                                    implicitWidth: 24
                                    implicitHeight: 24
                                    onClicked: mailController.deleteDraft(modelData.id)
                                }
                            }
                        }
                    }
                }
            }

            Kirigami.Separator { Layout.fillWidth: true }

            // Encrypted Local Cache Status Widget
            ColumnLayout {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing * 2
                spacing: 4

                RowLayout {
                    Layout.fillWidth: true
                    Kirigami.Icon {
                        source: "security-high"
                        Layout.preferredWidth: 16
                        Layout.preferredHeight: 16
                    }
                    Controls.Label {
                        text: "Encrypted Cache"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        font.bold: true
                        Layout.fillWidth: true
                    }
                    Controls.Label {
                        text: root.formatBytes(mailController.cacheUsedBytes) + " / " + mailController.cacheMaxMb + " MiB"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: 0.75
                    }
                }

                Controls.ProgressBar {
                    Layout.fillWidth: true
                    from: 0
                    to: Math.max(1, mailController.cacheMaxMb * 1024 * 1024)
                    value: mailController.cacheUsedBytes
                }

                Controls.Label {
                    text: mailController.statusMessage
                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                    opacity: 0.65
                    elide: Text.ElideRight
                    Layout.fillWidth: true
                }
            }
        }
    }

    pageStack.initialPage: Kirigami.Page {
        id: mainPage
        title: "Inbox"
        globalToolBarStyle: Kirigami.ApplicationHeaderStyle.None
        padding: 0

        property string layoutMode: root.appearanceCfg.layout_mode || "classic_three_column"

        // Mode 1 & 2: Classic 3-Column (Horizontal SplitView) or Horizontal Split (Vertical SplitView)
        Controls.SplitView {
            id: mainSplitView
            anchors.fill: parent
            visible: mainPage.layoutMode !== "compact_two_pane"
            orientation: mainPage.layoutMode === "horizontal_split" ? Qt.Vertical : Qt.Horizontal

            // Clean straight-line separator (replaces KDE's default three-dots handle)
            handle: Item {
                implicitWidth: mainSplitView.orientation === Qt.Horizontal ? 5 : parent.width
                implicitHeight: mainSplitView.orientation === Qt.Vertical ? 5 : parent.height

                HoverHandler {
                    cursorShape: mainSplitView.orientation === Qt.Horizontal
                                 ? Qt.SplitHCursor
                                 : Qt.SplitVCursor
                }

                Rectangle {
                    anchors.centerIn: parent
                    width: mainSplitView.orientation === Qt.Horizontal
                           ? (Controls.SplitHandle.hovered || Controls.SplitHandle.pressed ? 2 : 1)
                           : parent.width
                    height: mainSplitView.orientation === Qt.Vertical
                            ? (Controls.SplitHandle.hovered || Controls.SplitHandle.pressed ? 2 : 1)
                            : parent.height
                    color: (Controls.SplitHandle.hovered || Controls.SplitHandle.pressed)
                           ? Kirigami.Theme.highlightColor
                           : ((root.activeTheme && !root.activeTheme.follow_system)
                              ? root.activeTheme.border
                              : Kirigami.Theme.disabledTextColor)
                    opacity: (Controls.SplitHandle.hovered || Controls.SplitHandle.pressed) ? 0.95 : 0.45
                }
            }

            MessageListPane {
                id: splitListPane
                Controls.SplitView.preferredWidth: root.savedListWidth
                Controls.SplitView.minimumWidth: 220
                Controls.SplitView.maximumWidth: 960
                Controls.SplitView.preferredHeight: root.savedListHeight
                Controls.SplitView.minimumHeight: 140
                Controls.SplitView.maximumHeight: 960
                controller: mailController
                messages: root.messagesList
                appearanceCfg: root.appearanceCfg
                activeTheme: root.activeTheme
                sidebarOpen: sidebarDrawer.drawerOpen
                currentAccountEmail: root.currentAccountEmail
                currentFolderRole: root.currentFolderRole
                colCorrespWidth: root.savedTableCorrespWidth
                colDateWidth: root.savedTableDateWidth
                colSizeWidth: root.savedTableSizeWidth
                onColumnWidthsChanged: function(correspW, dateW, sizeW) {
                    root.savedTableCorrespWidth = correspW
                    root.savedTableDateWidth = dateW
                    root.savedTableSizeWidth = sizeW
                    root.scheduleStateSave()
                }
                onWidthChanged: {
                    if (root.stateRestored && mainSplitView.orientation === Qt.Horizontal && width >= 220) {
                        root.savedListWidth = Math.round(width)
                        root.scheduleStateSave()
                    }
                }
                onHeightChanged: {
                    if (root.stateRestored && mainSplitView.orientation === Qt.Vertical && height >= 140) {
                        root.savedListHeight = Math.round(height)
                        root.scheduleStateSave()
                    }
                }
                onToggleSidebarRequested: {
                    root.savedSidebarOpen = !sidebarDrawer.drawerOpen
                    sidebarDrawer.drawerOpen = root.savedSidebarOpen
                    root.scheduleStateSave()
                }
            }

            MessageViewerPane {
                id: splitViewerPane
                Controls.SplitView.fillWidth: true
                Controls.SplitView.fillHeight: true
                Controls.SplitView.minimumWidth: 320
                Controls.SplitView.minimumHeight: 200
                controller: mailController
                messageDetail: root.currentMessage
                activeTheme: root.activeTheme
                appearanceCfg: root.appearanceCfg
                compactMode: false
            }
        }

        // Mode 3: Compact Two-Pane (full-width list <-> full-width reader)
        Item {
            anchors.fill: parent
            visible: mainPage.layoutMode === "compact_two_pane"

            MessageListPane {
                anchors.fill: parent
                visible: !root.compactShowingReader
                controller: mailController
                messages: root.messagesList
                appearanceCfg: root.appearanceCfg
                activeTheme: root.activeTheme
                sidebarOpen: sidebarDrawer.drawerOpen
                currentAccountEmail: root.currentAccountEmail
                currentFolderRole: root.currentFolderRole
                colCorrespWidth: root.savedTableCorrespWidth
                colDateWidth: root.savedTableDateWidth
                colSizeWidth: root.savedTableSizeWidth
                onColumnWidthsChanged: function(correspW, dateW, sizeW) {
                    root.savedTableCorrespWidth = correspW
                    root.savedTableDateWidth = dateW
                    root.savedTableSizeWidth = sizeW
                    root.scheduleStateSave()
                }
                onToggleSidebarRequested: {
                    root.savedSidebarOpen = !sidebarDrawer.drawerOpen
                    sidebarDrawer.drawerOpen = root.savedSidebarOpen
                    root.scheduleStateSave()
                }
                onMessageActivated: root.compactShowingReader = true
            }

            MessageViewerPane {
                anchors.fill: parent
                visible: root.compactShowingReader
                controller: mailController
                messageDetail: root.currentMessage
                activeTheme: root.activeTheme
                appearanceCfg: root.appearanceCfg
                compactMode: true
                onBackRequested: root.compactShowingReader = false
            }
        }
    }

    ComposerDialog {
        id: composerWindow
        controller: mailController
        accounts: root.accountsList
        activeTheme: root.activeTheme
        width: root.savedComposerWidth
        height: root.savedComposerHeight
        onGeometryUpdated: function(w, h) {
            if (root.stateRestored && w >= 680 && h >= 480) {
                root.savedComposerWidth = Math.round(w)
                root.savedComposerHeight = Math.round(h)
                root.scheduleStateSave()
            }
        }
    }

    AccountDialog {
        id: accountDialog
        controller: mailController
        oauthProviders: root.oauthProvidersList
    }

    SettingsDialog {
        id: settingsDialog
        controller: mailController
        accounts: root.accountsList
        themes: root.themesList
        appearanceCfg: root.appearanceCfg
        onEditAccountRequested: function(acct) {
            settingsDialog.close()
            accountDialog.openEdit(acct)
        }
        onAddAccountRequested: {
            settingsDialog.close()
            accountDialog.openNew()
        }
    }

    VaultUnlockDialog {
        id: vaultDialog
        controller: mailController
    }
}
