import QtQuick
import QtQuick.Controls as Controls
import QtQuick.Layouts
import org.kde.kirigami as Kirigami

ColumnLayout {
    id: formLayout
    spacing: 0

    default property alias content: staging.data
    property real labelColumnWidth: 130
    property bool wideMode: width >= 460

    function _recomputeLabelWidth() {
        var maxW = 90
        for (var i = 0; i < _rowLabels.length; i++) {
            var lbl = _rowLabels[i]
            if (lbl && lbl.implicitWidth > maxW) {
                maxW = lbl.implicitWidth
            }
        }
        labelColumnWidth = Math.min(185, Math.ceil(maxW) + 4)
    }

    property var _rowLabels: []

    // Hidden 0x0 staging container (kept visible:true so children's visible bindings stay live)
    Item {
        id: staging
        width: 0
        height: 0
        opacity: 0
        clip: true
        Layout.preferredWidth: 0
        Layout.preferredHeight: 0
        Layout.maximumHeight: 0
    }

    Component {
        id: sectionHeaderComp
        ColumnLayout {
            id: secRoot
            property Item field: null
            property var formData: null
            property bool isFirst: false
            spacing: Kirigami.Units.smallSpacing
            Layout.fillWidth: true
            Layout.topMargin: (field && field.visible && !isFirst) ? Kirigami.Units.largeSpacing : 0
            Layout.bottomMargin: (field && field.visible) ? Kirigami.Units.smallSpacing : 0
            Layout.maximumHeight: (field && field.visible) ? Number.POSITIVE_INFINITY : 0

            Kirigami.Separator {
                visible: !!(secRoot.field && secRoot.field.visible && !secRoot.isFirst)
                Layout.fillWidth: true
            }

            Kirigami.Heading {
                visible: !!(secRoot.field && secRoot.field.visible && secRoot.formData && secRoot.formData.label.length > 0)
                level: 4
                text: (secRoot.formData && secRoot.formData.label) ? secRoot.formData.label : ""
                Layout.fillWidth: true
                Layout.topMargin: secRoot.isFirst ? 0 : Kirigami.Units.smallSpacing
            }
        }
    }

    Component {
        id: labeledRowComp
        RowLayout {
            id: rowRoot
            property Item field: null
            property var formData: null
            property var formOwner: null
            property alias labelItem: rowLabel

            spacing: Kirigami.Units.largeSpacing
            Layout.fillWidth: true
            Layout.bottomMargin: (field && field.visible) ? Kirigami.Units.smallSpacing * 2 : 0
            Layout.maximumHeight: (field && field.visible) ? Number.POSITIVE_INFINITY : 0

            Controls.Label {
                id: rowLabel
                visible: !!(rowRoot.field && rowRoot.field.visible)
                text: (rowRoot.formData && rowRoot.formData.label) ? rowRoot.formData.label : ""
                color: Kirigami.Theme.textColor
                horizontalAlignment: Text.AlignRight
                elide: Text.ElideRight
                Layout.preferredWidth: rowRoot.formOwner ? rowRoot.formOwner.labelColumnWidth : 130
                Layout.minimumWidth: rowRoot.formOwner ? rowRoot.formOwner.labelColumnWidth : 130
                Layout.alignment: Qt.AlignRight | Qt.AlignVCenter
                onImplicitWidthChanged: {
                    if (rowRoot.formOwner) rowRoot.formOwner._recomputeLabelWidth()
                }
            }

            RowLayout {
                id: fieldContainer
                spacing: 0
                Layout.fillWidth: true
                Layout.minimumWidth: 0
                Layout.maximumHeight: (rowRoot.field && rowRoot.field.visible) ? Number.POSITIVE_INFINITY : 0

                Item {
                    id: trailingSpacer
                    Layout.fillWidth: true
                    visible: !!(rowRoot.field && rowRoot.field.visible && !rowRoot.field.Layout.fillWidth)
                }
            }

            function attachField(item) {
                if (!item) return
                item.parent = fieldContainer
                // Place field before trailingSpacer
                trailingSpacer.parent = null
                trailingSpacer.parent = fieldContainer
            }
        }
    }

    Component {
        id: fullWidthRowComp
        RowLayout {
            id: fwRoot
            property Item field: null
            spacing: 0
            Layout.fillWidth: true
            Layout.bottomMargin: (field && field.visible) ? Kirigami.Units.smallSpacing * 2 : 0
            Layout.maximumHeight: (field && field.visible) ? Number.POSITIVE_INFINITY : 0

            function attachField(item) {
                if (!item) return
                item.parent = fwRoot
            }
        }
    }

    Component.onCompleted: {
        var items = []
        for (var i = 0; i < staging.children.length; i++) {
            items.push(staging.children[i])
        }
        var labels = []
        for (var j = 0; j < items.length; j++) {
            var child = items[j]
            var fd = Kirigami.Units.formDataOf(child)
            if (fd && fd.isSection) {
                sectionHeaderComp.createObject(formLayout, {
                    field: child,
                    formData: fd,
                    isFirst: j === 0
                })
            } else if (fd && fd.label && fd.label.length > 0) {
                var row = labeledRowComp.createObject(formLayout, {
                    field: child,
                    formData: fd,
                    formOwner: formLayout
                })
                row.attachField(child)
                labels.push(row.labelItem)
            } else {
                var fw = fullWidthRowComp.createObject(formLayout, {
                    field: child
                })
                fw.attachField(child)
            }
        }
        _rowLabels = labels
        _recomputeLabelWidth()
    }
}
