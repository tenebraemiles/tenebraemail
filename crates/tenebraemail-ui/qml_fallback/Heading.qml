import QtQuick
import QtQuick.Controls as Controls
import org.kde.kirigami as Kirigami

Controls.Label {
    id: heading
    property int level: 1
    property int type: 0

    color: Kirigami.Theme.textColor
    font.pointSize: {
        var base = Kirigami.Theme.defaultFont.pointSize > 0 ? Kirigami.Theme.defaultFont.pointSize : 10
        switch (level) {
        case 1: return Math.round(base * 1.45)
        case 2: return Math.round(base * 1.28)
        case 3: return Math.round(base * 1.15)
        case 4: return Math.round(base * 1.05)
        default: return base
        }
    }
    font.weight: level <= 2 ? Font.Medium : Font.DemiBold
}
