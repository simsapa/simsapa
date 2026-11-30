//! Sutta bundles: optional downloads that come with a language selection.
//!
//! A bundle (the Thai Tipiṭaka) is linked to one language (`th`): selecting
//! the language downloads the bundle too, and removing the language removes
//! it. A bundle can hold records of more than one language (the Thai
//! translations and the Siam Rath Pāli in Thai script), and ships its own
//! fulltext index folders, `index/suttas/<lang>.<bundle>/`, beside the
//! language's own `index/suttas/<lang>/`.
//!
//! `SUTTA_BUNDLES` is the only place the bundle's facts are written. Removal,
//! the index folder of a record, and the related-text source preference all
//! read it. See docs/thai-tipitaka-bundle.md.

pub struct SuttaBundle {
    /// The bundle code, used in the archive name (`suttas_bundle_<code>`) and
    /// in the index folder names (`<lang>.<code>`).
    pub code: &'static str,
    /// The language whose selection brings the bundle.
    pub language: &'static str,
    /// The `(language, source_uid)` pairs of the bundle's records.
    pub sources: &'static [(&'static str, &'static str)],
}

pub const SUTTA_BUNDLES: &[SuttaBundle] = &[SuttaBundle {
    code: "thai_tipitaka",
    language: "th",
    sources: &[("pli", "siam"), ("th", "royal"), ("th", "mcu"), ("th", "mbu")],
}];

/// The bundle that selecting `lang` brings with it.
pub fn bundle_for_language(lang: &str) -> Option<&'static SuttaBundle> {
    SUTTA_BUNDLES.iter().find(|b| b.language == lang)
}

/// The bundle with this code.
pub fn bundle_by_code(code: &str) -> Option<&'static SuttaBundle> {
    SUTTA_BUNDLES.iter().find(|b| b.code == code)
}

/// The bundle that holds records of this language and source.
pub fn bundle_for_source(language: &str, source_uid: &str) -> Option<&'static SuttaBundle> {
    SUTTA_BUNDLES
        .iter()
        .find(|b| b.sources.iter().any(|&(l, s)| l == language && s == source_uid))
}

/// Whether records of this language and source belong to a bundle.
pub fn is_bundle_source(language: &str, source_uid: &str) -> bool {
    bundle_for_source(language, source_uid).is_some()
}

impl SuttaBundle {
    /// The distinct languages of the bundle's records, in table order.
    pub fn languages(&self) -> Vec<&'static str> {
        let mut out: Vec<&'static str> = Vec::new();
        for &(l, _) in self.sources {
            if !out.contains(&l) {
                out.push(l);
            }
        }
        out
    }

    /// The bundle's sources for one language.
    pub fn sources_for_language(&self, lang: &str) -> Vec<&'static str> {
        self.sources.iter().filter(|&&(l, _)| l == lang).map(|&(_, s)| s).collect()
    }

    /// The bundle's index folder names, one per language of its records
    /// (`th.thai_tipitaka`, `pli.thai_tipitaka`).
    pub fn index_folders(&self) -> Vec<String> {
        self.languages().into_iter().map(|l| bundle_index_folder(self, l)).collect()
    }
}

/// The records that removing `lang` deletes besides its own
/// (`language = lang`): the `(language, source_uid)` pairs of its bundle under
/// other languages (for `th`, the Siam Rath `pli/siam`).
pub fn removal_other_language_sources(lang: &str) -> Vec<(&'static str, &'static str)> {
    match bundle_for_language(lang) {
        Some(b) => b.sources.iter().copied().filter(|&(l, _)| l != lang).collect(),
        None => Vec::new(),
    }
}

/// The `index/suttas/` folders that removing `lang` makes obsolete: the
/// language's own and its bundle's (`th`, `th.thai_tipitaka`,
/// `pli.thai_tipitaka`).
pub fn removal_index_folders(lang: &str) -> Vec<String> {
    let mut out = vec![lang.to_string()];
    if let Some(b) = bundle_for_language(lang) {
        out.extend(b.index_folders());
    }
    out
}

/// The index folder of a bundle's records of one language: `<lang>.<code>`.
pub fn bundle_index_folder(bundle: &SuttaBundle, lang: &str) -> String {
    format!("{}.{}", lang, bundle.code)
}

