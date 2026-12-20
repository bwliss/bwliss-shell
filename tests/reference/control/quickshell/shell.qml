// Tiny control fixture for scripts/test-reference.sh.
// Exercises the same baseline contract as the frozen shell (desktop/settings
// IPC targets, a layer-shell bar, and a "Configure System" floating window)
// without any external helpers or live config state.
import QtQuick
import Quickshell
import Quickshell.Io
import Quickshell.Wayland

ShellRoot {
    id: root

    property string lastPage: ""

    PanelWindow {
        id: bar

        anchors {
            top: true
            left: true
            right: true
        }
        implicitHeight: 40
        color: "#1f2430"
        visible: true
        exclusiveZone: 40

        Text {
            anchors.centerIn: parent
            color: "#e6e0e9"
            text: "bwliss control bar"
            font.pixelSize: 15
        }
    }

    FloatingWindow {
        id: configure

        title: "Configure System"
        visible: false
        implicitWidth: 420
        implicitHeight: 300
        color: "#2b303b"

        Rectangle {
            anchors.fill: parent
            color: "#2b303b"

            Text {
                anchors.centerIn: parent
                color: "#e6e0e9"
                text: root.lastPage === "" ? "Configure System control" : "Configure System: " + root.lastPage
                font.pixelSize: 18
            }
        }
    }

    IpcHandler {
        target: "desktop"

        function arrange(): void {
            root.lastPage = "desktop.arrange";
        }
    }

    IpcHandler {
        target: "settings"

        function toggle(): void {
            configure.visible = !configure.visible;
        }

        function show(page: string): void {
            root.lastPage = page;
            configure.visible = true;
        }
    }
}
