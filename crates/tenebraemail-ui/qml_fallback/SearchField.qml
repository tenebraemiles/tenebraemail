import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.TextField {
    id: searchField
    property bool delaySearch: false
    property bool autoAccept: true

    leftPadding: 28
    rightPadding: text.length > 0 ? 28 : 8
    selectByMouse: true

    Keys.onEscapePressed: {
        if (text.length > 0) {
            clear()
        } else {
            event.accepted = false
        }
    }

    Kirigami.Icon {
        source: "edit-find"
        anchors.left: parent.left
        anchors.leftMargin: 7
        anchors.verticalCenter: parent.verticalCenter
        width: 14
        height: 14
        opacity: 0.65
    }

    Controls.ToolButton {
        visible: searchField.text.length > 0
        icon.name: "edit-clear"
        anchors.right: parent.right
        anchors.rightMargin: 2
        anchors.verticalCenter: parent.verticalCenter
        implicitWidth: 22
        implicitHeight: 22
        padding: 2
        focusPolicy: Qt.NoFocus
        onClicked: {
            searchField.clear()
            searchField.forceActiveFocus()
        }
    }
}
