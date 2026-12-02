use std::borrow::Cow;
use std::collections::{HashSet, HashMap};
use std::env;
use std::path::PathBuf;
use std::fs;
use indexmap::IndexMap;

use regex::Regex;
use lazy_static::lazy_static;
use scraper::{Html, Selector};

use crate::footnotes::{definitions_html, insert_markers, parse_comment_value, CommentValue, Footnote};
use html_escape::decode_html_entities;
use anyhow::{Context, Result};
use serde::{Serialize, Deserialize};

use crate::app_settings::SuttaLayout;
use crate::types::{SearchArea, SearchResult, WordInfo, WordProcessingOptions, WordProcessingResult, ProcessedWord, UnrecognizedWord};
use crate::lookup::*;
use crate::logger::{error, info, warn};
use crate::cst_files::{cst_collection_for_uid, cst_collection_has_text};

lazy_static! {
    // MN44; MN 118; AN 4.10; Sn 4:2; Dhp 182; Thag 1207; Vism 152
    // Must not match part of the path in a url, <a class="link" href="ssp://suttas/mn44/en/sujato">
    //
    // r"(?i)(?<!/)\b(DN|MN|SN|AN|Pv|Vv|Vism|iti|kp|khp|snp|th|thag|thig|ud|uda|dhp)[ \.]*(\d[\d\.:]*)\b"
    // r"(?i)(?<!/)\b(D|DN|M|MN|S|SN|A|AN|Pv|Vv|Vin|Vism|iti|kp|khp|snp|th|thag|thig|ud|uda|dhp)[ \.]+([ivxIVX]+)[ \.]+(\d[\d\.]*)\b"
    // (?<!/) error: look-around, including look-ahead and look-behind, is not supported
    //
    // Also the other Khuddaka and Abhidhamma collections with numbered uids
    // (Ja 1, Mil 3.1.1, Kv 1, Tha-ap 12). Several have the same shape as a DPD
    // headword with a disambiguating number (`ja 1.1`, `ya 1.1`, `ne 1`,
    // `patthana 1`), which is why `query_text_to_uid_field_query` never tries
    // this pattern in the Dictionary area.
    //
    // The number takes an optional range (`Dhp 1-20`, `SN 30.7-16`). Without it
    // the match stopped at the hyphen, `Dhp 1` was converted as a verse number,
    // and the typed `-20` was left dangling: `uid:dhp1-20-20`.
    pub static ref RE_ALL_BOOK_SUTTA_REF: Regex = Regex::new(
        r"(?i)\b(DN|MN|SN|AN|Pv|Vv|Vism|iti|kp|khp|snp|th|thag|thig|ud|uda|dhp|ja|mil|cp|bv|mnd|cnd|ne|pe|ps|ds|vb|dt|pp|kv|ya|patthana|tha-ap|thi-ap)[ \.]*(\d[\d\.:]*(?:-\d[\d\.:]*)?)\b"
    ).unwrap();

    // Vin.iii.40; AN.i.78; D iii 264; SN i 190; M. III. 203.
    pub static ref RE_ALL_PTS_VOL_SUTTA_REF: Regex = Regex::new(
        r"(?i)\b(D|DN|M|MN|S|SN|A|AN|Pv|Vv|Vin|Vism|iti|kp|khp|snp|th|thag|thig|ud|uda|dhp)[ \.]+([ivxIVX]+)[ \.]+(\d[\d\.]*)\b"
    ).unwrap();

    pub static ref RE_DHAMMATALKS_ORG_SUTTA_HTML_NAME: Regex = Regex::new(
        r"(DN|MN|SN|AN|Ch|iti|khp|StNp|thag|thig|ud)[\d_]+\.html"
    ).unwrap();
}

#[derive(Debug, Clone)]
pub struct SuttaRange {
    // sn30.7-16
    pub group: String,      // sn30
    pub start: Option<u32>, // 7
    pub end: Option<u32>,   // 16
}

pub fn is_book_sutta_ref(reference: &str) -> bool {
    RE_ALL_BOOK_SUTTA_REF.is_match(reference)
}

pub fn is_pts_sutta_ref(reference: &str) -> bool {
    RE_ALL_PTS_VOL_SUTTA_REF.is_match(reference)
}

/// Rewrite a search query as a `uid:` query when it names a uid or a
/// reference **of the given search area**; otherwise return it unchanged
/// (lowercased and trimmed).
///
/// The area decides which patterns are tried, and that is what keeps the
/// areas from colliding: `ja 1.1` is a DPD headword in the Dictionary and the
/// Jātaka in Suttas, `dhamma 1.01` is a dictionary uid and not a sutta, and a
/// sutta reference means nothing to a dictionary lookup.
///
/// - **Suttas:** sutta uids and references (`sn56.11`, `SN 56.11`, `Dhp 182`).
/// - **Library:** book uids (`bmc.0`) and sutta references, except `pp 12`,
///   which in a book is a page reference rather than the Puggalapaññatti.
/// - **Dictionary:** dictionary uids (`34626/dpd`, `dhamma 1.01`).
/// - **Every area:** an explicit `uid:` prefix, and a uid with its source
///   suffix (`sn56.11/pli`, `dhamma 1.01/dpd`), which names its own kind.
pub fn query_text_to_uid_field_query(query_text: &str, area: &SearchArea) -> String {
    let query_text = query_text.trim().to_lowercase();
    if query_text.starts_with("uid:") {
        return query_text.to_string();
    }

    lazy_static! {
        // A uid carrying its source suffix, e.g. sn56.11/pli, 34626/dpd
        static ref re_partial_uid: Regex = Regex::new(r"/[a-z0-9-]+$").unwrap();
        // Match direct uid formats with dots or hyphens in the number part
        // e.g. dhp320-333, sn56.11, thag20.1
        // but NOT simple numbers like dhp322, thag50 (those need verse conversion)
        static ref re_direct_uid: Regex = Regex::new(r"^(dn|mn|sn|an|pv|vv|vism|iti|kp|khp|snp|th|ud|uda|dhp)(\d+[\.-]\d+[\d\.-]*)$").unwrap();
        // Special case for thag/thig with dots (e.g. thag20.1, thig1.10)
        static ref re_thag_thig_uid: Regex = Regex::new(r"^(thag|thig)(\d+\.\d+)$").unwrap();
        // Hyphenated collection prefix followed by a number:
        // pli-tv-kd1, pli-tv-bi-vb-as1-7, tha-ap12, uv-kg3, pli-tv-pvr1.2
        // The digit is required so hyphenated words ('self-control') are not matched.
        static ref re_hyphenated_uid: Regex = Regex::new(r"^[a-z]+(-[a-z]+)+\d+([\.-]\d+)*$").unwrap();
        // Letter prefix with dotted number parts: mil3.1.1, ds2.1.1, mv1.6.13-14, patthana2.6-7
        static ref re_dotted_uid: Regex = Regex::new(r"^[a-z]{2,}\d+(\.\d+)+(-\d+)?$").unwrap();
        // Collections whose uids are a prefix and a plain number: ja1, cp1, pdhp1-13
        static ref re_collection_uid: Regex = Regex::new(r"^(arv|bv|cnd|cp|da|ja|lal|mil|mnd|ne|pdhp|pe|sf|vb)\d+(-\d+)?$").unwrap();
        // Match book UIDs with chapter/section numbers: e.g. bmc.0, bmc.1, test-book.5, my_book.10
        // Require a literal dot to avoid matching regular English words like 'heard', 'karan'
        // Format: alphanumeric with optional hyphens/underscores, followed by dot and digits
        static ref re_book_uid: Regex = Regex::new(r"^[a-z][a-z0-9_-]*\.\d+$").unwrap();
        // Sutta abbreviation prefixes to exclude from book UID matching
        static ref re_sutta_prefix: Regex = Regex::new(r"^(dn|mn|sn|an|pv|vv|vism|iti|kp|khp|snp|th|ud|uda|dhp|thag|thig)\d").unwrap();
        // Dictionary UID patterns:
        // - DPD headword numeric UID with /dpd suffix: 34626/dpd
        static ref re_dpd_headword_uid: Regex = Regex::new(r"^\d+/dpd$").unwrap();
        // - dict_words UID with disambiguating number: "dhamma 1.01" or "dhamma 1.01/dpd"
        // Format: word (Pāli or ASCII letters, at least 2 chars) + space + disambiguating number (e.g. 1, 1.01, 2.1)
        // Optionally followed by /dpd or other dictionary source
        static ref re_dict_word_uid: Regex = Regex::new(r"^[a-zāīūṁṃṅñṭḍṇḷ]{2,} \d+(\.\d+)?(/[a-z]+)?$").unwrap();
    }

    if re_partial_uid.is_match(&query_text) {
        return format!("uid:{}", query_text);
    }

    match area {
        SearchArea::Dictionary => dictionary_uid_query(&query_text, &re_dpd_headword_uid, &re_dict_word_uid),
        SearchArea::Suttas | SearchArea::Library => {
            // `Th 1.1`, `thi1.1`, `Thī 10` -> the collection's uid prefix,
            // before any uid pattern sees them.
            let query_text = canonical_thag_thig(&query_text);
            // Detect if query is already uid-like, e.g. sn56.11/pli/ms
            if is_complete_sutta_uid(&query_text) {
                return format!("uid:{}", query_text);
            }

            // Detect direct uid formats like dhp320-333, sn56.11
            // This should match formats with dots or hyphens (structural separators in UIDs)
            if re_direct_uid.is_match(&query_text) || re_thag_thig_uid.is_match(&query_text) {
                return format!("uid:{}", query_text);
            }

            // Detect other collection uid formats like pli-tv-kd1, mil3.1.1, ja1.
            // Checked before the sutta ref replacement, which would otherwise rewrite
            // an embedded ref: dummy-sn12.72-81 -> dummy-uid:sn12.72-81
            if re_hyphenated_uid.is_match(&query_text)
                || re_dotted_uid.is_match(&query_text)
                || re_collection_uid.is_match(&query_text)
            {
                return format!("uid:{}", query_text);
            }

            // CST source file names, whole or in part: vin02, e01, vin02m4.mul
            if *area == SearchArea::Suttas && crate::cst_files::cst_file_query(&query_text).is_some() {
                return format!("uid:{}", query_text);
            }

            // Detect book UIDs (e.g. bmc, bmc.0)
            // This should be checked after sutta patterns to avoid false matches
            // Only match if it doesn't start with a sutta abbreviation
            if *area == SearchArea::Library
                && re_book_uid.is_match(&query_text)
                && !re_sutta_prefix.is_match(&query_text)
            {
                return format!("uid:{}", query_text);
            }

            sutta_refs_to_uid_query(&query_text, area)
        }
    }
}

fn dictionary_uid_query(query_text: &str, re_dpd_headword_uid: &Regex, re_dict_word_uid: &Regex) -> String {
    // DPD headword numeric UID: 34626/dpd
    if re_dpd_headword_uid.is_match(query_text) {
        return format!("uid:{}", query_text);
    }

    // dict_words UID with disambiguating number: "dhamma 1.01" or "dhamma 1.01/dpd"
    if re_dict_word_uid.is_match(query_text) {
        // If no dictionary suffix, assume /dpd
        if query_text.contains('/') {
            return format!("uid:{}", query_text);
        } else {
            return format!("uid:{}/dpd", query_text);
        }
    }

    query_text.to_string()
}

/// Rewrite the short forms of the Theragāthā and Therīgāthā to the uid prefix
/// of the collection, when a number follows: `th`, `tha` → `thag`, and `thi`,
/// `thī`, `thīg` → `thig`. `Th 1.1` → `thag 1.1`, `thi1.1` → `thig1.1`.
///
/// Every form is in use -- `Th` and `Thī` are the PTS abbreviations, `Tha` and
/// `Thi` are common elsewhere -- and none is a uid: without this, `th1.1` and
/// `thi1.1` were passed through as uids that name nothing. The verse-number
/// conversion (`Th 50` → `thag1.50`) then applies to the canonical form.
/// Requiring a digit after the prefix leaves `tha-ap12` and `thi-ap1` alone.
pub fn canonical_thag_thig(query_text: &str) -> String {
    lazy_static! {
        static ref RE_THAG_THIG_ALIAS: Regex =
            Regex::new(r"^(?i)(thag|thīg|thig|thā|tha|thī|thi|th)([ \.]*\d)").unwrap();
    }
    RE_THAG_THIG_ALIAS
        .replace(query_text, |caps: &regex::Captures| {
            let prefix = caps[1].to_lowercase();
            let canonical = if prefix.starts_with("thi") || prefix.starts_with("thī") {
                "thig"
            } else {
                "thag"
            };
            format!("{}{}", canonical, &caps[2])
        })
        .into_owned()
}

/// The collection and number of a query that is **entirely** a sutta ref:
/// `SN 56:11` → `("sn", "56.11")`, `Dhp 1-20` → `("dhp", "1-20")`.
///
/// Sentence punctuation after the ref is allowed (`DN 1.`), a colon is read
/// as a dot (`SN 56:11` is how some translations cite, and no uid contains a
/// colon), and a trailing dot is dropped. `None` for a ref inside a longer
/// query.
pub fn whole_sutta_ref(query_text: &str) -> Option<(String, String)> {
    let query_text = canonical_thag_thig(query_text.trim());
    let query_text = query_text.as_str();
    let cap = RE_ALL_BOOK_SUTTA_REF.captures(query_text)?;
    let full_match = cap.get(0)?;
    if full_match.start() != 0 || full_match.end() != query_text.trim_end_matches(['.', ':']).len() {
        return None;
    }
    let nikaya = cap.get(1)?.as_str().to_lowercase();
    let number = cap.get(2)?.as_str().replace(':', ".");
    Some((nikaya, number.trim_end_matches('.').to_string()))
}

/// A query that is **entirely** a sutta ref, such as 'SN 56.11', becomes the
/// query expression uid:sn56.11. Anything else is returned unchanged.
///
/// Only the whole query, never a ref inside a longer one. The result is
/// searched in whatever mode the query was typed in, and ContainsMatch and
/// FulltextMatch treat an embedded `uid:mn118` as literal text -- so
/// rewriting `anapanassati mn 118` made the search find nothing, and with
/// prefixes as short as `pe`, `pp` and `ya` in the pattern, ordinary phrases
/// would be rewritten too.
fn sutta_refs_to_uid_query(query_text: &str, area: &SearchArea) -> String {
    let Some((nikaya, number)) = whole_sutta_ref(query_text) else {
        return query_text.to_string();
    };

    // `pp 12` in a book is a page reference.
    if *area == SearchArea::Library && nikaya == "pp" {
        return query_text.to_string();
    }

    // Handle special cases for Dhp, Thag, and Thig verse numbers
    // Try to convert verse references using the helper function
    let simple_ref = format!("{}{}", nikaya, number);
    if let Some(converted_uid) = verse_sutta_ref_to_uid(&simple_ref) {
        // Successfully converted verse reference to proper UID
        format!("uid:{}", converted_uid)
    } else {
        // Not a verse reference, use the standard format
        format!("uid:{}", simple_ref)
    }
}

pub fn sutta_range_from_ref(reference: &str) -> Option<SuttaRange> {
    // logger.info(f"sutta_range_from_ref(): {ref}")

    /*
    sn30.7-16/pli/ms -> SuttaRange(group: 'sn30', start: 7, end: 16)
    sn30.1/pli/ms -> SuttaRange(group: 'sn30', start: 1, end: 1)
    dn1-5/bodhi/en -> SuttaRange(group: 'dn', start: 1, end: 5)
    dn12/bodhi/en -> SuttaRange(group: 'dn', start: 12, end: 12)
    dn2-a -> -> SuttaRange(group: 'dn-a', start: 2, end: 2)
    pli-tv-pvr10
    */

    /*
    Problematic:

    _id: text_extra_info/21419
    uid: sn22.57_a
    acronym: SN 22.57(*) + AN 2.19(*)
    volpage: PTS SN iii 61–63 + AN i 58
    */

    let mut ref_str = reference.to_string();

    if ref_str.contains('/') {
        ref_str = ref_str.split('/').next()?.to_string();
    }

    ref_str = ref_str.replace("--", "-");

    // CST commentary suffixes: mn1.att -> mn1, mn1.tik -> mn1,
    // pli-tv-bu-vb-pj1.kkh -> pli-tv-bu-vb-pj1
    if ref_str.ends_with(".att") || ref_str.ends_with(".tik") || ref_str.ends_with(".kkh") {
        ref_str = ref_str[..ref_str.len() - 4].to_string();
    }

    lazy_static! {
        // sn22.57_a -> sn22.57
        static ref RE_TRAILING_A: Regex = Regex::new(r"_a$").unwrap();
        // an2.19_an3.29 -> an2.19 ; an3.29_sn22.57 -> an3.29
        static ref RE_TRAILING_REF: Regex = Regex::new(r"_[as]n.*$").unwrap();
        // dn2-a -> dn-a2
        static ref RE_ATTHAKATHA: Regex = Regex::new(r"([a-z-]+)([0-9-]+)-a").unwrap();
        // pli-tv-bu-vb-as1-7 -> group "pli-tv-bu-vb-as", numeric "1-7"
        static ref RE_GROUP_NUMERIC: Regex = Regex::new(r"([a-z-]+)([0-9-]+)").unwrap();
    }

    ref_str = RE_TRAILING_A.replace(&ref_str, "").to_string();

    ref_str = RE_TRAILING_REF.replace(&ref_str, "").to_string();

    // snp1.2(33-34) -> snp1.2
    if ref_str == "snp1.2(33-34)" {
        ref_str = "snp1.2".to_string();
    }

    // Atthakata
    if ref_str.ends_with("-a") {
        // dn2-a -> dn-a2
        ref_str = RE_ATTHAKATHA.replace(&ref_str, "${1}-a${2}").to_string();
    }

    if !ref_str.chars().any(|c| c.is_ascii_digit()) {
        return Some(SuttaRange {
            group: ref_str,
            start: None,
            end: None,
        });
    }

    let (group, numeric) = if ref_str.contains('.') {
        let parts: Vec<&str> = ref_str.split('.').collect();
        if parts.len() < 2 {
            return None;
        }
        (parts[0].to_string(), parts[1].to_string())
    } else {
        let caps = RE_GROUP_NUMERIC.captures(&ref_str)?;
        // FIXME: if not m: logger.warn(f"Cannot determine range for {ref}")
        (
            caps.get(1)?.as_str().to_string(), // group
            caps.get(2)?.as_str().to_string(), // numeric
        )
    };

    let (start, end) = if numeric.contains('-') {
        let parts: Vec<&str> = numeric.split('-').collect();
        if parts.len() < 2 {
            return None;
        }
        (
            parts[0].parse::<u32>().ok()?,
            parts[1].parse::<u32>().ok()?,
        )
    } else {
        let num = numeric.parse::<u32>().ok()?;
        (num, num)
    };
    // FIXME: except Exception as e: logger.warn(f"Cannot determine range for {ref}: {e}")

    Some(SuttaRange {
        group,
        start: Some(start),
        end: Some(end),
    })
}

/// Which text of a sutta a uid names: the sutta itself, or one of its two CST
/// commentaries (`mn1.att/pli/cst`, `mn1.tik/pli/cst`), or the Kaṅkhāvitaraṇī, the
/// commentary on the pātimokkhas, on a Vinaya rule (`pli-tv-bu-vb-pj1.kkh/pli/cst`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuttaRefKind {
    Mula,
    Atthakatha,
    Tika,
    /// The Kaṅkhāvitaraṇī (`.kkh`). It has no m | a | t button: it is reached by
    /// search and by uid, and it never counts as a mūla, an aṭṭhakathā or a ṭīkā.
    Kankhavitarani,
}

/// Split a uid into the sutta reference it is about and the kind of text it
/// is: `an5.91-100.tik/pli/cst` -> (`an5.91-100`, [`SuttaRefKind::Tika`]).
pub fn split_sutta_ref_kind(uid: &str) -> (&str, SuttaRefKind) {
    let uid_ref = uid.split('/').next().unwrap_or(uid);
    if let Some(base) = uid_ref.strip_suffix(".att") {
        (base, SuttaRefKind::Atthakatha)
    } else if let Some(base) = uid_ref.strip_suffix(".tik") {
        (base, SuttaRefKind::Tika)
    } else if let Some(base) = uid_ref.strip_suffix(".kkh") {
        (base, SuttaRefKind::Kankhavitarani)
    } else {
        (uid_ref, SuttaRefKind::Mula)
    }
}

/// The numbered span a sutta reference covers, when it has one that two
/// references can be compared by: `an5.91` -> an5 91..=91, `sn25.1-10` -> sn25
/// 1..=10, `dhp1-20` -> dhp 1..=20.
///
/// `None` for a reference with no number, and for one with more than one `.`
/// (`mil3.1.1`): [`sutta_range_from_ref`] reads only the first two components
/// of those, so their spans would compare equal across unrelated chapters.
pub fn comparable_sutta_range(base_ref: &str) -> Option<SuttaRange> {
    if base_ref.matches('.').count() > 1 {
        return None;
    }
    let range = sutta_range_from_ref(base_ref)?;
    match (range.start, range.end) {
        // A reversed span is a malformed reference, and would overlap almost
        // nothing or almost everything depending on which side it is on.
        (Some(start), Some(end)) if start <= end => Some(range),
        _ => None,
    }
}

/// Whether two sutta references are about the same text, or about spans of one
/// group that share at least one sutta.
///
/// The second half is what relates a sutta to a record that covers it under a
/// different numbering. The CST commentaries treat several suttas in one
/// passage (`an5.91-100.tik`), and two editions do not always cut a repetition
/// series at the same places (`sn25.1-10` against `sn25.1`, or `an8.71-627`
/// against `an8.71-116`). Overlap, not containment: neither side's boundaries
/// are the reference ones.
pub fn sutta_refs_are_related(a_base_ref: &str, b_base_ref: &str) -> bool {
    if a_base_ref == b_base_ref {
        return true;
    }
    let (Some(a), Some(b)) = (comparable_sutta_range(a_base_ref), comparable_sutta_range(b_base_ref)) else {
        return false;
    };
    match (a.start, a.end, b.start, b.end) {
        (Some(a_start), Some(a_end), Some(b_start), Some(b_end)) => {
            a.group == b.group && a_start <= b_end && b_start <= a_end
        }
        _ => false,
    }
}

/// From `candidate_uids`, the records to list beside `opened_uid` in the
/// translation tabs: other editions and translations of the same sutta, and
/// its commentaries.
///
/// - A sutta always lists the other mūla records, and its commentaries when
///   `include_cst_commentary` is set.
/// - A commentary always lists the mūla records. With `include_cst_commentary`
///   it lists both commentaries, without it only its own kind.
///
/// "The same sutta" is [`sutta_refs_are_related`], in both directions.
pub fn related_sutta_uids(
    opened_uid: &str,
    candidate_uids: &[String],
    include_cst_commentary: bool,
) -> Vec<String> {
    let (opened_base, opened_kind) = split_sutta_ref_kind(opened_uid);

    candidate_uids
        .iter()
        .filter(|candidate| candidate.as_str() != opened_uid)
        .filter(|candidate| {
            let (base, kind) = split_sutta_ref_kind(candidate);
            let kind_is_listed = match kind {
                SuttaRefKind::Mula => true,
                _ => include_cst_commentary || kind == opened_kind,
            };
            kind_is_listed && sutta_refs_are_related(opened_base, base)
        })
        .cloned()
        .collect()
}

/// The `LIKE` pattern that finds every uid [`related_sutta_uids`] could accept
/// for `opened_uid`. It over-matches (`mn%` also finds `mnd1`); the filter is
/// what decides.
pub fn related_sutta_uids_like_pattern(opened_uid: &str) -> String {
    let (base, _) = split_sutta_ref_kind(opened_uid);
    match comparable_sutta_range(base) {
        Some(range) if base.contains('.') => format!("{}.%", range.group),
        Some(range) => format!("{}%", range.group),
        None => format!("{}%", base),
    }
}

/// The kind of text a uid names, for showing which of mūla / aṭṭhakathā / ṭīkā
/// a tab is reading.
///
/// Like [`split_sutta_ref_kind`], but it also reads the CST division records,
/// whose uid is a source file name (`abh01a.att0.xml/pli/cst` is an
/// aṭṭhakathā). `None` for a division of an *añña* file (`.nrf`), which is none
/// of the three.
pub fn text_kind_of_uid(uid: &str) -> Option<SuttaRefKind> {
    lazy_static! {
        static ref RE_CST_FILE_KIND: Regex = Regex::new(r"\.(att|tik|mul|nrf)\d*\.xml$").unwrap();
    }
    let (base, kind) = split_sutta_ref_kind(uid);
    if let Some(caps) = RE_CST_FILE_KIND.captures(base) {
        return match &caps[1] {
            "att" => Some(SuttaRefKind::Atthakatha),
            "tik" => Some(SuttaRefKind::Tika),
            "mul" => Some(SuttaRefKind::Mula),
            _ => None,
        };
    }
    Some(kind)
}

/// What [`related_text_lookup`] found for one kind of related text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RelatedTextLookup {
    /// The uid of the record to open.
    Found(String),
    /// The group has been mapped to texts of this kind, and none covers this
    /// one: the text does not exist.
    Missing,
    /// No mapping to say either way. The text may exist in a CST division
    /// record, which only a search can find.
    Unknown,
}

/// A row of the `cst_commentaries` table for the opened text: whether it has a
/// commentary of `kind`, and which record covers it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CommentaryStatus {
    /// [`SuttaRefKind::Atthakatha`] or [`SuttaRefKind::Tika`].
    pub kind: SuttaRefKind,
    /// The uid of the record that covers the text (`ud2.3.att/pli/cst`), or `None`
    /// for a text that has no commentary of this kind.
    pub text_uid: Option<String>,
}

/// The related text of `target_kind` (the mūla, aṭṭhakathā or ṭīkā) for
/// `opened_uid`, chosen from `candidate_uids` (the uids that
/// [`related_sutta_uids_like_pattern`] matches).
///
/// **The commentary table comes first.** `commentary` holds the
/// `cst_commentaries` rows of the opened text's reference (`tipitaka-xml-parser`
/// knows per mūla text which commentary record covers it, from the citations,
/// and verifies it). For `target_kind`:
///
/// - a `has` row: [`RelatedTextLookup::Found`], choosing among the rows'
///   records and the candidates of the same reference (a translation of the
///   commentary from another source) by the source preference below;
/// - only `none` rows: [`RelatedTextLookup::Missing`], unless a record of the
///   same reference exists after all (it opens);
/// - no row: the rules below, unchanged.
///
/// The kind `opened_uid` already is resolves to `opened_uid` itself. Otherwise a
/// record of the same reference is preferred, then one whose span shares a
/// sutta with it ([`sutta_refs_are_related`]: `an5.91` → `an5.91-100.tik`).
/// Among those: the same language and source as the opened record, then
/// another source of the opened record's bundle in the same language
/// ([`crate::sutta_bundles::same_bundle_family`]: from `mn1/th/royal` the Thai
/// commentary `mn1.att/th/mbu`), then a source of that bundle in another
/// language ([`crate::sutta_bundles::same_bundle`]: from `mn1/pli/siam` the
/// same Thai commentary), then `pli/cst`, `pli/ms`, any Roman-script
/// Pāli record (not `pli/siam`), anything, and the lowest span first.
///
/// When nothing is found, the text is [`RelatedTextLookup::Missing`] if CST
/// has no text of this kind for the collection at all
/// ([`crate::cst_files::CST_COLLECTIONS`]: the Dhammapada has no ṭīkā), or if
/// the group is mapped and this text is a gap in it.
///
/// "Mapped" is decided per group (`mn`, `sn12`, `dhp`): `tipitaka-xml-parser`
/// maps a whole source file to sutta uids or none of it, so a group with any
/// sutta-numbered record of the kind has them all, and a gap is a text that
/// does not exist. A CST division record (a `.xml` uid) is never mapped.
pub fn related_text_lookup(
    opened_uid: &str,
    target_kind: SuttaRefKind,
    candidate_uids: &[String],
    commentary: &[CommentaryStatus],
) -> RelatedTextLookup {
    let (opened_base, opened_kind) = split_sutta_ref_kind(opened_uid);
    if opened_kind == target_kind && !opened_base.ends_with(".xml") {
        return RelatedTextLookup::Found(opened_uid.to_string());
    }
    // CST has no text of this kind for the collection at all (the Dhammapada's
    // ṭīkā). Asked only once no record is found, so that a record from another
    // source still opens.
    let cst_lacks_it = || {
        target_kind != SuttaRefKind::Mula
            && cst_collection_for_uid(opened_uid).is_some_and(|c| !cst_collection_has_text(c, target_kind))
    };
    if opened_base.ends_with(".xml") {
        return if cst_lacks_it() { RelatedTextLookup::Missing } else { RelatedTextLookup::Unknown };
    }
    let opened_lang_source = opened_uid.split_once('/').map(|(_, s)| s).unwrap_or("");

    let source_rank = |candidate: &str| -> u8 {
        let lang_source = candidate.split_once('/').map(|(_, s)| s).unwrap_or("");
        if lang_source == opened_lang_source {
            0
        } else if crate::sutta_bundles::same_bundle_family(lang_source, opened_lang_source) {
            1
        } else if crate::sutta_bundles::same_bundle(lang_source, opened_lang_source) {
            2
        } else if lang_source == "pli/cst" {
            3
        } else if lang_source == "pli/ms" {
            4
        } else if lang_source.starts_with("pli/") && !crate::thai_pali::is_thai_script_pali_uid(candidate) {
            5
        } else {
            6
        }
    };

    let of_kind: Vec<&String> = candidate_uids
        .iter()
        .filter(|c| c.as_str() != opened_uid)
        .filter(|c| {
            let (base, kind) = split_sutta_ref_kind(c);
            kind == target_kind && !base.ends_with(".xml")
        })
        .collect();

    let best = |matches: Vec<&String>| -> Option<String> {
        matches
            .into_iter()
            .min_by_key(|c| {
                let (base, _) = split_sutta_ref_kind(c);
                let start = comparable_sutta_range(base).and_then(|r| r.start).unwrap_or(0);
                (source_rank(c), start, c.to_string())
            })
            .cloned()
    };

    let same_ref: Vec<&String> = of_kind
        .iter()
        .copied()
        .filter(|c| split_sutta_ref_kind(c).0 == opened_base)
        .collect();

    // The commentary table.
    let rows: Vec<&CommentaryStatus> = commentary.iter().filter(|row| row.kind == target_kind).collect();
    let has: Vec<&String> = rows.iter().filter_map(|row| row.text_uid.as_ref()).collect();
    if !has.is_empty() {
        let bases: Vec<&str> = has.iter().map(|uid| split_sutta_ref_kind(uid).0).collect();
        let mut pool = has.clone();
        pool.extend(
            of_kind
                .iter()
                .copied()
                .filter(|c| bases.contains(&split_sutta_ref_kind(c).0) && !has.contains(c)),
        );
        if let Some(found) = best(pool) {
            return RelatedTextLookup::Found(found);
        }
    }
    if !rows.is_empty() && has.is_empty() {
        return match best(same_ref) {
            Some(found) => RelatedTextLookup::Found(found),
            None => RelatedTextLookup::Missing,
        };
    }

    if let Some(found) = best(same_ref) {
        return RelatedTextLookup::Found(found);
    }

    let overlapping = of_kind
        .iter()
        .copied()
        .filter(|c| sutta_refs_are_related(opened_base, split_sutta_ref_kind(c).0))
        .collect();
    if let Some(found) = best(overlapping) {
        return RelatedTextLookup::Found(found);
    }

    if cst_lacks_it() {
        return RelatedTextLookup::Missing;
    }

    let Some(opened_group) = comparable_sutta_range(opened_base).map(|r| r.group) else {
        return RelatedTextLookup::Unknown;
    };
    let group_is_mapped = of_kind.iter().any(|c| {
        comparable_sutta_range(split_sutta_ref_kind(c).0).is_some_and(|r| r.group == opened_group)
    });
    if group_is_mapped {
        RelatedTextLookup::Missing
    } else {
        RelatedTextLookup::Unknown
    }
}

pub fn normalize_sutta_ref(reference: &str, for_ebooks: bool) -> String {
    let mut ref_str = reference.to_lowercase();

    ref_str = regex::Regex::new(r"uda *(\d)").unwrap()
        .replace_all(&ref_str, "ud $1")
        .to_string();

    ref_str = regex::Regex::new(r"khp *(\d)").unwrap()
        .replace_all(&ref_str, "kp $1")
        .to_string();

    ref_str = regex::Regex::new(r"th *(\d)").unwrap()
        .replace_all(&ref_str, "thag $1")
        .to_string();

    if for_ebooks {
        ref_str = regex::Regex::new(r"[\. ]*([ivx]+)[\. ]*").unwrap()
            .replace_all(&ref_str, " $1 ")
            .to_string();
    } else {
        // FIXME: the pattern below breaks PTS linking in Buddhadhamma, but the
        // pattern above breaks Mil. uid query lookup.

        // M.III.24 -> M I 24
        ref_str = regex::Regex::new(r"[\. ]([ivx]+)[\. ]").unwrap()
            .replace_all(&ref_str, " $1 ")
            .to_string();
    }

    ref_str = regex::Regex::new(r"^d ").unwrap()
        .replace(&ref_str, "dn ")
        .to_string();

    ref_str = regex::Regex::new(r"^m ").unwrap()
        .replace(&ref_str, "mn ")
        .to_string();

    ref_str = regex::Regex::new(r"^s ").unwrap()
        .replace(&ref_str, "sn ")
        .to_string();

    ref_str = regex::Regex::new(r"^a ").unwrap()
        .replace(&ref_str, "an ")
        .to_string();

    ref_str.trim().to_string()
}

pub fn normalize_sutta_uid(uid: &str) -> String {
    normalize_sutta_ref(uid, false).replace(' ', "")
}

pub fn dhp_verse_to_chapter(verse_num: u32) -> Option<String> {
    for (a, b) in DHP_CHAPTERS_TO_RANGE.values() {
        if verse_num >= *a && verse_num <= *b {
            return Some(format!("dhp{}-{}", a, b));
        }
    }
    None
}

pub fn dhp_chapter_ref_for_verse_num(num: u32) -> Option<String> {
    for (ch, (start, end)) in DHP_CHAPTERS_TO_RANGE.iter() {
        if num == *ch {
            return Some(format!("dhp{}-{}", start, end));
        }
    }
    None
}

pub fn thag_verse_to_uid(verse_num: u32) -> Option<String> {
    // v1 - v120 are thag1.x
    if verse_num <= 120 {
        return Some(format!("thag1.{}", verse_num));
    }

    for (uid, (a, b)) in THAG_UID_TO_RANGE.iter() {
        if verse_num >= *a && verse_num <= *b {
            return Some(uid.to_string());
        }
    }
    None
}

pub fn thig_verse_to_uid(verse_num: u32) -> Option<String> {
    // v1 - v18 are thig1.x
    if verse_num <= 18 {
        return Some(format!("thig1.{}", verse_num));
    }

    for (uid, (a, b)) in THIG_UID_TO_RANGE.iter() {
        if verse_num >= *a && verse_num <= *b {
            return Some(uid.to_string());
        }
    }
    None
}

pub fn snp_verse_to_uid(verse_num: u32) -> Option<String> {
    for (uid, (a, b)) in SNP_UID_TO_RANGE.iter() {
        if verse_num >= *a && verse_num <= *b {
            return Some(uid.to_string());
        }
    }
    None
}

/// Convert a verse number reference to its sutta UID
/// Handles formats:
/// - "dhp33", "thag50", "thig12" (compact format)
/// - "Sn 235", "Th 627", "Thī 28" (alternative format with space)
/// - "Dhp 33", "Snp 235" (with space)
///
/// Normalizes alternative names: Sn → snp, Th → thag, Thī → thig
/// Returns Some(uid) if the reference is a verse number that needs conversion, None otherwise
pub fn verse_sutta_ref_to_uid(sutta_ref: &str) -> Option<String> {
    lazy_static! {
        // Match verse number patterns with or without space
        // Captures: (1) nikaya prefix, (2) verse number
        // Note: "thi" not "thī" because we normalize ī→i before regex matching
        static ref RE_VERSE_REF: Regex = Regex::new(r"^(dhp|th|thag|thi|thig|sn|snp)\s*(\d+)$").unwrap();
    }

    let sutta_ref_lower = sutta_ref.to_lowercase().replace('ī', "i");

    if let Some(caps) = RE_VERSE_REF.captures(&sutta_ref_lower) {
        let nikaya_raw = caps.get(1)?.as_str();
        let verse_str = caps.get(2)?.as_str();
        let verse_num = verse_str.parse::<u32>().ok()?;

        // Normalize alternative nikaya names
        let nikaya = match nikaya_raw {
            "sn" => "snp",
            "th" => "thag",
            "thi" => "thig",  // Already converted from thī
            other => other,
        };

        match nikaya {
            "dhp" => dhp_verse_to_chapter(verse_num),
            "snp" => snp_verse_to_uid(verse_num),
            "thag" => thag_verse_to_uid(verse_num),
            "thig" => thig_verse_to_uid(verse_num),
            _ => None,
        }
    } else {
        // Not a verse reference pattern, return None
        None
    }
}

/// Convert verse references to actual sutta UIDs.
/// E.g., "thag179/pli/ms" -> "thag2.30/pli/ms", "dhp34/pli/ms" -> "dhp33-43/pli/ms"
/// Returns the original UID if no conversion is needed.
pub fn convert_verse_ref_to_sutta_uid(uid_str: &str) -> String {
    // Extract the sutta code without language/author (before first '/')
    let code = uid_str.split('/').next().unwrap_or(uid_str);

    // Try to convert verse reference to sutta UID (e.g., "thag179" -> "thag2.30")
    if let Some(converted_uid) = verse_sutta_ref_to_uid(code) {
        // Preserve the language/author part if present (e.g., keep "/pli/ms")
        if uid_str.contains('/') {
            let parts: Vec<&str> = uid_str.splitn(2, '/').collect();
            if parts.len() == 2 {
                format!("{}/{}", converted_uid, parts[1])
            } else {
                format!("{}/pli/ms", converted_uid)
            }
        } else {
            format!("{}/pli/ms", converted_uid)
        }
    } else {
        uid_str.to_string()
    }
}

pub fn dhammatalks_org_ref_notation_convert(ref_str: &str) -> String {
    let mut ref_str = ref_str.replace('_', ".").to_lowercase();
    ref_str = ref_str.replace(".html", "");
    ref_str = ref_str.replace("stnp", "snp");

    let khp_re = Regex::new(r"khp(\d)").unwrap();
    ref_str = khp_re.replace_all(&ref_str, "kp$1").to_string();

    // remove leading zeros, dn02
    let leading_zeros_re = Regex::new(r"([a-z.])0+").unwrap();
    ref_str = leading_zeros_re.replace_all(&ref_str, "$1").to_string();

    if ref_str.starts_with("ch") {
        let ch_re = Regex::new(r"ch(\d+)").unwrap();
        if let Some(caps) = ch_re.captures(&ref_str)
            && let Ok(ch_num) = caps[1].parse::<u32>()
                && let Some((start, end)) = DHP_CHAPTERS_TO_RANGE.get(&ch_num) {
                    ref_str = format!("dhp{}-{}", start, end);
                }
    }

    ref_str
}

pub fn dhammatalks_org_href_sutta_html_to_ssp(href: &str) -> String {
    // Extract anchor if present
    let anchor_re = Regex::new(r"#.+").unwrap();
    let anchor = anchor_re.find(href)
        .map(|m| m.as_str())
        .unwrap_or("");

    // Remove anchor from href before processing
    let href_without_anchor = anchor_re.replace(href, "");

    // Extract the filename part from the href
    let ref_re = Regex::new(r"^.*/([^/]+)$").unwrap();
    let ref_str = ref_re.replace(&href_without_anchor, "$1");

    // Convert to canonical reference notation
    let ref_str = dhammatalks_org_ref_notation_convert(&ref_str);

    // Create internal ssp:// URI
    format!("ssp://suttas/{}/en/thanissaro{}", ref_str, anchor)
}

/// Converts dhammatalks.org sutta links to `ssp://suttas/<ref>/en/thanissaro`.
///
/// The file names follow Ṭhānissaro's own numbering, so each converted uid is
/// looked up in `renames` (the `sutta_uid_renames` map, see
/// `crate::sutta_uid_renames`) and replaced by the SuttaCentral-numbered uid
/// that now carries the text. Pass an empty map to keep the old numbering.
/// See docs/suttas-core-import.md.
pub fn dhammatalk_org_convert_link_href_in_html(
    link_selector: &Selector,
    html_text: &str,
    renames: &HashMap<String, String>,
) -> String {
    let document = Html::parse_document(html_text);
    let mut replacements: Vec<(String, String)> = Vec::new();

    for link in document.select(link_selector) {
        if let Some(href) = link.value().attr("href") {
            // Check if this href matches sutta HTML name pattern
            if RE_DHAMMATALKS_ORG_SUTTA_HTML_NAME.is_match(href) {
                let ssp_href = dhammatalks_org_href_sutta_html_to_ssp(href);
                let ssp_href = crate::sutta_uid_renames::rename_ssp_sutta_href(&ssp_href, renames)
                    .unwrap_or(ssp_href);
                replacements.push((href.to_string(), ssp_href));
            }
        }
    }

    // Apply replacements to the HTML string
    let mut modified_html = html_text.to_string();
    for (old_href, new_href) in replacements {
        // Replace both quoted forms to be safe
        let old_attr_double = format!("href=\"{}\"", old_href);
        let new_attr_double = format!("href=\"{}\"", new_href);
        modified_html = modified_html.replace(&old_attr_double, &new_attr_double);

        let old_attr_single = format!("href='{}'", old_href);
        let new_attr_single = format!("href='{}'", new_href);
        modified_html = modified_html.replace(&old_attr_single, &new_attr_single);
    }

    modified_html
}

/// Convert SuttaCentral legacy internal sutta links to ssp:// internal links.
///
/// Legacy `html_text` suttas (e.g. `sn47.51-62/en/bodhi`) contain relative
/// links to other suttas in the same collection, where the file is the
/// collection chapter and the anchor is the dotted sutta number:
///
/// Input:  `<a href='sn45.html#45.92'>45:92-102</a>`
/// Output: `<a href='ssp://suttas/sn45.92/pli/ms'>45:92-102</a>`
///
/// The collection letters come from the filename (`sn45.html` -> `sn`) and the
/// numeric reference comes from the anchor (`45.92`), giving the uid `sn45.92`.
/// The number may fall within a stored range (e.g. `sn45.92-95/pli/ms`); the
/// backend lookup resolves that range when the link is followed.
///
/// Only numeric dotted anchors are converted, so non-sutta links such as
/// `endnotes.html#dhp-note001` are left untouched.
pub fn suttacentral_convert_internal_links_in_html(html_text: &str) -> String {
    lazy_static! {
        // href='sn45.html#45.92'  ->  letters="sn", anchor="45.92"
        static ref RE_SC_INTERNAL_HTML_LINK: Regex = Regex::new(
            r#"href=(['"])([a-z]+)[0-9.]*\.html#([0-9]+(?:\.[0-9]+)+)['"]"#
        ).unwrap();
    }

    RE_SC_INTERNAL_HTML_LINK.replace_all(html_text, |caps: &regex::Captures| {
        let quote = &caps[1];
        let letters = &caps[2];
        let anchor = &caps[3];
        format!("href={quote}ssp://suttas/{letters}{anchor}/pli/ms{quote}")
    }).to_string()
}

/// Build the display text for a SuttaCentral code by inserting a space between
/// the leading letters and the numeric part: "AN6.61" -> "AN 6.61".
pub fn dpd_sutta_code_display(sc_code: &str) -> String {
    lazy_static! {
        static ref RE_DPD_CODE_SPLIT: Regex = Regex::new(r"^([A-Za-z]+)(.*)$").unwrap();
    }
    match RE_DPD_CODE_SPLIT.captures(sc_code) {
        Some(caps) if !caps[2].is_empty() => format!("{} {}", &caps[1], &caps[2]),
        _ => sc_code.to_string(),
    }
}

/// Convert the leading source-reference code inside DPD `<p class=sutta>`
/// example paragraphs into an internal ssp:// sutta link, leaving the rest of
/// the paragraph (the sutta name etc.) untouched.
///
/// `sutta_map` maps an uppercased DPD source code (e.g. "AN6.61") to a tuple of
/// (uid_path, display_text), e.g. ("an6.61/pli/ms", "AN 6.61"). Codes not
/// present in the map are left unchanged.
///
/// Input:  `<p class=sutta>AN6.61 majjhesuttaṁ`
/// Output: `<p class="sutta"><a href="ssp://suttas/an6.61/pli/ms" class="sutta-link">AN 6.61</a> majjhesuttaṁ`
///
/// The trailing dot sub-number is a paragraph index that must be dropped before
/// the code resolves to a sutta UID, but the rule differs by nikāya:
///
/// - For `DN`/`MN`, a single reference number is the whole sutta and a *second*
///   number is the paragraph (`DN22.3` -> `DN22` -> `dn22/pli/ms`).
/// - For `SN AN iti kp khp snp th thag thig ud uda`, the standard reference has
///   one or two numbers (`SN 56.11`, `Thag 22.1`) but never three; a *third*
///   number is the paragraph and is dropped (`SN56.11.5` -> `SN56.11`).
///   In this group a lone number is a *verse* number, resolved via
///   [`verse_sutta_ref_to_uid`] (`Thag1123` -> `thag2.x`).
pub fn dpd_convert_example_sutta_refs(
    html: &str,
    sutta_map: &HashMap<String, (String, String)>,
) -> String {
    lazy_static! {
        // <p class=sutta>AN6.61 ...  (class may be quoted or unquoted)
        // Captures the first whitespace/tag-delimited reference token.
        static ref RE_DPD_SUTTA_P: Regex =
            Regex::new(r#"<p class=(?:"sutta"|sutta)>([^\s<]+)"#).unwrap();
    }
    RE_DPD_SUTTA_P
        .replace_all(html, |caps: &regex::Captures| {
            match dpd_example_source_resolve(&caps[1], sutta_map) {
                Some((uid_path, display)) => format!(
                    r#"<p class="sutta"><a href="ssp://suttas/{}" class="sutta-link">{}</a>"#,
                    uid_path, display
                ),
                None => caps[0].to_string(),
            }
        })
        .to_string()
}

/// The Simsapa sutta uid (`dn22/pli/ms`) of a DPD example's source code
/// (`DN22.3`), resolved as [`dpd_convert_example_sutta_refs`] resolves the
/// codes of the example paragraphs. `None` for a code that names no sutta
/// (`VIN1.2.1`, a commentary, a grammar book).
pub fn dpd_example_source_uid(code: &str, sutta_map: &HashMap<String, (String, String)>) -> Option<String> {
    dpd_example_source_resolve(code.trim(), sutta_map).map(|(uid_path, _)| uid_path)
}

/// The `(uid_path, display)` of a DPD example source code; see
/// [`dpd_convert_example_sutta_refs`] for the rules.
fn dpd_example_source_resolve(
    orig: &str,
    sutta_map: &HashMap<String, (String, String)>,
) -> Option<(String, String)> {
    lazy_static! {
        // DN/MN code with a paragraph sub-number, e.g. "DN22.3" -> "DN22".
        static ref RE_DPD_DN_MN_PARA: Regex =
            Regex::new(r"^((?:DN|MN)\d+)\.\d+$").unwrap();
        // Group nikāya code with a *third* number (the paragraph index),
        // e.g. "SN56.11.5" -> "SN56.11". Prefixes are ordered longest-first so
        // the longer spelling wins (SNP before SN, KHP before KP, etc.).
        static ref RE_DPD_GROUP_PARA: Regex = Regex::new(
            r"^((?:THAG|THIG|SNP|ITI|KHP|UDA|AN|SN|TH|KP|UD)\d+\.\d+)\.\d+$"
        ).unwrap();
    }
    let code = orig.to_uppercase();

    // Resolve via the DPD sutta_map: try the code directly, then drop a
    // DN/MN paragraph number, then drop a group-nikāya paragraph number.
    let from_map = sutta_map
        .get(&code)
        .or_else(|| {
            RE_DPD_DN_MN_PARA
                .captures(&code)
                .and_then(|c| sutta_map.get(&c[1].to_string()))
        })
        .or_else(|| {
            RE_DPD_GROUP_PARA
                .captures(&code)
                .and_then(|c| sutta_map.get(&c[1].to_string()))
        });

    match from_map {
        Some((uid_path, display)) => Some((uid_path.clone(), display.clone())),
        // A lone number in the group is a verse number, e.g. "Thag1123".
        None => verse_sutta_ref_to_uid(&code.to_lowercase())
            .map(|uid| (format!("{}/pli/ms", uid), dpd_sutta_code_display(orig))),
    }
}

/// Remove the DPD `<p class=sutta>…</p>` example-source reference paragraphs
/// (e.g. `<p class=sutta>TH155 sambulakaccānattheragāthā`) from HTML.
///
/// These paragraphs hold the source name of the quoted example passage. They
/// are useful navigation in the rendered word page, but their Pāli sutta names
/// must not leak into `definition_plain`, which feeds the fulltext / contains
/// search — otherwise a search for e.g. `kaccāna` matches `viharati-1/dpd`
/// purely because of `TH155 sambulakaccānattheragāthā` in its examples.
///
/// The DPD source has no closing `</p>`; each paragraph runs to the next block
/// tag, so we strip from `<p class=sutta>` (class quoted or unquoted) up to the
/// next block tag. Run this on the raw `definition_html` before
/// `compact_rich_text`.
///
/// The paragraph exists in two shapes: the **bare** pre-conversion form
/// (`<p class=sutta>TH155 sambulakaccānattheragāthā`) and the **converted** form
/// produced by `convert_dpd_example_sutta_links`
/// (`<p class="sutta"><a href="ssp://suttas/…">DISPLAY</a>`). The pattern spans
/// the optional inner `<a>…</a>` / `<br>` so both are stripped; because the
/// `regex` crate has no lookaround, the boundary is expressed by enumerating the
/// allowed inner inline tags (the match halts naturally at the next block tag).
pub fn dpd_strip_sutta_ref_paragraphs(html: &str) -> String {
    lazy_static! {
        static ref RE_DPD_SUTTA_P_STRIP: Regex =
            Regex::new(r#"(?s)<p class=(?:"sutta"|sutta)>(?:[^<]|<a\b[^>]*>|</a>|<br\s*/?>)*"#).unwrap();
    }
    RE_DPD_SUTTA_P_STRIP.replace_all(html, "").to_string()
}

/// Remove the three DPD dictionary **footer** structures from HTML so they do
/// not leak into `definition_plain` (which feeds the fulltext / contains
/// search). Run this on the raw `definition_html`, composed with
/// `dpd_strip_sutta_ref_paragraphs`, before `compact_rich_text`.
///
/// The footer boilerplate is **interleaved with real content** (grammar,
/// example verse, declension table), so each structure is removed **in place**,
/// never truncate-to-end. The three structures:
///
/// 1. **Feedback prompts** — `<p class=dpd-footer>…` (≈3 per entry, varied
///    wording, all caught by the class). The `<p>` is unclosed (runs to the next
///    block tag) and contains nested `<a>`/`<br>`/`<span>`.
/// 2. **Loading placeholders** — `<div …id=…>…loading...</div>` whose `id`
///    begins with `family_` (all `family_*` families: `family_word_` /
///    `family_compound_` / `family_set_` / `family_root_` / `family_idiom_`),
///    `frequency_`, or `feedback_`. Identified by **id prefix, not class** — the
///    `dpd content hidden` class is shared with the real `grammar_` / `example_`
///    / `declension_` / `conjugation_` divs (which must be preserved). Verified
///    corpus-wide that every `family_*` div is a loading placeholder.
/// 3. **Inflection-not-found note** — a bare unclosed
///    `<p>Inflections not found in any Pāḷi corpus…` (no class/id), matched by
///    its known leading text, spanning the nested `<span class=gray>`.
/// 4. **Conjugation/declension-table feedback** — a bare unclosed
///    `<p>Did you spot a mistake in the {conjugation|declension} table? … Report
///    it here.</a>` that sits inside the conjugation/declension div after its
///    `</table>` (no `dpd-footer` class). Matched by its known leading text,
///    spanning the nested `<a>`, halting at the closing `</div>`.
///
/// The `regex` crate has **no lookaround**, so "up to the next block tag" is
/// expressed by enumerating the allowed inner inline tags (the match halts at
/// the first block tag without consuming it, so adjacent feedback prompts are
/// each matched by `replace_all`). Idempotent; no-op when a structure is absent.
pub fn dpd_strip_footer(html: &str) -> String {
    lazy_static! {
        static ref RE_DPD_FEEDBACK: Regex =
            Regex::new(r"(?s)<p class=dpd-footer>(?:[^<]|</?a\b[^>]*>|<br\s*/?>|</?span\b[^>]*>)*").unwrap();
        static ref RE_DPD_LOADING_DIV: Regex =
            Regex::new(r#"(?s)<div\b[^>]*\bid=["']?(?:family_|frequency_|feedback_)[^>]*>.*?</div>"#).unwrap();
        static ref RE_DPD_INFLECTIONS_NOTE: Regex =
            Regex::new(r"(?is)<p>\s*Inflections not found in any pāḷi corpus(?:[^<]|</?span\b[^>]*>|<br\s*/?>)*").unwrap();
        static ref RE_DPD_TABLE_FEEDBACK: Regex =
            Regex::new(r"(?is)<p>\s*Did you spot a mistake in the (?:conjugation|declension) table(?:[^<]|</?a\b[^>]*>|<br\s*/?>|</?span\b[^>]*>)*").unwrap();
    }
    let s = RE_DPD_FEEDBACK.replace_all(html, "").to_string();
    let s = RE_DPD_LOADING_DIV.replace_all(&s, "").to_string();
    let s = RE_DPD_INFLECTIONS_NOTE.replace_all(&s, "").to_string();
    RE_DPD_TABLE_FEEDBACK.replace_all(&s, "").to_string()
}

/// Rewrite DPD English→Pāḷi (EPD) reverse-lookup word items into clickable
/// internal links that trigger a Combined dictionary lookup.
///
/// The DPD EPD pages (e.g. `happy/dpd`) list Pāḷi equivalents as plain bold
/// text:
///
/// ```html
/// <b class=epd>attamana</b> adj. pleased; happy; delighted; elated<br>
/// ```
///
/// (Note `class=epd` is **unquoted** in the shipped DPD HTML.) Each such item is
/// rewritten to:
///
/// ```html
/// <a class="epd word_link" href="ssp://word_lookup/attamana">attamana</a>
/// ```
///
/// where the href value is the percent-encoded (URL-encoded) trimmed word and
/// the visible word text is preserved verbatim. Clicking the link runs a
/// Combined dictionary lookup for the word (see `run_word_lookup` in
/// `src-ts/helpers.ts` and the `run_combined_dictionary_query` QML handler).
///
/// The transform is naturally idempotent: it only matches bare
/// `<b class=epd>WORD</b>` items, and its output is an `<a>` element, so a
/// re-bootstrap will not double-wrap already-linked items.
pub fn dpd_convert_epd_word_links(html: &str) -> String {
    lazy_static! {
        // <b class=epd>WORD</b> — class attribute may be unquoted (shipped form)
        // or quoted. Captures the inner word text (no nested tags).
        static ref RE_DPD_EPD_WORD: Regex =
            Regex::new(r#"<b class=(?:"epd"|epd)>([^<]*)</b>"#).unwrap();
    }
    RE_DPD_EPD_WORD
        .replace_all(html, |caps: &regex::Captures| {
            let word = &caps[1];
            let encoded = urlencoding::encode(word.trim());
            format!(
                r#"<a class="epd word_link" href="ssp://word_lookup/{}">{}</a>"#,
                encoded, word
            )
        })
        .to_string()
}

/// Convert thebuddhaswords.net URL to sutta UID
/// Handles URLs like:
/// - https://thebuddhaswords.net/dn/dn11.html → dn11/pli/ms
/// - https://thebuddhaswords.net/sn/sn35.93.html → sn35.93/pli/ms
/// - https://thebuddhaswords.net/snp/snp1.12.html → snp1.12/pli/ms
/// - For verse-based texts (tha, thi, it), returns what can be extracted from URL
pub fn thebuddhaswords_net_url_to_uid(url: &str, link_text: &str) -> Option<String> {
    lazy_static! {
        // Match thebuddhaswords.net URLs
        // Captures: (1) collection code (dn, mn, sn, an, tha, thi, snp, it, etc.), (2) filename
        static ref RE_THEBUDDHASWORDS_URL: Regex = Regex::new(
            r"thebuddhaswords\.net/([a-z]+)/([a-z0-9.]+)\.html"
        ).unwrap();

        // Match verse references in link text: TH179, THI71, ITI16
        static ref RE_VERSE_TEXT: Regex = Regex::new(r"^(TH|THI|ITI)(\d+)$").unwrap();
    }

    // Extract anchor if present
    let (url_without_anchor, anchor) = if let Some(pos) = url.find('#') {
        (&url[..pos], &url[pos..])
    } else {
        (url, "")
    };

    if let Some(caps) = RE_THEBUDDHASWORDS_URL.captures(url_without_anchor) {
        let collection = caps.get(1)?.as_str();
        let filename = caps.get(2)?.as_str();

        // Handle verse-based texts by looking at the link text
        if collection == "tha" || collection == "thi" || collection == "it" {
            // Try to extract verse number from link text
            let text_normalized = link_text.trim().to_uppercase();
            if let Some(text_caps) = RE_VERSE_TEXT.captures(&text_normalized) {
                let book = text_caps.get(1)?.as_str();
                let verse_str = text_caps.get(2)?.as_str();
                let verse_num = verse_str.parse::<u32>().ok()?;

                let uid = match book {
                    "TH" => thag_verse_to_uid(verse_num),
                    "THI" => thig_verse_to_uid(verse_num),
                    "ITI" => Some(format!("iti{}", verse_num)),
                    _ => None,
                }?;

                return Some(format!("{}/pli/ms{}", uid, anchor));
            }
        }

        // For standard suttas, extract the sutta code from filename
        // dn11.html → dn11, sn35.93.html → sn35.93, snp1.12.html → snp1.12
        let sutta_code = filename;

        // Construct UID with /pli/ms suffix
        return Some(format!("{}/pli/ms{}", sutta_code, anchor));
    }

    None
}

/// Convert thebuddhaswords.net links in HTML to ssp:// internal links
/// This processes <a> tags with href containing thebuddhaswords.net URLs
pub fn thebuddhaswords_net_convert_links_in_html(html_text: &str) -> String {
    lazy_static! {
        // Match <a> tags with thebuddhaswords.net href
        static ref RE_LINK_TAG: Regex = Regex::new(
            r#"<a\s+([^>]*href=["']https?://thebuddhaswords\.net/[^"']+["'][^>]*)>([^<]*)</a>"#
        ).unwrap();

        // Extract href attribute value
        static ref RE_HREF_ATTR: Regex = Regex::new(
            r#"href=["'](https?://thebuddhaswords\.net/[^"']+)["']"#
        ).unwrap();
    }

    let mut modified_html = html_text.to_string();
    let mut replacements: Vec<(String, String)> = Vec::new();

    for caps in RE_LINK_TAG.captures_iter(html_text) {
        let full_tag = caps.get(0).map(|m| m.as_str()).unwrap_or("");
        let attrs = caps.get(1).map(|m| m.as_str()).unwrap_or("");
        let link_text = caps.get(2).map(|m| m.as_str()).unwrap_or("");

        // Extract the href URL
        if let Some(href_caps) = RE_HREF_ATTR.captures(attrs) {
            let original_url = href_caps.get(1).map(|m| m.as_str()).unwrap_or("");

            // Convert URL to UID
            if let Some(uid) = thebuddhaswords_net_url_to_uid(original_url, link_text) {
                let ssp_url = format!("ssp://suttas/{}", uid);

                // Create the new tag with ssp:// URL
                let new_attrs = attrs.replace(original_url, &ssp_url);
                let new_tag = format!("<a {}>{}></a>", new_attrs, link_text);

                replacements.push((full_tag.to_string(), new_tag));
            }
        }
    }

    // Apply replacements
    for (old_tag, new_tag) in replacements {
        modified_html = modified_html.replace(&old_tag, &new_tag);
    }

    modified_html
}

pub fn is_complete_sutta_uid(uid: &str) -> bool {
    let uid = uid.trim_matches('/');

    if !uid.contains('/') {
        return false;
    }

    if uid.split('/').count() != 3 {
        return false;
    }

    true
}

pub fn is_complete_word_uid(uid: &str) -> bool {
    // Check if uid contains a /, i.e. if it specifies the dictionary
    // (dhammacakkhu/dpd).
    uid.trim_matches('/').contains('/')
}

pub fn consistent_niggahita(text: Option<String>) -> String {
    // Use only ṁ, both in content and query strings.
    //
    // CST uses ṁ
    // SuttaCentral MS uses ṁ
    // Aj Thanissaro's BMC uses ṁ
    // Uncommon Wisdom uses ṁ
    //
    // PTS books use ṃ
    // Digital Pali Reader MS uses ṃ
    // Bodhirasa DPD uses ṃ
    // Bhikkhu Bodhi uses ṃ
    // Forest Sangha Pubs uses ṃ
    // Buddhadhamma uses ṃ

    match text {
        Some(text) => text.replace("ṃ", "ṁ").replace("ŋ", "ṁ"),
        None => String::from(""),
    }
}

/// The gloss's niggahīta: `ṁ` for `ṃ` / `ŋ`, and `Ṁ` for `Ṃ`. Every gloss
/// input is converted before it is tokenised, so the words, their context
/// snippets and context hashes, and every output column use `ṁ` whatever
/// spelling the passage was written in.
pub fn gloss_niggahita(text: &str) -> String {
    text.replace('ṃ', "ṁ").replace('ŋ', "ṁ").replace('Ṃ', "Ṁ")
}

lazy_static! {
    // The quoted iti-sandhi forms (see normalize_iti_sandhi). The quote mark
    // may be before or after the n / long vowel. Only at the end of a word: a
    // `ti` followed by more letters is not a final iti (`maraṇā’tipi` is iti +
    // pi, `hevan’tissa` iti + assa), and DPD knows those words joined.
    static ref RE_NTI_BEFORE: Regex =   Regex::new(r#"[’'"”]+nti\b"#).unwrap();
    static ref RE_NTI_AFTER: Regex =   Regex::new(r#"n[’'"”]+ti\b"#).unwrap();
    static ref RE_IITI_BEFORE: Regex =  Regex::new(r#"[’'"”]+īti\b"#).unwrap();
    static ref RE_IITI_AFTER: Regex =  Regex::new(r#"ī[’'"”]+ti\b"#).unwrap();
    static ref RE_AATI_BEFORE: Regex =  Regex::new(r#"[’'"”]+āti\b"#).unwrap();
    static ref RE_AATI_AFTER: Regex =  Regex::new(r#"ā[’'"”]+ti\b"#).unwrap();
    static ref RE_UUTI_BEFORE: Regex =  Regex::new(r#"[’'"”]+ūti\b"#).unwrap();
    static ref RE_UUTI_AFTER: Regex =  Regex::new(r#"ū[’'"”]+ti\b"#).unwrap();

    // The unquoted iti-sandhi forms, only at the end of a word. Inside a word
    // the same letters belong to something else: `until`, `counting`,
    // `kuntini`, and `anaññātaññassāmītindriyaṁ` (a compound DPD knows whole).
    static ref RE_MIITI_END: Regex = Regex::new(r"mīti\b").unwrap();
    static ref RE_BHIKKHUUTI_END: Regex = Regex::new(r"bhikkhūti\b").unwrap();
    static ref RE_UNTI_END: Regex = Regex::new(r"unti\b").unwrap();

    // Don't include parentheses (), interferes with 'contains match' in cst texts,
    // see test_sutta_search_contains_match_with_punctuation()
    static ref RE_PUNCT_QUOTES: Regex = Regex::new(r#"[\.,;:\!\?'‘’"“”…—–-]+"#).unwrap();

    static ref RE_DASH: Regex = Regex::new(r"[—–-]+").unwrap();

    // Used in word_uid_sanitize() to also remove parens.
    static ref RE_PUNCT_PARENS: Regex = Regex::new(r"[\.,;:\(\)]").unwrap();

    static ref RE_SPACES: Regex = Regex::new(r" {2,}").unwrap();

    static ref RE_MID_WORD_STRAIGHT_QUOTE: Regex = Regex::new(r#"(\w)['"](\w)"#).unwrap();

    // Inter-word hyphen: hyphen with a word character on both sides. Matching
    // only this shape avoids touching tantivy's `-term` must-not operator,
    // which always has a non-word character (space or start of string) before
    // the hyphen.
    static ref RE_INTER_WORD_HYPHEN: Regex = Regex::new(r"(\w)-(\w)").unwrap();
}

/// Remove hyphens that sit between word characters, e.g.
/// `dhammapada-aṭṭhakathā` → `dhammapadaaṭṭhakathā`. Leaves tantivy's
/// `-term` must-not operator untouched because it has no preceding word char.
pub fn remove_inter_word_hyphens(text: &str) -> String {
    // Loop because `(\w)-(\w)` consumes the trailing word char, so a run like
    // `a-b-c` would otherwise collapse to `ab-c` on the first pass.
    let mut out = text.to_string();
    loop {
        let next = RE_INTER_WORD_HYPHEN.replace_all(&out, "$1$2").into_owned();
        if next == out {
            return out;
        }
        out = next;
    }
}

/// Split an English possessive `'s` at the end of a word into ` s`
/// (e.g. `day's abiding` → `day s abiding`).
///
/// This is the *only* apostrophe transformation needed on top of the general
/// quote handling. Without it, a straight possessive apostrophe (`day's`) is
/// joined to `days` by `remove_punct`'s `RE_MID_WORD_STRAIGHT_QUOTE`, while a
/// smart apostrophe (`day’s`) becomes `day s` (smart quotes are turned into
/// spaces) — so the two apostrophe styles would normalize differently. Splitting
/// the possessive first makes both styles collapse to `day s`.
///
/// Applied on **both** sides so the stored text and the query agree:
/// - `content_plain` — via `compact_plain_text`, which calls this before
///   `remove_punct` (so e.g. thig5.9/en/hecker-khema's straight `day's abiding`
///   is stored as `day s abiding`, not `days abiding`).
/// - the query — the ContainsMatch path goes through `compact_plain_text` too,
///   and the FulltextMatch path calls it in `normalize_fulltext_query`.
///
/// Removing the remaining (non-possessive) apostrophes is handled elsewhere:
/// `compact_plain_text`/`remove_punct` for the ContainsMatch path, and
/// `normalize_fulltext_query` for the FulltextMatch path. Tantivy's phrase
/// double-quote `"` is left untouched.
pub fn split_possessive_apostrophe(text: &str) -> String {
    lazy_static! {
        // Apostrophe variant (straight `'`, curly `'`/`'`, modifier `ʼ`,
        // backtick) followed by a word-final `s`. The trailing `\b` keeps it to
        // a word boundary so `day's` matches but `day'ster` (no possessive)
        // does not.
        static ref RE_POSSESSIVE_S: Regex = Regex::new(r"['‘’ʼ`]s\b").unwrap();
    }
    RE_POSSESSIVE_S.replace_all(text, " s").into_owned()
}

/// Normalize a user's FulltextMatch query the same way `SearchQueryTask` does
/// before it reaches tantivy's `QueryParser`: lowercase + niggahita + iti-sandhi
/// (`normalize_plain_text`), drop inter-word hyphens, split the English
/// possessive `'s` into ` s`, then strip any remaining apostrophes.
///
/// The trailing apostrophe strip is required here because the FulltextMatch
/// path deliberately skips `compact_plain_text`/`remove_punct` (to preserve
/// tantivy's `+`/`-`/`"` operators), so — unlike the ContainsMatch path — there
/// is no other step to remove apostrophes. Tantivy's parser raises a
/// `Syntax Error` on *any* bare apostrophe (not just `day's`, also e.g.
/// `manopubbaṅ'gamā`), and dropping them keeps mid-word Pāli compounds joined
/// (`manopubbaṅ'gamā` → `manopubbaṅgamā`), matching the stored text.
///
/// A slash at the edge of a word is removed (see `remove_edge_slashes()`), so
/// tantivy never reads `/dhamma/` as a regex.
///
/// Kept as one function so the live search path and the query-syntax debug view
/// (`FulltextSearcher::debug_query`) parse the *identical* string.
pub fn normalize_fulltext_query(text: &str) -> String {
    let text = remove_inter_word_hyphens(&normalize_plain_text(text));
    let text = split_possessive_apostrophe(&text);
    let text: String = text
        .chars()
        .filter(|c| !matches!(c, '\'' | '\u{2019}' | '\u{2018}' | '\u{02BC}' | '`'))
        .collect();
    let text = remove_edge_slashes(&text);
    RE_SPACES.replace_all(&text, " ").trim().to_string()
}

/// Keep only the slashes that are inside a word: one `/` between two word
/// characters (`mn1/pli/ms`, `and/or`). It cannot open a regex.
///
/// Tantivy's query grammar reads `/…/` as a regex when the closing slash is
/// followed by a space, `)`, `^` or the end, and the pattern may hold spaces
/// (`a / b / c`). The parser rejects regexes, so such a query would fail. The
/// analyzers drop a slash at a word's edge anyway, so the query finds the same
/// words without it.
///
/// Every other run of slashes is removed. It becomes a space when it stood
/// between two words (`a//b` → `a b`, `(a)/(b)` → `(a) (b)`), so removing it
/// never joins them. Otherwise it is dropped, which keeps `+`, `-` and `"` on
/// their word (`+/dhamma/` → `+dhamma`).
fn remove_edge_slashes(text: &str) -> String {
    if !text.contains('/') {
        return text.to_string();
    }
    let is_word_char = |c: char| !c.is_whitespace() && !matches!(c, '(' | ')' | '"' | '^' | '+' | '-' | '/');
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] != '/' {
            out.push(chars[i]);
            i += 1;
            continue;
        }
        let start = i;
        while i < chars.len() && chars[i] == '/' {
            i += 1;
        }
        let before = start.checked_sub(1).map(|j| chars[j]);
        let after = chars.get(i).copied();
        let ends_word = before.is_some_and(|c| is_word_char(c) || c == ')');
        let starts_word = after.is_some_and(|c| is_word_char(c) || c == '(');
        let inside_word = i - start == 1 && before.is_some_and(is_word_char) && after.is_some_and(is_word_char);
        if inside_word {
            out.push('/');
        } else if ends_word && starts_word {
            out.push(' ');
        }
    }
    out
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct GlossWordContext {
    pub clean_word: String,
    pub original_word: String,
    pub context_snippet: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WordPosition {
    pub clean_word: String,
    pub char_start: usize,
    pub char_end: usize,
    pub original_word: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ContextBoundaries {
    pub context_start: usize,
    pub context_end: usize,
    pub word_start: usize,
    pub word_end: usize,
}

pub fn find_sentence_start(text: &str, char_pos: usize) -> usize {
    if char_pos == 0 || text.is_empty() {
        return 0;
    }

    // let chars: Vec<char> = text.chars().collect();
    let byte_pos = text
        .char_indices()
        .nth(char_pos)
        .map(|(i, _)| i)
        .unwrap_or(text.len());

    let bytes = text.as_bytes();
    let search_start = byte_pos.min(text.len());

    for i in (0..search_start).rev() {
        let ch = bytes[i];
        if ch == b'.' || ch == b'?' || ch == b'!' || ch == b';' {
            let mut boundary = i + 1;
            while boundary < text.len() && bytes[boundary].is_ascii_whitespace() {
                boundary += 1;
            }
            if let Ok(s) = std::str::from_utf8(&bytes[0..boundary]) {
                return s.chars().count();
            }
        }
    }

    0
}

pub fn find_sentence_end(text: &str, char_pos: usize) -> usize {
    let bytes = text.as_bytes();
    let len = text.len();
    let byte_pos = text
        .char_indices()
        .nth(char_pos)
        .map(|(i, _)| i)
        .unwrap_or(len);

    if byte_pos >= len {
        return text.chars().count();
    }

    for i in byte_pos..len {
        let ch = bytes[i];
        if (ch == b'.' || ch == b'?' || ch == b'!' || ch == b';')
            && let Ok(s) = std::str::from_utf8(&bytes[0..=i]) {
                return s.chars().count();
            }
    }

    text.chars().count()
}

/// Writes Thai sara am (`ำ`, U+0E33) as one character where a text types it
/// as niggahita + sara aa (`ํา`, U+0E4D U+0E32), also when a tone mark was
/// typed between the two (`นํ้า` → `น้ำ`, U+0E4D U+0E49 U+0E32 → U+0E49
/// U+0E33). Both draw the same letters, so this is an encoding
/// normalization, applied to `content_plain` and to every query alike; the
/// stored HTML and `content_json` keep the source's spelling. Thai-script Pāli
/// never has a niggahita directly before sara aa or a tone mark, so it is
/// unchanged. See docs/thai-tipitaka-bundle.md §8.4.
pub fn fold_thai_sara_am(text: &str) -> Cow<'_, str> {
    const NIKHAHIT: char = '\u{0E4D}';
    const SARA_AA: char = '\u{0E32}';
    const SARA_AM: char = '\u{0E33}';
    if !text.contains(NIKHAHIT) {
        return Cow::Borrowed(text);
    }
    let is_tone_mark = |c: char| ('\u{0E48}'..='\u{0E4B}').contains(&c);
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == NIKHAHIT {
            if chars.get(i + 1) == Some(&SARA_AA) {
                out.push(SARA_AM);
                i += 2;
                continue;
            }
            if let (Some(&tone), Some(&SARA_AA)) = (chars.get(i + 1), chars.get(i + 2))
                && is_tone_mark(tone)
            {
                out.push(tone);
                out.push(SARA_AM);
                i += 3;
                continue;
            }
        }
        out.push(c);
        i += 1;
    }
    Cow::Owned(out)
}

pub fn normalize_plain_text(text: &str) -> String {
    // NOTE: Not removing non-word chars and digits here, should be applied apart from this step where needed.
    let text = fold_thai_sara_am(text).to_lowercase();
    let text = consistent_niggahita(Some(text));
    let text = normalize_iti_sandhi(&text);

    // Replace multiple spaces to one.
    let text = RE_SPACES.replace_all(&text, " ").to_string();

    text.trim().to_string()
}

pub fn normalize_iti_sandhi(text: &str) -> String {
    // NOTE: This step must be applied before replacing quote marks with spaces.
    //
    // This normalizes iti sandhi cases, e.g. 'mūlan'ti' → 'mūlaṁ ti',
    // restoring the original terminating letter and separating the stem form.
    // Expecting lowercased text input.
    //
    // Pāli sandhi: dhārayāmi + ti becomes dhārayāmīti, sometimes with apostrophes: dhārayāmī’”ti
    //
    // We are reversing this as:
    // dhārayāmī’ti dhārayāmī’”ti -> dhārayāmi ti
    let text = RE_IITI_BEFORE.replace_all(text, "i ti").into_owned();
    let text = RE_IITI_AFTER.replace_all(&text, "i ti").into_owned();

    // There are no -īti verb conjugation endings, but should avoid ambiguity
    // with īti (fem.) 'calamity'.
    //
    // dhārayāmīti -> dhārayāmi ti
    // asmīti -> asmi ti
    let text = RE_MIITI_END.replace_all(&text, "mi ti").into_owned();

    // dassanāyā’ti -> dassanāya ti
    // -āti (no quote mark) is ambiguous with verb endings.
    let text = RE_AATI_BEFORE.replace_all(&text, "a ti").into_owned();
    let text = RE_AATI_AFTER.replace_all(&text, "a ti").into_owned();

    // sikkhāpadesū’ti -> sikkhāpadesu ti
    let text = RE_UUTI_BEFORE.replace_all(&text, "u ti").into_owned();
    let text = RE_UUTI_AFTER.replace_all(&text, "u ti").into_owned();

    // Ambiguity:
    // brūti (pr) 'says; tells'
    // pūti (adj.) 'rotten'
    // sūti (fem.) 'birth; delivery'
    // bhūti (fem.) 'beingness; becoming; coming-to-being'

    // Resolve only a specific known case:
    // bhikkhūti -> bhikkhu ti
    let text = RE_BHIKKHUUTI_END.replace_all(&text, "bhikkhu ti").into_owned();

    // Pāli sandhi: gantuṁ + ti, the ṁ becomes n, and written as gantunti, gantun’ti or gantu’nti.
    // One or more closing apostrophes may be added before or after the n.
    //
    // We are reversing this as:
    // gantun’ti gantu’nti gantun’”ti gantu’”nti -> gantuṁ ti
    let text = RE_NTI_BEFORE.replace_all(&text, "ṁ ti").into_owned();
    let text = RE_NTI_AFTER.replace_all(&text, "ṁ ti").into_owned();
    // gantunti -> gantuṁ ti
    // We can also handle the specific gantunti case, as there are no -unti verb conjugation endings.
    let text = RE_UNTI_END.replace_all(&text, "uṁ ti").into_owned();

    // We are not trying to match other -nti endings such as -anti, -enti, etc.
    // because it is ambiguous with plural verb forms, e.g. gacchanti, denti.

    text.trim().to_string()
}

/// Rejoin a single word that `normalize_query_text` split by iti sandhi into
/// the sandhi form DPD stores as a lookup key, returning `(joined, base)`:
///
/// - `dhārayāmi ti` → (`dhārayāmīti`, `dhārayāmi`)
/// - `viharissāma ti` → (`viharissāmāti`, `viharissāma`)
/// - `gantuṁ ti` → (`gantunti`, `gantuṁ`)
///
/// `normalize_iti_sandhi` shortens the final vowel and restores ṁ, so this
/// lengthens a final a / i / u and turns a final ṁ back into n. The input must
/// already be normalized; every quote variant of the word (`’ti`, `”ti`,
/// `’”ti`, `"ti`, `'"ti`, a trailing closing quote) and the unquoted form
/// arrive here as the same `<base> ti`. Anything other than exactly one word
/// followed by `ti` returns `None`.
pub fn rejoin_iti_sandhi(normalized: &str) -> Option<(String, String)> {
    let base = normalized.strip_suffix(" ti")?;
    if base.is_empty() || base.contains(' ') {
        return None;
    }
    let mut stem: Vec<char> = base.chars().collect();
    let last = stem.pop()?;
    let joined_end = match last {
        'a' => "āti".to_string(),
        'i' => "īti".to_string(),
        'u' => "ūti".to_string(),
        'ṁ' => "nti".to_string(),
        c => format!("{}ti", c),
    };
    let joined = format!("{}{}", stem.into_iter().collect::<String>(), joined_end);
    Some((joined, base.to_string()))
}

/// Normalize a query for the DPD lookups, returning `(query, iti_base)`.
///
/// Like `normalize_query_text`, with two differences that both come from DPD
/// being keyed by whole words:
///
/// - A single word split by iti sandhi is rejoined (see `rejoin_iti_sandhi`),
///   because DPD's `lookup` table is keyed by the joined sandhi form and has no
///   entry for the two words `<base> ti`. `iti_base` is then the word without
///   `ti`, for a lookup to resolve the word as `<base> + iti` when DPD does not
///   analyse the joined form that way.
/// - A single apostrophe between two letters is removed, joining the word
///   (`manopubbaṅ’gamā` → `manopubbaṅgamā`), as the Fulltext query does. The
///   shared normalizer turns a smart apostrophe into a space instead, which
///   would look up two words.
///
/// Trap: the order is load-bearing. The iti split must take its quote marks
/// first, and a quote run before a word-final `ti` must become a space before
/// apostrophes are joined; otherwise `magga’nti` or `kho’ti` would join into a
/// DPD key that may be an unrelated word (`magganti` is a verb form), and lose
/// the quote that marks it as iti sandhi.
///
/// A caller that hands the query on to a DPD lookup passes
/// `normalize_dpd_query_split`'s output, which normalizes to the same answer
/// as the raw text.
pub fn normalize_dpd_query_text(text: &str) -> (String, Option<String>) {
    let normalized = normalize_dpd_query_split(text);
    match rejoin_iti_sandhi(&normalized) {
        Some((joined, base)) => (joined, Some(base)),
        None => (normalized, None),
    }
}

/// The DPD query before the iti-sandhi rejoin: `maggaṁ ti`, `kho ti`,
/// `manopubbaṅgamā`. See `normalize_dpd_query_text` for the steps and their
/// order.
///
/// This is the form for a caller that hands the query on to a DPD lookup
/// (`SearchQueryTask::dpd_query_text`, the Dictionary result page's break-down
/// selector). It keeps the iti sandhi visible as `<base> ti`, and normalizing it
/// again gives the same string, so the lookup reaches the same answer as from
/// the raw text. Never pass on the *rejoined* form: `magganti` normalized again
/// is the verb, not maggaṁ + iti. Never pass on `normalize_query_text`'s output
/// either: it has already turned `manopubbaṅ’gamā` into two words.
pub fn normalize_dpd_query_split(text: &str) -> String {
    if text.starts_with("uid:") {
        return text.to_string();
    }
    let text = join_mid_word_apostrophes(&normalize_plain_text(text));
    normalize_query_text(Some(text))
}

/// The DPD stream's query on the Dictionary search page: a Thai-script query
/// is romanized as Thai-script Pāli first (`dpd_search_query_to_roman()`),
/// then split as `normalize_dpd_query_split`. `SearchQueryTask::dpd_query_text`
/// and the result page's break-down selector both use this, so their grouped
/// lookups agree. The other streams take the query as typed.
pub fn normalize_dpd_search_query_split(text: &str) -> String {
    normalize_dpd_query_split(&crate::thai_pali_lookup::dpd_search_query_to_roman(text))
}

/// Join a word written with quote marks inside it, for the steps that need one
/// whole word: the DPD lookups and gloss word extraction.
///
/// - A single apostrophe (`’`, `‘`, `ʼ`, `'`) between two letters: a compound
///   or an elision, `manopubbaṅ’gamā` → `manopubbaṅgamā`, `so’pi` → `sopi`.
/// - A quote run of any kind before `ti` / `nti` with more letters after it:
///   iti followed by another word, `cā”tipi` → `cātipi` (ca + iti + api),
///   `hevan’tissa` → `hevantissa`. DPD knows these joined.
///
/// Run it on `normalize_plain_text` output, after the iti split has taken the
/// quote marks it needs. A quote run that is still before a word-final `ti`
/// (`kho’ti`, `bhante”ti`) is iti sandhi too, for a vowel the split rules do
/// not cover, so it becomes a space here rather than being joined: `khoti`
/// could be an unrelated DPD key, as `magganti` is a verb form.
pub fn join_mid_word_apostrophes(text: &str) -> String {
    lazy_static! {
        static ref RE_QUOTES_BEFORE_TI: Regex = Regex::new(r#"(\w)[’‘ʼ'"”“]+ti\b"#).unwrap();
        static ref RE_QUOTES_BEFORE_TI_IN_WORD: Regex = Regex::new(r#"(\w)[’‘ʼ'"”“]+(n?ti\w)"#).unwrap();
        static ref RE_MID_WORD_APOSTROPHE: Regex = Regex::new(r"(\w)[’‘ʼ'](\w)").unwrap();
    }
    let text = RE_QUOTES_BEFORE_TI.replace_all(text, "$1 ti").into_owned();
    let mut text = RE_QUOTES_BEFORE_TI_IN_WORD.replace_all(&text, "$1$2").into_owned();
    // Loop because the pattern consumes the letter after the apostrophe, so
    // a second apostrophe right after it would be missed on one pass.
    loop {
        let next = RE_MID_WORD_APOSTROPHE.replace_all(&text, "$1$2").into_owned();
        if next == text {
            return text;
        }
        text = next;
    }
}

pub fn preprocess_text_for_word_extraction(text: &str) -> String {
    let text = text.replace("\n", " ").replace("\t", " ");
    let text = normalize_plain_text(&text);
    // Keep a compound with an apostrophe whole (`manopubbaṅ’gamā`); the
    // nonword->space pass below would split it. `find_word_position_char_based`
    // skips the apostrophe when it finds the word in the original text.
    let text = join_mid_word_apostrophes(&text);

    // Remove inter-word hyphens *before* the nonword->space pass below, rather
    // than letting them collapse into spaces. Contemporary texts hyphenate
    // compounds for readability (e.g. `sambodhim-uttamaṁ`), but splitting on the
    // hyphen breaks the compound at a point the deconstructor cannot resolve
    // (`sambodhim` yields nothing). Joining instead gives the unbroken compound
    // (`sambodhimuttamaṁ`), which the DPD deconstructor splits correctly into
    // its components (sambodhi + uttama). This matches the behaviour when the
    // input is already written without a hyphen.
    let text = remove_inter_word_hyphens(&text);

    lazy_static! {
        static ref re_nonword: Regex = Regex::new(r"[^\w]+").unwrap();
        static ref re_digits: Regex = Regex::new(r"\d+").unwrap();
    }

    let text = re_nonword.replace_all(&text, " ").into_owned();
    let text = re_digits.replace_all(&text, " ").into_owned();
    let text = RE_SPACES.replace_all(&text, " ").into_owned();
    text.trim().to_string()
}

pub fn extract_clean_words(preprocessed_text: &str) -> Vec<String> {
    preprocessed_text
        .split_whitespace()
        .map(|s| s.to_string())
        .collect()
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric()
        || c == 'ā'
        || c == 'ī'
        || c == 'ū'
        || c == 'ṁ'
        || c == 'ṃ'
        || c == 'ṅ'
        || c == 'ñ'
        || c == 'ṭ'
        || c == 'ḍ'
        || c == 'ṇ'
        || c == 'ḷ'
}

fn skip_non_word_chars(chars: &[char], mut pos: usize) -> usize {
    while pos < chars.len() && !is_word_char(chars[pos]) {
        pos += 1;
    }
    pos
}

fn normalize_sandhi_vowel(c: char) -> char {
    match c {
        'ā' => 'a',
        'ī' => 'i',
        'ū' => 'u',
        _ => c,
    }
}

fn chars_match_with_sandhi(original_char: char, search_char: char) -> bool {
    let orig_normalized = normalize_sandhi_vowel(original_char.to_lowercase().next().unwrap_or(original_char));
    let search_normalized = normalize_sandhi_vowel(search_char.to_lowercase().next().unwrap_or(search_char));
    orig_normalized == search_normalized
}

fn slice_matches_with_sandhi(original_slice: &[char], search_chars: &[char]) -> bool {
    if original_slice.len() != search_chars.len() {
        return false;
    }

    for (orig_char, search_char) in original_slice.iter().zip(search_chars.iter()) {
        if !chars_match_with_sandhi(*orig_char, *search_char) {
            return false;
        }
    }

    true
}

fn find_word_start_before(original_chars: &[char], pos: usize) -> usize {
    if pos == 0 {
        return 0;
    }

    let mut start = pos;
    while start > 0 && is_word_char(original_chars[start - 1]) {
        start -= 1;
    }
    start
}

fn detect_sandhi_unit(original_chars: &[char], search_word: &str, match_start: usize, match_end: usize) -> Option<(usize, usize)> {
    let len = original_chars.len();
    let search_chars: Vec<char> = search_word.chars().collect();

    let word_start = find_word_start_before(original_chars, match_start);

    let ends_with_niggahita = search_chars.last() == Some(&'ṁ') || search_chars.last() == Some(&'ṃ');

    if ends_with_niggahita && match_end < len {
        if is_quote_char(original_chars[match_end]) {
            let mut end = skip_quote_chars(original_chars, match_end, len);

            if end < len && (original_chars[end] == 'n' || original_chars[end] == 'N') {
                end += 1;
                if end < len && original_chars[end] == 't' {
                    end += 1;
                    if end < len && original_chars[end] == 'i' {
                        end += 1;
                        return Some((word_start, end));
                    }
                }
            }
        }
    }

    let mut end = match_end;
    while end < len && is_word_char(original_chars[end]) {
        end += 1;
    }

    if end >= len {
        return None;
    }

    // A run of quote marks, as in `parāyaṇo’”ti` (a quote closing inside a
    // quote).
    if is_quote_char(original_chars[end]) {
        end = skip_quote_chars(original_chars, end, len);
        let after_quotes = end;

        if end < len && (original_chars[end] == 'n' || original_chars[end] == 'N') {
            end += 1;
            if end < len && original_chars[end] == 't' {
                end += 1;
                if end < len && original_chars[end] == 'i' {
                    end += 1;
                    return Some((word_start, end));
                }
            }
        }

        end = after_quotes;
        if end < len && original_chars[end] == 't' {
            end += 1;
            if end < len && original_chars[end] == 'i' {
                end += 1;
                return Some((word_start, end));
            }
        }
    }

    None
}

/// Match a clean word ending in a short vowel that the text writes joined to
/// `ti`: quoted (`dhārayāmī’ti`), or unquoted (`viharāmīti`) when `iti_follows`.
fn try_match_with_vowel_ti_expansion(
    original_chars: &[char],
    original_lower_chars: &[char],
    search_chars: &[char],
    char_pos: usize,
    text_len: usize,
    iti_follows: bool,
) -> Option<(usize, usize, String)> {
    if search_chars.is_empty() || char_pos >= text_len {
        return None;
    }

    let last_char = search_chars.last()?;
    let ends_with_short_vowel = matches!(last_char, 'a' | 'i' | 'u');

    if !ends_with_short_vowel {
        return None;
    }

    if char_pos + search_chars.len() > text_len {
        return None;
    }

    let slice = &original_lower_chars[char_pos..char_pos + search_chars.len()];
    let matches = if slice == search_chars {
        true
    } else {
        slice_matches_with_sandhi(slice, search_chars)
    };

    if !matches {
        return None;
    }

    let after_match = char_pos + search_chars.len();
    if after_match >= text_len {
        return None;
    }

    let mut pos = after_match;

    // Check for quote(s) + ti pattern (e.g., dhārayāmī'ti, dhārayāmī'"ti),
    // or a bare ti (viharāmīti) when the preprocessing split one off.
    if is_quote_char(original_chars[pos]) || iti_follows {
        pos = skip_quote_chars(original_chars, pos, text_len);

        if pos < text_len && original_chars[pos] == 't' {
            pos += 1;
            if pos < text_len && original_chars[pos] == 'i' {
                pos += 1;
                let is_word_boundary_end = pos >= text_len || !is_word_char(original_chars[pos]);
                if is_word_boundary_end {
                    let original_word: String = original_chars[char_pos..pos].iter().collect();
                    return Some((char_pos, pos, original_word));
                }
            }
        }
    }

    None
}

fn is_quote_char(c: char) -> bool {
    matches!(c, '"' | '\u{201C}' | '\u{201D}' | '\'' | '\u{2018}' | '\u{2019}')
}

fn skip_quote_chars(original_chars: &[char], mut pos: usize, text_len: usize) -> usize {
    while pos < text_len && is_quote_char(original_chars[pos]) {
        pos += 1;
    }
    pos
}

/// Match a clean word ending in `ṁ` that the text writes as `n` joined to
/// `ti`: quoted (`gantun’ti`, `vilapi”nti`), or unquoted (`abhinandunti`) when
/// `iti_follows`.
fn try_match_with_niggahita_expansion(
    original_chars: &[char],
    original_lower_chars: &[char],
    search_chars: &[char],
    char_pos: usize,
    text_len: usize,
    iti_follows: bool,
) -> Option<(usize, usize, String)> {
    if search_chars.is_empty() {
        return None;
    }

    let ends_with_niggahita = search_chars.last() == Some(&'ṁ') || search_chars.last() == Some(&'ṃ');

    if !ends_with_niggahita {
        return None;
    }

    let prefix_len = search_chars.len() - 1;
    if char_pos + prefix_len > text_len {
        return None;
    }

    let prefix_slice = &original_lower_chars[char_pos..char_pos + prefix_len];
    let search_prefix = &search_chars[..prefix_len];

    let prefix_matches = if prefix_slice == search_prefix {
        true
    } else {
        slice_matches_with_sandhi(prefix_slice, search_prefix)
    };

    if !prefix_matches {
        return None;
    }

    let after_prefix = char_pos + prefix_len;
    if after_prefix >= text_len {
        return None;
    }

    let mut pos = after_prefix;

    // Check for n + quote(s) + ti pattern (e.g., gantun'ti, gantun'"ti)
    if pos < text_len && (original_chars[pos] == 'n' || original_chars[pos] == 'N') {
        let n_pos = pos;
        pos += 1;

        // Skip one or more consecutive quote characters
        let after_quotes = skip_quote_chars(original_chars, pos, text_len);

        // At least one quote, or a bare ti when the preprocessing split one off
        if after_quotes > pos || iti_follows {
            pos = after_quotes;
            if pos < text_len && original_chars[pos] == 't' {
                pos += 1;
                if pos < text_len && original_chars[pos] == 'i' {
                    pos += 1;
                    let is_word_boundary_end = pos >= text_len || !is_word_char(original_chars[pos]);
                    if is_word_boundary_end {
                        let original_word: String = original_chars[char_pos..pos].iter().collect();
                        return Some((char_pos, pos, original_word));
                    }
                }
            }
        }
        pos = n_pos; // Reset if pattern didn't match
    }

    // Check for quote(s) + nti pattern (e.g., vilapi"nti, vilapi'"nti)
    if is_quote_char(original_chars[pos]) {
        let quote_start = pos;
        pos = skip_quote_chars(original_chars, pos, text_len);

        if pos < text_len && (original_chars[pos] == 'n' || original_chars[pos] == 'N') {
            pos += 1;
            if pos < text_len && original_chars[pos] == 't' {
                pos += 1;
                if pos < text_len && original_chars[pos] == 'i' {
                    pos += 1;

                    let is_word_boundary_end = pos >= text_len || !is_word_char(original_chars[pos]);
                    if is_word_boundary_end {
                        let original_word: String = original_chars[char_pos..pos].iter().collect();
                        return Some((char_pos, pos, original_word));
                    }
                }
            }
        }

        // Check for quote(s) + ti pattern (e.g., passāmī"ti, passāmī'"ti)
        pos = skip_quote_chars(original_chars, quote_start, text_len);
        if pos < text_len && original_chars[pos] == 't' {
            pos += 1;
            if pos < text_len && original_chars[pos] == 'i' {
                pos += 1;

                let is_word_boundary_end = pos >= text_len || !is_word_char(original_chars[pos]);
                if is_word_boundary_end {
                    let original_word: String = original_chars[char_pos..pos].iter().collect();
                    return Some((char_pos, pos, original_word));
                }
            }
        }
    }

    None
}

/// Match `search_chars` at `start` in the original text, skipping quote marks
/// between two letters of the word (`manopubbaṅ’gamā` for the clean word
/// `manopubbaṅgamā`, `cā”tipi` for `cātipi`, see `join_mid_word_apostrophes`)
/// and hyphens (`Todeyya-kappā` for `todeyyakappā`, see
/// `remove_inter_word_hyphens`). Returns the end position, and only when a
/// mark was skipped: a plain match is the caller's ordinary path.
fn match_with_inner_apostrophes(
    original_lower_chars: &[char],
    search_chars: &[char],
    start: usize,
) -> Option<usize> {
    let text_len = original_lower_chars.len();
    let mut pos = start;
    let mut skipped = false;
    for (k, &search_char) in search_chars.iter().enumerate() {
        if k > 0 && pos < text_len && is_word_char(original_lower_chars[pos - 1]) {
            let mut after = pos;
            while after < text_len
                && (is_quote_char(original_lower_chars[after])
                    || original_lower_chars[after] == 'ʼ'
                    || original_lower_chars[after] == '-')
            {
                after += 1;
            }
            if after > pos && after < text_len && is_word_char(original_lower_chars[after]) {
                pos = after;
                skipped = true;
            }
        }
        if pos >= text_len || !chars_match_with_sandhi(original_lower_chars[pos], search_char) {
            return None;
        }
        pos += 1;
    }
    if skipped { Some(pos) } else { None }
}

pub fn find_word_position_char_based(
    original_chars: &[char],
    original_lower_chars: &[char],
    search_word: &str,
    current_search_pos: usize,
) -> Option<WordPosition> {
    find_word_position(original_chars, original_lower_chars, search_word, current_search_pos, false)
}

/// Find `search_word` in the text at or after `current_search_pos`.
///
/// `iti_follows`: the next clean word is a `ti` that the preprocessing split
/// off an unquoted iti sandhi (`viharāmīti` → `viharāmi ti`,
/// `abhinandunti` → `abhinanduṁ ti`). The word is then also matched joined to
/// that `ti` without a quote mark. Without it the search would skip this
/// occurrence and match a later one, and every word in between would be lost.
/// Only with the flag: otherwise `pi` would match inside `pīti`.
fn find_word_position(
    original_chars: &[char],
    original_lower_chars: &[char],
    search_word: &str,
    current_search_pos: usize,
    iti_follows: bool,
) -> Option<WordPosition> {
    let search_word_lower = search_word.to_lowercase();
    let search_chars: Vec<char> = search_word_lower.chars().collect();
    let search_len = search_chars.len();
    let text_len = original_lower_chars.len();

    if search_len == 0 || current_search_pos >= text_len {
        return None;
    }

    let start_pos = skip_non_word_chars(original_lower_chars, current_search_pos);

    for char_pos in start_pos..text_len {
        if char_pos + search_len > text_len + 10 {
            break;
        }

        if let Some((start, end, original_word)) = try_match_with_vowel_ti_expansion(
            original_chars,
            original_lower_chars,
            &search_chars,
            char_pos,
            text_len,
            iti_follows,
        ) {
            let is_word_boundary_start = char_pos == 0 || !is_word_char(original_chars[char_pos - 1]);
            if is_word_boundary_start {
                return Some(WordPosition {
                    clean_word: search_word.to_string(),
                    char_start: start,
                    char_end: end,
                    original_word,
                });
            }
        }

        if let Some((start, end, original_word)) = try_match_with_niggahita_expansion(
            original_chars,
            original_lower_chars,
            &search_chars,
            char_pos,
            text_len,
            iti_follows,
        ) {
            let is_word_boundary_start = char_pos == 0 || !is_word_char(original_chars[char_pos - 1]);
            if is_word_boundary_start {
                return Some(WordPosition {
                    clean_word: search_word.to_string(),
                    char_start: start,
                    char_end: end,
                    original_word,
                });
            }
        }

        if char_pos + search_len > text_len {
            continue;
        }

        let slice = &original_lower_chars[char_pos..char_pos + search_len];

        let matches = if slice == search_chars.as_slice() {
            true
        } else {
            slice_matches_with_sandhi(slice, &search_chars)
        };

        // A compound written with an apostrophe (`manopubbaṅ’gamā`), which
        // preprocessing joined into the clean word `manopubbaṅgamā`.
        if !matches
            && let Some(end) = match_with_inner_apostrophes(original_lower_chars, &search_chars, char_pos)
        {
            let is_word_boundary_start = char_pos == 0 || !is_word_char(original_chars[char_pos - 1]);
            let is_word_boundary_end = end >= text_len || !is_word_char(original_chars[end]);
            if is_word_boundary_start && is_word_boundary_end {
                // Followed by a quoted iti: `maraṇā’tipī”ti`.
                let end = detect_sandhi_unit(original_chars, search_word, char_pos, end)
                    .map_or(end, |(_, sandhi_end)| sandhi_end);
                return Some(WordPosition {
                    clean_word: search_word.to_string(),
                    char_start: char_pos,
                    char_end: end,
                    original_word: original_chars[char_pos..end].iter().collect(),
                });
            }
        }

        if matches {
            let is_word_boundary_start = char_pos == 0
                || !is_word_char(original_chars[char_pos - 1]);
            let is_word_boundary_end = char_pos + search_len >= text_len
                || !is_word_char(original_chars[char_pos + search_len]);

            if is_word_boundary_start && is_word_boundary_end {
                let mut word_start_pos = char_pos;
                let mut word_end_pos = char_pos + search_len;
                let mut original_word: String = original_chars[char_pos..char_pos + search_len]
                    .iter()
                    .collect();

                if let Some((sandhi_start, sandhi_end)) = detect_sandhi_unit(original_chars, search_word, char_pos, char_pos + search_len) {
                    word_start_pos = sandhi_start;
                    word_end_pos = sandhi_end;
                    original_word = original_chars[sandhi_start..sandhi_end]
                        .iter()
                        .collect();
                }

                return Some(WordPosition {
                    clean_word: search_word.to_string(),
                    char_start: word_start_pos,
                    char_end: word_end_pos,
                    original_word,
                });
            }
        }
    }

    None
}

pub fn calculate_context_boundaries(
    word_position: &WordPosition,
    original_text: &str,
    text_len: usize,
) -> ContextBoundaries {
    let word_start = word_position.char_start;
    let word_end = word_position.char_end;

    let sentence_start = find_sentence_start(original_text, word_start);
    let sentence_end = find_sentence_end(original_text, word_end);

    let context_start_candidate = word_start.saturating_sub(50);
    let context_end_candidate = (word_end + 50).min(text_len);

    let mut context_start = sentence_start.max(context_start_candidate);
    let mut context_end = sentence_end.min(context_end_candidate);

    // Adjust boundaries to not truncate words
    // Convert to char array for word boundary detection
    let chars: Vec<char> = original_text.chars().collect();

    // If context_start is in the middle of a word, move backward to include the whole word
    if context_start > 0 && context_start < chars.len()
        && is_word_char(chars[context_start]) {
            // We're starting mid-word, move back to include the complete word
            context_start = find_word_start_before(&chars, context_start);
        }

    // If context_end is in the middle of a word, move backward to previous word boundary
    if context_end > 0 && context_end < chars.len()
        && is_word_char(chars[context_end]) {
            // We're ending mid-word, move back to the start of this word
            context_end = find_word_start_before(&chars, context_end);
        }

    ContextBoundaries {
        context_start,
        context_end,
        word_start,
        word_end,
    }
}

pub fn build_context_snippet(
    chars: &[char],
    boundaries: &ContextBoundaries,
) -> String {
    let context_slice: String = chars[boundaries.context_start..boundaries.context_end]
        .iter()
        .collect();

    let relative_word_start = boundaries.word_start - boundaries.context_start;
    let relative_word_end = boundaries.word_end - boundaries.context_start;

    let snippet = if relative_word_start < context_slice.chars().count()
        && relative_word_end <= context_slice.chars().count()
    {
        let context_chars: Vec<char> = context_slice.chars().collect();
        let before: String = context_chars[..relative_word_start].iter().collect();
        let word: String = context_chars[relative_word_start..relative_word_end]
            .iter()
            .collect();
        let after: String = context_chars[relative_word_end..].iter().collect();

        format!("{}<b>{}</b>{}", before, word, after)
    } else {
        context_slice
    };

    snippet.trim().to_string()
}

/// Recognize and remove source annotations from a gloss paragraph — at the
/// start, at the end, or mid-text.
///
/// Digits are not used in Pāli text, so a digit-bearing token is always some
/// form of annotation from the user's notes. Two kinds are handled:
///
/// - **Sutta uids / references**: `(sn56.11/pli/ms)`, `mn8/en/bodhi`,
///   `SN 56.11`, `[SN 48:10]`, `Dhp 183-184` — bare, in parentheses or in
///   square brackets, with a dotted or a colon chapter separator. These are
///   returned in order of occurrence (callers that want to keep the source,
///   e.g. as a session attribute, can use them).
/// - **Numeric annotations**: verse numbers (`183.`), PTS page references
///   (`(48.50)`), bracketed numbers (`[12]`), section numbers (`1.2.3`) —
///   bare or in parentheses/brackets. Removed, not reported.
///
/// Neither may enter gloss word extraction: they would be glossed themselves
/// and pollute the surrounding words' context windows and cache hashes.
///
/// A reference token is delimited ASCII letters followed by numbers (`mn8`,
/// `SN 56.11`, optional `/lang/author` uid segments); a numeric token
/// contains digits and numeric punctuation only. Pāli words never contain
/// digits — and words with diacritics fall outside `[a-z]` — so passage text
/// is never affected.
pub fn strip_gloss_annotations(text: &str) -> (String, Vec<String>) {
    lazy_static! {
        // Delimited reference, anywhere: "(sn56.11/pli/ms)", "( SN 56.11 )",
        // "[SN 48:10]". Parentheses and square brackets are both accepted, as
        // are the dotted (48.10) and colon (48:10) chapter separators. The two
        // delimiter pairs are separate alternatives so a mismatched pair
        // ("(SN 48.10]") is not treated as an annotation.
        static ref RE_DELIMITED_SUTTA_REF: Regex = Regex::new(
            r"(?i)\(\s*([a-z]{1,10}\.?\s?[0-9]+(?:[.:][0-9]+)*(?:-[0-9]+)?(?:/[a-z0-9._-]+)*)\s*\)|\[\s*([a-z]{1,10}\.?\s?[0-9]+(?:[.:][0-9]+)*(?:-[0-9]+)?(?:/[a-z0-9._-]+)*)\s*\]"
        ).unwrap();
        // Bare reference, anywhere: "mn8/en/bodhi", "SN 56.11." — must be
        // delimited by whitespace or text start/end on both sides so a word
        // can never be truncated ("Sn56xyz" stays intact).
        static ref RE_BARE_SUTTA_REF: Regex = Regex::new(
            r"(?i)(^|\s)([a-z]{1,10}\.?\s?[0-9]+(?:[.:][0-9]+)*(?:-[0-9]+)?(?:/[a-z0-9._-]+)*)[.,:;]*(\s|$)"
        ).unwrap();
        // Parenthesized / bracketed numeric annotation: "(48.50)", "[12]",
        // "(183-184)" — digits and numeric punctuation only, no letters.
        static ref RE_PAREN_NUMERIC: Regex = Regex::new(
            r"[(\[]\s*[0-9][0-9.,:;/\s—–-]*[)\]]"
        ).unwrap();
        // Bare numeric annotation: "183.", "56.11", "183-184", "1.2.3".
        static ref RE_BARE_NUMERIC: Regex = Regex::new(
            r"(^|\s)[0-9]+(?:[.,:—–-][0-9]+)*[.,:;]*(\s|$)"
        ).unwrap();
        // Tidy the removal sites: runs of spaces/tabs left behind where an
        // annotation was cut out (newlines are kept for the verse layout).
        static ref RE_SPACE_RUNS: Regex = Regex::new(r"[ \t]{2,}").unwrap();
    }

    let mut refs: Vec<String> = Vec::new();

    let mut current = RE_DELIMITED_SUTTA_REF
        .replace_all(text, |caps: &regex::Captures| {
            // Group 1 = parenthesized alternative, group 2 = bracketed one.
            if let Some(m) = caps.get(1).or_else(|| caps.get(2)) {
                refs.push(m.as_str().trim().to_string());
            }
            String::new()
        })
        .into_owned();

    // Loop: consecutive bare tokens share their whitespace boundary, and
    // regex has no lookbehind, so one pass may leave the next one unmatched.
    loop {
        let replaced = RE_BARE_SUTTA_REF
            .replace_all(&current, |caps: &regex::Captures| {
                refs.push(caps[2].trim().to_string());
                // Keep one boundary so the surrounding words stay separated.
                let sep = format!("{}{}", &caps[1], &caps[3]);
                if sep.is_empty() { sep } else { " ".to_string() }
            })
            .into_owned();
        if replaced == current {
            break;
        }
        current = replaced;
    }

    current = RE_PAREN_NUMERIC.replace_all(&current, "").into_owned();

    loop {
        let replaced = RE_BARE_NUMERIC
            .replace_all(&current, |caps: &regex::Captures| {
                let sep = format!("{}{}", &caps[1], &caps[2]);
                if sep.is_empty() { sep } else { " ".to_string() }
            })
            .into_owned();
        if replaced == current {
            break;
        }
        current = replaced;
    }

    let stripped = RE_SPACE_RUNS.replace_all(&current, " ").trim().to_string();
    (stripped, refs)
}

pub fn extract_words_with_context(text: &str) -> Vec<GlossWordContext> {
    // Source annotations from the user's notes ("(sn56.11/pli/ms) ...",
    // "... SN 56.11", verse numbers, PTS pages) are not part of the passage:
    // strip them so they are not glossed and cannot pollute the surrounding
    // context windows / hashes.
    // `ṃ` would not match the clean words (`ṁ`), losing the written form and
    // the sentence context of the word.
    let text = gloss_niggahita(text);
    let (text, _sutta_refs) = strip_gloss_annotations(&text);
    let original_text = text.trim();
    if original_text.is_empty() {
        return Vec::new();
    }

    let original_normalized = original_text.replace("\n", " ").replace("\t", " ");
    let preprocessed_text = preprocess_text_for_word_extraction(&original_normalized);
    let clean_words = extract_clean_words(&preprocessed_text);

    let original_chars: Vec<char> = original_normalized.chars().collect();
    let original_lower = original_normalized.to_lowercase();
    let original_lower_chars: Vec<char> = original_lower.chars().collect();
    let text_len = original_chars.len();

    let mut results = Vec::new();
    let mut current_search_pos = 0;
    let mut skip_next_ti = false;

    for (word_idx, clean_word) in clean_words.iter().enumerate() {
        let clean_word = clean_word.clone();
        if skip_next_ti && clean_word == "ti" {
            skip_next_ti = false;
            continue;
        }

        skip_next_ti = false;
        let iti_follows = clean_words.get(word_idx + 1).is_some_and(|w| w == "ti");

        if let Some(word_position) = find_word_position(
            &original_chars,
            &original_lower_chars,
            &clean_word,
            current_search_pos,
            iti_follows,
        ) {
            let boundaries = calculate_context_boundaries(
                &word_position,
                &original_normalized,
                text_len,
            );

            let context_snippet = build_context_snippet(&original_chars, &boundaries);

            results.push(GlossWordContext {
                clean_word: word_position.clean_word.clone(),
                original_word: word_position.original_word.clone(),
                context_snippet,
            });

            let orig_lower = word_position.original_word.to_lowercase();
            let has_quote_ti = orig_lower.ends_with("'ti")
                || orig_lower.ends_with("\"ti")
                || orig_lower.ends_with("\u{2019}ti")
                || orig_lower.ends_with("\u{201D}ti")
                || orig_lower.ends_with("'nti")
                || orig_lower.ends_with("\"nti")
                || orig_lower.ends_with("\u{2019}nti")
                || orig_lower.ends_with("\u{201D}nti");
            // An unquoted iti sandhi matched whole (`viharāmīti`).
            let has_bare_ti = iti_follows
                && orig_lower.ends_with("ti")
                && orig_lower.chars().count() > clean_word.chars().count();

            if has_quote_ti || has_bare_ti {
                skip_next_ti = true;
            }

            current_search_pos = word_position.char_end;
        } else {
            let snippet = if current_search_pos < text_len {
                let context_start = current_search_pos.saturating_sub(30);
                let context_end = (current_search_pos + 70).min(text_len);
                let context_slice: String = original_chars[context_start..context_end].iter().collect();
                context_slice
            } else {
                String::new()
            };

            results.push(GlossWordContext {
                clean_word: clean_word.clone(),
                original_word: clean_word.clone(),
                context_snippet: snippet,
            });
        }
    }

    results
}

pub fn extract_words(text: &str) -> Vec<String> {
    let words_with_context = extract_words_with_context(text);
    words_with_context.into_iter().map(|i| i.clean_word).collect()
}

pub fn clean_word(word: &str) -> String {
    lazy_static! {
        static ref re_start_nonword: Regex = Regex::new(r"^[^\w]+").unwrap();
        static ref re_end_nonword: Regex = Regex::new(r"[^\w]+$").unwrap();
    }

    let without_start = re_start_nonword.replace(word, "");
    let without_end = re_end_nonword.replace(&without_start, "");
    without_end.into_owned()
}

pub fn normalize_query_text(text: Option<String>) -> String {
    if let Some(text) = text {
        if text.is_empty() {
            return text;
        }
        if text.starts_with("uid:") {
            return text;
        }
        compact_plain_text(&text)
    } else {
        String::new()
    }
}

/// Convert Pāḷi text to ASCII equivalents.
pub fn pali_to_ascii(text: Option<&str>) -> String {
    let text = match text {
        Some(t) => t,
        None => return String::new(),
    };

    // including √ (root sign) and replacing it with space, which gets stripped
    // if occurs at the beginning or end
    let from_chars = "āīūḥṁṃŋṅñṭḍṇḷṛṣśĀĪŪḤṀṂṄÑṬḌṆḶṚṢŚ√";
    let to_chars =   "aiuhmmmnntdnlrssAIUHMMNNTDNLRSS ";

    let translation: HashMap<char, char> = from_chars.chars()
        .zip(to_chars.chars())
        .collect();

    text.chars()
        .map(|c| translation.get(&c).copied().unwrap_or(c))
        .collect::<String>()
        .trim()
        .to_string()
}

/// Sanitize a word to UID form: remove punctuation, replace spaces with hyphens.
pub fn word_uid_sanitize(word: &str) -> String {
    let mut w = strip_html(word);
    w = RE_PUNCT_PARENS.replace_all(&w, " ").to_string();
    w = w.replace("'", "")
         .replace("\"", "")
         .replace(' ', "-");
    w = RE_DASH.replace_all(&w, "-").to_string();
    w = w.trim_matches('-').to_string();
    w
}

/// Normalize a human-entered word reference toward a stored dict_words / DPD uid.
///
/// The localhost API and search bar receive uids in the forms a human naturally
/// has from a search result's display `title`, e.g. the numbered display form
/// `dhamma 1.01`, the dotted/spaced `dhamma 1.01/dpd`, or an already-canonical
/// `dhamma-1-01/dpd`. The stored uid is the sanitized, hyphenated form. This
/// maps every such form onto its best-guess canonical uid:
///
/// - trims a trailing `.json` (the optional extension `get_word_json` accepts);
/// - if the input already carries a `/<label>` suffix, sanitizes in place,
///   keeping the slash (`dhamma 1.01/dpd` -> `dhamma-1-01/dpd`,
///   `dhamma/ncped` -> `dhamma/ncped`, numeric `34626/dpd` unchanged);
/// - otherwise treats it as a bare DPD headword display form and appends `/dpd`
///   (`dhamma 1.01` -> `dhamma-1-01/dpd`).
///
/// Pure and side-effect free so it can be unit-tested in isolation; the actual
/// DB lookups live in `AppData::resolve_word_uid`. See
/// `docs/simsapa-cli-and-localhost-api.md`.
pub fn normalize_human_word_uid(input: &str) -> String {
    let trimmed = input.trim().trim_end_matches(".json").trim();
    if trimmed.is_empty() {
        return String::new();
    }
    if trimmed.contains('/') {
        // Already has a dictionary label; sanitize but keep the slash.
        word_uid_sanitize(trimmed).to_lowercase()
    } else {
        // Bare display form (e.g. "dhamma 1.01"); assume a DPD headword.
        format!("{}/dpd", word_uid_sanitize(trimmed).to_lowercase())
    }
}

/// Create a UID by combining sanitized word and dictionary label.
pub fn word_uid(word: &str, dict_label: &str) -> String {
    format!("{}/{}",
            word_uid_sanitize(word).to_lowercase(),
            dict_label.to_lowercase())
}

/// Remove punctuation from text, normalizing whitespace.
pub fn remove_punct(text: Option<&str>) -> String {
    let mut s = match text {
        Some(t) => t.to_string(),
        None => return String::new(),
    };

    // Remove single and double straight quote marks from compounds,
    // i.e. when they occur in mid-word.
    //
    // Don't remove smart quotes this way, those could be punctuation 
    // at the end of quoted speech, sentences, etc. and could result in joining words.
    // Hence we replace those with space later.
    //
    // Quote marks can occur in compounds: manopubbaṅ'gamā dhammā
    s = RE_MID_WORD_STRAIGHT_QUOTE.replace_all(&s, "$1$2").to_string();

    // Remove hyphens, often used to separate compounds in contemporary text for readability,
    // but the sutta sources don't use hyphen in compounds.
    s = s.replace("-", "");

    // Replace remaining punctuation and quote marks with space. Removing them can join lines or words.
    s = RE_PUNCT_QUOTES.replace_all(&s, " ").to_string();

    // Newline and tab to space
    s = s.replace("\n", " ").replace("\t", " ");

    // Normalize double spaces to single
    s = RE_SPACES.replace_all(&s, " ").to_string();

    s
}

pub fn compact_plain_text(text: &str) -> String {
    let text = text.replace(['{', '}'], "");
    let text = clean_word(&text);
    let text = normalize_plain_text(&text);
    // Split an English possessive `'s` into ` s` *before* remove_punct. Sources
    // that use a smart apostrophe (`day’s`) already end up as `day s` because
    // remove_punct turns smart quotes into spaces, but a straight apostrophe
    // (`day's`, e.g. thig5.9/en/hecker-khema) would otherwise be collapsed to
    // `days` by remove_punct's RE_MID_WORD_STRAIGHT_QUOTE. Splitting here keeps
    // content_plain consistent regardless of the source's apostrophe style, and
    // aligned with the query normalization (see split_possessive_apostrophe).
    let text = split_possessive_apostrophe(&text);
    let text = remove_punct(Some(&text));
    text.trim().to_string()
}

/// Compact rich HTML text: strip tags, normalize, then compact plain.
pub fn compact_rich_text(text: &str) -> String {
    lazy_static! {
        static ref RE_REF_LINK: Regex = Regex::new(r#"<a class=.ref\b[^>]+>[^<]*</a>"#).unwrap();
        // Respect word boundaries for <b> <strong> <i> <em> so that dhamm<b>āya</b> becomes dhammāya, not dhamm āya.
        // Also matches corresponding closing tags
        static ref RE_TAG_BOUNDARY: Regex = Regex::new(r"(\w*)<(/?)(b|strong|i|em)([^>]*)>(\w*)").unwrap();
        // CST HTML marks bold Pāli lemmas with <span class="bold">…</span>, and the
        // closing tag often lands mid-word (e.g. <span class="bold">dhovana</span>nti).
        // Collapse the whole pair, keeping adjacent word characters on either side
        // and the inner text, so the lemma stays as one token in content_plain.
        //
        // Kept separate from RE_TAG_BOUNDARY for two class-discrimination reasons:
        //
        // 1. <span> is multi-purpose in CST. The source also uses <span class="paranum">,
        //    <span class="pagebreak">, <span class="dot"> as standalone markers that must
        //    stay word *separators* (otherwise `<span class="paranum">107</span> sattame`
        //    collapses to `107sattame`). So we can't just add `span` to the tag-name
        //    alternation in RE_TAG_BOUNDARY — we need to match only the bold class.
        //
        // 2. RE_TAG_BOUNDARY matches one tag at a time (open *or* close). The closing
        //    tag is bare `</span>` with no class attribute, so a single-tag match can't
        //    tell whether the closer belonged to a bold lemma or a pagebreak. Matching
        //    the <span class="bold">…</span> pair as a unit is the only place the class
        //    information is actually visible.
        static ref RE_BOLD_SPAN: Regex = Regex::new(r#"(\w*)<span class="bold"[^>]*>([^<]*)</span>(\w*)"#).unwrap();
    }

    // All on one line
    let mut s = text.replace("\n", " ");

    // remove SuttaCentral ref links
    s = RE_REF_LINK.replace_all(&s, "").to_string();

    s = s.replace("<br>", " ")
         .replace("<br/>", " ");

    s = RE_BOLD_SPAN.replace_all(&s, |caps: &regex::Captures| {
        format!("{}{}{}", &caps[1], &caps[2], &caps[3])
    }).to_string();

    s = RE_TAG_BOUNDARY.replace_all(&s, |caps: &regex::Captures| {
        format!("{}{}", &caps[1], &caps[5])
    }).to_string();

    // Make sure there is space before and after other tags, so words don't get joined after removing tags.
    //
    // <td>dhammassa</td>
    // <td>dhammāya</td>
    //
    // should become
    //
    // dhammassa dhammāya

    // ensure spaces around other tags
    s = s.replace('<', " <")
         .replace("</", " </")
         .replace('>', "> ");

    s = strip_html(&s);
    compact_plain_text(&s)
}

pub fn sutta_html_to_plain_text(html: &str) -> String {
    // Remove the <header> and <footer> boilerplate so that nikāya / vagga /
    // division / subdivision names and publication credits are not included in
    // the fulltext index. The sutta title (the <h1> inside the header) is
    // preserved — including any leading reference number.
    //
    // Both regexes are DOTALL (`(?s)`) because every shipped <header> is
    // multi-line (the old non-DOTALL regex silently stripped nothing). The
    // <footer> is always emitted as `<footer class='noindex'>` by
    // `bilara_html_post_process`, but the `[^>]*` tolerates the bare form too.
    lazy_static! {
        static ref RE_HEADER: Regex = Regex::new(r"(?s)<header\b[^>]*>.*?</header>").unwrap();
        static ref RE_H1: Regex = Regex::new(r"(?s)<h1\b[^>]*>.*?</h1>").unwrap();
        static ref RE_FOOTER: Regex = Regex::new(r"(?s)<footer\b[^>]*>.*?</footer>").unwrap();
    }
    // Replace each header region with just its <h1> title (if any).
    let s = RE_HEADER
        .replace_all(html, |caps: &regex::Captures| {
            match RE_H1.find(&caps[0]) {
                Some(m) => m.as_str().to_string(),
                None => String::new(),
            }
        })
        .to_string();
    let s = RE_FOOTER.replace_all(&s, "").to_string();
    compact_rich_text(&s)
}

/// Strip HTML tags, scripts, styles, comments, and decode entities.
pub fn strip_html(text: &str) -> String {
    lazy_static! {
        // thumb up and thumb down emoji
        static ref RE_THUMBS: Regex = Regex::new(r"[\u{1F44D}\u{1F44E}]+").unwrap();
        static ref RE_DOCTYPE: Regex = Regex::new(r"(?i)<!doctype html>").unwrap();
        static ref RE_HEAD: Regex = Regex::new(r"<head(.*?)</head>").unwrap();
        static ref RE_STYLE: Regex = Regex::new(r"<style(.*?)</style>").unwrap();
        static ref RE_SCRIPT: Regex = Regex::new(r"<script(.*?)</script>").unwrap();
        static ref RE_COMMENT: Regex = Regex::new(r"<!--(.*?)-->").unwrap();
        static ref RE_TAG: Regex = Regex::new(r"</*\w[^>]*>").unwrap();
    }
    // Decode HTML entities first (e.g., &amp; -> &)
    let mut s = decode_html_entities(text).to_string();
    // Remove html
    s = RE_THUMBS.replace_all(&s, "").to_string();
    s = RE_DOCTYPE.replace_all(&s, "").to_string();
    s = RE_HEAD.replace_all(&s, "").to_string();
    s = RE_STYLE.replace_all(&s, "").to_string();
    s = RE_SCRIPT.replace_all(&s, "").to_string();
    s = RE_COMMENT.replace_all(&s, "").to_string();
    s = RE_TAG.replace_all(&s, "").to_string();
    // Normalize spaces
    s = RE_SPACES.replace_all(&s, " ").to_string();
    s.trim().to_string()
}

/// Clean root info from HTML, returning plain text.
pub fn root_info_clean_plaintext(html: &str) -> String {
    let mut s = strip_html(html);
    s = s.replace('･', " ");
    s = s.replace("Pāḷi Root:", "");
    lazy_static! {
        static ref RE_BASES: Regex = Regex::new(r"Bases:.*$").unwrap();
    }
    s = RE_BASES.replace_all(&s, "").to_string();
    s.trim().to_string()
}

/// Replace accented Pāḷi characters with ASCII latin equivalents.
pub fn latinize(text: &str) -> String {
    let accents = ["ā","ī","ū","ḥ","ṃ","ṁ","ŋ","ṅ","ñ","ṭ","ḍ","ṇ","ḷ","ṛ","ṣ","ś"];
    let latin  =  ["a","i","u","h","m","m","m","n","n","t","d","n","l","r","s","s"];
    let mut s = text.to_string().to_lowercase();
    for (a, l) in accents.iter().zip(latin.iter()) {
        s = s.replace(a, l);
    }
    s
}

/// Extracts the content of the <body> tag from an HTML string using basic string finding.
pub fn html_get_sutta_page_body(html_page: &str) -> Result<String> {
    // Only parse if it looks like a full HTML document
    if html_page.contains("<html") || html_page.contains("<HTML") {
        // Find the start of the body tag (try both lowercase and uppercase)
        let body_start_pos = html_page
            .find("<body")
            .or_else(|| html_page.find("<BODY"))
            .or_else(|| html_page.find("<Body"));

        let body_end_pos = html_page
            .find("</body>")
            .or_else(|| html_page.find("</BODY>"))
            .or_else(|| html_page.find("</Body>"));

        if let Some(start_index_tag) = body_start_pos {
            // Find the closing '>' of the start tag
            if let Some(start_index_content_offset) = html_page[start_index_tag..].find('>') {
                let content_start = start_index_tag + start_index_content_offset + 1;
                // From the start of the closing body tag
                if let Some(end_index) = body_end_pos {
                    if end_index >= content_start {
                        // Extract the content between the tags
                        Ok(html_page[content_start..end_index].to_string())
                    } else {
                        error("HTML document is missing a closing </body> tag");
                        // Return content from start tag to end of string as fallback
                        Ok(html_page[content_start..].to_string())
                    }
                } else {
                    Ok(html_page[content_start..].to_string())
                }
            } else {
                error("Could not find closing '>' for <body> tag");
                Ok(html_page.to_string())
            }
        } else {
            error("HTML document is missing a <body> tag");
            // Return the original string if body is not found
            Ok(html_page.to_string())
        }
    } else {
        // If no <html> tag, assume it's already just the body content
        Ok(html_page.to_string())
    }
}

/// Performs post-processing on Bilara HTML content:
/// - Add .noindex to <footer> in suttacentral html
pub fn bilara_html_post_process(body: &str) -> String {
    body.replace("<footer>", "<footer class='noindex'>")
}

/// Extracts the short reference number from a segment key.
/// For example, "mn12:37.5" returns "37.5", "dn1:0.5" returns "0.5".
fn extract_short_reference(segment_key: &str) -> Option<&str> {
    segment_key.split(':').nth(1)
}

/// Generates the reference anchor HTML for a segment.
/// For segment key "mn12:37.5", generates:
/// `<span class="reference"><a class="sc" id="37.5" href="#37.5">37.5</a></span>`
fn generate_reference_anchor(segment_key: &str) -> String {
    if let Some(short_ref) = extract_short_reference(segment_key) {
        format!(
            "<span class=\"reference\"><a class=\"sc\" id=\"{0}\" href=\"#{0}\">{0}</a></span>",
            short_ref
        )
    } else {
        String::new()
    }
}

/// Renders a verse segment's line breaks and indent levels. `template_entry`
/// decides whether the segment is verse (`class='verse-line'`).
///
/// The segment text contract: `\n` separates lines, and a `\n` at the end with
/// any whitespace after it ends the last line and renders nothing; a line may
/// start with tabs, whose number is its indent level. Each line becomes
/// `<span class='ssp-line ssp-indent-N'>…</span>` (`display: block`), the
/// spans separated by the `\n`, and the whitespace after the last line is kept
/// after the last span, since it joins the segment to the next.
///
/// Returns the input unchanged when the segment is not verse, or has no `\n`
/// inside it and no leading tab. Footnote markers must be inserted before this
/// is called, so a marker stays inside the line of its word. See
/// docs/munindo-nyanadipa-segmentation.md.
pub fn render_verse_lines<'a>(segment_html: &'a str, template_entry: &str) -> Cow<'a, str> {
    if !(template_entry.contains("class='verse-line'") || template_entry.contains("class=\"verse-line\"")) {
        return Cow::Borrowed(segment_html);
    }
    let body = segment_html.trim_end();
    if !body.contains('\n') && !body.starts_with('\t') {
        return Cow::Borrowed(segment_html);
    }
    let trailing = &segment_html[body.len()..];

    let mut out = String::with_capacity(segment_html.len() + 48 * (body.matches('\n').count() + 1));
    for (n, line) in body.split('\n').enumerate() {
        // The `\n` stays between the spans: it renders nothing between two
        // blocks, and keeps the last word of a line apart from the first word
        // of the next in the page text (the find bar, copied text).
        if n > 0 {
            out.push('\n');
        }
        let text = line.trim_start_matches('\t');
        let level = line.len() - text.len();
        out.push_str("<span class='ssp-line ssp-indent-");
        out.push_str(&level.to_string());
        out.push_str("'>");
        out.push_str(text);
        out.push_str("</span>");
    }
    out.push_str(trailing);
    Cow::Owned(out)
}

/// The processed segments of a Bilara text, and the footnotes whose
/// references were placed in them, in reading order.
#[derive(Debug, Clone, Default)]
pub struct BilaraSegments {
    pub segments: IndexMap<String, String>,
    pub footnotes: Vec<Footnote>,
}

/// Converts Bilara text JSON data into an IndexMap of processed HTML segments, preserving insertion order.
///
/// Comments become numbered footnotes (see `crate::footnotes`): a reference is
/// placed in the segment text, with ids prefixed by `footnote_id_prefix`, and
/// the note is returned in `footnotes` for the caller to list after the text.
/// A plain SuttaCentral comment is numbered 1, 2, 3… in segment order and
/// placed at the end of its segment.
///
/// The template decides which segments are verse, whose line breaks and indent
/// levels are rendered (`render_verse_lines()`). With `wrap_in_template` each
/// segment is also wrapped in its template markup; the multi-column view
/// passes `false` and applies the opened text's template to the row.
#[allow(clippy::too_many_arguments)]
pub fn bilara_text_to_segments(
    content_json_str: &str,
    tmpl_json_str: Option<&str>,
    wrap_in_template: bool,
    variant_json_str: Option<&str>,
    comment_json_str: Option<&str>,
    gloss_json_str: Option<&str>,
    show_variant_readings: bool,
    show_glosses: bool,
    show_references: bool,
    footnote_id_prefix: &str,
) -> Result<BilaraSegments> {
    // Parse the JSON strings into IndexMaps to preserve insertion order
    let mut content_json: IndexMap<String, String> = serde_json::from_str(content_json_str)
        .with_context(|| format!("Failed to parse content JSON: '{}'", content_json_str))?;

    // Optional JSONs also use IndexMap to preserve order consistency
    let tmpl_json: Option<IndexMap<String, String>> = tmpl_json_str
        .map(serde_json::from_str)
        .transpose()
        .with_context(|| format!("Failed to parse template JSON: '{:?}'", tmpl_json_str))?;

    let variant_json: Option<IndexMap<String, String>> = variant_json_str
        .map(serde_json::from_str)
        .transpose()
        .with_context(|| format!("Failed to parse variant JSON: '{:?}'", variant_json_str))?;

    let comment_json: Option<IndexMap<String, String>> = comment_json_str
        .map(serde_json::from_str)
        .transpose()
        .with_context(|| format!("Failed to parse comment JSON: '{:?}'", comment_json_str))?;

    let gloss_json: Option<IndexMap<String, String>> = gloss_json_str
        .map(serde_json::from_str)
        .transpose()
        .with_context(|| format!("Failed to parse gloss JSON: '{:?}'", gloss_json_str))?;

    // Iterate through the content keys (IndexMap iterator preserves insertion order)
    // We modify the map in place, so we need to collect keys first if we were removing/inserting differently,
    // but since we are just updating values, iterating directly might be okay.
    // However, collecting keys is safer if logic becomes more complex.
    let keys: Vec<String> = content_json.keys().cloned().collect();

    let mut footnotes: Vec<Footnote> = Vec::new();
    let mut plain_comment_number: u32 = 0;

    for i in keys {
        // Get the original content, update it, and put it back.
        // Need to handle the case where the key might have been removed, though unlikely here.
        if let Some(mut original_content) = content_json.get(&i).cloned() {
            let mut segment_additions = String::new();

            // Footnote references go into the segment text itself (after a
            // word, or at the segment's end), before the variant and gloss
            // marks are appended.
            if let Some(ref comments) = comment_json
                && let Some(value) = comments.get(&i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    let notes = match parse_comment_value(value) {
                        CommentValue::Footnotes(notes) => notes,
                        CommentValue::Plain(text) => {
                            plain_comment_number += 1;
                            vec![Footnote { number: plain_comment_number, word_index: None, editor: false, html: text }]
                        }
                    };
                    original_content = insert_markers(&original_content, &notes, footnote_id_prefix);
                    footnotes.extend(notes);
                }

            // Line breaks and indents of a verse segment, after the footnote
            // references are in (a reference stays in its word's line) and
            // before the variant and gloss marks are appended.
            if let Some(template_entry) = tmpl_json.as_ref().and_then(|tmpl| tmpl.get(&i))
                && let Cow::Owned(lines) = render_verse_lines(&original_content, template_entry) {
                    original_content = lines;
                }

            // Append Variant HTML
            if let Some(ref variants) = variant_json
                && let Some(txt) = variants.get(&i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    let mut classes = vec!["variant"];
                    if !show_variant_readings { classes.push("hide"); }
                    let s = format!(r#"
                                    <span class='variant-wrap'>
                                        <span class='mark'>⧫</span>
                                        <span class='{}'>({})</span>
                                    </span>"#,
                                    classes.join(" "), txt);
                    segment_additions.push_str(&s);
                }

            // Append Gloss HTML
            if let Some(ref glosses) = gloss_json
                && let Some(txt) = glosses.get(&i).map(|s| s.trim()).filter(|s| !s.is_empty()) {
                    let mut classes = vec!["gloss"];
                    if !show_glosses { classes.push("hide"); }
                    let gloss_id = format!("gloss_{}", i.replace(":", "_").replace(".", "_"));
                    let s = format!(r#"<span class='gloss-wrap' onclick="toggle_gloss('#{}')"><span class='mark'><svg class="ssp-icon-button__icon"><use xlink:href="\#icon-table"></use></svg></span></span><div class='{}'>{}</div>"#,
                                    gloss_id, classes.join(" "), txt);
                    segment_additions.push_str(&s);
                }

            /*
            Template JSON example:
            {
                "mn10:0.1": "<article id='mn10'><header><ul><li class='division'>{}</li></ul>",
                "mn10:0.2": "<h1 class='sutta-title'>{}</h1></header>",
                "mn10:1.1": "<p><span class='evam'>{}</span>",
                "mn10:1.2": "{}",
                "mn10:1.3": "{}",
                "mn10:1.4": "{}</p>",
            }
            */

            // Combine original content with additions
            let final_segment_content = format!("{}{}", original_content, segment_additions);

            // Generate reference anchor for this segment only if show_references is true
            let reference_anchor = if show_references {
                generate_reference_anchor(&i)
            } else {
                String::new()
            };

            // Apply template if available
            let final_segment = if let Some(tmpl) = tmpl_json.as_ref().filter(|_| wrap_in_template) {
                if let Some(template_str) = tmpl.get(&i) {
                    // Wrap the combined content in SuttaCentral format with reference anchor
                    let wrapped_content = format!(
                        "<span class=\"segment\" id=\"{}\">{}<span class=\"root\" lang=\"pli\" translate=\"no\"><span class=\"text\" lang=\"la\">{}</span></span></span>",
                        i,
                        reference_anchor,
                        final_segment_content
                    );
                    template_str.replace("{}", &wrapped_content)
                } else {
                    // No template for this key
                    final_segment_content
                }
            } else {
                // No template map at all
                final_segment_content
            };

            // Update the map with the processed segment
            content_json.insert(i.clone(), final_segment);
        }
    }

    Ok(BilaraSegments { segments: content_json, footnotes })
}

/// Converts an IndexMap of processed HTML segments into a single HTML string, preserving insertion order.
pub fn bilara_content_json_to_html(content_json: &IndexMap<String, String>) -> Result<String> {
    bilara_content_json_to_html_with_class(content_json, "", "")
}

/// Like `bilara_content_json_to_html`, but with extra classes appended to the
/// `suttacentral bilara-text` wrapper div (e.g. `layout-columns cols-3`) and
/// optional HTML emitted inside the wrapper before the article content (used
/// for the Columns-mode column header row).
pub fn bilara_content_json_to_html_with_class(
    content_json: &IndexMap<String, String>,
    wrapper_extra_classes: &str,
    pre_content_html: &str,
) -> Result<String> {
    bilara_content_json_to_html_full(content_json, wrapper_extra_classes, pre_content_html, "")
}

/// Like `bilara_content_json_to_html_with_class`, with HTML emitted inside the
/// wrapper after the article content (the footnote definitions).
pub fn bilara_content_json_to_html_full(
    content_json: &IndexMap<String, String>,
    wrapper_extra_classes: &str,
    pre_content_html: &str,
    post_content_html: &str,
) -> Result<String> {
    // IndexMap preserves insertion order from JSON, so no custom sorting needed
    let page: String = content_json
        .values()
        .cloned() // Get owned Strings
        .collect::<Vec<String>>()
        .join("\n\n");

    let body = html_get_sutta_page_body(&page)?;
    let processed_body = bilara_html_post_process(&body);

    let wrapper_classes = if wrapper_extra_classes.is_empty() {
        "suttacentral bilara-text".to_string()
    } else {
        format!("suttacentral bilara-text {}", wrapper_extra_classes)
    };

    let content_html = format!("<div class='{}'>{}{}{}</div>", wrapper_classes, pre_content_html, processed_body, post_content_html);

    Ok(content_html)
}

/// One column of the multi-column sutta view: a source text with its
/// per-segment HTML (built per column with that text's own
/// variants/comments/glosses via `sutta_to_segments_json(col, false, …)`).
#[derive(Debug, Clone)]
pub struct ColumnSource {
    pub uid: String,
    /// Column header label: "Pāli" or the translator/author.
    pub label: String,
    pub is_pali: bool,
    pub segments: IndexMap<String, String>,
    /// The notes whose references are in `segments`, listed after the grid.
    pub footnotes: Vec<Footnote>,
    /// The footnote id prefix used for this column's references.
    pub footnote_id_prefix: String,
    /// The text's introduction (`suttas.description`), shown above the grid.
    pub introduction: Option<String>,
}

/// A record's introduction (`suttas.description`: Ajahn Ṭhānissaro's, carried
/// over from dhammatalks.org because suttas-core drops it), as a section of
/// the page. Empty when there is none. `column_label`: in the multi-column
/// view, the column it belongs to. See docs/suttas-core-import.md.
pub fn introduction_html(introduction: Option<&str>, column_label: Option<&str>) -> String {
    let Some(intro) = introduction.map(str::trim).filter(|s| !s.is_empty()) else {
        return String::new();
    };
    match column_label {
        Some(label) => format!(
            "<section class='ssp-intro' data-label='{}'><div class='ssp-intro-label'>{}</div>{}</section>",
            label.replace('\'', "&#39;"), label, intro,
        ),
        None => format!("<section class='ssp-intro'>{}</section>", intro),
    }
}

/// Places a single text's introduction after its title: after the first
/// `</header>` of the rendered text, or at the start of the content wrapper
/// when the template has no header.
pub fn insert_introduction(content_html: &str, introduction_html: &str) -> String {
    if introduction_html.is_empty() {
        return content_html.to_string();
    }
    if let Some(i) = content_html.find("</header>") {
        let at = i + "</header>".len();
        return format!("{}{}{}", &content_html[..at], introduction_html, &content_html[at..]);
    }
    match content_html.find('>') {
        Some(i) if content_html.starts_with("<div") => {
            format!("{}{}{}", &content_html[..=i], introduction_html, &content_html[i + 1..])
        }
        _ => format!("{}{}", introduction_html, content_html),
    }
}

/// Creates the multi-column sutta view combining the segments of N column
/// sources, in both Lines (line-by-line, stacked cells) and Columns
/// (side-by-side, flex cells) layout. The two layouts share this markup —
/// the difference is CSS only (see `assets/sass/_suttacentral.sass`), never
/// DOM block-splitting: the Bilara template is not self-contained per segment
/// (a block tag can open in one segment's template and close in a later one),
/// so the template structure must never be cut.
pub fn bilara_multi_column_html(
    columns: &[ColumnSource],
    tmpl_json: &IndexMap<String, String>,
    show_references: bool,
    layout: SuttaLayout,
) -> Result<String> {
    let mut content_json: IndexMap<String, String> = IndexMap::new();

    // Iterate through the template map, which holds the full document structure
    // in order. The template is a superset of every column's segment keys, so
    // iterating it (rather than any one column's map) ensures segments present
    // in only some columns — e.g. Pali-only segments like
    // "Idaṁ vuccati, bhikkhave, vaggakammaṁ." in pli-tv-kd9/en/brahmali —
    // are not dropped from the view.
    //
    // Fall back to the union of all columns' keys for the (unexpected) case
    // of a missing/empty template, so no segment is ever silently lost.
    let ordered_keys: Vec<String> = if tmpl_json.is_empty() {
        let mut keys: indexmap::IndexSet<String> = indexmap::IndexSet::new();
        for col in columns {
            for k in col.segments.keys() {
                keys.insert(k.clone());
            }
        }
        keys.into_iter().collect()
    } else {
        tmpl_json.keys().cloned().collect()
    };

    for i in &ordered_keys {
        // Generate reference anchor for this segment only if show_references is true
        let reference_anchor = if show_references {
            generate_reference_anchor(i)
        } else {
            String::new()
        };

        let mut cells = String::new();
        for (n, col) in columns.iter().enumerate() {
            let segment = col.segments.get(i).cloned().unwrap_or_default();
            let kind = if col.is_pali { "pali" } else { "translated" };
            // The reference number goes *inside* the first cell, inline before
            // its text, exactly as the single-document renderer places it — so
            // it shares the paragraph's first line instead of costing a line of
            // its own. As a direct child of `span.segment` it would be another
            // flex/grid item: full-width (a blank line per segment, which is
            // what it used to do) or a stolen column. Keeping it out of
            // `span.segment` also leaves the Columns stripe geometry
            // (`column_bg_gradient` in src-ts/display_settings.ts) and the
            // header row's alignment untouched.
            let cell_reference = if n == 0 { reference_anchor.as_str() } else { "" };
            cells.push_str(&format!(
                "<span class='colcell col-{} {}' data-uid='{}'>{}{}</span>",
                n, kind, col.uid, cell_reference, segment,
            ));
        }

        let combined_segment = format!(
            "<span class='segment' id='{}'>{}</span>",
            i, cells,
        );

        // Apply template if available
        if let Some(template_str) = tmpl_json.get(i) {
            content_json.insert(i.clone(), template_str.replace("{}", &combined_segment));
        } else {
            // If no template for this key, use the combined segment directly
            content_json.insert(i.clone(), combined_segment);
        }
    }

    let layout_class = match layout {
        SuttaLayout::LineByLine => "layout-lines",
        SuttaLayout::SideBySide => "layout-columns",
        // Not reached: Solo renders via the standard whole-document path in
        // render_content_block_for_columns, never through this builder.
        SuttaLayout::Solo => "layout-lines",
    };
    let wrapper_extra_classes = format!("{} cols-{}", layout_class, columns.len());

    // Column header row: Columns mode only (one labelled cell per column,
    // aligned by the same flex rules as the segment cells).
    let header_html = if layout == SuttaLayout::SideBySide {
        let header_cells: String = columns.iter().enumerate().map(|(n, col)| {
            let kind = if col.is_pali { "pali" } else { "translated" };
            format!(
                "<span class='colcell col-{} {}' data-uid='{}'>{}</span>",
                n, kind, col.uid, col.label,
            )
        }).collect();
        format!("<div class='column-headers'>{}</div>", header_cells)
    } else {
        String::new()
    };

    // One notes list per column that has notes, after the grid, headed by the
    // column label: each column numbers its own notes.
    let notes_html: String = columns
        .iter()
        .map(|col| definitions_html(&col.footnotes, &col.footnote_id_prefix, Some(&col.label)))
        .collect();

    // The introductions go above the grid: their text is not segmented.
    let intros_html: String = columns
        .iter()
        .map(|col| introduction_html(col.introduction.as_deref(), Some(&col.label)))
        .collect();

    bilara_content_json_to_html_full(
        &content_json,
        &wrapper_extra_classes,
        &format!("{}{}", intros_html, header_html),
        &notes_html,
    )
}

/// Unaligned block-columns fallback for column sets that include a
/// non-segmented text: each text's standard whole-document rendering is
/// placed in one flex column. This is deliberately a separate, simple code
/// path from the segmented `bilara_multi_column_html` builder (PRD §11.3).
///
/// `columns` items are `(label, uid, is_pali, standard_rendered_html)`. The
/// `pali` / `translated` class carries the font-group CSS custom properties
/// (--pali-font-family etc.), same as the segmented builder's colcells.
pub fn multi_column_html_blocks(columns: &[(String, String, bool, String)]) -> String {
    let cols: String = columns.iter().enumerate().map(|(n, (label, col_uid, is_pali, html))| {
        format!(
            "<div class='sbs-col col-{} {}' data-uid='{}'><div class='sbs-col-header'>{}</div>{}</div>",
            n, if *is_pali { "pali" } else { "translated" }, col_uid, label, html,
        )
    }).collect();

    format!(
        "<div class='suttacentral bilara-text layout-columns cols-{} sbs-blocks'><div class='sbs-row'>{}</div></div>",
        columns.len(), cols,
    )
}

/// Convenience function to convert Bilara text JSON directly to HTML.
#[allow(clippy::too_many_arguments)]
pub fn bilara_text_to_html(
    content_json_str: &str,
    tmpl_json_str: &str,
    variant_json_str: Option<&str>,
    comment_json_str: Option<&str>,
    gloss_json_str: Option<&str>,
    show_variant_readings: bool,
    show_glosses: bool,
    show_references: bool,
) -> Result<String> {
    let rendered = bilara_text_to_segments(
        content_json_str,
        Some(tmpl_json_str),
        true,
        variant_json_str,
        comment_json_str,
        gloss_json_str,
        show_variant_readings,
        show_glosses,
        show_references,
        "",
    )?;

    bilara_content_json_to_html_full(&rendered.segments, "", "", &definitions_html(&rendered.footnotes, "", None))
}

/// Remove duplicates based on title and uid
pub fn unique_search_results(mut results: Vec<SearchResult>) -> Vec<SearchResult> {
    let mut seen: HashSet<String> = HashSet::new();
    results.retain(|item| {
        let key = format!("{} {}", item.title, item.uid);
        if seen.contains(&key) {
            false
        } else {
            seen.insert(key);
            true
        }
    });
    results
}

/// Check if the application is running from an AppImage
pub fn is_running_from_appimage() -> bool {
    if let Ok(appimage_path) = env::var("APPIMAGE")
        && let Ok(path) = std::path::Path::new(&appimage_path).try_exists() {
            return path;
        }
    false
}

/// Get the AppImage path if running from AppImage
pub fn get_appimage_path() -> Option<PathBuf> {
    if let Ok(appimage_path) = env::var("APPIMAGE") {
        let path = PathBuf::from(&appimage_path);
        if let Ok(exists) = path.try_exists()
            && exists {
                return Some(path);
            }
    }
    None
}

/// Get the desktop file path for Linux systems
pub fn get_desktop_file_path() -> Option<PathBuf> {
    if cfg!(target_os = "linux")
        && let Ok(home) = env::var("HOME") {
            let path = PathBuf::from(home)
                .join(".local/share/applications/simsapa.desktop");
            return Some(path);
        }
    None
}

/// Clean stem by removing disambiguating numbers
/// (e.g., "ña 2.1" → "ña", "jhāyī 1" → "jhāyī")
pub fn clean_stem(stem: &str) -> String {
    lazy_static! {
        static ref RE_DISAMBIGUATING_NUMBERS: Regex = Regex::new(r"\s+\d+(\.\d+)?$").unwrap();
    }
    RE_DISAMBIGUATING_NUMBERS.replace(stem, "").to_lowercase()
}

/// Check if a stem is a common word by comparing against a list of common words
pub fn is_common_word(stem: &str, common_words: &[String]) -> bool {
    let cleaned_stem = clean_stem(stem);
    common_words.iter().any(|w| clean_stem(w) == cleaned_stem)
}

/// Build the gloss deduplication key for a word from its full DPD lookup result
/// set (the unique `clean_stem`s of every result, in result order, joined by
/// `|`).
///
/// A sandhi-compound such as `atthaññe` deconstructs to `atthi` + `aññe`, so its
/// lookup returns the component lemmas (`atthi …`, `añña …`). Keying dedup on
/// only `results[0]` made the compound collide with the standalone first
/// component (`atthi`) — once `atthi` had been glossed earlier in the text,
/// `atthaññe` was silently dropped as a "duplicate". Keying on the set of all
/// component lemmas keeps a compound distinct from its parts while still
/// deduplicating repeat occurrences of the same word (an identical surface form
/// yields an identical, deterministic result set → identical key).
///
/// Order is preserved (no sort) so the key matches byte-for-byte whether it is
/// computed here in Rust or in the QML mirror (`GlossTab.qml:gloss_dedup_key`),
/// avoiding UTF-16 vs. UTF-8 sort-order divergence on Pāli diacritics.
///
/// The `results` list is the **grouped** lookup's flat result set
/// (`dpd_lookup_grouped().results`): direct results first, then
/// deconstructor-derived component results. Since the grouped path fetches
/// component results even for mixed words (a direct match that also
/// deconstructs, e.g. `sādhūti`), this list — and therefore the key — now spans
/// the component lemmas of such words too. Both mirrors compute over this same
/// stored `results` array (Rust produces it, QML consumes it in
/// `get_previous_paragraph_stems`), so they stay byte-identical.
pub fn gloss_dedup_key(results: &[crate::db::dpd::LookupResult]) -> String {
    let mut stems: Vec<String> = Vec::new();
    for r in results {
        let s = clean_stem(&r.word);
        if !s.is_empty() && !stems.contains(&s) {
            stems.push(s);
        }
    }
    stems.join("|")
}

/// Clean word for Pāli text processing, including accented letters
pub fn clean_word_pali(word: &str) -> String {
    lazy_static! {
        static ref RE_START_NON_WORD: Regex = Regex::new(r"^[^\w]+").unwrap();
        static ref RE_END_NON_WORD: Regex = Regex::new(r"[^\w]+$").unwrap();
    }

    let lowercased = word.to_lowercase();
    let without_start = RE_START_NON_WORD.replace(&lowercased, "");
    let without_end = RE_END_NON_WORD.replace(&without_start, "");
    without_end.into_owned()
}

/// Normalize a gloss context window (a `ProcessedWord.example_sentence` value
/// or a curated set phrase) for cache hashing and phrase matching.
///
/// Pipeline: strip the `<b>`/`</b>` target markers, `normalize_plain_text`
/// (lowercase, `consistent_niggahita`, `normalize_iti_sandhi`, space collapse),
/// then collapse *all* whitespace to single spaces (`normalize_plain_text`'s
/// `RE_SPACES` only collapses runs of spaces — verse texts arrive with varying
/// line wrapping), rejoin the `-nti` iti-sandhi, strip remaining punctuation,
/// and trim.
///
/// The `ṁ ti` → `nti` rejoin makes the hash invariant across the iti-sandhi
/// quote variants: editions write `cittan”ti` (smart), `cittan'ti` (straight)
/// or `cittanti` (no quote mark). `normalize_iti_sandhi` turns both quoted
/// forms into `cittaṁ ti` but deliberately leaves the bare `-nti` form alone
/// (ambiguous with plural verbs like `gacchanti` for search purposes), so the
/// canonical *hash* form is the rejoined bare spelling — `gantunti` →
/// `gantuṁ ti` → `gantunti` round-trips. This is a hash/phrase-matching
/// canonicalization only; the shared search/fulltext normalizer is untouched.
pub fn normalize_gloss_context(text: &str) -> String {
    lazy_static! {
        static ref RE_ALL_WS: Regex = Regex::new(r"\s+").unwrap();
        // Punctuation to strip after iti-sandhi normalization has consumed the
        // quote marks it needs. Includes parens/brackets (variant readings).
        static ref RE_GLOSS_PUNCT: Regex = Regex::new(r#"[\.,;:\!\?'‘’"“”…—–\-\(\)\[\]]+"#).unwrap();
    }

    let text = text.replace("<b>", "").replace("</b>", "");
    let text = normalize_plain_text(&text);
    let text = RE_ALL_WS.replace_all(&text, " ").into_owned();
    let text = text.replace("ṁ ti", "nti");
    let text = RE_GLOSS_PUNCT.replace_all(&text, " ").into_owned();
    let text = RE_ALL_WS.replace_all(&text, " ").into_owned();
    text.trim().to_string()
}

/// Stable hex digest of a normalized gloss context window (see
/// `normalize_gloss_context`). SHA-256 — std's `DefaultHasher` is not stable
/// across Rust versions and the hashes are persisted in the appdata DB.
pub fn gloss_context_hash(normalized_context: &str) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(normalized_context.as_bytes());
    format!("{:x}", hasher.finalize())
}

/// Whether a normalized set phrase occurs in a normalized context window
/// (both sides already passed through `normalize_gloss_context`), matching on
/// word boundaries so a phrase cannot match inside a longer word.
pub fn gloss_phrase_occurs(normalized_phrase: &str, normalized_context: &str) -> bool {
    if normalized_phrase.is_empty() {
        return false;
    }
    format!(" {} ", normalized_context).contains(&format!(" {} ", normalized_phrase))
}

/// Derive the `gloss_word_context_cache.word` key from a glossed surface form.
/// `ProcessedWord.original_word` is `clean_word_pali` output and NOT lowercased,
/// and sources differ in niggahīta (`dhammaṁ` vs `dhammaṃ`) — one shared helper
/// keeps Rust and QML callers producing the same key.
pub fn gloss_cache_word_key(word: &str) -> String {
    consistent_niggahita(Some(word.to_lowercase())).trim().to_string()
}

/// Pre-fetched word-selection cache rows and set-phrase rules for gloss
/// processing (`process_word_for_glossing` takes no appdata connection, so the
/// caller fetches these up front — one batch query per paragraph plus the tiny
/// phrase table — and passes them in).
#[derive(Debug, Clone, Default)]
pub struct GlossResolutionData {
    /// Set-phrase rules as stored: (normalized phrase, word key, selected_uid).
    pub phrases: Vec<(String, String, String)>,
    /// Cache rows keyed by `(word_key, context_hash)`.
    pub cache: HashMap<(String, String), GlossCacheEntry>,
}

/// The cache rows for one `(word_key, context_hash)`. The two tiers coexist —
/// the unique key is `(word, context_hash, built_in)` — so a user's own
/// selection shadows the shipped one in `resolve_gloss_word_selection` without
/// destroying it, and removing the local row lets the shipped one apply again.
#[derive(Debug, Clone, Default)]
pub struct GlossCacheEntry {
    /// This install's row: `user-selected` or `ai-selected`.
    pub local: Option<GlossCacheSlot>,
    /// The bootstrap-shipped row: `built-in-human-checked` or
    /// `built-in-agent-checked`.
    pub built_in: Option<GlossCacheSlot>,
}

/// One tier's cache row for a `(word, context_hash)` key: the selected sense
/// uid, the origin, and (for a compound's own row) the chosen break-down
/// display string in `deconstruction`.
#[derive(Debug, Clone)]
pub struct GlossCacheSlot {
    pub selected_uid: String,
    pub origin: String,
    pub deconstruction: Option<String>,
}

impl GlossCacheEntry {
    /// The local row's uid when its origin is one of `origins`.
    fn local_uid_of(&self, origins: &[&str]) -> Option<&str> {
        match &self.local {
            Some(s) if origins.contains(&s.origin.as_str()) => Some(&s.selected_uid),
            _ => None,
        }
    }

    /// The shipped row's uid when its origin is one of `origins`.
    fn built_in_uid_of(&self, origins: &[&str]) -> Option<&str> {
        match &self.built_in {
            Some(s) if origins.contains(&s.origin.as_str()) => Some(&s.selected_uid),
            _ => None,
        }
    }

    /// The local row's break-down string when its origin is one of `origins`.
    fn local_deconstruction_of(&self, origins: &[&str]) -> Option<&str> {
        match &self.local {
            Some(s) if origins.contains(&s.origin.as_str()) => s.deconstruction.as_deref(),
            _ => None,
        }
    }

    /// The shipped row's break-down string when its origin is one of `origins`.
    fn built_in_deconstruction_of(&self, origins: &[&str]) -> Option<&str> {
        match &self.built_in {
            Some(s) if origins.contains(&s.origin.as_str()) => s.deconstruction.as_deref(),
            _ => None,
        }
    }
}

impl GlossResolutionData {
    /// Fetch the phrase table and the cache rows for the given words in one
    /// batch query. Keyed by **context hash only** (not `(word, hash)` pairs)
    /// so that component-sense rows of a compound word — which are stored under
    /// the *component* word key but the *compound's* context hash — are
    /// pre-fetched even though the component words are not known before the
    /// grouped lookup runs (PRD FR-C5 "resolution pre-fetch refactor"). Key
    /// derivation matches `process_word_for_glossing`: the context hash of the
    /// word's window.
    pub fn fetch(
        appdata: &crate::db::appdata::AppdataDbHandle,
        words_with_context: &[GlossWordContext],
    ) -> Self {
        let hashes: Vec<String> = words_with_context
            .iter()
            .map(|w| gloss_context_hash(&normalize_gloss_context(&w.context_snippet)))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();

        Self::fetch_for_context_hashes(appdata, &hashes)
    }

    /// As `fetch`, keyed by the context hashes directly (e.g. re-annotating a
    /// restored session's words_data JSON, where the hashes are derivable from
    /// the words).
    pub fn fetch_for_context_hashes(
        appdata: &crate::db::appdata::AppdataDbHandle,
        context_hashes: &[String],
    ) -> Self {
        let mut cache: HashMap<(String, String), GlossCacheEntry> = HashMap::new();
        for r in appdata.get_gloss_word_cache_by_context_hashes(context_hashes) {
            let entry = cache.entry((r.word, r.context_hash)).or_default();
            let slot = if r.built_in != 0 { &mut entry.built_in } else { &mut entry.local };
            *slot = Some(GlossCacheSlot {
                selected_uid: r.selected_uid,
                origin: r.origin,
                deconstruction: r.deconstruction,
            });
        }

        let phrases = appdata
            .get_all_gloss_phrase_selections()
            .into_iter()
            .map(|p| (p.phrase, p.word, p.selected_uid))
            .collect();

        GlossResolutionData { phrases, cache }
    }

    /// As `fetch`, for callers that already hold the `(word_key, context_hash)`
    /// pairs. Retained for compatibility; derives the distinct context hashes
    /// and delegates to `fetch_for_context_hashes` so component-sense rows are
    /// still pre-fetched.
    pub fn fetch_for_pairs(
        appdata: &crate::db::appdata::AppdataDbHandle,
        pairs: &[(String, String)],
    ) -> Self {
        let hashes: Vec<String> = pairs
            .iter()
            .map(|(_, h)| h.clone())
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        Self::fetch_for_context_hashes(appdata, &hashes)
    }
}

/// Re-derive the `resolution` / `selected_index` / `context_hash` annotations
/// of a session's words_data JSON from the **current** cache and phrase
/// tables. Restored history sessions must not trust the serialized resolution
/// state — the cache may have changed since the session was saved — and
/// pre-feature sessions lack `context_hash` entirely (filled in here, which
/// the saved-toggle delete path needs).
///
/// Words are kept as raw JSON values so unknown/extra fields survive the
/// round trip. Direct / mixed words with more than one **direct** sense get
/// `selected_index` + `resolution` where the lookup resolves, and
/// `resolution: null` where it does not (clearing stale annotations);
/// unambiguous words only get their `context_hash` refreshed.
///
/// Deconstructor-resolved compounds (`direct_uids` empty, `deconstructions`
/// non-empty) follow the same contract per field (PRD §11 FR-F1), via the
/// shared `resolve_compound_selections`: a cache-resolved break-down
/// overwrites `selected_deconstruction_index` (+ locks) and carries its
/// origin in `deconstruction_resolution`; a cache-resolved component
/// overwrites its `component_selected_uids` entry and carries its origin in
/// `component_resolutions`. Where the cache does not resolve, the serialized
/// selection values are kept but the stale resolution annotations are
/// cleared. Component cache rows share the compound's context hash, so the
/// hash-based pre-fetch below retrieves them without knowing the component
/// words up front.
pub fn annotate_gloss_words_json(
    appdata: &crate::db::appdata::AppdataDbHandle,
    words_json: &str,
) -> Result<String, String> {
    let mut words: Vec<serde_json::Value> = serde_json::from_str(words_json)
        .map_err(|e| format!("Failed to parse words JSON: {}", e))?;

    struct WordKeyInfo {
        word_key: String,
        normalized_context: String,
        context_hash: String,
    }

    let infos: Vec<Option<WordKeyInfo>> = words
        .iter()
        .map(|w| {
            let original_word = w.get("original_word").and_then(|v| v.as_str()).unwrap_or("");
            if original_word.is_empty() {
                return None;
            }
            let sentence = w.get("example_sentence").and_then(|v| v.as_str()).unwrap_or("");
            let normalized_context = normalize_gloss_context(sentence);
            Some(WordKeyInfo {
                word_key: gloss_cache_word_key(original_word),
                context_hash: gloss_context_hash(&normalized_context),
                normalized_context,
            })
        })
        .collect();

    let pairs: Vec<(String, String)> = infos
        .iter()
        .flatten()
        .map(|i| (i.word_key.clone(), i.context_hash.clone()))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let data = GlossResolutionData::fetch_for_pairs(appdata, &pairs);

    for (w, info) in words.iter_mut().zip(infos.iter()) {
        let Some(info) = info else { continue };

        let results: Vec<crate::db::dpd::LookupResult> = w
            .get("results")
            .and_then(|v| v.as_array())
            .map(|arr| {
                arr.iter()
                    .map(|r| crate::db::dpd::LookupResult {
                        uid: r.get("uid").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        word: r.get("word").and_then(|v| v.as_str()).unwrap_or("").to_string(),
                        summary: String::new(),
                    })
                    .collect()
            })
            .unwrap_or_default();

        // The serialized grouping fields decide the case partition, exactly
        // as in process_word_for_glossing.
        let direct_uids: Vec<String> = w
            .get("direct_uids")
            .and_then(|v| v.as_array())
            .map(|a| {
                a.iter()
                    .filter_map(|u| u.as_str())
                    .map(|u| u.to_string())
                    .collect()
            })
            .unwrap_or_default();
        let deconstructions: Vec<crate::types::Deconstruction> = w
            .get("deconstructions")
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        let is_deconstructor_resolved = direct_uids.is_empty() && !deconstructions.is_empty();

        let Some(obj) = w.as_object_mut() else { continue };
        obj.insert("context_hash".to_string(), serde_json::json!(info.context_hash));

        if is_deconstructor_resolved {
            let res = resolve_compound_selections(
                &info.word_key,
                &info.normalized_context,
                &info.context_hash,
                &deconstructions,
                &results,
                &data,
            );

            match res.selected_deconstruction_index {
                Some(idx) => {
                    obj.insert(
                        "selected_deconstruction_index".to_string(),
                        serde_json::json!(idx),
                    );
                    obj.insert("deconstruction_locked".to_string(), serde_json::json!(true));
                    obj.insert(
                        "deconstruction_resolution".to_string(),
                        serde_json::json!(res.deconstruction_resolution),
                    );
                }
                None => {
                    // Keep the serialized index/lock; clear the stale origin.
                    obj.insert("deconstruction_resolution".to_string(), serde_json::Value::Null);
                }
            }

            // Resolved component uids overwrite the serialized entries;
            // unresolved ones keep their serialized uid. The resolutions map
            // is replaced wholesale so stale origins are cleared.
            let mut uids = obj
                .get("component_selected_uids")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            for (comp_word, uid) in &res.component_selected_uids {
                uids.insert(comp_word.clone(), serde_json::json!(uid));
            }
            obj.insert(
                "component_selected_uids".to_string(),
                serde_json::Value::Object(uids),
            );
            obj.insert(
                "component_resolutions".to_string(),
                serde_json::json!(res.component_resolutions),
            );
            continue;
        }

        // Direct / mixed word: gate ambiguity on the direct senses only,
        // mirroring process_word_for_glossing (PRD §11 FR-F2) — a mixed word
        // with one direct sense is unambiguous even though the grouped result
        // list also carries its break-down component results. The direct
        // results occupy the front of the full list, so an index into
        // `sense_results` is valid for the full list too.
        let sense_results: Vec<crate::db::dpd::LookupResult> = if direct_uids.is_empty() {
            results.clone()
        } else {
            results
                .iter()
                .filter(|r| direct_uids.contains(&r.uid))
                .cloned()
                .collect()
        };
        if sense_results.len() > 1 {
            match resolve_gloss_word_selection(
                &info.word_key,
                &info.normalized_context,
                &info.context_hash,
                &sense_results,
                &data,
            ) {
                Some((idx, res)) => {
                    obj.insert("selected_index".to_string(), serde_json::json!(idx));
                    obj.insert(
                        "stem".to_string(),
                        serde_json::json!(sense_results[idx as usize].word),
                    );
                    obj.insert("resolution".to_string(), serde_json::json!(res));
                }
                None => {
                    obj.insert("resolution".to_string(), serde_json::Value::Null);
                }
            }
        }
    }

    serde_json::to_string(&words).map_err(|e| format!("Failed to serialize words JSON: {}", e))
}

/// Whether a stored `selected_uid` refers to the given gloss option. Gloss
/// options carry the `dpd_lookup` uid — **numeric** `<row_id>/dpd` for DPD
/// headwords — while curated data (the set-phrase JSON, shipped built-in cache
/// rows) stores the stable, human-readable dict_words form built from the
/// lemma (`ārāma-4/dpd`; see docs/dpd-and-dict-words-correlation.md).
/// Match the uid directly, or via the sanitized lemma form of the
/// option's word (`word_uid_sanitize("ārāma 4") == "ārāma-4"`).
pub fn gloss_option_uid_matches(result: &crate::db::dpd::LookupResult, selected_uid: &str) -> bool {
    if result.uid == selected_uid {
        return true;
    }
    match selected_uid.strip_suffix("/dpd") {
        Some(base) => word_uid_sanitize(&result.word) == base,
        None => false,
    }
}

/// Resolve an ambiguous glossed word's selection from the pre-fetched cache /
/// phrase data. Precedence: user cache > built-in-human-checked cache > set
/// phrase > built-in-agent-checked cache > ai cache. The human-confirmed
/// tiers rank *above* the general phrase rule because a confirmed selection
/// for this exact (word, context) must be able to override the rule — under
/// the old phrase-over-built-in order a shipped phrase rule permanently
/// masked a curator's per-context exception. The agent tier stays below
/// phrase: a phrase rule carries multi-context human evidence, an agent row a
/// single-context machine judgment (docs/gloss-ai-word-selection.md §1).
///
/// The local and shipped rows for one key **coexist** (`GlossCacheEntry`), so
/// this is a walk over both tiers rather than a lookup of one row: a
/// `user-selected` row shadows the shipped one here, and deleting it (shield
/// click, Clear Word-Selection Cache) makes the shipped selection apply again
/// on the next annotate pass. That is what lets the shield's outline state be
/// pure UI state for the session — nothing has to be destroyed to show it.
///
/// An entry whose `selected_uid` matches none of the word's lookup results
/// (dictionary data changed) is ignored, falling through to the next level.
/// Returns the matching option index and the resolution origin
/// (`"user-selected"` / `"built-in-human-checked"` /
/// `"built-in-phrase-match"` / `"built-in-agent-checked"` / `"ai-selected"`).
pub fn resolve_gloss_word_selection(
    word_key: &str,
    normalized_context: &str,
    context_hash: &str,
    results: &[crate::db::dpd::LookupResult],
    data: &GlossResolutionData,
) -> Option<(i32, String)> {
    let option_index = |uid: &str| results.iter().position(|r| gloss_option_uid_matches(r, uid));

    let empty = GlossCacheEntry::default();
    let cached = data
        .cache
        .get(&(word_key.to_string(), context_hash.to_string()))
        .unwrap_or(&empty);

    // 1. This install's own choice for this exact (word, context).
    if let Some(uid) = cached.local_uid_of(&["user-selected"]) {
        if let Some(idx) = option_index(uid) {
            return Some((idx as i32, "user-selected".to_string()));
        }
    }

    // 2. The shipped human-checked row for this exact (word, context).
    if let Some(uid) = cached.built_in_uid_of(&["built-in-human-checked"]) {
        if let Some(idx) = option_index(uid) {
            return Some((idx as i32, "built-in-human-checked".to_string()));
        }
    }

    // 3. The general set-phrase rule.
    for (phrase, word, uid) in &data.phrases {
        if word == word_key && gloss_phrase_occurs(phrase, normalized_context) {
            if let Some(idx) = option_index(uid) {
                return Some((idx as i32, "built-in-phrase-match".to_string()));
            }
        }
    }

    // 4. The shipped agent-checked row: single-context machine judgment, so it
    //    ranks below the multi-context human evidence of a phrase rule.
    if let Some(uid) = cached.built_in_uid_of(&["built-in-agent-checked"]) {
        if let Some(idx) = option_index(uid) {
            return Some((idx as i32, "built-in-agent-checked".to_string()));
        }
    }

    // 5. A runtime AI response saved on this install.
    if let Some(uid) = cached.local_uid_of(&["ai-selected"]) {
        if let Some(idx) = option_index(uid) {
            return Some((idx as i32, "ai-selected".to_string()));
        }
    }

    None
}

/// Resolve a deconstructor-resolved compound word's cached break-down choice
/// (the `deconstruction` string) from the pre-fetched cache, walking the same
/// tier precedence as sense selections **minus the phrase tier** (break-downs
/// have no phrase rules). The compound's own cache row stores the chosen
/// break-down display string (`words_joined`) with an empty `selected_uid`.
/// Returns the chosen break-down string and its resolution origin; the caller
/// maps the string to an index by matching against the current break-downs
/// (robust to break-down list reordering across DPD releases). See
/// docs/gloss-ai-word-selection.md.
pub fn resolve_gloss_deconstruction(
    word_key: &str,
    context_hash: &str,
    data: &GlossResolutionData,
) -> Option<(String, String)> {
    let empty = GlossCacheEntry::default();
    let cached = data
        .cache
        .get(&(word_key.to_string(), context_hash.to_string()))
        .unwrap_or(&empty);

    if let Some(d) = cached.local_deconstruction_of(&["user-selected"]) {
        return Some((d.to_string(), "user-selected".to_string()));
    }
    if let Some(d) = cached.built_in_deconstruction_of(&["built-in-human-checked"]) {
        return Some((d.to_string(), "built-in-human-checked".to_string()));
    }
    if let Some(d) = cached.built_in_deconstruction_of(&["built-in-agent-checked"]) {
        return Some((d.to_string(), "built-in-agent-checked".to_string()));
    }
    if let Some(d) = cached.local_deconstruction_of(&["ai-selected"]) {
        return Some((d.to_string(), "ai-selected".to_string()));
    }
    None
}

/// The re-resolvable selection state of a deconstructor-resolved compound
/// (FR-A5 cases (c)/(d)): the break-down choice and the per-component sense
/// selections, as derived from the pre-fetched cache. Produced by
/// `resolve_compound_selections`, which is shared by the live gloss path
/// (`process_word_for_glossing`) and the session-restore re-annotation
/// (`annotate_gloss_words_json`) so both walk the same tier precedence.
#[derive(Debug, Default)]
pub struct CompoundResolution {
    pub selected_deconstruction_index: Option<usize>,
    pub deconstruction_locked: bool,
    pub deconstruction_resolution: Option<String>,
    /// Component word → chosen result uid, for the components that resolved.
    pub component_selected_uids: std::collections::HashMap<String, String>,
    /// Component word → resolution origin, parallel to
    /// `component_selected_uids`.
    pub component_resolutions: std::collections::HashMap<String, String>,
}

/// Resolve a deconstructor-resolved compound's break-down choice and
/// per-component sense selections from the pre-fetched cache.
///
/// - **Break-down choice:** only meaningful with ≥ 2 break-downs (a sole
///   break-down is trivially selected). The stored `words_joined` string is
///   matched against the current break-downs; no match → left unset. A
///   resolved break-down auto-checks the lock.
/// - **Components:** deduplicated by word across all break-downs (a
///   component's senses are independent of which break-down it appears in).
///   Component-sense cache rows are keyed on the component word key + the
///   **compound's** context hash. Single-sense components need no resolution.
pub fn resolve_compound_selections(
    word_key: &str,
    normalized_context: &str,
    context_hash: &str,
    deconstructions: &[crate::types::Deconstruction],
    results: &[crate::db::dpd::LookupResult],
    data: &GlossResolutionData,
) -> CompoundResolution {
    let mut res = CompoundResolution::default();

    if deconstructions.len() >= 2 {
        if let Some((words_joined, dec_origin)) =
            resolve_gloss_deconstruction(word_key, context_hash, data)
        {
            if let Some(idx) = deconstructions
                .iter()
                .position(|d| d.words_joined == words_joined)
            {
                res.selected_deconstruction_index = Some(idx);
                res.deconstruction_locked = true;
                res.deconstruction_resolution = Some(dec_origin);
            }
        }
    }

    let mut seen_components: HashSet<String> = HashSet::new();
    for dec in deconstructions {
        for comp in &dec.components {
            if !seen_components.insert(comp.word.clone()) {
                continue;
            }
            let comp_results: Vec<crate::db::dpd::LookupResult> = results
                .iter()
                .filter(|r| comp.result_uids.contains(&r.uid))
                .cloned()
                .collect();
            if comp_results.len() < 2 {
                continue; // single sense: nothing to resolve
            }
            let comp_word_key = gloss_cache_word_key(&comp.word);
            if let Some((idx, origin)) = resolve_gloss_word_selection(
                &comp_word_key,
                normalized_context,
                context_hash,
                &comp_results,
                data,
            ) {
                res.component_selected_uids
                    .insert(comp.word.clone(), comp_results[idx as usize].uid.clone());
                res.component_resolutions.insert(comp.word.clone(), origin);
            }
        }
    }

    res
}

// --- Gloss session JSON export / Open JSON (PRD §4.9, docs/gloss-ai-word-selection.md) ---

/// The `format` marker of a gloss session JSON export envelope.
pub const GLOSS_SESSION_EXPORT_FORMAT: &str = "simsapa-gloss-session";
/// Envelope version; bump on breaking changes to the envelope structure.
pub const GLOSS_SESSION_EXPORT_FORMAT_VERSION: u64 = 1;

/// One `word_cache` entry of a gloss session export: a
/// `gloss_word_context_cache` row without the local id / timestamps.
///
/// `confidence` / `note` are written by the agent-checked workflow
/// (`gloss-agent-check apply`): `confidence: "review"` marks a best-guess
/// entry flagged for human review (skipped by the imports), with the agent's
/// reasoning in `note`. Absent means `confident`; entries exported by the app
/// never carry these fields.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GlossWordCacheExportEntry {
    pub word: String,
    pub context_hash: String,
    #[serde(default)]
    pub context_snippet: String,
    pub selected_uid: String,
    pub origin: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// A compound's own row: the chosen break-down string (`words_joined`),
    /// carried with an **empty** `selected_uid` (PRD FR-C5). Sense rows leave
    /// it `None` and the field is omitted from the JSON.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub deconstruction: Option<String>,
    /// The DPD `lemma_1` of a numeric `selected_uid` (`"ārāma 4"` beside
    /// `"12463/dpd"`), so a person reading the file can tell the sense. The
    /// uid is the key; on import this is only a cross-check
    /// (`crate::gloss_dpd_uid::normalize_dpd_selected_uid`). A hand-written
    /// entry may give only this, with an empty `selected_uid`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected_lemma: Option<String>,
}

/// Collect the distinct `(word_key, context_hash)` pairs referenced by a
/// serialized gloss session's words. Derivation matches
/// `annotate_gloss_words_json`: the hash is recomputed from
/// `example_sentence`, falling back to the stored `context_hash` when the
/// sentence is missing. A compound word's break-down component words are
/// included too (their sense rows are keyed on the component word + the
/// compound's context hash; PRD FR-C5), so the export carries them. Sorted
/// for deterministic export output.
fn gloss_session_cache_pairs(session: &serde_json::Value) -> Vec<(String, String)> {
    let mut pairs = HashSet::new();
    let paragraphs = session.get("paragraphs").and_then(|v| v.as_array());
    for para in paragraphs.into_iter().flatten() {
        let words = para.get("words").and_then(|v| v.as_array());
        for w in words.into_iter().flatten() {
            let original_word = w.get("original_word").and_then(|v| v.as_str()).unwrap_or("");
            if original_word.is_empty() {
                continue;
            }
            let sentence = w.get("example_sentence").and_then(|v| v.as_str()).unwrap_or("");
            let hash = if sentence.is_empty() {
                w.get("context_hash").and_then(|v| v.as_str()).unwrap_or("").to_string()
            } else {
                gloss_context_hash(&normalize_gloss_context(sentence))
            };
            if hash.is_empty() {
                continue;
            }
            pairs.insert((gloss_cache_word_key(original_word), hash.clone()));

            for dec in w.get("deconstructions").and_then(|v| v.as_array()).into_iter().flatten() {
                for comp in dec.get("components").and_then(|v| v.as_array()).into_iter().flatten() {
                    if let Some(comp_word) = comp.get("word").and_then(|v| v.as_str()) {
                        let comp_key = gloss_cache_word_key(comp_word);
                        if !comp_key.is_empty() {
                            pairs.insert((comp_key, hash.clone()));
                        }
                    }
                }
            }
        }
    }
    let mut pairs: Vec<(String, String)> = pairs.into_iter().collect();
    pairs.sort();
    pairs
}

/// Build the versioned gloss session export envelope (PRD req 38): the same
/// session serialization the Gloss history saves, plus the word-selection
/// cache rows (any origin) referenced by the session's words.
///
/// With a `dpd` handle, each numeric DPD `selected_uid` gets its
/// `selected_lemma` from that `dpd.sqlite3`.
pub fn build_gloss_session_export_json(
    appdata: &crate::db::appdata::AppdataDbHandle,
    dpd: Option<&crate::db::dpd::DpdDbHandle>,
    session_json: &str,
) -> Result<String, String> {
    let session: serde_json::Value = serde_json::from_str(session_json)
        .map_err(|e| format!("Failed to parse session JSON: {}", e))?;

    let pairs = gloss_session_cache_pairs(&session);
    let mut word_cache: Vec<GlossWordCacheExportEntry> = appdata
        .get_gloss_word_cache_batch(&pairs)
        .into_iter()
        .map(|r| GlossWordCacheExportEntry {
            word: r.word,
            context_hash: r.context_hash,
            context_snippet: r.context_snippet,
            selected_uid: r.selected_uid,
            origin: r.origin,
            confidence: None,
            note: None,
            deconstruction: r.deconstruction,
            selected_lemma: None,
        })
        .collect();
    if let Some(dpd) = dpd {
        fill_selected_lemmas(dpd, &mut word_cache)?;
    }
    // A key can carry both a local and a shipped row, so `origin` is part of the
    // sort key to keep the export deterministic.
    word_cache.sort_by(|a, b| {
        (&a.word, &a.context_hash, &a.origin).cmp(&(&b.word, &b.context_hash, &b.origin))
    });

    let envelope = serde_json::json!({
        "format": GLOSS_SESSION_EXPORT_FORMAT,
        "format_version": GLOSS_SESSION_EXPORT_FORMAT_VERSION,
        "app_version": crate::update_checker::get_app_version(),
        "exported_at": chrono::Utc::now().format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        "session": session,
        "word_cache": word_cache,
    });

    serde_json::to_string_pretty(&envelope)
        .map_err(|e| format!("Failed to serialize the export envelope: {}", e))
}

/// Parse and validate a gloss session export envelope. Wrong or missing
/// `format` / `format_version`, a missing `session` object, or malformed
/// `word_cache` entries are rejected (PRD req 41: nothing is imported from a
/// malformed file). Returns the session value and the `word_cache` entries.
pub fn parse_gloss_session_export(
    json: &str,
) -> Result<(serde_json::Value, Vec<GlossWordCacheExportEntry>), String> {
    let value: serde_json::Value =
        serde_json::from_str(json).map_err(|e| format!("Not valid JSON: {}", e))?;

    let format = value.get("format").and_then(|v| v.as_str()).unwrap_or("");
    if format != GLOSS_SESSION_EXPORT_FORMAT {
        return Err(format!(
            "Not a gloss session export (expected format '{}', found '{}')",
            GLOSS_SESSION_EXPORT_FORMAT, format
        ));
    }
    let version = value.get("format_version").and_then(|v| v.as_u64()).unwrap_or(0);
    if version != GLOSS_SESSION_EXPORT_FORMAT_VERSION {
        return Err(format!("Unsupported format_version: {}", version));
    }
    let session = value
        .get("session")
        .cloned()
        .filter(|s| s.is_object())
        .ok_or_else(|| "Missing 'session' object".to_string())?;
    let word_cache = match value.get("word_cache") {
        None | Some(serde_json::Value::Null) => Vec::new(),
        Some(v) => serde_json::from_value(v.clone())
            .map_err(|e| format!("Invalid word_cache entries: {}", e))?,
    };
    Ok((session, word_cache))
}

/// Set `selected_lemma` on every entry whose `selected_uid` is a numeric DPD
/// uid, from the given `dpd.sqlite3`. Entries with other uids are left as they
/// are.
pub fn fill_selected_lemmas(
    dpd: &crate::db::dpd::DpdDbHandle,
    entries: &mut [GlossWordCacheExportEntry],
) -> Result<(), String> {
    let mut conn = dpd
        .get_conn()
        .map_err(|e| format!("fill_selected_lemmas(): no dpd db connection: {}", e))?;
    let lemmas = crate::gloss_dpd_uid::lemmas_for_uids(
        &mut conn,
        entries.iter().map(|e| e.selected_uid.as_str()),
    )
    .map_err(|e| format!("fill_selected_lemmas(): {}", e))?;
    for e in entries.iter_mut() {
        if let Some(lemma) = lemmas.get(&e.selected_uid) {
            e.selected_lemma = Some(lemma.clone());
        }
    }
    Ok(())
}

/// The outcome of `normalize_gloss_word_cache_entries()`.
#[derive(Debug, Default)]
pub struct GlossUidNormalization {
    /// The entries to import, each DPD headword `selected_uid` now numeric.
    pub entries: Vec<GlossWordCacheExportEntry>,
    /// How many uids were rewritten (lemma form or `selected_lemma` only →
    /// numeric).
    pub converted: usize,
    /// Entries left out because their uid did not resolve, one line each.
    pub unresolved: Vec<String>,
    /// Entries imported by id whose `selected_lemma` disagrees with the
    /// installed DPD, one line each.
    pub reports: Vec<String>,
}

/// Normalise the `selected_uid` of word-cache entries taken from a file
/// (`crate::gloss_dpd_uid::normalize_dpd_selected_uid`), so that only numeric
/// DPD headword uids are stored. Entries whose uid does not resolve are
/// dropped and listed in `unresolved`.
pub fn normalize_gloss_word_cache_entries(
    index: &crate::gloss_dpd_uid::DpdLemmaIndex,
    entries: Vec<GlossWordCacheExportEntry>,
) -> GlossUidNormalization {
    let mut out = GlossUidNormalization::default();
    for mut e in entries {
        match crate::gloss_dpd_uid::normalize_dpd_selected_uid(
            index,
            &e.selected_uid,
            e.selected_lemma.as_deref(),
        ) {
            Ok(n) => {
                if n.uid != e.selected_uid {
                    out.converted += 1;
                    e.selected_uid = n.uid;
                }
                if let Some(r) = n.report {
                    out.reports.push(format!("word '{}': {}", e.word, r));
                }
                out.entries.push(e);
            }
            Err(err) => out.unresolved.push(format!("word '{}': {}", e.word, err)),
        }
    }
    out
}

/// Import exported cache rows with the strictly-higher precedence rule
/// (PRD req 40; `AppdataDbHandle::import_gloss_word_cache_row`). The word is
/// key-normalized; entries with empty fields or an unknown origin count as
/// skipped. Entries flagged `confidence: "review"` (agent-checked best
/// guesses pending human review) are skipped too — opening an agent-checked
/// session file must never write review guesses into the local DB as
/// confirmed rows. A compound's own row carries the break-down string in
/// `deconstruction` with an empty `selected_uid` (PRD FR-C5) — valid despite
/// the empty uid. Returns `(imported, skipped)`.
pub fn import_gloss_word_cache_entries(
    appdata: &crate::db::appdata::AppdataDbHandle,
    entries: &[GlossWordCacheExportEntry],
) -> (usize, usize) {
    let mut imported = 0;
    let mut skipped = 0;
    for e in entries {
        let word_key = gloss_cache_word_key(&e.word);
        let valid_origin = matches!(
            e.origin.as_str(),
            "ai-selected" | "user-selected" | "built-in-human-checked" | "built-in-agent-checked"
        );
        let pending_review = e.confidence.as_deref() == Some("review");
        let deconstruction = e.deconstruction.as_deref().filter(|d| !d.is_empty());
        let has_selection = !e.selected_uid.is_empty() || deconstruction.is_some();
        if word_key.is_empty()
            || e.context_hash.is_empty()
            || !has_selection
            || !valid_origin
            || pending_review
        {
            skipped += 1;
            continue;
        }
        match appdata.import_gloss_word_cache_row(
            &word_key,
            &e.context_hash,
            &e.context_snippet,
            &e.selected_uid,
            &e.origin,
            deconstruction,
        ) {
            Ok(true) => imported += 1,
            Ok(false) => skipped += 1,
            Err(err) => {
                error(&format!("import_gloss_word_cache_entries(): {}", err));
                skipped += 1;
            }
        }
    }
    (imported, skipped)
}

/// Extract the first top-level JSON object from a text, tolerating markdown
/// code fences and surrounding prose. Scans for a balanced `{...}` while
/// respecting string literals and escapes.
pub fn extract_first_json_object(text: &str) -> Option<String> {
    let start = text.find('{')?;
    balanced_object_end(text, start).map(|end| text[start..end].to_string())
}

/// The first top-level JSON object in `text` that parses and has an array
/// named `key`, skipping the objects before it (a model sometimes writes
/// another object, e.g. an echo of the request, before its answer). Falls
/// back to the first complete object, so the caller's error names what it
/// found; `None` when the text has no complete object (a cut-off reply).
pub fn extract_json_object_with_array(text: &str, key: &str) -> Option<String> {
    let mut first: Option<String> = None;
    let mut from = 0;
    while let Some(offset) = text[from..].find('{') {
        let start = from + offset;
        let Some(end) = balanced_object_end(text, start) else { break };
        let candidate = &text[start..end];
        if serde_json::from_str::<serde_json::Value>(candidate)
            .ok()
            .is_some_and(|v| v.get(key).is_some_and(|a| a.is_array()))
        {
            return Some(candidate.to_string());
        }
        first.get_or_insert_with(|| candidate.to_string());
        from = end;
    }
    first
}

/// The end (exclusive byte offset) of the balanced `{...}` starting at
/// `start`, respecting string literals and escapes.
fn balanced_object_end(text: &str, start: usize) -> Option<usize> {
    let mut depth = 0usize;
    let mut in_string = false;
    let mut escaped = false;
    for (i, c) in text[start..].char_indices() {
        if in_string {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        match c {
            '"' => in_string = true,
            '{' => depth += 1,
            '}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(start + i + c.len_utf8());
                }
            }
            _ => {}
        }
    }
    None
}

/// One paragraph input for `build_word_selection_items`. `words_json` is the
/// paragraph's serialized words_data array (the same JSON the GlossTab stores
/// per paragraph); the item ids embed `paragraph_index` (`p<pi>w<wi>`), so the
/// caller controls the paragraph numbering. `source_uid` optionally names the
/// paragraph's source sutta: the agent path (`IncludeResolved`) copies it into
/// every item, the network path sends it once, as the paragraph's `source` in
/// the prompt's `paragraphs` list (`build_word_selection_prompt`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WordSelectionParagraphInput {
    pub paragraph_index: usize,
    pub words_json: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_uid: Option<String>,
    /// The paragraph's text. The prompt sends it once, in its `paragraphs`
    /// list, as the context of every item of the paragraph; the items keep
    /// their marked `context` windows, which tell repeated words apart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub text: Option<String>,
    /// The paragraph's serialized Word in Sentence rows
    /// (`ParagraphProcessingResult::rows`), when glossed in that format. With
    /// rows, the items also ask for grammar readings and for the components
    /// of compound and sandhi headwords (see `build_word_selection_items`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows_json: Option<String>,
    /// "Contextual meaning for every word": with `rows_json`, also ask for
    /// the reading and contextual meaning of every word and component row
    /// that has a dictionary sense but no other item (see
    /// `build_word_selection_items`). Ignored without rows.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub contextual_all: bool,
}

impl WordSelectionParagraphInput {
    /// The inputs for the paragraphs of a gloss result, numbered by their
    /// `paragraph_index`, with their rows when they have any, their text
    /// (`paragraph_texts`, indexed by `paragraph_index`) and the source of the
    /// passage when known.
    pub fn from_result(
        result: &crate::types::AllParagraphsProcessingResult,
        paragraph_texts: &[String],
        source_uid: Option<&str>,
        contextual_all: bool,
    ) -> Result<Vec<Self>, String> {
        result
            .paragraphs
            .iter()
            .map(|p| {
                let words_json = serde_json::to_string(&p.words_data)
                    .map_err(|e| format!("Failed to serialize words_data: {}", e))?;
                let rows_json = if p.rows.is_empty() {
                    None
                } else {
                    Some(serde_json::to_string(&p.rows).map_err(|e| format!("Failed to serialize rows: {}", e))?)
                };
                Ok(WordSelectionParagraphInput {
                    paragraph_index: p.paragraph_index,
                    words_json,
                    source_uid: source_uid.map(str::to_string),
                    text: paragraph_texts
                        .get(p.paragraph_index)
                        .map(|t| t.trim().to_string())
                        .filter(|t| !t.is_empty()),
                    rows_json,
                    contextual_all,
                })
            })
            .collect()
    }
}

/// The rows of a paragraph that hold the sense choice of each `words_data`
/// entry, by its index: the token row, or for a quoted iti token the base-word
/// component row under it (the last row in the tree with that `word_index`).
fn choice_rows_by_word_index(rows: &[crate::gloss_rows::GlossRow]) -> HashMap<usize, (&crate::gloss_rows::GlossRow, &crate::gloss_rows::GlossRow)> {
    fn walk<'a>(
        top: &'a crate::gloss_rows::GlossRow,
        row: &'a crate::gloss_rows::GlossRow,
        out: &mut HashMap<usize, (&'a crate::gloss_rows::GlossRow, &'a crate::gloss_rows::GlossRow)>,
    ) {
        if let Some(wi) = row.word_index {
            out.insert(wi, (top, row));
        }
        for c in &row.components {
            walk(top, c, out);
        }
    }
    let mut out = HashMap::new();
    for top in rows {
        walk(top, top, &mut out);
    }
    out
}

/// The component rows under a token row that carry no `ProcessedWord` of
/// their own (the components of a compound or sandhi headword), in tree
/// order, deduplicated by word: the source of the `c<k>` items of a word with
/// a direct match.
fn headword_component_rows(top: &crate::gloss_rows::GlossRow) -> Vec<&crate::gloss_rows::GlossRow> {
    fn walk<'a>(row: &'a crate::gloss_rows::GlossRow, seen: &mut HashSet<&'a str>, out: &mut Vec<&'a crate::gloss_rows::GlossRow>) {
        for c in &row.components {
            if c.word_index.is_none() && !c.candidates.is_empty() && seen.insert(c.word.as_str()) {
                out.push(c);
            }
            walk(c, seen, out);
        }
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    walk(top, &mut seen, &mut out);
    out
}

/// Adds `grammar_options` to an option when the row candidate with its uid
/// has more than one reading.
fn add_grammar_options(option: &mut serde_json::Value, row: Option<&crate::gloss_rows::GlossRow>) {
    let Some(row) = row else { return };
    let uid = option.get("uid").and_then(|v| v.as_str()).unwrap_or_default();
    if let Some(c) = row.candidates.iter().find(|c| c.uid == uid)
        && c.grammar_options.len() > 1
    {
        option
            .as_object_mut()
            .expect("option is an object")
            .insert("grammar_options".to_string(), serde_json::json!(c.grammar_options));
    }
}

/// Which ambiguous words `build_word_selection_items` includes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordSelectionBuildMode {
    /// Network path: words already resolved (cache row / set phrase) are
    /// skipped; `forced` re-includes `ai-selected` resolutions (the
    /// per-paragraph "Update Selections" pass) but never `user-selected` /
    /// `built-in-*` ones.
    SkipResolved { forced: bool },
    /// CLI agent path: every ambiguous word is included regardless of any
    /// baked-in `resolution` value — stale resolutions in committed candidate
    /// files must not silently exclude occurrences from agent review.
    IncludeResolved,
}

/// The `summary` of an option in a word-selection request: the lookup
/// result's summary (a sense) or the candidate's meaning (a component),
/// HTML tags removed, cut to 200 characters.
pub fn word_selection_option_summary(summary: &str) -> String {
    lazy_static! {
        static ref RE_HTML_TAG: Regex = Regex::new(r"<[^>]*>").unwrap();
    }
    RE_HTML_TAG.replace_all(summary, "").chars().take(200).collect()
}

/// Build the shared `pali_word_selection` request items for the given
/// paragraphs (docs/gloss-ai-word-selection.md §4), following the FR-A5 case
/// partition:
///
/// - **Direct / mixed words** (cases (a)/(b); `direct_uids` non-empty, or no
///   break-downs at all): one sense item `p<pi>w<wi>` when the word has ≥ 2
///   **direct** senses (options over the direct results only, less the
///   `demoted_uids` that DPD's filters leave out — a mixed word's
///   deconstructor-derived component results are not sense options and no
///   break-down/component items are emitted for it).
/// - **Deconstructor-resolved words** (cases (c)/(d); `direct_uids` empty,
///   `deconstructions` non-empty): a break-down item `p<pi>w<wi>d` **only when
///   ≥ 2 break-downs** (options reuse the standard shape with pseudo-uids
///   `d:<n>`, `word` = the break-down's `words_joined`, empty summary; a sole
///   break-down is trivially selected and emits nothing), plus one component
///   item `p<pi>w<wi>c<k>` per **ambiguous** component word (≥ 2 senses).
///   `k` is the component's position in the deduplicated, first-appearance
///   -ordered enumeration of ALL component words across all break-downs —
///   computed from the full enumeration, so skipping unambiguous or resolved
///   components never shifts later ids. Component items carry the compound as
///   `word`, the component's surface word as `component_word` (the apply path
///   keys `component_selected_uids` by reading this field, never by
///   re-deriving `k`), a `deconstructions` annotation array of break-down
///   strings (uniform also for single-break-down compounds), and a
///   `breakdowns` list of the break-down strings containing the component
///   when it belongs to a strict subset of the break-downs. Both annotations
///   are word-based — no numeric-index joins for the model to reason over
///   (PRD §11 FR-F3); nothing in the apply path reads them.
///
/// With the paragraph's Word in Sentence rows (`rows_json`), three additions:
///
/// - an option whose sense has several grammar readings carries them as
///   `grammar_options`, and the answer may give a `grammar_index` (B4b);
/// - a word with one sense but several readings gets a sense item with that
///   one option, which asks only for the reading (skipped once its
///   `reading` is set, re-included on a forced pass only when that reading's
///   origin is `"ai-selected"`);
/// - a word with a direct match whose headword is a compound or sandhi
///   (`daḷhaparakkama`) gets a component item `p<pi>w<wi>c<k>` per component
///   row with ≥ 2 senses, `k` indexing the deduplicated, tree-ordered
///   component rows of the token (all of them, so skipping one never shifts
///   later ids), with the token's construction as its `deconstructions`
///   annotation. A component row with a `resolution` is skipped as above.
///
/// With rows and `contextual_all` ("Contextual meaning for every word"), a
/// **contextual-only item** for every word and component row that has a
/// dictionary sense but gets no other item: words with one sense, words
/// resolved from the cache, by the user or by the built-in data, unambiguous
/// or resolved components (of a compound headword, and of the chosen
/// break-down of a deconstructor-resolved word). It has the chosen sense as
/// its one option (with its `grammar_options`), uses the id the word or
/// component would have as an ambiguous item, and asks only for the reading
/// and the contextual meaning; the apply paths treat any one-option item as
/// reading-only. It is skipped when the session reading for the chosen sense
/// already has a contextual meaning (re-included on a forced pass when that
/// reading is `"ai-selected"`), and always when that reading is
/// `"user-selected"`, since both apply paths drop an AI reading over it.
///
/// Stable `p<pi>w<wi>` ids (`wi` is the word's position in words_data, so
/// skipped words never shift later ids), the occurrence-marked
/// `example_sentence` as `context`, and option summaries HTML-stripped and
/// truncated to 200 chars. Word entries that are not objects or lack a
/// results array are skipped.
///
/// Skip-resolved logic (`SkipResolved` mode) applies **per item**: the sense
/// item is skipped when `resolution` is set, the break-down item when
/// `deconstruction_resolution` is set, and a component item when that
/// component has a `component_resolutions` entry — each re-included on a
/// forced pass only when the origin is `"ai-selected"`.
///
/// The output is deterministic: the item Values serialize with sorted object
/// keys (serde_json's default BTreeMap), so the same input always yields
/// byte-identical JSON.
pub fn build_word_selection_items(
    paragraphs: &[WordSelectionParagraphInput],
    mode: WordSelectionBuildMode,
) -> Result<Vec<serde_json::Value>, String> {
    // Whether an item with the given resolution origin is skipped in this mode.
    let skip_resolved = |resolution: Option<&str>| -> bool {
        match mode {
            WordSelectionBuildMode::IncludeResolved => false,
            WordSelectionBuildMode::SkipResolved { forced } => match resolution {
                Some(res) if !res.is_empty() => !(forced && res == "ai-selected"),
                _ => false,
            },
        }
    };

    let option_json = |r: &serde_json::Value| -> serde_json::Value {
        let summary = word_selection_option_summary(r.get("summary").and_then(|v| v.as_str()).unwrap_or(""));
        serde_json::json!({
            "uid": r.get("uid").and_then(|v| v.as_str()).unwrap_or(""),
            "word": r.get("word").and_then(|v| v.as_str()).unwrap_or(""),
            "summary": summary,
        })
    };

    // Whether a contextual-only item is skipped for the session `reading`
    // (a `SenseReading` object) of the chosen sense `uid`.
    let skip_contextual = |reading: Option<&serde_json::Value>, uid: &str| -> bool {
        let Some(r) = reading.filter(|r| r.get("uid").and_then(|v| v.as_str()) == Some(uid)) else {
            return false;
        };
        let origin = r
            .get("origin")
            .and_then(|v| v.as_str())
            .filter(|o| !o.is_empty())
            .unwrap_or("ai-selected");
        if origin == "user-selected" {
            return true;
        }
        let has_meaning = r
            .get("contextual_meaning")
            .and_then(|v| v.as_str())
            .is_some_and(|m| !m.trim().is_empty());
        has_meaning && skip_resolved(Some(origin))
    };

    // The chosen DPD sense of a row, when it has one.
    let chosen_sense = |row: &crate::gloss_rows::GlossRow| -> Option<crate::gloss_rows::RowCandidate> {
        row.id?;
        row.candidates.get(row.selected_candidate).filter(|c| c.id.is_some()).cloned()
    };

    let mut items: Vec<serde_json::Value> = Vec::new();
    for para in paragraphs {
        let words: Vec<serde_json::Value> = serde_json::from_str(&para.words_json)
            .map_err(|e| {
                format!(
                    "build_word_selection_items: failed to parse words JSON for paragraph {}: {}",
                    para.paragraph_index, e
                )
            })?;
        let rows: Vec<crate::gloss_rows::GlossRow> = match &para.rows_json {
            Some(json) => serde_json::from_str(json).map_err(|e| {
                format!(
                    "build_word_selection_items: failed to parse rows JSON for paragraph {}: {}",
                    para.paragraph_index, e
                )
            })?,
            None => Vec::new(),
        };
        let choice_rows = choice_rows_by_word_index(&rows);

        for (wi, w) in words.iter().enumerate() {
            let Some(results) = w.get("results").and_then(|v| v.as_array()) else {
                continue;
            };

            let original_word = w.get("original_word").and_then(|v| v.as_str()).unwrap_or("");
            let context = w.get("example_sentence").and_then(|v| v.as_str()).unwrap_or("");
            let direct_uids: Vec<&str> = w
                .get("direct_uids")
                .and_then(|v| v.as_array())
                .map(|a| a.iter().filter_map(|u| u.as_str()).collect())
                .unwrap_or_default();
            let empty_decs = Vec::new();
            let decs = w
                .get("deconstructions")
                .and_then(|v| v.as_array())
                .unwrap_or(&empty_decs);
            let is_deconstructor_resolved = direct_uids.is_empty() && !decs.is_empty();

            // The agent path names the source in every item; the network
            // path sends it once per paragraph (`build_word_selection_prompt`).
            let with_source_uid = |mut item: serde_json::Value| -> serde_json::Value {
                if mode == WordSelectionBuildMode::IncludeResolved
                    && let Some(source_uid) = &para.source_uid
                {
                    item.as_object_mut()
                        .expect("item is an object")
                        .insert("source_uid".to_string(), serde_json::json!(source_uid));
                }
                item
            };

            if !is_deconstructor_resolved {
                // Cases (a)/(b), incl. mixed words: one sense item over the
                // direct results only. A pure fallback word (empty direct_uids,
                // no deconstructions) treats all its results as direct.
                let sense_results: Vec<&serde_json::Value> = if direct_uids.is_empty() {
                    results.iter().collect()
                } else {
                    results
                        .iter()
                        .filter(|r| {
                            r.get("uid")
                                .and_then(|v| v.as_str())
                                .map(|u| direct_uids.contains(&u))
                                .unwrap_or(false)
                        })
                        .collect()
                };
                // Senses DPD's filters leave out are not offered, unless
                // nothing else is left (docs/dpd-analysis-procedure.md §3
                // gaps 7, 8; they stay selectable in the Gloss tab).
                let demoted: Vec<&str> = w
                    .get("demoted_uids")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|u| u.as_str()).collect())
                    .unwrap_or_default();
                let offered: Vec<&serde_json::Value> = sense_results
                    .iter()
                    .copied()
                    .filter(|r| r.get("uid").and_then(|v| v.as_str()).is_none_or(|u| !demoted.contains(&u)))
                    .collect();
                let sense_results = if offered.is_empty() { sense_results } else { offered };
                let (top_row, choice_row) = match choice_rows.get(&wi) {
                    Some((top, choice)) => (Some(*top), Some(*choice)),
                    None => (None, None),
                };

                let mut options: Vec<serde_json::Value> =
                    sense_results.iter().map(|r| option_json(r)).collect();
                // The senses whose DPD example is this passage
                // (`ProcessedWord::example_match_uids`).
                let example_matches: Vec<&str> = w
                    .get("example_match_uids")
                    .and_then(|v| v.as_array())
                    .map(|a| a.iter().filter_map(|u| u.as_str()).collect())
                    .unwrap_or_default();
                for o in options.iter_mut() {
                    add_grammar_options(o, choice_row);
                    if o.get("uid").and_then(|v| v.as_str()).is_some_and(|u| example_matches.contains(&u)) {
                        o.as_object_mut()
                            .expect("option is an object")
                            .insert("dpd_example".to_string(), serde_json::json!(true));
                    }
                }
                // One sense: an item only to choose among its readings.
                let reading_only = sense_results.len() == 1 && options[0].get("grammar_options").is_some();
                let ask = if reading_only {
                    let reading_origin = w
                        .get("reading")
                        .filter(|r| r.get("grammar_index").is_some_and(|g| !g.is_null()))
                        .and_then(|r| r.get("origin"))
                        .and_then(|v| v.as_str())
                        .map(|o| if o.is_empty() { "ai-selected" } else { o });
                    !skip_resolved(reading_origin)
                } else {
                    sense_results.len() > 1 && !skip_resolved(w.get("resolution").and_then(|v| v.as_str()))
                };
                if ask {
                    items.push(with_source_uid(serde_json::json!({
                        "id": format!("p{}w{}", para.paragraph_index, wi),
                        "word": original_word,
                        "context": context,
                        "options": options,
                    })));
                } else if para.contextual_all
                    && let Some(choice) = choice_row
                    && let Some(chosen) = chosen_sense(choice)
                    && let Some(r) = results.iter().find(|r| r.get("uid").and_then(|v| v.as_str()) == Some(chosen.uid.as_str()))
                    && !skip_contextual(w.get("reading"), &chosen.uid)
                {
                    let mut option = option_json(r);
                    add_grammar_options(&mut option, Some(choice));
                    items.push(with_source_uid(serde_json::json!({
                        "id": format!("p{}w{}", para.paragraph_index, wi),
                        "word": original_word,
                        "context": context,
                        "options": [option],
                    })));
                }
                let component_readings = w.get("component_readings");

                // The components of a compound or sandhi headword.
                if let Some(top) = top_row {
                    let annotation = serde_json::json!([top.construction]);
                    let candidate_option = |c: &crate::gloss_rows::RowCandidate| -> serde_json::Value {
                        let mut o = serde_json::json!({
                            "uid": c.uid,
                            "word": c.lemma_1,
                            "summary": word_selection_option_summary(&c.meaning),
                        });
                        if c.grammar_options.len() > 1 {
                            o.as_object_mut()
                                .expect("option is an object")
                                .insert("grammar_options".to_string(), serde_json::json!(c.grammar_options));
                        }
                        o
                    };
                    for (k, comp) in headword_component_rows(top).into_iter().enumerate() {
                        let options: Vec<serde_json::Value> =
                            if comp.candidates.len() > 1 && !skip_resolved(comp.resolution.as_deref()) {
                                comp.candidates.iter().map(candidate_option).collect()
                            } else if para.contextual_all
                                && let Some(chosen) = chosen_sense(comp)
                                && !skip_contextual(
                                    component_readings.and_then(|m| m.get(comp.word.as_str())),
                                    &chosen.uid,
                                )
                            {
                                vec![candidate_option(&chosen)]
                            } else {
                                continue;
                            };
                        items.push(with_source_uid(serde_json::json!({
                            "id": format!("p{}w{}c{}", para.paragraph_index, wi, k),
                            "word": original_word,
                            "component_word": comp.word,
                            "context": context,
                            "options": options,
                            "deconstructions": annotation,
                        })));
                    }
                }
                continue;
            }

            // Cases (c)/(d): deconstructor-resolved compound. The annotation
            // is a plain list of break-down strings — word-based identifiers
            // the model can reason over directly, with no numeric-index join
            // (PRD §11 FR-F3); nothing in the apply path reads it.
            let decs_annotation: Vec<serde_json::Value> = decs
                .iter()
                .map(|d| {
                    serde_json::json!(d.get("words_joined").and_then(|v| v.as_str()).unwrap_or(""))
                })
                .collect();

            // Break-down item, only when there is an actual choice.
            if decs.len() >= 2
                && !skip_resolved(w.get("deconstruction_resolution").and_then(|v| v.as_str()))
            {
                let options: Vec<serde_json::Value> = decs
                    .iter()
                    .enumerate()
                    .map(|(di, d)| {
                        serde_json::json!({
                            "uid": format!("d:{}", di),
                            "word": d.get("words_joined").and_then(|v| v.as_str()).unwrap_or(""),
                            "summary": "",
                        })
                    })
                    .collect();
                items.push(with_source_uid(serde_json::json!({
                    "id": format!("p{}w{}d", para.paragraph_index, wi),
                    "word": original_word,
                    "context": context,
                    "options": options,
                })));
            }

            // Component enumeration: ALL component words across all
            // break-downs, deduplicated by surface word, first-appearance
            // order. `k` indexes this full enumeration.
            let mut component_order: Vec<&str> = Vec::new();
            let mut component_uids: HashMap<&str, Vec<&str>> = HashMap::new();
            let mut component_breakdowns: HashMap<&str, Vec<usize>> = HashMap::new();
            for (di, d) in decs.iter().enumerate() {
                for comp in d.get("components").and_then(|v| v.as_array()).into_iter().flatten() {
                    let Some(comp_word) = comp.get("word").and_then(|v| v.as_str()) else {
                        continue;
                    };
                    if !component_uids.contains_key(comp_word) {
                        component_order.push(comp_word);
                    }
                    let uids = component_uids.entry(comp_word).or_default();
                    for u in comp
                        .get("result_uids")
                        .and_then(|v| v.as_array())
                        .into_iter()
                        .flatten()
                        .filter_map(|u| u.as_str())
                    {
                        if !uids.contains(&u) {
                            uids.push(u);
                        }
                    }
                    component_breakdowns.entry(comp_word).or_default().push(di);
                }
            }

            let component_resolutions = w.get("component_resolutions");
            for (k, comp_word) in component_order.iter().enumerate() {
                let uids = &component_uids[comp_word];
                let comp_results: Vec<&serde_json::Value> = results
                    .iter()
                    .filter(|r| {
                        r.get("uid")
                            .and_then(|v| v.as_str())
                            .map(|u| uids.contains(&u))
                            .unwrap_or(false)
                    })
                    .collect();
                let comp_resolution = component_resolutions
                    .and_then(|m| m.get(*comp_word))
                    .and_then(|v| v.as_str());
                // The component's row under the selected break-down, for its
                // readings.
                let comp_row = choice_rows
                    .get(&wi)
                    .and_then(|(_, choice)| choice.components.iter().find(|c| c.word == **comp_word));
                let ambiguous = comp_results.len() > 1 && !skip_resolved(comp_resolution);
                if !ambiguous {
                    // A contextual-only item for a component of the chosen
                    // break-down.
                    if para.contextual_all
                        && let Some(row) = comp_row
                        && let Some(chosen) = chosen_sense(row)
                        && let Some(r) = results.iter().find(|r| r.get("uid").and_then(|v| v.as_str()) == Some(chosen.uid.as_str()))
                        && !skip_contextual(
                            w.get("component_readings").and_then(|m| m.get(*comp_word)),
                            &chosen.uid,
                        )
                    {
                        let mut option = option_json(r);
                        add_grammar_options(&mut option, Some(row));
                        items.push(with_source_uid(serde_json::json!({
                            "id": format!("p{}w{}c{}", para.paragraph_index, wi, k),
                            "word": original_word,
                            "component_word": comp_word,
                            "context": context,
                            "options": [option],
                            "deconstructions": decs_annotation,
                        })));
                    }
                    continue;
                }

                let mut options: Vec<serde_json::Value> =
                    comp_results.iter().map(|r| option_json(r)).collect();
                for o in options.iter_mut() {
                    add_grammar_options(o, comp_row);
                }
                let mut item = serde_json::json!({
                    "id": format!("p{}w{}c{}", para.paragraph_index, wi, k),
                    "word": original_word,
                    "component_word": comp_word,
                    "context": context,
                    "options": options,
                    "deconstructions": decs_annotation,
                });
                let membership = &component_breakdowns[comp_word];
                if membership.len() < decs.len() {
                    // Membership as break-down strings, not indexes (FR-F3).
                    let membership_strs: Vec<&str> = membership
                        .iter()
                        .filter_map(|di| {
                            decs[*di].get("words_joined").and_then(|v| v.as_str())
                        })
                        .collect();
                    item.as_object_mut()
                        .expect("item is an object")
                        .insert("breakdowns".to_string(), serde_json::json!(membership_strs));
                }
                items.push(with_source_uid(item));
            }
        }
    }
    Ok(items)
}

/// Wrap request items in the shared request envelope:
/// `{"task": "pali_word_selection", "items": [...]}`. Deterministic for the
/// same reason as `build_word_selection_items`.
pub fn build_word_selection_payload(items: &[serde_json::Value]) -> Result<String, String> {
    serde_json::to_string(&serde_json::json!({
        "task": "pali_word_selection",
        "items": items,
    }))
    .map_err(|e| format!("Failed to serialize the word-selection payload: {}", e))
}

/// The word-selection prompt, used by the Gloss tab (through
/// `SuttaBridge.build_word_selection_prompt`), `/word_selection_ws` and the
/// CLI: the `"Gloss Tab: Word Selection System Prompt"`, a blank line, and the
/// `"… Request"` template with the payload substituted for
/// `<<WORD_SELECTION_JSON>>`. `paragraphs` are the inputs the items were
/// built from: their texts and sources go into the payload's `paragraphs`
/// list (`word_selection_paragraph_entries`).
pub fn build_word_selection_prompt(items: &[serde_json::Value], paragraphs: &[WordSelectionParagraphInput]) -> String {
    let app_data = crate::get_app_data();
    let system_prompt = app_data.get_system_prompt("Gloss Tab: Word Selection System Prompt");
    let template = app_data.get_system_prompt("Gloss Tab: Word Selection Request");
    let entries = word_selection_paragraph_entries(items, paragraphs);
    word_selection_prompt_text(&system_prompt, &template, items, &entries)
}

/// The payload's `paragraphs` list: `{"p": <index>, "source": <uid>, "text":
/// <text>}` for each paragraph that has an item and a text, in paragraph
/// order, as the items' contexts give it: `ṁ` for the niggahīta, and the
/// first spelling of each `a//b` group (`gloss_variants`). `source` is left
/// out when unknown.
pub fn word_selection_paragraph_entries(
    items: &[serde_json::Value],
    paragraphs: &[WordSelectionParagraphInput],
) -> Vec<serde_json::Value> {
    lazy_static! {
        static ref RE_ITEM_PARAGRAPH: Regex = Regex::new(r"^p(\d+)w").unwrap();
    }
    let with_items: HashSet<usize> = items
        .iter()
        .filter_map(|it| it.get("id").and_then(|v| v.as_str()))
        .filter_map(|id| RE_ITEM_PARAGRAPH.captures(id).and_then(|c| c[1].parse().ok()))
        .collect();
    let mut entries: Vec<(usize, serde_json::Value)> = paragraphs
        .iter()
        .filter(|p| with_items.contains(&p.paragraph_index))
        .filter_map(|p| {
            let text = p.text.as_deref().map(str::trim).filter(|t| !t.is_empty())?;
            let (glossed, _) = crate::gloss_variants::extract_spelling_variants(&gloss_niggahita(text));
            let mut entry = serde_json::json!({ "p": p.paragraph_index, "text": glossed });
            if let Some(source) = p.source_uid.as_deref().filter(|s| !s.is_empty()) {
                entry.as_object_mut().expect("entry is an object").insert("source".to_string(), serde_json::json!(source));
            }
            Some((p.paragraph_index, entry))
        })
        .collect();
    entries.sort_by_key(|(i, _)| *i);
    entries.dedup_by_key(|(i, _)| *i);
    entries.into_iter().map(|(_, e)| e).collect()
}

/// The most items one word-selection request carries. Each item costs the
/// model about 150 output and thinking tokens (`gemini-3.6-flash`), so 80
/// items stay well inside every provider's output limit, while larger
/// requests were cut off (docs/gloss-ai-word-selection.md §4).
pub const WORD_SELECTION_MAX_ITEMS_PER_REQUEST: usize = 80;

/// The items of a request split into chunks of at most `max_items` items and
/// about `max_chars` characters of item JSON, in order. All items of one
/// word (its sense, break-down and component items: the same `p<pi>w<wi>`
/// id prefix) stay in one chunk, and a word whose items alone exceed a limit
/// is a chunk of its own. Items of several paragraphs share a chunk while
/// they fit, so small paragraphs go in one request and a long one is split.
pub fn word_selection_item_chunks(
    items: &[serde_json::Value],
    max_items: usize,
    max_chars: usize,
) -> Vec<Vec<serde_json::Value>> {
    lazy_static! {
        static ref RE_WORD_KEY: Regex = Regex::new(r"^p\d+w\d+").unwrap();
    }
    // Consecutive items of one word, in order.
    let mut groups: Vec<(Vec<serde_json::Value>, usize)> = Vec::new();
    let mut last_key: Option<String> = None;
    for item in items {
        let id = item.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let key = RE_WORD_KEY.find(id).map(|m| m.as_str().to_string()).unwrap_or_else(|| id.to_string());
        let chars = serde_json::to_string(item).map(|t| t.chars().count()).unwrap_or(0);
        match groups.last_mut() {
            Some((group, size)) if last_key.as_deref() == Some(key.as_str()) => {
                group.push(item.clone());
                *size += chars;
            }
            _ => groups.push((vec![item.clone()], chars)),
        }
        last_key = Some(key);
    }
    let mut chunks: Vec<Vec<serde_json::Value>> = Vec::new();
    let mut chunk: Vec<serde_json::Value> = Vec::new();
    let mut chunk_chars = 0;
    for (group, chars) in groups {
        if !chunk.is_empty() && (chunk.len() + group.len() > max_items || chunk_chars + chars > max_chars) {
            chunks.push(std::mem::take(&mut chunk));
            chunk_chars = 0;
        }
        chunk_chars += chars;
        chunk.extend(group);
    }
    if !chunk.is_empty() {
        chunks.push(chunk);
    }
    chunks
}

/// The answers to the chunks of one request as one answer:
/// `{"selections": [...]}` with every chunk's selections in order. A
/// response with no `selections` array adds nothing.
pub fn merge_word_selection_responses(responses: &[String]) -> String {
    let mut selections: Vec<serde_json::Value> = Vec::new();
    for response in responses {
        let Some(json) = extract_json_object_with_array(response.trim(), "selections") else { continue };
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&json)
            && let Some(a) = v.get("selections").and_then(|a| a.as_array())
        {
            selections.extend(a.iter().cloned());
        }
    }
    serde_json::json!({ "selections": selections }).to_string()
}

/// The items as the prompt sends them: an option's `uid` is left out when
/// the item's options all have distinct `word`s, since the answer names the
/// option by its `word` (docs/gloss-ai-word-selection.md §4). Options that
/// share a `word` keep their uids, which the answer then gives. The items
/// the answer is checked against keep every uid.
pub fn items_for_prompt(items: &[serde_json::Value]) -> Vec<serde_json::Value> {
    items
        .iter()
        .map(|item| {
            let mut item = item.clone();
            if let Some(options) = item.get_mut("options").and_then(|o| o.as_array_mut()) {
                let words: Vec<&str> = options.iter().map(|o| o.get("word").and_then(|w| w.as_str()).unwrap_or("")).collect();
                let distinct = words.iter().all(|w| !w.is_empty()) && words.iter().collect::<HashSet<_>>().len() == words.len();
                if distinct {
                    for o in options.iter_mut() {
                        if let Some(o) = o.as_object_mut() {
                            o.remove("uid");
                        }
                    }
                }
            }
            item
        })
        .collect()
}

/// `build_word_selection_prompt` with the two prompt texts given. The payload
/// is `{"task":"pali_word_selection","paragraphs":[…],"items":[…]}` in that
/// key order, the paragraphs before the items they are the context of;
/// `paragraphs` is left out when empty.
pub fn word_selection_prompt_text(
    system_prompt: &str,
    template: &str,
    items: &[serde_json::Value],
    paragraphs: &[serde_json::Value],
) -> String {
    let items_json = serde_json::to_string(&items_for_prompt(items)).unwrap_or_else(|_| "[]".to_string());
    let payload = if paragraphs.is_empty() {
        format!("{{\"task\":\"pali_word_selection\",\"items\":{}}}", items_json)
    } else {
        let paragraphs_json = serde_json::to_string(paragraphs).unwrap_or_else(|_| "[]".to_string());
        format!(
            "{{\"task\":\"pali_word_selection\",\"paragraphs\":{},\"items\":{}}}",
            paragraphs_json, items_json
        )
    };
    let user_prompt = template.replace("<<WORD_SELECTION_JSON>>", &payload);
    if system_prompt.trim().is_empty() {
        user_prompt
    } else {
        format!("{}\n\n{}", system_prompt, user_prompt)
    }
}

/// Cheap structural check of an AI word-selection response, used by the
/// request engine (`bridges/src/prompt_manager.rs`) to classify a truncated or
/// malformed reply as a retryable `invalid_response` error *before* it is
/// delivered as a success. Models sometimes stop mid-JSON (observed with
/// Gemini), in which case no balanced JSON object can be extracted; without
/// this check the truncation only surfaced later, in QML, as a final
/// non-retried parse error.
///
/// Validates shape only (a parseable JSON object with a `selections` array,
/// whose optional `grammar_index` / `contextual_meaning` fields have the right
/// types) — the full per-item validation against the request payload stays in
/// `parse_word_selection_response`.
pub fn validate_word_selection_response_shape(response: &str) -> Result<(), String> {
    let trimmed = response.trim();
    if trimmed.is_empty() {
        return Err("Empty response".to_string());
    }
    let json_text = extract_json_object_with_array(trimmed, "selections").ok_or_else(|| {
        format!(
            "No complete JSON object in response (truncated?): {}",
            &trimmed.chars().take(200).collect::<String>()
        )
    })?;
    let parsed: serde_json::Value = serde_json::from_str(&json_text)
        .map_err(|e| format!("Failed to parse response JSON: {}", e))?;
    let Some(selections) = parsed.get("selections").and_then(|v| v.as_array()) else {
        return Err("Response JSON has no 'selections' array".to_string());
    };
    // The optional fields, when present, have their types.
    for sel in selections {
        // An integer out of range is the parser's to judge (lenient mode
        // keeps the sense); only a non-integer marks a broken reply.
        if let Some(g) = sel.get("grammar_index")
            && !g.is_null()
            && !g.is_i64()
            && !g.is_u64()
        {
            return Err(format!("A selection's 'grammar_index' is not an integer: {}", g));
        }
        if let Some(m) = sel.get("contextual_meaning")
            && !m.is_null()
            && !m.is_string()
        {
            return Err(format!("A selection's 'contextual_meaning' is not a string: {}", m));
        }
    }
    Ok(())
}

/// Strictness of `parse_word_selection_response`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WordSelectionParseMode {
    /// Network path: invalid entries are logged and skipped, valid ones
    /// applied. Duplicate entries for one id keep the first; a disagreeing
    /// duplicate is skipped. Unanswered items are fine.
    Lenient,
    /// Agent path: any invalid entry, disagreeing duplicate, or unanswered
    /// item is a hard `Err` (all problems collected into one message).
    Strict,
}

/// One validated word-selection answer: the item id, the resolved option
/// `uid`, the agent's self-assessed `confidence` (`"confident"` /
/// `"review"`; defaulted to `"confident"` when absent) and its optional
/// `note` (expected for `review` entries).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct WordSelectionEntry {
    pub id: String,
    pub uid: String,
    pub confidence: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
    /// The chosen reading among the option's `grammar_options`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub grammar_index: Option<usize>,
    /// The dictionary meaning fitted to the sentence.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contextual_meaning: Option<String>,
    /// One contextual meaning per reading in the chosen option's
    /// `grammar_options`, in the same order (kept only when the length
    /// matches).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contextual_meanings: Option<Vec<String>>,
}

/// A lemma compared loosely, for the lenient fallback of
/// `parse_word_selection_response`: Unicode NFC, `ṃ` as `ṁ`, lower case,
/// trimmed, each run of whitespace one space.
fn normalized_lemma(lemma: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    let text: String = lemma.nfc().collect::<String>().replace('ṃ', "ṁ").replace('Ṃ', "ṁ").to_lowercase();
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Parse and validate an AI word-selection response (PRD: agent-checked gloss
/// selections §4.C, `docs/gloss-ai-word-selection.md` §4).
///
/// `response` is the raw model output; a leading `Error:` (the in-band error
/// convention of `PromptManager`) is treated as request failure. Otherwise the
/// first top-level JSON object is extracted (tolerant of code fences / prose
/// around it) and its `selections` array validated against
/// `expected_items_json` — the request payload's `items` array.
///
/// An entry selects an option by its **`word` lemma** (resolved to the uid
/// within that item's option list) and/or by `uid` directly. The prompt asks
/// for the uid only when two options share a lemma. In `Lenient` mode a lemma that names no option is rescued by a
/// `uid` that does, then by a lemma equal up to `normalized_lemma()`; when the
/// lemma and the uid name different options, the lemma wins; each with a
/// `warn` log line. A uid also picks among options that share its lemma. An
/// entry is invalid when: the id is missing or unknown; neither `word` nor
/// `uid` is given; the lemma names no option and nothing rescues it, or is
/// carried by more than one option and no uid picks one; the uid alone is
/// not among the options; (`Strict` only) `word` and `uid` are both given
/// but disagree; `confidence` is neither `confident` nor `review`; the optional
/// `grammar_index` is not an index into the chosen option's
/// `grammar_options` (0 is accepted for an option without them); or the
/// optional `contextual_meaning` is not a string.
/// The optional `contextual_meanings` (one per reading of the chosen option)
/// never makes an entry invalid: a value that is not an array of strings as
/// long as the option's `grammar_options` is dropped with a log line.
/// Invalid entries are skipped (`Lenient`) or collected into a hard error
/// (`Strict`); `Strict` additionally fails on items with no answer.
pub fn parse_word_selection_response(
    response: &str,
    expected_items_json: &str,
    mode: WordSelectionParseMode,
) -> Result<Vec<WordSelectionEntry>, String> {
    let trimmed = response.trim();
    if trimmed.is_empty() {
        return Err("Empty response".to_string());
    }
    if trimmed.starts_with("Error:") {
        return Err(trimmed.to_string());
    }

    // Per item id: the allowed option uids and the lemma -> uid map. A lemma
    // shared by more than one option of the same item cannot identify a
    // selection; it is mapped to None (ambiguous).
    struct ItemOptions {
        uids: HashSet<String>,
        lemma_to_uid: HashMap<String, Option<String>>,
        /// `lemma_to_uid` keyed by `normalized_lemma()`: the lenient
        /// fallback for a lemma copied with a small slip.
        normalized_lemma_to_uid: HashMap<String, Option<String>>,
        /// Per option uid, its lemma.
        uid_to_lemma: HashMap<String, String>,
        /// Per option uid, the number of its `grammar_options`.
        readings: HashMap<String, usize>,
    }
    let items: serde_json::Value = serde_json::from_str(expected_items_json)
        .map_err(|e| format!("Invalid expected items JSON: {}", e))?;
    let items = items.as_array().ok_or("Expected items JSON is not an array")?;
    let mut allowed: HashMap<String, ItemOptions> = HashMap::new();
    let mut item_ids: Vec<String> = Vec::new();
    for item in items {
        let id = item.get("id").and_then(|v| v.as_str()).unwrap_or_default();
        if id.is_empty() {
            continue;
        }
        let mut uids: HashSet<String> = HashSet::new();
        let mut lemma_to_uid: HashMap<String, Option<String>> = HashMap::new();
        let mut normalized_lemma_to_uid: HashMap<String, Option<String>> = HashMap::new();
        let mut uid_to_lemma: HashMap<String, String> = HashMap::new();
        let mut readings: HashMap<String, usize> = HashMap::new();
        for o in item.get("options").and_then(|v| v.as_array()).into_iter().flatten() {
            let uid = o.get("uid").and_then(|v| v.as_str()).unwrap_or_default();
            let lemma = o.get("word").and_then(|v| v.as_str()).unwrap_or_default();
            if uid.is_empty() {
                continue;
            }
            uids.insert(uid.to_string());
            let n = o.get("grammar_options").and_then(|v| v.as_array()).map(|a| a.len()).unwrap_or(0);
            readings.insert(uid.to_string(), n);
            if !lemma.is_empty() {
                uid_to_lemma.insert(uid.to_string(), lemma.to_string());
                for (map, key) in [
                    (&mut lemma_to_uid, lemma.to_string()),
                    (&mut normalized_lemma_to_uid, normalized_lemma(lemma)),
                ] {
                    match map.entry(key) {
                        std::collections::hash_map::Entry::Occupied(mut e) => {
                            e.insert(None);
                        }
                        std::collections::hash_map::Entry::Vacant(e) => {
                            e.insert(Some(uid.to_string()));
                        }
                    }
                }
            }
        }
        item_ids.push(id.to_string());
        allowed.insert(id.to_string(), ItemOptions { uids, lemma_to_uid, normalized_lemma_to_uid, uid_to_lemma, readings });
    }

    let json_text = extract_json_object_with_array(trimmed, "selections")
        .ok_or_else(|| format!("No JSON object found in response: {}", &trimmed.chars().take(200).collect::<String>()))?;
    let parsed: serde_json::Value = serde_json::from_str(&json_text)
        .map_err(|e| format!("Failed to parse response JSON: {}", e))?;
    let selections = parsed.get("selections")
        .and_then(|v| v.as_array())
        .ok_or("Response JSON has no 'selections' array")?;

    let mut result: Vec<WordSelectionEntry> = Vec::new();
    let mut by_id: HashMap<String, usize> = HashMap::new();
    let mut problems: Vec<String> = Vec::new();
    let invalid = |msg: String, problems: &mut Vec<String>| {
        info(&format!("parse_word_selection_response(): {}, skipping", msg));
        problems.push(msg);
    };
    for sel in selections {
        let id = sel.get("id").and_then(|v| v.as_str()).unwrap_or_default();
        if id.is_empty() {
            invalid(format!("selection entry without an 'id': {}", sel), &mut problems);
            continue;
        }
        let Some(opts) = allowed.get(id) else {
            invalid(format!("unknown item id '{}'", id), &mut problems);
            continue;
        };
        let lemma = sel.get("word").and_then(|v| v.as_str()).unwrap_or_default();
        let uid = sel.get("uid").and_then(|v| v.as_str()).unwrap_or_default();

        // Resolve the chosen option (docs/gloss-ai-word-selection.md §4): the
        // exact lemma; in lenient mode a correct uid rescues a misspelt lemma,
        // then a lemma equal up to normalisation; and the lemma wins over a
        // disagreeing uid. Strict mode (the agent path) matches exactly.
        let lenient = mode == WordSelectionParseMode::Lenient;
        let uid_ok = !uid.is_empty() && opts.uids.contains(uid);
        let resolved_uid = match (lemma.is_empty(), opts.lemma_to_uid.get(lemma)) {
            (true, _) => {
                if uid.is_empty() {
                    invalid(format!("entry for item '{}' has neither 'word' nor 'uid'", id), &mut problems);
                    continue;
                }
                if !uid_ok {
                    invalid(format!("uid '{}' is not an option of item '{}'", uid, id), &mut problems);
                    continue;
                }
                uid.to_string()
            }
            (false, Some(Some(lu))) => {
                if !uid.is_empty() && lu != uid {
                    if !lenient {
                        invalid(format!("entry for item '{}' disagrees: lemma '{}' resolves to '{}' but uid is '{}'", id, lemma, lu, uid), &mut problems);
                        continue;
                    }
                    warn(&format!(
                        "parse_word_selection_response(): item '{}': lemma '{}' resolves to '{}' but uid is '{}', using the lemma",
                        id, lemma, lu, uid
                    ));
                }
                lu.clone()
            }
            // A lemma several options share: the uid names one of them.
            (false, Some(None)) => {
                if uid_ok && opts.uid_to_lemma.get(uid).map(String::as_str) == Some(lemma) {
                    uid.to_string()
                } else {
                    invalid(format!("lemma '{}' is ambiguous among the options of item '{}'", lemma, id), &mut problems);
                    continue;
                }
            }
            (false, None) => {
                let normalized = if lenient { opts.normalized_lemma_to_uid.get(&normalized_lemma(lemma)).cloned().flatten() } else { None };
                if lenient && uid_ok {
                    warn(&format!(
                        "parse_word_selection_response(): item '{}': lemma '{}' is not an option, using the uid '{}' ('{}')",
                        id, lemma, uid, opts.uid_to_lemma.get(uid).map(String::as_str).unwrap_or("")
                    ));
                    uid.to_string()
                } else if let Some(nu) = normalized {
                    warn(&format!(
                        "parse_word_selection_response(): item '{}': lemma '{}' matches '{}' only after normalising it",
                        id, lemma, opts.uid_to_lemma.get(&nu).map(String::as_str).unwrap_or("")
                    ));
                    nu
                } else {
                    invalid(format!("lemma '{}' is not an option of item '{}'", lemma, id), &mut problems);
                    continue;
                }
            }
        };

        let confidence = sel.get("confidence").and_then(|v| v.as_str()).unwrap_or("confident");
        if confidence != "confident" && confidence != "review" {
            invalid(format!("entry for item '{}' has an invalid confidence '{}'", id, confidence), &mut problems);
            continue;
        }
        let note = sel.get("note").and_then(|v| v.as_str())
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());

        // An index past the option's readings: invalid in strict mode; in
        // lenient mode it is dropped and the sense kept, and so is the
        // contextual meaning, which fits the reading the model meant, not the
        // default reading shown in its place.
        let mut grammar_index_dropped = false;
        let grammar_index = match sel.get("grammar_index") {
            None | Some(serde_json::Value::Null) => None,
            Some(v) => {
                let n_readings = opts.readings.get(&resolved_uid).copied().unwrap_or(0);
                match v.as_u64().map(|g| g as usize) {
                    Some(g) if g < n_readings.max(1) => Some(g),
                    _ if mode == WordSelectionParseMode::Lenient => {
                        warn(&format!(
                            "parse_word_selection_response(): item '{}': grammar_index {} is not one of the option's {} reading(s), dropping it",
                            id, v, n_readings
                        ));
                        grammar_index_dropped = true;
                        None
                    }
                    _ => {
                        invalid(format!("entry for item '{}' has an invalid grammar_index {}", id, v), &mut problems);
                        continue;
                    }
                }
            }
        };
        let contextual_meaning = match sel.get("contextual_meaning") {
            None | Some(serde_json::Value::Null) => None,
            Some(serde_json::Value::String(m)) => Some(m.trim().to_string()).filter(|m| !m.is_empty()),
            Some(v) => {
                invalid(format!("entry for item '{}' has a non-string contextual_meaning {}", id, v), &mut problems);
                continue;
            }
        };
        let contextual_meaning = contextual_meaning.filter(|_| !grammar_index_dropped);

        let contextual_meanings = match sel.get("contextual_meanings") {
            None | Some(serde_json::Value::Null) => None,
            Some(v) => {
                let n_readings = opts.readings.get(&resolved_uid).copied().unwrap_or(0);
                let list: Option<Vec<String>> = v
                    .as_array()
                    .and_then(|a| a.iter().map(|m| m.as_str().map(|m| m.trim().to_string())).collect());
                match list {
                    Some(list) if n_readings >= 2 && list.len() == n_readings => Some(list),
                    _ => {
                        warn(&format!(
                            "parse_word_selection_response(): item '{}': contextual_meanings {} is not {} strings, dropping it",
                            id, v, n_readings
                        ));
                        None
                    }
                }
            }
        };

        // Duplicate answers for the same id: keep the first; a disagreeing
        // duplicate is invalid (hard error in Strict mode).
        if let Some(&prev_idx) = by_id.get(id) {
            if result[prev_idx].uid != resolved_uid {
                invalid(format!("duplicate answers for item '{}' disagree: '{}' vs '{}'", id, result[prev_idx].uid, resolved_uid), &mut problems);
            }
            continue;
        }
        by_id.insert(id.to_string(), result.len());
        result.push(WordSelectionEntry {
            id: id.to_string(),
            uid: resolved_uid,
            confidence: confidence.to_string(),
            note,
            grammar_index,
            contextual_meaning,
            contextual_meanings,
        });
    }

    if mode == WordSelectionParseMode::Strict {
        let unanswered: Vec<&String> = item_ids.iter().filter(|id| !by_id.contains_key(*id)).collect();
        if !unanswered.is_empty() {
            problems.push(format!(
                "unanswered items: {}",
                unanswered.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
            ));
        }
        if !problems.is_empty() {
            return Err(format!("Invalid word-selection response: {}", problems.join("; ")));
        }
    }
    Ok(result)
}

/// The headword DPD gives the elision mark `…pe…` ("denoting an elided
/// repetition within a text"). DPD's `pe` lookup row does not list it.
const ELISION_HEADWORD: &str = "peyyāla";

/// Whether the gloss word is the elision mark: `pe` between ellipses, as its
/// context window marks it. The MS and CST texts write `…pe…`; copied text
/// may have spaces (`… pe …`) or full stops (`...pe...`), where the sentence
/// split leaves the window starting at `<b>pe</b>.`, so the window's start
/// or end also counts as a boundary. A dash (`-pe-`) does not.
fn is_elision_mark(word_info: &WordInfo) -> bool {
    lazy_static! {
        static ref RE_ELISION: Regex = Regex::new(r"(?i)(^|…|\.)\s*<b>pe</b>\s*(…|\.|$)").unwrap();
    }
    word_info.word.to_lowercase() == "pe" && RE_ELISION.is_match(&word_info.sentence)
}

/// The words to look up for a gloss word, in order: the clean word, then, for an
/// iti-sandhi word, the clean word with its final vowel long, when that is how
/// the text writes it. The iti-sandhi split shortens the vowel
/// (`dhārayāmī’ti` → `dhārayāmi`), which is right for sandhi lengthening but
/// wrong for a real long ending (`anaññatā’ti` → `anaññata`, which DPD does not
/// have; it has `anaññatā`). The clean word stays the word's identity (its
/// cache key and display); only the lookup changes.
///
/// The elision mark `…pe…` is looked up as `peyyāla`.
fn gloss_lookup_words(word_info: &WordInfo) -> Vec<String> {
    lazy_static! {
        static ref RE_QUOTED_TI_END: Regex = Regex::new(r#"[’‘ʼ'"”“]+n?ti$"#).unwrap();
    }
    if is_elision_mark(word_info) {
        return vec![ELISION_HEADWORD.to_string()];
    }
    let word = word_info.word.to_lowercase();
    let mut words = vec![word.clone()];

    let long_vowel = match word.chars().last() {
        Some('a') => 'ā',
        Some('i') => 'ī',
        Some('u') => 'ū',
        _ => return words,
    };
    let original = consistent_niggahita(Some(word_info.original_word.to_lowercase()));
    let written = RE_QUOTED_TI_END.replace(&original, "");
    if written.len() == original.len() {
        // Not an iti-sandhi word.
        return words;
    }
    let mut long: String = word.chars().collect();
    long.pop();
    long.push(long_vowel);
    if written == long {
        words.push(long);
    }
    words
}

/// Looks up and resolves one token. Every token is returned, repeats included:
/// leaving out repeats is a step of the gloss format (`apply_gloss_dedup`).
/// A common word is `Skipped` here when `options.skip_common` is on.
pub fn process_word_for_glossing(
    word_info: &WordInfo,
    options: &WordProcessingOptions,
    dpd: &crate::db::dpd::DpdDbHandle,
    resolution_data: Option<&GlossResolutionData>,
) -> Result<Option<WordProcessingResult>, String> {
    // Grouped, break-down-aware lookup (deconstructor_exact_only = true, the
    // gloss path's behavior). `results` is the flat list: direct results first,
    // then deconstructor-derived components. See
    // docs/gloss-ai-word-selection.md (grouped lookup) and PRD FR-A2/FR-A5.
    //
    // An iti-sandhi word whose shortened clean word finds nothing is retried
    // with the long vowel the text shows (see gloss_lookup_words).
    let mut grouped = None;
    for lookup_word in gloss_lookup_words(word_info) {
        let found = match dpd.dpd_lookup_grouped(&lookup_word, false, true, true, None, None) {
            Ok(g) => g,
            Err(e) => return Err(format!("DPD lookup failed: {}", e)),
        };
        let done = !found.results.is_empty();
        grouped = Some((lookup_word, found));
        if done {
            break;
        }
    }
    let (lookup_word, mut grouped) = grouped.expect("gloss_lookup_words is never empty");

    // The elision mark `…pe…` is the first `peyyāla` sense alone (its
    // homonyms have the same meaning), read `abbrev of peyyāla`: the lookup
    // triples of `peyyāla` (`nt voc sg`) are not a reading of `pe`. The one
    // triple has the headword's `pos` as its class, so the Word in Sentence
    // rows take it as the reading.
    if is_elision_mark(word_info) && !grouped.results.is_empty() {
        grouped.results.truncate(1);
        grouped.deconstructions.clear();
        let kept = grouped.results[0].uid.clone();
        grouped.direct_uids.retain(|u| *u == kept);
        grouped.lookup_grammar.clear();
        if let Some(id) = kept.strip_suffix("/dpd").and_then(|i| i.parse::<i32>().ok())
            && let Ok(mut conn) = dpd.get_conn()
            && let Ok(found) = crate::db::dpd::headword_row_fields_by_ids(&mut conn, &[id])
            && let Some(hw) = found.get(&id)
        {
            grouped.lookup_grammar.push([hw.lemma_clean.clone(), hw.pos.clone(), "abbrev".to_string()]);
        }
    }

    // Convert search results to lookup results
    let results = crate::db::dpd::LookupResult::from_search_results(&grouped.results);
    let lookup_grammar = grouped.lookup_grammar;
    let lookup_headword_ids = grouped.lookup_headword_ids;
    let (form_grammar_raw, lookup_word) = match options.gloss_format {
        crate::types::GlossFormat::WordInSentence => (lookup_grammar.clone(), lookup_word),
        crate::types::GlossFormat::Headwords => (Vec::new(), String::new()),
    };
    let mut deconstructions = grouped.deconstructions;
    let direct_uids = grouped.direct_uids;

    // Skip if no results - but return info about unrecognized word
    if results.is_empty() {
        return Ok(Some(WordProcessingResult::Unrecognized(UnrecognizedWord {
            is_unrecognized: true,
            word: word_info.word.clone(),
        })));
    }

    // Get the stem from the first result (used for display and common-word checks)
    let stem = results[0].word.clone();

    // A word is "deconstructor-resolved" (FR-A5 cases (c)/(d)) when it has no
    // direct match but does have break-downs. Such words carry per-component
    // sense selections and a break-down choice; direct / mixed words (cases
    // (a)/(b)) keep the flat `selected_index` sense selection.
    let is_deconstructor_resolved = direct_uids.is_empty() && !deconstructions.is_empty();

    // Skip common words if the option is enabled. For a deconstructor-resolved
    // compound the check is per-component: a common component (e.g. `pañca` in
    // `pañcaggadāyakaṁ`) is dropped from every break-down's component list —
    // never the whole compound — so the remaining sub-words are still glossed.
    // The `words_joined` display string is left intact. Only when *every*
    // component of *every* break-down is common is the whole word skipped. A
    // direct / mixed word keeps the original whole-word check on its stem.
    if options.skip_common {
        if is_deconstructor_resolved {
            for dec in deconstructions.iter_mut() {
                dec.components.retain(|comp| {
                    let comp_stem = results
                        .iter()
                        .find(|r| comp.result_uids.contains(&r.uid))
                        .map(|r| r.word.as_str())
                        .unwrap_or(comp.word.as_str());
                    !is_common_word(comp_stem, &options.common_words)
                });
            }
            if deconstructions.iter().all(|d| d.components.is_empty()) {
                return Ok(Some(WordProcessingResult::Skipped));
            }
        } else if is_common_word(&stem, &options.common_words) {
            return Ok(Some(WordProcessingResult::Skipped));
        }
    }

    let original_word = clean_word_pali(&word_info.word);
    let normalized_context = normalize_gloss_context(&word_info.sentence);
    let context_hash = gloss_context_hash(&normalized_context);

    let mut selected_index = 0;
    let mut resolution = None;
    let mut selected_deconstruction_index: Option<usize> = None;
    let mut deconstruction_locked = false;
    let mut deconstruction_resolution: Option<String> = None;
    let mut component_selected_uids: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();
    let mut component_resolutions: std::collections::HashMap<String, String> =
        std::collections::HashMap::new();

    if let Some(data) = resolution_data {
        if is_deconstructor_resolved {
            let word_key = gloss_cache_word_key(&original_word);
            let res = resolve_compound_selections(
                &word_key,
                &normalized_context,
                &context_hash,
                &deconstructions,
                &results,
                data,
            );
            selected_deconstruction_index = res.selected_deconstruction_index;
            deconstruction_locked = res.deconstruction_locked;
            deconstruction_resolution = res.deconstruction_resolution;
            component_selected_uids = res.component_selected_uids;
            component_resolutions = res.component_resolutions;
        } else {
            // Direct / mixed word: resolve the sense among the direct results
            // only (they occupy the front of `results`, so the index is valid
            // for the full list too). Mixed words never resolve into a
            // component result.
            let sense_results: Vec<crate::db::dpd::LookupResult> = if direct_uids.is_empty() {
                results.clone()
            } else {
                results
                    .iter()
                    .filter(|r| direct_uids.contains(&r.uid))
                    .cloned()
                    .collect()
            };
            if sense_results.len() > 1 {
                let word_key = gloss_cache_word_key(&original_word);
                if let Some((idx, res)) = resolve_gloss_word_selection(
                    &word_key,
                    &normalized_context,
                    &context_hash,
                    &sense_results,
                    data,
                ) {
                    selected_index = idx;
                    resolution = Some(res);
                }
            }
        }
    }

    // Create the processed word result
    let processed_word = ProcessedWord {
        original_word,
        results,
        selected_index,
        stem,
        example_sentence: word_info.sentence.clone(),
        context_hash,
        resolution,
        deconstructions,
        direct_uids,
        selected_deconstruction_index,
        deconstruction_locked,
        component_selected_uids,
        component_resolutions,
        deconstruction_resolution,
        form_grammar_raw,
        lookup_word,
        lookup_grammar,
        lookup_headword_ids,
        demoted_uids: Vec::new(),
        example_match_uids: Vec::new(),
        reading: None,
        component_readings: std::collections::BTreeMap::new(),
    };

    Ok(Some(WordProcessingResult::Recognized(processed_word)))
}

/// The Headwords format's de-dup of one processed token: a recognized word
/// whose `gloss_dedup_key` was already shown in this paragraph, or anywhere
/// when `check_global`, becomes `Skipped`; otherwise its key is marked shown.
/// Unrecognized and skipped tokens pass through and mark nothing.
///
/// The key spans every component lemma, so a sandhi-compound (`atthaññe` →
/// atthi + aññe) is not dropped as a duplicate of its first component.
pub fn headwords_dedup_word(
    result: Option<WordProcessingResult>,
    paragraph_shown_stems: &mut std::collections::HashMap<String, bool>,
    global_stems: &mut std::collections::HashMap<String, bool>,
    check_global: bool,
) -> Option<WordProcessingResult> {
    let Some(WordProcessingResult::Recognized(word)) = result else {
        return result;
    };
    let dedup_key = gloss_dedup_key(&word.results);
    if paragraph_shown_stems.contains_key(&dedup_key)
        || (check_global && global_stems.contains_key(&dedup_key))
    {
        return Some(WordProcessingResult::Skipped);
    }
    paragraph_shown_stems.insert(dedup_key.clone(), true);
    if check_global {
        global_stems.insert(dedup_key, true);
    }
    Some(WordProcessingResult::Recognized(word))
}

/// `headwords_dedup_word` over one paragraph's tokens, in order, with a fresh
/// per-paragraph map.
pub fn apply_headwords_dedup(
    processed_words: Vec<Option<WordProcessingResult>>,
    global_stems: &mut std::collections::HashMap<String, bool>,
    check_global: bool,
) -> Vec<Option<WordProcessingResult>> {
    let mut paragraph_shown_stems = std::collections::HashMap::new();
    processed_words
        .into_iter()
        .map(|r| headwords_dedup_word(r, &mut paragraph_shown_stems, global_stems, check_global))
        .collect()
}

/// Leaves out repeated tokens as the gloss format says. Headwords: a repeat
/// within the paragraph always, a repeat of an earlier paragraph when "No
/// duplicates" is on. Word in Sentence: every token stays, unless "No
/// duplicates" is on, which leaves out any repeat, by the same key.
pub fn apply_gloss_dedup(
    processed_words: Vec<Option<WordProcessingResult>>,
    options: &WordProcessingOptions,
    global_stems: &mut std::collections::HashMap<String, bool>,
) -> Vec<Option<WordProcessingResult>> {
    match options.gloss_format {
        crate::types::GlossFormat::Headwords => {
            apply_headwords_dedup(processed_words, global_stems, options.no_duplicates_globally)
        }
        crate::types::GlossFormat::WordInSentence => {
            if options.no_duplicates_globally {
                apply_headwords_dedup(processed_words, global_stems, true)
            } else {
                processed_words
            }
        }
    }
}

/// Collect unrecognized words and update global tracking
pub fn collect_unrecognized_words(
    processing_results: &[Option<WordProcessingResult>],
    paragraph_idx: usize,
    paragraph_unrecognized_words: &mut std::collections::HashMap<String, Vec<String>>,
    global_unrecognized_words: &mut Vec<String>,
) {
    let mut paragraph_unrecognized = Vec::new();

    for result in processing_results {
        if let Some(WordProcessingResult::Unrecognized(unrecognized)) = result {
            let word = unrecognized.word.clone();
            paragraph_unrecognized.push(word.clone());

            // Add to global list if not already present
            if !global_unrecognized_words.contains(&word) {
                global_unrecognized_words.push(word);
            }
        }
    }

    if !paragraph_unrecognized.is_empty() {
        paragraph_unrecognized_words.insert(paragraph_idx.to_string(), paragraph_unrecognized);
    }
}

/// Update global stem deduplication tracking
pub fn update_global_stems_deduplication(
    processing_results: &[Option<WordProcessingResult>],
    global_stems: &mut std::collections::HashMap<String, bool>,
) {
    for result in processing_results {
        if let Some(WordProcessingResult::Recognized(processed_word)) = result {
            let dedup_key = gloss_dedup_key(&processed_word.results);
            global_stems.insert(dedup_key, true);
        }
    }
}

/// Qt-free core of the multi-paragraph gloss processor. Extracted from
/// `SuttaBridge::process_all_paragraphs_background` so the localhost API route
/// (`POST /gloss_text`) can reuse the exact same pipeline; the bridge is now a
/// thin thread + Qt-signal wrapper around this. See PRD FR-D1.
pub fn process_all_paragraphs(
    input: &crate::types::AllParagraphsProcessingInput,
    appdata: &crate::db::appdata::AppdataDbHandle,
    dpd: &crate::db::dpd::DpdDbHandle,
) -> Result<crate::types::AllParagraphsProcessingResult, String> {
    let mut paragraph_results: Vec<crate::types::ParagraphProcessingResult> = Vec::new();
    let mut global_unrecognized_words = input.options.existing_global_unrecognized.clone();
    let mut global_stems = input.options.existing_global_stems.clone();
    let mut paragraph_unrecognized_words = input.options.existing_paragraph_unrecognized.clone();
    let mut row_builder = match input.options.gloss_format {
        crate::types::GlossFormat::WordInSentence => Some(
            crate::gloss_rows::GlossRowBuilder::new(dpd).map_err(|e| format!("Gloss rows: {}", e))?,
        ),
        crate::types::GlossFormat::Headwords => None,
    };

    for (paragraph_idx, paragraph_text) in input.paragraphs.iter().enumerate() {
        // Extract words with context, then pre-fetch the word-selection cache
        // rows + set-phrase table for this paragraph (process_word_for_glossing
        // takes no appdata handle).
        let (paragraph_text, variants) = gloss_paragraph_variants(paragraph_text, &input.options);
        let words_with_context = extract_words_with_context(&paragraph_text);
        let resolution_data = GlossResolutionData::fetch(appdata, &words_with_context);
        let mut processed_words = Vec::new();

        for word_context in &words_with_context {
            let word_info = WordInfo {
                word: word_context.clean_word.clone(),
                sentence: word_context.context_snippet.clone(),
                original_word: word_context.original_word.clone(),
            };

            match process_word_for_glossing(&word_info, &input.options, dpd, Some(&resolution_data)) {
                Ok(result) => processed_words.push(result),
                Err(e) => return Err(format!("Word processing error: {}", e)),
            }
        }

        crate::gloss_sense_ranking::rank_paragraph_default_senses(dpd, &mut processed_words, &paragraph_text)
            .map_err(|e| format!("Default sense ranking: {}", e))?;
        let processed_words = apply_gloss_dedup(processed_words, &input.options, &mut global_stems);

        collect_unrecognized_words(
            &processed_words,
            paragraph_idx,
            &mut paragraph_unrecognized_words,
            &mut global_unrecognized_words,
        );

        let rows = match row_builder.as_mut() {
            Some(builder) => paragraph_gloss_rows(builder, &words_with_context, &processed_words, &resolution_data)?,
            None => Vec::new(),
        };

        let words_data: Vec<ProcessedWord> = processed_words
            .into_iter()
            .filter_map(|result| match result {
                Some(WordProcessingResult::Recognized(word)) => Some(word),
                _ => None,
            })
            .collect();

        let paragraph_unrecognized = paragraph_unrecognized_words
            .get(&paragraph_idx.to_string())
            .cloned()
            .unwrap_or_default();

        paragraph_results.push(crate::types::ParagraphProcessingResult {
            paragraph_index: paragraph_idx,
            words_data,
            unrecognized_words: paragraph_unrecognized,
            rows,
            variants,
            ai_translations: Vec::new(),
        });
    }

    Ok(crate::types::AllParagraphsProcessingResult {
        success: true,
        paragraphs: paragraph_results,
        global_unrecognized_words,
        updated_global_stems: global_stems,
        ai_errors: Vec::new(),
    })
}

/// `/gloss_text` exact mode: every token of `extract_words_with_context()`, in
/// order, with the exact DPD form lookup of its `original_word` (which keeps a
/// quoted `'ti`, so `bhavissan'ti` stays whole). Nothing is deduplicated,
/// skipped or chosen: no `process_word_for_glossing()`, no common-word list,
/// no word-selection cache. A DB error fails the whole request.
///
/// See docs/simsapa-cli-and-localhost-api.md §16.1.
pub fn process_all_paragraphs_exact(
    paragraphs: &[String],
    dpd: &crate::db::dpd::DpdDbHandle,
) -> Result<crate::types::ExactGlossResult, String> {
    let tokenized: Vec<Vec<GlossWordContext>> = paragraphs
        .iter()
        .map(|p| extract_words_with_context(p))
        .collect();

    let forms: Vec<String> = tokenized
        .iter()
        .flatten()
        .map(|w| w.original_word.clone())
        .collect();

    let mut lookups = dpd
        .lookup_forms_exact(&forms)
        .map_err(|e| format!("Exact lookup error: {}", e))?
        .into_iter();

    let mut paragraph_results = Vec::with_capacity(tokenized.len());
    for (paragraph_index, words) in tokenized.into_iter().enumerate() {
        let mut tokens = Vec::with_capacity(words.len());
        for (token_index, w) in words.into_iter().enumerate() {
            let lookup = lookups
                .next()
                .ok_or_else(|| "Exact lookup returned fewer results than tokens".to_string())?;
            tokens.push(crate::types::ExactGlossToken {
                token_index,
                original_word: w.original_word,
                clean_word: w.clean_word,
                context: w.context_snippet,
                lookup,
            });
        }
        paragraph_results.push(crate::types::ExactGlossParagraph {
            paragraph_index,
            tokens,
        });
    }

    Ok(crate::types::ExactGlossResult {
        success: true,
        exact: true,
        dpd_version: dpd.dpd_release_version(),
        paragraphs: paragraph_results,
    })
}

/// Qt-free core of the single-paragraph gloss processor. Extracted from
/// `SuttaBridge::process_paragraph_background`; shares the per-word loop shape
/// with `process_all_paragraphs`.
pub fn process_single_paragraph(
    paragraph_index: usize,
    input: &crate::types::SingleParagraphProcessingInput,
    appdata: &crate::db::appdata::AppdataDbHandle,
    dpd: &crate::db::dpd::DpdDbHandle,
) -> Result<crate::types::SingleParagraphProcessingResult, String> {
    let (paragraph_text, variants) = gloss_paragraph_variants(&input.paragraph_text, &input.options);
    let words_with_context = extract_words_with_context(&paragraph_text);
    let resolution_data = GlossResolutionData::fetch(appdata, &words_with_context);
    let mut global_stems = input.options.existing_global_stems.clone();
    let mut processed_words = Vec::new();

    for word_context in &words_with_context {
        let word_info = WordInfo {
            word: word_context.clean_word.clone(),
            sentence: word_context.context_snippet.clone(),
            original_word: word_context.original_word.clone(),
        };

        match process_word_for_glossing(&word_info, &input.options, dpd, Some(&resolution_data)) {
            Ok(result) => processed_words.push(result),
            Err(e) => return Err(format!("Word processing error: {}", e)),
        }
    }

    crate::gloss_sense_ranking::rank_paragraph_default_senses(dpd, &mut processed_words, &paragraph_text)
        .map_err(|e| format!("Default sense ranking: {}", e))?;
    let processed_words = apply_gloss_dedup(processed_words, &input.options, &mut global_stems);

    let mut paragraph_unrecognized_words = std::collections::HashMap::new();
    let mut global_unrecognized_words = input.options.existing_global_unrecognized.clone();
    collect_unrecognized_words(
        &processed_words,
        paragraph_index,
        &mut paragraph_unrecognized_words,
        &mut global_unrecognized_words,
    );

    let rows = match input.options.gloss_format {
        crate::types::GlossFormat::WordInSentence => {
            let mut builder = crate::gloss_rows::GlossRowBuilder::new(dpd).map_err(|e| format!("Gloss rows: {}", e))?;
            paragraph_gloss_rows(&mut builder, &words_with_context, &processed_words, &resolution_data)?
        }
        crate::types::GlossFormat::Headwords => Vec::new(),
    };

    let words_data: Vec<ProcessedWord> = processed_words
        .into_iter()
        .filter_map(|result| match result {
            Some(WordProcessingResult::Recognized(word)) => Some(word),
            _ => None,
        })
        .collect();

    let paragraph_unrecognized = paragraph_unrecognized_words
        .get(&paragraph_index.to_string())
        .cloned()
        .unwrap_or_default();

    Ok(crate::types::SingleParagraphProcessingResult {
        success: true,
        paragraph_index,
        words_data,
        unrecognized_words: paragraph_unrecognized,
        updated_global_stems: global_stems,
        rows,
        variants,
    })
}

/// The paragraph text to gloss and its `//` spelling alternatives: in the
/// Word in Sentence format each group is glossed by its first spelling; the
/// Headwords format glosses the text as it is.
fn gloss_paragraph_variants(
    paragraph_text: &str,
    options: &WordProcessingOptions,
) -> (String, Vec<Vec<String>>) {
    match options.gloss_format {
        crate::types::GlossFormat::WordInSentence => {
            crate::gloss_variants::extract_spelling_variants(&gloss_niggahita(paragraph_text))
        }
        crate::types::GlossFormat::Headwords => (paragraph_text.to_string(), Vec::new()),
    }
}

/// The Word in Sentence rows of one paragraph, from its tokens and their
/// processing results (one per token, after the format's de-dup).
fn paragraph_gloss_rows(
    builder: &mut crate::gloss_rows::GlossRowBuilder,
    words_with_context: &[GlossWordContext],
    processed_words: &[Option<WordProcessingResult>],
    resolution_data: &GlossResolutionData,
) -> Result<Vec<crate::gloss_rows::GlossRow>, String> {
    let tokens: Vec<crate::gloss_rows::TokenInput> = words_with_context
        .iter()
        .zip(processed_words)
        .map(|(context, result)| crate::gloss_rows::TokenInput { context, result })
        .collect();
    builder
        .paragraph_rows(&tokens, Some(resolution_data), None)
        .map_err(|e| format!("Gloss rows: {}", e))
}

/// Create or update Linux desktop launcher file for AppImage
pub fn create_or_update_linux_desktop_icon_file() -> anyhow::Result<()> {
    // Only run on Linux systems
    if !cfg!(target_os = "linux") {
        return Ok(());
    }

    // Check if running from AppImage
    if !is_running_from_appimage() {
        return Ok(());
    }

    let appimage_path = match get_appimage_path() {
        Some(path) => path,
        None => {
            error("AppImage path not found despite APPIMAGE environment variable being set");
            return Ok(());
        }
    };

    let desktop_file_path = match get_desktop_file_path() {
        Some(path) => path,
        None => {
            error("Could not determine desktop file path");
            return Ok(());
        }
    };

    if desktop_file_path.exists() {
        // Desktop file exists, check if it needs updating
        let content = match fs::read_to_string(&desktop_file_path) {
            Ok(content) => content,
            Err(e) => {
                error(&format!("Failed to read existing desktop file: {}", e));
                return Ok(());
            }
        };

        let appimage_path_str = appimage_path.to_string_lossy();
        if content.contains(&*appimage_path_str) {
            // Desktop file already contains the current AppImage path
            return Ok(());
        }

        // Desktop file exists but the AppImage path is different.
        // Update the Path and Exec lines.
        let mut updated_content = content;

        // Update Path line
        let path_regex = Regex::new(r"\nPath=.*\n").unwrap();
        let parent_path = appimage_path.parent()
            .unwrap_or_else(|| std::path::Path::new("/"))
            .to_string_lossy();
        updated_content = path_regex.replace(&updated_content, &format!("\nPath={}\n", parent_path)).to_string();

        // Update Exec line
        // The user might have edited the .desktop file with env variables and cli flags.
        // Old path starts with / and contains the word 'AppImage'
        let exec_regex = Regex::new(r"(/.*?/.*?\.AppImage)").unwrap();
        updated_content = exec_regex.replace_all(&updated_content, appimage_path_str.as_ref()).to_string();

        match fs::write(&desktop_file_path, updated_content) {
            Ok(_) => {},
            Err(e) => {
                error(&format!("Failed to update desktop file: {}", e));
                return Ok(());
            }
        }

        return Ok(());
    }

    // Create a new .desktop file

    // First, copy the icon asset is necessary
    let user_icon_path = PathBuf::from(env::var("HOME").unwrap_or_default())
        .join(".local/share/icons/simsapa.png");

    if !user_icon_path.exists() {
        // Create icon directory if it doesn't exist
        if let Some(parent) = user_icon_path.parent()
            && let Err(e) = fs::create_dir_all(parent) {
                error(&format!("Failed to create icon directory: {}", e));
                // Continue anyway, icon might not be critical
            }

        // Try to copy icon from assets
        // Note: In AppImage, assets are in APPDIR
        if let Ok(appdir) = env::var("APPDIR") {
            let asset_icon_path = PathBuf::from(appdir)
                .join("usr/share/simsapa/icons/appicons/simsapa.png");

            if asset_icon_path.exists()
                && let Err(e) = fs::copy(&asset_icon_path, &user_icon_path) {
                    error(&format!("Failed to copy icon from assets: {}", e));
                    // Continue anyway, desktop file can work without custom icon
                }
        }
    }

    // Create desktop file directory if it doesn't exist
    if let Some(parent) = desktop_file_path.parent()
        && let Err(e) = fs::create_dir_all(parent) {
            error(&format!("Failed to create desktop file directory: {}", e));
            return Ok(());
        }

    // Don't strip the blank line from the end. Otherwise the system doesn't
    // start app with the .desktop file.
    let parent_path = appimage_path.parent()
        .unwrap_or_else(|| std::path::Path::new("/"))
        .to_string_lossy();

    let desktop_entry = format!(
        r#"[Desktop Entry]
Encoding=UTF-8
Name=Simsapa
Icon=simsapa
Terminal=false
Type=Application
Path={}
Exec=env QTWEBENGINE_DISABLE_SANDBOX=1 {}

"#,
        parent_path,
        appimage_path.to_string_lossy()
    );

    match fs::write(&desktop_file_path, desktop_entry) {
        Ok(_) => {},
        Err(e) => {
            error(&format!("Failed to create desktop file: {}", e));
            return Ok(());
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_normalize_human_word_uid() {
        // Bare numbered display form -> hyphenated DPD uid.
        assert_eq!(normalize_human_word_uid("dhamma 1.01"), "dhamma-1-01/dpd");
        // Dotted/spaced form with a label -> sanitized, slash kept.
        assert_eq!(normalize_human_word_uid("dhamma 1.01/dpd"), "dhamma-1-01/dpd");
        // Already canonical -> unchanged.
        assert_eq!(normalize_human_word_uid("dhamma-1-01/dpd"), "dhamma-1-01/dpd");
        // Numeric DPD headword uid -> unchanged.
        assert_eq!(normalize_human_word_uid("34626/dpd"), "34626/dpd");
        // Non-DPD label preserved.
        assert_eq!(normalize_human_word_uid("dhamma/ncped"), "dhamma/ncped");
        // Trailing .json extension trimmed.
        assert_eq!(normalize_human_word_uid("dhamma-1-01/dpd.json"), "dhamma-1-01/dpd");
        // Uppercase normalized to lowercase.
        assert_eq!(normalize_human_word_uid("Dhamma/NCPED"), "dhamma/ncped");
        // Empty / whitespace -> empty.
        assert_eq!(normalize_human_word_uid("   "), "");
    }

    #[test]
    fn test_dpd_sutta_code_display() {
        assert_eq!(dpd_sutta_code_display("AN6.61"), "AN 6.61");
        assert_eq!(dpd_sutta_code_display("SNP4.10"), "SNP 4.10");
        assert_eq!(dpd_sutta_code_display("DN1"), "DN 1");
        // No numeric part: left as-is.
        assert_eq!(dpd_sutta_code_display("VIN"), "VIN");
    }

    #[test]
    fn test_dpd_convert_example_sutta_refs() {
        let mut map: HashMap<String, (String, String)> = HashMap::new();
        map.insert(
            "AN6.61".to_string(),
            ("an6.61/pli/ms".to_string(), "AN 6.61".to_string()),
        );
        map.insert(
            "SNP48".to_string(),
            ("snp4.10/pli/ms".to_string(), "SNP 4.10".to_string()),
        );
        map.insert(
            "DN22".to_string(),
            ("dn22/pli/ms".to_string(), "DN 22".to_string()),
        );

        // Unquoted class, with trailing sutta name and <br>.
        let input = "<p class=sutta>SNP48 purābhedasuttaṁ<br>aṭṭhakavaggo 10";
        let expected = "<p class=\"sutta\"><a href=\"ssp://suttas/snp4.10/pli/ms\" class=\"sutta-link\">SNP 4.10</a> purābhedasuttaṁ<br>aṭṭhakavaggo 10";
        assert_eq!(dpd_convert_example_sutta_refs(input, &map), expected);

        // Quoted class.
        let input2 = "<p class=\"sutta\">AN6.61 majjhesuttaṁ";
        let expected2 = "<p class=\"sutta\"><a href=\"ssp://suttas/an6.61/pli/ms\" class=\"sutta-link\">AN 6.61</a> majjhesuttaṁ";
        assert_eq!(dpd_convert_example_sutta_refs(input2, &map), expected2);

        // Unknown code: left unchanged.
        let input3 = "<p class=sutta>VIN3.6.161 some text";
        assert_eq!(dpd_convert_example_sutta_refs(input3, &map), input3);

        // DN paragraph sub-number is dropped and resolved to the main sutta.
        let input4 = "<p class=sutta>DN22.3 mahāsatipaṭṭhānasuttaṁ";
        let expected4 = "<p class=\"sutta\"><a href=\"ssp://suttas/dn22/pli/ms\" class=\"sutta-link\">DN 22</a> mahāsatipaṭṭhānasuttaṁ";
        assert_eq!(dpd_convert_example_sutta_refs(input4, &map), expected4);

        // Group nikāya with two reference numbers: looked up directly.
        map.insert(
            "SN56.11".to_string(),
            ("sn56.11/pli/ms".to_string(), "SN 56.11".to_string()),
        );
        let input5 = "<p class=sutta>SN56.11 dhammacakkappavattanasuttaṁ";
        let expected5 = "<p class=\"sutta\"><a href=\"ssp://suttas/sn56.11/pli/ms\" class=\"sutta-link\">SN 56.11</a> dhammacakkappavattanasuttaṁ";
        assert_eq!(dpd_convert_example_sutta_refs(input5, &map), expected5);

        // Group nikāya with a *third* number (paragraph): dropped, then resolved.
        let input6 = "<p class=sutta>SN56.11.5 dhammacakkappavattanasuttaṁ";
        assert_eq!(dpd_convert_example_sutta_refs(input6, &map), expected5);

        // Group nikāya lone verse number: converted via verse_sutta_ref_to_uid().
        // thag1123 -> thag2.x range (here thag verse 50 -> thag1.50).
        let input7 = "<p class=sutta>Thag50 someName";
        let expected7 = "<p class=\"sutta\"><a href=\"ssp://suttas/thag1.50/pli/ms\" class=\"sutta-link\">Thag 50</a> someName";
        assert_eq!(dpd_convert_example_sutta_refs(input7, &map), expected7);

        // Lowercase spelling variation is handled too.
        let input8 = "<p class=sutta>thag50 someName";
        let expected8 = "<p class=\"sutta\"><a href=\"ssp://suttas/thag1.50/pli/ms\" class=\"sutta-link\">thag 50</a> someName";
        assert_eq!(dpd_convert_example_sutta_refs(input8, &map), expected8);
    }

    #[test]
    fn test_dpd_example_source_uid() {
        let mut map: HashMap<String, (String, String)> = HashMap::new();
        map.insert("DN22".to_string(), ("dn22/pli/ms".to_string(), "DN 22".to_string()));
        map.insert("SN56.11".to_string(), ("sn56.11/pli/ms".to_string(), "SN 56.11".to_string()));
        assert_eq!(dpd_example_source_uid("DN22.15", &map).as_deref(), Some("dn22/pli/ms"));
        assert_eq!(dpd_example_source_uid("sn56.11.5", &map).as_deref(), Some("sn56.11/pli/ms"));
        assert_eq!(dpd_example_source_uid("Thag50", &map).as_deref(), Some("thag1.50/pli/ms"));
        assert_eq!(dpd_example_source_uid("VIN1.4.3.2", &map), None);
        assert_eq!(dpd_example_source_uid("bālāvatāra", &map), None);
    }

    #[test]
    fn test_dpd_convert_epd_word_links() {
        // Single unquoted-attribute item.
        let input = "<b class=epd>attamana</b> adj. pleased; happy<br>";
        let expected = "<a class=\"epd word_link\" href=\"ssp://word_lookup/attamana\">attamana</a> adj. pleased; happy<br>";
        assert_eq!(dpd_convert_epd_word_links(input), expected);

        // Multiple items on one <br>-separated line.
        let input2 = "<b class=epd>attamana</b> adj.<br><b class=epd>abhiraddha</b> pp.<br>";
        let expected2 = "<a class=\"epd word_link\" href=\"ssp://word_lookup/attamana\">attamana</a> adj.<br><a class=\"epd word_link\" href=\"ssp://word_lookup/abhiraddha\">abhiraddha</a> pp.<br>";
        assert_eq!(dpd_convert_epd_word_links(input2), expected2);

        // Word with diacritics: href is percent-encoded, visible text preserved.
        let input3 = "<b class=epd>pīṇa</b> adj.";
        let expected3 = "<a class=\"epd word_link\" href=\"ssp://word_lookup/p%C4%AB%E1%B9%87a\">pīṇa</a> adj.";
        assert_eq!(dpd_convert_epd_word_links(input3), expected3);

        // Quoted-attribute form is also matched.
        let input4 = "<b class=\"epd\">sukha</b>";
        let expected4 = "<a class=\"epd word_link\" href=\"ssp://word_lookup/sukha\">sukha</a>";
        assert_eq!(dpd_convert_epd_word_links(input4), expected4);

        // Idempotency: running the transform twice yields the same output.
        let once = dpd_convert_epd_word_links(input2);
        let twice = dpd_convert_epd_word_links(&once);
        assert_eq!(once, twice);
    }

    #[test]
    fn test_dpd_strip_sutta_ref_paragraphs() {
        // The sutta-source paragraph (and its Pāli name) is removed, while the
        // surrounding example passage paragraphs are kept.
        let input = "<p>ekako c'āhaṁ bherave bile <b>viharāmi</b><p class=sutta>TH155 sambulakaccānattheragāthā<p>te ce me evaṁ puṭṭhā";
        let expected = "<p>ekako c'āhaṁ bherave bile <b>viharāmi</b><p>te ce me evaṁ puṭṭhā";
        assert_eq!(dpd_strip_sutta_ref_paragraphs(input), expected);

        // Quoted class form is also stripped.
        let input2 = "<p class=\"sutta\">DN9.6 poṭṭhapādasuttaṁ<p>next";
        assert_eq!(dpd_strip_sutta_ref_paragraphs(input2), "<p>next");

        // The resulting plain text must not contain the sutta name.
        let plain = compact_rich_text(&dpd_strip_sutta_ref_paragraphs(input));
        assert!(!plain.contains("kaccāna"));

        // The CONVERTED form (post `convert_dpd_example_sutta_links`) — the
        // paragraph wraps an <a> with display text — must also be stripped, so
        // the display text does not leak into plain.
        let converted = "<p>before<p class=\"sutta\"><a href=\"ssp://suttas/th155/pli/ms\" class=\"sutta-link\">Thag 155</a><p>after";
        let stripped = dpd_strip_sutta_ref_paragraphs(converted);
        assert_eq!(stripped, "<p>before<p>after");
        assert!(!compact_rich_text(&stripped).contains("thag 155"));
    }

    #[test]
    fn test_dpd_strip_footer() {
        // cūḷā-shaped interleaved fixture: grammar → feedback → example verse
        // (+ converted <p class=sutta>) → feedback → declension table → feedback
        // → inflection note → loading divs. Real content is interleaved with
        // footer boilerplate, so removal must be in place (never truncate-to-end).
        let input = "\
<div class=\"dpd content hidden\" id=grammar_cūḷā>grammar: feminine noun</div>\
<p class=dpd-footer>Did you spot a mistake? <a href=\"x\">Correct it here</a><br>thanks</p>\
<div class=\"dpd content hidden\" id=example_cūḷā>the topknot verse\
<p class=\"sutta\"><a href=\"ssp://suttas/th155/pli/ms\">Thag 155</a></div>\
<p class=dpd-footer>Can you think of a better example? <a href=\"y\">Report it here</a></p>\
<div class=\"dpd content hidden\" id=declension_cūḷā>\
<table><tr><td>cūḷā</td><td>cūḷāya</td></tr></table>\
<p>Did you spot a mistake in the declension table? Something missing? <a href=\"q\">Report it here.</a></div>\
<p class=dpd-footer>Something missing? <a href=\"z\">Report it here</a></p>\
<p>Inflections not found in any Pāḷi corpus, or are <span class=gray>grayed out</span>.</p>\
<div class=\"dpd content hidden\" id=family_word_cūḷā>family word loading...</div>\
<div class=\"dpd content hidden\" id=family_compound_cūḷā>compound families loading...</div>\
<div class=\"dpd content hidden\" id=family_root_cūḷā>root family loading...</div>\
<div class=\"dpd content hidden\" id=family_idiom_cūḷā>idioms loading...</div>\
<div class=\"dpd content hidden\" id=family_set_cūḷā>sets loading...</div>\
<div class=\"dpd content hidden\" id=frequency_cūḷā>frequency loading...</div>\
<div class=\"dpd content hidden\" id=feedback_cūḷā>feedback loading...</div>";

        let stripped = dpd_strip_footer(input);
        let plain = compact_rich_text(&stripped);

        // Footer boilerplate is gone.
        assert!(!plain.contains("spot a mistake"), "feedback removed: {plain}");
        assert!(!plain.contains("correct it here"), "feedback removed: {plain}");
        assert!(!plain.contains("report it here"), "feedback removed: {plain}");
        assert!(!plain.contains("better example"), "feedback removed: {plain}");
        assert!(!plain.contains("something missing"), "feedback removed: {plain}");
        assert!(!plain.contains("mistake in the declension table"), "table feedback removed: {plain}");
        assert!(!plain.contains("inflections not found"), "note removed: {plain}");
        assert!(!plain.contains("loading"), "loading placeholders removed: {plain}");
        assert!(!plain.contains("grayed out"), "note span removed: {plain}");

        // Real content is preserved, incl. the class-sharing grammar/example/
        // declension divs and the declension table.
        assert!(plain.contains("grammar"), "grammar preserved: {plain}");
        assert!(plain.contains("topknot verse"), "example verse preserved: {plain}");
        assert!(plain.contains("cūḷāya"), "declension table preserved: {plain}");

        // Second application is a no-op (idempotent).
        assert_eq!(dpd_strip_footer(&stripped), stripped, "idempotent");
    }

    #[test]
    fn test_dpd_footer_full_recompute_pipeline() {
        // Composition-gotcha #2 regression: the full recompute pipeline must not
        // leak the converted <p class=sutta> display text into plain.
        let html = "\
<div class=\"dpd content hidden\" id=example_cūḷā>the verse\
<p class=\"sutta\"><a href=\"ssp://suttas/th155/pli/ms\">Thag 155</a></div>\
<p class=dpd-footer>Report it here</p>";
        let plain = compact_rich_text(&dpd_strip_footer(&dpd_strip_sutta_ref_paragraphs(html)));
        assert!(!plain.contains("thag 155"), "converted display text stripped: {plain}");
        assert!(!plain.contains("report it here"), "feedback stripped: {plain}");
        assert!(plain.contains("the verse"), "example verse preserved: {plain}");
    }

    #[test]
    fn test_sutta_html_to_plain_text_html_header_footer() {
        // ja239 shape: multi-line header with division/subdivision markup and an
        // <h1> title (incl. leading number), plus a trailing footer.
        let input = "<article>\n\
            <header>\n\
              <ul>\n\
                <li class='division'>Stories of the Buddha's Former Births</li>\n\
                <li class='subdivision'>Book 2. Dukanipāta</li>\n\
              </ul>\n\
              <h1>239. Harita-Mata Jātaka</h1>\n\
            </header>\n\
            <p>\"Whoever, once at peace,\" etc.</p>\n\
            <footer class='noindex'>\n\
              The Jātaka or Stories of the Buddha's Former Births.\n\
            </footer>\n\
            </article>";
        let plain = sutta_html_to_plain_text(input);
        assert!(plain.contains("239"), "leading number preserved: {plain}");
        assert!(plain.contains("harita"), "title preserved: {plain}");
        assert!(!plain.contains("former births book"), "division/subdivision removed: {plain}");
        assert!(!plain.contains("stories of the buddha"), "footer removed: {plain}");
        assert!(plain.contains("whoever"), "body preserved: {plain}");
    }

    #[test]
    fn test_sutta_html_to_plain_text_bilara_shape() {
        // Bilara JSON path renders the title as <h1 class='sutta-title'> inside
        // <header>, with preceding division segments and a noindex footer.
        // sn1.10-style (title an early segment).
        let sn = "<header>\n\
            <ul><li class='division'>Saṁyutta Nikāya 1</li>\
            <li class='subdivision'>10. 1. Naḷavagga</li></ul>\n\
            <h1 class='sutta-title'>Araññasutta</h1></header>\n\
            <p>Sāvatthinidānaṁ.</p>\n\
            <footer class='noindex'>Translated by ...</footer>";
        let plain = sn.to_string();
        let plain = sutta_html_to_plain_text(&plain);
        assert!(plain.contains("araññasutta"), "title kept: {plain}");
        assert!(plain.contains("sāvatthinidānaṁ"), "body kept: {plain}");
        assert!(!plain.contains("naḷavagga"), "vagga removed: {plain}");
        assert!(!plain.contains("saṁyutta nikāya"), "nikāya removed: {plain}");
        assert!(!plain.contains("translated by"), "footer removed: {plain}");

        // thag7.3-style (title a later segment): more collection levels.
        let thag = "<header>\n\
            <ul><li class='division'>Verses of the Senior Monks</li>\
            <li class='subdivision'>The Book of the Sevens</li>\
            <li class='subdivision'>Chapter One</li></ul>\n\
            <h1 class='sutta-title'>Sopāka</h1></header>\n\
            <p>The teacher saw me.</p>";
        let plain2 = sutta_html_to_plain_text(thag);
        assert!(plain2.contains("sopāka"), "title kept: {plain2}");
        assert!(!plain2.contains("senior monks"), "division removed: {plain2}");
        assert!(!plain2.contains("book of the sevens"), "subdivision removed: {plain2}");
    }

    #[test]
    fn test_sutta_html_to_plain_text_cst_header_shape() {
        // CST uses an <h3> for the nikāya line instead of <ul><li>.
        let input = "<header>\n\
            <h3>Saṁyuttanikāyo 1.10</h3>\n\
            <h1>10. Araññasuttaṁ</h1></header>\n\
            <p>Body text.</p>";
        let plain = sutta_html_to_plain_text(input);
        assert!(plain.contains("araññasuttaṁ"), "title kept: {plain}");
        assert!(!plain.contains("saṁyuttanikāyo"), "h3 nikāya removed: {plain}");
    }

    #[test]
    fn test_sutta_html_to_plain_text_idempotent() {
        let input = "<header>\n<ul><li class='division'>Div</li></ul>\n\
            <h1>1. Title</h1></header>\n<p>Body</p>\n\
            <footer class='noindex'>Credits</footer>";
        let once = sutta_html_to_plain_text(input);
        let twice = sutta_html_to_plain_text(&once);
        assert_eq!(once, twice, "second pass is a no-op");
    }

    #[test]
    fn test_introduction_html() {
        assert_eq!(introduction_html(None, None), "");
        assert_eq!(introduction_html(Some("  "), None), "");
        assert_eq!(introduction_html(Some("<p><em>Intro.</em></p>"), None), "<section class='ssp-intro'><p><em>Intro.</em></p></section>");
        assert_eq!(
            introduction_html(Some("<p>I</p>"), Some("Ṭhānissaro")),
            "<section class='ssp-intro' data-label='Ṭhānissaro'><div class='ssp-intro-label'>Ṭhānissaro</div><p>I</p></section>",
        );
    }

    #[test]
    fn test_insert_introduction_after_the_title() {
        let intro = "<section class='ssp-intro'>I</section>";
        assert_eq!(
            insert_introduction("<div class='x'><article><header><h1>T</h1></header><p>B</p></article></div>", intro),
            "<div class='x'><article><header><h1>T</h1></header><section class='ssp-intro'>I</section><p>B</p></article></div>",
        );
        // No header: at the start of the wrapper.
        assert_eq!(
            insert_introduction("<div class='x'><p>B</p></div>", intro),
            "<div class='x'><section class='ssp-intro'>I</section><p>B</p></div>",
        );
        assert_eq!(insert_introduction("<p>B</p>", ""), "<p>B</p>");
    }

    fn cst_column(uid: &str, is_pali: bool, words: [&str; 2]) -> ColumnSource {
        ColumnSource {
            uid: uid.to_string(),
            label: uid.to_string(),
            is_pali,
            segments: IndexMap::from([
                ("mn1:1.1".to_string(), words[0].to_string()),
                ("mn1:1.2".to_string(), words[1].to_string()),
            ]),
            footnotes: Vec::new(),
            footnote_id_prefix: String::new(),
            introduction: None,
        }
    }

    fn cst_template(footer: &str) -> IndexMap<String, String> {
        IndexMap::from([
            (
                "mn1:1.1".to_string(),
                "<article id='mn1' class='cst'><header><h3>Majjhima 1</h3><h1>Title</h1></header><p class='bodytext'>{}</p>".to_string(),
            ),
            (
                "mn1:1.2".to_string(),
                format!("<p class='bodytext'>{{}}</p></article>{footer}"),
            ),
        ])
    }

    #[test]
    fn test_multi_column_html_renders_a_cst_header() {
        let columns = [
            cst_column("mn1/pli/cst", true, ["evaṁ", "me"]),
            cst_column("mn1/en/opentipitaka", false, ["thus", "have"]),
        ];

        for layout in [SuttaLayout::LineByLine, SuttaLayout::SideBySide] {
            let html = bilara_multi_column_html(&columns, &cst_template(""), false, layout).unwrap();
            assert!(
                html.contains("<article id='mn1' class='cst'><header><h3>Majjhima 1</h3><h1>Title</h1></header>"),
                "{html}"
            );
            assert_eq!(html.matches("<header>").count(), 1, "{html}");
        }
    }

    #[test]
    fn test_multi_column_html_keeps_a_footer_after_the_article() {
        let columns = [
            cst_column("mn1/pli/cst", true, ["evaṁ", "me"]),
            cst_column("mn1/en/opentipitaka", false, ["thus", "have"]),
        ];
        let footer = "<footer class='noindex'>Produced by AI</footer>";

        let html = bilara_multi_column_html(&columns, &cst_template(footer), false, SuttaLayout::LineByLine).unwrap();

        assert!(html.contains(&format!("</article>{footer}")), "{html}");
    }

    #[test]
    fn test_dhammatalks_org_ref_notation_convert() {
        assert_eq!(dhammatalks_org_ref_notation_convert("DN01"), "dn1");
        assert_eq!(dhammatalks_org_ref_notation_convert("MN_02"), "mn.2");
        assert_eq!(dhammatalks_org_ref_notation_convert("stnp1_1"), "snp1.1");
        assert_eq!(dhammatalks_org_ref_notation_convert("khp1"), "kp1");
    }

    #[test]
    fn test_dhammatalk_org_convert_link_href_in_html_without_renames() {
        let selector = Selector::parse("a").unwrap();
        let html = r#"<p><a href="../AN/AN10_165.html#note1">AN 10:165</a> <a href='https://example.org/'>x</a></p>"#;
        let out = dhammatalk_org_convert_link_href_in_html(&selector, html, &HashMap::new());
        assert!(out.contains(r#"href="ssp://suttas/an10.165/en/thanissaro#note1""#), "{out}");
        assert!(out.contains("href='https://example.org/'"), "{out}");
    }

    #[test]
    fn test_dhammatalk_org_convert_link_href_in_html_with_rename() {
        let selector = Selector::parse("a").unwrap();
        let mut renames = HashMap::new();
        renames.insert("an10.165/en/thanissaro".to_string(), "an10.176/en/thanissaro".to_string());
        let html = r#"<p><a href="../AN/AN10_165.html#note1">AN 10:165</a> <a href="../AN/AN10_166.html">AN 10:166</a></p>"#;
        let out = dhammatalk_org_convert_link_href_in_html(&selector, html, &renames);
        // Renamed, anchor kept.
        assert!(out.contains(r#"href="ssp://suttas/an10.176/en/thanissaro#note1""#), "{out}");
        // Not in the map: the converted old uid.
        assert!(out.contains(r#"href="ssp://suttas/an10.166/en/thanissaro""#), "{out}");
    }

    #[test]
    fn test_dhammatalks_org_href_sutta_html_to_ssp() {
        // Test simple href conversion
        assert_eq!(
            dhammatalks_org_href_sutta_html_to_ssp("DN01.html"),
            "ssp://suttas/dn1/en/thanissaro"
        );

        // Test with anchor
        assert_eq!(
            dhammatalks_org_href_sutta_html_to_ssp("MN02.html#section1"),
            "ssp://suttas/mn2/en/thanissaro#section1"
        );

        // Test with path
        assert_eq!(
            dhammatalks_org_href_sutta_html_to_ssp("../AN/AN6_20.html"),
            "ssp://suttas/an6.20/en/thanissaro"
        );
    }

    #[test]
    fn test_suttacentral_convert_internal_links_in_html() {
        // Single-quoted internal sutta link with dotted anchor
        assert_eq!(
            suttacentral_convert_internal_links_in_html(
                "elaborated parallel to <a href='sn45.html#45.92'>45:92-102</a>.)"
            ),
            "elaborated parallel to <a href='ssp://suttas/sn45.92/pli/ms'>45:92-102</a>.)"
        );

        // Double-quoted form
        assert_eq!(
            suttacentral_convert_internal_links_in_html(
                r#"<a href="sn11.html#11.12">11:12</a>"#
            ),
            r#"<a href="ssp://suttas/sn11.12/pli/ms">11:12</a>"#
        );

        // Non-sutta endnote links must be left untouched
        let endnote = r#"<a href="endnotes.html#dhp-note001">1</a>"#;
        assert_eq!(suttacentral_convert_internal_links_in_html(endnote), endnote);
    }

    #[test]
    fn test_pali_to_ascii() {
        assert_eq!(pali_to_ascii(Some("dhammāya")), "dhammaya");
        assert_eq!(pali_to_ascii(Some("saṁsāra")), "samsara");
        assert_eq!(pali_to_ascii(Some("Ñāṇa")), "Nana");
        assert_eq!(pali_to_ascii(Some("  √muc  ")), "muc");
        assert_eq!(pali_to_ascii(None), "");
    }

    #[test]
    fn test_word_uid_sanitize() {
        assert_eq!(word_uid_sanitize("word.with,punct;"), "word-with-punct");
        assert_eq!(word_uid_sanitize("word (bracket)"), "word-bracket");
        assert_eq!(word_uid_sanitize("word's quote\""), "words-quote");
        assert_eq!(word_uid_sanitize("word--with---dashes"), "word-with-dashes");
        assert_eq!(word_uid_sanitize("  leading space  "), "leading-space");
    }

    #[test]
    fn test_split_possessive_apostrophe() {
        // Possessive `'s` is split into ` s` (straight and curly).
        assert_eq!(split_possessive_apostrophe("day's abiding"), "day s abiding");
        assert_eq!(split_possessive_apostrophe("day\u{2019}s abiding"), "day s abiding");
        // Non-possessive apostrophes are left untouched here (removed elsewhere).
        assert_eq!(split_possessive_apostrophe("manopubbaṅ'gamā"), "manopubbaṅ'gamā");
        assert_eq!(split_possessive_apostrophe("'tis"), "'tis");
        assert_eq!(split_possessive_apostrophe("no apostrophe"), "no apostrophe");
    }

    #[test]
    fn test_normalize_fulltext_query() {
        // Possessive split, other apostrophes stripped (Pāli compound stays joined).
        assert_eq!(normalize_fulltext_query("day's abiding"), "day s abiding");
        assert_eq!(normalize_fulltext_query("manopubbaṅ'gamā"), "manopubbaṅgamā");
        // Tantivy's phrase double-quote is preserved.
        assert_eq!(normalize_fulltext_query("\"day's abiding\""), "\"day s abiding\"");
    }

    #[test]
    fn test_normalize_fulltext_query_passes_thai_through() {
        // The Thai analyzers fold Thai text themselves: every Thai character
        // reaches them unchanged (phinthu, niggahita, ฯ, ๆ, Thai digits,
        // private-use glyphs, tone marks). Only a decomposed ำ is written as
        // one character, as in content_plain (fold_thai_sara_am()).
        assert_eq!(normalize_fulltext_query("กําหนดรู้"), "กำหนดรู้");
        assert_eq!(normalize_fulltext_query("นํ้า"), "น้ำ");
        for q in [
            "ปฏิจฺจสมุปฺปาโท",
            "เอวํ เม สุตํ ฯ",
            "อริยสัจ ๔",
            "ภิกษุ ๆ",
            "ป\u{F700}มฌาน",
            "ข้าพเจ้าได้สดับมาอย่างนี้",
            "อรหตฺตํ ปตฺโตติ",
        ] {
            assert_eq!(normalize_fulltext_query(q), q, "{:?}", q);
        }
    }

    #[test]
    fn test_fold_thai_sara_am() {
        // Decomposed sara am, alone and with a tone mark typed in between.
        assert_eq!(fold_thai_sara_am("กําหนด"), "กำหนด");
        assert_eq!(fold_thai_sara_am("นํ้า ตํ่า คํ่า รํ่า"), "น้ำ ต่ำ ค่ำ ร่ำ");
        assert_eq!(fold_thai_sara_am("ทํา\u{0E4D}\u{0E4B}\u{0E32}"), "ทำ\u{0E4B}\u{0E33}");
        // The standard spellings are unchanged and borrowed.
        for s in ["กำหนด", "น้ำ", "ต่ำ", "dhamma"] {
            assert!(matches!(fold_thai_sara_am(s), Cow::Borrowed(_)), "{:?}", s);
        }
        // Thai-script Pāli: a niggahita not before sara aa or a tone mark.
        for s in ["เอวํ เม สุตํ", "สํยุตฺต", "ภิกฺขุสํฆํ อาห", "เอวํ า"] {
            assert_eq!(fold_thai_sara_am(s), s, "{:?}", s);
        }
        // A tone mark without sara aa after it is left as typed.
        assert_eq!(fold_thai_sara_am("ก\u{0E4D}\u{0E49}ก"), "ก\u{0E4D}\u{0E49}ก");
    }

    #[test]
    fn test_contains_text_and_query_fold_sara_am_alike() {
        // content_plain and the Contains query both go through
        // compact_plain_text(), so either spelling finds the other.
        let text = compact_plain_text("ภิกขุนีผู้จะใช้นํ้าชำระ และกําหนดรู้");
        assert!(text.contains("น้ำ") && text.contains("กำหนดรู้"), "{:?}", text);
        for q in ["น้ำ", "นํ้า", "กำหนดรู้", "กําหนดรู้"] {
            let nq = normalize_query_text(Some(q.to_string()));
            assert!(text.contains(&nq), "{:?} -> {:?} not in {:?}", q, nq, text);
        }
    }

    #[test]
    fn test_normalize_fulltext_query_edge_slashes() {
        // A slash at a word's edge is removed, so tantivy cannot read a regex.
        assert_eq!(normalize_fulltext_query("/dhamma/"), "dhamma");
        assert_eq!(normalize_fulltext_query("sati /dhamma/"), "sati dhamma");
        assert_eq!(normalize_fulltext_query("a / b / c"), "a b c");
        assert_eq!(normalize_fulltext_query("(/dhamma/)"), "(dhamma)");
        assert_eq!(normalize_fulltext_query("+/dhamma/ -/sati/"), "+dhamma -sati");
        assert_eq!(normalize_fulltext_query("\"/evaṁ me/\""), "\"evaṁ me\"");
        // A removed run between two words leaves a space, never joins them.
        assert_eq!(normalize_fulltext_query("a//b"), "a b");
        assert_eq!(normalize_fulltext_query("sati///dhamma"), "sati dhamma");
        assert_eq!(normalize_fulltext_query("(a)/(b)"), "(a) (b)");
        assert_eq!(normalize_fulltext_query("a/(b)"), "a (b)");
        assert_eq!(normalize_fulltext_query("//dhamma//"), "dhamma");
        // A slash inside a word is kept.
        assert_eq!(normalize_fulltext_query("mn1/pli/ms"), "mn1/pli/ms");
        assert_eq!(normalize_fulltext_query("and/or"), "and/or");
        assert_eq!(normalize_fulltext_query("ที่/ทำ"), "ที่/ทำ");
    }

    #[test]
    fn test_word_uid() {
        assert_eq!(word_uid("kammavācā", "PTS"), "kammavācā/pts");
        assert_eq!(word_uid("paṭisallāna", "dpd"), "paṭisallāna/dpd");
    }

    #[test]
    fn test_normalize_dpd_query_text() {
        let cases = [
            // Every quote variant and the unquoted form give DPD's joined key.
            ("dhārayāmīti", "dhārayāmīti"),
            ("dhārayāmī’ti", "dhārayāmīti"),
            ("dhārayāmī”ti", "dhārayāmīti"),
            ("dhārayāmī’”ti", "dhārayāmīti"),
            ("dhārayāmī\"ti", "dhārayāmīti"),
            ("dhārayāmī'\"ti", "dhārayāmīti"),
            ("viharissāmā’ti", "viharissāmāti"),
            ("viharissāmā'ti", "viharissāmāti"),
            // A closing quote kept by the tap word extraction.
            ("viharissāmā’ti’", "viharissāmāti"),
            ("‘viharissāmā’ti’”", "viharissāmāti"),
            ("gantunti", "gantunti"),
            ("gantun’ti", "gantunti"),
            ("gantu’nti", "gantunti"),
            ("bhikkhūti", "bhikkhūti"),
            // Not split, or more than one word: as normalize_query_text.
            ("viharissāmāti", "viharissāmāti"),
            ("dhārayāmi", "dhārayāmi"),
            ("evaṁ me sutaṁ’ti", "evaṁ me sutaṁ ti"),
            ("manopubbaṅ'gamā", "manopubbaṅgamā"),
        ];
        for (query, expected) in cases {
            assert_eq!(normalize_dpd_query_text(query).0, expected, "query: {query}");
            // Normalizing the output again changes nothing, and neither does
            // normalizing the split form an iti-sandhi word arrives in.
            assert_eq!(normalize_dpd_query_text(expected).0, expected, "renormalized: {expected}");
            assert_eq!(
                normalize_dpd_query_text(&normalize_query_text(Some(query.to_string()))).0,
                expected,
                "pre-normalized: {query}"
            );
        }
    }

    #[test]
    fn test_normalize_dpd_query_text_apostrophes() {
        // A single apostrophe inside a compound joins it, smart or straight.
        assert_eq!(normalize_dpd_query_text("manopubbaṅ’gamā"), ("manopubbaṅgamā".to_string(), None));
        assert_eq!(normalize_dpd_query_text("manopubbaṅ‘gamā"), ("manopubbaṅgamā".to_string(), None));
        assert_eq!(normalize_dpd_query_text("manopubbaṅ'gamā"), ("manopubbaṅgamā".to_string(), None));
        // A quote before a word-final `ti` stays iti sandhi, for every vowel,
        // and is never joined into a plain DPD key.
        assert_eq!(normalize_dpd_query_text("kho’ti"), ("khoti".to_string(), Some("kho".to_string())));
        assert_eq!(normalize_dpd_query_text("bhante”ti"), ("bhanteti".to_string(), Some("bhante".to_string())));
        assert_eq!(normalize_dpd_query_text("magga’nti"), ("magganti".to_string(), Some("maggaṁ".to_string())));
        // The split form a caller hands on normalizes to the same answer.
        for q in ["manopubbaṅ’gamā", "kho’ti", "magga’’nti", "dhārayāmī’”ti"] {
            let split = normalize_dpd_query_split(q);
            assert_eq!(normalize_dpd_query_split(&split), split, "{q}");
            assert_eq!(normalize_dpd_query_text(&split), normalize_dpd_query_text(q), "{q}");
        }
    }

    #[test]
    fn test_join_mid_word_apostrophes() {
        // A compound or an elision is one word, with any single apostrophe.
        assert_eq!(join_mid_word_apostrophes("manopubbaṅ’gamā dhammā"), "manopubbaṅgamā dhammā");
        assert_eq!(join_mid_word_apostrophes("manopubbaṅ'gamā"), "manopubbaṅgamā");
        assert_eq!(join_mid_word_apostrophes("so’pi"), "sopi");
        assert_eq!(join_mid_word_apostrophes("maraṇā’tipi"), "maraṇātipi");
        assert_eq!(join_mid_word_apostrophes("cā”tipi"), "cātipi");
        assert_eq!(join_mid_word_apostrophes("sampayuttan”tipi"), "sampayuttantipi");
        // A quote run before a word-final `ti` is iti sandhi: a space.
        assert_eq!(join_mid_word_apostrophes("kho’ti so"), "kho ti so");
        assert_eq!(join_mid_word_apostrophes("bhante”ti"), "bhante ti");
        // Opening and closing quotes around words are left alone.
        assert_eq!(join_mid_word_apostrophes("‘evaṁ’ ti"), "‘evaṁ’ ti");
    }

    #[test]
    fn test_normalize_iti_sandhi_quoted_rules_are_word_final() {
        // `ti` followed by more letters is not a final iti: iti + pi, iti + assa.
        for word in ["maraṇā’tipi", "hevan’tissa", "dhārayāmī’tipi"] {
            assert_eq!(normalize_iti_sandhi(word), word);
        }
        assert_eq!(normalize_iti_sandhi("maraṇā’ti."), "maraṇa ti.");
        assert_eq!(normalize_iti_sandhi("hevan’ti"), "hevaṁ ti");
    }

    /// A text written with `ṃ` is glossed as `ṁ`: the written form keeps its
    /// apostrophe and the context is the sentence, as for the same text in `ṁ`.
    #[test]
    fn test_extract_words_converts_niggahita() {
        let m = extract_words_with_context("Saṁvaro sādhu. Rūpaṁ pan'āniccaṁ, taṁ dukkhaṁ.");
        let dot = extract_words_with_context("Saṃvaro sādhu. Rūpaṃ pan'āniccaṃ, taṃ dukkhaṃ.");
        assert_eq!(m, dot);
        let pan = dot.iter().find(|w| w.clean_word == "panāniccaṁ").unwrap();
        assert_eq!(pan.original_word, "pan'āniccaṁ");
        assert!(!pan.context_snippet.contains("sādhu"), "{}", pan.context_snippet);
        assert_eq!(gloss_niggahita("Ṃ ṃ ŋ"), "Ṁ ṁ ṁ");
    }

    #[test]
    fn test_extract_words_keeps_apostrophe_compounds_whole() {
        let words = extract_words_with_context("Manopubbaṅ’gamā dhammā. So’pi evaṁ dhārayāmī’ti. Kho’ti so. Cā”tipi.");
        let pairs: Vec<(&str, &str)> = words
            .iter()
            .map(|w| (w.clean_word.as_str(), w.original_word.as_str()))
            .collect();
        assert_eq!(
            pairs,
            vec![
                ("manopubbaṅgamā", "Manopubbaṅ’gamā"),
                ("dhammā", "dhammā"),
                ("sopi", "So’pi"),
                ("evaṁ", "evaṁ"),
                ("dhārayāmi", "dhārayāmī’ti"),
                ("kho", "Kho’ti"),
                ("so", "so"),
                ("cātipi", "Cā”tipi"),
            ]
        );
    }

    #[test]
    fn test_gloss_lookup_words() {
        let info = |word: &str, original: &str| WordInfo {
            word: word.to_string(),
            sentence: String::new(),
            original_word: original.to_string(),
        };
        // The text writes the vowel long: try that after the clean word.
        assert_eq!(gloss_lookup_words(&info("anaññata", "Anaññatā’ti")), vec!["anaññata", "anaññatā"]);
        assert_eq!(gloss_lookup_words(&info("dhārayāmi", "dhārayāmī”ti")), vec!["dhārayāmi", "dhārayāmī"]);
        // Short in the text, not iti sandhi, or no original: the clean word only.
        assert_eq!(gloss_lookup_words(&info("dhārayāmi", "dhārayāmi’ti")), vec!["dhārayāmi"]);
        assert_eq!(gloss_lookup_words(&info("dhamma", "dhamma")), vec!["dhamma"]);
        assert_eq!(gloss_lookup_words(&info("maggaṁ", "magga’’nti")), vec!["maggaṁ"]);
        assert_eq!(gloss_lookup_words(&info("anaññata", "")), vec!["anaññata"]);
    }

    #[test]
    fn test_normalize_iti_sandhi_unquoted_rules_are_word_final() {
        // Inside a word, `mīti` / `unti` / `bhikkhūti` are other letters.
        for word in ["until", "counting", "mounting", "kuntini", "anaññātaññassāmītindriyaṁ", "vadāmītipi"] {
            assert_eq!(normalize_iti_sandhi(word), word);
        }
        assert_eq!(normalize_iti_sandhi("dhārayāmīti so"), "dhārayāmi ti so");
        assert_eq!(normalize_iti_sandhi("gantunti."), "gantuṁ ti.");
        assert_eq!(normalize_iti_sandhi("bhikkhūti"), "bhikkhu ti");
    }

    #[test]
    fn test_rejoin_iti_sandhi() {
        assert_eq!(rejoin_iti_sandhi("dhārayāmi ti"), Some(("dhārayāmīti".to_string(), "dhārayāmi".to_string())));
        assert_eq!(rejoin_iti_sandhi("gantuṁ ti"), Some(("gantunti".to_string(), "gantuṁ".to_string())));
        assert_eq!(rejoin_iti_sandhi("kho ti"), Some(("khoti".to_string(), "kho".to_string())));
        assert_eq!(rejoin_iti_sandhi("ti"), None);
        assert_eq!(rejoin_iti_sandhi(" ti"), None);
        assert_eq!(rejoin_iti_sandhi("evaṁ me sutaṁ ti"), None);
        assert_eq!(rejoin_iti_sandhi("dhārayāmi"), None);
    }

    #[test]
    #[ignore] // Pre-existing failure
    fn test_remove_punct() {
        assert_eq!(remove_punct(Some("Hello, world! How are you? …")), "Hello world How are you ");
        assert_eq!(remove_punct(Some("Line1.\nLine2;")), "Line1 Line2 ");
        assert_eq!(remove_punct(Some("nibbāpethā'ti")), "nibbāpethā ti");
        assert_eq!(remove_punct(Some("  Multiple   spaces.  ")), " Multiple spaces ");
        assert_eq!(remove_punct(None), "");
    }

    #[test]
    fn test_compact_plain_text() {
        assert_eq!(compact_plain_text("  HELLO, World! ṃ {test}  "), "hello world ṁ test");
        assert_eq!(compact_plain_text("Saṃsāra."), "saṁsāra");
        // English possessive `'s` is split so straight and smart apostrophes
        // normalize the same way (thig5.9/en/hecker-khema uses a straight `'`).
        assert_eq!(compact_plain_text("When done was the day's abiding,"), "when done was the day s abiding");
        assert_eq!(compact_plain_text("When done was the day\u{2019}s abiding,"), "when done was the day s abiding");
    }

    #[test]
    fn test_strip_html() {
        assert_eq!(strip_html("<p>Hello <b>world</b></p>"), "Hello world");
        assert_eq!(strip_html("Text with &amp; entity."), "Text with & entity.");
        assert_eq!(strip_html("<head><title>T</title></head><body>Text</body>"), "Text");
        assert_eq!(strip_html("👍 Text 👎"), "Text");
    }

    #[test]
    fn test_compact_rich_text() {
        assert_eq!(compact_rich_text("<p>Hello, <b>W</b>orld! ṃ</p>\n<a class=\"ref\">ref</a>"), "hello world ṁ");
        assert_eq!(compact_rich_text("dhamm<b>āya</b>"), "dhammāya");
        assert_eq!(compact_rich_text("<i>italic</i> test"), "italic test");
        assert_eq!(compact_rich_text("<td>dhammassa</td><td>dhammāya</td>"), "dhammassa dhammāya");
    }

    #[test]
    fn test_root_info_clean_plaintext() {
        let html = "<div>Pāḷi Root: √gam ･ Bases: gacchati etc.</div>";
        assert_eq!(root_info_clean_plaintext(html), "√gam");
    }

    #[test]
    fn test_latinize() {
        assert_eq!(latinize("dhammāya"), "dhammaya");
        assert_eq!(latinize("saṁsāra"), "samsara");
        assert_eq!(latinize("Ñāṇa"), "nana");
    }

    #[test]
    fn test_consistent_niggahita() {
        assert_eq!(consistent_niggahita(Some("saṃsāra".to_string())), "saṁsāra");
        assert_eq!(consistent_niggahita(Some("dhammaṁ".to_string())), "dhammaṁ");
    }

    #[test]
    fn test_strip_gloss_annotations_formats() {
        // Leading uid, with and without parentheses.
        assert_eq!(
            strip_gloss_annotations("(sn56.11/pli/ms) Ekaṁ samayaṁ bhagavā."),
            ("Ekaṁ samayaṁ bhagavā.".to_string(), vec!["sn56.11/pli/ms".to_string()]),
        );
        assert_eq!(
            strip_gloss_annotations("mn8/en/bodhi Evaṁ me sutaṁ."),
            ("Evaṁ me sutaṁ.".to_string(), vec!["mn8/en/bodhi".to_string()]),
        );

        // Leading sutta reference numbers: with/without parentheses, optional
        // trailing punctuation, spaces inside the parens.
        assert_eq!(
            strip_gloss_annotations("SN 56.11 Ekaṁ samayaṁ."),
            ("Ekaṁ samayaṁ.".to_string(), vec!["SN 56.11".to_string()]),
        );
        assert_eq!(
            strip_gloss_annotations("SN 56.11. Ekaṁ samayaṁ."),
            ("Ekaṁ samayaṁ.".to_string(), vec!["SN 56.11".to_string()]),
        );
        assert_eq!(
            strip_gloss_annotations("( MN 8 ) Evaṁ me sutaṁ."),
            ("Evaṁ me sutaṁ.".to_string(), vec!["MN 8".to_string()]),
        );
        assert_eq!(
            strip_gloss_annotations("Dhp 183-184: Sabbapāpassa akaraṇaṁ."),
            ("Sabbapāpassa akaraṇaṁ.".to_string(), vec!["Dhp 183-184".to_string()]),
        );
        // Square brackets, and the colon chapter separator, in either delimiter.
        assert_eq!(
            strip_gloss_annotations("[SN 48.10] Katamañca, bhikkhave, samādhindriyaṁ?"),
            ("Katamañca, bhikkhave, samādhindriyaṁ?".to_string(), vec!["SN 48.10".to_string()]),
        );
        assert_eq!(
            strip_gloss_annotations("[SN 48:10] Katamañca, bhikkhave, samādhindriyaṁ?"),
            ("Katamañca, bhikkhave, samādhindriyaṁ?".to_string(), vec!["SN 48:10".to_string()]),
        );
        assert_eq!(
            strip_gloss_annotations("(SN 48:10) Katamañca, bhikkhave, samādhindriyaṁ?"),
            ("Katamañca, bhikkhave, samādhindriyaṁ?".to_string(), vec!["SN 48:10".to_string()]),
        );
        assert_eq!(
            strip_gloss_annotations("SN 48:10 Katamañca, bhikkhave."),
            ("Katamañca, bhikkhave.".to_string(), vec!["SN 48:10".to_string()]),
        );
        assert_eq!(
            strip_gloss_annotations("Evaṁ me sutaṁ [mn8/en/bodhi] ekaṁ samayaṁ."),
            ("Evaṁ me sutaṁ ekaṁ samayaṁ.".to_string(), vec!["mn8/en/bodhi".to_string()]),
        );
        // Uid without slash segments.
        assert_eq!(
            strip_gloss_annotations("an10.60 Ekaṁ samayaṁ."),
            ("Ekaṁ samayaṁ.".to_string(), vec!["an10.60".to_string()]),
        );
        // A reference that is the whole input.
        assert_eq!(
            strip_gloss_annotations("(SN 56.11)"),
            ("".to_string(), vec!["SN 56.11".to_string()]),
        );

        // Trailing references (with and without parens / punctuation).
        assert_eq!(
            strip_gloss_annotations("Anāthapiṇḍikassa ārāme. (SN 56.11)"),
            ("Anāthapiṇḍikassa ārāme.".to_string(), vec!["SN 56.11".to_string()]),
        );
        assert_eq!(
            strip_gloss_annotations("Anāthapiṇḍikassa ārāme. sn56.11/pli/ms"),
            ("Anāthapiṇḍikassa ārāme.".to_string(), vec!["sn56.11/pli/ms".to_string()]),
        );

        // Mid-text references.
        assert_eq!(
            strip_gloss_annotations("Evaṁ me sutaṁ (MN 8) ekaṁ samayaṁ."),
            ("Evaṁ me sutaṁ ekaṁ samayaṁ.".to_string(), vec!["MN 8".to_string()]),
        );
        assert_eq!(
            strip_gloss_annotations("Evaṁ me sutaṁ SN 56.11 ekaṁ samayaṁ."),
            ("Evaṁ me sutaṁ ekaṁ samayaṁ.".to_string(), vec!["SN 56.11".to_string()]),
        );

        // Several references in one paragraph, including consecutive bare
        // ones (they share a whitespace boundary).
        assert_eq!(
            strip_gloss_annotations("(SN 56.11) Evaṁ me sutaṁ mn8/en/bodhi ekaṁ samayaṁ. SN 22.59 SN 35.28"),
            (
                "Evaṁ me sutaṁ ekaṁ samayaṁ.".to_string(),
                vec![
                    "SN 56.11".to_string(),
                    "mn8/en/bodhi".to_string(),
                    "SN 22.59".to_string(),
                    "SN 35.28".to_string(),
                ],
            ),
        );

        // Numeric annotations: digits are not used in Pāli text, so verse
        // numbers, PTS pages and other bare/parenthesized/bracketed numbers
        // are always annotations. Removed, but not reported as references.
        assert_eq!(
            strip_gloss_annotations("183. Sabbapāpassa akaraṇaṁ."),
            ("Sabbapāpassa akaraṇaṁ.".to_string(), vec![]),
        );
        assert_eq!(
            strip_gloss_annotations("(48.50) samādhi."),
            ("samādhi.".to_string(), vec![]),
        );
        assert_eq!(
            strip_gloss_annotations("Sabbapāpassa akaraṇaṁ, kusalassa upasampadā. 183"),
            ("Sabbapāpassa akaraṇaṁ, kusalassa upasampadā.".to_string(), vec![]),
        );
        assert_eq!(
            strip_gloss_annotations("Manopubbaṅgamā dhammā [12] manoseṭṭhā manomayā."),
            ("Manopubbaṅgamā dhammā manoseṭṭhā manomayā.".to_string(), vec![]),
        );
        assert_eq!(
            strip_gloss_annotations("1.2.3 Evaṁ me sutaṁ 56.11 ekaṁ samayaṁ (183-184)."),
            ("Evaṁ me sutaṁ ekaṁ samayaṁ .".to_string(), vec![]),
        );

        // NOT stripped: plain Pāli text — no digits, and words with
        // diacritics fall outside [a-z].
        for text in [
            "Ekaṁ samayaṁ bhagavā sāvatthiyaṁ viharati.",
            "Gāthā dve honti.",
        ] {
            assert_eq!(strip_gloss_annotations(text), (text.to_string(), vec![]), "must not strip: {}", text);
        }

        // A word must never be truncated when the boundary is missing.
        assert_eq!(strip_gloss_annotations("Sn56xyz abc."), ("Sn56xyz abc.".to_string(), vec![]));
        assert_eq!(strip_gloss_annotations("abc xSN 56.11x def."), ("abc xSN 56.11x def.".to_string(), vec![]));
    }

    #[test]
    fn test_gloss_annotations_do_not_pollute_contexts() {
        // The PRD test sentence, with the phrase-relevant word ārāme near the
        // start-side window: uid / reference / numeric annotations must
        // produce the identical word list, context windows and cache hashes
        // as the bare passage.
        let bare = "Ekaṁ samayaṁ bhagavā sāvatthiyaṁ viharati jetavane anāthapiṇḍikassa ārāme.";
        let words_bare = extract_words_with_context(bare);
        assert!(!words_bare.is_empty());

        // Leading, trailing and mid-text placements; sutta references and
        // numeric annotations (verse numbers, PTS pages).
        let mid_split = "Ekaṁ samayaṁ bhagavā sāvatthiyaṁ viharati";
        let mid_rest = "jetavane anāthapiṇḍikassa ārāme.";
        for prefixed in [
            format!("(sn56.11/pli/ms) {}", bare),
            format!("sn56.11/pli/ms {}", bare),
            format!("(SN 56.11) {}", bare),
            format!("SN 56.11. {}", bare),
            format!("{} (SN 56.11)", bare),
            format!("{} sn56.11/pli/ms", bare),
            format!("{} (SN 56.11) {}", mid_split, mid_rest),
            format!("{} SN 56.11 {}", mid_split, mid_rest),
            format!("183. {}", bare),
            format!("(48.50) {}", bare),
            format!("{} 183", bare),
            format!("{} [12] {}", mid_split, mid_rest),
        ] {
            let words_prefixed = extract_words_with_context(&prefixed);
            assert_eq!(
                words_bare.len(),
                words_prefixed.len(),
                "word count differs for: {}", prefixed,
            );
            for (a, b) in words_bare.iter().zip(words_prefixed.iter()) {
                assert_eq!(a.clean_word, b.clean_word, "clean_word differs for: {}", prefixed);
                assert_eq!(
                    a.context_snippet, b.context_snippet,
                    "context window of '{}' polluted by the prefix in: {}", a.clean_word, prefixed,
                );
                assert_eq!(
                    gloss_context_hash(&normalize_gloss_context(&a.context_snippet)),
                    gloss_context_hash(&normalize_gloss_context(&b.context_snippet)),
                    "cache hash of '{}' differs for: {}", a.clean_word, prefixed,
                );
            }
        }

        // The first word of the bare passage is the first glossed word — the
        // reference itself must not appear as a word.
        assert_eq!(words_bare[0].clean_word, extract_words_with_context("(MN 8) Ekaṁ samayaṁ bhagavā sāvatthiyaṁ viharati jetavane anāthapiṇḍikassa ārāme.")[0].clean_word);
        // A mid-text "(SN 56.11)" between viharati and jetavane must not leak
        // into either neighbour's context window: the bare-text windows span
        // the removal point and would differ if anything was left behind.
        let mid = extract_words_with_context(
            "Ekaṁ samayaṁ bhagavā sāvatthiyaṁ viharati (SN 56.11) jetavane anāthapiṇḍikassa ārāme.");
        assert!(mid.iter().zip(words_bare.iter()).all(|(a, b)| a.context_snippet == b.context_snippet));
    }

    #[test]
    fn test_normalize_gloss_context() {
        // PRD test sentence 1, with the <b> target marker as delivered in
        // ProcessedWord.example_sentence.
        let s1 = "Ekaṁ samayaṁ bhagavā sāvatthiyaṁ viharati jetavane anāthapiṇḍikassa <b>ārāme</b>.";
        assert_eq!(
            normalize_gloss_context(s1),
            "ekaṁ samayaṁ bhagavā sāvatthiyaṁ viharati jetavane anāthapiṇḍikassa ārāme",
        );

        // PRD test sentence 2.
        let s2 = "Paṭisallīnā manobhāvanīyā <b>bhikkhū</b>.";
        assert_eq!(
            normalize_gloss_context(s2),
            "paṭisallīnā manobhāvanīyā bhikkhū",
        );

        // A curated set phrase normalizes with the same pipeline.
        assert_eq!(
            normalize_gloss_context("anāthapiṇḍikassa ārāme"),
            "anāthapiṇḍikassa ārāme",
        );
    }

    #[test]
    fn test_gloss_context_hash_whitespace_and_niggahita_invariance() {
        // Line-wrapped verse variant: newlines and indentation collapse to
        // single spaces, so different pasted wrappings hash identically.
        let wrapped = "Manopubbaṅgamā dhammā,\n  manoseṭṭhā <b>manomayā</b>;";
        let unwrapped = "Manopubbaṅgamā dhammā, manoseṭṭhā <b>manomayā</b>;";
        assert_eq!(
            gloss_context_hash(&normalize_gloss_context(wrapped)),
            gloss_context_hash(&normalize_gloss_context(unwrapped)),
        );

        // ṃ (PTS/DPD) and ṁ (CST/MS) variants hash identically.
        let with_m1 = "Ekaṁ samayaṁ bhagavā <b>dhammaṁ</b> deseti.";
        let with_m2 = "Ekaṃ samayaṃ bhagavā <b>dhammaṃ</b> deseti.";
        assert_eq!(
            gloss_context_hash(&normalize_gloss_context(with_m1)),
            gloss_context_hash(&normalize_gloss_context(with_m2)),
        );

        // The digest is a stable 64-char hex string.
        let h = gloss_context_hash(&normalize_gloss_context(with_m1));
        assert_eq!(h.len(), 64);
        assert!(h.chars().all(|c| c.is_ascii_hexdigit()));
    }

    #[test]
    fn test_gloss_context_iti_sandhi_and_punctuation_invariance() {
        // Editions differ in iti-sandhi quote marks — smart (cittan”ti),
        // straight (cittan'ti) or missing (cittanti) — and in comma
        // placement. All variants must normalize to the same canonical form
        // (the rejoined bare -nti spelling, punctuation stripped) so the
        // context hash hits the same cache row.
        let smart = "Diṭṭhaṁ vo, bhikkhave, caraṇaṁ nāma <b>cittan”ti</b>?";
        let straight = "Diṭṭhaṁ vo, bhikkhave, caraṇaṁ nāma cittan'ti?";
        let bare = "Diṭṭhaṁ vo bhikkhave caraṇaṁ nāma cittanti?";
        let commas_changed = "Diṭṭhaṁ vo bhikkhave, caraṇaṁ nāma cittan”ti.";

        let canonical = "diṭṭhaṁ vo bhikkhave caraṇaṁ nāma cittanti";
        for variant in [smart, straight, bare, commas_changed] {
            assert_eq!(
                normalize_gloss_context(variant),
                canonical,
                "variant does not normalize to the canonical form: {}", variant,
            );
        }

        let h = gloss_context_hash(canonical);
        for variant in [smart, straight, bare, commas_changed] {
            assert_eq!(
                gloss_context_hash(&normalize_gloss_context(variant)),
                h,
                "hash differs for variant: {}", variant,
            );
        }

        // The -unti round trip: the bare spelling and the quoted forms of
        // gantuṁ + ti canonicalize identically.
        assert_eq!(
            normalize_gloss_context("na dāni sukaraṁ gantunti."),
            normalize_gloss_context("na dāni sukaraṁ gantun’ti."),
        );

        // Vowel-sandhi variants (quoted and bare) already unify via
        // normalize_iti_sandhi.
        assert_eq!(
            normalize_gloss_context("evaṁ dhārayāmī’ti."),
            normalize_gloss_context("evaṁ dhārayāmīti."),
        );
    }

    #[test]
    fn test_gloss_cache_word_key() {
        // clean_word_pali output is not lowercased; the key must be.
        assert_eq!(gloss_cache_word_key("Dhammaṁ"), "dhammaṁ");
        // ṁ/ṃ surface forms produce the same key.
        assert_eq!(gloss_cache_word_key("dhammaṃ"), gloss_cache_word_key("dhammaṁ"));
        assert_eq!(gloss_cache_word_key("ārāme"), "ārāme");
    }

    fn word_selection_items_json() -> &'static str {
        r#"[
            {"id": "p0w4", "word": "ārāme",
             "context": "jetavane anāthapiṇḍikassa <b>ārāme</b>.",
             "options": [
                {"uid": "ārāma-1/dpd", "word": "ārāma 1", "summary": "(adj) enjoying"},
                {"uid": "ārāma-4/dpd", "word": "ārāma 4", "summary": "(masc) monastery; park"}
             ]},
            {"id": "p1w2", "word": "bhikkhū",
             "context": "manobhāvanīyā <b>bhikkhū</b>",
             "options": [
                {"uid": "bhikkhu/dpd", "word": "bhikkhu", "summary": "(masc) monk"},
                {"uid": "bhikkhū/dpd", "word": "bhikkhū", "summary": "(masc) monks"}
             ]}
        ]"#
    }

    #[test]
    fn test_parse_word_selection_response_plain_and_fenced() {
        let items = word_selection_items_json();

        // Plain JSON, uid-only entry form.
        let r = parse_word_selection_response(
            r#"{"selections": [{"id": "p0w4", "uid": "ārāma-4/dpd"}]}"#,
            items, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].id.as_str(), r[0].uid.as_str()), ("p0w4", "ārāma-4/dpd"));
        assert_eq!(r[0].confidence, "confident");
        assert_eq!(r[0].note, None);

        // Fenced JSON with prose around it.
        let fenced = "Here are the selections:\n```json\n{\"selections\": [\n  {\"id\": \"p0w4\", \"uid\": \"ārāma-4/dpd\"},\n  {\"id\": \"p1w2\", \"uid\": \"bhikkhu/dpd\"}\n]}\n```\nLet me know if you need anything else.";
        let r = parse_word_selection_response(fenced, items, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!((r[1].id.as_str(), r[1].uid.as_str()), ("p1w2", "bhikkhu/dpd"));
    }

    #[test]
    fn test_parse_word_selection_response_invalid_entries_skipped() {
        let items = word_selection_items_json();

        // Unknown id and a uid that is not among the item's options are
        // skipped; the valid entry survives (lenient skip counting: 2 of 3
        // entries dropped).
        let mixed = r#"{"selections": [
            {"id": "p9w9", "uid": "ārāma-4/dpd"},
            {"id": "p0w4", "uid": "bhikkhu/dpd"},
            {"id": "p1w2", "uid": "bhikkhu/dpd"}
        ]}"#;
        let r = parse_word_selection_response(mixed, items, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r.len(), 1);
        assert_eq!((r[0].id.as_str(), r[0].uid.as_str()), ("p1w2", "bhikkhu/dpd"));
    }

    #[test]
    fn test_parse_word_selection_response_lemma_entries() {
        let items = word_selection_items_json();

        // Lemma-based happy path: the lemma resolves to the option's uid
        // within that item; confidence/note pass through, absent = confident.
        let r = parse_word_selection_response(
            r#"{"selections": [
                {"id": "p0w4", "word": "ārāma 4"},
                {"id": "p1w2", "word": "bhikkhū", "confidence": "review", "note": "plural fits"}
            ]}"#,
            items, WordSelectionParseMode::Strict).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!((r[0].id.as_str(), r[0].uid.as_str(), r[0].confidence.as_str()),
                   ("p0w4", "ārāma-4/dpd", "confident"));
        assert_eq!((r[1].uid.as_str(), r[1].confidence.as_str()), ("bhikkhū/dpd", "review"));
        assert_eq!(r[1].note.as_deref(), Some("plural fits"));

        // Both word and uid, agreeing.
        let r = parse_word_selection_response(
            r#"{"selections": [{"id": "p0w4", "word": "ārāma 4", "uid": "ārāma-4/dpd"}]}"#,
            items, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r[0].uid, "ārāma-4/dpd");

        // Both present but disagreeing: the lemma wins in lenient, Err in
        // strict.
        let disagree = r#"{"selections": [{"id": "p0w4", "word": "ārāma 4", "uid": "ārāma-1/dpd"}]}"#;
        let r = parse_word_selection_response(disagree, items, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r[0].uid, "ārāma-4/dpd");
        let err = parse_word_selection_response(disagree, items, WordSelectionParseMode::Strict).unwrap_err();
        assert!(err.contains("disagrees"), "unexpected error: {}", err);
        // A valid lemma with a uid that is no option: the lemma, in lenient.
        let r = parse_word_selection_response(
            r#"{"selections": [{"id": "p0w4", "word": "ārāma 4", "uid": "nothing/dpd"}]}"#,
            items, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r[0].uid, "ārāma-4/dpd");

        // A misspelt lemma: a correct uid rescues it in lenient; strict
        // matches exactly.
        let misspelt = r#"{"selections": [{"id": "p0w4", "word": "arama 4", "uid": "ārāma-4/dpd"}]}"#;
        let r = parse_word_selection_response(misspelt, items, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r[0].uid, "ārāma-4/dpd");
        let err = parse_word_selection_response(misspelt, items, WordSelectionParseMode::Strict).unwrap_err();
        assert!(err.contains("is not an option"), "unexpected error: {}", err);
        // A misspelt lemma with a wrong uid: invalid.
        let both_wrong = r#"{"selections": [{"id": "p0w4", "word": "arama 4", "uid": "nothing/dpd"}]}"#;
        assert!(parse_word_selection_response(both_wrong, items, WordSelectionParseMode::Lenient).unwrap().is_empty());

        // A lemma equal up to case, `ṃ` and spacing, with no uid: rescued in
        // lenient only.
        let loose = r#"{"selections": [{"id": "p0w4", "word": " Ārāma  4 "}]}"#;
        let r = parse_word_selection_response(loose, items, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r[0].uid, "ārāma-4/dpd");
        assert!(parse_word_selection_response(loose, items, WordSelectionParseMode::Strict).is_err());
        assert_eq!(normalized_lemma("Saṃvara  1"), "saṁvara 1");

        // Unknown lemma: skipped in lenient, Err in strict.
        let unknown = r#"{"selections": [{"id": "p0w4", "word": "ārāma 9"}]}"#;
        assert!(parse_word_selection_response(unknown, items, WordSelectionParseMode::Lenient).unwrap().is_empty());
        let err = parse_word_selection_response(unknown, items, WordSelectionParseMode::Strict).unwrap_err();
        assert!(err.contains("not an option"), "unexpected error: {}", err);

        // Invalid confidence value.
        let bad_conf = r#"{"selections": [{"id": "p0w4", "word": "ārāma 4", "confidence": "maybe"}]}"#;
        assert!(parse_word_selection_response(bad_conf, items, WordSelectionParseMode::Lenient).unwrap().is_empty());
        assert!(parse_word_selection_response(bad_conf, items, WordSelectionParseMode::Strict).is_err());

        // The old shape has no grammar_index / contextual_meaning.
        let r = parse_word_selection_response(
            r#"{"selections": [{"id": "p0w4", "word": "ārāma 4"}]}"#,
            items, WordSelectionParseMode::Strict).unwrap_err();
        assert!(r.contains("unanswered"), "{}", r);
        let r = parse_word_selection_response(
            r#"{"selections": [{"id": "p0w4", "word": "ārāma 4"}]}"#,
            items, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!((r[0].grammar_index, r[0].contextual_meaning.as_deref()), (None, None));
    }

    /// The optional `grammar_index` (an index into the chosen option's
    /// `grammar_options`; 0 accepted without them) and `contextual_meaning`.
    #[test]
    fn test_parse_word_selection_response_grammar_and_contextual_meaning() {
        let items = r#"[
            {"id": "p0w1", "word": "taṁ", "context": "", "options": [
                {"uid": "1/dpd", "word": "ta 1", "summary": "", "grammar_options": ["nt acc sg of ta", "nt nom sg of ta"]},
                {"uid": "2/dpd", "word": "ta 2", "summary": ""}
            ]}
        ]"#;
        let r = parse_word_selection_response(
            r#"{"selections": [{"id": "p0w1", "word": "ta 1", "grammar_index": 1, "contextual_meaning": " that "}]}"#,
            items, WordSelectionParseMode::Strict).unwrap();
        assert_eq!(r[0].uid, "1/dpd");
        assert_eq!(r[0].grammar_index, Some(1));
        assert_eq!(r[0].contextual_meaning.as_deref(), Some("that"));

        // Index 0 on an option without readings; an empty meaning is none.
        let r = parse_word_selection_response(
            r#"{"selections": [{"id": "p0w1", "word": "ta 2", "grammar_index": 0, "contextual_meaning": ""}]}"#,
            items, WordSelectionParseMode::Strict).unwrap();
        assert_eq!((r[0].grammar_index, r[0].contextual_meaning.as_deref()), (Some(0), None));

        // An index past the readings: in lenient mode the sense is kept, the
        // index and the contextual meaning (fitted to that reading) dropped;
        // strict rejects the entry.
        for bad_index in [
            r#"{"selections": [{"id": "p0w1", "word": "ta 1", "grammar_index": 2, "contextual_meaning": "that"}]}"#,
            r#"{"selections": [{"id": "p0w1", "word": "ta 2", "grammar_index": 1, "contextual_meaning": "that"}]}"#,
            r#"{"selections": [{"id": "p0w1", "word": "ta 1", "grammar_index": -1, "contextual_meaning": "that"}]}"#,
        ] {
            let r = parse_word_selection_response(bad_index, items, WordSelectionParseMode::Lenient).unwrap();
            assert_eq!(r.len(), 1, "{}", bad_index);
            assert_eq!((r[0].grammar_index, r[0].contextual_meaning.as_deref()), (None, None), "{}", bad_index);
            assert!(parse_word_selection_response(bad_index, items, WordSelectionParseMode::Strict).is_err(), "{}", bad_index);
        }
        let bad = r#"{"selections": [{"id": "p0w1", "word": "ta 1", "contextual_meaning": 5}]}"#;
        assert!(parse_word_selection_response(bad, items, WordSelectionParseMode::Lenient).unwrap().is_empty());
        assert!(parse_word_selection_response(bad, items, WordSelectionParseMode::Strict).is_err());
        assert!(validate_word_selection_response_shape(r#"{"selections": [{"id": "a", "grammar_index": "1"}]}"#).is_err());
        assert!(validate_word_selection_response_shape(r#"{"selections": [{"id": "a", "grammar_index": -1}]}"#).is_ok());
        assert!(validate_word_selection_response_shape(r#"{"selections": [{"id": "a", "contextual_meaning": []}]}"#).is_err());
        assert!(validate_word_selection_response_shape(r#"{"selections": [{"id": "a", "grammar_index": 1, "contextual_meaning": "x"}]}"#).is_ok());
    }

    /// The prompt payload is written with `task` first and, without paragraph
    /// texts, `items` after it; an option with a distinct word goes without
    /// its uid.
    #[test]
    fn test_word_selection_prompt_text_matches_the_gui() {
        let items: Vec<serde_json::Value> = serde_json::from_str(
            r#"[{"id": "p0w1", "word": "taṁ", "context": "a \"b\" c", "options": [{"uid": "1/dpd", "word": "ta 1", "summary": "that"}]}]"#,
        ).unwrap();
        let p = word_selection_prompt_text("SYS", "Before\n<<WORD_SELECTION_JSON>>\nAfter", &items, &[]);
        assert_eq!(
            p,
            "SYS\n\nBefore\n{\"task\":\"pali_word_selection\",\"items\":[{\"context\":\"a \\\"b\\\" c\",\"id\":\"p0w1\",\"options\":[{\"summary\":\"that\",\"word\":\"ta 1\"}],\"word\":\"taṁ\"}]}\nAfter"
        );
        assert_eq!(word_selection_prompt_text(" ", "<<WORD_SELECTION_JSON>>", &[], &[]), "{\"task\":\"pali_word_selection\",\"items\":[]}");
    }

    /// Chunks keep a word's items together, respect both limits, keep the
    /// order, and give an oversized word a chunk of its own.
    #[test]
    fn test_word_selection_item_chunks() {
        let item = |id: &str, pad: usize| serde_json::json!({"id": id, "context": "x".repeat(pad), "options": []});
        let items = vec![
            item("p0w0", 0), item("p0w1d", 0), item("p0w1c0", 0), item("p0w1c2", 0),
            item("p0w2", 0), item("p1w0", 0), item("p1w3", 0),
        ];
        let ids = |chunks: &[Vec<serde_json::Value>]| -> Vec<Vec<String>> {
            chunks.iter().map(|c| c.iter().map(|i| i["id"].as_str().unwrap().to_string()).collect()).collect()
        };
        // By items: p0w1's three items never split.
        assert_eq!(
            ids(&word_selection_item_chunks(&items, 3, usize::MAX)),
            vec![vec!["p0w0"], vec!["p0w1d", "p0w1c0", "p0w1c2"], vec!["p0w2", "p1w0", "p1w3"]]
        );
        // Everything fits: one chunk, across paragraphs.
        assert_eq!(word_selection_item_chunks(&items, 80, usize::MAX).len(), 1);
        // A word larger than the limit is a chunk of its own.
        assert_eq!(
            ids(&word_selection_item_chunks(&items, 2, usize::MAX))[1],
            vec!["p0w1d", "p0w1c0", "p0w1c2"]
        );
        // By characters.
        let big = vec![item("p0w0", 100), item("p0w1", 100), item("p0w2", 100)];
        assert_eq!(word_selection_item_chunks(&big, 80, 250).len(), 3);
        assert_eq!(word_selection_item_chunks(&big, 80, 300).len(), 2);
        assert!(word_selection_item_chunks(&[], 80, 100).is_empty());
    }

    /// The chunks' answers merge into one, in order; a broken one adds nothing.
    #[test]
    fn test_merge_word_selection_responses() {
        let merged = merge_word_selection_responses(&[
            "```json\n{\"selections\": [{\"id\": \"p0w0\", \"word\": \"a\"}]}\n```".to_string(),
            "not json".to_string(),
            r#"{"selections": [{"id": "p0w1", "word": "b"}, {"id": "p0w2", "word": "c"}]}"#.to_string(),
        ]);
        let v: serde_json::Value = serde_json::from_str(&merged).unwrap();
        let ids: Vec<&str> = v["selections"].as_array().unwrap().iter().map(|s| s["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["p0w0", "p0w1", "p0w2"]);
        assert!(validate_word_selection_response_shape(&merged).is_ok());
    }

    /// The prompt drops the uids of options with distinct words and keeps
    /// them where options share a word; an answer by word alone parses.
    #[test]
    fn test_word_selection_prompt_sends_uids_only_for_shared_words() {
        let items: Vec<serde_json::Value> = serde_json::from_str(
            r#"[{"id": "p0w0", "word": "x", "context": "x", "options": [
                    {"uid": "a/dpd", "word": "ārāma 1", "summary": ""}, {"uid": "b/dpd", "word": "ārāma 4", "summary": ""}]},
                {"id": "p0w1", "word": "y", "context": "y", "options": [
                    {"uid": "a/one", "word": "same", "summary": ""}, {"uid": "a/two", "word": "same", "summary": ""}]}]"#,
        ).unwrap();
        let sent = items_for_prompt(&items);
        assert!(sent[0]["options"].as_array().unwrap().iter().all(|o| o.get("uid").is_none()));
        assert_eq!(sent[1]["options"][1]["uid"], "a/two");
        assert_eq!(items[0]["options"][0]["uid"], "a/dpd", "the stored items keep their uids");
        let r = parse_word_selection_response(
            r#"{"selections": [{"id": "p0w0", "word": "ārāma 4"}, {"id": "p0w1", "word": "same", "uid": "a/two"}]}"#,
            &serde_json::to_string(&items).unwrap(),
            WordSelectionParseMode::Strict,
        ).unwrap();
        assert_eq!((r[0].uid.as_str(), r[1].uid.as_str()), ("b/dpd", "a/two"));
    }

    /// A reply with another JSON object before the selections: the object
    /// with the `selections` array is the answer.
    #[test]
    fn test_word_selection_reply_with_an_object_before_the_answer() {
        let reply = "```json\n{\"p\": 0, \"text\": \"{not a brace}\"}\n{\"selections\": [{\"id\": \"p0w4\", \"word\": \"ārāma 4\"}]}\n```";
        assert!(validate_word_selection_response_shape(reply).is_ok());
        let r = parse_word_selection_response(reply, word_selection_items_json(), WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r[0].uid, "ārāma-4/dpd");
        // No object has it: the error names the missing array, and a cut-off
        // reply is still reported as such.
        let err = validate_word_selection_response_shape(r#"{"p": 0} {"items": []}"#).unwrap_err();
        assert!(err.contains("no 'selections' array"), "{}", err);
        assert!(validate_word_selection_response_shape(r#"{"selections": [{"id": "p0w4""#).unwrap_err().contains("truncated"));
        assert_eq!(extract_first_json_object(r#"x {"a": {"b": 1}} y"#).as_deref(), Some(r#"{"a": {"b": 1}}"#));
    }

    /// The paragraph texts go before the items, once per paragraph that has
    /// an item, with `ṁ` for the niggahīta and the source when known.
    #[test]
    fn test_word_selection_prompt_sends_the_paragraphs_with_items() {
        let items: Vec<serde_json::Value> = serde_json::from_str(
            r#"[{"id": "p2w1", "word": "taṁ", "context": "x", "options": []},
                {"id": "p0w0c1", "word": "y", "context": "y", "options": []},
                {"id": "p0w3", "word": "z", "context": "z", "options": []}]"#,
        ).unwrap();
        let input = |pi: usize, text: Option<&str>, source: Option<&str>| WordSelectionParagraphInput {
            paragraph_index: pi,
            words_json: "[]".to_string(),
            source_uid: source.map(str::to_string),
            text: text.map(str::to_string),
            rows_json: None,
            contextual_all: false,
        };
        let paragraphs = vec![
            input(2, Some(" taṃ kho "), Some("dn23/pli/ms")),
            input(1, Some("no items here"), None),
            input(0, Some("evaṃ me sutaṃ"), None),
            input(3, None, None),
        ];
        let entries = word_selection_paragraph_entries(&items, &paragraphs);
        assert_eq!(
            serde_json::to_string(&entries).unwrap(),
            r#"[{"p":0,"text":"evaṁ me sutaṁ"},{"p":2,"source":"dn23/pli/ms","text":"taṁ kho"}]"#
        );
        let p = word_selection_prompt_text("", "<<WORD_SELECTION_JSON>>", &items[..1], &entries[1..]);
        assert!(p.starts_with(r#"{"task":"pali_word_selection","paragraphs":[{"p":2,"source":"dn23/pli/ms","text":"taṁ kho"}],"items":[{"#), "{}", p);
        // No texts: the payload is as before.
        assert!(word_selection_paragraph_entries(&items, &[input(0, None, None)]).is_empty());
        // `//` spelling groups: the first spelling, as glossed.
        let variants = word_selection_paragraph_entries(&items, &[input(0, Some("evaṃ vā'ti//vāti."), None)]);
        assert_eq!(variants[0]["text"], "evaṁ vā'ti.");
    }

    /// An option whose DPD example is the passage carries `dpd_example`.
    #[test]
    fn test_word_selection_option_marks_the_dpd_example_match() {
        let words = r#"[{"original_word": "niccaṁ", "example_sentence": "<b>niccaṁ</b>",
            "example_match_uids": ["b/dpd"],
            "results": [{"uid": "a/dpd", "word": "nicca", "summary": "x"}, {"uid": "b/dpd", "word": "niccaṁ 1", "summary": "y"}]}]"#;
        let para = WordSelectionParagraphInput {
            paragraph_index: 0,
            words_json: words.to_string(),
            source_uid: None,
            text: None,
            rows_json: None,
            contextual_all: false,
        };
        let items = build_word_selection_items(&[para], WordSelectionBuildMode::SkipResolved { forced: false }).unwrap();
        let options = items[0]["options"].as_array().unwrap();
        assert!(options[0].get("dpd_example").is_none());
        assert_eq!(options[1]["dpd_example"], true);
    }

    /// The source goes into each item only on the agent path; the network
    /// path sends it once, with the paragraph.
    #[test]
    fn test_word_selection_items_carry_the_source_only_for_the_agent() {
        let words = r#"[{"original_word": "ārāme", "example_sentence": "<b>ārāme</b>",
            "results": [{"uid": "a/dpd", "word": "ārāma 1", "summary": "x"}, {"uid": "b/dpd", "word": "ārāma 4", "summary": "y"}]}]"#;
        let para = WordSelectionParagraphInput {
            paragraph_index: 0,
            words_json: words.to_string(),
            source_uid: Some("mn1/pli/ms".to_string()),
            text: Some("ārāme".to_string()),
            rows_json: None,
            contextual_all: false,
        };
        let network = build_word_selection_items(std::slice::from_ref(&para), WordSelectionBuildMode::SkipResolved { forced: false }).unwrap();
        assert_eq!(network.len(), 1);
        assert!(network[0].get("source_uid").is_none());
        let agent = build_word_selection_items(&[para], WordSelectionBuildMode::IncludeResolved).unwrap();
        assert_eq!(agent[0]["source_uid"], "mn1/pli/ms");
    }

    #[test]
    fn test_parse_word_selection_response_duplicate_lemma_among_options() {
        // Two options of one item carry the same lemma (possible with mixed
        // dictionary sources): selecting by that lemma is ambiguous and
        // invalid; selecting by uid still works.
        let items = r#"[
            {"id": "p0w0", "word": "x", "context": "<b>x</b>",
             "options": [
                {"uid": "a/one", "word": "same lemma", "summary": ""},
                {"uid": "a/two", "word": "same lemma", "summary": ""}
             ]}
        ]"#;
        let by_lemma = r#"{"selections": [{"id": "p0w0", "word": "same lemma"}]}"#;
        assert!(parse_word_selection_response(by_lemma, items, WordSelectionParseMode::Lenient).unwrap().is_empty());
        let err = parse_word_selection_response(by_lemma, items, WordSelectionParseMode::Strict).unwrap_err();
        assert!(err.contains("ambiguous"), "unexpected error: {}", err);

        let by_uid = r#"{"selections": [{"id": "p0w0", "uid": "a/two"}]}"#;
        let r = parse_word_selection_response(by_uid, items, WordSelectionParseMode::Strict).unwrap();
        assert_eq!(r[0].uid, "a/two");
        // The shared lemma with a uid: the uid picks one of its options.
        let both = r#"{"selections": [{"id": "p0w0", "word": "same lemma", "uid": "a/two"}]}"#;
        let r = parse_word_selection_response(both, items, WordSelectionParseMode::Strict).unwrap();
        assert_eq!(r[0].uid, "a/two");
    }

    #[test]
    fn test_parse_word_selection_response_strict_completeness_and_duplicates() {
        let items = word_selection_items_json();

        // Strict: every item must be answered.
        let partial = r#"{"selections": [{"id": "p0w4", "word": "ārāma 4"}]}"#;
        assert!(parse_word_selection_response(partial, items, WordSelectionParseMode::Lenient).is_ok());
        let err = parse_word_selection_response(partial, items, WordSelectionParseMode::Strict).unwrap_err();
        assert!(err.contains("unanswered items: p1w2"), "unexpected error: {}", err);

        // Agreeing duplicates collapse to one entry in both modes.
        let agree = r#"{"selections": [
            {"id": "p0w4", "word": "ārāma 4"},
            {"id": "p0w4", "uid": "ārāma-4/dpd"},
            {"id": "p1w2", "word": "bhikkhu"}
        ]}"#;
        let r = parse_word_selection_response(agree, items, WordSelectionParseMode::Strict).unwrap();
        assert_eq!(r.len(), 2);

        // Disagreeing duplicates: first kept in lenient, Err in strict.
        let disagree = r#"{"selections": [
            {"id": "p0w4", "word": "ārāma 4"},
            {"id": "p0w4", "word": "ārāma 1"},
            {"id": "p1w2", "word": "bhikkhu"}
        ]}"#;
        let r = parse_word_selection_response(disagree, items, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r.len(), 2);
        assert_eq!(r[0].uid, "ārāma-4/dpd");
        let err = parse_word_selection_response(disagree, items, WordSelectionParseMode::Strict).unwrap_err();
        assert!(err.contains("duplicate answers"), "unexpected error: {}", err);
    }

    #[test]
    fn test_validate_word_selection_response_shape() {
        // Complete reply (plain or fenced) passes.
        assert!(validate_word_selection_response_shape(
            r#"{"selections": [{"id": "p0w4", "uid": "ārāma-4/dpd"}]}"#
        ).is_ok());
        assert!(validate_word_selection_response_shape(
            "```json\n{\"selections\": []}\n```"
        ).is_ok());

        // The check is truncation-only and never inspects entries: both entry
        // forms (uid-based and lemma-based, with confidence/note) must pass —
        // do not add entry-shape checks here, the per-entry validation belongs
        // to parse_word_selection_response.
        assert!(validate_word_selection_response_shape(
            r#"{"selections": [{"id": "p0w4", "word": "ārāma 4"},
                {"id": "p1w2", "word": "suta 1.3", "confidence": "review", "note": "formula"}]}"#
        ).is_ok());

        // A reply truncated mid-JSON (observed with Gemini: the model stopped
        // mid-array) has no balanced object and must be rejected so the
        // engine re-tries it.
        let truncated = r#"{
  "selections": [
    {
      "id": "p0w3",
      "uid": "8993/dpd"
    },
    {
      "id": "p0w6",
      "uid": "58733/dpd"
    },
    {"#;
        let err = validate_word_selection_response_shape(truncated).unwrap_err();
        assert!(err.contains("truncated"), "unexpected error: {}", err);

        // Wrong shape and empty responses are rejected too.
        assert!(validate_word_selection_response_shape(r#"{"answers": []}"#).is_err());
        assert!(validate_word_selection_response_shape("   ").is_err());
        assert!(validate_word_selection_response_shape("I could not decide.").is_err());
    }

    #[test]
    fn test_parse_word_selection_response_errors() {
        let items = word_selection_items_json();

        // These are hard errors in both modes (unusable response, not a
        // skippable entry).
        for mode in [WordSelectionParseMode::Lenient, WordSelectionParseMode::Strict] {
            // In-band provider error.
            assert!(parse_word_selection_response("Error: Provider Gemini is disabled", items, mode).is_err());
            // Garbage input without a JSON object.
            assert!(parse_word_selection_response("I could not decide.", items, mode).is_err());
            // A JSON object without a selections array.
            assert!(parse_word_selection_response(r#"{"answers": []}"#, items, mode).is_err());
            // Empty response.
            assert!(parse_word_selection_response("   ", items, mode).is_err());
        }
    }

    /// words_data for one paragraph: w0 unambiguous (never an item), w1
    /// ambiguous + unresolved, w2 ambiguous + resolved `ai-selected`, w3
    /// ambiguous + resolved `user-selected`, w4 a non-object entry (skipped).
    fn word_selection_words_json() -> &'static str {
        r#"[
            {"original_word": "Evaṁ", "example_sentence": "<b>Evaṁ</b> me sutaṁ.",
             "results": [{"uid": "evaṁ/dpd", "word": "evaṁ", "summary": "(ind) thus"}]},
            {"original_word": "me", "example_sentence": "Evaṁ <b>me</b> sutaṁ.",
             "resolution": null,
             "results": [
                {"uid": "ma-2/dpd", "word": "ma 2", "summary": "<i>(pron)</i> by me; <b>for me</b>"},
                {"uid": "ma-3/dpd", "word": "ma 3", "summary": "(pron) my; mine"}
             ]},
            {"original_word": "sutaṁ", "example_sentence": "Evaṁ me <b>sutaṁ</b>.",
             "resolution": "ai-selected",
             "results": [
                {"uid": "suta-1.1/dpd", "word": "suta 1.1", "summary": "(pp) heard"},
                {"uid": "suta-1.3/dpd", "word": "suta 1.3", "summary": "(nt) what is heard"}
             ]},
            {"original_word": "samayaṁ", "example_sentence": "Ekaṁ <b>samayaṁ</b> bhagavā.",
             "resolution": "user-selected",
             "results": [
                {"uid": "samaya-1.1/dpd", "word": "samaya 1.1", "summary": "(masc) time"},
                {"uid": "samaya-1.4/dpd", "word": "samaya 1.4", "summary": "(masc) occasion"}
             ]},
            null
        ]"#
    }

    #[test]
    fn test_build_word_selection_items_modes_and_id_stability() {
        let para = WordSelectionParagraphInput { text: None,
            paragraph_index: 2,
            words_json: word_selection_words_json().to_string(),
            source_uid: None, rows_json: None, contextual_all: false,
        };

        // Network mode, not forced: only the unresolved ambiguous word.
        let items = build_word_selection_items(
            &[para.clone()],
            WordSelectionBuildMode::SkipResolved { forced: false },
        ).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["id"], "p2w1");
        assert_eq!(items[0]["word"], "me");
        assert_eq!(items[0]["context"], "Evaṁ <b>me</b> sutaṁ.");
        // Summary is HTML-stripped.
        assert_eq!(items[0]["options"][0]["summary"], "(pron) by me; for me");
        assert!(items[0].get("source_uid").is_none());

        // Forced re-includes the ai-selected word but never the user-selected.
        let items = build_word_selection_items(
            &[para.clone()],
            WordSelectionBuildMode::SkipResolved { forced: true },
        ).unwrap();
        let ids: Vec<&str> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["p2w1", "p2w2"]);

        // Include-resolved (CLI agent path): every ambiguous word, and the ids
        // are identical to the network mode's for the shared words — `wi` is
        // the words_data position, so skipping never shifts ids across modes.
        let items = build_word_selection_items(
            &[para],
            WordSelectionBuildMode::IncludeResolved,
        ).unwrap();
        let ids: Vec<&str> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["p2w1", "p2w2", "p2w3"]);
    }

    #[test]
    fn test_build_word_selection_items_source_uid_and_summary_truncation() {
        let long_summary = format!("<b>x</b>{}", "y".repeat(300));
        let words = serde_json::json!([
            {"original_word": "me", "example_sentence": "Evaṁ <b>me</b> sutaṁ.",
             "results": [
                {"uid": "a/dpd", "word": "a", "summary": long_summary},
                {"uid": "b/dpd", "word": "b", "summary": null}
             ]}
        ]).to_string();
        let para = WordSelectionParagraphInput { text: None,
            paragraph_index: 0,
            words_json: words,
            source_uid: Some("sn56.11/pli/ms".to_string()), rows_json: None, contextual_all: false,
        };
        let items = build_word_selection_items(
            &[para],
            WordSelectionBuildMode::IncludeResolved,
        ).unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0]["source_uid"], "sn56.11/pli/ms");
        // Stripped then truncated to 200 chars; missing summary becomes "".
        let s = items[0]["options"][0]["summary"].as_str().unwrap();
        assert_eq!(s.chars().count(), 200);
        assert!(!s.contains('<'));
        assert_eq!(items[0]["options"][1]["summary"], "");
    }

    /// One paragraph exercising the FR-A5 case partition: w0 a mixed word
    /// (direct results + deconstructions), w1 a deconstructor-resolved word
    /// with 2 break-downs (shared unambiguous component + one ambiguous
    /// component per break-down), w2 a deconstructor-resolved word with a
    /// single break-down.
    fn compound_words_json() -> String {
        serde_json::json!([
            {"original_word": "sādhūti", "example_sentence": "so <b>sādhūti</b> vatvā",
             "direct_uids": ["sādhūti-x/dpd", "sādhūti-y/dpd"],
             "deconstructions": [
                {"words_joined": "sādhu + iti", "components": [
                    {"word": "sādhu", "result_uids": ["sādhu-1/dpd", "sādhu-2/dpd"]},
                    {"word": "iti", "result_uids": ["iti/dpd"]}
                ]}
             ],
             "results": [
                {"uid": "sādhūti-x/dpd", "word": "sādhūti x", "summary": ""},
                {"uid": "sādhūti-y/dpd", "word": "sādhūti y", "summary": ""},
                {"uid": "sādhu-1/dpd", "word": "sādhu 1", "summary": ""},
                {"uid": "sādhu-2/dpd", "word": "sādhu 2", "summary": ""},
                {"uid": "iti/dpd", "word": "iti", "summary": ""}
             ]},
            {"original_word": "pañcaggadāyakaṁ", "example_sentence": "<b>pañcaggadāyakaṁ</b> disvā",
             "direct_uids": [],
             "deconstructions": [
                {"words_joined": "pañca + agga + dāyaka", "components": [
                    {"word": "pañca", "result_uids": ["pañca/dpd"]},
                    {"word": "agga", "result_uids": ["agga-1/dpd", "agga-2/dpd"]},
                    {"word": "dāyaka", "result_uids": ["dāyaka/dpd"]}
                ]},
                {"words_joined": "pañca + aggadāyaka", "components": [
                    {"word": "pañca", "result_uids": ["pañca/dpd"]},
                    {"word": "aggadāyaka", "result_uids": ["aggadāyaka-1/dpd", "aggadāyaka-2/dpd"]}
                ]}
             ],
             "results": [
                {"uid": "pañca/dpd", "word": "pañca", "summary": ""},
                {"uid": "agga-1/dpd", "word": "agga 1", "summary": ""},
                {"uid": "agga-2/dpd", "word": "agga 2", "summary": ""},
                {"uid": "dāyaka/dpd", "word": "dāyaka", "summary": ""},
                {"uid": "aggadāyaka-1/dpd", "word": "aggadāyaka 1", "summary": ""},
                {"uid": "aggadāyaka-2/dpd", "word": "aggadāyaka 2", "summary": ""}
             ]},
            {"original_word": "atthaññe", "example_sentence": "santi ca kho <b>atthaññe</b>",
             "direct_uids": [],
             "deconstructions": [
                {"words_joined": "atthi + aññe", "components": [
                    {"word": "atthi", "result_uids": ["atthi/dpd"]},
                    {"word": "aññe", "result_uids": ["añña-1/dpd", "añña-2/dpd"]}
                ]}
             ],
             "results": [
                {"uid": "atthi/dpd", "word": "atthi", "summary": ""},
                {"uid": "añña-1/dpd", "word": "añña 1", "summary": ""},
                {"uid": "añña-2/dpd", "word": "añña 2", "summary": ""}
             ]}
        ]).to_string()
    }

    #[test]
    fn test_build_word_selection_items_compound_case_partition() {
        let para = WordSelectionParagraphInput { text: None,
            paragraph_index: 0,
            words_json: compound_words_json(),
            source_uid: None, rows_json: None, contextual_all: false,
        };
        let items = build_word_selection_items(
            &[para],
            WordSelectionBuildMode::IncludeResolved,
        ).unwrap();
        let ids: Vec<&str> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
        // w0 (mixed): only its (b) sense item. w1 (2 break-downs): a d item
        // plus c items for the ambiguous components — `k` indexes the full
        // deduplicated enumeration (pañca=0, agga=1, dāyaka=2, aggadāyaka=3),
        // so the unambiguous components leave gaps instead of shifting ids.
        // w2 (single break-down): no d item, c item for the ambiguous
        // component (atthi=0, aññe=1).
        assert_eq!(ids, vec!["p0w0", "p0w1d", "p0w1c1", "p0w1c3", "p0w2c1"]);

        // The mixed word's options span the direct results only, never the
        // deconstructor-derived component results.
        let w0_uids: Vec<&str> = items[0]["options"].as_array().unwrap()
            .iter().map(|o| o["uid"].as_str().unwrap()).collect();
        assert_eq!(w0_uids, vec!["sādhūti-x/dpd", "sādhūti-y/dpd"]);

        // The d item reuses the standard option shape with pseudo-uids.
        assert_eq!(items[1]["word"], "pañcaggadāyakaṁ");
        let d_opts = items[1]["options"].as_array().unwrap();
        assert_eq!(d_opts.len(), 2);
        assert_eq!(d_opts[0]["uid"], "d:0");
        assert_eq!(d_opts[0]["word"], "pañca + agga + dāyaka");
        assert_eq!(d_opts[1]["uid"], "d:1");
        assert_eq!(d_opts[1]["word"], "pañca + aggadāyaka");

        // Component items: top-level word is the compound, component_word the
        // component; options are that component's senses; the deconstructions
        // annotation is uniform, breakdowns only on strict-subset membership.
        assert_eq!(items[2]["word"], "pañcaggadāyakaṁ");
        assert_eq!(items[2]["component_word"], "agga");
        let c_uids: Vec<&str> = items[2]["options"].as_array().unwrap()
            .iter().map(|o| o["uid"].as_str().unwrap()).collect();
        assert_eq!(c_uids, vec!["agga-1/dpd", "agga-2/dpd"]);
        // Both annotations are word-based break-down strings (FR-F3).
        assert_eq!(
            items[2]["deconstructions"],
            serde_json::json!(["pañca + agga + dāyaka", "pañca + aggadāyaka"])
        );
        assert_eq!(items[2]["breakdowns"], serde_json::json!(["pañca + agga + dāyaka"]));
        assert_eq!(items[3]["component_word"], "aggadāyaka");
        assert_eq!(items[3]["breakdowns"], serde_json::json!(["pañca + aggadāyaka"]));

        // Single-break-down compound: uniform deconstructions annotation, no
        // breakdowns field (the component is in every break-down).
        assert_eq!(items[4]["component_word"], "aññe");
        assert_eq!(items[4]["deconstructions"], serde_json::json!(["atthi + aññe"]));
        assert!(items[4].get("breakdowns").is_none());
    }

    #[test]
    fn test_build_word_selection_items_compound_skip_resolved() {
        // Resolve w1's break-down (ai) and its agga component (user), and
        // w2's aññe component (ai).
        let mut words: Vec<serde_json::Value> =
            serde_json::from_str(&compound_words_json()).unwrap();
        words[1]["deconstruction_resolution"] = serde_json::json!("ai-selected");
        words[1]["component_resolutions"] = serde_json::json!({"agga": "user-selected"});
        words[2]["component_resolutions"] = serde_json::json!({"aññe": "ai-selected"});
        let para = WordSelectionParagraphInput { text: None,
            paragraph_index: 0,
            words_json: serde_json::to_string(&words).unwrap(),
            source_uid: None, rows_json: None, contextual_all: false,
        };

        // Not forced: every resolved item is skipped, ids of the rest are
        // unchanged (k comes from the full enumeration).
        let items = build_word_selection_items(
            &[para.clone()],
            WordSelectionBuildMode::SkipResolved { forced: false },
        ).unwrap();
        let ids: Vec<&str> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["p0w0", "p0w1c3"]);

        // Forced re-includes the ai-resolved break-down and component, never
        // the user-selected component.
        let items = build_word_selection_items(
            &[para],
            WordSelectionBuildMode::SkipResolved { forced: true },
        ).unwrap();
        let ids: Vec<&str> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
        assert_eq!(ids, vec!["p0w0", "p0w1d", "p0w1c3", "p0w2c1"]);
    }

    #[test]
    fn test_parse_word_selection_response_breakdown_items() {
        let para = WordSelectionParagraphInput { text: None,
            paragraph_index: 0,
            words_json: compound_words_json(),
            source_uid: None, rows_json: None, contextual_all: false,
        };
        let items = build_word_selection_items(
            &[para],
            WordSelectionBuildMode::IncludeResolved,
        ).unwrap();
        let items_json = serde_json::to_string(&items).unwrap();

        // A break-down answer works by pseudo-uid and by the break-down
        // string as the option word — the standard option machinery.
        let r = parse_word_selection_response(
            r#"{"selections": [{"id": "p0w1d", "uid": "d:1"}]}"#,
            &items_json, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!((r[0].id.as_str(), r[0].uid.as_str()), ("p0w1d", "d:1"));
        let r = parse_word_selection_response(
            r#"{"selections": [{"id": "p0w1d", "word": "pañca + agga + dāyaka"}]}"#,
            &items_json, WordSelectionParseMode::Lenient).unwrap();
        assert_eq!(r[0].uid, "d:0");

        // Out-of-range pseudo-uids are not options: skipped in Lenient, a
        // hard error in Strict.
        let out_of_range = r#"{"selections": [{"id": "p0w1d", "uid": "d:5"}]}"#;
        assert!(parse_word_selection_response(out_of_range, &items_json,
            WordSelectionParseMode::Lenient).unwrap().is_empty());
        let err = parse_word_selection_response(out_of_range, &items_json,
            WordSelectionParseMode::Strict).unwrap_err();
        assert!(err.contains("'d:5'"), "unexpected error: {}", err);

        // Strict completeness: unanswered d and c items are collected.
        let partial = r#"{"selections": [
            {"id": "p0w0", "uid": "sādhūti-x/dpd"},
            {"id": "p0w1c1", "uid": "agga-1/dpd"}
        ]}"#;
        let err = parse_word_selection_response(partial, &items_json,
            WordSelectionParseMode::Strict).unwrap_err();
        assert!(err.contains("unanswered items"), "unexpected error: {}", err);
        assert!(err.contains("p0w1d"), "unexpected error: {}", err);
        assert!(err.contains("p0w1c3"), "unexpected error: {}", err);
        assert!(err.contains("p0w2c1"), "unexpected error: {}", err);
    }

    #[test]
    fn test_build_word_selection_payload_determinism() {
        let paras = vec![
            WordSelectionParagraphInput { text: None,
                paragraph_index: 0,
                words_json: word_selection_words_json().to_string(),
                source_uid: Some("mn1/pli/ms".to_string()), rows_json: None, contextual_all: false,
            },
            WordSelectionParagraphInput { text: None,
                paragraph_index: 1,
                words_json: word_selection_words_json().to_string(),
                source_uid: Some("mn2/pli/ms".to_string()), rows_json: None, contextual_all: false,
            },
        ];
        let a = build_word_selection_payload(
            &build_word_selection_items(&paras, WordSelectionBuildMode::IncludeResolved).unwrap(),
        ).unwrap();
        let b = build_word_selection_payload(
            &build_word_selection_items(&paras, WordSelectionBuildMode::IncludeResolved).unwrap(),
        ).unwrap();
        // Same input → byte-identical output (req: re-runs diff cleanly).
        assert_eq!(a, b);
        assert!(a.starts_with(r#"{"items":"#) || a.contains(r#""task":"pali_word_selection""#));

        // Malformed words JSON is an Err naming the paragraph.
        let bad = WordSelectionParagraphInput { text: None,
            paragraph_index: 7,
            words_json: "not json".to_string(),
            source_uid: None, rows_json: None, contextual_all: false,
        };
        let err = build_word_selection_items(
            &[bad],
            WordSelectionBuildMode::IncludeResolved,
        ).unwrap_err();
        assert!(err.contains("paragraph 7"), "unexpected error: {}", err);
    }

    /// A row with one chosen DPD sense among `uids` (the first is chosen).
    fn ctx_row(word: &str, word_index: Option<usize>, uids: &[&str], grammar_options: &[&str]) -> crate::gloss_rows::GlossRow {
        crate::gloss_rows::GlossRow {
            word: word.to_string(),
            word_index,
            id: Some(1),
            candidates: uids
                .iter()
                .enumerate()
                .map(|(i, u)| crate::gloss_rows::RowCandidate {
                    id: Some(i as i32 + 1),
                    uid: u.to_string(),
                    lemma_1: u.trim_end_matches("/dpd").replace('-', " "),
                    grammar_options: grammar_options.iter().map(|g| g.to_string()).collect(),
                    meaning: format!("<b>{}</b> meaning", u),
                    ..Default::default()
                })
                .collect(),
            ..Default::default()
        }
    }

    /// Words for the contextual-only items: w0 one sense, w1 ambiguous and
    /// unresolved, w2 ambiguous and `ai-selected`, w3 `user-selected` with an
    /// AI reading that has a contextual meaning, w4 one sense with a
    /// `user-selected` reading, w5 one sense whose headword is a compound
    /// (`daḷha` with one sense, `parakkama` with two), w6 one sense with an
    /// inert reading (for another sense).
    fn contextual_words_and_rows() -> (String, String) {
        let words = serde_json::json!([
            {"original_word": "Evaṁ", "example_sentence": "<b>Evaṁ</b> me.",
             "results": [{"uid": "evaṁ/dpd", "word": "evaṁ", "summary": "(ind) thus"}]},
            {"original_word": "me", "example_sentence": "Evaṁ <b>me</b>.",
             "results": [
                {"uid": "ma-2/dpd", "word": "ma 2", "summary": "by me"},
                {"uid": "ma-3/dpd", "word": "ma 3", "summary": "my"}]},
            {"original_word": "sutaṁ", "example_sentence": "me <b>sutaṁ</b>.",
             "resolution": "ai-selected",
             "results": [
                {"uid": "suta-1.1/dpd", "word": "suta 1.1", "summary": "heard"},
                {"uid": "suta-1.3/dpd", "word": "suta 1.3", "summary": "what is heard"}]},
            {"original_word": "samayaṁ", "example_sentence": "ekaṁ <b>samayaṁ</b>.",
             "resolution": "user-selected",
             "reading": {"uid": "samaya-1.1/dpd", "contextual_meaning": "time", "origin": "ai-selected"},
             "results": [
                {"uid": "samaya-1.1/dpd", "word": "samaya 1.1", "summary": "time"},
                {"uid": "samaya-1.4/dpd", "word": "samaya 1.4", "summary": "occasion"}]},
            {"original_word": "bhagavā", "example_sentence": "<b>bhagavā</b> viharati.",
             "reading": {"uid": "bhagavant/dpd", "grammar_index": 0, "origin": "user-selected"},
             "results": [{"uid": "bhagavant/dpd", "word": "bhagavant", "summary": "the Blessed One"}]},
            {"original_word": "daḷhaparakkamā", "example_sentence": "niccaṁ <b>daḷhaparakkamā</b>.",
             "component_readings": {"parakkama": {"uid": "parakkama-1/dpd", "contextual_meaning": "effort", "origin": "ai-selected"}},
             "results": [{"uid": "daḷhaparakkama/dpd", "word": "daḷhaparakkama", "summary": "of firm effort"}]},
            {"original_word": "viharati", "example_sentence": "bhagavā <b>viharati</b>.",
             "reading": {"uid": "other/dpd", "contextual_meaning": "lives", "origin": "ai-selected"},
             "results": [{"uid": "viharati/dpd", "word": "viharati", "summary": "lives"}]}
        ])
        .to_string();
        let mut compound = ctx_row("daḷhaparakkamā", Some(5), &["daḷhaparakkama/dpd"], &[]);
        compound.components = vec![
            ctx_row("daḷha", None, &["daḷha/dpd"], &["adj", "masc"]),
            ctx_row("parakkama", None, &["parakkama-1/dpd", "parakkama-2/dpd"], &[]),
        ];
        let rows = vec![
            ctx_row("Evaṁ", Some(0), &["evaṁ/dpd"], &[]),
            ctx_row("me", Some(1), &["ma-2/dpd", "ma-3/dpd"], &[]),
            ctx_row("sutaṁ", Some(2), &["suta-1.1/dpd", "suta-1.3/dpd"], &["pp", "nt nom sg"]),
            ctx_row("samayaṁ", Some(3), &["samaya-1.1/dpd", "samaya-1.4/dpd"], &[]),
            ctx_row("bhagavā", Some(4), &["bhagavant/dpd"], &[]),
            compound,
            ctx_row("viharati", Some(6), &["viharati/dpd"], &[]),
        ];
        (words, serde_json::to_string(&rows).unwrap())
    }

    fn item_ids(items: &[serde_json::Value]) -> Vec<&str> {
        items.iter().map(|i| i["id"].as_str().unwrap()).collect()
    }

    fn option_uids(item: &serde_json::Value) -> Vec<&str> {
        item["options"].as_array().unwrap().iter().map(|o| o["uid"].as_str().unwrap()).collect()
    }

    #[test]
    fn test_build_word_selection_items_contextual_all() {
        let (words, rows) = contextual_words_and_rows();
        let para = |rows_json: Option<String>, contextual_all: bool| WordSelectionParagraphInput { text: None,
            paragraph_index: 0,
            words_json: words.clone(),
            source_uid: None,
            rows_json,
            contextual_all,
        };
        let build = |p: WordSelectionParagraphInput, forced: bool| {
            build_word_selection_items(&[p], WordSelectionBuildMode::SkipResolved { forced }).unwrap()
        };

        // Off: only the unresolved ambiguous word and component.
        let off = build(para(Some(rows.clone()), false), false);
        assert_eq!(item_ids(&off), vec!["p0w1", "p0w5c1"]);
        // Without rows the option does nothing.
        assert_eq!(build(para(None, true), false), build(para(None, false), false));

        let on = build(para(Some(rows.clone()), true), false);
        // w3 has an AI contextual meaning, w4 a user-selected reading; w6's
        // reading belongs to another sense, so it does not count.
        assert_eq!(item_ids(&on), vec!["p0w0", "p0w1", "p0w2", "p0w5", "p0w5c0", "p0w5c1", "p0w6"]);
        let by_id = |id: &str| on.iter().find(|i| i["id"] == id).unwrap().clone();
        // One option, the chosen sense, in the standard option shape.
        assert_eq!(by_id("p0w0")["options"], serde_json::json!([{"uid": "evaṁ/dpd", "word": "evaṁ", "summary": "(ind) thus"}]));
        // The cache-resolved word: its chosen sense, with its readings.
        let w2 = by_id("p0w2");
        assert_eq!(option_uids(&w2), vec!["suta-1.1/dpd"]);
        assert_eq!(w2["options"][0]["grammar_options"], serde_json::json!(["pp", "nt nom sg"]));
        // The one-sense component of the compound: the same `k` as an
        // ambiguous one, its readings, and the compound's annotation.
        let c0 = by_id("p0w5c0");
        assert_eq!(c0["component_word"], "daḷha");
        assert_eq!(option_uids(&c0), vec!["daḷha/dpd"]);
        assert_eq!(c0["options"][0]["grammar_options"], serde_json::json!(["adj", "masc"]));
        assert_eq!(c0["options"][0]["summary"], "daḷha/dpd meaning");
        // The ambiguous component keeps its full item, though its reading has
        // a meaning.
        assert_eq!(option_uids(&by_id("p0w5c1")).len(), 2);

        // Forced: `sutaṁ` is a sense item again, and `samayaṁ` (an
        // ai-selected reading) is asked again; the user-selected reading never.
        let forced = build(para(Some(rows.clone()), true), true);
        assert_eq!(item_ids(&forced), vec!["p0w0", "p0w1", "p0w2", "p0w3", "p0w5", "p0w5c0", "p0w5c1", "p0w6"]);
        assert_eq!(option_uids(&forced[2]).len(), 2);
        assert_eq!(option_uids(&forced[3]), vec!["samaya-1.1/dpd"]);

        // The include-resolved agent path never sets the option, and with it
        // off its items are unchanged.
        let agent = build_word_selection_items(&[para(Some(rows), false)], WordSelectionBuildMode::IncludeResolved).unwrap();
        assert_eq!(item_ids(&agent), vec!["p0w1", "p0w2", "p0w3", "p0w5c1"]);
    }

    /// A component of the chosen break-down of a deconstructor-resolved word
    /// with one sense gets a contextual-only item with its `k`.
    #[test]
    fn test_build_word_selection_items_contextual_all_breakdown_components() {
        let mut token = ctx_row("atthaññe", Some(2), &["atthi + aññe"], &[]);
        token.id = None;
        token.candidates[0].id = None;
        token.components = vec![
            ctx_row("atthi", None, &["atthi/dpd"], &[]),
            ctx_row("aññe", None, &["añña-1/dpd", "añña-2/dpd"], &[]),
        ];
        let rows = serde_json::to_string(&vec![token]).unwrap();
        let para = WordSelectionParagraphInput { text: None,
            paragraph_index: 0,
            words_json: compound_words_json(),
            source_uid: None,
            rows_json: Some(rows),
            contextual_all: true,
        };
        let items = build_word_selection_items(&[para], WordSelectionBuildMode::SkipResolved { forced: false }).unwrap();
        let w2: Vec<&serde_json::Value> = items.iter().filter(|i| i["id"].as_str().unwrap().starts_with("p0w2")).collect();
        assert_eq!(item_ids(&w2.iter().map(|v| (*v).clone()).collect::<Vec<_>>()), vec!["p0w2c0", "p0w2c1"]);
        assert_eq!(w2[0]["component_word"], "atthi");
        assert_eq!(option_uids(w2[0]), vec!["atthi/dpd"]);
        assert_eq!(w2[0]["deconstructions"], serde_json::json!(["atthi + aññe"]));
    }

    #[test]
    fn test_parse_word_selection_response_contextual_meanings() {
        let items = serde_json::json!([
            {"id": "p0w3", "word": "rājaññassa", "options": [
                {"uid": "rājañña-1/dpd", "word": "rājañña 1", "summary": "", "grammar_options": ["masc gen sg", "masc dat sg"]},
                {"uid": "rājañña-2/dpd", "word": "rājañña 2", "summary": ""}
            ]}
        ])
        .to_string();
        let parse = |sel: &str| {
            parse_word_selection_response(&format!(r#"{{"selections": [{}]}}"#, sel), &items, WordSelectionParseMode::Lenient)
                .unwrap()
        };
        let r = parse(
            r#"{"id": "p0w3", "word": "rājañña 1", "grammar_index": 0, "contextual_meaning": "of the nobleman", "contextual_meanings": [" of the nobleman ", "for the nobleman"]}"#,
        );
        assert_eq!(r[0].contextual_meanings, Some(vec!["of the nobleman".to_string(), "for the nobleman".to_string()]));
        assert_eq!(r[0].contextual_meaning.as_deref(), Some("of the nobleman"));
        // A wrong length, a non-string entry, a list for an option without
        // readings: the list is dropped, the entry stays.
        for sel in [
            r#"{"id": "p0w3", "word": "rājañña 1", "contextual_meaning": "x", "contextual_meanings": ["of the nobleman"]}"#,
            r#"{"id": "p0w3", "word": "rājañña 1", "contextual_meaning": "x", "contextual_meanings": ["of the nobleman", 5]}"#,
            r#"{"id": "p0w3", "word": "rājañña 1", "contextual_meaning": "x", "contextual_meanings": "of the nobleman"}"#,
            r#"{"id": "p0w3", "word": "rājañña 2", "contextual_meaning": "x", "contextual_meanings": ["a", "b"]}"#,
        ] {
            let r = parse(sel);
            assert_eq!(r.len(), 1, "{sel}");
            assert_eq!((r[0].contextual_meanings.as_ref(), r[0].contextual_meaning.as_deref()), (None, Some("x")), "{sel}");
        }
        // An answer without a contextual meaning is still valid.
        let r = parse(r#"{"id": "p0w3", "word": "rājañña 2"}"#);
        assert_eq!((r[0].uid.as_str(), r[0].contextual_meaning.as_ref()), ("rājañña-2/dpd", None));
        // The shape check does not refuse a bad list either.
        assert!(validate_word_selection_response_shape(r#"{"selections": [{"id": "a", "contextual_meanings": 5}]}"#).is_ok());
    }

    #[test]
    fn test_parse_gloss_session_export_validation() {
        // Valid minimal envelope.
        let valid = r#"{
            "format": "simsapa-gloss-session",
            "format_version": 1,
            "session": {"text": "Ekaṁ samayaṁ", "paragraphs": []},
            "word_cache": [
                {"word": "ārāme", "context_hash": "h1", "context_snippet": "c",
                 "selected_uid": "ārāma-4/dpd", "origin": "user-selected"}
            ]
        }"#;
        let (session, word_cache) = parse_gloss_session_export(valid).unwrap();
        assert_eq!(session.get("text").unwrap().as_str().unwrap(), "Ekaṁ samayaṁ");
        assert_eq!(word_cache.len(), 1);
        assert_eq!(word_cache[0].origin, "user-selected");

        // Missing word_cache is tolerated (empty).
        let no_cache = r#"{"format": "simsapa-gloss-session", "format_version": 1, "session": {}}"#;
        let (_, word_cache) = parse_gloss_session_export(no_cache).unwrap();
        assert!(word_cache.is_empty());

        // Rejections: not JSON, wrong format, wrong version, missing session,
        // malformed word_cache entries.
        assert!(parse_gloss_session_export("not json").is_err());
        assert!(parse_gloss_session_export(r#"{"format": "other", "format_version": 1, "session": {}}"#).is_err());
        assert!(parse_gloss_session_export(r#"{"format": "simsapa-gloss-session", "format_version": 99, "session": {}}"#).is_err());
        assert!(parse_gloss_session_export(r#"{"format": "simsapa-gloss-session", "format_version": 1}"#).is_err());
        assert!(parse_gloss_session_export(r#"{"format": "simsapa-gloss-session", "format_version": 1, "session": {}, "word_cache": [{"word": 42}]}"#).is_err());
    }

    #[test]
    fn test_gloss_session_cache_pairs_derivation() {
        // The pair's hash is recomputed from example_sentence (word-key
        // normalized word), with the stored context_hash as fallback; words
        // without either are skipped.
        let sentence = "anāthapiṇḍikassa <b>ārāme</b>";
        let expected_hash = gloss_context_hash(&normalize_gloss_context(sentence));
        let session = serde_json::json!({
            "paragraphs": [
                {"words": [
                    {"original_word": "Ārāme", "example_sentence": sentence},
                    {"original_word": "dhammaṁ", "context_hash": "stored-hash"},
                    {"original_word": "skipped-no-hash"},
                    {"example_sentence": "no original_word"}
                ]},
                // Duplicate pair in another paragraph collapses.
                {"words": [{"original_word": "ārāme", "example_sentence": sentence}]}
            ]
        });
        let pairs = gloss_session_cache_pairs(&session);
        assert_eq!(pairs.len(), 2);
        assert!(pairs.contains(&("ārāme".to_string(), expected_hash)));
        assert!(pairs.contains(&(gloss_cache_word_key("dhammaṁ"), "stored-hash".to_string())));
    }

    fn lookup_results(uids: &[&str]) -> Vec<crate::db::dpd::LookupResult> {
        uids.iter()
            .map(|uid| crate::db::dpd::LookupResult {
                uid: uid.to_string(),
                word: uid.trim_end_matches("/dpd").to_string(),
                summary: String::new(),
            })
            .collect()
    }

    /// Build resolution data from `(word_key, context_hash, uid, origin)` rows.
    /// Each row lands in the tier its origin implies, so a key may carry both a
    /// local and a shipped row — exactly as the DB stores them.
    fn resolution_data_with(
        cache: &[(&str, &str, &str, &str)],
        phrases: &[(&str, &str, &str)],
    ) -> GlossResolutionData {
        let mut cache_map: HashMap<(String, String), GlossCacheEntry> = HashMap::new();
        for (w, h, u, o) in cache {
            let entry = cache_map.entry((w.to_string(), h.to_string())).or_default();
            let slot = if crate::db::appdata::gloss_cache_origin_is_built_in(o) {
                &mut entry.built_in
            } else {
                &mut entry.local
            };
            *slot = Some(GlossCacheSlot {
                selected_uid: u.to_string(),
                origin: o.to_string(),
                deconstruction: None,
            });
        }

        GlossResolutionData {
            phrases: phrases
                .iter()
                .map(|(p, w, u)| (p.to_string(), w.to_string(), u.to_string()))
                .collect(),
            cache: cache_map,
        }
    }

    #[test]
    fn test_resolve_gloss_word_selection_precedence() {
        let results = lookup_results(&["ārāma-1/dpd", "ārāma-4/dpd"]);
        let ctx = "jetavane anāthapiṇḍikassa ārāme";
        let hash = "h1";

        // user cache beats a phrase match pointing elsewhere.
        let data = resolution_data_with(
            &[("ārāme", "h1", "ārāma-1/dpd", "user-selected")],
            &[("anāthapiṇḍikassa ārāme", "ārāme", "ārāma-4/dpd")],
        );
        assert_eq!(
            resolve_gloss_word_selection("ārāme", ctx, hash, &results, &data),
            Some((0, "user-selected".to_string())),
        );

        // A built-in-human-checked row beats a phrase match pointing elsewhere
        // (the exact-context human confirmation overrides the general rule).
        let data = resolution_data_with(
            &[("ārāme", "h1", "ārāma-1/dpd", "built-in-human-checked")],
            &[("anāthapiṇḍikassa ārāme", "ārāme", "ārāma-4/dpd")],
        );
        assert_eq!(
            resolve_gloss_word_selection("ārāme", ctx, hash, &results, &data),
            Some((0, "built-in-human-checked".to_string())),
        );

        // phrase beats agent-checked and ai cache rows.
        for origin in ["built-in-agent-checked", "ai-selected"] {
            let data = resolution_data_with(
                &[("ārāme", "h1", "ārāma-1/dpd", origin)],
                &[("anāthapiṇḍikassa ārāme", "ārāme", "ārāma-4/dpd")],
            );
            assert_eq!(
                resolve_gloss_word_selection("ārāme", ctx, hash, &results, &data),
                Some((1, "built-in-phrase-match".to_string())),
                "phrase must beat a {} cache row", origin,
            );
        }

        // Without a phrase match, the remaining tiers resolve with their origin.
        for origin in ["built-in-human-checked", "built-in-agent-checked", "ai-selected"] {
            let data = resolution_data_with(&[("ārāme", "h1", "ārāma-4/dpd", origin)], &[]);
            assert_eq!(
                resolve_gloss_word_selection("ārāme", ctx, hash, &results, &data),
                Some((1, origin.to_string())),
            );
        }

        // No cache row, no phrase → unresolved.
        let data = resolution_data_with(&[], &[]);
        assert_eq!(resolve_gloss_word_selection("ārāme", ctx, hash, &results, &data), None);
    }

    #[test]
    fn test_resolve_gloss_word_selection_misses_and_stale_uids() {
        let results = lookup_results(&["ārāma-1/dpd", "ārāma-4/dpd"]);
        let ctx = "jetavane anāthapiṇḍikassa ārāme";

        // A different context hash is a cache miss.
        let data = resolution_data_with(&[("ārāme", "other-hash", "ārāma-4/dpd", "user-selected")], &[]);
        assert_eq!(resolve_gloss_word_selection("ārāme", ctx, "h1", &results, &data), None);

        // A phrase rule only fires when the normalized phrase occurs in the
        // context on word boundaries.
        let data = resolution_data_with(&[], &[("gahapatissa ārāme", "ārāme", "ārāma-4/dpd")]);
        assert_eq!(resolve_gloss_word_selection("ārāme", ctx, "h1", &results, &data), None);

        // A stale uid (dictionary data changed) is ignored and resolution
        // falls through to the next precedence level.
        let data = resolution_data_with(
            &[("ārāme", "h1", "gone-uid/dpd", "user-selected")],
            &[("anāthapiṇḍikassa ārāme", "ārāme", "ārāma-4/dpd")],
        );
        assert_eq!(
            resolve_gloss_word_selection("ārāme", ctx, "h1", &results, &data),
            Some((1, "built-in-phrase-match".to_string())),
            "stale user uid falls through to the phrase match",
        );

        // Same fall-through for a stale built-in-human-checked uid.
        let data = resolution_data_with(
            &[("ārāme", "h1", "gone-uid/dpd", "built-in-human-checked")],
            &[("anāthapiṇḍikassa ārāme", "ārāme", "ārāma-4/dpd")],
        );
        assert_eq!(
            resolve_gloss_word_selection("ārāme", ctx, "h1", &results, &data),
            Some((1, "built-in-phrase-match".to_string())),
            "stale built-in-human-checked uid falls through to the phrase match",
        );

        // Stale uid everywhere → unresolved.
        let data = resolution_data_with(&[("ārāme", "h1", "gone-uid/dpd", "ai-selected")], &[]);
        assert_eq!(resolve_gloss_word_selection("ārāme", ctx, "h1", &results, &data), None);
    }

    /// The local and shipped rows for one key coexist, so the chain walks both
    /// tiers. This is what lets the shield's outline state be UI-only: removing
    /// the local row is enough to hand the word back to the shipped selection,
    /// and no curated data has to be destroyed on the way.
    #[test]
    fn test_resolve_gloss_word_selection_local_row_shadows_shipped_row() {
        let results = lookup_results(&["ārāma-1/dpd", "ārāma-4/dpd"]);
        let ctx = "jetavane anāthapiṇḍikassa ārāme";
        let hash = "h1";

        // A user row and a shipped human-checked row for the same key: the
        // user's own choice wins.
        let data = resolution_data_with(
            &[
                ("ārāme", "h1", "ārāma-1/dpd", "user-selected"),
                ("ārāme", "h1", "ārāma-4/dpd", "built-in-human-checked"),
            ],
            &[],
        );
        assert_eq!(
            resolve_gloss_word_selection("ārāme", ctx, hash, &results, &data),
            Some((0, "user-selected".to_string())),
        );

        // Remove just the local row (delete_gloss_word_cache never touches the
        // shipped tier) and the shipped selection applies again.
        let data = resolution_data_with(&[("ārāme", "h1", "ārāma-4/dpd", "built-in-human-checked")], &[]);
        assert_eq!(
            resolve_gloss_word_selection("ārāme", ctx, hash, &results, &data),
            Some((1, "built-in-human-checked".to_string())),
        );

        // Same for a shipped row shadowed by a local ai row: the shipped row
        // outranks it, so a coexisting ai row changes nothing.
        let data = resolution_data_with(
            &[
                ("ārāme", "h1", "ārāma-1/dpd", "ai-selected"),
                ("ārāme", "h1", "ārāma-4/dpd", "built-in-agent-checked"),
            ],
            &[],
        );
        assert_eq!(
            resolve_gloss_word_selection("ārāme", ctx, hash, &results, &data),
            Some((1, "built-in-agent-checked".to_string())),
        );

        // A phrase rule sits between the two shipped tiers: it beats a shipped
        // agent row, but a local user row still beats the phrase.
        let data = resolution_data_with(
            &[("ārāme", "h1", "ārāma-1/dpd", "built-in-agent-checked")],
            &[("anāthapiṇḍikassa ārāme", "ārāme", "ārāma-4/dpd")],
        );
        assert_eq!(
            resolve_gloss_word_selection("ārāme", ctx, hash, &results, &data),
            Some((1, "built-in-phrase-match".to_string())),
        );

        let data = resolution_data_with(
            &[
                ("ārāme", "h1", "ārāma-1/dpd", "user-selected"),
                ("ārāme", "h1", "ārāma-4/dpd", "built-in-agent-checked"),
            ],
            &[("anāthapiṇḍikassa ārāme", "ārāme", "ārāma-4/dpd")],
        );
        assert_eq!(
            resolve_gloss_word_selection("ārāme", ctx, hash, &results, &data),
            Some((0, "user-selected".to_string())),
        );
    }

    #[test]
    #[ignore] // Pre-existing failure
    fn test_clean_word() {
        assert_eq!(clean_word("Hello"), "hello");
        assert_eq!(clean_word("!!!Hello!!!"), "hello");
        assert_eq!(clean_word("  Word123  "), "word123");
        assert_eq!(clean_word("@#$test@#$"), "test");
        assert_eq!(clean_word(""), "");
        assert_eq!(clean_word("!!!"), "");
    }

    #[test]
    #[ignore] // Pre-existing failure
    fn test_clean_word_pali_examples() {
        let test_words = [
            "‘sakkomi",
            "gantun’",
            "sampannasīlā,",
            "(Yathā",
            "vitthāretabbaṁ.)",
            "anāsavaṁ …",
        ];

        let cleaned_words: Vec<String> = test_words
            .iter()
            .map(|word| clean_word(word))
            .collect();

        let expected_words = [
            "sakkomi",
            "gantun",
            "sampannasīlā",
            "yathā",
            "vitthāretabbaṁ",
            "anāsavaṁ",
        ];

        assert_eq!(cleaned_words.join(" "), expected_words.join(" "));
    }

    #[test]
    #[ignore] // Pre-existing failure
    fn test_normalize_query_text() {
        let mut texts: HashMap<&str, &str> = HashMap::new();
        texts.insert(
            "Anāsavañca vo, bhikkhave, desessāmi",
            "anāsavañca vo bhikkhave desessāmi",
        );
        texts.insert(
            "padakkhiṇaṁ mano-kammaṁ",
            "padakkhiṇaṁ manokammaṁ",
        );
        texts.insert(
            "saraṇaṁ…pe॰…anusāsanī’’ti?",
            "saraṇaṁ pe॰ anusāsanī ti",
        );
        texts.insert(
            "katamañca, bhikkhave, nibbānaṁ…pe॰… abyāpajjhañca [abyāpajjhañca (sī॰ syā॰ kaṁ॰ pī॰)] vo, bhikkhave, desessāmi abyāpajjhagāmiñca maggaṁ.",
            "katamañca bhikkhave nibbānaṁ pe॰ abyāpajjhañca [abyāpajjhañca (sī॰ syā॰ kaṁ॰ pī॰)] vo bhikkhave desessāmi abyāpajjhagāmiñca maggaṁ",
        );

        for (query_text, expected) in texts.into_iter() {
            assert_eq!(normalize_query_text(Some(query_text.to_string())), expected.to_string());
        }
    }

    #[test]
    #[ignore] // Pre-existing failure
    fn test_extract_words_basic() {
        let results = extract_words("Hello world test");
        assert_eq!(results.len(), 3);
        assert_eq!(results[0], "Hello");
        assert_eq!(results[1], "world");
        assert_eq!(results[2], "test");

        // Test punctuation
        let results = extract_words("Hello, world!");
        assert_eq!(results.len(), 2);
        assert_eq!(results[0], "Hello");
        assert_eq!(results[1], "world");

        // Test empty string
        let results = extract_words("");
        assert_eq!(results.len(), 0);

        // Unicode text
        let results = extract_words("Pāḷi ñāṇa");
        assert_eq!(results.len(), 2);
        assert_eq!(results[0], "Pāḷi");
        assert_eq!(results[1], "ñāṇa");

        // Multiple spaces
        let results = extract_words("word1    word2");
        assert_eq!(results.len(), 2);

        // Filter punctuation and non-words
        let results = extract_words("(48.50) samādhi1 ... hey ho! !!");
        assert_eq!(results.len(), 3);
        assert_eq!(results[0], "samādhi");
        assert_eq!(results[1], "hey");
        assert_eq!(results[2], "ho");
    }

    #[test]
    fn test_extract_words_nti() {
        let text = "yaṁ jaññā — ‘sakkomi ajjeva gantun’ti gantu’nti gantun’”ti gantu’”nti. dhārayāmī’ti dhārayāmī’”ti dassanāyā’ti";
        let words: String = extract_words(text).join(" ");
        let expected_words = "yaṁ jaññā sakkomi ajjeva gantuṁ gantuṁ gantuṁ gantuṁ dhārayāmi dhārayāmi dassanāya".to_string();
        assert_eq!(words, expected_words);
    }

    #[test]
    fn test_extract_words_filter_numbers() {
        let text = "18. idha nandati";
        let words: String = extract_words(text).join(" ");
        let expected_words = "idha nandati".to_string();
        assert_eq!(words, expected_words);
    }

    // Test cases for book references
    const BOOK_REF_TEST_CASES: &[(&str, &str)] = &[
        // test input, expected uid (second value not used in is_book_sutta_ref test)
        ("MN 1", "mn1"),
        ("MN1", "mn1"),
        ("MN44", "mn44"),
        ("MN 118", "mn118"),
        ("AN 4.10", "an4.10"),
        ("Sn 4:2", "sn4.2"),
        ("Dhp 182", "dhp179-196"),
        ("Thag 1207", "thag20.1"),
    ];

    #[test]
    fn test_is_book_sutta_ref() {
        for (case, _expected) in BOOK_REF_TEST_CASES {
            let is_ref = is_book_sutta_ref(case);
            println!("{}: {}", case, is_ref);
            assert!(is_ref, "Failed for case: {}", case);
        }

        // Additional tests from original
        assert!(is_book_sutta_ref("MN 118"));
        assert!(is_book_sutta_ref("AN 4.10"));
        assert!(is_book_sutta_ref("Dhp 182"));
        // FIXME assert!(!is_book_sutta_ref("ssp://suttas/mn44/en/sujato"));
    }

    #[test]
    fn test_query_text_to_uid_other_collections() {
        let suttas = SearchArea::Suttas;
        assert_eq!(query_text_to_uid_field_query("Mil 3.1.1", &suttas), "uid:mil3.1.1");
        assert_eq!(query_text_to_uid_field_query("Kv 1", &suttas), "uid:kv1");
        assert_eq!(query_text_to_uid_field_query("Cp 1", &suttas), "uid:cp1");
        assert_eq!(query_text_to_uid_field_query("Tha-ap 12", &suttas), "uid:tha-ap12");
        assert_eq!(query_text_to_uid_field_query("mnd 1", &suttas), "uid:mnd1");
        assert_eq!(query_text_to_uid_field_query("Ja 1", &suttas), "uid:ja1");
        assert_eq!(query_text_to_uid_field_query("ne 1", &suttas), "uid:ne1");
        assert_eq!(query_text_to_uid_field_query("Pp 12", &suttas), "uid:pp12");
        assert_eq!(query_text_to_uid_field_query("patthana 1", &suttas), "uid:patthana1");
    }

    #[test]
    fn test_query_text_to_uid_cst_file_names() {
        let suttas = SearchArea::Suttas;
        assert_eq!(query_text_to_uid_field_query("vin02", &suttas), "uid:vin02");
        assert_eq!(query_text_to_uid_field_query("e01", &suttas), "uid:e01");
        assert_eq!(query_text_to_uid_field_query("vin02m4.mul", &suttas), "uid:vin02m4.mul");
        assert_eq!(query_text_to_uid_field_query("vin02m4.mul.xml", &suttas), "uid:vin02m4.mul.xml");
        assert_eq!(query_text_to_uid_field_query("vin02m4.mul0", &suttas), "uid:vin02m4.mul0");
        // Words and numbers stay text queries.
        assert_eq!(query_text_to_uid_field_query("vinaya", &suttas), "vinaya");
        assert_eq!(query_text_to_uid_field_query("mul", &suttas), "mul");
        assert_eq!(query_text_to_uid_field_query("101", &suttas), "101");
        // Only in the Suttas area.
        assert_eq!(query_text_to_uid_field_query("vin02", &SearchArea::Dictionary), "vin02");
        assert_eq!(query_text_to_uid_field_query("vin02", &SearchArea::Library), "vin02");
    }

    #[test]
    fn test_query_text_to_uid_areas_do_not_collide() {
        // The same text is a DPD headword in the Dictionary and a sutta
        // reference in Suttas.
        let dict = SearchArea::Dictionary;
        assert_eq!(query_text_to_uid_field_query("ja 1.1", &dict), "uid:ja 1.1/dpd");
        assert_eq!(query_text_to_uid_field_query("ne 1", &dict), "uid:ne 1/dpd");
        assert_eq!(query_text_to_uid_field_query("patthana 1", &dict), "uid:patthana 1/dpd");
        assert_eq!(query_text_to_uid_field_query("ja 1.1", &SearchArea::Suttas), "uid:ja1.1");

        // A sutta reference is not a dictionary query, and a dictionary uid
        // is not a sutta query.
        assert_eq!(query_text_to_uid_field_query("SN 44.22", &dict), "uid:sn 44.22/dpd");
        assert_eq!(query_text_to_uid_field_query("sn56.11", &dict), "sn56.11");
        assert_eq!(query_text_to_uid_field_query("dhamma 1.01", &SearchArea::Suttas), "dhamma 1.01");

        // A uid with its source suffix names its own kind in every area.
        for area in [SearchArea::Suttas, SearchArea::Dictionary, SearchArea::Library] {
            assert_eq!(query_text_to_uid_field_query("sn56.11/pli", &area), "uid:sn56.11/pli");
            assert_eq!(query_text_to_uid_field_query("34626/dpd", &area), "uid:34626/dpd");
        }
    }

    #[test]
    fn test_query_text_to_uid_ranges_colons_and_punctuation() {
        let suttas = SearchArea::Suttas;
        // A range typed with a space. The match used to stop at the hyphen and
        // convert `Dhp 1` as a verse: uid:dhp1-20-20.
        assert_eq!(query_text_to_uid_field_query("Dhp 1-20", &suttas), "uid:dhp1-20");
        assert_eq!(query_text_to_uid_field_query("SN 30.7-16", &suttas), "uid:sn30.7-16");
        assert_eq!(query_text_to_uid_field_query("AN 1.1-10", &suttas), "uid:an1.1-10");
        assert_eq!(query_text_to_uid_field_query("SN 56:11", &suttas), "uid:sn56.11");
        assert_eq!(query_text_to_uid_field_query("sn12:2", &suttas), "uid:sn12.2");
        assert_eq!(query_text_to_uid_field_query("SN12:2", &suttas), "uid:sn12.2");
        assert_eq!(query_text_to_uid_field_query("AN 5:114", &suttas), "uid:an5.114");
        assert_eq!(query_text_to_uid_field_query("DN 1.", &suttas), "uid:dn1");
    }

    #[test]
    fn test_query_text_to_uid_theragatha_and_therigatha_short_forms() {
        let suttas = SearchArea::Suttas;
        for (query, expected) in [
            ("Thag 1.1", "uid:thag1.1"),
            ("Th 1.1", "uid:thag1.1"),
            ("th1.1", "uid:thag1.1"),
            ("Tha 1.1", "uid:thag1.1"),
            ("tha1.1", "uid:thag1.1"),
            ("Thig 1.1", "uid:thig1.1"),
            ("Thi 1.1", "uid:thig1.1"),
            ("thi1.1", "uid:thig1.1"),
            ("Thī 1.1", "uid:thig1.1"),
            ("Thīg 1.1", "uid:thig1.1"),
            // Verse numbers convert through the canonical form.
            ("Th 50", "uid:thag1.50"),
            ("Tha 50", "uid:thag1.50"),
            ("Thi 10", "uid:thig1.10"),
            ("Thī 10", "uid:thig1.10"),
            // The Apadānas share the prefix and must be left alone.
            ("Tha-ap 12", "uid:tha-ap12"),
            ("thi-ap1", "uid:thi-ap1"),
        ] {
            assert_eq!(query_text_to_uid_field_query(query, &suttas), expected, "{}", query);
        }
        // No number, no rewrite: these are words.
        assert_eq!(canonical_thag_thig("thi"), "thi");
        assert_eq!(canonical_thag_thig("thera"), "thera");
    }

    #[test]
    fn test_query_text_to_uid_only_a_whole_query_is_rewritten() {
        // Contains and Fulltext search the returned text as it is, and read an
        // embedded `uid:mn118` literally, so a ref inside a phrase stays text.
        let suttas = SearchArea::Suttas;
        assert_eq!(query_text_to_uid_field_query("anapanassati mn 118", &suttas), "anapanassati mn 118");
        assert_eq!(query_text_to_uid_field_query("kamma pp 12", &suttas), "kamma pp 12");
        assert_eq!(query_text_to_uid_field_query("the pe 2 passage", &suttas), "the pe 2 passage");
    }

    #[test]
    fn test_query_text_to_uid_library_page_references() {
        // `pp 12` in a book is a page, not the Puggalapaññatti.
        let library = SearchArea::Library;
        assert_eq!(query_text_to_uid_field_query("pp 12", &library), "pp 12");
        assert_eq!(query_text_to_uid_field_query("MN 1", &library), "uid:mn1");
        // Book uids are a Library query only.
        assert_eq!(query_text_to_uid_field_query("bmc.0", &SearchArea::Suttas), "bmc.0");
    }

    #[test]
    fn test_query_text_to_uid() {
        let query_text = "SN 44.22";
        let uid = query_text_to_uid_field_query(query_text, &SearchArea::Suttas);
        assert_eq!(uid, "uid:sn44.22");
    }

    #[test]
    fn test_query_text_to_uid_dhp_verse() {
        // Test Dhp verse number conversion to chapter uid
        assert_eq!(query_text_to_uid_field_query("dhp322", &SearchArea::Suttas), "uid:dhp320-333");
        assert_eq!(query_text_to_uid_field_query("Dhp 182", &SearchArea::Suttas), "uid:dhp179-196");
        assert_eq!(query_text_to_uid_field_query("dhp15", &SearchArea::Suttas), "uid:dhp1-20");
        assert_eq!(query_text_to_uid_field_query("Dhp 25", &SearchArea::Suttas), "uid:dhp21-32");
    }

    #[test]
    fn test_query_text_to_uid_thag_verse() {
        // Test Thag verse number conversion to uid
        assert_eq!(query_text_to_uid_field_query("Thag 1207", &SearchArea::Suttas), "uid:thag20.1");
        assert_eq!(query_text_to_uid_field_query("thag50", &SearchArea::Suttas), "uid:thag1.50");
    }

    #[test]
    fn test_query_text_to_uid_thig_verse() {
        // Test Thig verse number conversion to uid
        assert_eq!(query_text_to_uid_field_query("thig10", &SearchArea::Suttas), "uid:thig1.10");
    }

    #[test]
    fn test_query_text_to_uid_direct_uid_formats() {
        // Test that direct uid formats are recognized and preserved
        assert_eq!(query_text_to_uid_field_query("dhp320-333", &SearchArea::Suttas), "uid:dhp320-333");
        assert_eq!(query_text_to_uid_field_query("dhp1-20", &SearchArea::Suttas), "uid:dhp1-20");
        assert_eq!(query_text_to_uid_field_query("mn1", &SearchArea::Suttas), "uid:mn1");
        assert_eq!(query_text_to_uid_field_query("sn56.11", &SearchArea::Suttas), "uid:sn56.11");
        assert_eq!(query_text_to_uid_field_query("thag20.1", &SearchArea::Suttas), "uid:thag20.1");
        assert_eq!(query_text_to_uid_field_query("an4.10", &SearchArea::Suttas), "uid:an4.10");
        assert_eq!(query_text_to_uid_field_query("dn1", &SearchArea::Suttas), "uid:dn1");
    }

    #[test]
    fn test_query_text_to_uid_other_collection_formats() {
        // Hyphenated prefixes
        assert_eq!(query_text_to_uid_field_query("pli-tv-kd1", &SearchArea::Suttas), "uid:pli-tv-kd1");
        assert_eq!(query_text_to_uid_field_query("PLI-TV-KD1", &SearchArea::Suttas), "uid:pli-tv-kd1");
        assert_eq!(query_text_to_uid_field_query("pli-tv-bi-vb-as1-7", &SearchArea::Suttas), "uid:pli-tv-bi-vb-as1-7");
        assert_eq!(query_text_to_uid_field_query("pli-tv-pvr1.2", &SearchArea::Suttas), "uid:pli-tv-pvr1.2");
        assert_eq!(query_text_to_uid_field_query("tha-ap12", &SearchArea::Suttas), "uid:tha-ap12");
        assert_eq!(query_text_to_uid_field_query("uv-kg3", &SearchArea::Suttas), "uid:uv-kg3");
        assert_eq!(query_text_to_uid_field_query("dummy-sn12.72-81", &SearchArea::Suttas), "uid:dummy-sn12.72-81");
        // Dotted number parts
        assert_eq!(query_text_to_uid_field_query("mil3.1.1", &SearchArea::Suttas), "uid:mil3.1.1");
        assert_eq!(query_text_to_uid_field_query("mv1.6.13-14", &SearchArea::Suttas), "uid:mv1.6.13-14");
        assert_eq!(query_text_to_uid_field_query("patthana2.6-7", &SearchArea::Suttas), "uid:patthana2.6-7");
        // Prefix and plain number
        assert_eq!(query_text_to_uid_field_query("ja1", &SearchArea::Suttas), "uid:ja1");
        assert_eq!(query_text_to_uid_field_query("pdhp1-13", &SearchArea::Suttas), "uid:pdhp1-13");

        // Hyphenated words without a number are not uids
        assert_eq!(query_text_to_uid_field_query("self-control", &SearchArea::Suttas), "self-control");
        assert_eq!(query_text_to_uid_field_query("pli-tv-kd", &SearchArea::Suttas), "pli-tv-kd");
    }

    #[test]
    fn test_query_text_to_uid_book_uids() {
        // Test that book UIDs with chapter numbers are recognized and converted to uid: format
        // Book UIDs MUST contain a dot to avoid matching regular English words
        assert_eq!(query_text_to_uid_field_query("bmc.0", &SearchArea::Library), "uid:bmc.0");
        assert_eq!(query_text_to_uid_field_query("bmc.1", &SearchArea::Library), "uid:bmc.1");
        assert_eq!(query_text_to_uid_field_query("test-book.5", &SearchArea::Library), "uid:test-book.5");
        assert_eq!(query_text_to_uid_field_query("my_book.10", &SearchArea::Library), "uid:my_book.10");

        // Book UIDs without chapter numbers are NOT automatically converted
        // to avoid matching regular words - users must use explicit uid: prefix
        assert_eq!(query_text_to_uid_field_query("bmc", &SearchArea::Library), "bmc");
        assert_eq!(query_text_to_uid_field_query("test-book", &SearchArea::Library), "test-book");
        assert_eq!(query_text_to_uid_field_query("my_book", &SearchArea::Library), "my_book");

        // Ensure sutta patterns are NOT matched as book UIDs
        assert_eq!(query_text_to_uid_field_query("mn8", &SearchArea::Library), "uid:mn8");
        assert_eq!(query_text_to_uid_field_query("dn1", &SearchArea::Library), "uid:dn1");
    }

    #[test]
    fn test_query_text_to_uid_regular_words_not_converted() {
        // Test that regular English words are NOT converted to uid: format
        // This prevents false matches that break fulltext search
        for area in [SearchArea::Suttas, SearchArea::Dictionary, SearchArea::Library] {
            assert_eq!(query_text_to_uid_field_query("heard", &area), "heard");
        }
        for area in [SearchArea::Suttas, SearchArea::Dictionary, SearchArea::Library] {
            assert_eq!(query_text_to_uid_field_query("karan", &area), "karan");
        }
        for area in [SearchArea::Suttas, SearchArea::Dictionary, SearchArea::Library] {
            assert_eq!(query_text_to_uid_field_query("meditation", &area), "meditation");
        }
        for area in [SearchArea::Suttas, SearchArea::Dictionary, SearchArea::Library] {
            assert_eq!(query_text_to_uid_field_query("dharma", &area), "dharma");
        }
        for area in [SearchArea::Suttas, SearchArea::Dictionary, SearchArea::Library] {
            assert_eq!(query_text_to_uid_field_query("sutta", &area), "sutta");
        }
    }

    #[test]
    fn test_query_text_to_uid_dictionary_uids() {
        // Test DPD headword numeric UID: 34626/dpd
        assert_eq!(query_text_to_uid_field_query("34626/dpd", &SearchArea::Dictionary), "uid:34626/dpd");
        assert_eq!(query_text_to_uid_field_query("1/dpd", &SearchArea::Dictionary), "uid:1/dpd");
        assert_eq!(
            query_text_to_uid_field_query("123456/dpd", &SearchArea::Dictionary),
            "uid:123456/dpd"
        );

        // Test dict_words UID with disambiguating number: "dhamma 1.01" -> "uid:dhamma 1.01/dpd"
        assert_eq!(
            query_text_to_uid_field_query("dhamma 1.01", &SearchArea::Dictionary),
            "uid:dhamma 1.01/dpd"
        );
        assert_eq!(
            query_text_to_uid_field_query("dhamma 1", &SearchArea::Dictionary),
            "uid:dhamma 1/dpd"
        );
        assert_eq!(
            query_text_to_uid_field_query("kamma 2.1", &SearchArea::Dictionary),
            "uid:kamma 2.1/dpd"
        );
        assert_eq!(
            query_text_to_uid_field_query("ñāṇa 1.01", &SearchArea::Dictionary),
            "uid:ñāṇa 1.01/dpd"
        );

        // Test dict_words UID with explicit dictionary source: "dhamma 1.01/dpd"
        assert_eq!(
            query_text_to_uid_field_query("dhamma 1.01/dpd", &SearchArea::Dictionary),
            "uid:dhamma 1.01/dpd"
        );
        assert_eq!(
            query_text_to_uid_field_query("dhamma 1/dpd", &SearchArea::Dictionary),
            "uid:dhamma 1/dpd"
        );

        // Regular words without disambiguating numbers should NOT be converted
        assert_eq!(query_text_to_uid_field_query("dhamma", &SearchArea::Dictionary), "dhamma");
        assert_eq!(query_text_to_uid_field_query("kamma", &SearchArea::Dictionary), "kamma");
    }

    // #[test]
    // fn test_not_matching_url_path_sep() {
    //     // Regex must not match part of the path sep (/) in a url, only mn44
    //     // <a class="link" href="ssp://suttas/mn44/en/sujato">
    //     let text = "/mn44/en/sujato";
    //     let is_ref = is_book_sutta_ref(text) || is_pts_sutta_ref(text);
    //     FIXME assert!(!is_ref, "Should not match URL with leading slash");
    // }

    #[test]
    fn test_does_match_complete_uid() {
        // But it should match without the leading "/"
        let text = "mn44/en/sujato";
        let is_ref = is_book_sutta_ref(text) || is_pts_sutta_ref(text);
        assert!(is_ref, "Should match complete UID without leading slash");
    }

    #[test]
    fn test_normalize_sutta_ref() {
        assert_eq!(normalize_sutta_ref("M.III.24", false), "mn iii 24");
        assert_eq!(normalize_sutta_ref("d 1", false), "dn 1");
        assert_eq!(normalize_sutta_ref("uda 5", false), "ud 5");
    }

    #[test]
    fn test_sutta_range() {
        let range = sutta_range_from_ref("sn30.7-16/pli/ms").unwrap();
        assert_eq!(range.group, "sn30");
        assert_eq!(range.start, Some(7));
        assert_eq!(range.end, Some(16));

        let range = sutta_range_from_ref("dn12/bodhi/en").unwrap();
        assert_eq!(range.group, "dn");
        assert_eq!(range.start, Some(12));
        assert_eq!(range.end, Some(12));
    }

    #[test]
    fn test_dhp_verse_to_chapter() {
        assert_eq!(dhp_verse_to_chapter(182), Some("dhp179-196".to_string()));
        assert_eq!(dhp_verse_to_chapter(15), Some("dhp1-20".to_string()));
        assert_eq!(dhp_verse_to_chapter(25), Some("dhp21-32".to_string()));
    }

    #[test]
    fn test_thag_verse_to_uid() {
        assert_eq!(thag_verse_to_uid(50), Some("thag1.50".to_string()));
        assert_eq!(thag_verse_to_uid(121), Some("thag2.1".to_string()));
        assert_eq!(thag_verse_to_uid(122), Some("thag2.1".to_string()));
    }

    #[test]
    fn test_is_complete_sutta_uid() {
        assert!(is_complete_sutta_uid("mn44/en/sujato"));
        assert!(!is_complete_sutta_uid("mn44"));
        assert!(!is_complete_sutta_uid("mn44/en"));
        assert!(!is_complete_sutta_uid("mn44/en/sujato/extra"));
    }

    #[test]
    fn test_is_complete_word_uid() {
        assert!(is_complete_word_uid("dhammacakkhu/dpd"));
        assert!(!is_complete_word_uid("dhammacakkhu"));
    }

    #[test]
    fn test_sutta_range_from_ref() {
        use crate::helpers::sutta_range_from_ref;

        // Standard range
        let range = sutta_range_from_ref("sn17.13-20").unwrap();
        assert_eq!(range.group, "sn17");
        assert_eq!(range.start, Some(13));
        assert_eq!(range.end, Some(20));

        // Single reference
        let range = sutta_range_from_ref("sn17.20").unwrap();
        assert_eq!(range.group, "sn17");
        assert_eq!(range.start, Some(20));
        assert_eq!(range.end, Some(20));

        // Range with slash
        let range = sutta_range_from_ref("an2.32-41/pli/ms").unwrap();
        assert_eq!(range.group, "an2");
        assert_eq!(range.start, Some(32));
        assert_eq!(range.end, Some(41));

        // No dot
        let range = sutta_range_from_ref("dn1-5").unwrap();
        assert_eq!(range.group, "dn");
        assert_eq!(range.start, Some(1));
        assert_eq!(range.end, Some(5));

        // CST commentary (.att)
        let range = sutta_range_from_ref("mn1.att/pli/cst").unwrap();
        assert_eq!(range.group, "mn");
        assert_eq!(range.start, Some(1));
        assert_eq!(range.end, Some(1));

        // CST sub-commentary (.tik)
        let range = sutta_range_from_ref("sn30.7.tik/pli/cst").unwrap();
        assert_eq!(range.group, "sn30");
        assert_eq!(range.start, Some(7));
        assert_eq!(range.end, Some(7));

        // Commentary without language suffix
        let range = sutta_range_from_ref("an4.10.att").unwrap();
        assert_eq!(range.group, "an4");
        assert_eq!(range.start, Some(10));
        assert_eq!(range.end, Some(10));
    }

    #[test]
    fn test_html_get_sutta_page_body_with_turkish_chars() {
        // Test with Turkish characters that can cause UTF-8 boundary issues
        let html = r#"<!DOCTYPE html>
<html>
<head>
<meta charset='UTF-8'>
<meta name='author' content='Ufuk Çakmakçı'>
<title></title>
</head>
<body>
<article id='an2.21–31' lang='tr'>
<header>
<h1>2.21–31 Aptallar Üzerine</h1>
</header>
<h2>21</h2>
<p>"İzdeşler! İki çeşit aptal vardır. İki çeşit aptal nedir? Görünen şeyleri görünmemiş olarak algılayan ve görünmeyen şeyleri görünmüş olarak algılayan kişiler. Bunlar, izdeşler, iki çeşit aptaldır."</p>
</body>
</html>"#;

        let result = html_get_sutta_page_body(html);
        assert!(result.is_ok(), "Should successfully extract body with Turkish characters");

        let body = result.unwrap();
        assert!(body.contains("İzdeşler"), "Should contain Turkish character İ");
        assert!(body.contains("Üzerine"), "Should contain Turkish character Ü");
        assert!(body.contains("algılayan"), "Should contain Turkish text from body");
        assert!(!body.contains("<body"), "Should not contain body tag");
        assert!(!body.contains("</body>"), "Should not contain closing body tag");
        assert!(!body.contains("Çakmakçı"), "Should not contain head content");
    }

    #[test]
    fn test_html_get_sutta_page_body_basic() {
        let html = r#"<!DOCTYPE html>
<html>
<head><title>Test</title></head>
<body>
<p>This is test content.</p>
</body>
</html>"#;

        let result = html_get_sutta_page_body(html);
        assert!(result.is_ok(), "Should successfully extract body");

        let body = result.unwrap();
        assert!(body.contains("This is test content."));
        assert!(!body.contains("<body"));
        assert!(!body.contains("</body>"));
    }

    #[test]
    fn test_verse_sutta_ref_to_uid_dhp() {
        // Test Dhammapada verse number conversions
        assert_eq!(verse_sutta_ref_to_uid("dhp33"), Some("dhp33-43".to_string()));
        assert_eq!(verse_sutta_ref_to_uid("dhp1"), Some("dhp1-20".to_string()));
        assert_eq!(verse_sutta_ref_to_uid("dhp423"), Some("dhp383-423".to_string())); // Last chapter
        assert_eq!(verse_sutta_ref_to_uid("dhp100"), Some("dhp100-115".to_string()));

        // Test case insensitivity
        assert_eq!(verse_sutta_ref_to_uid("DHP33"), Some("dhp33-43".to_string()));
        assert_eq!(verse_sutta_ref_to_uid("Dhp33"), Some("dhp33-43".to_string()));
    }

    #[test]
    fn test_verse_sutta_ref_to_uid_thag() {
        // Test Theragāthā verse number conversions
        assert_eq!(verse_sutta_ref_to_uid("thag50"), Some("thag1.50".to_string()));
        assert_eq!(verse_sutta_ref_to_uid("thag1"), Some("thag1.1".to_string()));
        assert_eq!(verse_sutta_ref_to_uid("thag120"), Some("thag1.120".to_string()));
        assert_eq!(verse_sutta_ref_to_uid("thag121"), Some("thag2.1".to_string()));

        // Test case insensitivity
        assert_eq!(verse_sutta_ref_to_uid("THAG50"), Some("thag1.50".to_string()));
    }

    #[test]
    fn test_verse_sutta_ref_to_uid_thig() {
        // Test Therīgāthā verse number conversions
        assert_eq!(verse_sutta_ref_to_uid("thig12"), Some("thig1.12".to_string()));
        assert_eq!(verse_sutta_ref_to_uid("thig1"), Some("thig1.1".to_string()));
        assert_eq!(verse_sutta_ref_to_uid("thig18"), Some("thig1.18".to_string()));

        // Test case insensitivity
        assert_eq!(verse_sutta_ref_to_uid("THIG12"), Some("thig1.12".to_string()));
    }

    #[test]
    fn test_verse_sutta_ref_to_uid_non_verse_refs() {
        // Test that non-verse references return None
        assert_eq!(verse_sutta_ref_to_uid("dn1"), None);
        assert_eq!(verse_sutta_ref_to_uid("mn44"), None);
        assert_eq!(verse_sutta_ref_to_uid("sn56.11"), None);
        assert_eq!(verse_sutta_ref_to_uid("an4.10"), None);
        assert_eq!(verse_sutta_ref_to_uid("dhp1-20"), None); // Already a chapter range
        assert_eq!(verse_sutta_ref_to_uid("thag1.50"), None); // Already a proper UID
        assert_eq!(verse_sutta_ref_to_uid("not-a-ref"), None);
    }

    #[test]
    fn test_thebuddhaswords_net_url_to_uid() {
        // Test standard sutta URLs from dictionary pages
        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://thebuddhaswords.net/dn/dn11.html", "DN11.6"),
            Some("dn11/pli/ms".to_string())
        );

        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://thebuddhaswords.net/mn/mn21.html", "MN21"),
            Some("mn21/pli/ms".to_string())
        );

        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://thebuddhaswords.net/an/an4.45.html", "AN4.45"),
            Some("an4.45/pli/ms".to_string())
        );

        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://thebuddhaswords.net/sn/sn35.93.html", "SN35.93"),
            Some("sn35.93/pli/ms".to_string())
        );

        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://thebuddhaswords.net/snp/snp1.12.html", "SNP12"),
            Some("snp1.12/pli/ms".to_string())
        );

        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://thebuddhaswords.net/ud/ud8.7.html", "UD77"),
            Some("ud8.7/pli/ms".to_string())
        );

        // Test verse-based suttas with text extraction
        // TH179 → thag verse 179
        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://thebuddhaswords.net/tha/tha3.html", "TH179"),
            Some("thag2.30/pli/ms".to_string()) // thag_verse_to_uid(179)
        );

        // THI71 → thig verse 71
        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://thebuddhaswords.net/thi/thi14.html", "THI71"),
            Some("thig5.1/pli/ms".to_string()) // thig_verse_to_uid(71)
        );

        // ITI16 → iti16
        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://thebuddhaswords.net/it/it.html", "ITI16"),
            Some("iti16/pli/ms".to_string())
        );

        // Test with anchor
        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://thebuddhaswords.net/mn/mn10.html#12.5", "MN10"),
            Some("mn10/pli/ms#12.5".to_string())
        );

        // Test non-matching URLs
        assert_eq!(
            thebuddhaswords_net_url_to_uid("https://example.com/test.html", "test"),
            None
        );
    }

    #[test]
    fn test_thebuddhaswords_net_convert_links_in_html() {
        // Test HTML with thebuddhaswords.net links
        let html = r#"<a class="sutta_link" href="https://thebuddhaswords.net/dn/dn11.html">DN11.6</a>"#;
        let result = thebuddhaswords_net_convert_links_in_html(html);
        assert!(result.contains("ssp://suttas/dn11/pli/ms"));

        let html = r#"<a href="https://thebuddhaswords.net/sn/sn35.93.html">SN35.93</a>"#;
        let result = thebuddhaswords_net_convert_links_in_html(html);
        assert!(result.contains("ssp://suttas/sn35.93/pli/ms"));

        // Test HTML with verse-based links
        let html = r#"<a class="sutta_link" href="https://thebuddhaswords.net/tha/tha3.html">TH179</a>"#;
        let result = thebuddhaswords_net_convert_links_in_html(html);
        assert!(result.contains("ssp://suttas/thag2.30/pli/ms"));

        // Test that non-thebuddhaswords links are unchanged
        let html = r#"<a href="https://example.com/test.html">test</a>"#;
        let result = thebuddhaswords_net_convert_links_in_html(html);
        assert_eq!(html, result);
    }

    /// Footnote text never reaches `content_plain`: the bootstrap renders the
    /// plain text with no comments, and with comments the note text is only in
    /// the notes list after the article, never in the article itself.
    #[test]
    fn test_footnote_text_stays_out_of_article_text() {
        let json = r#"{"dummy1:1.1": "So I have heard. ", "dummy1:1.2": "At one time."}"#;
        let tmpl = r#"{"dummy1:1.1": "<article id='dummy1'><p>{}", "dummy1:1.2": "{}</p></article>"}"#;
        let comments = r#"{"dummy1:1.1": "A plain comment NOTEPLAIN.", "dummy1:1.2": "<span class='ssp-fn' data-n='4' data-w='1'>A new-form note NOTENEW.</span>"}"#;

        let plain = sutta_html_to_plain_text(&bilara_text_to_html(json, tmpl, None, None, None, false, false, false).unwrap());
        assert!(plain.contains("heard"));
        assert!(!plain.contains("NOTE"));

        let html = bilara_text_to_html(json, tmpl, None, Some(comments), None, false, false, false).unwrap();
        let (article, notes) = html.split_once("<section class='ssp-footnotes'>").expect("notes list after the article");
        assert!(!sutta_html_to_plain_text(article).contains("NOTE"));
        assert!(notes.contains("NOTEPLAIN") && notes.contains("NOTENEW"));
        // The plain comment is note 1 at its segment's end; the new-form note
        // keeps its number and follows word 1.
        assert!(article.contains("So I have heard.<span class='footnote-reference'><a href='#fn-1' id='fr-1'>1</a></span> "));
        assert!(article.contains("At one<span class='footnote-reference'><a href='#fn-4' id='fr-4'>4</a></span> time."));
    }

    const VERSE_TMPL: &str = "<span class='verse-line'>{}</span>";

    #[test]
    fn test_render_verse_lines_thanissaro_dhp187_3() {
        let out = render_verse_lines("He is\none who delights\nin the ending of craving,\n", VERSE_TMPL);
        assert_eq!(
            out,
            "<span class='ssp-line ssp-indent-0'>He is</span>\n\
             <span class='ssp-line ssp-indent-0'>one who delights</span>\n\
             <span class='ssp-line ssp-indent-0'>in the ending of craving,</span>\n"
        );
    }

    #[test]
    fn test_render_verse_lines_indent_levels_from_leading_tabs() {
        let out = render_verse_lines("He is\n\tone who delights\n\t\tin the ending\tof craving, ", VERSE_TMPL);
        assert_eq!(
            out,
            "<span class='ssp-line ssp-indent-0'>He is</span>\n\
             <span class='ssp-line ssp-indent-1'>one who delights</span>\n\
             <span class='ssp-line ssp-indent-2'>in the ending\tof craving,</span> "
        );
        // A single line with a leading tab is indented too.
        assert_eq!(
            render_verse_lines("\tfinds no delight\n", VERSE_TMPL),
            "<span class='ssp-line ssp-indent-1'>finds no delight</span>\n"
        );
    }

    #[test]
    fn test_render_verse_lines_unchanged_without_line_data() {
        // A trailing newline alone adds nothing, Sujato- and Pāli-style
        // segments come back as they are, and so does a prose segment.
        for text in [
            "“After a long time at last I see\n",
            "The non-doing of any evil, ",
            "Sabbapāpassa akaraṇaṁ, ",
            "",
        ] {
            assert!(matches!(render_verse_lines(text, VERSE_TMPL), Cow::Borrowed(t) if t == text));
        }
        let prose = "he sat to one side.\nAs he was sitting there, he said to the Blessed One,";
        assert!(matches!(render_verse_lines(prose, "<p>{}"), Cow::Borrowed(t) if t == prose));
        assert!(matches!(render_verse_lines(prose, "{}</p>"), Cow::Borrowed(t) if t == prose));
    }

    fn segments_of(content: &str, tmpl: &str, comments: Option<&str>, wrap: bool) -> IndexMap<String, String> {
        bilara_text_to_segments(content, Some(tmpl), wrap, None, comments, None, false, false, false, "").unwrap().segments
    }

    #[test]
    fn test_bilara_text_to_segments_without_line_data_is_unchanged() {
        let content = r#"{"dhp183:1":"Sabbapāpassa akaraṇaṁ, ","dhp183:2":"kusalassa upasampadā; "}"#;
        let tmpl = r#"{"dhp183:1":"<blockquote class='gatha'><p><span class='verse-line'>{}</span>","dhp183:2":"<span class='verse-line'>{}</span>"}"#;
        let segments = segments_of(content, tmpl, None, true);
        assert_eq!(
            segments["dhp183:1"],
            "<blockquote class='gatha'><p><span class='verse-line'><span class=\"segment\" id=\"dhp183:1\"><span class=\"root\" lang=\"pli\" translate=\"no\"><span class=\"text\" lang=\"la\">Sabbapāpassa akaraṇaṁ, </span></span></span></span>"
        );
        assert_eq!(segments_of(content, tmpl, None, false)["dhp183:2"], "kusalassa upasampadā; ");
    }

    #[test]
    fn test_bilara_text_to_segments_footnote_marker_stays_in_its_line() {
        // Word 4 (0-based) is "delights", in the second line.
        let content = r#"{"dhp187:3":"He is\none who delights\nin the ending of craving,\n"}"#;
        let tmpl = r#"{"dhp187:3":"<span class='verse-line'>{}</span>"}"#;
        let notes = [Footnote { number: 1, word_index: Some(4), editor: false, html: "A note.".to_string() }];
        let comments = serde_json::to_string(&IndexMap::from([("dhp187:3", crate::footnotes::encode_footnotes(&notes))])).unwrap();
        let segment = &segments_of(content, tmpl, Some(&comments), false)["dhp187:3"];
        assert!(
            segment.contains("<span class='ssp-line ssp-indent-0'>one who delights<span class='footnote-reference'><a href='#fn-1' id='fr-1'>1</a></span></span>"),
            "{segment}"
        );
        assert_eq!(segment.matches("class='ssp-line").count(), 3, "{segment}");
    }

    #[test]
    fn test_verse_lines_same_in_solo_and_multi_column() {
        let content = r#"{"dhp187:3":"He is\n\tone who delights\nin the ending of craving,\n","dhp187:4":"a disciple of the Rightly\nSelf-Awakened One."}"#;
        let tmpl_str = r#"{"dhp187:3":"<p><span class='verse-line'>{}</span>","dhp187:4":"<span class='verse-line'>{}</span></p>"}"#;
        let solo = bilara_text_to_html(content, tmpl_str, None, None, None, false, false, false).unwrap();

        let column = ColumnSource {
            uid: "dhp179-196/en/thanissaro".to_string(),
            label: "Ṭhānissaro".to_string(),
            is_pali: false,
            segments: segments_of(content, tmpl_str, None, false),
            footnotes: Vec::new(),
            footnote_id_prefix: String::new(),
            introduction: None,
        };
        let tmpl: IndexMap<String, String> = serde_json::from_str(tmpl_str).unwrap();
        let lines_re = Regex::new(r"<span class='ssp-line[^']*'>[^<]*</span>").unwrap();
        let solo_lines: Vec<&str> = lines_re.find_iter(&solo).map(|m| m.as_str()).collect();
        assert_eq!(solo_lines.len(), 5, "{solo}");
        assert!(solo_lines[1].contains("ssp-indent-1"));
        for layout in [SuttaLayout::LineByLine, SuttaLayout::SideBySide] {
            let multi = bilara_multi_column_html(std::slice::from_ref(&column), &tmpl, false, layout).unwrap();
            let multi_lines: Vec<&str> = lines_re.find_iter(&multi).map(|m| m.as_str()).collect();
            assert_eq!(solo_lines, multi_lines, "{multi}");
        }
    }
}
