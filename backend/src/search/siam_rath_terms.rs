//! The index terms of Siam Rath Pāli (Thai script), for the
//! `pli_thai2_stem` analyzer.
//!
//! `pali_thai_term()` turns one Siam Rath token into one index term, or `None`
//! to drop it:
//! 1. A token that holds a Latin letter is dropped, checked before
//!    romanization, so a Roman-script query never matches Siam Rath (a
//!    Roman-only query then gives no term and matches nothing). A token of
//!    Thai punctuation only (`ฯ`) is dropped too.
//! 2. `thai_fold()` with phinthu removed (private-use glyphs, Thai digits,
//!    mark order; no `ํา` fold, which Thai-script Pāli does not use). Without
//!    phinthu, a query typed with or without it gives the same term.
//! 3. `thai_pali_to_roman()`, lowercase, `NiggahitaNormalizer`.
//! 4. `skeleton_fold_diacritics()`: puts back the clusters that the missing
//!    phinthu turned into `CaC`, so the stemmer reads the ending
//!    (`-sasa` → `-ssa`).
//! 5. ASCII folding and the Pāli Snowball stemmer, as in `pli_stem`.
//!
//! The tokens are the runs of letters, digits, Thai marks and private-use
//! glyphs (`siam_rath_word_runs()`): whitespace and punctuation such as `(`,
//! `[` split. `PaliThai2ContentTokenizer` (`pli_thai2_stem`) gives each run's
//! term; `PaliThai2ExactTokenizer` (`pli_thai2_normalize`) gives each run
//! folded with its phinthu, so the exact spelling ranks first. A dropped run
//! leaves a hole in the positions, in the text and the query alike.
//!
//! The steps and their order are part of the `pli_thai2_*` analyzers: a change
//! needs a new analyzer name (docs/thai-tipitaka-bundle.md §8).

use std::cell::RefCell;

use tantivy::tokenizer::{AsciiFoldingFilter, LowerCaser, RawTokenizer, TextAnalyzer, Token, Tokenizer};

use crate::search::thai_fold::{is_thai_combining_mark, thai_fold, FoldOptions};
use crate::search::thai_segmenter::ThaiTokenStream;
use crate::search::tokenizer::{NiggahitaNormalizer, StemmerFilter};
use crate::snowball::Algorithm;
use crate::thai_pali::thai_pali_to_roman;

/// The fold of the Siam Rath `content` terms: phinthu removed, no `ํา` fold.
pub const SIAM_RATH_CONTENT_FOLD: FoldOptions = FoldOptions { strip_phinthu: true, fold_sara_am: false };

/// The fold of the Siam Rath `content_exact` tokens: phinthu kept.
pub const SIAM_RATH_EXACT_FOLD: FoldOptions = FoldOptions { strip_phinthu: false, fold_sara_am: false };

/// Thai punctuation that Unicode counts as letters: `ฯ`, `ๆ`, `๏`, `๚`, `๛`.
pub(crate) fn is_thai_punctuation_letter(c: char) -> bool {
    matches!(c, '\u{0E2F}' | '\u{0E46}' | '\u{0E4F}' | '\u{0E5A}' | '\u{0E5B}')
}

/// A Latin letter, plain or with diacritics (Latin-1, Latin Extended-A/B,
/// Latin Extended Additional: every letter of romanized Pāli).
pub(crate) fn is_latin_letter(c: char) -> bool {
    c.is_ascii_alphabetic() || (c.is_alphabetic() && matches!(c, '\u{00C0}'..='\u{024F}' | '\u{1E00}'..='\u{1EFF}'))
}

