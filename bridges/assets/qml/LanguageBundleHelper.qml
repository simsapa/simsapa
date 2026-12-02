import QtQuick

// The language ↔ bundle rule shared by DownloadAppdataWindow and
// SuttaLanguagesWindow. Declare an instance where needed:
// `LanguageBundleHelper { id: bundle_helper }`.
//
// A bundle linked to a language (the Thai Tipiṭaka, linked to `th`) and that
// language are one selection. The selection is the window's language input
// text: the bundle checkbox is a binding on it (`is_bundle_checked()`), a tick
// only edits the text (`toggled_input_text()`), and the download URLs are
// built from the language codes alone (`urls_for_languages()`), so the
// checkbox can never disagree with what is downloaded.
//
// Which languages have a bundle is read from the compiled languages.json
// (`AssetManager.get_language_bundles()`), and the backend's sutta_bundles.rs
// decides what a removal deletes. See docs/thai-tipitaka-bundle.md.
QtObject {
    id: helper

    // Always included, never downloaded as a language archive.
    readonly property var base_languages: ["en", "pli", "san"]

    // AssetManager.get_language_bundles() JSON → array of bundle objects.
    function parse_bundles(json_text) {
        if (!json_text) {
            return [];
        }
        try {
            const parsed = JSON.parse(json_text);
            return Array.isArray(parsed) ? parsed : [];
        } catch (e) {
            return [];
        }
    }

    // The bundle that selecting `lang` brings, or null.
    function bundle_for_language(bundles, lang) {
        for (let i = 0; i < bundles.length; i++) {
            if (bundles[i].language === lang) {
                return bundles[i];
            }
        }
        return null;
    }

    // Language codes from an input text, as LanguageListSelector parses them.
    function parse_codes(input_text) {
        const text = (input_text || "").toLowerCase().trim();
        if (text === "") {
            return [];
        }
        return text.replace(/,/g, " ").replace(/  +/g, " ").split(" ").filter(c => c !== "");
    }

    // The codes of "code|name|..." list entries.
    function codes_of(entries) {
        let codes = [];
        for (let i = 0; i < entries.length; i++) {
            codes.push(entries[i].split("|")[0]);
        }
        return codes;
    }

    // The available "code|name|count" entries whose language is not among the
    // installed entries: an installed language is offered only for removal.
    function not_installed(available, installed) {
        const installed_codes = helper.codes_of(installed);
        return available.filter(entry => installed_codes.indexOf(entry.split("|")[0]) === -1);
    }

    // The checkbox state: is the bundle's language selected?
    function is_bundle_checked(selected_languages, bundle_lang) {
        if (!selected_languages || bundle_lang === "") {
            return false;
        }
        return selected_languages.indexOf(bundle_lang) > -1;
    }

    // The language input text after the user ticks (adds the language) or
    // unticks (removes it) the bundle checkbox.
    function toggled_input_text(input_text, bundle_lang, checked) {
        let codes = parse_codes(input_text).filter(c => c !== bundle_lang);
        if (checked) {
            codes.push(bundle_lang);
        }
        return codes.join(", ");
    }

    // The archive URLs for the selected language codes: each language's
    // suttas_lang_<code>, followed by suttas_bundle_<bundle> when the language
    // brings one. `version` must already carry its `v` prefix.
    // backend_cli/src/setup.rs `setup_urls()` builds the same list.
    function urls_for_languages(github_repo, version, codes, bundles) {
        const base = `https://github.com/${github_repo}/releases/download/${version}/`;
        let urls = [];
        let seen = [];
        for (let i = 0; i < codes.length; i++) {
            const code = codes[i];
            if (code === "" || helper.base_languages.indexOf(code) > -1 || seen.indexOf(code) > -1) {
                continue;
            }
            seen.push(code);
            urls.push(`${base}suttas_lang_${code}.tar.bz2`);
            const bundle = bundle_for_language(bundles, code);
            if (bundle !== null) {
                urls.push(`${base}suttas_bundle_${bundle.code}.tar.bz2`);
            }
        }
        return urls;
    }

    // The bundles among the selected codes.
    function selected_bundles(codes, bundles) {
        let out = [];
        for (let i = 0; i < bundles.length; i++) {
            if (codes.indexOf(bundles[i].language) > -1) {
                out.push(bundles[i]);
            }
        }
        return out;
    }

    function megabytes_text(bytes) {
        return (bytes / 1000 / 1000).toFixed(1) + " MB";
    }

    // "Download: 4.4 MB, about 89.6 MB once installed", or "" when the sizes
    // are not known.
    function size_text(bundle) {
        if (!bundle) {
            return "";
        }
        let parts = [];
        if (bundle.archive_bytes > 0) {
            parts.push("Download: " + megabytes_text(bundle.archive_bytes));
        }
        if (bundle.installed_bytes > 0) {
            parts.push("about " + megabytes_text(bundle.installed_bytes) + " once installed");
        }
        return parts.join(", ");
    }

    // What the bundle holds, with its collections.
    function description_text(bundle) {
        if (!bundle) {
            return "";
        }
        let text = "";
        if (bundle.code === "thai_tipitaka") {
            text = "Siam Rath Pāli in Thai script (e.g. mn1/pli/siam), with the Royal, Mahāchula (MCU) and Mahāmakut (MBU) Thai translations and the Mahāmakut commentaries, including the Royal translations from SuttaCentral (SC confusingly calls the Royal translations Siam Rath, e.g. mn1/th/siam_rath). <b>Work in progress.</b>";
        } else {
            text = bundle.title;
        }
        if (bundle.collections_label) {
            text += " Siam Rath Pāli, MCU and MBU Thai currently includes collections: " + bundle.collections_label + ".";
        }
        return text;
    }

    // The confirmation line for removing a language that has its bundle
    // installed: "ไทย (th): SuttaCentral texts and the Thai Tipiṭaka, including
    // the Siam Rath Pāli".
    function removal_label(language_name, code, bundle) {
        const head = language_name + " (" + code + ")";
        if (!bundle) {
            return head;
        }
        let text = head + ": SuttaCentral texts and the " + bundle.title;
        if (bundle.code === "thai_tipitaka") {
            text += ", including the Siam Rath Pāli";
        }
        return text;
    }
}
