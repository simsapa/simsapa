//! Thai-script Pāli (the Siam Rath edition) romanized for the app's lookups:
//! a reader selection from a `/pli/siam` record, and a Thai-script query on
//! the Dictionary search page's DPD stream. Also the reader's *Romanize*
//! display option, which romanizes a `/pli/siam` record's HTML at render time
//! (`thai_pali_html_to_roman()`).
//!
//! The romanizer itself is `thai_pali::thai_pali_to_roman()`, which already
//! writes the app's `ṁ` for the niggahīta. This module adds what a lookup
//! needs on top of it: the Thai punctuation, the source rule, and the
//! Dictionary search's detection. It is kept out of `thai_pali.rs`, which the
//! alignment tool includes and which holds only what the tool shares. See
//! docs/thai-tipitaka-bundle.md: §6.1 the lookups, §6.2 the romanizer and
//! its punctuation, §6.3 the romanized reading.

use crate::thai_pali::{has_thai_script, is_thai_script_pali_uid, thai_pali_to_roman};

/// Thai-script Pāli romanized for a lookup or a gloss, `ปจฺจสฺโสสุํ` →
/// `paccassosuṁ` (the niggahīta is `ṁ`, from `thai_pali_to_roman()`). The
/// Thai punctuation that
/// `thai_pali_to_roman()` keeps is replaced: `ฯ` (paiyannoi, which ends a
/// phrase and writes `pa` for peyyāla as `ปฯ`) and the section marks `๚` `๛`
/// become `.`, as in Roman Pāli (`sutaṁ.`, `pa.`); `ๆ` and `๏` become a
/// space. Surrounding whitespace is trimmed.
pub fn thai_pali_query_to_roman(text: &str) -> String {
    let punctuated: String = text
        .chars()
        .map(|c| match c {
            'ฯ' | '๚' | '๛' => '.',
            'ๆ' | '๏' => ' ',
            _ => c,
        })
        .collect();
    thai_pali_to_roman(&punctuated).trim().to_string()
}

/// Thai-script Pāli romanized for reading: the Thai punctuation is turned into
/// Roman as in [`thai_pali_query_to_roman()`], and the space the Siam Rath
/// text writes before `ฯ` is dropped (`อาราเม ฯ` → `ārāme.`). Not trimmed.
/// See docs/thai-tipitaka-bundle.md §6.2.
pub fn thai_pali_text_to_roman(text: &str) -> String {
    let mut punctuated = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            'ฯ' | '๚' | '๛' => {
                let kept_len = punctuated.trim_end_matches([' ', '\u{a0}']).len();
                punctuated.truncate(kept_len);
                punctuated.push('.');
            }
            'ๆ' | '๏' => punctuated.push(' '),
            _ => punctuated.push(c),
        }
    }
    thai_pali_to_roman(&punctuated)
}

/// The HTML of a Siam Rath record with its text romanized
/// ([`thai_pali_text_to_roman()`]) and its markup unchanged: tags, attribute
/// values (ids, hrefs, classes) and comments are copied as they are. The
/// stored record stays in Thai script; this is applied at render time when the
/// reader turns on *Romanize*. See docs/thai-tipitaka-bundle.md §6.3.
pub fn thai_pali_html_to_roman(html: &str) -> String {
    let mut out = String::with_capacity(html.len() + html.len() / 4);
    let mut rest = html;
    while !rest.is_empty() {
        match rest.find('<') {
            Some(start) => {
                out.push_str(&thai_pali_text_to_roman(&rest[..start]));
                let markup = &rest[start..];
                let end = if markup.starts_with("<!--") {
                    markup.find("-->").map(|i| i + 3)
                } else {
                    markup.find('>').map(|i| i + 1)
                };
                let end = end.unwrap_or(markup.len());
                out.push_str(&markup[..end]);
                rest = &markup[end..];
            }
            None => {
                out.push_str(&thai_pali_text_to_roman(rest));
                rest = "";
            }
        }
    }
    out
}

/// The text of a reader selection as the lookups take it: romanized when it
/// was selected in a Siam Rath record (`source_uid` is a `/pli/siam` uid),
/// otherwise unchanged. A selection in a Thai translation (`/th/…`) or with
/// no known record is never romanized.
pub fn selection_text_for_lookup(text: &str, source_uid: Option<&str>) -> String {
    match source_uid {
        Some(source_uid) if is_thai_script_pali_uid(source_uid) => thai_pali_query_to_roman(text),
        _ => text.to_string(),
    }
}

