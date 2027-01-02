import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Dialog {
    id: dlg
    required property var controller
    property var oauthProviders: []

    title: editingId.length > 0 ? "Edit Mail Account" : "Add Mail Account (Web OAuth2 / IMAP / POP3 / JMAP)"
    modal: true
    anchors.centerIn: parent
    width: Math.min(860, parent ? parent.width - 40 : 860)
    height: Math.min(760, parent ? parent.height - 40 : 760)

    property var quickOAuthProviders: {
        var out = []
        for (var i = 0; i < oauthProviders.length; i++) {
            var p = oauthProviders[i]
            if (p && (p.id === "google" || p.id === "microsoft")) {
                out.push(p)
            }
        }
        return out
    }

    property string editingId: ""
    property bool testInProgress: false
    property string selectedOAuthProviderId: ""
    property string capturedOAuthBundleJson: ""
    property string pendingBrowserUrl: ""
    property string activeProviderHint: ""
    property bool activeProviderHasEnvClientId: false
    property bool showAdvancedOAuth: false
    property var aliasesList: []

    Connections {
        target: controller
        function onAccountsJsonChanged() {
            if (!dlg.opened || dlg.editingId.length === 0) return
            try {
                var arr = JSON.parse(controller.accountsJson)
                for (var i = 0; i < arr.length; i++) {
                    if (arr[i].id === dlg.editingId && arr[i].aliases) {
                        dlg.aliasesList = arr[i].aliases.slice()
                        return
                    }
                }
            } catch (e) {}
        }
    }

    onClosed: {
        if (controller.webAuthInProgress) {
            controller.cancelWebAuth()
        }
    }

    function openNew() {
        editingId = ""
        nameField.text = ""
        emailField.text = ""
        userField.text = ""
        passField.text = ""
        protoCombo.currentIndex = 0
        inHostField.text = ""
        inPortSpin.value = 993
        inTlsCombo.currentIndex = 0
        jmapUrlField.text = ""
        smtpHostField.text = ""
        smtpPortSpin.value = 465
        smtpTlsCombo.currentIndex = 0
        authCombo.currentIndex = 0
        selectedOAuthProviderId = ""
        oauthClientIdField.text = ""
        oauthClientSecretField.text = ""
        oauthAuthUrlField.text = ""
        oauthTokenUrlField.text = ""
        oauthScopesField.text = ""
        capturedOAuthBundleJson = ""
        pendingBrowserUrl = ""
        activeProviderHint = ""
        activeProviderHasEnvClientId = false
        showAdvancedOAuth = false
        replyToField.text = ""
        signatureArea.text = ""
        sigAboveCheck.checked = true
        popLeaveCheck.checked = true
        syncSentCheck.checked = true
        autoCheckBox.checked = true
        checkIntervalSpin.value = 5
        notificationsCheck.checked = true
        aliasesList = []
        aliasNameField.text = ""
        aliasEmailField.text = ""
        testBanner.visible = false
        open()
    }

    function openEdit(acct) {
        editingId = acct.id || ""
        nameField.text = acct.display_name || ""
        emailField.text = acct.email || ""
        userField.text = acct.username || ""
        passField.text = ""
        protoCombo.currentIndex = acct.incoming_protocol === "pop3" ? 1 : (acct.incoming_protocol === "jmap" ? 2 : 0)
        inHostField.text = acct.incoming_host || ""
        inPortSpin.value = acct.incoming_port || 993
        inTlsCombo.currentIndex = acct.incoming_tls === "start_tls" ? 1 : 0
        jmapUrlField.text = acct.jmap_url || ""
        smtpHostField.text = acct.smtp_host || ""
        smtpPortSpin.value = acct.smtp_port || 465
        smtpTlsCombo.currentIndex = acct.smtp_tls === "start_tls" ? 1 : 0
        authCombo.currentIndex = (acct.auth_method === "o_auth2" || acct.auth_method === "oauth2") ? 1 : 0
        selectedOAuthProviderId = acct.oauth_provider || ""
        oauthClientIdField.text = (acct.oauth_client_id && acct.oauth_client_id.indexOf("@") === -1)
                                  ? acct.oauth_client_id
                                  : ""
        oauthClientSecretField.text = ""
        oauthAuthUrlField.text = acct.oauth_auth_url || ""
        oauthTokenUrlField.text = acct.oauth_token_url || ""
        oauthScopesField.text = ""
        capturedOAuthBundleJson = ""
        pendingBrowserUrl = ""
        refreshProviderHint(selectedOAuthProviderId)
        showAdvancedOAuth = !activeProviderHasEnvClientId || oauthClientIdField.text.length > 0
        replyToField.text = acct.reply_to || ""
        signatureArea.text = acct.signature_plain || ""
        sigAboveCheck.checked = acct.signature_above_quote !== undefined ? acct.signature_above_quote : true
        popLeaveCheck.checked = acct.pop3_leave_on_server !== undefined ? acct.pop3_leave_on_server : true
        syncSentCheck.checked = acct.sync_sent_folder !== undefined ? acct.sync_sent_folder : true
        var intervalSecs = (acct.check_interval_secs !== undefined && acct.check_interval_secs !== null)
                           ? Number(acct.check_interval_secs)
                           : 300
        autoCheckBox.checked = intervalSecs > 0
        checkIntervalSpin.value = intervalSecs > 0 ? Math.max(1, Math.min(1440, Math.round(intervalSecs / 60))) : 5
        notificationsCheck.checked = acct.notifications_enabled !== undefined ? !!acct.notifications_enabled : true
        aliasesList = (acct.aliases && acct.aliases.length > 0) ? acct.aliases.slice() : []
        aliasNameField.text = ""
        aliasEmailField.text = ""
        testBanner.visible = false
        open()
    }

    function refreshProviderHint(providerId) {
        activeProviderHint = ""
        activeProviderHasEnvClientId = false
        for (var i = 0; i < oauthProviders.length; i++) {
            if (oauthProviders[i].id === providerId) {
                activeProviderHint = oauthProviders[i].setup_hint || ""
                activeProviderHasEnvClientId = !!oauthProviders[i].has_env_client_id
                return
            }
        }
    }

    function selectWebProvider(provider) {
        selectedOAuthProviderId = provider.id
        authCombo.currentIndex = 1 // OAuth 2.0 Web Authorization
        protoCombo.currentIndex = 0 // IMAP
        inHostField.text = provider.default_imap_host || ""
        inPortSpin.value = provider.default_imap_port || 993
        inTlsCombo.currentIndex = provider.default_imap_tls === "start_tls" ? 1 : 0
        smtpHostField.text = provider.default_smtp_host || ""
        smtpPortSpin.value = provider.default_smtp_port || 465
        smtpTlsCombo.currentIndex = provider.default_smtp_tls === "start_tls" ? 1 : 0
        oauthAuthUrlField.text = ""
        oauthTokenUrlField.text = ""
        oauthScopesField.text = ""
        if (provider.has_env_client_id) {
            oauthClientIdField.text = ""
        }
        activeProviderHint = provider.setup_hint || ""
        activeProviderHasEnvClientId = !!provider.has_env_client_id
        showAdvancedOAuth = !activeProviderHasEnvClientId
        testBanner.type = Kirigami.MessageType.Information
        testBanner.text = "Configured " + provider.name + " for Web Authorization (OAuth 2.0 + PKCE). Enter your email and click 'Sign in with Browser'."
        testBanner.visible = true
    }

    function applyAutodiscover(settings) {
        if (!settings) return
        if (settings.incoming_protocol === "pop3") {
            protoCombo.currentIndex = 1
        } else if (settings.incoming_protocol === "jmap") {
            protoCombo.currentIndex = 2
        } else if (!(protoCombo.currentIndex === 2 && settings.jmap_url && settings.jmap_url.length > 0)) {
            protoCombo.currentIndex = 0
        }

        inHostField.text = settings.incoming_host || ""
        inPortSpin.value = settings.incoming_port || 993
        inTlsCombo.currentIndex = settings.incoming_tls === "start_tls" ? 1 : 0
        jmapUrlField.text = settings.jmap_url || ""
        smtpHostField.text = settings.smtp_host || ""
        smtpPortSpin.value = settings.smtp_port || 465
        smtpTlsCombo.currentIndex = settings.smtp_tls === "start_tls" ? 1 : 0
        if (userField.text.length === 0) {
            userField.text = settings.username_hint || emailField.text
        }
        if (settings.oauth_provider_id) {
            selectedOAuthProviderId = settings.oauth_provider_id
            authCombo.currentIndex = 1
            refreshProviderHint(selectedOAuthProviderId)
        }
        testBanner.type = Kirigami.MessageType.Information
        testBanner.text = "Auto-discovered settings for " + settings.provider_name
                          + (settings.oauth_provider_id ? " (Web OAuth 2.0 recommended)" : "")
        testBanner.visible = true
    }

    function onWebAuthBrowserOpened(authorizeUrl) {
        pendingBrowserUrl = authorizeUrl
        testBanner.type = Kirigami.MessageType.Information
        testBanner.text = "Browser opened for web authorization. Complete sign-in in your browser to continue…"
        testBanner.visible = true
    }

    function onWebAuthFinished(success, tokenBundleJson, message) {
        pendingBrowserUrl = ""
        if (success && tokenBundleJson && tokenBundleJson.length > 0) {
            capturedOAuthBundleJson = tokenBundleJson
            testBanner.type = Kirigami.MessageType.Positive
            testBanner.text = message
            testBanner.visible = true
        } else {
            testBanner.type = Kirigami.MessageType.Error
            testBanner.text = message
            testBanner.visible = true
        }
    }

    function showTestResult(success, details) {
        testInProgress = false
        testBanner.type = success ? Kirigami.MessageType.Positive : Kirigami.MessageType.Error
        testBanner.text = details
        testBanner.visible = true
    }

    function effectiveSecret() {
        if (authCombo.currentIndex === 1 && capturedOAuthBundleJson.length > 0) {
            return capturedOAuthBundleJson
        }
        return passField.text
    }

    function buildAccountJson() {
        var protos = ["imap", "pop3", "jmap"]
        var tlsModes = ["implicit_tls", "start_tls"]
        var auths = ["password", "oauth2"]
        return JSON.stringify({
            id: editingId,
            display_name: nameField.text,
            email: emailField.text,
            username: userField.text,
            incoming_protocol: protos[protoCombo.currentIndex],
            incoming_host: inHostField.text,
            incoming_port: inPortSpin.value,
            incoming_tls: tlsModes[inTlsCombo.currentIndex],
            jmap_url: jmapUrlField.text,
            smtp_host: smtpHostField.text,
            smtp_port: smtpPortSpin.value,
            smtp_tls: tlsModes[smtpTlsCombo.currentIndex],
            auth_method: auths[authCombo.currentIndex],
            oauth_provider: selectedOAuthProviderId,
            oauth_client_id: oauthClientIdField.text,
            oauth_auth_url: oauthAuthUrlField.text,
            oauth_token_url: oauthTokenUrlField.text,
            reply_to: replyToField.text,
            signature_plain: signatureArea.text,
            signature_html: "",
            signature_above_quote: sigAboveCheck.checked,
            check_interval_secs: autoCheckBox.checked ? (checkIntervalSpin.value * 60) : 0,
            pop3_leave_on_server: popLeaveCheck.checked,
            sync_sent_folder: syncSentCheck.checked,
            notifications_enabled: notificationsCheck.checked,
            aliases: aliasesList
        })
    }

    ColumnLayout {
        anchors.fill: parent
        spacing: Kirigami.Units.smallSpacing

        Kirigami.InlineMessage {
            id: testBanner
            Layout.fillWidth: true
            visible: false
        }

        Controls.ScrollView {
            id: acctScrollView
            Layout.fillWidth: true
            Layout.fillHeight: true
            contentWidth: availableWidth
            Controls.ScrollBar.horizontal.policy: Controls.ScrollBar.AlwaysOff

            ColumnLayout {
                width: Math.max(240, Math.min(acctScrollView.availableWidth, acctScrollView.width - 18))
                spacing: Kirigami.Units.smallSpacing * 2

                // Quick Web Authorization Provider Bar
                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: providerBox.implicitHeight + Kirigami.Units.largeSpacing * 2
                    radius: 6
                    color: Kirigami.Theme.alternateBackgroundColor
                    border.color: Kirigami.Theme.disabledTextColor
                    border.width: 1

                    ColumnLayout {
                        id: providerBox
                        anchors.fill: parent
                        anchors.margins: Kirigami.Units.largeSpacing
                        spacing: Kirigami.Units.smallSpacing

                        RowLayout {
                            Layout.fillWidth: true
                            Kirigami.Icon {
                                source: "internet-web-browser"
                                Layout.preferredWidth: 18
                                Layout.preferredHeight: 18
                            }
                            Controls.Label {
                                text: "Quick Setup — Sign in via Web Authorization (OAuth 2.0 + PKCE)"
                                font.bold: true
                                Layout.fillWidth: true
                            }
                        }

                        Flow {
                            Layout.fillWidth: true
                            spacing: 6

                            Repeater {
                                model: dlg.quickOAuthProviders
                                delegate: Controls.Button {
                                    required property var modelData
                                    text: modelData.name
                                    icon.name: "network-server"
                                    highlighted: dlg.selectedOAuthProviderId === modelData.id && authCombo.currentIndex === 1
                                    onClicked: dlg.selectWebProvider(modelData)
                                }
                            }

                            Controls.Button {
                                text: "Custom OAuth2"
                                icon.name: "configure"
                                highlighted: dlg.selectedOAuthProviderId === "custom" && authCombo.currentIndex === 1
                                onClicked: {
                                    dlg.selectedOAuthProviderId = "custom"
                                    authCombo.currentIndex = 1
                                    dlg.activeProviderHint = "Provide your mail server's HTTPS OAuth 2.0 Authorization and Token URLs."
                                    dlg.activeProviderHasEnvClientId = false
                                    dlg.showAdvancedOAuth = true
                                }
                            }
                        }
                    }
                }

                Kirigami.FormLayout {
                    Layout.fillWidth: true

                    Controls.TextField {
                        id: nameField
                        Kirigami.FormData.label: "Display Name:"
                        placeholderText: "Ada Lovelace"
                        Layout.fillWidth: true
                    }

                    RowLayout {
                        Kirigami.FormData.label: "Email Address:"
                        Layout.fillWidth: true
                        Controls.TextField {
                            id: emailField
                            Layout.fillWidth: true
                            placeholderText: "you@gmail.com or you@outlook.com"
                        }
                        Controls.Button {
                            text: "Auto-Discover"
                            icon.name: "edit-find"
                            enabled: emailField.text.indexOf("@") > 0
                            onClicked: controller.autodiscoverProvider(emailField.text)
                        }
                    }

                    Controls.TextField {
                        id: userField
                        Kirigami.FormData.label: "Username:"
                        placeholderText: "Defaults to email address"
                        Layout.fillWidth: true
                    }

                    Controls.ComboBox {
                        id: authCombo
                        Kirigami.FormData.label: "Authentication:"
                        model: ["Password / App Password", "Web Authorization (OAuth 2.0 + PKCE)"]
                    }

                    // Password Field (only for Password auth)
                    Controls.TextField {
                        id: passField
                        visible: authCombo.currentIndex === 0
                        Kirigami.FormData.label: "Password:"
                        echoMode: TextInput.Password
                        placeholderText: dlg.editingId.length > 0 ? "(Leave blank to keep stored password)" : "Stored securely in OS Keyring"
                        Layout.fillWidth: true
                    }

                    // Web Authorization Panel (only for OAuth 2.0 auth)
                    RowLayout {
                        visible: authCombo.currentIndex === 1 && dlg.activeProviderHasEnvClientId
                        Kirigami.FormData.label: "OAuth2 App:"
                        Layout.fillWidth: true
                        spacing: Kirigami.Units.smallSpacing
                        Controls.Label {
                            text: "✓ Built-in OAuth2 Client ID configured"
                            color: Kirigami.Theme.positiveTextColor
                            font.bold: true
                            wrapMode: Text.Wrap
                            Layout.fillWidth: true
                            Layout.minimumWidth: 0
                        }
                        Controls.Button {
                            text: dlg.showAdvancedOAuth ? "Hide Advanced" : "Advanced Credentials"
                            flat: true
                            onClicked: dlg.showAdvancedOAuth = !dlg.showAdvancedOAuth
                        }
                    }

                    Controls.TextField {
                        id: oauthClientIdField
                        visible: authCombo.currentIndex === 1 && (!dlg.activeProviderHasEnvClientId || dlg.showAdvancedOAuth)
                        Kirigami.FormData.label: "OAuth2 Client ID:"
                        placeholderText: dlg.activeProviderHasEnvClientId
                                         ? "Using built-in Client ID (optional override)"
                                         : "Paste your OAuth2 App Client ID"
                        Layout.fillWidth: true
                    }

                    Controls.TextField {
                        id: oauthClientSecretField
                        visible: authCombo.currentIndex === 1 && (!dlg.activeProviderHasEnvClientId || dlg.showAdvancedOAuth)
                        Kirigami.FormData.label: "Client Secret (optional):"
                        echoMode: TextInput.Password
                        placeholderText: "Optional (enter if provider requires Desktop client secret)"
                        Layout.fillWidth: true
                    }

                    Controls.TextField {
                        id: oauthAuthUrlField
                        visible: authCombo.currentIndex === 1 && dlg.selectedOAuthProviderId === "custom"
                        Kirigami.FormData.label: "Authorization URL:"
                        placeholderText: "https://auth.example.com/oauth2/authorize"
                        Layout.fillWidth: true
                    }

                    Controls.TextField {
                        id: oauthTokenUrlField
                        visible: authCombo.currentIndex === 1 && dlg.selectedOAuthProviderId === "custom"
                        Kirigami.FormData.label: "Token Endpoint URL:"
                        placeholderText: "https://auth.example.com/oauth2/token"
                        Layout.fillWidth: true
                    }

                    Controls.TextField {
                        id: oauthScopesField
                        visible: authCombo.currentIndex === 1 && dlg.selectedOAuthProviderId === "custom"
                        Kirigami.FormData.label: "OAuth2 Scopes:"
                        placeholderText: "offline_access mail openid email"
                        Layout.fillWidth: true
                    }

                    ColumnLayout {
                        visible: authCombo.currentIndex === 1
                        Kirigami.FormData.label: "Browser Sign-In:"
                        Layout.fillWidth: true
                        spacing: 6

                        RowLayout {
                            Layout.fillWidth: true
                            Controls.Button {
                                text: controller.webAuthInProgress
                                      ? "Waiting for Browser Sign-In…"
                                      : (dlg.capturedOAuthBundleJson.length > 0
                                         ? "Re-Authorize in Browser"
                                         : "Sign in with Browser (OAuth 2.0)")
                                icon.name: "internet-web-browser"
                                highlighted: true
                                enabled: !controller.webAuthInProgress
                                onClicked: {
                                    var pid = dlg.selectedOAuthProviderId.length > 0 ? dlg.selectedOAuthProviderId : "google"
                                    controller.startWebAuth(JSON.stringify({
                                        provider_id: pid,
                                        email_hint: emailField.text,
                                        client_id: oauthClientIdField.text,
                                        client_secret: oauthClientSecretField.text.length > 0 ? oauthClientSecretField.text : null,
                                        custom_auth_url: oauthAuthUrlField.text.length > 0 ? oauthAuthUrlField.text : null,
                                        custom_token_url: oauthTokenUrlField.text.length > 0 ? oauthTokenUrlField.text : null,
                                        custom_scopes: oauthScopesField.text.length > 0 ? oauthScopesField.text : null
                                    }))
                                }
                            }

                            Controls.Button {
                                visible: controller.webAuthInProgress
                                text: "Cancel"
                                icon.name: "dialog-cancel"
                                onClicked: controller.cancelWebAuth()
                            }

                            Controls.BusyIndicator {
                                visible: controller.webAuthInProgress
                                running: controller.webAuthInProgress
                                implicitWidth: 24
                                implicitHeight: 24
                            }
                        }

                        Controls.Label {
                            visible: dlg.capturedOAuthBundleJson.length > 0
                            text: "✓ Authorized via OAuth 2.0 + PKCE (auto-refresh token ready to save to OS Keyring)"
                            color: Kirigami.Theme.positiveTextColor
                            font.bold: true
                            wrapMode: Text.Wrap
                            Layout.fillWidth: true
                        }

                        Controls.Button {
                            visible: dlg.pendingBrowserUrl.length > 0
                            text: "Browser didn't open? Click here to open sign-in URL"
                            flat: true
                            icon.name: "link"
                            onClicked: controller.openExternalUrl(dlg.pendingBrowserUrl)
                        }

                        Controls.Label {
                            visible: dlg.activeProviderHint.length > 0
                            text: dlg.activeProviderHint
                            font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                            opacity: 0.72
                            wrapMode: Text.Wrap
                            Layout.fillWidth: true
                        }
                    }

                    Kirigami.Separator {
                        Kirigami.FormData.isSection: true
                        Kirigami.FormData.label: "Incoming Server"
                    }

                    Controls.ComboBox {
                        id: protoCombo
                        Kirigami.FormData.label: "Protocol:"
                        model: ["IMAP4rev1 (Recommended)", "POP3", "JMAP (RFC 8620/8621)"]
                        onActivated: function(idx) {
                            if (idx === 0) inPortSpin.value = inTlsCombo.currentIndex === 0 ? 993 : 143
                            if (idx === 1) inPortSpin.value = inTlsCombo.currentIndex === 0 ? 995 : 110
                        }
                    }

                    Controls.TextField {
                        id: jmapUrlField
                        visible: protoCombo.currentIndex === 2
                        Kirigami.FormData.label: "JMAP Session URL:"
                        placeholderText: "https://api.fastmail.com/jmap/session"
                        Layout.fillWidth: true
                    }

                    RowLayout {
                        visible: protoCombo.currentIndex !== 2
                        Kirigami.FormData.label: "Host & Port:"
                        Layout.fillWidth: true
                        Controls.TextField {
                            id: inHostField
                            Layout.fillWidth: true
                            placeholderText: protoCombo.currentIndex === 1 ? "pop.example.com" : "imap.example.com"
                        }
                        Controls.SpinBox {
                            id: inPortSpin
                            from: 1
                            to: 65535
                            value: 993
                            editable: true
                        }
                    }

                    Controls.ComboBox {
                        id: inTlsCombo
                        visible: protoCombo.currentIndex !== 2
                        Kirigami.FormData.label: "Encryption:"
                        model: ["Implicit TLS (SSL/TLS)", "STARTTLS"]
                        onActivated: function(idx) {
                            if (protoCombo.currentIndex === 0) inPortSpin.value = idx === 0 ? 993 : 143
                            if (protoCombo.currentIndex === 1) inPortSpin.value = idx === 0 ? 995 : 110
                        }
                    }

                    Controls.CheckBox {
                        id: popLeaveCheck
                        visible: protoCombo.currentIndex === 1
                        text: "Leave messages on POP3 server after download"
                        checked: true
                    }

                    Kirigami.Separator {
                        Kirigami.FormData.isSection: true
                        Kirigami.FormData.label: "Outgoing SMTP Server"
                    }

                    RowLayout {
                        Kirigami.FormData.label: "SMTP Host & Port:"
                        Layout.fillWidth: true
                        Controls.TextField {
                            id: smtpHostField
                            Layout.fillWidth: true
                            placeholderText: "smtp.example.com"
                        }
                        Controls.SpinBox {
                            id: smtpPortSpin
                            from: 1
                            to: 65535
                            value: 465
                            editable: true
                        }
                    }

                    Controls.ComboBox {
                        id: smtpTlsCombo
                        Kirigami.FormData.label: "SMTP Encryption:"
                        model: ["Implicit TLS (Port 465)", "STARTTLS (Port 587)"]
                        onActivated: function(idx) {
                            smtpPortSpin.value = idx === 0 ? 465 : 587
                        }
                    }

                    Controls.CheckBox {
                        id: syncSentCheck
                        visible: protoCombo.currentIndex === 0
                        text: "Append sent messages to remote IMAP Sent folder"
                        checked: true
                    }

                    Kirigami.Separator {
                        Kirigami.FormData.isSection: true
                        Kirigami.FormData.label: "Automatic Mail Checking"
                    }

                    Controls.CheckBox {
                        id: autoCheckBox
                        text: "Automatically check for new messages"
                        checked: true
                    }

                    RowLayout {
                        Kirigami.FormData.label: "Check Interval:"
                        enabled: autoCheckBox.checked
                        spacing: Kirigami.Units.smallSpacing

                        Controls.SpinBox {
                            id: checkIntervalSpin
                            from: 1
                            to: 1440
                            value: 5
                            editable: true
                        }
                        Controls.Label {
                            text: "minutes (1 – 1440)"
                            opacity: 0.75
                        }
                    }

                    Controls.CheckBox {
                        id: notificationsCheck
                        Kirigami.FormData.label: "Notifications:"
                        text: "Show desktop notifications for new messages"
                        checked: true
                    }

                    Kirigami.Separator {
                        Kirigami.FormData.isSection: true
                        Kirigami.FormData.label: "Identity & Signature"
                    }

                    Controls.TextField {
                        id: replyToField
                        Kirigami.FormData.label: "Default Reply-To:"
                        placeholderText: "Optional"
                        Layout.fillWidth: true
                    }

                    Controls.TextArea {
                        id: signatureArea
                        Kirigami.FormData.label: "Signature:"
                        placeholderText: "Best regards,\nYour Name"
                        Layout.fillWidth: true
                        implicitHeight: 72
                    }

                    Controls.CheckBox {
                        id: sigAboveCheck
                        text: "Insert signature above quoted reply text"
                        checked: true
                    }

                    Kirigami.Separator {
                        Kirigami.FormData.isSection: true
                        Kirigami.FormData.label: "Sender Aliases / Identities"
                    }

                    ColumnLayout {
                        Kirigami.FormData.label: "Aliases:"
                        Layout.fillWidth: true
                        spacing: 6

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 6
                            Controls.TextField {
                                id: aliasNameField
                                Layout.preferredWidth: 160
                                placeholderText: "Display name (optional)"
                            }
                            Controls.TextField {
                                id: aliasEmailField
                                Layout.fillWidth: true
                                placeholderText: "alias@yourdomain.com"
                            }
                            Controls.Button {
                                text: "Add Alias"
                                icon.name: "list-add"
                                enabled: aliasEmailField.text.trim().indexOf("@") > 0
                                onClicked: {
                                    var em = aliasEmailField.text.trim()
                                    if (em.indexOf("@") <= 0) return
                                    var next = dlg.aliasesList.slice()
                                    for (var i = 0; i < next.length; i++) {
                                        if ((next[i].email || "").toLowerCase() === em.toLowerCase()) return
                                    }
                                    next.push({
                                        email: em,
                                        display_name: aliasNameField.text.trim(),
                                        reply_to: null,
                                        signature_plain: null,
                                        jmap_identity_id: null
                                    })
                                    dlg.aliasesList = next
                                    aliasNameField.text = ""
                                    aliasEmailField.text = ""
                                }
                            }
                        }

                        Controls.Button {
                            visible: dlg.editingId.length > 0 && (
                                protoCombo.currentIndex === 2
                                || jmapUrlField.text.trim().length > 0
                                || inHostField.text.toLowerCase().indexOf("fastmail") >= 0
                                || smtpHostField.text.toLowerCase().indexOf("fastmail") >= 0
                                || inHostField.text.toLowerCase().indexOf("messagingengine") >= 0
                            )
                            text: "Fetch Aliases from Server (Fastmail / JMAP)"
                            icon.name: "view-refresh"
                            onClicked: controller.syncAccountAliases(dlg.editingId)
                        }

                        Repeater {
                            model: dlg.aliasesList
                            delegate: RowLayout {
                                required property var modelData
                                required property int index
                                Layout.fillWidth: true
                                spacing: 6
                                Controls.Label {
                                    Layout.fillWidth: true
                                    text: (modelData.display_name && modelData.display_name.length > 0)
                                          ? (modelData.display_name + " <" + modelData.email + ">")
                                          : modelData.email
                                    elide: Text.ElideRight
                                }
                                Controls.ToolButton {
                                    icon.name: "edit-delete"
                                    Controls.ToolTip.visible: hovered
                                    Controls.ToolTip.text: "Remove alias"
                                    onClicked: {
                                        var next = dlg.aliasesList.slice()
                                        next.splice(index, 1)
                                        dlg.aliasesList = next
                                    }
                                }
                            }
                        }

                        Controls.Label {
                            visible: dlg.aliasesList.length === 0
                            text: (protoCombo.currentIndex === 2
                                   || jmapUrlField.text.trim().length > 0
                                   || inHostField.text.toLowerCase().indexOf("fastmail") >= 0
                                   || smtpHostField.text.toLowerCase().indexOf("fastmail") >= 0)
                                  ? "Fastmail / JMAP accounts (including custom domains) automatically discover aliases and wildcard domains on sync, or you can add aliases manually above."
                                  : "Add any email aliases for this account above to choose them in the Composer and auto-select them on Reply."
                            font.pointSize: Kirigami.Theme.smallFont.pointSize > 0 ? Kirigami.Theme.smallFont.pointSize : 9
                            opacity: 0.7
                            wrapMode: Text.Wrap
                            Layout.fillWidth: true
                        }
                    }
                }
            }
        }

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.smallSpacing

            Controls.Button {
                text: dlg.testInProgress ? "Testing…" : "Test Connection"
                icon.name: "network-connect"
                enabled: !dlg.testInProgress && !controller.webAuthInProgress
                onClicked: {
                    dlg.testInProgress = true
                    testBanner.visible = false
                    controller.testAccountJson(dlg.buildAccountJson(), dlg.effectiveSecret())
                }
            }

            Item { Layout.fillWidth: true }

            Controls.Button {
                text: "Cancel"
                onClicked: dlg.close()
            }

            Controls.Button {
                text: "Save Account"
                icon.name: "dialog-ok-apply"
                highlighted: true
                onClicked: {
                    if (controller.saveAccountJson(dlg.buildAccountJson(), dlg.effectiveSecret())) {
                        dlg.close()
                    }
                }
            }
        }
    }
}
