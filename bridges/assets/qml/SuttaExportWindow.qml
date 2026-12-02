pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls
import QtQuick.Dialogs
import QtQuick.Window

import com.profoundlabs.simsapa

// The reader's "Export page as..." window: the document formats to write
// (each checked format is one file in the chosen folder) and the content, the
// opened text alone or with the translations shown in the tab. The layout,
// the columns and the display settings come from the page as it is on screen
// (the payload of the `export-page` menu action), so the window offers no
// layout choice. Its choices are not saved: each open starts with no format
// checked and the content at its default.
//
// "Export..." asks for the folder, confirms overwriting once, and runs the
// export in the background (SuttaBridge.sutta_page_export_background), which
// reports with suttaPageExportReady. See docs/sutta-page-export.md.
//
// Declared inline in SuttaSearchWindow, a pooled window that is hidden on
// close, never destroyed, so the result signal always arrives here
// (docs/window-lifecycle-and-reuse.md §5b). When this window was closed during
// the export, the result goes to the reader through export_finished_hidden().
ApplicationWindow {
    id: root

    title: "Export Page"
    width: root.is_mobile ? Screen.desktopAvailableWidth : 520
    // Height must not be greater than the screen
    height: root.is_mobile ? Screen.desktopAvailableHeight : Math.min(560, Screen.desktopAvailableHeight)
    visible: false
    color: palette.window
    flags: Qt.Dialog

    readonly property bool is_mobile: Qt.platform.os === "android" || Qt.platform.os === "ios"
    readonly property bool is_desktop: !root.is_mobile
    readonly property int pointSize: root.is_mobile ? 16 : 12

    property int extra_top_margin: 0
    property bool is_dark: theme_helper.is_dark

    // The page's display state (the `export-page` payload, the page part of
    // SuttaExportRequest), set by show_export_window().
    property var page_state: ({})
    // The app theme when the window was opened: author colours are exported
    // only with the light theme.
    property bool app_is_dark: false

    property var checked_formats: []

    // Set while this window's export runs. It is also the "initiated here"
    // guard: suttaPageExportReady is a signal of the shared bridge.
    property bool is_exporting: false
    // The id of the running export, which its result echoes: another reader
    // window can export at the same time, on the same bridge signal.
    property string export_id: ""
    // The request of the running export, kept from the folder pick to the
    // overwrite confirmation.
    property string pending_request_json: ""
    property url pending_folder: ""

    readonly property var format_options: [
        { key: "html", label: "HTML" },
        { key: "md", label: "Markdown" },
        { key: "org", label: "Org-Mode" },
        { key: "docx", label: "Word (.docx)" },
    ]

    // The distinct texts on the page: under Repeat Pāli the column list holds
    // the Pāli more than once.
    readonly property var distinct_shown_uids: {
        let uids = (root.page_state && Array.isArray(root.page_state.shown_uids)) ? root.page_state.shown_uids : [];
        let out = [];
        for (let u of uids) {
            if (out.indexOf(u) < 0) out.push(u);
        }
        return out;
    }
    readonly property bool shows_translations: root.distinct_shown_uids.length > 1
    readonly property bool with_translations_chosen: root.shows_translations && with_translations_radio.checked
    readonly property string layout_key: (root.page_state && root.page_state.layout) ? root.page_state.layout : "solo"
    readonly property string layout_label: {
        switch (root.layout_key) {
        case "linebyline": return "Lines";
        case "sidebyside": return "Columns";
        default: return "Solo";
        }
    }
    readonly property bool has_colors: {
        let ink = (root.page_state && root.page_state.author_ink_colors) ? root.page_state.author_ink_colors : {};
        let bg = (root.page_state && root.page_state.author_bg_colors) ? root.page_state.author_bg_colors : {};
        return Object.keys(ink).length > 0 || Object.keys(bg).length > 0;
    }

    // The export finished while this window was closed: the reader shows the
    // message instead.
    signal export_finished_hidden(string message)

    ThemeHelper {
        id: theme_helper
        target_window: root
    }

    Logger { id: logger }

    AssetManager { id: screen_manager }

    function show_export_window(payload_json: string, app_is_dark: bool) {
        let state = {};
        try {
            state = JSON.parse(payload_json);
        } catch (e) {
            logger.error("SuttaExportWindow: invalid page state: " + e);
            return;
        }
        root.extra_top_margin = root.is_mobile ? SuttaBridge.get_mobile_extra_top_margin() : 0;
        root.page_state = state;
        root.app_is_dark = app_is_dark;
        // A running export keeps its choices until it reports.
        if (!root.is_exporting) {
            root.checked_formats = [];
            with_translations_radio.checked = root.shows_translations;
            this_text_radio.checked = !root.shows_translations;
        }
        root.show();
        root.raise();
        root.requestActivate();
    }

    function set_format_checked(key: string, checked: bool) {
        let formats = root.checked_formats.filter(k => k !== key);
        if (checked) formats.push(key);
        root.checked_formats = formats;
    }

    function build_request_json(): string {
        let req = Object.assign({}, root.page_state);
        // In the order of the list, not the order they were checked.
        req.formats = root.format_options.map(o => o.key).filter(k => root.checked_formats.indexOf(k) >= 0);
        req.with_translations = root.with_translations_chosen;
        req.light_theme = !root.app_is_dark;
        return JSON.stringify(req);
    }

    function export_clicked() {
        if (root.checked_formats.length === 0 || root.is_exporting) return;
        root.pending_request_json = root.build_request_json();
        export_folder_dialog.open();
    }

    function folder_accepted() {
        let folder = export_folder_dialog.selectedFolder;
        root.pending_folder = folder;
        let names = [];
        try {
            names = JSON.parse(SuttaBridge.sutta_page_export_file_names(root.pending_request_json));
        } catch (e) {
            logger.error("SuttaExportWindow: invalid file names: " + e);
        }
        let existing = names.filter(name => SuttaBridge.check_file_exists_in_folder(folder, name));
        if (existing.length > 0) {
            overwrite_dialog.file_names = existing.join(", ");
            overwrite_dialog.open();
        } else {
            root.start_export();
        }
    }

    function start_export() {
        if (root.is_exporting) return;
        let req = JSON.parse(root.pending_request_json);
        root.export_id = `${Date.now()}-${Math.floor(Math.random() * 1e9)}`;
        req.export_id = root.export_id;
        root.is_exporting = true;
        screen_manager.set_keep_screen_on("sutta_page_export", true);
        logger.info("SuttaExportWindow: export started: " + root.export_id);
        SuttaBridge.sutta_page_export_background(root.pending_folder, JSON.stringify(req));
    }

    // The export result, or null if it is not JSON.
    function parse_result(result_json: string): var {
        try {
            return JSON.parse(result_json);
        } catch (e) {
            logger.error("SuttaExportWindow: invalid export result: " + e);
            return null;
        }
    }

    function result_message(result: var): string {
        if (!result) {
            return "Export failed: the result could not be read.";
        }
        let saved = Array.isArray(result.saved) ? result.saved : [];
        let failed = Array.isArray(result.failed) ? result.failed : [];
        let lines = [];
        if (saved.length > 0) lines.push("Exported as: " + saved.join(", "));
        if (failed.length > 0) lines.push("Export failed: " + failed.map(f => `${f.name} (${f.error})`).join(", "));
        if (lines.length === 0) lines.push("Export failed: No files saved");
        return lines.join("\n\n");
    }

    Connections {
        target: SuttaBridge
        function onSuttaPageExportReady(result_json: string) {
            if (!root.is_exporting) return;
            let result = root.parse_result(result_json);
            // Another window's export. A result that cannot be read is taken:
            // waiting on would hold the screen awake for good.
            if (result && result.export_id !== root.export_id) return;
            root.is_exporting = false;
            root.export_id = "";
            screen_manager.set_keep_screen_on("sutta_page_export", false);
            root.pending_request_json = "";
            let message = root.result_message(result);
            logger.info("SuttaExportWindow: export finished: " + message);
            if (root.visible) {
                result_dialog.text = message;
                result_dialog.open();
            } else {
                root.export_finished_hidden(message);
            }
        }
    }

    FolderDialog {
        id: export_folder_dialog
        acceptLabel: "Export to Folder"
        onAccepted: root.folder_accepted()
    }

    Dialog {
        id: overwrite_dialog
        title: "Overwrite Files?"
        modal: true
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(parent.width - 40, 480)
        standardButtons: Dialog.Cancel | Dialog.Ok
        header: DialogHeader { text: overwrite_dialog.title }

        property string file_names: ""

        contentItem: Label {
            width: parent.width
            wrapMode: Text.WordWrap
            font.pointSize: root.pointSize
            text: `Already exists: ${overwrite_dialog.file_names}. Overwrite?`
        }

        onAccepted: root.start_export()
    }

    Dialog {
        id: result_dialog
        title: "Export Page"
        modal: true
        parent: Overlay.overlay
        anchors.centerIn: parent
        width: Math.min(parent.width - 40, 480)
        standardButtons: Dialog.Ok
        header: DialogHeader { text: result_dialog.title }

        property string text: ""

        contentItem: Label {
            width: parent.width
            wrapMode: Text.WordWrap
            font.pointSize: root.pointSize
            text: result_dialog.text
        }

        onClosed: root.close()
    }

    Frame {
        // Anchor to the window's contentItem, which Qt has already inset by
        // the safe-area margins (android-edge-to-edge-and-safe-areas.md, Rule 1a).
        anchors.fill: parent
        anchors.topMargin: root.extra_top_margin

        ColumnLayout {
            spacing: 0
            anchors.fill: parent
            anchors.margins: 10

            // Scrollable content area
            ScrollView {
                id: scroll_view
                Layout.fillWidth: true
                Layout.fillHeight: true
                contentWidth: availableWidth
                clip: true

                ColumnLayout {
                    width: scroll_view.availableWidth
                    spacing: 6
                    enabled: !root.is_exporting

                    Label {
                        Layout.fillWidth: true
                        wrapMode: Text.WordWrap
                        font.pointSize: root.pointSize + 2
                        font.bold: true
                        text: "Document formats"
                    }

                    Label {
                        Layout.fillWidth: true
                        wrapMode: Text.WordWrap
                        font.pointSize: root.pointSize
                        text: "Each checked format is saved as one file in the folder you choose next."
                    }

                    Repeater {
                        model: root.format_options
                        delegate: CheckBox {
                            id: format_check
                            required property var modelData
                            Layout.fillWidth: true
                            font.pointSize: root.pointSize
                            text: modelData.label
                            checked: root.checked_formats.indexOf(modelData.key) >= 0
                            onToggled: {
                                root.set_format_checked(modelData.key, format_check.checked);
                                // A click assigns `checked` and drops the binding,
                                // which the reset on the next show must reach.
                                format_check.checked = Qt.binding(() => root.checked_formats.indexOf(format_check.modelData.key) >= 0);
                            }
                        }
                    }

                    Label {
                        Layout.fillWidth: true
                        Layout.topMargin: 12
                        wrapMode: Text.WordWrap
                        font.pointSize: root.pointSize + 2
                        font.bold: true
                        text: "Content"
                    }

                    ButtonGroup { id: content_group }

                    RadioButton {
                        id: this_text_radio
                        Layout.fillWidth: true
                        font.pointSize: root.pointSize
                        text: "This text only"
                        ButtonGroup.group: content_group
                    }

                    RadioButton {
                        id: with_translations_radio
                        Layout.fillWidth: true
                        font.pointSize: root.pointSize
                        text: "With the translations shown in the tab"
                        enabled: root.shows_translations
                        ButtonGroup.group: content_group
                    }

                    Label {
                        Layout.fillWidth: true
                        Layout.leftMargin: 10
                        wrapMode: Text.WordWrap
                        font.pointSize: root.pointSize - 1
                        visible: !root.shows_translations
                        text: "The tab shows only this text. Use the column bar to add translations."
                    }

                    Label {
                        Layout.fillWidth: true
                        Layout.topMargin: 12
                        wrapMode: Text.WordWrap
                        font.pointSize: root.pointSize
                        text: `Layout: ${root.layout_label} (from the tab's display settings)`
                    }

                    Label {
                        Layout.fillWidth: true
                        Layout.leftMargin: 10
                        wrapMode: Text.WordWrap
                        font.pointSize: root.pointSize - 1
                        text: "To change the layout, the columns, the fonts or the colours, use the display settings (the cogwheel) on the page, then export again."
                    }

                    Label {
                        Layout.fillWidth: true
                        Layout.leftMargin: 10
                        wrapMode: Text.WordWrap
                        font.pointSize: root.pointSize - 1
                        visible: root.app_is_dark && root.has_colors
                        text: "Colours are left out: they are set for the dark theme."
                    }
                }
            }

            Label {
                Layout.fillWidth: true
                Layout.topMargin: 6
                visible: root.is_exporting
                wrapMode: Text.WordWrap
                font.pointSize: root.pointSize
                text: "Exporting…"
            }

            // Fixed button area at the bottom
            RowLayout {
                visible: root.is_desktop
                Layout.fillWidth: true
                Layout.topMargin: 10
                spacing: 10

                Item { Layout.fillWidth: true }

                Button {
                    // Closing does not stop a running export: the reader shows its result.
                    text: root.is_exporting ? "Close" : "Cancel"
                    onClicked: root.close()
                }

                Button {
                    text: "Export..."
                    enabled: root.checked_formats.length > 0 && !root.is_exporting
                    onClicked: root.export_clicked()
                }
            }

            ColumnLayout {
                visible: root.is_mobile
                Layout.fillWidth: true
                Layout.margins: 10
                Layout.bottomMargin: 20
                spacing: 10

                Button {
                    text: "Export..."
                    Layout.fillWidth: true
                    enabled: root.checked_formats.length > 0 && !root.is_exporting
                    onClicked: root.export_clicked()
                }

                Button {
                    // Closing does not stop a running export: the reader shows its result.
                    text: root.is_exporting ? "Close" : "Cancel"
                    Layout.fillWidth: true
                    onClicked: root.close()
                }
            }
        }
    }
}
