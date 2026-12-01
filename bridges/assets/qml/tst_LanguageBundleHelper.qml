import QtQuick
import QtQuick.Layouts
import QtTest

// The language ↔ bundle rule (LanguageBundleHelper) and the checkbox wired to
// a LanguageListSelector as both download windows wire it. Run with
// `make qml-test`.
//
// The rig is a visible root Item: a TestCase is not visible itself, and the
// checkbox must be visible to be clicked.
Item {
    id: rig
    width: 400
    height: 600

    LanguageBundleHelper { id: helper }

    readonly property string bundles_json: JSON.stringify([{
        language: "th", code: "thai_tipitaka", title: "Thai Tipiṭaka",
        archive_bytes: 4400000, installed_bytes: 89600000,
        collections: ["dn", "mn"], collections_label: "DN, MN"
    }])
    readonly property var bundles: helper.parse_bundles(rig.bundles_json)

    // The same wiring as DownloadAppdataWindow / SuttaLanguagesWindow.
    ColumnLayout {
        width: 400

        LanguageBundleCheckBox {
            id: bundle_check
            Layout.fillWidth: true
            bundle: helper.bundle_for_language(rig.bundles, "th")
            selected_languages: selector.selected_languages
            onBundle_toggled: function(checked) {
                selector.language_input.text = helper.toggled_input_text(selector.language_input.text, "th", checked);
            }
        }

        LanguageListSelector {
            id: selector
            Layout.fillWidth: true
            model: ["de|Deutsch|5", "th|ไทย|7"]
        }
    }

    TestCase {
        id: test_case
        name: "TestLanguageBundleHelper"
        when: windowShown

        readonly property var bundles: rig.bundles

        function init() {
            selector.language_input.text = "";
        }

        function urls_from_input(): var {
            return helper.urls_for_languages("r/a", "v1.0.0", helper.parse_codes(selector.language_input.text), test_case.bundles);
        }

        readonly property var both_urls: [
            "https://github.com/r/a/releases/download/v1.0.0/suttas_lang_th.tar.bz2",
            "https://github.com/r/a/releases/download/v1.0.0/suttas_bundle_thai_tipitaka.tar.bz2",
        ]

        function test_parse_bundles() {
            compare(test_case.bundles.length, 1);
            compare(helper.parse_bundles("").length, 0);
            compare(helper.parse_bundles("not json").length, 0);
            compare(helper.parse_bundles("{}").length, 0);
            compare(helper.bundle_for_language(test_case.bundles, "de"), null);
        }

        function test_toggled_input_text() {
            compare(helper.toggled_input_text("de", "th", true), "de, th");
            compare(helper.toggled_input_text("de, th", "th", true), "de, th");
            compare(helper.toggled_input_text("th, de", "th", false), "de");
            compare(helper.toggled_input_text("", "th", true), "th");
            compare(helper.toggled_input_text("th", "th", false), "");
        }

        function test_urls_for_languages() {
            compare(helper.urls_for_languages("r/a", "v1.0.0", ["de", "en", "th", "th"], test_case.bundles), [
                "https://github.com/r/a/releases/download/v1.0.0/suttas_lang_de.tar.bz2",
                "https://github.com/r/a/releases/download/v1.0.0/suttas_lang_th.tar.bz2",
                "https://github.com/r/a/releases/download/v1.0.0/suttas_bundle_thai_tipitaka.tar.bz2",
            ]);
            // Without a described bundle, `th` is the language archive only.
            compare(helper.urls_for_languages("r/a", "v1.0.0", ["th"], []), [
                "https://github.com/r/a/releases/download/v1.0.0/suttas_lang_th.tar.bz2",
            ]);
        }

        function test_typing_th_ticks_the_checkbox() {
            verify(bundle_check.visible);
            verify(!bundle_check.check_box.checked);
            selector.language_input.text = "de, th";
            verify(bundle_check.check_box.checked);
            selector.language_input.text = "de";
            verify(!bundle_check.check_box.checked);
        }

        function test_ticking_adds_and_unticking_removes_th() {
            selector.language_input.text = "de";
            mouseClick(bundle_check.check_box);
            compare(selector.language_input.text, "de, th");
            verify(bundle_check.check_box.checked);
            compare(selector.selected_languages, ["de", "th"]);

            mouseClick(bundle_check.check_box);
            compare(selector.language_input.text, "de");
            verify(!bundle_check.check_box.checked);

            // The binding survives the clicks: typing still drives the checkbox.
            selector.language_input.text = "th";
            verify(bundle_check.check_box.checked);
        }

        function test_urls_equal_from_either_direction() {
            selector.language_input.text = "th";
            const typed = test_case.urls_from_input();

            selector.language_input.text = "";
            mouseClick(bundle_check.check_box);
            const ticked = test_case.urls_from_input();

            compare(typed, test_case.both_urls);
            compare(ticked, test_case.both_urls);
        }

        // download_languages.txt pre-fills the input on a database upgrade.
        function test_prefilled_th_gives_both_urls() {
            selector.language_input.text = "hu, th";
            verify(bundle_check.check_box.checked);
            compare(test_case.urls_from_input(), [
                "https://github.com/r/a/releases/download/v1.0.0/suttas_lang_hu.tar.bz2",
            ].concat(test_case.both_urls));
        }

        function test_not_installed() {
            const available = ["de|Deutsch|10", "th|ไทย|20", "hu|Magyar|5"];
            const installed = ["en|English|100", "th|ไทย|20"];
            compare(helper.codes_of(installed), ["en", "th"]);
            compare(helper.not_installed(available, installed), ["de|Deutsch|10", "hu|Magyar|5"]);
            compare(helper.not_installed(available, []), available);
        }

        function test_installed_bundle_is_ticked_and_disabled() {
            selector.language_input.text = "";
            bundle_check.is_installed = true;
            verify(bundle_check.check_box.checked);
            verify(!bundle_check.check_box.enabled);
            bundle_check.is_installed = false;
            verify(!bundle_check.check_box.checked);
            verify(bundle_check.check_box.enabled);
        }

        function test_texts() {
            const b = test_case.bundles[0];
            compare(helper.size_text(b), "Download: 4.4 MB, about 89.6 MB once installed");
            verify(helper.description_text(b).indexOf("Siam Rath Pāli, MCU and MBU Thai currently includes collections: DN, MN.") > -1);
            verify(helper.description_text(b).indexOf("and the Mahāmakut commentaries") > -1);
            compare(helper.removal_label("ไทย", "th", b),
                    "ไทย (th): SuttaCentral texts and the Thai Tipiṭaka, including the Siam Rath Pāli");
            compare(helper.removal_label("Deutsch", "de", null), "Deutsch (de)");
        }
    }
}