thread_local! {
    /// Lowercase and niggahita: the romanization with its diacritics, for
    /// `skeleton_fold_diacritics()`.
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

/// Puts back, on a romanization with its diacritics, the Pāli clusters that a
/// missing phinthu turned into consonant + `a` + consonant, as far as the
/// letters show it. Applied the same way to every token, text and query:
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
///
/// It also joins some different words whose phinthu-less spelling is the same
/// (`upapajjati` / `uppajjati`); phinthu insensitivity is the requirement.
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

/// The `pli_thai2_stem` index term of one Siam Rath token (a run of letters,
/// digits and Thai marks), or `None` to drop it. See the module comment.
pub fn pali_thai_term(token: &str) -> Option<String> {
    if token.chars().any(is_latin_letter) {
        return None;
    }
    let folded = thai_fold(token, SIAM_RATH_CONTENT_FOLD).text;
    if !folded.chars().any(|c| c.is_alphanumeric() && !is_thai_punctuation_letter(c)) {
        return None;
    }
    let roman = run(&PRE_FOLD, &thai_pali_to_roman(&folded));
    if roman.is_empty() {
        return None;
    }
    let term = run(&STEM, &run(&ASCII, &skeleton_fold_diacritics(&roman)));
    (!term.is_empty()).then_some(term)
}

fn is_siam_rath_word_char(c: char) -> bool {
    c.is_alphanumeric() || is_thai_combining_mark(c) || ('\u{F700}'..='\u{F71A}').contains(&c)
}

/// The byte ranges of the Siam Rath tokens of `text`: maximal runs of
/// letters, digits, Thai marks and private-use glyphs.
pub fn siam_rath_word_runs(text: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in text.char_indices() {
        if is_siam_rath_word_char(c) {
            start.get_or_insert(i);
        } else if let Some(a) = start.take() {
            out.push((a, i));
        }
    }
    if let Some(a) = start {
        out.push((a, text.len()));
    }
    out
}

/// The `pli_thai2_normalize` token of one Siam Rath run: folded with its
/// phinthu, or `None` as for `pali_thai_term()`.
pub fn pali_thai_exact_token(token: &str) -> Option<String> {
    if token.chars().any(is_latin_letter) {
        return None;
    }
    let folded = thai_fold(token, SIAM_RATH_EXACT_FOLD).text;
    folded.chars().any(|c| c.is_alphanumeric() && !is_thai_punctuation_letter(c)).then_some(folded)
}

fn run_tokens(text: &str, make: fn(&str) -> Option<String>) -> ThaiTokenStream {
    let tokens = siam_rath_word_runs(text)
        .into_iter()
        .enumerate()
        .filter_map(|(position, (a, b))| {
            make(&text[a..b]).map(|t| Token { offset_from: a, offset_to: b, position, text: t, position_length: 1 })
        })
        .collect();
    ThaiTokenStream::new(tokens)
}

/// The tokenizer of the `pli_thai2_stem` analyzer: `pali_thai_term()` of
/// each run.
#[derive(Clone, Default)]
pub struct PaliThai2ContentTokenizer;

impl Tokenizer for PaliThai2ContentTokenizer {
    type TokenStream<'a> = ThaiTokenStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> ThaiTokenStream {
        run_tokens(text, pali_thai_term)
    }
}

/// The tokenizer of the `pli_thai2_normalize` analyzer:
/// `pali_thai_exact_token()` of each run.
#[derive(Clone, Default)]
pub struct PaliThai2ExactTokenizer;

impl Tokenizer for PaliThai2ExactTokenizer {
    type TokenStream<'a> = ThaiTokenStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> ThaiTokenStream {
        run_tokens(text, pali_thai_exact_token)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tantivy::tokenizer::TokenStream;

    fn t(token: &str) -> Option<String> {
        pali_thai_term(token)
    }

    #[test]
    fn test_inflected_forms_give_one_term() {
        let base = t("ปฏิจฺจสมุปฺปาท");
        assert_eq!(base.as_deref(), Some("paticcasamuppada"));
        assert_eq!(t("ปฏิจฺจสมุปฺปาโท"), base);
        assert_eq!(t("ปฏิจฺจสมุปฺปาทํ"), base);
    }

    #[test]
    fn test_roman_tokens_are_dropped() {
        assert_eq!(t("paticcasamuppada"), None);
        assert_eq!(t("paṭiccasamuppādo"), None);
        // A Latin letter inside a Thai word (a source error) drops it too.
        assert_eq!(t("ภิกฺขุx"), None);
        assert_eq!(t("ฯ"), None);
        assert_eq!(t(""), None);
    }

    #[test]
    fn test_thai_and_arabic_digits_give_one_term() {
        assert_eq!(t("๔"), Some("4".to_string()));
        assert_eq!(t("4"), t("๔"));
        assert_eq!(t("๑๒"), Some("12".to_string()));
    }

