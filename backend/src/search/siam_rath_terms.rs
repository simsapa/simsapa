//! Candidate index terms for Siam Rath Pāli (Thai script), measured by the
//! Siam Rath stemming and phinthu spike. Only the chosen candidate becomes the
//! `pli_thai2_stem` analyzer; the others are removed then.
//!
//! Each candidate turns one whitespace-separated Siam Rath token into one index
//! term, or `None` to drop it. All of them:
//! - drop a token that holds a Latin letter, checked before romanization, so a
//!   Roman-script query never matches Siam Rath (a Roman-only query then gives
//!   no term and matches nothing);
//! - fold the token first (`thai_fold()`: private-use glyphs, Thai digits,
//!   mark order; no `ํา` fold, which Thai-script Pāli does not use);
//! - romanize it with `thai_pali_to_roman()` and run the `pli_stem` filters
//!   (lowercase, `NiggahitaNormalizer`, ASCII folding, the Pāli Snowball
//!   stemmer), so a term is a `pli_stem` term of the romanized word.
//!
//! The candidates differ in how they treat phinthu:
//! - **A** keeps it: stems, but a query typed without phinthu romanizes to
//!   another word (`ปฏิจจ` → `paṭicaca`).
//! - **B** removes it before romanizing: phinthu-insensitive by construction,
//!   but every cluster gets an inherent `a`, so the stemmer sees `-sasa` for
//!   `-ssa`.
//! - **C** is A, then `skeleton_fold()` of the stem.
//! - **D** is B, then `skeleton_fold()` before the stemmer, so the stemmer
//!   sees the clusters that the fold restores (`-sasa` → `-ssa`).
//!   Phinthu-insensitive by construction.

use std::cell::RefCell;

use tantivy::tokenizer::{AsciiFoldingFilter, LowerCaser, RawTokenizer, TextAnalyzer};

use crate::search::thai_fold::{thai_fold, FoldOptions};
use crate::search::tokenizer::{NiggahitaNormalizer, StemmerFilter};
use crate::snowball::Algorithm;
use crate::thai_pali::thai_pali_to_roman;

/// Thai punctuation that Unicode counts as letters: `ฯ`, `ๆ`, `๏`, `๚`, `๛`.
fn is_thai_punctuation_letter(c: char) -> bool {
    matches!(c, '\u{0E2F}' | '\u{0E46}' | '\u{0E4F}' | '\u{0E5A}' | '\u{0E5B}')
}

/// A Latin letter, plain or with diacritics (Latin-1, Latin Extended-A/B,
/// Latin Extended Additional: every letter of romanized Pāli).
fn is_latin_letter(c: char) -> bool {
    c.is_ascii_alphabetic()
        || (c.is_alphabetic()
            && matches!(c, '\u{00C0}'..='\u{024F}' | '\u{1E00}'..='\u{1EFF}'))
}

thread_local! {
    /// Lowercase, niggahita, ASCII folding: the `pli_stem` filters before
    /// the stemmer, over the whole romanized token.
    static PRE_STEM: RefCell<TextAnalyzer> = RefCell::new(
        TextAnalyzer::builder(RawTokenizer::default())
            .filter(LowerCaser)
            .filter(NiggahitaNormalizer)
            .filter(AsciiFoldingFilter)
            .build(),
    );
    /// Lowercase and niggahita only: the romanization with its diacritics,
    /// for `skeleton_fold_diacritics()`.
    static PRE_FOLD: RefCell<TextAnalyzer> = RefCell::new(
        TextAnalyzer::builder(RawTokenizer::default())
            .filter(LowerCaser)
            .filter(NiggahitaNormalizer)
            .build(),
    );
    static ASCII: RefCell<TextAnalyzer> = RefCell::new(
        TextAnalyzer::builder(RawTokenizer::default())
            .filter(AsciiFoldingFilter)
            .build(),
    );
    static STEM: RefCell<TextAnalyzer> = RefCell::new(
        TextAnalyzer::builder(RawTokenizer::default())
            .filter(StemmerFilter::new(Algorithm::Pali))
            .build(),
    );
}

fn run(analyzer: &'static std::thread::LocalKey<RefCell<TextAnalyzer>>, text: &str) -> String {
    analyzer.with(|a| {
        let mut a = a.borrow_mut();
        let mut stream = a.token_stream(text);
        let mut out = String::new();
        while stream.advance() {
            out.push_str(&stream.token().text);
        }
        out
    })
}

/// The folded, romanized and ASCII-folded token, or `None` when it is not a
/// Siam Rath word (a Latin letter, or nothing but punctuation).
fn romanized(token: &str, strip_phinthu: bool) -> Option<String> {
    if token.chars().any(is_latin_letter) {
        return None;
    }
    let folded = thai_fold(token, FoldOptions { strip_phinthu, fold_sara_am: false }).text;
    if !folded.chars().any(|c| c.is_alphanumeric() && !is_thai_punctuation_letter(c)) {
        return None;
    }
    let roman = thai_pali_to_roman(&folded);
    let pre = run(&PRE_STEM, &roman);
    (!pre.is_empty()).then_some(pre)
}

