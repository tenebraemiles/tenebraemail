import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.Page {
    id: page
    property int globalToolBarStyle: Kirigami.ApplicationHeaderStyle.None
    property var actions: null

    background: Rectangle {
        color: Kirigami.Theme.backgroundColor
    }
}
