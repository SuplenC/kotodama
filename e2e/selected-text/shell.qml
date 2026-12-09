// The default menu, logging each row's Extension and title as it opens and
// once a change to the rows is over, and its Action panel, so the test can
// tell the Selected text's rows from the others.
import QtQuick
import Quickshell
import Kotodama

ShellRoot {
    KotodamaMenu {
        id: menu
        menuWidth: 560
        top: 40
        maxRows: 6
        fontFamily: "DejaVu Sans"

        onFocusedChanged: {
            console.log("focused: " + focused);
            if (focused)
                Qt.callLater(menu.logRows);
        }
        onActionsChanged: {
            if (menu.actions.length > 0)
                console.log("actions: " + menu.actions.map(action => (action.group !== "" ? action.group + "/" : "") + action.title).join(", "));
            else
                console.log("actions closed");
        }

        // The rows, as `rows: [calculator: 143,636 | kotodama: +475,237 -331,601]`.
        function logRows() {
            const rows = [];
            for (let row = 0; row < menu.search.rowCount(); row++) {
                const index = menu.search.index(row, 0);
                // 0x104 is the Extension role, 0x100 the title role.
                rows.push(menu.search.data(index, 0x104) + ": " + menu.search.data(index, 0x100));
            }
            console.log("rows: [" + rows.join(" | ") + "]");
        }

        Connections {
            target: menu.search
            function onConnectedChanged() {
                console.log("connected: " + menu.search.connected);
            }
            function onRowsInserted() {
                Qt.callLater(menu.logRows);
            }
            function onRowsRemoved() {
                Qt.callLater(menu.logRows);
            }
            function onDataChanged() {
                Qt.callLater(menu.logRows);
            }
        }
    }
}