/// The folded and romanized token, lowercase, with its diacritics kept, or
/// `None` as for `romanized()`.
fn romanized_with_diacritics(token: &str, strip_phinthu: bool) -> Option<String> {
    if token.chars().any(is_latin_letter) {
        return None;
    }
    let folded = thai_fold(token, FoldOptions { strip_phinthu, fold_sara_am: false }).text;
    if !folded.chars().any(|c| c.is_alphanumeric() && !is_thai_punctuation_letter(c)) {
        return None;
    }
    let roman = run(&PRE_FOLD, &thai_pali_to_roman(&folded));
    (!roman.is_empty()).then_some(roman)
}

fn stem(ascii: &str) -> String {
    run(&STEM, ascii)
}

/// Undoes, on an ASCII-folded romanization, the inherent `a` that a missing
/// phinthu puts inside a Pāli cluster, as far as it can be told from the
/// letters alone. Applied the same way to every token, text and query.
///
/// - An `a` between a consonant and the same consonant or its aspirate is
///   dropped (`kakh` → `kkh`, `sas` → `ss`, `tat` → `tt`): a double
///   consonant in Pāli is always such a pair, never an aspirate followed by
///   its plain stop.
/// - An `a` between a nasal and a stop of a class it can stand before is
///   dropped (`nat` → `nt`, `nak` → `nk`, `mab` → `mb`). ASCII folding has
///   already made `ṅ ñ ṇ` into `n`.
/// - `m` (from `ṁ`) before `k g c j t d` becomes `n`, so `saṁgha` and
///   `saṅgha` meet.
///
/// The fold also joins some different words (`anata` and `anta`); the spike
/// counts how often.
pub fn skeleton_fold(ascii: &str) -> String {
    const STOPS: &[u8] = b"kgcjtdpb";
    let b = ascii.as_bytes();
    if !b.is_ascii() {
        return ascii.to_string();
    }
    let is_consonant = |c: u8| c.is_ascii_lowercase() && !b"aeiou".contains(&c);
    // The consonant unit that ends at byte i: an aspirate (`kh`) or a letter.
    let unit_ending_at = |i: usize| -> &[u8] {
        if b[i] == b'h' && i > 0 && STOPS.contains(&b[i - 1]) { &b[i - 1..=i] } else { &b[i..=i] }
    };

    let mut out: Vec<u8> = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        if c == b'a' && i > 0 && i + 1 < b.len() && is_consonant(b[i - 1]) && is_consonant(b[i + 1]) {
            let prev = unit_ending_at(i - 1);
            let next = b[i + 1];
            let geminate = prev.len() == 1 && prev[0] == next && next != b'h';
            let nasal_cluster = (prev == b"n" && b"kgcjtd".contains(&next)) || (prev == b"m" && b"pb".contains(&next));
            if geminate || nasal_cluster {
                i += 1;
                continue;
            }
        }
        if c == b'm' && i + 1 < b.len() && b"kgcjtd".contains(&b[i + 1]) {
            out.push(b'n');
        } else {
            out.push(c);
        }
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| ascii.to_string())
}

/// `skeleton_fold()` on the romanization before ASCII folding, so that it
/// sees what the Thai letters wrote:
///
/// - Only a short `a` is dropped: the inherent vowel that a missing phinthu
///   leaves, never a written `ā` (`pajānāti` stays apart from `pajāti`).
/// - A geminate is the same letter on both sides (`ñañ` → `ññ`, but `nañ`
///   keeps its `a`), and an aspirate counts as its stop (`kakh` → `kkh`).
/// - A nasal cluster is a nasal before a stop of its own class: `ṅ` before
///   `k g`, `ñ` before `c j`, `ṇ` before `ṭ ḍ`, `n` before `t d`, `m` before
///   `p b`.
/// - `ṁ` before a stop becomes the nasal of the stop's class, so `saṁgha`
///   and `saṅgha` meet.
pub fn skeleton_fold_diacritics(roman: &str) -> String {
    const STOPS: &[char] = &['k', 'g', 'c', 'j', 'ṭ', 'ḍ', 't', 'd', 'p', 'b'];
    const VOWELS: &[char] = &['a', 'ā', 'i', 'ī', 'u', 'ū', 'e', 'o'];
    let c: Vec<char> = roman.chars().collect();
    let is_consonant = |x: char| x.is_alphabetic() && !VOWELS.contains(&x);
    let class_nasal = |stop: char| match stop {
        'k' | 'g' => Some('ṅ'),
        'c' | 'j' => Some('ñ'),
        'ṭ' | 'ḍ' => Some('ṇ'),
        't' | 'd' => Some('n'),
        'p' | 'b' => Some('m'),
        _ => None,
    };
    // The plain consonant of the unit that ends at index i (`kh` → `k`).
    let unit_ending_at = |i: usize| -> (char, bool) {
        if c[i] == 'h' && i > 0 && STOPS.contains(&c[i - 1]) { (c[i - 1], true) } else { (c[i], false) }
    };

    let mut out = String::with_capacity(roman.len());
    let mut i = 0;
    while i < c.len() {
        let x = c[i];
        if x == 'a' && i > 0 && i + 1 < c.len() && is_consonant(c[i - 1]) && is_consonant(c[i + 1]) {
            let (prev, aspirate) = unit_ending_at(i - 1);
            let next = c[i + 1];
            let geminate = !aspirate && prev == next && next != 'h';
            let nasal_cluster = class_nasal(next) == Some(prev);
            if geminate || nasal_cluster {
                i += 1;
                continue;
            }
        }
        if x == 'ṁ' && i + 1 < c.len() {
            if let Some(n) = class_nasal(c[i + 1]) {
                out.push(n);
                i += 1;
                continue;
            }
        }
        out.push(x);
        i += 1;
    }
    out
}

