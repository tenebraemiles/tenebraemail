import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Rectangle {
    id: pane
    required property var controller
    required property var messages
    property var appearanceCfg: ({ message_density: "comfortable", show_avatars: true, show_snippets: true })
    property var activeTheme: null
    property bool sidebarOpen: true
    property string currentAccountEmail: ""
    property string currentFolderRole: ""
    property int currentFolderTotalCount: 0

    signal messageActivated()
    signal toggleSidebarRequested()
    signal emptyTrashRequested()
    signal columnWidthsChanged(int correspWidth, int dateWidth, int sizeWidth)

    property string activeFilter: "all" // all, unread, starred, attachments
    property string sortKey: "date"     // date, subject, correspondents, size, attachments, starred, read
    property bool sortAsc: false

    property string density: (appearanceCfg && appearanceCfg.message_density) ? appearanceCfg.message_density : "comfortable"
    property string layoutMode: (appearanceCfg && appearanceCfg.layout_mode) ? appearanceCfg.layout_mode : "classic_three_column"
    property bool isCompactLayout: layoutMode === "compact_two_pane"
    // Traditional single-line table list for Horizontal Split and Compact Two-Pane modes
    property bool isTableMode: layoutMode === "horizontal_split" || layoutMode === "compact_two_pane"
    property bool showAvatars: appearanceCfg ? (appearanceCfg.show_avatars !== false) : true
    property bool showSnippets: appearanceCfg ? (appearanceCfg.show_snippets !== false) : true

    FontMetrics {
        id: normalFontMetrics
        font: Kirigami.Theme.defaultFont
    }

    FontMetrics {
        id: smallFontMetrics
        font.family: Kirigami.Theme.smallFont.family
        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
    }

    // Card mode uniform row sizing (Classic 3-Column: Sender + Subject only)
    property int vPad: density === "compact" ? 5 : (density === "relaxed" ? 12 : 8)
    property int rowSpacing: density === "compact" ? 2 : (density === "relaxed" ? 5 : 3)
    property int senderRowHeight: Math.max(Math.ceil(normalFontMetrics.height), 18)
    property int subjectRowHeight: Math.max(Math.ceil(normalFontMetrics.height), 22)
    property int cardRowHeight: (vPad * 2) + senderRowHeight + rowSpacing + subjectRowHeight

    // Traditional single-line table row sizing (Horizontal Split & Compact)
    property int tableRowHeight: density === "compact"
        ? Math.max(Math.ceil(normalFontMetrics.height) + 8, 26)
        : (density === "relaxed"
           ? Math.max(Math.ceil(normalFontMetrics.height) + 20, 38)
           : Math.max(Math.ceil(normalFontMetrics.height) + 14, 32))

    property int currentRowHeight: isTableMode ? tableRowHeight : cardRowHeight
    onCurrentRowHeightChanged: Qt.callLater(function() { listView.forceLayout() })

    // Shared column widths for Table Mode header + rows (resizable via header dividers)
    property int colReadWidth: 22
    property int colStarWidth: 24
    property int colAttachWidth: 22
    property int colCorrespWidth: 280
    property int colDateWidth: 132
    property int colSizeWidth: 72
    property int colDividerWidth: 9
    property bool showSizeColumn: pane.width >= 680

    // Reserve gutter for the vertical ScrollBar so it never overlaps text/buttons in any layout
    property int scrollBarReserve: listScrollBar.visible ? (Math.max(14, Math.ceil(listScrollBar.width)) + 2) : 0

    // Effective widths clamped to current pane width so Subject always retains >= 120px
    property int tableSpacing: 4
    property int fixedLeftWidth: colReadWidth + colStarWidth + colAttachWidth + colDividerWidth + 20 + scrollBarReserve + (tableSpacing * 10)
    property int effectiveSizeWidth: showSizeColumn ? Math.max(52, Math.min(180, colSizeWidth)) : 0
    property int effectiveDateWidth: Math.max(80, Math.min(280, colDateWidth))
    property int maxCorrespWidth: Math.max(
        120,
        Math.min(
            720,
            Math.floor(pane.width - fixedLeftWidth - effectiveDateWidth - (showSizeColumn ? (effectiveSizeWidth + colDividerWidth + tableSpacing * 2) : 0) - colDividerWidth * 2 - 120)
        )
    )
    property int effectiveCorrespWidth: Math.max(120, Math.min(maxCorrespWidth, colCorrespWidth))

    function clampInt(v, lo, hi) {
        return Math.max(lo, Math.min(hi, Math.round(v)))
    }

    function commitColumnWidths(newCorresp, newDate, newSize) {
        var c = clampInt(newCorresp, 120, 720)
        var d = clampInt(newDate, 80, 280)
        var s = clampInt(newSize, 52, 180)
        pane.columnWidthsChanged(c, d, s)
    }

    property color borderTint: (activeTheme && !activeTheme.follow_system)
        ? activeTheme.border
        : Kirigami.Theme.disabledTextColor
    property color headerBg: (activeTheme && !activeTheme.follow_system)
        ? activeTheme.alternate_bg
        : Kirigami.Theme.alternateBackgroundColor

    color: (activeTheme && !activeTheme.follow_system) ? activeTheme.view_bg : Kirigami.Theme.backgroundColor

    Kirigami.Theme.inherit: !activeTheme || activeTheme.follow_system
    Kirigami.Theme.backgroundColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.view_bg
    Kirigami.Theme.alternateBackgroundColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.alternate_bg
    Kirigami.Theme.textColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.text
    Kirigami.Theme.disabledTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.muted_text
    Kirigami.Theme.highlightColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.accent
    Kirigami.Theme.highlightedTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.accent_text

    function singleLineText(str) {
        if (!str) return ""
        return String(str)
            .replace(/[\u0000-\u001F\u007F-\u009F\u00AD\u200B-\u200F\u2028\u2029\uFEFF]+/g, " ")
            .replace(/\s+/g, " ")
            .trim()
    }

    function displaySubject(str) {
        var cleaned = singleLineText(str)
        return cleaned.length > 0 ? cleaned : "(No Subject)"
    }

    function isNoSubject(str) {
        var cleaned = singleLineText(str)
        return cleaned.length === 0 || cleaned.toLowerCase() === "(no subject)"
    }

    function focusSearchField() {
        searchField.forceActiveFocus()
        searchField.selectAll()
    }

    function selectRelativeMessage(delta) {
        var list = filteredMessages
        if (!list || list.length === 0) return
        var curIdx = -1
        for (var i = 0; i < list.length; i++) {
            if (list[i].id === controller.selectedMessageId) {
                curIdx = i
                break
            }
        }
        var nextIdx = curIdx < 0 ? (delta > 0 ? 0 : list.length - 1) : (curIdx + delta)
        nextIdx = Math.max(0, Math.min(list.length - 1, nextIdx))
        listView.positionViewAtIndex(nextIdx, ListView.Contain)
        controller.selectMessage(list[nextIdx].id, false)
    }

    function toggleSort(key) {
        if (sortKey === key) {
            sortAsc = !sortAsc
        } else {
            sortKey = key
            // Text columns default ascending; date/size/flags default descending
            sortAsc = (key === "subject" || key === "correspondents")
        }
    }

    function sortIndicator(key) {
        if (sortKey !== key) return ""
        return sortAsc ? " ▲" : " ▼"
    }

    function formatShortDate(iso) {
        if (!iso) return ""
        var d = new Date(iso)
        if (isNaN(d.getTime())) return ""
        var now = new Date()
        if (d.toDateString() === now.toDateString()) {
            return Qt.formatTime(d, "hh:mm")
        }
        return Qt.formatDate(d, "MMM d")
    }

    function formatTableDate(iso) {
        if (!iso) return ""
        var d = new Date(iso)
        if (isNaN(d.getTime())) return ""
        var now = new Date()
        if (d.toDateString() === now.toDateString()) {
            return "Today, " + Qt.formatTime(d, "hh:mm")
        }
        if (d.getFullYear() === now.getFullYear()) {
            return Qt.formatDate(d, "MMM d") + ", " + Qt.formatTime(d, "hh:mm")
        }
        return Qt.formatDate(d, "yyyy-MM-dd")
    }

    function formatSize(bytes) {
        var b = Number(bytes || 0)
        if (b <= 0) return "—"
        if (b < 1024) return b + " B"
        if (b < 1024 * 1024) return Math.round(b / 1024) + " KB"
        return (b / (1024 * 1024)).toFixed(1) + " MB"
    }

    function formatAddress(addr) {
        if (!addr) return "Unknown"
        return (addr.name && addr.name.length > 0) ? addr.name : (addr.address || "Unknown")
    }

    function formatAddressWithEmail(addr) {
        if (!addr) return "Unknown"
        var name = (addr.name || "").trim()
        var email = (addr.address || "").trim()
        if (name.length > 0 && email.length > 0 && name.toLowerCase() !== email.toLowerCase()) {
            return name + " <" + email + ">"
        }
        return email.length > 0 ? email : (name.length > 0 ? name : "Unknown")
    }

    function senderName(msg) {
        if (!msg.from || msg.from.length === 0) return "Unknown"
        return formatAddress(msg.from[0])
    }

    function isOutgoingMessage(msg) {
        if (currentFolderRole === "sent" || currentFolderRole === "drafts") {
            return true
        }
        if (currentAccountEmail.length > 0 && msg.from && msg.from.length > 0) {
            var fromAddr = (msg.from[0].address || "").toLowerCase()
            if (fromAddr === currentAccountEmail) {
                return true
            }
        }
        return false
    }

    function correspondentName(msg) {
        if (isOutgoingMessage(msg) && msg.to && msg.to.length > 0) {
            var names = []
            for (var i = 0; i < Math.min(msg.to.length, 2); i++) {
                names.push(formatAddressWithEmail(msg.to[i]))
            }
            var suffix = msg.to.length > 2 ? (" +" + (msg.to.length - 2)) : ""
            return "→ " + names.join(", ") + suffix
        }
        if (!msg.from || msg.from.length === 0) return "Unknown"
        return formatAddressWithEmail(msg.from[0])
    }

    function senderInitials(msg) {
        var name = senderName(msg)
        var parts = name.split(/[\s.@_-]+/).filter(function(p) { return p.length > 0 })
        if (parts.length === 0) return "?"
        if (parts.length === 1) return parts[0].substring(0, 2).toUpperCase()
        return (parts[0][0] + parts[1][0]).toUpperCase()
    }

    property var filteredMessages: {
        var out = []
        for (var i = 0; i < messages.length; i++) {
            var m = messages[i]
            if (activeFilter === "unread" && m.flags && m.flags.seen) continue
            if (activeFilter === "starred" && (!m.flags || !m.flags.flagged)) continue
            if (activeFilter === "attachments" && !m.has_attachments) continue
            out.push(m)
        }
        if (isTableMode) {
            var key = sortKey
            var dir = sortAsc ? 1 : -1
            out.sort(function(a, b) {
                var cmp = 0
                if (key === "subject") {
                    cmp = displaySubject(a.subject).toLowerCase().localeCompare(displaySubject(b.subject).toLowerCase())
                } else if (key === "correspondents") {
                    cmp = singleLineText(correspondentName(a)).toLowerCase().localeCompare(singleLineText(correspondentName(b)).toLowerCase())
                } else if (key === "size") {
                    cmp = (a.size_bytes || 0) - (b.size_bytes || 0)
                } else if (key === "attachments") {
                    cmp = (a.has_attachments ? 1 : 0) - (b.has_attachments ? 1 : 0)
                } else if (key === "starred") {
                    cmp = ((a.flags && a.flags.flagged) ? 1 : 0) - ((b.flags && b.flags.flagged) ? 1 : 0)
                } else if (key === "read") {
                    cmp = ((a.flags && !a.flags.seen) ? 1 : 0) - ((b.flags && !b.flags.seen) ? 1 : 0)
                } else {
                    var ta = Date.parse(a.date || "") || 0
                    var tb = Date.parse(b.date || "") || 0
                    cmp = ta - tb
                }
                if (cmp === 0) {
                    var da = Date.parse(a.date || "") || 0
                    var db = Date.parse(b.date || "") || 0
                    return db - da
                }
                return cmp * dir
            })
        }
        return out
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: 0

        // Search & Sync Header
        ColumnLayout {
            Layout.fillWidth: true
            Layout.margins: Kirigami.Units.smallSpacing * 2
            spacing: Kirigami.Units.smallSpacing

            RowLayout {
                Layout.fillWidth: true
                Controls.ToolButton {
                    icon.name: pane.sidebarOpen ? "sidebar-collapse-left" : "sidebar-expand-left"
                    Controls.ToolTip.text: pane.sidebarOpen ? "Hide Folder Sidebar" : "Show Folder Sidebar"
                    Controls.ToolTip.visible: hovered
                    onClicked: pane.toggleSidebarRequested()
                }
                Kirigami.SearchField {
                    id: searchField
                    Layout.fillWidth: true
                    placeholderText: "Search encrypted cache…"
                    onTextChanged: controller.searchMessages(text)
                }
            }

            // Filter Pills
            RowLayout {
                Layout.fillWidth: true
                spacing: 4
                Repeater {
                    model: [
                        { key: "all", label: "All" },
                        { key: "unread", label: "Unread" },
                        { key: "starred", label: "Starred" },
                        { key: "attachments", label: "Files" }
                    ]
                    delegate: Controls.Button {
                        required property var modelData
                        text: modelData.label
                        checkable: true
                        checked: pane.activeFilter === modelData.key
                        flat: pane.activeFilter !== modelData.key
                        implicitHeight: 28
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        onClicked: pane.activeFilter = modelData.key
                    }
                }
                Item { Layout.fillWidth: true }
                Controls.Label {
                    text: pane.filteredMessages.length + (pane.filteredMessages.length === 1 ? " message" : " messages")
                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                    opacity: 0.6
                }
            }
        }

        Kirigami.Separator { Layout.fillWidth: true }

        // Trash Folder Banner with Empty Trash action
        Rectangle {
            visible: pane.currentFolderRole === "trash"
            Layout.fillWidth: true
            implicitHeight: trashBarRow.implicitHeight + 12
            color: Qt.rgba(Kirigami.Theme.negativeTextColor.r, Kirigami.Theme.negativeTextColor.g, Kirigami.Theme.negativeTextColor.b, 0.08)

            RowLayout {
                id: trashBarRow
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10
                spacing: Kirigami.Units.smallSpacing

                Kirigami.Icon {
                    source: "user-trash"
                    Layout.preferredWidth: 16
                    Layout.preferredHeight: 16
                }

                Controls.Label {
                    Layout.fillWidth: true
                    text: (pane.messages.length > 0 || pane.currentFolderTotalCount > 0)
                          ? "Messages in Trash can be permanently removed."
                          : "Trash is empty."
                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                    elide: Text.ElideRight
                    opacity: 0.85
                }

                Controls.Button {
                    text: "Empty Trash…"
                    icon.name: "trash-empty"
                    implicitHeight: 26
                    enabled: pane.messages.length > 0 || pane.currentFolderTotalCount > 0
                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                    onClicked: pane.emptyTrashRequested()
                }
            }
        }

        Kirigami.Separator {
            visible: pane.currentFolderRole === "trash"
            Layout.fillWidth: true
        }

        // Traditional Table Column Header Bar (Horizontal Split & Compact modes)
        Rectangle {
            visible: pane.isTableMode
            Layout.fillWidth: true
            Layout.preferredHeight: 28
            color: pane.headerBg

            RowLayout {
                anchors.fill: parent
                anchors.leftMargin: 10
                anchors.rightMargin: 10 + pane.scrollBarReserve
                spacing: pane.tableSpacing

                // Read / Unread Header
                Item {
                    Layout.preferredWidth: pane.colReadWidth
                    Layout.fillHeight: true
                    Rectangle {
                        anchors.centerIn: parent
                        width: 8
                        height: 8
                        radius: 4
                        color: pane.sortKey === "read" ? Kirigami.Theme.highlightColor : Kirigami.Theme.textColor
                        opacity: pane.sortKey === "read" ? 0.95 : 0.45
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: pane.toggleSort("read")
                    }
                }

                // Star Header
                Item {
                    Layout.preferredWidth: pane.colStarWidth
                    Layout.fillHeight: true
                    Kirigami.Icon {
                        anchors.centerIn: parent
                        width: 14
                        height: 14
                        source: pane.sortKey === "starred" ? "starred-symbolic" : "non-starred-symbolic"
                        opacity: pane.sortKey === "starred" ? 1.0 : 0.6
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: pane.toggleSort("starred")
                    }
                }

                // Attachment Header
                Item {
                    Layout.preferredWidth: pane.colAttachWidth
                    Layout.fillHeight: true
                    Kirigami.Icon {
                        anchors.centerIn: parent
                        width: 14
                        height: 14
                        source: "mail-attachment"
                        opacity: pane.sortKey === "attachments" ? 1.0 : 0.55
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: pane.toggleSort("attachments")
                    }
                }

                // Static vertical divider after flag icons
                Item {
                    Layout.preferredWidth: pane.colDividerWidth
                    Layout.fillHeight: true
                    Rectangle {
                        anchors.centerIn: parent
                        width: 1
                        height: 14
                        color: pane.borderTint
                        opacity: 0.35
                    }
                }

                // Subject Header
                Item {
                    Layout.fillWidth: true
                    Layout.minimumWidth: 120
                    Layout.fillHeight: true
                    Controls.Label {
                        anchors.fill: parent
                        text: "Subject" + pane.sortIndicator("subject")
                        textFormat: Text.PlainText
                        font.bold: pane.sortKey === "subject"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: pane.sortKey === "subject" ? 1.0 : 0.78
                        elide: Text.ElideRight
                        verticalAlignment: Text.AlignVCenter
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: pane.toggleSort("subject")
                    }
                }

                // Resizable Divider: Subject <-> Correspondents
                Item {
                    id: divSubjCorresp
                    Layout.preferredWidth: pane.colDividerWidth
                    Layout.fillHeight: true

                    Rectangle {
                        anchors.centerIn: parent
                        width: (subCorrespDrag.containsMouse || subCorrespDrag.pressed) ? 2 : 1
                        height: (subCorrespDrag.containsMouse || subCorrespDrag.pressed) ? parent.height - 4 : 14
                        color: (subCorrespDrag.containsMouse || subCorrespDrag.pressed)
                               ? Kirigami.Theme.highlightColor
                               : pane.borderTint
                        opacity: (subCorrespDrag.containsMouse || subCorrespDrag.pressed) ? 0.95 : 0.45
                    }

                    MouseArea {
                        id: subCorrespDrag
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.SplitHCursor
                        property real startX: 0
                        property int startCorresp: 280
                        onPressed: function(mouse) {
                            startX = mapToItem(pane, mouse.x, 0).x
                            startCorresp = pane.effectiveCorrespWidth
                        }
                        onPositionChanged: function(mouse) {
                            if (!pressed) return
                            var dx = mapToItem(pane, mouse.x, 0).x - startX
                            var nextCorresp = pane.clampInt(startCorresp - dx, 120, pane.maxCorrespWidth)
                            pane.commitColumnWidths(nextCorresp, pane.effectiveDateWidth, pane.effectiveSizeWidth || pane.colSizeWidth)
                        }
                        onDoubleClicked: {
                            pane.commitColumnWidths(280, pane.effectiveDateWidth, pane.effectiveSizeWidth || pane.colSizeWidth)
                        }
                    }
                }

                // Correspondents Header
                Item {
                    Layout.preferredWidth: pane.effectiveCorrespWidth
                    Layout.fillHeight: true
                    Controls.Label {
                        anchors.fill: parent
                        text: "Correspondents" + pane.sortIndicator("correspondents")
                        textFormat: Text.PlainText
                        font.bold: pane.sortKey === "correspondents"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: pane.sortKey === "correspondents" ? 1.0 : 0.78
                        elide: Text.ElideRight
                        verticalAlignment: Text.AlignVCenter
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: pane.toggleSort("correspondents")
                    }
                }

                // Resizable Divider: Correspondents <-> Date
                Item {
                    id: divCorrespDate
                    Layout.preferredWidth: pane.colDividerWidth
                    Layout.fillHeight: true

                    Rectangle {
                        anchors.centerIn: parent
                        width: (correspDateDrag.containsMouse || correspDateDrag.pressed) ? 2 : 1
                        height: (correspDateDrag.containsMouse || correspDateDrag.pressed) ? parent.height - 4 : 14
                        color: (correspDateDrag.containsMouse || correspDateDrag.pressed)
                               ? Kirigami.Theme.highlightColor
                               : pane.borderTint
                        opacity: (correspDateDrag.containsMouse || correspDateDrag.pressed) ? 0.95 : 0.45
                    }

                    MouseArea {
                        id: correspDateDrag
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.SplitHCursor
                        property real startX: 0
                        property int startCorresp: 280
                        property int startDate: 132
                        onPressed: function(mouse) {
                            startX = mapToItem(pane, mouse.x, 0).x
                            startCorresp = pane.effectiveCorrespWidth
                            startDate = pane.effectiveDateWidth
                        }
                        onPositionChanged: function(mouse) {
                            if (!pressed) return
                            var dx = mapToItem(pane, mouse.x, 0).x - startX
                            var minDx = Math.max(120 - startCorresp, startDate - 280)
                            var maxDx = Math.min(pane.maxCorrespWidth - startCorresp, startDate - 80)
                            var clampedDx = Math.max(minDx, Math.min(maxDx, dx))
                            var nextCorresp = pane.clampInt(startCorresp + clampedDx, 120, 720)
                            var nextDate = pane.clampInt(startDate - clampedDx, 80, 280)
                            pane.commitColumnWidths(nextCorresp, nextDate, pane.effectiveSizeWidth || pane.colSizeWidth)
                        }
                        onDoubleClicked: {
                            pane.commitColumnWidths(pane.effectiveCorrespWidth, 132, pane.effectiveSizeWidth || pane.colSizeWidth)
                        }
                    }
                }

                // Date Header
                Item {
                    Layout.preferredWidth: pane.effectiveDateWidth
                    Layout.fillHeight: true
                    Controls.Label {
                        anchors.fill: parent
                        text: "Date" + pane.sortIndicator("date")
                        textFormat: Text.PlainText
                        font.bold: pane.sortKey === "date"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: pane.sortKey === "date" ? 1.0 : 0.78
                        elide: Text.ElideRight
                        horizontalAlignment: Text.AlignRight
                        verticalAlignment: Text.AlignVCenter
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: pane.toggleSort("date")
                    }
                }

                // Resizable Divider: Date <-> Size
                Item {
                    id: divDateSize
                    visible: pane.showSizeColumn
                    Layout.preferredWidth: pane.colDividerWidth
                    Layout.fillHeight: true

                    Rectangle {
                        anchors.centerIn: parent
                        width: (dateSizeDrag.containsMouse || dateSizeDrag.pressed) ? 2 : 1
                        height: (dateSizeDrag.containsMouse || dateSizeDrag.pressed) ? parent.height - 4 : 14
                        color: (dateSizeDrag.containsMouse || dateSizeDrag.pressed)
                               ? Kirigami.Theme.highlightColor
                               : pane.borderTint
                        opacity: (dateSizeDrag.containsMouse || dateSizeDrag.pressed) ? 0.95 : 0.45
                    }

                    MouseArea {
                        id: dateSizeDrag
                        anchors.fill: parent
                        hoverEnabled: true
                        cursorShape: Qt.SplitHCursor
                        property real startX: 0
                        property int startDate: 132
                        property int startSize: 72
                        onPressed: function(mouse) {
                            startX = mapToItem(pane, mouse.x, 0).x
                            startDate = pane.effectiveDateWidth
                            startSize = pane.effectiveSizeWidth
                        }
                        onPositionChanged: function(mouse) {
                            if (!pressed) return
                            var dx = mapToItem(pane, mouse.x, 0).x - startX
                            var minDx = Math.max(80 - startDate, startSize - 180)
                            var maxDx = Math.min(280 - startDate, startSize - 52)
                            var clampedDx = Math.max(minDx, Math.min(maxDx, dx))
                            var nextDate = pane.clampInt(startDate + clampedDx, 80, 280)
                            var nextSize = pane.clampInt(startSize - clampedDx, 52, 180)
                            pane.commitColumnWidths(pane.effectiveCorrespWidth, nextDate, nextSize)
                        }
                        onDoubleClicked: {
                            pane.commitColumnWidths(pane.effectiveCorrespWidth, pane.effectiveDateWidth, 72)
                        }
                    }
                }

                // Size Header
                Item {
                    visible: pane.showSizeColumn
                    Layout.preferredWidth: pane.effectiveSizeWidth
                    Layout.fillHeight: true
                    Controls.Label {
                        anchors.fill: parent
                        text: "Size" + pane.sortIndicator("size")
                        textFormat: Text.PlainText
                        font.bold: pane.sortKey === "size"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: pane.sortKey === "size" ? 1.0 : 0.78
                        elide: Text.ElideRight
                        horizontalAlignment: Text.AlignRight
                        verticalAlignment: Text.AlignVCenter
                    }
                    MouseArea {
                        anchors.fill: parent
                        cursorShape: Qt.PointingHandCursor
                        onClicked: pane.toggleSort("size")
                    }
                }
            }

            Rectangle {
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.bottom: parent.bottom
                height: 1
                color: pane.borderTint
                opacity: 0.45
            }
        }

        // Message List
        ListView {
            id: listView
            Layout.fillWidth: true
            Layout.fillHeight: true
            clip: true
            spacing: 0
            boundsBehavior: Flickable.StopAtBounds
            model: pane.filteredMessages
            Controls.ScrollBar.vertical: Controls.ScrollBar {
                id: listScrollBar
                policy: Controls.ScrollBar.AsNeeded
            }

            function clampScroll() {
                var maxY = Math.max(0, contentHeight - height)
                if (contentY > maxY) contentY = maxY
                if (contentY < 0) contentY = 0
            }
            onCountChanged: Qt.callLater(clampScroll)
            onContentHeightChanged: Qt.callLater(clampScroll)

            Kirigami.PlaceholderMessage {
                anchors.centerIn: parent
                width: parent.width - Kirigami.Units.largeSpacing * 4
                visible: listView.count === 0
                icon.name: "mail-folder-inbox"
                text: searchField.text.length > 0 ? "No matching messages" : "No messages in this folder"
                explanation: searchField.text.length > 0
                             ? "Try a different search term."
                             : "Click Sync or add a mail account to fetch emails."
            }

            delegate: Controls.ItemDelegate {
                id: rowDelegate
                required property var modelData
                required property int index
                width: Math.max(100, listView.width - pane.scrollBarReserve)
                height: pane.currentRowHeight
                implicitHeight: pane.currentRowHeight
                padding: 0
                topPadding: 0
                bottomPadding: 0
                leftPadding: 0
                rightPadding: 0
                clip: true
                highlighted: modelData.id === controller.selectedMessageId
                onClicked: {
                    controller.selectMessage(modelData.id, false)
                    pane.messageActivated()
                }

                // Subtle alternating row stripe + hairline divider
                Rectangle {
                    anchors.fill: parent
                    z: -1
                    visible: pane.isTableMode && !rowDelegate.highlighted && !rowDelegate.hovered && (rowDelegate.index % 2 === 1)
                    color: Kirigami.Theme.textColor
                    opacity: 0.035
                }
                Rectangle {
                    anchors.left: parent.left
                    anchors.right: parent.right
                    anchors.bottom: parent.bottom
                    height: 1
                    color: pane.borderTint
                    opacity: pane.isTableMode ? 0.16 : 0.14
                }

                contentItem: Item {
                    width: rowDelegate.width
                    height: pane.currentRowHeight
                    implicitWidth: rowDelegate.width
                    implicitHeight: pane.currentRowHeight

                    // =========================================================
                    // MODE A: Traditional Single-Line Table Row
                    // (Horizontal Split & Compact Two-Pane)
                    // =========================================================
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: 10
                        anchors.rightMargin: 10
                        visible: pane.isTableMode
                        spacing: pane.tableSpacing

                        // Read / Unread dot (click to toggle read state)
                        Item {
                            Layout.preferredWidth: pane.colReadWidth
                            Layout.fillHeight: true
                            Rectangle {
                                anchors.centerIn: parent
                                width: 8
                                height: 8
                                radius: 4
                                color: !modelData.flags.seen ? Kirigami.Theme.highlightColor : Kirigami.Theme.textColor
                                opacity: !modelData.flags.seen ? 1.0 : 0.18
                            }
                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: function(mouse) {
                                    mouse.accepted = true
                                    controller.toggleRead(modelData.id)
                                }
                            }
                        }

                        // Star button
                        Item {
                            Layout.preferredWidth: pane.colStarWidth
                            Layout.fillHeight: true
                            Controls.ToolButton {
                                anchors.centerIn: parent
                                icon.name: modelData.flags.flagged ? "starred-symbolic" : "non-starred-symbolic"
                                implicitWidth: 22
                                implicitHeight: 22
                                padding: 2
                                opacity: modelData.flags.flagged ? 1.0 : 0.55
                                onClicked: controller.toggleStarred(modelData.id)
                            }
                        }

                        // Attachment icon
                        Item {
                            Layout.preferredWidth: pane.colAttachWidth
                            Layout.fillHeight: true
                            Kirigami.Icon {
                                anchors.centerIn: parent
                                visible: modelData.has_attachments
                                source: "mail-attachment"
                                width: 14
                                height: 14
                                opacity: 0.78
                            }
                        }

                        // Spacer matching header divider width
                        Item { Layout.preferredWidth: pane.colDividerWidth }

                        // Subject (+ subtle replied/draft/pinned status icons)
                        RowLayout {
                            Layout.fillWidth: true
                            Layout.minimumWidth: 120
                            Layout.fillHeight: true
                            spacing: 5

                            Kirigami.Icon {
                                visible: modelData.is_pinned
                                source: "pin"
                                Layout.preferredWidth: 13
                                Layout.preferredHeight: 13
                                opacity: 0.75
                            }
                            Kirigami.Icon {
                                visible: !!(modelData.flags && modelData.flags.answered)
                                source: "mail-replied"
                                Layout.preferredWidth: 13
                                Layout.preferredHeight: 13
                                opacity: 0.7
                            }
                            Kirigami.Icon {
                                visible: !!(modelData.flags && modelData.flags.draft)
                                source: "document-edit"
                                Layout.preferredWidth: 13
                                Layout.preferredHeight: 13
                                opacity: 0.7
                            }
                            Controls.Label {
                                text: pane.displaySubject(modelData.subject)
                                textFormat: Text.PlainText
                                font.bold: !modelData.flags.seen
                                font.italic: pane.isNoSubject(modelData.subject)
                                opacity: pane.isNoSubject(modelData.subject) ? 0.72 : 1.0
                                elide: Text.ElideRight
                                maximumLineCount: 1
                                wrapMode: Text.NoWrap
                                verticalAlignment: Text.AlignVCenter
                                Layout.fillWidth: true
                                Layout.fillHeight: true
                            }
                        }

                        Item { Layout.preferredWidth: pane.colDividerWidth }

                        // Correspondents (Name <email@domain.com>)
                        Controls.Label {
                            id: correspLabel
                            Layout.preferredWidth: pane.effectiveCorrespWidth
                            Layout.fillHeight: true
                            text: pane.singleLineText(pane.correspondentName(modelData))
                            textFormat: Text.PlainText
                            font.bold: !modelData.flags.seen
                            elide: Text.ElideRight
                            maximumLineCount: 1
                            wrapMode: Text.NoWrap
                            opacity: !modelData.flags.seen ? 0.98 : 0.82
                            verticalAlignment: Text.AlignVCenter
                            Controls.ToolTip.visible: correspLabel.truncated && correspHover.hovered
                            Controls.ToolTip.text: correspLabel.text
                            Controls.ToolTip.delay: 400
                            HoverHandler { id: correspHover }
                        }

                        Item { Layout.preferredWidth: pane.colDividerWidth }

                        // Date
                        Controls.Label {
                            Layout.preferredWidth: pane.effectiveDateWidth
                            Layout.fillHeight: true
                            text: pane.formatTableDate(modelData.date)
                            textFormat: Text.PlainText
                            font.bold: !modelData.flags.seen
                            font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                            opacity: !modelData.flags.seen ? 0.95 : 0.72
                            elide: Text.ElideRight
                            maximumLineCount: 1
                            wrapMode: Text.NoWrap
                            horizontalAlignment: Text.AlignRight
                            verticalAlignment: Text.AlignVCenter
                        }

                        Item {
                            visible: pane.showSizeColumn
                            Layout.preferredWidth: pane.colDividerWidth
                        }

                        // Size
                        Controls.Label {
                            visible: pane.showSizeColumn
                            Layout.preferredWidth: pane.effectiveSizeWidth
                            Layout.fillHeight: true
                            text: pane.formatSize(modelData.size_bytes)
                            textFormat: Text.PlainText
                            font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                            opacity: 0.68
                            elide: Text.ElideRight
                            maximumLineCount: 1
                            wrapMode: Text.NoWrap
                            horizontalAlignment: Text.AlignRight
                            verticalAlignment: Text.AlignVCenter
                        }
                    }

                    // =========================================================
                    // MODE B: Clean Two-Line Card Row (Classic 3-Column: Sender + Subject only)
                    // =========================================================
                    RowLayout {
                        anchors.fill: parent
                        anchors.leftMargin: Kirigami.Units.smallSpacing * 2
                        anchors.rightMargin: Kirigami.Units.smallSpacing * 2
                        anchors.topMargin: pane.vPad
                        anchors.bottomMargin: pane.vPad
                        visible: !pane.isTableMode
                        spacing: Kirigami.Units.smallSpacing * 1.5

                        // Unread dot + optional Avatar
                        Item {
                            Layout.preferredWidth: pane.showAvatars ? 42 : 12
                            Layout.preferredHeight: pane.showAvatars ? (pane.density === "compact" ? 28 : 36) : 20
                            Layout.alignment: Qt.AlignVCenter

                            Rectangle {
                                visible: !modelData.flags.seen
                                width: 8
                                height: 8
                                radius: 4
                                color: Kirigami.Theme.highlightColor
                                anchors.left: parent.left
                                anchors.verticalCenter: parent.verticalCenter
                            }

                            Rectangle {
                                visible: pane.showAvatars
                                width: pane.density === "compact" ? 26 : 32
                                height: width
                                radius: width / 2
                                anchors.right: parent.right
                                anchors.verticalCenter: parent.verticalCenter
                                color: Kirigami.Theme.alternateBackgroundColor
                                border.color: Kirigami.Theme.disabledTextColor
                                border.width: 1

                                Controls.Label {
                                    anchors.centerIn: parent
                                    text: pane.senderInitials(modelData)
                                    textFormat: Text.PlainText
                                    font.bold: true
                                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                }
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            Layout.fillHeight: true
                            Layout.minimumWidth: 0
                            Layout.preferredWidth: 0
                            spacing: pane.rowSpacing

                            RowLayout {
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                Layout.preferredHeight: pane.senderRowHeight
                                Layout.maximumHeight: pane.senderRowHeight
                                Controls.Label {
                                    text: pane.singleLineText(pane.senderName(modelData))
                                    textFormat: Text.PlainText
                                    font.bold: !modelData.flags.seen
                                    elide: Text.ElideRight
                                    maximumLineCount: 1
                                    wrapMode: Text.NoWrap
                                    verticalAlignment: Text.AlignVCenter
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    Layout.fillHeight: true
                                }
                                Kirigami.Icon {
                                    visible: modelData.has_attachments
                                    source: "mail-attachment"
                                    Layout.preferredWidth: 14
                                    Layout.preferredHeight: 14
                                }
                                Kirigami.Icon {
                                    visible: modelData.is_pinned
                                    source: "pin"
                                    Layout.preferredWidth: 14
                                    Layout.preferredHeight: 14
                                }
                                Controls.Label {
                                    text: pane.formatShortDate(modelData.date)
                                    textFormat: Text.PlainText
                                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                    opacity: 0.7
                                    verticalAlignment: Text.AlignVCenter
                                }
                            }

                            RowLayout {
                                Layout.fillWidth: true
                                Layout.minimumWidth: 0
                                Layout.preferredHeight: pane.subjectRowHeight
                                Layout.maximumHeight: pane.subjectRowHeight
                                Controls.Label {
                                    text: pane.displaySubject(modelData.subject)
                                    textFormat: Text.PlainText
                                    font.bold: !modelData.flags.seen
                                    font.italic: pane.isNoSubject(modelData.subject)
                                    opacity: pane.isNoSubject(modelData.subject) ? 0.72 : 1.0
                                    elide: Text.ElideRight
                                    maximumLineCount: 1
                                    wrapMode: Text.NoWrap
                                    verticalAlignment: Text.AlignVCenter
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    Layout.fillHeight: true
                                }
                                Controls.ToolButton {
                                    icon.name: modelData.flags.flagged ? "starred-symbolic" : "non-starred-symbolic"
                                    implicitWidth: 22
                                    implicitHeight: 22
                                    onClicked: controller.toggleStarred(modelData.id)
                                }
                            }
                        }
                    }
                }
            }
        }
    }
}