/// The `index/suttas/` folder a record is indexed in: its bundle's folder when
/// its source belongs to a bundle, else the language's own folder. Each record
/// is in exactly one folder.
pub fn index_folder_for_record(language: &str, source_uid: &str) -> String {
    match bundle_for_source(language, source_uid) {
        Some(b) => bundle_index_folder(b, language),
        None => language.to_string(),
    }
}

/// Whether two `<lang>/<source>` pairs (`pli/siam`, `th/mbu`) both belong to
/// one bundle, whatever their language.
pub fn same_bundle(lang_source_a: &str, lang_source_b: &str) -> bool {
    let (Some((la, sa)), Some((lb, sb))) =
        (lang_source_a.split_once('/'), lang_source_b.split_once('/'))
    else {
        return false;
    };
    match (bundle_for_source(la, sa), bundle_for_source(lb, sb)) {
        (Some(a), Some(b)) => a.code == b.code,
        _ => false,
    }
}

/// Whether two `<lang>/<source>` pairs (`th/royal`, `th/mbu`) are of the same
/// language and both belong to one bundle. Used by the related-text source
/// preference: from `mn1/th/royal` the Thai commentary `mn1.att/th/mbu`
/// ranks above the Pāli one. A bundle record of another language
/// ([`same_bundle`]) ranks next, so from `mn1/pli/siam` the Thai commentary
/// opens too, while from `mn1.att/th/mbu` the **m** button prefers a Thai
/// sutta to the Siam Rath Pāli.
pub fn same_bundle_family(lang_source_a: &str, lang_source_b: &str) -> bool {
    lang_source_a.split_once('/').map(|(l, _)| l).is_some_and(|la| {
        lang_source_b.split_once('/').is_some_and(|(lb, _)| la == lb)
    }) && same_bundle(lang_source_a, lang_source_b)
}

fn is_folder_name_part(s: &str) -> bool {
    !s.is_empty() && s.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_')
}

/// Parse an `index/suttas/` folder name: `th` → `("th", None)`,
/// `th.thai_tipitaka` → `("th", Some("thai_tipitaka"))`. Each part is a
/// non-empty `[A-Za-z0-9_-]+`, so a name from a marker file can never reach
/// outside `index/suttas/` (`..`, `/`, `\` and empty parts are refused).
pub fn parse_index_folder_name(name: &str) -> Option<(&str, Option<&str>)> {
    match name.split_once('.') {
        None => is_folder_name_part(name).then_some((name, None)),
        Some((lang, bundle)) => {
            (is_folder_name_part(lang) && is_folder_name_part(bundle)).then_some((lang, Some(bundle)))
        }
    }
}

/// A bundle as the app's `languages.json` describes it, in the `bundle`
/// object of its language's entry. The download windows show it beside the
/// language selector.
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LanguageBundleEntry {
    /// The language whose selection brings the bundle.
    pub language: String,
    pub code: String,
    pub title: String,
    pub archive_bytes: u64,
    pub installed_bytes: u64,
    /// The free space the install needs at its peak; 0 when the file does not
    /// say (a `languages.json` written before the field).
    pub peak_bytes: u64,
    /// Collection codes in canon order (`dn`, `mn`).
    pub collections: Vec<String>,
    /// The collections as names: "Dīgha and Majjhima Nikāya".
    pub collections_label: String,
}

