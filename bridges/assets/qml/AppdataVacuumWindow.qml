pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import QtQuick.Window

// Shown at startup while appdata.sqlite3 is compacted after a sutta language
// removal (the vacuum_appdata.txt marker). The work runs on a C++ worker
// thread in cpp/gui.cpp, which waits on this window's event loop and destroys
// the window when the work ends; the window itself only shows the message.
// It refuses to close meanwhile: the database is replaced at the end, and
// nothing else may open it before that.
ApplicationWindow {
    id: root

    title: "Freeing Disk Space"
    width: is_mobile ? Screen.desktopAvailableWidth : 520
    height: is_mobile ? Screen.desktopAvailableHeight : 220
    visible: true
    color: palette.window
    flags: Qt.Dialog
    modality: Qt.ApplicationModal

    readonly property bool is_mobile: Qt.platform.os === "android" || Qt.platform.os === "ios"
    readonly property int pointSize: is_mobile ? 16 : 12

    onClosing: function(close) {
        close.accepted = false;
    }

    ColumnLayout {
        anchors.fill: parent
        anchors.margins: 16
        spacing: 12

        Item { Layout.fillHeight: true }

        Label {
            text: "Freeing disk space…"
            font.pointSize: root.pointSize
            font.bold: true
            wrapMode: Text.WordWrap
            Layout.fillWidth: true
        }

        Label {
            text: "The removed texts left unused space in the database. It is returned to the device once, now. This can take a minute."
            font.pointSize: root.pointSize - 2
            wrapMode: Text.WordWrap
            Layout.fillWidth: true
        }

        ProgressBar {
            indeterminate: true
            Layout.fillWidth: true
        }

        Item { Layout.fillHeight: true }
    }
}
