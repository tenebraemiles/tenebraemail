import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

Controls.ApplicationWindow {
    id: appWin

    component PageStackObj: QtObject {
        property Item initialPage: null
    }

    property Item globalDrawer: null
    readonly property PageStackObj pageStack: PageStackObj {
        id: stackObj
        onInitialPageChanged: appWin._attachInitialPage()
    }

    color: Kirigami.Theme.backgroundColor

    onGlobalDrawerChanged: _attachGlobalDrawer()
    Component.onCompleted: {
        _attachGlobalDrawer()
        _attachInitialPage()
    }

    function _attachGlobalDrawer() {
        if (!globalDrawer) return
        globalDrawer.parent = drawerHost
        globalDrawer.x = 0
        globalDrawer.y = 0
        globalDrawer.height = Qt.binding(function() { return drawerHost.height })
        globalDrawer.visible = Qt.binding(function() { return globalDrawer.drawerOpen })
        globalDrawer.z = Qt.binding(function() { return globalDrawer.modal ? 100 : 1 })
    }

    function _attachInitialPage() {
        if (!stackObj.initialPage) return
        stackObj.initialPage.parent = pageHost
        stackObj.initialPage.anchors.fill = pageHost
    }

    function showPassiveNotification(message, timeout) {
        if (!message || String(message).length === 0) return
        passiveToast.text = String(message)
        passiveToast.shown = true
        var ms = (typeof timeout === "number" && timeout > 0) ? timeout : 3000
        passiveTimer.interval = ms
        passiveTimer.restart()
    }

    Item {
        id: workspaceArea
        anchors.fill: parent

        Item {
            id: pageHost
            x: (appWin.globalDrawer && appWin.globalDrawer.drawerOpen && !appWin.globalDrawer.modal)
               ? appWin.globalDrawer.width
               : 0
            y: 0
            width: Math.max(0, workspaceArea.width - x)
            height: workspaceArea.height
        }

        // Dim scrim when the drawer is open in modal (narrow window) mode
        Rectangle {
            anchors.fill: parent
            z: 99
            color: "#66000000"
            visible: !!(appWin.globalDrawer && appWin.globalDrawer.modal && appWin.globalDrawer.drawerOpen)
            MouseArea {
                anchors.fill: parent
                onClicked: {
                    if (appWin.globalDrawer) {
                        appWin.globalDrawer.drawerOpen = false
                    }
                }
            }
        }

        Item {
            id: drawerHost
            anchors.fill: parent
            z: 100
        }
    }

    // Passive notification toast (Kirigami.ApplicationWindow.showPassiveNotification)
    Rectangle {
        id: passiveToast
        parent: Controls.Overlay.overlay
        z: 9990
        property string text: ""
        property bool shown: false

        anchors.horizontalCenter: parent ? parent.horizontalCenter : undefined
        anchors.bottom: parent ? parent.bottom : undefined
        anchors.bottomMargin: 20
        width: Math.min(Math.max(240, toastLabel.implicitWidth + 32), appWin.width - 40)
        height: toastLabel.implicitHeight + 18
        radius: 6
        color: Kirigami.Theme.alternateBackgroundColor
        border.color: Qt.rgba(Kirigami.Theme.textColor.r, Kirigami.Theme.textColor.g, Kirigami.Theme.textColor.b, 0.25)
        border.width: 1
        opacity: shown ? 0.96 : 0.0
        visible: opacity > 0.01

        Behavior on opacity {
            NumberAnimation { duration: 180; easing.type: Easing.InOutQuad }
        }

        Controls.Label {
            id: toastLabel
            anchors.centerIn: parent
            width: parent.width - 24
            horizontalAlignment: Text.AlignHCenter
            text: passiveToast.text
            color: Kirigami.Theme.textColor
            wrapMode: Text.Wrap
        }

        Timer {
            id: passiveTimer
            repeat: false
            onTriggered: passiveToast.shown = false
        }
    }
}