    #[test]
    fn test_phinthu_insensitive() {
        for (with, without) in [
            ("ปฏิจฺจสมุปฺปาท", "ปฏิจจสมุปปาท"),
            ("ภิกฺขุ", "ภิกขุ"),
            ("ภิกฺขุสฺส", "ภิกขุสส"),
            ("เทฺว", "เทว"),
        ] {
            assert_eq!(t(with), t(without), "{:?}", with);
        }
    }

    #[test]
    fn test_the_cluster_the_stemmer_reads_is_restored() {
        // The genitive -ssa is read as such, with or without phinthu.
        for (with, base) in [("ภิกฺขุสฺส", "ภิกฺขุ"), ("ธมฺมสฺส", "ธมฺโม"), ("ธมมสส", "ธมฺโม")] {
            assert_eq!(t(with), t(base), "{}", with);
        }
    }

    #[test]
    fn test_written_long_vowels_and_nasal_classes_stay_apart() {
        for (x, y) in [("ปชานาติ", "ปชาติ"), ("วนานิ", "วณฺณิยํ"), ("อนนฺตํ", "อญฺญาตํ"), ("ปญฺญาย", "ปานานํ")] {
            assert_ne!(t(x), t(y), "{} {}", x, y);
        }
        // What the fold is for still meets.
        for (x, y) in [("สํขารา", "สงฺขารา"), ("อุปปชฺชติ", "อุปฺปชฺชติ"), ("ภิกขุ", "ภิกฺขุ"), ("สํฆสฺส", "สงฺเฆ")] {
            assert_eq!(t(x), t(y), "{} {}", x, y);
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
        // An aspirate followed by its plain stop is not a cluster.
        assert_eq!(skeleton_fold_diacritics("khak"), "khak");
        assert_eq!(skeleton_fold_diacritics("dhamma"), "dhamma");
    }

    #[test]
    fn test_related_forms_meet_and_different_words_stay_apart() {
        assert_eq!(t("ภิกฺขุ"), t("ภิกฺขู"));
        assert_ne!(t("ธมฺม"), t("ธาม"));
        assert_ne!(t("ภิกฺขุ"), t("ธมฺม"));
        assert_ne!(t("รูป"), t("เวทนา"));
    }

    #[test]
    fn test_the_private_use_tho_than_is_folded_first() {
        assert_eq!(t("ทิฏ\u{F700}ิ"), t("ทิฏฐิ"));
    }

    fn stream(mut tok: impl Tokenizer, text: &str) -> Vec<(String, String, usize)> {
        let mut s = tok.token_stream(text);
        let mut out = Vec::new();
        while s.advance() {
            let t = s.token();
            out.push((t.text.clone(), text[t.offset_from..t.offset_to].to_string(), t.position));
        }
        out
    }

    #[test]
    fn test_siam_rath_tokenizers() {
        let text = "เอวํ เม สุตํ ฯ (ภิกฺขเว) dhamma ๔";
        let content = stream(PaliThai2ContentTokenizer, text);
        let words: Vec<&str> = content.iter().map(|t| t.1.as_str()).collect();
        assert_eq!(words, vec!["เอวํ", "เม", "สุตํ", "ภิกฺขเว", "๔"]);
        // `ฯ` and the Roman word leave holes in the positions.
        assert_eq!(content.iter().map(|t| t.2).collect::<Vec<_>>(), vec![0, 1, 2, 4, 6]);
        assert_eq!(content[4].0, "4");

        let exact = stream(PaliThai2ExactTokenizer, text);
        let texts: Vec<&str> = exact.iter().map(|t| t.0.as_str()).collect();
        assert_eq!(texts, vec!["เอวํ", "เม", "สุตํ", "ภิกฺขเว", "4"]);
        assert_eq!(exact.iter().map(|t| t.2).collect::<Vec<_>>(), vec![0, 1, 2, 4, 6]);
        // The private-use glyph is folded, its offsets stay in the original.
        let exact = stream(PaliThai2ExactTokenizer, "ทิฏ\u{F700}ิ");
        assert_eq!(exact[0].0, "ทิฏฐิ");
        assert_eq!(exact[0].1, "ทิฏ\u{F700}ิ");
    }
}
