import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Rectangle {
    id: msgRoot

    property int type: Kirigami.MessageType.Information
    property string text: ""
    property bool showCloseButton: false
    property list<QtObject> actions

    readonly property color accentColor: {
        switch (type) {
        case Kirigami.MessageType.Positive: return Kirigami.Theme.positiveTextColor
        case Kirigami.MessageType.Warning:  return Kirigami.Theme.neutralTextColor
        case Kirigami.MessageType.Error:    return Kirigami.Theme.negativeTextColor
        default:                            return Kirigami.Theme.highlightColor
        }
    }

    readonly property string iconSource: {
        switch (type) {
        case Kirigami.MessageType.Positive: return "dialog-ok-apply"
        case Kirigami.MessageType.Warning:  return "dialog-warning"
        case Kirigami.MessageType.Error:    return "dialog-warning"
        default:                            return "help-about"
        }
    }

    radius: 4
    color: Qt.rgba(accentColor.r, accentColor.g, accentColor.b, 0.14)
    border.color: Qt.rgba(accentColor.r, accentColor.g, accentColor.b, 0.55)
    border.width: 1
    implicitHeight: innerRow.implicitHeight + Kirigami.Units.largeSpacing * 2
    implicitWidth: innerRow.implicitWidth + Kirigami.Units.largeSpacing * 2

    RowLayout {
        id: innerRow
        anchors.fill: parent
        anchors.margins: Kirigami.Units.largeSpacing
        spacing: Kirigami.Units.largeSpacing

        Kirigami.Icon {
            source: msgRoot.iconSource
            color: msgRoot.accentColor
            Layout.preferredWidth: Kirigami.Units.iconSizes.small
            Layout.preferredHeight: Kirigami.Units.iconSizes.small
            Layout.alignment: Qt.AlignVCenter
        }

        Controls.Label {
            Layout.fillWidth: true
            text: msgRoot.text
            color: Kirigami.Theme.textColor
            wrapMode: Text.Wrap
        }

        Repeater {
            model: msgRoot.actions
            delegate: Controls.Button {
                required property var modelData
                text: modelData ? modelData.text : ""
                icon.name: (modelData && modelData.icon && modelData.icon.name)
                           ? modelData.icon.name
                           : (modelData && modelData.iconName ? modelData.iconName : "")
                enabled: modelData ? modelData.enabled : false
                onClicked: {
                    if (modelData) modelData.trigger()
                }
            }
        }

        Controls.ToolButton {
            visible: msgRoot.showCloseButton
            icon.name: "dialog-close"
            implicitWidth: 24
            implicitHeight: 24
            onClicked: msgRoot.visible = false
        }
    }
}