/// Candidate A: keep phinthu, romanize, stem.
pub fn pali_thai_token_a(token: &str) -> Option<String> {
    romanized(token, false).map(|r| stem(&r))
}

/// Candidate B: remove phinthu, romanize, stem.
pub fn pali_thai_token_b(token: &str) -> Option<String> {
    romanized(token, true).map(|r| stem(&r))
}

/// Candidate C: A, then the skeleton fold of the stem.
pub fn pali_thai_token_c(token: &str) -> Option<String> {
    romanized(token, false).map(|r| skeleton_fold(&stem(&r)))
}

/// Candidate D: remove phinthu, romanize, skeleton fold, stem.
pub fn pali_thai_token_d(token: &str) -> Option<String> {
    romanized(token, true).map(|r| stem(&skeleton_fold(&r)))
}

/// Candidate E: remove phinthu, romanize, `skeleton_fold_diacritics()`,
/// ASCII folding, stem. D with the fold before ASCII folding.
pub fn pali_thai_token_e(token: &str) -> Option<String> {
    romanized_with_diacritics(token, true).map(|r| stem(&run(&ASCII, &skeleton_fold_diacritics(&r))))
}

#[cfg(test)]
mod tests {
    use super::*;

    type Candidate = fn(&str) -> Option<String>;
    const ALL: [(&str, Candidate); 5] = [
        ("A", pali_thai_token_a),
        ("B", pali_thai_token_b),
        ("C", pali_thai_token_c),
        ("D", pali_thai_token_d),
        ("E", pali_thai_token_e),
    ];

    #[test]
    fn test_inflected_forms_give_one_term() {
        for (name, f) in ALL {
            let t = f("ปฏิจฺจสมุปฺปาท");
            assert!(t.is_some(), "{}", name);
            assert_eq!(f("ปฏิจฺจสมุปฺปาโท"), t, "{}", name);
            assert_eq!(f("ปฏิจฺจสมุปฺปาทํ"), t, "{}", name);
        }
        assert_eq!(pali_thai_token_a("ปฏิจฺจสมุปฺปาท").as_deref(), Some("paticcasamuppada"));
    }

    #[test]
    fn test_roman_tokens_are_dropped() {
        for (name, f) in ALL {
            assert_eq!(f("paticcasamuppada"), None, "{}", name);
            assert_eq!(f("paṭiccasamuppādo"), None, "{}", name);
            // A Latin letter inside a Thai word (a source error) drops it too.
            assert_eq!(f("ภิกฺขุx"), None, "{}", name);
            assert_eq!(f("ฯ"), None, "{}", name);
            assert_eq!(f(""), None, "{}", name);
        }
    }

    #[test]
    fn test_thai_and_arabic_digits_give_one_term() {
        for (name, f) in ALL {
            assert_eq!(f("๔"), Some("4".to_string()), "{}", name);
            assert_eq!(f("4"), f("๔"), "{}", name);
            assert_eq!(f("๑๒"), Some("12".to_string()), "{}", name);
        }
    }

