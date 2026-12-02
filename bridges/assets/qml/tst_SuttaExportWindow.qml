import QtQuick
import QtTest

import com.profoundlabs.simsapa

// The "Export page as..." window: the content default and the distinct-texts
// rule, the request it builds from the page state, and the result handling
// behind its "initiated here" guard. The bridge stub answers
// sutta_page_export_background() with a saved mn10_pli_ms.html.
TestCase {
    id: test_case
    name: "SuttaExportWindow"
    when: windowShown

    property var win: null

    Component {
        id: window_component
        SuttaExportWindow {}
    }

    SignalSpy {
        id: hidden_spy
        signalName: "export_finished_hidden"
    }

    function page_state(layout, shown_uids) {
        return JSON.stringify({
            opened_uid: "mn10/pli/ms",
            shown_uids: shown_uids,
            layout: layout,
            show_references: true,
            romanize_thai_pali: false,
            pali_font: { family_kind: "sans", size_percent: 100, line_height_percent: 150, bold: false, italic: false },
            translation_font: { family_kind: "serif", size_percent: 100, line_height_percent: 150, bold: false, italic: false },
            author_ink_colors: { pali: "#333333" },
            author_bg_colors: {},
        });
    }

    function init() {
        test_case.win = createTemporaryObject(window_component, test_case);
        verify(test_case.win !== null);
        hidden_spy.target = test_case.win;
        hidden_spy.clear();
    }

    function cleanup() {
        if (test_case.win) {
            test_case.win.is_exporting = false;
            test_case.win.close();
        }
    }

    function test_single_text_has_no_translations_choice() {
        win.show_export_window(page_state("solo", ["mn10/pli/ms"]), false);
        compare(win.shows_translations, false);
        compare(win.with_translations_chosen, false);
        compare(win.layout_label, "Solo");
        let req = JSON.parse(win.build_request_json());
        compare(req.with_translations, false);
        compare(req.opened_uid, "mn10/pli/ms");
    }

    function test_translations_shown_are_the_default() {
        win.show_export_window(page_state("sidebyside", ["mn10/pli/ms", "mn10/en/sujato"]), false);
        compare(win.shows_translations, true);
        compare(win.with_translations_chosen, true);
        compare(win.layout_label, "Columns");
    }

    function test_repeated_pali_counts_once() {
        win.show_export_window(page_state("linebyline", ["mn10/pli/ms"]), false);
        compare(win.shows_translations, false);
        win.show_export_window(page_state("linebyline", ["mn10/pli/ms", "mn10/en/sujato", "mn10/pli/ms"]), false);
        compare(win.distinct_shown_uids.length, 2);
        compare(win.layout_label, "Lines");
    }

    function test_request_formats_in_list_order_and_theme() {
        win.show_export_window(page_state("solo", ["mn10/pli/ms"]), true);
        compare(win.checked_formats.length, 0);
        win.set_format_checked("docx", true);
        win.set_format_checked("html", true);
        win.set_format_checked("md", true);
        win.set_format_checked("md", false);
        let req = JSON.parse(win.build_request_json());
        compare(req.formats, ["html", "docx"]);
        compare(req.light_theme, false);
        compare(req.show_references, true);
        compare(req.author_ink_colors.pali, "#333333");
    }

    function test_formats_reset_on_each_open() {
        win.show_export_window(page_state("solo", ["mn10/pli/ms"]), false);
        win.set_format_checked("org", true);
        win.close();
        win.show_export_window(page_state("solo", ["mn10/pli/ms"]), false);
        compare(win.checked_formats.length, 0);
    }

    function test_result_not_initiated_here_is_ignored() {
        win.show_export_window(page_state("solo", ["mn10/pli/ms"]), false);
        SuttaBridge.suttaPageExportReady('{"saved": ["x.html"], "failed": []}');
        compare(win.is_exporting, false);
        compare(hidden_spy.count, 0);
    }

    function test_result_of_another_export_is_ignored() {
        win.show_export_window(page_state("solo", ["mn10/pli/ms"]), false);
        win.set_format_checked("html", true);
        win.pending_request_json = win.build_request_json();
        win.start_export();
        verify(win.export_id !== "");
        // Another reader window's export reports on the same bridge signal.
        SuttaBridge.suttaPageExportReady('{"export_id": "other", "saved": ["x.html"], "failed": []}');
        compare(win.is_exporting, true);
        win.close();
        hidden_spy.wait(2000);
        compare(win.is_exporting, false);
        compare(hidden_spy.signalArguments[0][0], "Exported as: mn10_pli_ms.html");
    }

    function test_result_goes_to_the_reader_when_closed() {
        win.show_export_window(page_state("solo", ["mn10/pli/ms"]), false);
        win.set_format_checked("html", true);
        win.pending_request_json = win.build_request_json();
        win.start_export();
        compare(win.is_exporting, true);
        win.close();
        hidden_spy.wait(2000);
        compare(win.is_exporting, false);
        compare(hidden_spy.signalArguments[0][0], "Exported as: mn10_pli_ms.html");
    }

    function test_result_message_lists_failures() {
        let msg = win.result_message(win.parse_result('{"saved": ["a.md"], "failed": [{"name": "a.docx", "error": "disk full"}]}'));
        compare(msg, "Exported as: a.md\n\nExport failed: a.docx (disk full)");
        compare(win.result_message(win.parse_result('{"saved": [], "failed": []}')), "Export failed: No files saved");
        compare(win.result_message(win.parse_result("not json")), "Export failed: the result could not be read.");
    }
}
