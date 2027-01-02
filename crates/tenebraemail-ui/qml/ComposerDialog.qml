import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import QtQuick.Dialogs
import org.kde.kirigami as Kirigami
import org.tenebraemail.richtext 1.0

Kirigami.ApplicationWindow {
    id: composer
    required property var controller
    required property var accounts
    property var activeTheme: null

    Kirigami.Theme.inherit: !activeTheme || activeTheme.follow_system
    Kirigami.Theme.backgroundColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.window_bg
    Kirigami.Theme.alternateBackgroundColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.alternate_bg
    Kirigami.Theme.textColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.text
    Kirigami.Theme.disabledTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.muted_text
    Kirigami.Theme.highlightColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.accent
    Kirigami.Theme.highlightedTextColor: (!activeTheme || activeTheme.follow_system) ? undefined : activeTheme.accent_text

    title: subjectField.text.length > 0 ? ("Compose — " + subjectField.text) : "New Message — TenebraeMail"
    width: 920
    height: 700
    minimumWidth: 680
    minimumHeight: 480
    visible: false

    signal geometryUpdated(int w, int h)
    onWidthChanged: if (visible) geometryUpdated(width, height)
    onHeightChanged: if (visible) geometryUpdated(width, height)

    property string draftId: ""
    property string selectedAccountId: ""
    property string selectedFromEmail: ""
    property string selectedFromName: ""
    property string wildcardDomain: ""
    property bool showCcBcc: false

    property var activeAccountObj: {
        for (var i = 0; i < accounts.length; i++) {
            if (accounts[i].id === selectedAccountId) return accounts[i]
        }
        return accounts.length > 0 ? accounts[0] : null
    }

    property var activeIdentities: {
        var acct = activeAccountObj
        if (!acct) return []
        var list = []
        var primaryName = (acct.display_name || "").trim()
        var primaryLabel = primaryName.length > 0
            ? (primaryName + " <" + acct.email + ">")
            : acct.email
        list.push({
            email: acct.email,
            name: primaryName,
            label: primaryLabel,
            isAlias: false,
            isWildcard: false
        })
        var hasSelected = (selectedFromEmail || "").toLowerCase() === (acct.email || "").toLowerCase()
        if (acct.aliases && acct.aliases.length > 0) {
            for (var i = 0; i < acct.aliases.length; i++) {
                var al = acct.aliases[i]
                if (!al || !al.email) continue
                var alName = (al.display_name && al.display_name.trim().length > 0)
                    ? al.display_name.trim()
                    : primaryName
                var isWc = al.email.indexOf("*@") === 0
                var suffix = isWc ? " (Wildcard Domain)" : " (Alias)"
                var alLabel = (alName.length > 0 ? (alName + " <" + al.email + ">") : al.email) + suffix
                list.push({
                    email: al.email,
                    name: alName,
                    label: alLabel,
                    isAlias: true,
                    isWildcard: isWc
                })
                if ((selectedFromEmail || "").toLowerCase() === al.email.toLowerCase()) {
                    hasSelected = true
                }
            }
        }
        // If replying/composing with a concrete address resolved from a wildcard domain
        // (e.g. shop@chucrutes.com), show it as an entry so the dropdown displays it cleanly.
        if (!hasSelected && wildcardDomain.length === 0 && selectedFromEmail && selectedFromEmail.indexOf("@") > 0 && selectedFromEmail.indexOf("*@") !== 0) {
            var curName = (selectedFromName || primaryName).trim()
            list.push({
                email: selectedFromEmail,
                name: curName,
                label: (curName.length > 0 ? (curName + " <" + selectedFromEmail + ">") : selectedFromEmail) + " (Custom Alias)",
                isAlias: true,
                isWildcard: false
            })
        }
        return list
    }

    function accountLabel(acct) {
        if (!acct) return ""
        var dn = (acct.display_name || "").trim()
        return dn.length > 0 ? (dn + " <" + acct.email + ">") : (acct.email || "")
    }

    function selectAccountAndDefaultIdentity(accountId) {
        selectedAccountId = accountId
        wildcardDomain = ""
        if (typeof wildcardPrefixField !== "undefined") wildcardPrefixField.text = ""
        var acct = activeAccountObj
        if (acct) {
            selectedFromEmail = acct.email || ""
            selectedFromName = (acct.display_name || "").trim()
        } else {
            selectedFromEmail = ""
            selectedFromName = ""
        }
    }
    property bool showReplyTo: false
    property bool isHtmlMode: true
    property string priorityLevel: "normal"
    property bool requestReadReceipt: false
    property string inReplyTo: ""
    property var referencesList: []
    property var attachmentsList: []
    property var autocompleteSuggestions: []
    property string autoSaveStatus: ""
    property bool dirty: false
    property bool allowCloseWithoutPrompt: false

    function hasDraftContent() {
        if (dirty || draftId.length > 0) return true
        if (toField.text.trim().length > 0) return true
        if (ccField.text.trim().length > 0) return true
        if (bccField.text.trim().length > 0) return true
        if (subjectField.text.trim().length > 0) return true
        if (attachmentsList.length > 0) return true
        if (richHandler.getPlainText().trim().length > 0) return true
        return false
    }

    function forceCloseClean() {
        dirty = false
        allowCloseWithoutPrompt = true
        close()
    }

    onClosing: function(close) {
        if (!allowCloseWithoutPrompt && hasDraftContent()) {
            close.accepted = false
            closeDraftDialog.open()
        } else {
            allowCloseWithoutPrompt = false
        }
    }

    function openDraft(draft) {
        draftId = draft.id || ""
        selectedAccountId = draft.account_id || (accounts.length > 0 ? accounts[0].id : "")
        wildcardDomain = ""
        if (typeof wildcardPrefixField !== "undefined") wildcardPrefixField.text = ""
        if (draft.from && draft.from.address && draft.from.address.length > 0) {
            selectedFromEmail = draft.from.address
            selectedFromName = (draft.from.name || "").trim()
        } else if (activeAccountObj) {
            selectedFromEmail = activeAccountObj.email || ""
            selectedFromName = (activeAccountObj.display_name || "").trim()
        } else {
            selectedFromEmail = ""
            selectedFromName = ""
        }
        toField.text = (draft.to && draft.to.length > 0) ? draft.to.join(", ") : ""
        ccField.text = (draft.cc && draft.cc.length > 0) ? draft.cc.join(", ") : ""
        bccField.text = (draft.bcc && draft.bcc.length > 0) ? draft.bcc.join(", ") : ""
        replyToField.text = draft.reply_to || ""
        showCcBcc = ccField.text.length > 0 || bccField.text.length > 0
        showReplyTo = replyToField.text.length > 0
        subjectField.text = draft.subject || ""
        isHtmlMode = draft.is_html !== undefined ? draft.is_html : true
        priorityLevel = draft.priority || "normal"
        requestReadReceipt = !!draft.request_read_receipt
        inReplyTo = draft.in_reply_to || ""
        referencesList = draft.references || []
        attachmentsList = draft.attachments || []
        autoSaveStatus = ""
        dirty = false
        allowCloseWithoutPrompt = false

        if (isHtmlMode) {
            bodyArea.textFormat = TextEdit.RichText
            richHandler.setHtmlContent(draft.html_body || "")
        } else {
            bodyArea.textFormat = TextEdit.PlainText
            richHandler.setPlainContent(draft.plain_body || "")
        }

        composer.show()
        composer.raise()
        composer.requestActivate()
        if (toField.text.length === 0) {
            toField.forceActiveFocus()
        } else {
            bodyArea.forceActiveFocus()
        }
    }

    function buildDraftPayload() {
        var htmlText = isHtmlMode ? richHandler.getHtml() : ""
        var plainText = isHtmlMode ? controller.convertHtmlToPlain(htmlText) : richHandler.getPlainText()
        return JSON.stringify({
            id: draftId,
            account_id: selectedAccountId,
            from_email: selectedFromEmail,
            from_name: selectedFromName,
            to: toField.text,
            cc: ccField.text,
            bcc: bccField.text,
            reply_to: replyToField.text,
            subject: subjectField.text,
            is_html: isHtmlMode,
            html_body: htmlText,
            plain_body: plainText,
            attachments: attachmentsList,
            priority: priorityLevel,
            request_read_receipt: requestReadReceipt,
            in_reply_to: inReplyTo,
            references: referencesList
        })
    }

    function saveDraftNow(silent) {
        var savedId = controller.saveDraftJson(buildDraftPayload())
        if (savedId && savedId.length > 0) {
            draftId = savedId
            dirty = false
            autoSaveStatus = "Draft saved " + Qt.formatTime(new Date(), "hh:mm:ss")
            if (!silent) {
                composer.showPassiveNotification("Draft saved locally & syncing to Drafts folder", 2500)
            }
        }
    }

    function triggerSend(skipAttachmentCheck) {
        if (wildcardDomain.length > 0) {
            var pfx = wildcardPrefixField.text.trim()
            if (pfx.length === 0 || pfx.indexOf("@") >= 0 || pfx.indexOf(" ") >= 0) {
                composer.showPassiveNotification("Enter an alias address prefix before @" + wildcardDomain, 3500)
                wildcardPrefixField.forceActiveFocus()
                return
            }
            selectedFromEmail = pfx + "@" + wildcardDomain
        } else if (selectedFromEmail.indexOf("*@") === 0) {
            composer.showPassiveNotification("Enter a specific prefix for the wildcard alias before sending", 3500)
            return
        }
        var payload = buildDraftPayload()
        if (!skipAttachmentCheck && controller.checkAttachmentReminder(payload)) {
            attachmentReminderDialog.open()
            return
        }
        controller.sendDraftJson(payload)
    }

    function escapeHtmlAttr(str) {
        return String(str || "")
            .replace(/&/g, "&amp;")
            .replace(/"/g, "&quot;")
            .replace(/'/g, "&#39;")
            .replace(/</g, "&lt;")
            .replace(/>/g, "&gt;")
    }

    function addAttachmentFromUrl(urlStr, isInline) {
        var jsonStr = controller.inspectAttachmentFile(urlStr, isInline)
        if (!jsonStr || jsonStr.length === 0) return
        try {
            var att = JSON.parse(jsonStr)
            var next = attachmentsList.slice()
            next.push(att)
            attachmentsList = next
            dirty = true
            if (isInline && isHtmlMode && att.content_id) {
                richHandler.insertHtmlAtCursor("<img src=\"" + escapeHtmlAttr(urlStr) + "\" alt=\"" + escapeHtmlAttr(att.filename) + "\" style=\"max-width: 100%;\" />")
            }
        } catch (e) {}
    }

    function removeAttachment(idx) {
        var next = attachmentsList.slice()
        next.splice(idx, 1)
        attachmentsList = next
        dirty = true
    }

    function formatSize(bytes) {
        if (bytes < 1024) return bytes + " B"
        if (bytes < 1024 * 1024) return (bytes / 1024).toFixed(1) + " KiB"
        return (bytes / (1024 * 1024)).toFixed(1) + " MiB"
    }

    function totalAttachmentSize() {
        var sum = 0
        for (var i = 0; i < attachmentsList.length; i++) sum += attachmentsList[i].size_bytes
        return sum
    }

    property string _pendingAutocompleteText: ""

    Timer {
        id: autocompleteDebounceTimer
        interval: 150
        repeat: false
        onTriggered: {
            var parts = composer._pendingAutocompleteText.split(/[,;]/)
            var last = parts[parts.length - 1].trim()
            if (last.length < 2) {
                composer.autocompleteSuggestions = []
                return
            }
            try {
                composer.autocompleteSuggestions = JSON.parse(controller.autocompleteContacts(last))
            } catch (e) {
                composer.autocompleteSuggestions = []
            }
        }
    }

    function updateAutocomplete(fieldText) {
        _pendingAutocompleteText = fieldText || ""
        var parts = _pendingAutocompleteText.split(/[,;]/)
        var last = parts[parts.length - 1].trim()
        if (last.length < 2) {
            autocompleteDebounceTimer.stop()
            autocompleteSuggestions = []
            return
        }
        autocompleteDebounceTimer.restart()
    }

    function applyAutocomplete(contact) {
        var parts = toField.text.split(/[,;]/)
        parts.pop()
        var formatted = (contact.name && contact.name.length > 0)
                        ? (contact.name + " <" + contact.email + ">")
                        : contact.email
        parts.push(formatted)
        toField.text = parts.map(function(s) { return s.trim() }).filter(function(s) { return s.length > 0 }).join(", ") + ", "
        autocompleteSuggestions = []
        toField.forceActiveFocus()
    }

    // Periodic encrypted draft auto-save
    Timer {
        interval: 30000
        running: composer.visible && composer.dirty
        repeat: true
        onTriggered: composer.saveDraftNow(true)
    }

    RichTextHandler {
        id: richHandler
        document: bodyArea.textDocument
        cursorPosition: bodyArea.cursorPosition
        selectionStart: bodyArea.selectionStart
        selectionEnd: bodyArea.selectionEnd
    }

    Shortcut {
        sequence: "Ctrl+Return"
        onActivated: composer.triggerSend(false)
    }
    Shortcut {
        sequence: "Ctrl+S"
        onActivated: composer.saveDraftNow(false)
    }
    Shortcut {
        sequence: "Ctrl+B"
        onActivated: if (composer.isHtmlMode) richHandler.toggleBold()
    }
    Shortcut {
        sequence: "Ctrl+I"
        onActivated: if (composer.isHtmlMode) richHandler.toggleItalic()
    }
    Shortcut {
        sequence: "Ctrl+U"
        onActivated: if (composer.isHtmlMode) richHandler.toggleUnderline()
    }

    FileDialog {
        id: attachFileDialog
        title: "Attach Files"
        fileMode: FileDialog.OpenFiles
        onAccepted: {
            for (var i = 0; i < selectedFiles.length; i++) {
                composer.addAttachmentFromUrl(selectedFiles[i].toString(), false)
            }
        }
    }

    FileDialog {
        id: inlineImageDialog
        title: "Insert Inline Image"
        nameFilters: ["Images (*.png *.jpg *.jpeg *.gif *.webp *.svg)"]
        onAccepted: {
            composer.addAttachmentFromUrl(selectedFile.toString(), true)
        }
    }

    // Insert Hyperlink Dialog
    Controls.Dialog {
        id: linkDialog
        title: "Insert Hyperlink"
        modal: true
        anchors.centerIn: parent
        width: 420
        standardButtons: Controls.Dialog.Ok | Controls.Dialog.Cancel
        onAccepted: {
            richHandler.insertLink(linkUrlField.text, linkLabelField.text)
            linkUrlField.text = ""
            linkLabelField.text = ""
        }
        contentItem: ColumnLayout {
            width: linkDialog.availableWidth
            spacing: Kirigami.Units.smallSpacing
            Controls.Label { text: "URL (https://… or mailto:…):" }
            Controls.TextField {
                id: linkUrlField
                Layout.fillWidth: true
                placeholderText: "https://example.org"
            }
            Controls.Label { text: "Display Text (optional):" }
            Controls.TextField {
                id: linkLabelField
                Layout.fillWidth: true
                placeholderText: "Click here"
            }
        }
    }

    // Close / Discard Draft Confirmation Dialog (Save Draft / Delete Draft / Cancel)
    Controls.Dialog {
        id: closeDraftDialog
        title: "Save or Delete Draft?"
        modal: true
        anchors.centerIn: parent
        width: Math.min(480, composer.width - 40)

        contentItem: ColumnLayout {
            width: closeDraftDialog.availableWidth
            spacing: Kirigami.Units.smallSpacing
            RowLayout {
                Layout.fillWidth: true
                spacing: Kirigami.Units.largeSpacing
                Kirigami.Icon {
                    source: "document-save"
                    Layout.preferredWidth: 32
                    Layout.preferredHeight: 32
                    Layout.alignment: Qt.AlignTop
                }
                Controls.Label {
                    Layout.fillWidth: true
                    text: "Would you like to save this message to your Drafts folder before closing, delete the draft, or cancel and keep editing?"
                    wrapMode: Text.Wrap
                }
            }
        }

        footer: Item {
            implicitWidth: closeDraftBtnRow.implicitWidth + Kirigami.Units.largeSpacing * 2
            implicitHeight: closeDraftBtnRow.implicitHeight + Kirigami.Units.largeSpacing * 2

            RowLayout {
                id: closeDraftBtnRow
                anchors.fill: parent
                anchors.margins: Kirigami.Units.largeSpacing
                spacing: Kirigami.Units.smallSpacing

                Controls.Button {
                    text: "Delete"
                    icon.name: "edit-delete"
                    onClicked: {
                        if (composer.draftId.length > 0) {
                            controller.deleteDraft(composer.draftId)
                        }
                        closeDraftDialog.close()
                        composer.forceCloseClean()
                    }
                }

                Item { Layout.fillWidth: true }

                Controls.Button {
                    text: "Cancel"
                    icon.name: "dialog-cancel"
                    onClicked: closeDraftDialog.close()
                }

                Controls.Button {
                    text: "Save Draft"
                    icon.name: "document-save"
                    highlighted: true
                    onClicked: {
                        composer.saveDraftNow(true)
                        closeDraftDialog.close()
                        composer.forceCloseClean()
                    }
                }
            }
        }
    }

    // Missing attachment reminder confirmation
    Controls.Dialog {
        id: attachmentReminderDialog
        title: "Missing Attachment?"
        modal: true
        anchors.centerIn: parent
        width: 440
        standardButtons: Controls.Dialog.Yes | Controls.Dialog.No
        onAccepted: composer.triggerSend(true)

        contentItem: ColumnLayout {
            width: attachmentReminderDialog.availableWidth
            spacing: Kirigami.Units.smallSpacing
            Controls.Label {
                text: "Your message mentions an attachment, but no files are attached. Do you want to send it anyway?"
                wrapMode: Text.Wrap
                Layout.fillWidth: true
            }
            Controls.Button {
                text: "Attach File Now…"
                icon.name: "mail-attachment"
                onClicked: {
                    attachmentReminderDialog.close()
                    attachFileDialog.open()
                }
            }
        }
    }

    pageStack.initialPage: Kirigami.Page {
        title: "Compose"
        globalToolBarStyle: Kirigami.ApplicationHeaderStyle.None
        padding: 0

        ColumnLayout {
            anchors.fill: parent
            spacing: 0

            // Primary Composer Action Bar
            Controls.ToolBar {
                Layout.fillWidth: true
                RowLayout {
                    anchors.fill: parent
                    spacing: 4

                    Controls.Button {
                        text: "Send"
                        icon.name: "mail-send"
                        highlighted: true
                        Controls.ToolTip.text: "Send Email (Ctrl+Enter)"
                        Controls.ToolTip.visible: hovered
                        onClicked: composer.triggerSend(false)
                    }

                    Controls.ToolButton {
                        text: "Save Draft"
                        icon.name: "document-save"
                        Controls.ToolTip.text: "Save Encrypted Draft (Ctrl+S)"
                        Controls.ToolTip.visible: hovered
                        onClicked: composer.saveDraftNow(false)
                    }

                    Controls.ToolButton {
                        text: "Attach"
                        icon.name: "mail-attachment"
                        onClicked: attachFileDialog.open()
                    }

                    Controls.ToolButton {
                        visible: composer.isHtmlMode
                        icon.name: "insert-image"
                        Controls.ToolTip.text: "Insert Inline Image"
                        Controls.ToolTip.visible: hovered
                        onClicked: inlineImageDialog.open()
                    }

                    Kirigami.Separator { Layout.fillHeight: true }

                    Controls.Label {
                        text: "Priority:"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                    }
                    Controls.ComboBox {
                        id: priorityCombo
                        implicitWidth: 100
                        model: [
                            { key: "normal", label: "Normal" },
                            { key: "high", label: "High" },
                            { key: "low", label: "Low" }
                        ]
                        textRole: "label"
                        currentIndex: composer.priorityLevel === "high" ? 1 : (composer.priorityLevel === "low" ? 2 : 0)
                        onActivated: function(idx) {
                            composer.priorityLevel = model[idx].key
                            composer.dirty = true
                        }
                    }

                    Controls.CheckBox {
                        text: "Read Receipt"
                        checked: composer.requestReadReceipt
                        onToggled: {
                            composer.requestReadReceipt = checked
                            composer.dirty = true
                        }
                    }

                    Item { Layout.fillWidth: true }

                    Controls.Switch {
                        text: composer.isHtmlMode ? "Rich HTML" : "Plain Text"
                        checked: composer.isHtmlMode
                        onToggled: {
                            if (checked && !composer.isHtmlMode) {
                                var txt = richHandler.getPlainText()
                                composer.isHtmlMode = true
                                bodyArea.textFormat = TextEdit.RichText
                                richHandler.setPlainContent(txt)
                            } else if (!checked && composer.isHtmlMode) {
                                var plain = controller.convertHtmlToPlain(richHandler.getHtml())
                                composer.isHtmlMode = false
                                bodyArea.textFormat = TextEdit.PlainText
                                richHandler.setPlainContent(plain)
                            }
                            composer.dirty = true
                        }
                    }

                    Controls.ToolButton {
                        icon.name: "edit-delete"
                        Controls.ToolTip.text: "Discard or Save Draft"
                        Controls.ToolTip.visible: hovered
                        onClicked: closeDraftDialog.open()
                    }
                }
            }

            // Envelope Header Fields
            GridLayout {
                Layout.fillWidth: true
                Layout.margins: Kirigami.Units.smallSpacing * 2
                columns: 3
                columnSpacing: Kirigami.Units.smallSpacing
                rowSpacing: Kirigami.Units.smallSpacing

                Controls.Label { text: "From:"; font.bold: true }
                RowLayout {
                    Layout.fillWidth: true
                    Layout.columnSpan: 2
                    spacing: Kirigami.Units.smallSpacing

                    Controls.ComboBox {
                        id: fromCombo
                        Layout.fillWidth: true
                        model: {
                            var out = []
                            for (var i = 0; i < composer.accounts.length; i++) {
                                var a = composer.accounts[i]
                                out.push({
                                    id: a.id,
                                    label: composer.accountLabel(a)
                                })
                            }
                            return out
                        }
                        textRole: "label"
                        currentIndex: {
                            for (var i = 0; i < model.length; i++) {
                                if (model[i].id === composer.selectedAccountId) return i
                            }
                            return 0
                        }
                        onActivated: function(idx) {
                            if (idx >= 0 && idx < model.length) {
                                composer.selectAccountAndDefaultIdentity(model[idx].id)
                                composer.dirty = true
                            }
                        }
                    }

                    Controls.Label {
                        visible: composer.activeIdentities.length > 1
                        text: "Alias:"
                        font.bold: true
                    }

                    Controls.ComboBox {
                        id: aliasCombo
                        visible: composer.activeIdentities.length > 1
                        Layout.fillWidth: true
                        model: composer.activeIdentities
                        textRole: "label"
                        currentIndex: {
                            var target = composer.wildcardDomain.length > 0
                                ? ("*@" + composer.wildcardDomain).toLowerCase()
                                : (composer.selectedFromEmail || "").toLowerCase()
                            for (var i = 0; i < model.length; i++) {
                                if ((model[i].email || "").toLowerCase() === target) return i
                            }
                            return 0
                        }
                        onActivated: function(idx) {
                            if (idx >= 0 && idx < model.length) {
                                var chosen = model[idx]
                                composer.selectedFromName = chosen.name
                                if (chosen.isWildcard && chosen.email.indexOf("*@") === 0) {
                                    composer.wildcardDomain = chosen.email.slice(2)
                                    wildcardPrefixField.text = ""
                                    composer.selectedFromEmail = chosen.email
                                    wildcardPrefixField.forceActiveFocus()
                                } else {
                                    composer.wildcardDomain = ""
                                    wildcardPrefixField.text = ""
                                    composer.selectedFromEmail = chosen.email
                                }
                                composer.dirty = true
                            }
                        }
                    }

                    RowLayout {
                        visible: composer.wildcardDomain.length > 0
                        spacing: 2
                        Controls.TextField {
                            id: wildcardPrefixField
                            implicitWidth: 130
                            placeholderText: "alias"
                            onTextChanged: {
                                var pfx = text.trim()
                                if (composer.wildcardDomain.length > 0) {
                                    composer.selectedFromEmail = pfx.length > 0
                                        ? (pfx + "@" + composer.wildcardDomain)
                                        : ("*@" + composer.wildcardDomain)
                                    composer.dirty = true
                                }
                            }
                        }
                        Controls.Label {
                            text: "@" + composer.wildcardDomain
                            font.bold: true
                        }
                    }
                }

                Controls.Label { text: "To:"; font.bold: true }
                Controls.TextField {
                    id: toField
                    Layout.fillWidth: true
                    placeholderText: "recipient@example.com, Name <other@example.com>"
                    onTextChanged: {
                        composer.dirty = true
                        composer.updateAutocomplete(text)
                    }
                }
                RowLayout {
                    spacing: 4
                    Controls.Button {
                        text: "CC / BCC"
                        flat: true
                        checkable: true
                        checked: composer.showCcBcc
                        onClicked: composer.showCcBcc = !composer.showCcBcc
                    }
                    Controls.Button {
                        text: "Reply-To"
                        flat: true
                        checkable: true
                        checked: composer.showReplyTo
                        onClicked: composer.showReplyTo = !composer.showReplyTo
                    }
                }

                // Live encrypted contact autocomplete suggestions
                Item { visible: composer.autocompleteSuggestions.length > 0 }
                Flow {
                    visible: composer.autocompleteSuggestions.length > 0
                    Layout.fillWidth: true
                    Layout.columnSpan: 2
                    spacing: 4
                    Repeater {
                        model: composer.autocompleteSuggestions
                        delegate: Controls.Button {
                            required property var modelData
                            text: (modelData.name ? modelData.name + " <" + modelData.email + ">" : modelData.email)
                            icon.name: "user-identity"
                            font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                            implicitHeight: 26
                            onClicked: composer.applyAutocomplete(modelData)
                        }
                    }
                }

                Controls.Label { visible: composer.showCcBcc; text: "CC:"; font.bold: true }
                Controls.TextField {
                    id: ccField
                    visible: composer.showCcBcc
                    Layout.fillWidth: true
                    Layout.columnSpan: 2
                    placeholderText: "Carbon copy recipients…"
                    onTextChanged: composer.dirty = true
                }

                Controls.Label { visible: composer.showCcBcc; text: "BCC:"; font.bold: true }
                Controls.TextField {
                    id: bccField
                    visible: composer.showCcBcc
                    Layout.fillWidth: true
                    Layout.columnSpan: 2
                    placeholderText: "Blind carbon copy recipients (hidden from headers)…"
                    onTextChanged: composer.dirty = true
                }

                Controls.Label { visible: composer.showReplyTo; text: "Reply-To:"; font.bold: true }
                Controls.TextField {
                    id: replyToField
                    visible: composer.showReplyTo
                    Layout.fillWidth: true
                    Layout.columnSpan: 2
                    placeholderText: "Optional custom Reply-To address…"
                    onTextChanged: composer.dirty = true
                }

                Controls.Label { text: "Subject:"; font.bold: true }
                Controls.TextField {
                    id: subjectField
                    Layout.fillWidth: true
                    Layout.columnSpan: 2
                    placeholderText: "Message subject…"
                    onTextChanged: composer.dirty = true
                }
            }

            Kirigami.Separator { Layout.fillWidth: true }

            // Rich Text Formatting Toolbar (visible in Rich HTML mode)
            Controls.ToolBar {
                visible: composer.isHtmlMode
                Layout.fillWidth: true

                Flow {
                    anchors.fill: parent
                    spacing: 2

                    Controls.ToolButton {
                        icon.name: "edit-undo"
                        Controls.ToolTip.text: "Undo"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.undo()
                    }
                    Controls.ToolButton {
                        icon.name: "edit-redo"
                        Controls.ToolTip.text: "Redo"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.redo()
                    }

                    Controls.ComboBox {
                        implicitWidth: 130
                        model: ["Sans Serif", "Serif", "Monospace", "Noto Sans", "DejaVu Sans", "Liberation Sans", "Georgia", "Courier New"]
                        onActivated: function(idx) { richHandler.setFontFamily(model[idx]) }
                    }

                    Controls.ComboBox {
                        implicitWidth: 66
                        model: [9, 10, 11, 12, 14, 16, 18, 22, 28]
                        currentIndex: 2
                        onActivated: function(idx) { richHandler.setFontSize(model[idx]) }
                    }

                    Controls.ToolButton {
                        icon.name: "format-text-bold"
                        checkable: true
                        checked: richHandler.bold
                        Controls.ToolTip.text: "Bold (Ctrl+B)"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.toggleBold()
                    }
                    Controls.ToolButton {
                        icon.name: "format-text-italic"
                        checkable: true
                        checked: richHandler.italic
                        Controls.ToolTip.text: "Italic (Ctrl+I)"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.toggleItalic()
                    }
                    Controls.ToolButton {
                        icon.name: "format-text-underline"
                        checkable: true
                        checked: richHandler.underline
                        Controls.ToolTip.text: "Underline (Ctrl+U)"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.toggleUnderline()
                    }
                    Controls.ToolButton {
                        icon.name: "format-text-strikethrough"
                        checkable: true
                        checked: richHandler.strikeOut
                        Controls.ToolTip.text: "Strikethrough"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.toggleStrikeOut()
                    }
                    Controls.ToolButton {
                        icon.name: "format-text-code"
                        Controls.ToolTip.text: "Inline Code"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.insertInlineCode()
                    }

                    // Quick Text Colors
                    Controls.ToolButton {
                        icon.name: "format-text-color"
                        Controls.ToolTip.text: "Text Color"
                        Controls.ToolTip.visible: hovered
                        onClicked: textColorMenu.open()
                        Controls.Menu {
                            id: textColorMenu
                            popupType: Controls.Popup.Item
                            Controls.MenuItem { text: "Default"; onTriggered: richHandler.setTextColor(Kirigami.Theme.textColor) }
                            Controls.MenuItem { text: "Crimson Red"; onTriggered: richHandler.setTextColor("#c0392b") }
                            Controls.MenuItem { text: "Ocean Blue"; onTriggered: richHandler.setTextColor("#2980b9") }
                            Controls.MenuItem { text: "Forest Green"; onTriggered: richHandler.setTextColor("#27ae60") }
                            Controls.MenuItem { text: "Amber Orange"; onTriggered: richHandler.setTextColor("#d35400") }
                            Controls.MenuItem { text: "Muted Gray"; onTriggered: richHandler.setTextColor("#7f8c8d") }
                        }
                    }

                    // Quick Highlight Colors
                    Controls.ToolButton {
                        icon.name: "format-fill-color"
                        Controls.ToolTip.text: "Highlight Color"
                        Controls.ToolTip.visible: hovered
                        onClicked: highlightMenu.open()
                        Controls.Menu {
                            id: highlightMenu
                            popupType: Controls.Popup.Item
                            Controls.MenuItem { text: "No Highlight"; onTriggered: richHandler.setHighlightColor("transparent") }
                            Controls.MenuItem { text: "Yellow"; onTriggered: richHandler.setHighlightColor("#fff3a8") }
                            Controls.MenuItem { text: "Mint"; onTriggered: richHandler.setHighlightColor("#c8f7dc") }
                            Controls.MenuItem { text: "Sky"; onTriggered: richHandler.setHighlightColor("#cce5ff") }
                            Controls.MenuItem { text: "Rose"; onTriggered: richHandler.setHighlightColor("#ffd6e0") }
                        }
                    }

                    Controls.ToolButton {
                        icon.name: "format-justify-left"
                        Controls.ToolTip.text: "Align Left"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.setAlignment(Qt.AlignLeft)
                    }
                    Controls.ToolButton {
                        icon.name: "format-justify-center"
                        Controls.ToolTip.text: "Align Center"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.setAlignment(Qt.AlignHCenter)
                    }
                    Controls.ToolButton {
                        icon.name: "format-justify-right"
                        Controls.ToolTip.text: "Align Right"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.setAlignment(Qt.AlignRight)
                    }

                    Controls.ToolButton {
                        icon.name: "format-list-unordered"
                        Controls.ToolTip.text: "Bullet List"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.insertBulletList()
                    }
                    Controls.ToolButton {
                        icon.name: "format-list-ordered"
                        Controls.ToolTip.text: "Numbered List"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.insertNumberedList()
                    }
                    Controls.ToolButton {
                        icon.name: "format-text-blockquote"
                        Controls.ToolTip.text: "Blockquote"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.insertBlockquote()
                    }
                    Controls.ToolButton {
                        icon.name: "insert-link"
                        Controls.ToolTip.text: "Insert Link"
                        Controls.ToolTip.visible: hovered
                        onClicked: linkDialog.open()
                    }
                    Controls.ToolButton {
                        icon.name: "insert-horizontal-rule"
                        Controls.ToolTip.text: "Horizontal Rule"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.insertHorizontalRule()
                    }
                    Controls.ToolButton {
                        icon.name: "draw-eraser"
                        Controls.ToolTip.text: "Clear Formatting"
                        Controls.ToolTip.visible: hovered
                        onClicked: richHandler.clearFormatting()
                    }
                }
            }

            // Body Editor with Drag-and-Drop Attachment Zone
            Item {
                Layout.fillWidth: true
                Layout.fillHeight: true

                Controls.ScrollView {
                    id: composerBodyScroll
                    anchors.fill: parent
                    clip: true
                    Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

                    Controls.TextArea {
                        id: bodyArea
                        rightPadding: 20
                        wrapMode: TextEdit.Wrap
                        textFormat: composer.isHtmlMode ? TextEdit.RichText : TextEdit.PlainText
                        placeholderText: "Write your message here… (Drop files anywhere to attach)"
                        selectByMouse: true
                        persistentSelection: true
                        onTextChanged: composer.dirty = true
                    }
                }

                DropArea {
                    id: fileDropArea
                    anchors.fill: parent
                    onDropped: function(drop) {
                        if (drop.hasUrls) {
                            for (var i = 0; i < drop.urls.length; i++) {
                                composer.addAttachmentFromUrl(drop.urls[i].toString(), false)
                            }
                        }
                    }

                    Rectangle {
                        anchors.fill: parent
                        visible: fileDropArea.containsDrag
                        color: Qt.rgba(0.18, 0.52, 0.85, 0.16)
                        border.color: Kirigami.Theme.highlightColor
                        border.width: 2

                        Controls.Label {
                            anchors.centerIn: parent
                            text: "Drop files here to attach"
                            font.bold: true
                            font.pointSize: 14
                        }
                    }
                }
            }

            // Attachments Bar
            Rectangle {
                visible: composer.attachmentsList.length > 0
                Layout.fillWidth: true
                implicitHeight: attFlow.implicitHeight + 16
                color: Kirigami.Theme.alternateBackgroundColor

                Flow {
                    id: attFlow
                    anchors.fill: parent
                    anchors.margins: 8
                    spacing: 6

                    Repeater {
                        model: composer.attachmentsList
                        delegate: Rectangle {
                            required property var modelData
                            required property int index
                            radius: 4
                            color: Kirigami.Theme.backgroundColor
                            border.color: Kirigami.Theme.disabledTextColor
                            implicitHeight: 28
                            implicitWidth: chipRow.implicitWidth + 12

                            RowLayout {
                                id: chipRow
                                anchors.centerIn: parent
                                spacing: 4
                                Kirigami.Icon {
                                    source: modelData.is_inline ? "insert-image" : "mail-attachment"
                                    Layout.preferredWidth: 14
                                    Layout.preferredHeight: 14
                                }
                                Controls.Label {
                                    text: modelData.filename + " (" + composer.formatSize(modelData.size_bytes) + ")"
                                    font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                                }
                                Controls.ToolButton {
                                    icon.name: "dialog-close"
                                    implicitWidth: 20
                                    implicitHeight: 20
                                    onClicked: composer.removeAttachment(index)
                                }
                            }
                        }
                    }
                }
            }

            // Bottom Status Footer
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: 28
                color: Kirigami.Theme.alternateBackgroundColor

                RowLayout {
                    anchors.fill: parent
                    anchors.leftMargin: 10
                    anchors.rightMargin: 10
                    Controls.Label {
                        text: composer.autoSaveStatus.length > 0
                              ? composer.autoSaveStatus
                              : (composer.dirty ? "Unsaved changes (auto-saves encrypted every 30s)" : "Ready")
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: 0.75
                    }
                    Item { Layout.fillWidth: true }
                    Controls.Label {
                        visible: composer.attachmentsList.length > 0
                        text: composer.attachmentsList.length + " attachment(s) · " + composer.formatSize(composer.totalAttachmentSize())
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: 0.75
                    }
                    Controls.Label {
                        text: " · Ctrl+Enter to Send"
                        font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                        opacity: 0.6
                    }
                }
            }
        }
    }
}