/// A query typed in the Dictionary search area, as the DPD stream takes it:
/// any Thai-script text is read as Thai-script Pāli and romanized, because
/// the DPD has only Roman headwords. Only the DPD stream uses this; the other
/// dictionaries get the query as typed (a user's imported Thai dictionary).
pub fn dpd_search_query_to_roman(text: &str) -> String {
    if has_thai_script(text) {
        thai_pali_query_to_roman(text)
    } else {
        text.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_thai_pali_query_to_roman_niggahita_and_punctuation() {
        assert_eq!(thai_pali_query_to_roman("ปจฺจสฺโสสุํ"), "paccassosuṁ");
        assert_eq!(thai_pali_query_to_roman("สุตํฯ"), "sutaṁ.");
        assert_eq!(thai_pali_query_to_roman(" เอวํ เม สุตํฯ "), "evaṁ me sutaṁ.");
        assert_eq!(thai_pali_query_to_roman("ปฯ"), "pa.");
        assert_eq!(thai_pali_query_to_roman("ภควาๆ"), "bhagavā");
        // `ำ` and `ึ` carry the niggahīta too.
        assert_eq!(thai_pali_query_to_roman("กึ ตำ"), "kiṁ taṁ");
    }

    #[test]
    fn test_thai_pali_text_to_roman_punctuation() {
        assert_eq!(
            thai_pali_text_to_roman("เอวมฺเม สุตํ ฯ ภควา ปฯ "),
            "evamme sutaṁ. bhagavā pa. "
        );
        assert_eq!(thai_pali_text_to_roman("\nอาราเม ฯ\n"), "\nārāme.\n");
    }

    #[test]
    fn test_thai_pali_html_to_roman_keeps_markup() {
        let html = "<div class=\"suttacentral html-text thai-tipitaka\">\
            <header><h1 class='sutta-title'>สพฺพาสวสํวรสุตฺตํ</h1></header>\
            <p><span class='paranum' id='siam-10'>[๑๐]</span> เอวมฺเม สุตํ \
            เทสิสฺสามิ<span class='footnote-reference'><a href='#fn-mn2-pli-siam-1' \
            id='fr-mn2-pli-siam-1'>1</a></span> ตํ สุณาถ ฯ</p><!-- หมายเหตุ --></div>";
        assert_eq!(
            thai_pali_html_to_roman(html),
            "<div class=\"suttacentral html-text thai-tipitaka\">\
            <header><h1 class='sutta-title'>sabbāsavasaṁvarasuttaṁ</h1></header>\
            <p><span class='paranum' id='siam-10'>[10]</span> evamme sutaṁ \
            desissāmi<span class='footnote-reference'><a href='#fn-mn2-pli-siam-1' \
            id='fr-mn2-pli-siam-1'>1</a></span> taṁ suṇātha.</p><!-- หมายเหตุ --></div>"
        );
        // Unclosed markup at the end is copied, not dropped.
        assert_eq!(thai_pali_html_to_roman("ภควา <b"), "bhagavā <b");
    }

    #[test]
    fn test_selection_text_for_lookup_by_source() {
        assert_eq!(selection_text_for_lookup("ปุถุชฺชโน", Some("mn1/pli/siam")), "puthujjano");
        assert_eq!(selection_text_for_lookup("ปจฺจสฺโสสุํ", Some("mn1/pli/siam")), "paccassosuṁ");
        // A Thai translation and an unknown source are passed unchanged.
        assert_eq!(selection_text_for_lookup("ปุถุชน", Some("mn1/th/royal")), "ปุถุชน");
        assert_eq!(selection_text_for_lookup("ปุถุชฺชโน", None), "ปุถุชฺชโน");
        assert_eq!(selection_text_for_lookup("puthujjano", Some("mn1/pli/ms")), "puthujjano");
    }

    #[test]
    fn test_dpd_search_query_to_roman() {
        assert_eq!(dpd_search_query_to_roman("ปุถุชฺชโน"), "puthujjano");
        assert_eq!(dpd_search_query_to_roman("ปจฺจสฺโสสุํ"), "paccassosuṁ");
        assert_eq!(dpd_search_query_to_roman("puthujjano"), "puthujjano");
        assert_eq!(dpd_search_query_to_roman("uid:mn1"), "uid:mn1");
    }
}
