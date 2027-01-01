import QtQuick
import QtQuick.Controls as Controls

Controls.Pane {
    id: drawer
    property int edge: Qt.LeftEdge
    property bool modal: false
    property bool drawerOpen: true
    property bool handleVisible: false
    clip: true

    function open() {
        drawerOpen = true
    }

    function close() {
        drawerOpen = false
    }
}