/// The bundles described in a `languages.json` text. Entries without a
/// `bundle` object (every language but `th`, and every entry of an older
/// file) are skipped, and so is a bundle the registry does not know or one
/// whose language is not its registry language: the app could neither import
/// nor remove it.
pub fn language_bundles_from_json(languages_json: &str) -> Vec<LanguageBundleEntry> {
    let Ok(entries) = serde_json::from_str::<Vec<serde_json::Value>>(languages_json) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in &entries {
        let (Some(language), Some(bundle)) =
            (entry.get("code").and_then(|v| v.as_str()), entry.get("bundle"))
        else {
            continue;
        };
        let Some(code) = bundle.get("code").and_then(|v| v.as_str()) else { continue };
        match bundle_by_code(code) {
            Some(b) if b.language == language => {}
            _ => continue,
        }
        let collections: Vec<String> = bundle
            .get("collections")
            .and_then(|v| v.as_array())
            .map(|a| a.iter().filter_map(|c| c.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        out.push(LanguageBundleEntry {
            language: language.to_string(),
            code: code.to_string(),
            title: bundle.get("title").and_then(|v| v.as_str()).unwrap_or(code).to_string(),
            archive_bytes: bundle.get("archive_bytes").and_then(|v| v.as_u64()).unwrap_or(0),
            installed_bytes: bundle.get("installed_bytes").and_then(|v| v.as_u64()).unwrap_or(0),
            peak_bytes: bundle.get("peak_bytes").and_then(|v| v.as_u64()).unwrap_or(0),
            collections_label: collections_label(&collections),
            collections,
        });
    }
    out
}

/// The display name of a bundle collection code. The Nikāyas are named
/// without "Nikāya", which `collections_label()` adds once to the group.
fn collection_name(code: &str) -> (String, bool) {
    let nikaya = match code {
        "dn" => Some("Dīgha"),
        "mn" => Some("Majjhima"),
        "sn" => Some("Saṃyutta"),
        "an" => Some("Aṅguttara"),
        "kn" => Some("Khuddaka"),
        _ => None,
    };
    if let Some(n) = nikaya {
        return (n.to_string(), true);
    }
    let name = match code {
        "vinaya" | "vin" => "Vinaya Piṭaka".to_string(),
        "abhidhamma" | "abhi" => "Abhidhamma Piṭaka".to_string(),
        other => other.to_string(),
    };
    (name, false)
}

fn join_names(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [init @ .., last] => format!("{} and {}", init.join(", "), last),
    }
}

/// The bundle's collections as one phrase: `["dn", "mn"]` → "Dīgha and
/// Majjhima Nikāya". The Nikāyas share one "Nikāya"; other collections
/// follow under their own names. An unknown code is shown as it is.
pub fn collections_label(codes: &[String]) -> String {
    let mut nikayas = Vec::new();
    let mut others = Vec::new();
    for code in codes {
        let (name, is_nikaya) = collection_name(code);
        if is_nikaya { nikayas.push(name) } else { others.push(name) }
    }
    let mut parts = Vec::new();
    if !nikayas.is_empty() {
        parts.push(format!("{} Nikāya", join_names(&nikayas)));
    }
    parts.extend(others);
    join_names(&parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_index_folder_name() {
        assert_eq!(parse_index_folder_name("th"), Some(("th", None)));
        assert_eq!(parse_index_folder_name("pli"), Some(("pli", None)));
        assert_eq!(parse_index_folder_name("zh-hant"), Some(("zh-hant", None)));
        assert_eq!(
            parse_index_folder_name("th.thai_tipitaka"),
            Some(("th", Some("thai_tipitaka")))
        );
        for bad in ["", ".", "..", "../x", "th..x", "th.", ".th", "a/b", "a\\b", "th.a.b", "th/x.y", "th x", "ไทย"] {
            assert_eq!(parse_index_folder_name(bad), None, "{bad:?} must be refused");
        }
    }

    #[test]
    fn test_removal_plan() {
        assert_eq!(removal_other_language_sources("th"), vec![("pli", "siam")]);
        assert!(removal_other_language_sources("en").is_empty());
        assert!(removal_other_language_sources("pli").is_empty());
        assert_eq!(removal_index_folders("th"), vec!["th", "pli.thai_tipitaka", "th.thai_tipitaka"]);
        assert_eq!(removal_index_folders("en"), vec!["en"]);
        for name in removal_index_folders("th") {
            assert!(parse_index_folder_name(&name).is_some(), "{name}");
        }
    }

    #[test]
    fn test_index_folder_for_record() {
        assert_eq!(index_folder_for_record("pli", "siam"), "pli.thai_tipitaka");
        assert_eq!(index_folder_for_record("pli", "ms"), "pli");
        assert_eq!(index_folder_for_record("pli", "cst"), "pli");
        assert_eq!(index_folder_for_record("th", "royal"), "th.thai_tipitaka");
        assert_eq!(index_folder_for_record("th", "mcu"), "th.thai_tipitaka");
        assert_eq!(index_folder_for_record("th", "mbu"), "th.thai_tipitaka");
        assert_eq!(index_folder_for_record("th", "dhiranando"), "th");
        // A bundle source under another language is not the bundle's.
        assert_eq!(index_folder_for_record("en", "royal"), "en");
    }

    #[test]
    fn test_same_bundle_family() {
        assert!(same_bundle_family("th/royal", "th/mbu"));
        assert!(same_bundle_family("th/mcu", "th/royal"));
        assert!(!same_bundle_family("th/royal", "pli/siam"));
        assert!(!same_bundle_family("pli/siam", "th/mbu"));
        assert!(!same_bundle_family("en/sujato", "pli/cst"));
        assert!(!same_bundle_family("th/dhiranando", "th/royal"));
        assert!(!same_bundle_family("th", "th/royal"));
        assert!(same_bundle("pli/siam", "th/mbu"));
        assert!(same_bundle("th/royal", "th/mbu"));
        assert!(!same_bundle("pli/cst", "th/mbu"));
        assert!(!same_bundle("th/dhiranando", "pli/siam"));
        assert!(!same_bundle("th", "th/royal"));
    }

    #[test]
    fn test_bundle_lookups() {
        let b = bundle_for_language("th").expect("th has a bundle");
        assert_eq!(b.code, "thai_tipitaka");
        assert!(bundle_for_language("pli").is_none());
        assert!(bundle_for_language("en").is_none());
        assert_eq!(bundle_by_code("thai_tipitaka").map(|b| b.language), Some("th"));
        assert_eq!(b.languages(), vec!["pli", "th"]);
        assert_eq!(b.sources_for_language("th"), vec!["royal", "mcu", "mbu"]);
        assert_eq!(b.sources_for_language("pli"), vec!["siam"]);
        assert_eq!(b.index_folders(), vec!["pli.thai_tipitaka", "th.thai_tipitaka"]);
        assert!(is_bundle_source("pli", "siam"));
        assert!(!is_bundle_source("pli", "ms"));
        // Every folder name the registry produces parses back.
        for f in b.index_folders() {
            assert!(parse_index_folder_name(&f).is_some());
        }
    }

    #[test]
    fn test_collections_label() {
        let l = |c: &[&str]| collections_label(&c.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert_eq!(l(&["dn", "mn"]), "Dīgha and Majjhima Nikāya");
        assert_eq!(l(&["dn"]), "Dīgha Nikāya");
        assert_eq!(l(&["dn", "mn", "sn"]), "Dīgha, Majjhima and Saṃyutta Nikāya");
        assert_eq!(l(&["dn", "mn", "vinaya"]), "Dīgha and Majjhima Nikāya and Vinaya Piṭaka");
        assert_eq!(l(&["xyz"]), "xyz");
        assert_eq!(l(&[]), "");
    }

    #[test]
    fn test_language_bundles_from_json() {
        let json = r#"[
          {"code": "de", "name": "Deutsch", "sutta_count": 5},
          {"code": "th", "name": "ไทย", "sutta_count": 7,
           "bundle": {"code": "thai_tipitaka", "title": "Thai Tipiṭaka",
                      "archive_bytes": 10, "installed_bytes": 20, "peak_bytes": 30,
                      "counts": {"siam": 1, "royal": 2, "mcu": 3, "mbu": 4},
                      "collections": ["dn", "mn"]}},
          {"code": "en", "name": "English", "sutta_count": 1,
           "bundle": {"code": "thai_tipitaka", "title": "wrong language"}},
          {"code": "fr", "name": "Français", "sutta_count": 1,
           "bundle": {"code": "unknown_bundle"}}
        ]"#;
        let bundles = language_bundles_from_json(json);
        assert_eq!(bundles, vec![LanguageBundleEntry {
            language: "th".to_string(),
            code: "thai_tipitaka".to_string(),
            title: "Thai Tipiṭaka".to_string(),
            archive_bytes: 10,
            installed_bytes: 20,
            peak_bytes: 30,
            collections: vec!["dn".to_string(), "mn".to_string()],
            collections_label: "Dīgha and Majjhima Nikāya".to_string(),
        }]);
        // A file without bundles, and a broken file, give none.
        assert!(language_bundles_from_json(r#"[{"code": "th", "name": "ไทย", "sutta_count": 3}]"#).is_empty());
        assert!(language_bundles_from_json("not json").is_empty());
        // The compiled file parses (with or without a bundle object).
        let _ = language_bundles_from_json(crate::app_settings::LANGUAGES_JSON);
    }
}
