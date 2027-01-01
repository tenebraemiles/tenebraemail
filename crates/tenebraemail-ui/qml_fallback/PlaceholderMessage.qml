import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Item {
    id: phRoot

    property string text: ""
    property string explanation: ""
    property var helpfulAction: null
    component IconGroup: QtObject {
        property string name: ""
        property url source: ""
        property int width: Kirigami.Units.iconSizes.large
        property int height: Kirigami.Units.iconSizes.large
    }

    readonly property IconGroup icon: IconGroup {}

    implicitWidth: col.implicitWidth + Kirigami.Units.largeSpacing * 4
    implicitHeight: col.implicitHeight + Kirigami.Units.largeSpacing * 4

    ColumnLayout {
        id: col
        anchors.centerIn: parent
        width: Math.min(parent.width, 460)
        spacing: Kirigami.Units.largeSpacing

        Kirigami.Icon {
            visible: phRoot.icon.name.length > 0 || phRoot.icon.source.toString().length > 0
            source: phRoot.icon.source.toString().length > 0 ? phRoot.icon.source : phRoot.icon.name
            Layout.alignment: Qt.AlignHCenter
            Layout.preferredWidth: phRoot.icon.width
            Layout.preferredHeight: phRoot.icon.height
            opacity: 0.45
        }

        Kirigami.Heading {
            visible: phRoot.text.length > 0
            text: phRoot.text
            level: 2
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            opacity: 0.8
            Layout.fillWidth: true
        }

        Controls.Label {
            visible: phRoot.explanation.length > 0
            text: phRoot.explanation
            horizontalAlignment: Text.AlignHCenter
            wrapMode: Text.Wrap
            opacity: 0.65
            Layout.fillWidth: true
        }

        Controls.Button {
            visible: !!phRoot.helpfulAction
            text: phRoot.helpfulAction ? phRoot.helpfulAction.text : ""
            icon.name: (phRoot.helpfulAction && phRoot.helpfulAction.icon) ? phRoot.helpfulAction.icon.name : ""
            Layout.alignment: Qt.AlignHCenter
            onClicked: {
                if (phRoot.helpfulAction) phRoot.helpfulAction.trigger()
            }
        }
    }
}