    #[test]
    fn test_phinthu_insensitive_candidates() {
        // B, D and E remove phinthu before anything else: equal by construction.
        for (name, f) in [("B", pali_thai_token_b as Candidate), ("D", pali_thai_token_d), ("E", pali_thai_token_e)] {
            for (with, without) in [
                ("ปฏิจฺจสมุปฺปาท", "ปฏิจจสมุปปาท"),
                ("ภิกฺขุ", "ภิกขุ"),
                ("ภิกฺขุสฺส", "ภิกขุสส"),
                ("เทฺว", "เทว"),
            ] {
                assert_eq!(f(with), f(without), "{} {:?}", name, with);
            }
        }
        // C folds the common clusters back.
        assert_eq!(pali_thai_token_c("ปฏิจจสมุปปาท"), pali_thai_token_c("ปฏิจฺจสมุปฺปาท"));
        assert_eq!(pali_thai_token_c("ภิกขุ"), pali_thai_token_c("ภิกฺขุ"));
        // A does not.
        assert_ne!(pali_thai_token_a("ปฏิจจสมุปปาท"), pali_thai_token_a("ปฏิจฺจสมุปฺปาท"));
    }

    #[test]
    fn test_d_restores_the_cluster_the_stemmer_reads() {
        // The genitive -ssa is read as such after the fold.
        assert_eq!(pali_thai_token_d("ภิกฺขุสฺส"), pali_thai_token_d("ภิกฺขุ"));
        assert_eq!(pali_thai_token_d("ธมฺมสฺส"), pali_thai_token_d("ธมฺโม"));
        assert_eq!(pali_thai_token_d("ธมฺมสฺส"), pali_thai_token_d("ธมมสส"));
        for (with, base) in [("ภิกฺขุสฺส", "ภิกฺขุ"), ("ธมฺมสฺส", "ธมฺโม"), ("ธมมสส", "ธมฺโม")] {
            assert_eq!(pali_thai_token_e(with), pali_thai_token_e(base), "{}", with);
        }
    }

    #[test]
    fn test_e_keeps_written_long_vowels_and_nasal_classes_apart() {
        // D drops the ASCII-folded `ā` and joins these; E keeps them apart.
        for (x, y) in [("ปชานาติ", "ปชาติ"), ("วนานิ", "วณฺณิยํ"), ("อนนฺตํ", "อญฺญาตํ"), ("ปญฺญาย", "ปานานํ")] {
            assert_ne!(pali_thai_token_e(x), pali_thai_token_e(y), "{} {}", x, y);
        }
        // What the fold is for still meets.
        for (x, y) in [("สํขารา", "สงฺขารา"), ("อุปปชฺชติ", "อุปฺปชฺชติ"), ("ภิกขุ", "ภิกฺขุ"), ("สํฆสฺส", "สงฺเฆ")] {
            assert_eq!(pali_thai_token_e(x), pali_thai_token_e(y), "{} {}", x, y);
        }
    }

    #[test]
    fn test_skeleton_fold_diacritics() {
        assert_eq!(skeleton_fold_diacritics("paṭicacasamupapāda"), "paṭiccasamuppāda");
        assert_eq!(skeleton_fold_diacritics("bhikakhusasa"), "bhikkhussa");
        assert_eq!(skeleton_fold_diacritics("saṁgha"), "saṅgha");
        assert_eq!(skeleton_fold_diacritics("saṁkhāra"), "saṅkhāra");
        assert_eq!(skeleton_fold_diacritics("pajānāti"), "pajānāti");
        assert_eq!(skeleton_fold_diacritics("sañañā"), "saññā");
        assert_eq!(skeleton_fold_diacritics("sanañā"), "sanañā");
        assert_eq!(skeleton_fold_diacritics("khak"), "khak");
    }

    #[test]
    fn test_related_forms_meet_and_different_words_stay_apart() {
        for (name, f) in ALL {
            assert_eq!(f("ภิกฺขุ"), f("ภิกฺขู"), "{}", name);
            assert_ne!(f("ธมฺม"), f("ธาม"), "{}", name);
            assert_ne!(f("ภิกฺขุ"), f("ธมฺม"), "{}", name);
            assert_ne!(f("รูป"), f("เวทนา"), "{}", name);
        }
    }

    #[test]
    fn test_the_private_use_tho_than_is_folded_first() {
        for (name, f) in ALL {
            assert_eq!(f("ทิฏ\u{F700}ิ"), f("ทิฏฐิ"), "{}", name);
        }
    }

    #[test]
    fn test_skeleton_fold() {
        assert_eq!(skeleton_fold("paticacasamupapada"), "paticcasamuppada");
        assert_eq!(skeleton_fold("bhikakhusasa"), "bhikkhussa");
        assert_eq!(skeleton_fold("manata"), "manta");
        assert_eq!(skeleton_fold("samgha"), "sangha");
        assert_eq!(skeleton_fold("sangha"), "sangha");
        // An aspirate followed by its plain stop is not a cluster.
        assert_eq!(skeleton_fold("khak"), "khak");
        // A word that is already a cluster is unchanged.
        assert_eq!(skeleton_fold("dhamma"), "dhamma");
        // Not ASCII: unchanged.
        assert_eq!(skeleton_fold("ธมฺม"), "ธมฺม");
    }
}
