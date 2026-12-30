import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.Dialog {
    id: vaultDialog
    required property var controller

    title: "Unlock Encrypted Mail Vault"
    modal: true
    closePolicy: Controls.Popup.NoAutoClose
    anchors.centerIn: parent
    width: Math.min(440, parent ? parent.width - 40 : 440)

    contentItem: ColumnLayout {
        width: vaultDialog.availableWidth
        spacing: Kirigami.Units.largeSpacing

        RowLayout {
            Layout.fillWidth: true
            spacing: Kirigami.Units.largeSpacing
            Kirigami.Icon {
                source: "lock"
                Layout.preferredWidth: Kirigami.Units.iconSizes.large
                Layout.preferredHeight: Kirigami.Units.iconSizes.large
            }
            Controls.Label {
                text: "Your local email cache and credentials are protected by an Argon2id master password."
                wrapMode: Text.Wrap
                Layout.fillWidth: true
            }
        }

        Controls.TextField {
            id: masterPassField
            Layout.fillWidth: true
            placeholderText: "Enter master password…"
            echoMode: TextInput.Password
            onAccepted: unlockBtn.clicked()
        }

        Kirigami.InlineMessage {
            id: unlockErr
            Layout.fillWidth: true
            type: Kirigami.MessageType.Error
            visible: false
            text: "Incorrect master password. Please try again."
        }
    }

    footer: Item {
        implicitWidth: vaultBtnRow.implicitWidth + Kirigami.Units.largeSpacing * 2
        implicitHeight: vaultBtnRow.implicitHeight + Kirigami.Units.largeSpacing * 2

        RowLayout {
            id: vaultBtnRow
            anchors.fill: parent
            anchors.margins: Kirigami.Units.largeSpacing
            Item { Layout.fillWidth: true }
            Controls.Button {
                id: unlockBtn
                text: "Unlock Vault"
                icon.name: "unlock"
                highlighted: true
                onClicked: {
                    unlockErr.visible = false
                    if (controller.unlockVault(masterPassField.text)) {
                        masterPassField.text = ""
                        vaultDialog.close()
                    } else {
                        unlockErr.visible = true
                        masterPassField.selectAll()
                        masterPassField.forceActiveFocus()
                    }
                }
            }
        }
    }
}
