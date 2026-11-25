pragma ComponentBehavior: Bound

import QtQuick
import QtQuick.Layouts
import QtQuick.Controls

// A bundle's checkbox beside a LanguageListSelector, with its description and
// size. The checkbox has the selector's polarity: it is ticked exactly when
// the bundle's language is in `selected_languages`. A tick does not change
// any state here: it emits `bundle_toggled(checked)`, and the window edits
// the selector's input text with LanguageBundleHelper.toggled_input_text().
// See LanguageBundleHelper.qml for the rule.
ColumnLayout {
    id: root

    // A bundle object from LanguageBundleHelper.parse_bundles(), or null to
    // hide the control.
    property var bundle: null
    property var selected_languages: []
    property string label_text: root.bundle ? root.bundle.title : ""
    property bool show_details: true
    property int font_point_size: 12

    // Expose the checkbox for tests.
    property alias check_box: check_box

    signal bundle_toggled(checked: bool)

    visible: root.bundle !== null
    spacing: 4

    LanguageBundleHelper { id: helper }

    function bundle_checked(): bool {
        return helper.is_bundle_checked(root.selected_languages, root.bundle ? root.bundle.language : "");
    }

    CheckBox {
        id: check_box
        text: root.label_text
        font.pointSize: root.font_point_size
        checked: root.bundle_checked()

        onToggled: {
            // A click assigns `checked` and so breaks the binding. Report the
            // user's choice, which updates the selection, then bind again to
            // the selection, the one source of truth.
            const wanted = check_box.checked;
            root.bundle_toggled(wanted);
            check_box.checked = Qt.binding(function() { return root.bundle_checked(); });
        }
    }

    Label {
        visible: root.show_details && text !== ""
        text: helper.description_text(root.bundle)
        font.pointSize: root.font_point_size
        wrapMode: Text.WordWrap
        Layout.fillWidth: true
        Layout.leftMargin: check_box.indicator ? check_box.indicator.width + check_box.spacing : 0
    }

    Label {
        visible: root.show_details && text !== ""
        text: helper.size_text(root.bundle)
        font.pointSize: root.font_point_size
        wrapMode: Text.WordWrap
        Layout.fillWidth: true
        Layout.leftMargin: check_box.indicator ? check_box.indicator.width + check_box.spacing : 0
    }
}
