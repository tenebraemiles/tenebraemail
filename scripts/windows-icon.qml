import QtQuick
// Renders the app icon SVGs to PNG files, for scripts/make-windows-icon.ps1:
//     qml windows-icon.qml -- <icons folder> <output folder>
Window {
    id: win
    width: 256; height: 256
    visible: true
    color: "transparent"
    readonly property var args: Qt.application.arguments
    readonly property string iconsDir: args[args.length - 2]
    readonly property string out: args[args.length - 1]
    property var sizes: [16, 20, 24, 32, 40, 48, 64, 128, 256]
    property int index: 0
    Image {
        id: img
        width: win.sizes[win.index]; height: width
        sourceSize: Qt.size(width, height)
        // Use the bold tray-optimized drawing for small sizes (<= 24px).
        source: "file:///" + win.iconsDir + (width <= 24 ? "/tenebraemail-tray.svg" : "/tenebraemail.svg")
        onStatusChanged: if (status === Image.Ready) grabTimer.start()
    }
    Timer {
        id: grabTimer; interval: 100
        onTriggered: img.grabToImage(r => {
            r.saveToFile(win.out + "/icon-" + win.sizes[win.index] + ".png");
            if (win.index + 1 < win.sizes.length) win.index++; else Qt.quit();
        })
    }
}
