//! Thai word segmentation for the Thai analyzers (`th_seg1_*`, `th_seg2_*`).
//!
//! Thai is written without spaces between words, so `SimpleTokenizer` turns a
//! phrase into one long token. These tokenizers split Thai text into words with
//! `nlpo3`'s newmm and the word lists in `thai_words/`, keep the segments that
//! hold a letter or digit, and pass Latin and digit runs through as their own
//! segments.
//!
//! - `th_seg1_*` (`ThaiSeg1Tokenizer`): newmm words of the text as written.
//! - `th_seg2_*` content (`ThaiSeg2ContentTokenizer`): the text folded
//!   (`thai_fold()`, phinthu removed), newmm words, each word split into its
//!   compound parts (`split_compound_recursive()` with `th_seg2_split_rule()`).
//! - `th_seg2_*` exact (`ThaiSeg2ExactTokenizer`): the text folded with its
//!   phinthu, newmm words, but a whitespace chunk of Thai-script Pāli
//!   (`is_thai_script_pali_word()`) is one whole token. No splitting.
//!
//! Token offsets always point into the original text.
//!
//! The word lists, the split lists, the fold and the `nlpo3` version are part
//! of the analyzers: an index built with one list misses hits for a query
//! segmented with another. A change to any of them needs a new analyzer
//! version; see `thai_words/README.md` and docs/thai-tipitaka-bundle.md §8.

use std::collections::HashSet;
use std::sync::LazyLock;

use nlpo3::tokenizer::newmm::NewmmTokenizer;
use nlpo3::tokenizer::tokenizer_trait::Tokenizer as _;
use tantivy::tokenizer::{Token, TokenStream, Tokenizer};

use crate::logger::warn;
use crate::search::thai_fold::{is_thai_combining_mark, thai_fold, FoldOptions, FoldedText};

/// PyThaiNLP's `words_th.txt`, unchanged.
pub const UPSTREAM_WORDS_TH: &str = include_str!("thai_words/words_th.txt");

/// The names and Pāli terms the app adds to the upstream list.
pub const SIMSAPA_WORDS_TH: &str = include_str!("thai_words/simsapa_words_th.txt");

/// `th_seg2`: dictionary words that are never a part of a split.
pub const TH_SEG2_NEVER_PART: &str = include_str!("thai_words/th_seg2_never_part.txt");

/// `th_seg2`: words under 3 chars that may still be a part of a split.
pub const TH_SEG2_SHORT_PARTS: &str = include_str!("thai_words/th_seg2_short_parts.txt");

/// The entries of a word list, without comments and blank lines.
fn list_entries(list: &'static str) -> impl Iterator<Item = &'static str> {
    list.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'))
}

/// The words of both lists, without comments and blank lines.
fn seg1_word_list() -> Vec<String> {
    list_entries(UPSTREAM_WORDS_TH).chain(list_entries(SIMSAPA_WORDS_TH)).map(str::to_string).collect()
}

/// Built on first use, not when an index is opened: building the dictionary
/// trie takes a noticeable moment, and most sessions never tokenize Thai.
static SEG1: LazyLock<NewmmTokenizer> = LazyLock::new(|| NewmmTokenizer::from_word_list(seg1_word_list()));

/// Thai punctuation that is a letter to Unicode (`ฯ`, `ๆ`, `๏`, `๚`, `๛`), but
/// is not a word.
fn is_thai_punctuation(c: char) -> bool {
    matches!(c, '\u{0E2F}' | '\u{0E46}' | '\u{0E4F}' | '\u{0E5A}' | '\u{0E5B}')
}

fn is_word_like(segment: &str) -> bool {
    segment.chars().any(|c| c.is_alphanumeric() && !is_thai_punctuation(c))
}

/// The byte ranges of the words of `text`, segmented with the `th_seg1` word
/// lists (`th_seg2` uses the same lists), in text order.
pub fn seg1_word_ranges(text: &str) -> Vec<(usize, usize)> {
    if text.is_empty() {
        return Vec::new();
    }
    let parts = match SEG1.segment(text, false, false) {
        Ok(p) => p,
        Err(e) => {
            warn(&format!("Thai segmenter failed, text not indexed: {}", e));
            return Vec::new();
        }
    };

    // newmm returns the text cut into consecutive pieces. Their offsets are
    // their running lengths; a piece that is not where it should be (never
    // seen) is looked for further on, so the offsets stay correct.
    let mut out = Vec::with_capacity(parts.len());
    let mut pos = 0usize;
    for part in &parts {
        if part.is_empty() {
            continue;
        }
        let start = if text[pos..].starts_with(part.as_str()) {
            pos
        } else {
            match text[pos..].find(part.as_str()) {
                Some(i) => pos + i,
                None => {
                    warn("Thai segmenter returned a piece that is not in the text; the rest of the text is not indexed");
                    break;
                }
            }
        };
        let end = start + part.len();
        if is_word_like(part) {
            out.push((start, end));
        }
        pos = end;
    }
    out
}

/// True when a whitespace-separated word is Pāli in Thai script: it holds a
/// phinthu (U+0E3A), or a niggahita (U+0E4D) that is not the first half of a
/// decomposed `ำ` (U+0E4D U+0E32). Thai words use neither, apart from a rare
/// stray phinthu. Apply it to the text before phinthu removal.
pub fn is_thai_script_pali_word(word: &str) -> bool {
    let mut chars = word.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\u{0E3A}' => return true,
            '\u{0E4D}' if chars.peek() != Some(&'\u{0E32}') => return true,
            _ => {}
        }
    }
    false
}

/// The words of the `th_seg1` lists as a set, for splitting compounds. Built
/// on first use from the same lists as `SEG1`, which keeps its own trie.
static SEG1_WORD_SET: LazyLock<HashSet<String>> = LazyLock::new(|| seg1_word_list().into_iter().collect());

/// How `split_compound()` splits a token into dictionary words.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SplitRule {
    /// The shortest part allowed, in chars (code points, combining marks
    /// included). 1 allows every dictionary word.
    pub min_part_chars: usize,
    /// Dictionary words that are never a part (a bound prefix such as `ประ`,
    /// so `ประการ` is not split into `ประ·การ`).
    pub never_part: &'static [&'static str],
    /// Dictionary words shorter than `min_part_chars` that may still be a
    /// part (`มี`, so `มีสติ` splits into `มี·สติ`).
    pub short_parts: &'static [&'static str],
}

impl SplitRule {
    /// Every dictionary word may be a part; nothing is exempt.
    pub const PLAIN: SplitRule = SplitRule { min_part_chars: 1, never_part: &[], short_parts: &[] };

    /// May `part` (a dictionary word) be a part of a split?
    fn allows_part(&self, part: &str, chars: usize) -> bool {
        !self.never_part.contains(&part) && (chars >= self.min_part_chars || self.short_parts.contains(&part))
    }
}

/// The byte ranges of the parts of `token` (relative to `token`), or one
/// range for the whole token when it is not fully covered by two or more
/// dictionary words of the `th_seg1` lists.
///
/// The parts are a tiling of the token with the fewest dictionary words; the
/// whole token is never a candidate tiling, so a dictionary compound is split
/// too. Ties are broken by the longest first part, then the longest second
/// part, and so on. The result depends only on `token`, never on its context,
/// so a query and a text always split a word the same way.
pub fn split_compound(token: &str, rule: SplitRule) -> Vec<(usize, usize)> {
    let whole = vec![(0, token.len())];
    if token.is_empty() {
        return whole;
    }

    // The char boundaries where a part may start or end: not before a
    // combining mark.
    let chars: Vec<(usize, char)> = token.char_indices().collect();
    let n = chars.len();
    let byte_at = |i: usize| if i == n { token.len() } else { chars[i].0 };
    let can_cut = |i: usize| i == 0 || i == n || !is_thai_combining_mark(chars[i].1);

    // best[i]: the fewest parts that tile chars[i..], and the end of the
    // first part of the preferred tiling. Filled from the end, so for each
    // start the longest first part is tried first and kept on a tie.
    let mut best: Vec<Option<(usize, usize)>> = vec![None; n + 1];
    best[n] = Some((0, n));
    for i in (0..n).rev() {
        if !can_cut(i) {
            continue;
        }
        for j in ((i + 1)..=n).rev() {
            if !can_cut(j) || (i == 0 && j == n) {
                continue;
            }
            let Some((rest, _)) = best[j] else { continue };
            let part = &token[byte_at(i)..byte_at(j)];
            if !SEG1_WORD_SET.contains(part) || !rule.allows_part(part, j - i) {
                continue;
            }
            let parts = rest + 1;
            if best[i].is_none_or(|(p, _)| parts < p) {
                best[i] = Some((parts, j));
            }
        }
    }

    let Some(_) = best[0] else { return whole };
    let mut out = Vec::new();
    let mut i = 0;
    while i < n {
        let (_, j) = best[i].expect("a tiling continues from every cut it names");
        out.push((byte_at(i), byte_at(j)));
        i = j;
    }
    out
}

/// The parts of `token`, each split again by `split_compound()` until no part
/// splits. The recursion makes the split independent of the context: a word
/// typed alone is split the same way as the same word inside a compound.
pub fn split_compound_recursive(token: &str, rule: SplitRule) -> Vec<(usize, usize)> {
    fn go(word: &str, rule: SplitRule, base: usize, out: &mut Vec<(usize, usize)>) {
        let parts = split_compound(word, rule);
        if parts.len() == 1 {
            out.push((base, base + word.len()));
        } else {
            for (a, b) in parts {
                go(&word[a..b], rule, base + a, out);
            }
        }
    }
    let mut out = Vec::new();
    go(token, rule, 0, &mut out);
    out
}

static TH_SEG2_NEVER_PART_LIST: LazyLock<Vec<&'static str>> = LazyLock::new(|| list_entries(TH_SEG2_NEVER_PART).collect());
static TH_SEG2_SHORT_PARTS_LIST: LazyLock<Vec<&'static str>> = LazyLock::new(|| list_entries(TH_SEG2_SHORT_PARTS).collect());

/// The split rule of the `th_seg2_*` analyzers (`min3-rec` with two lists):
/// parts of at least 3 chars, a few shorter words allowed
/// (`th_seg2_short_parts.txt`), a few bound syllables never a part
/// (`th_seg2_never_part.txt`). Used with `split_compound_recursive()`.
pub fn th_seg2_split_rule() -> SplitRule {
    SplitRule {
        min_part_chars: 3,
        never_part: TH_SEG2_NEVER_PART_LIST.as_slice(),
        short_parts: TH_SEG2_SHORT_PARTS_LIST.as_slice(),
    }
}

/// The fold of the `th_seg2` content analyzers: phinthu removed.
pub const TH_SEG2_CONTENT_FOLD: FoldOptions = FoldOptions { strip_phinthu: true, fold_sara_am: true };

/// The fold of the `th_seg2` exact analyzer: phinthu kept.
pub const TH_SEG2_EXACT_FOLD: FoldOptions = FoldOptions { strip_phinthu: false, fold_sara_am: true };

/// The `th_seg2` content token ranges of a text folded with
/// `TH_SEG2_CONTENT_FOLD`: newmm words, each split into its compound parts.
pub fn th_seg2_content_ranges(folded: &str) -> Vec<(usize, usize)> {
    let rule = th_seg2_split_rule();
    let words = seg1_word_ranges(folded);
    let mut out = Vec::with_capacity(words.len() + words.len() / 4);
    for (a, b) in words {
        out.extend(split_compound_recursive(&folded[a..b], rule).into_iter().map(|(pa, pb)| (a + pa, a + pb)));
    }
    out
}

/// A word character of a whitespace chunk: a letter, a digit or a Thai mark.
fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || is_thai_combining_mark(c)
}

/// The whitespace-separated chunks of `s`, trimmed of leading and trailing
/// non-word characters (punctuation, quote marks); empty ones are left out.
fn trimmed_whitespace_chunks(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    for chunk in s.split(char::is_whitespace) {
        let (a, b) = (at, at + chunk.len());
        at = b + s[b..].chars().next().map_or(0, char::len_utf8);
        let Some(first) = chunk.char_indices().find(|(_, c)| is_word_char(*c)).map(|(i, _)| i) else { continue };
        let last = chunk.char_indices().rev().find(|(_, c)| is_word_char(*c)).map_or(0, |(i, c)| i + c.len_utf8());
        out.push((a + first, a + last));
    }
    out
}

/// The `th_seg2` exact token ranges of a text folded with
/// `TH_SEG2_EXACT_FOLD`: a whitespace chunk (trimmed of punctuation) that is
/// Thai-script Pāli is one token, everything else is newmm words. A chunk
/// that joins Pāli to Thai words without a space is one token too; its words
/// are found through the content field.
pub fn th_seg2_exact_ranges(folded: &str) -> Vec<(usize, usize)> {
    let pali: Vec<(usize, usize)> = trimmed_whitespace_chunks(folded)
        .into_iter()
        .filter(|&(a, b)| is_thai_script_pali_word(&folded[a..b]))
        .collect();
    let words = seg1_word_ranges(folded);
    if pali.is_empty() {
        return words;
    }
    let mut out: Vec<(usize, usize)> =
        words.into_iter().filter(|&(a, b)| !pali.iter().any(|&(pa, pb)| a < pb && pa < b)).collect();
    out.extend(pali);
    out.sort_unstable();
    out
}

/// Tokens for the ranges of a folded text: the folded text of each range,
/// the offsets of the original text it was folded from, consecutive positions.
fn folded_tokens(folded: &FoldedText, ranges: Vec<(usize, usize)>) -> Vec<Token> {
    ranges
        .into_iter()
        .enumerate()
        .map(|(position, (a, b))| {
            let (from, to) = folded.original_range(a, b);
            Token { offset_from: from, offset_to: to, position, text: folded.text[a..b].to_string(), position_length: 1 }
        })
        .collect()
}

/// The Tantivy tokenizer of the `th_seg1_*` analyzers.
#[derive(Clone, Default)]
pub struct ThaiSeg1Tokenizer;

pub struct ThaiTokenStream {
    tokens: Vec<Token>,
    /// The index of the current token plus one; 0 before the first `advance()`.
    next: usize,
}

impl ThaiTokenStream {
    pub(crate) fn new(tokens: Vec<Token>) -> Self {
        ThaiTokenStream { tokens, next: 0 }
    }
}

impl TokenStream for ThaiTokenStream {
    fn advance(&mut self) -> bool {
        if self.next < self.tokens.len() {
            self.next += 1;
            true
        } else {
            false
        }
    }

    fn token(&self) -> &Token {
        &self.tokens[self.next - 1]
    }

    fn token_mut(&mut self) -> &mut Token {
        &mut self.tokens[self.next - 1]
    }
}

impl Tokenizer for ThaiSeg1Tokenizer {
    type TokenStream<'a> = ThaiTokenStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> ThaiTokenStream {
        let tokens = seg1_word_ranges(text)
            .into_iter()
            .enumerate()
            .map(|(position, (from, to))| Token {
                offset_from: from,
                offset_to: to,
                position,
                text: text[from..to].to_string(),
                position_length: 1,
            })
            .collect();
        ThaiTokenStream { tokens, next: 0 }
    }
}

/// The tokenizer of the `th_seg2_stem` and `th_seg2_fold` analyzers:
/// `thai_fold()` with phinthu removed, then `th_seg2_content_ranges()`.
#[derive(Clone, Default)]
pub struct ThaiSeg2ContentTokenizer;

impl Tokenizer for ThaiSeg2ContentTokenizer {
    type TokenStream<'a> = ThaiTokenStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> ThaiTokenStream {
        let folded = thai_fold(text, TH_SEG2_CONTENT_FOLD);
        let ranges = th_seg2_content_ranges(&folded.text);
        ThaiTokenStream { tokens: folded_tokens(&folded, ranges), next: 0 }
    }
}

/// The tokenizer of the `th_seg2_normalize` analyzer: `thai_fold()` with
/// phinthu kept, then `th_seg2_exact_ranges()`.
#[derive(Clone, Default)]
pub struct ThaiSeg2ExactTokenizer;

impl Tokenizer for ThaiSeg2ExactTokenizer {
    type TokenStream<'a> = ThaiTokenStream;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> ThaiTokenStream {
        let folded = thai_fold(text, TH_SEG2_EXACT_FOLD);
        let ranges = th_seg2_exact_ranges(&folded.text);
        ThaiTokenStream { tokens: folded_tokens(&folded, ranges), next: 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::{Digest, Sha256};

    fn words(text: &str) -> Vec<&str> {
        seg1_word_ranges(text).into_iter().map(|(a, b)| &text[a..b]).collect()
    }

    fn sha256_hex(text: &str) -> String {
        Sha256::digest(text.as_bytes()).iter().map(|b| format!("{:02x}", b)).collect()
    }

    /// The word lists are part of the `th_seg1_*` analyzers. A changed list
    /// needs a new analyzer version (`th_seg2_*`) with its own copy of the
    /// lists, never an edit here: see `thai_words/README.md`.
    #[test]
    fn test_thai_word_lists_are_pinned() {
        assert_eq!(
            sha256_hex(UPSTREAM_WORDS_TH),
            "12bf4d04e8d59a8b235eb9e7ac59b18e5f4d56320f25e75e9c9f8f565543b481",
            "words_th.txt changed: th_seg1 and th_seg2 must keep their list, add new analyzer names for a new one"
        );
        assert_eq!(
            sha256_hex(SIMSAPA_WORDS_TH),
            "978885139d5f372af9f88f740cb1e48436805aaf451df8b0a1b90447aad56746",
            "simsapa_words_th.txt changed: th_seg1 and th_seg2 must keep their list, add new analyzer names for a new one"
        );
        assert_eq!(
            sha256_hex(TH_SEG2_NEVER_PART),
            "b291ce38ad232683f7581550afd7609007ed9a83b8fcbfaf55660a101182076e",
            "th_seg2_never_part.txt changed: th_seg2 must keep its list, add th_seg3 for a new one"
        );
        assert_eq!(
            sha256_hex(TH_SEG2_SHORT_PARTS),
            "cea62805e0792dd889b36149059868368208795099fe245b235c8aed68153b95",
            "th_seg2_short_parts.txt changed: th_seg2 must keep its list, add th_seg3 for a new one"
        );
        assert_eq!(th_seg2_split_rule().never_part, &["ประ", "เกีย", "อันต", "เณร"]);
        assert_eq!(th_seg2_split_rule().short_parts, &["มี", "ผล", "บท", "ภพ"]);
    }

    #[test]
    fn test_thai_phrase_is_split_into_words() {
        assert_eq!(
            words("ข้าพเจ้าได้สดับมาอย่างนี้"),
            vec!["ข้าพเจ้า", "ได้", "สดับ", "มา", "อย่างนี้"]
        );
        assert_eq!(words("พระผู้มีพระภาคประทับอยู่"), vec!["พระ", "ผู้", "มี", "พระ", "ภาค", "ประทับ", "อยู่"]);
    }

    #[test]
    fn test_project_words_are_one_token() {
        // Split into fragments by words_th.txt alone (อนาถ·บิ·ณฑิก).
        assert_eq!(words("ท่านอนาถบิณฑิกคฤหบดี"), vec!["ท่าน", "อนาถบิณฑิก", "คฤหบดี"]);
        assert_eq!(words("ปฏิจจสมุปบาท"), vec!["ปฏิจจสมุปบาท"]);
    }

    #[test]
    fn test_spaces_and_punctuation_are_not_tokens() {
        assert_eq!(words("ภิกษุ ฯ ภิกษุ ๆ"), vec!["ภิกษุ", "ภิกษุ"]);
        assert!(words("").is_empty());
        assert!(words("  \n ").is_empty());
    }

    #[test]
    fn test_is_thai_script_pali_word() {
        assert!(is_thai_script_pali_word("ภิกฺขเว"));
        assert!(is_thai_script_pali_word("เอวํ"));
        assert!(is_thai_script_pali_word("ปฏิจฺจสมุปฺปาโท"));
        // A niggahita at the very end, and before another letter.
        assert!(is_thai_script_pali_word("สํฆ"));
        assert!(!is_thai_script_pali_word("กำหนด"));
        assert!(!is_thai_script_pali_word("ทำ"));
        // A decomposed ำ is not a niggahita.
        assert!(!is_thai_script_pali_word("กําหนด"));
        assert!(!is_thai_script_pali_word("ภิกษุ"));
        assert!(!is_thai_script_pali_word(""));
        // A Thai word with a stray phinthu counts as Pāli (Royal has 16).
        assert!(is_thai_script_pali_word("ทุกขฺ"));
    }

    fn parts(token: &str, rule: SplitRule) -> Vec<&str> {
        split_compound(token, rule).into_iter().map(|(a, b)| &token[a..b]).collect()
    }

    #[test]
    fn test_split_compound_into_dictionary_words() {
        let r = SplitRule::PLAIN;
        assert_eq!(parts("มีสติ", r), vec!["มี", "สติ"]);
        assert_eq!(parts("เป็นทุกข์", r), vec!["เป็น", "ทุกข์"]);
        assert_eq!(parts("ปรินิพพาน", r), vec!["ปริ", "นิพพาน"]);
        assert_eq!(parts("สัมมาสติ", r), vec!["สัมมา", "สติ"]);
    }

    #[test]
    fn test_split_compound_keeps_uncovered_tokens_whole() {
        let r = SplitRule::PLAIN;
        for w in ["ตาม", "เมตตา", "อนัตตา", "สติ", "Sutta", "12", ""] {
            assert_eq!(parts(w, r), if w.is_empty() { vec![""] } else { vec![w] }, "{:?}", w);
        }
    }

    #[test]
    fn test_split_compound_rule_options() {
        assert_eq!(parts("ธรรมดา", SplitRule::PLAIN), vec!["ธรรม", "ดา"]);
        // มี is 2 chars: a 3-char minimum keeps มีสติ whole.
        let min3 = SplitRule { min_part_chars: 3, ..SplitRule::PLAIN };
        assert_eq!(parts("มีสติ", min3), vec!["มีสติ"]);
        assert_eq!(parts("ปรินิพพาน", min3), vec!["ปริ", "นิพพาน"]);
        // An allowed short part, and a word that is never a part.
        let lists = SplitRule { min_part_chars: 3, never_part: &["ประ"], short_parts: &["มี"] };
        assert_eq!(parts("มีสติ", lists), vec!["มี", "สติ"]);
        assert_eq!(parts("ประการ", min3), vec!["ประ", "การ"]);
        assert_eq!(parts("ประการ", lists), vec!["ประการ"]);
        assert_eq!(parts("ประกอบด้วย", lists), vec!["ประกอบ", "ด้วย"]);
    }

    #[test]
    fn test_split_compound_parts_tile_the_token_on_char_boundaries() {
        for w in ["มีสติ", "เป็นทุกข์", "ปรินิพพาน", "ข้าพเจ้าได้สดับ", "ธรรมวินัย", "ความทุกข์"] {
            let ranges = split_compound(w, SplitRule::PLAIN);
            assert_eq!(ranges.first().unwrap().0, 0);
            assert_eq!(ranges.last().unwrap().1, w.len());
            for pair in ranges.windows(2) {
                assert_eq!(pair[0].1, pair[1].0, "{:?}", w);
            }
            for (a, b) in ranges {
                assert!(a < b && w.is_char_boundary(a) && w.is_char_boundary(b));
                assert!(!is_thai_combining_mark(w[a..].chars().next().unwrap()), "{:?}", w);
            }
        }
    }

    #[test]
    fn test_split_compound_does_not_depend_on_the_context() {
        let sentence = "ภิกษุมีสติเป็นทุกข์ในปรินิพพานแห่งพระผู้มีพระภาค";
        for (a, b) in seg1_word_ranges(sentence) {
            let token = &sentence[a..b];
            let alone = token.to_string();
            assert_eq!(
                parts(token, SplitRule::PLAIN),
                parts(&alone, SplitRule::PLAIN),
                "{:?}",
                token
            );
        }
        // The same compound at the start, in the middle and at the end.
        let mut seen = Vec::new();
        for text in ["มีสติ ดี", "ภิกษุ มีสติ ดี", "ภิกษุ มีสติ"] {
            for (a, b) in seg1_word_ranges(text) {
                if &text[a..b] == "มีสติ" {
                    seen.push(parts(&text[a..b], SplitRule::PLAIN));
                }
            }
        }
        assert_eq!(seen.len(), 3);
        assert!(seen.iter().all(|p| p == &vec!["มี", "สติ"]));
    }

    #[test]
    fn test_offsets_are_byte_offsets_into_the_text() {
        let text = "๑ มูลปริยายสูตร Sutta 12";
        for (a, b) in seg1_word_ranges(text) {
            assert!(text.is_char_boundary(a) && text.is_char_boundary(b));
            assert!(a < b);
        }
        let w = words(text);
        assert!(w.contains(&"Sutta"), "{:?}", w);
        assert!(w.contains(&"12"), "{:?}", w);
        assert!(w.contains(&"๑"), "{:?}", w);
    }

    fn seg2_content(text: &str) -> Vec<String> {
        let folded = thai_fold(text, TH_SEG2_CONTENT_FOLD);
        th_seg2_content_ranges(&folded.text).into_iter().map(|(a, b)| folded.text[a..b].to_string()).collect()
    }

    fn seg2_exact(text: &str) -> Vec<String> {
        let folded = thai_fold(text, TH_SEG2_EXACT_FOLD);
        th_seg2_exact_ranges(&folded.text).into_iter().map(|(a, b)| folded.text[a..b].to_string()).collect()
    }

    #[test]
    fn test_th_seg2_split_rule() {
        let rec = |w: &str| -> Vec<String> {
            split_compound_recursive(w, th_seg2_split_rule()).into_iter().map(|(a, b)| w[a..b].to_string()).collect()
        };
        assert_eq!(rec("มีสติ"), vec!["มี", "สติ"]);
        assert_eq!(rec("เป็นทุกข์"), vec!["เป็น", "ทุกข์"]);
        assert_eq!(rec("ปรินิพพาน"), vec!["ปริ", "นิพพาน"]);
        assert_eq!(rec("ธรรมวินัย"), vec!["ธรรม", "วินัย"]);
        assert_eq!(rec("สิกขาบท"), vec!["สิกขา", "บท"]);
        // Never a part: a bound prefix or syllable.
        for w in ["ประการ", "เกียรติ", "ตาม", "เมตตา", "อนัตตา", "ธรรม", "สติ"] {
            assert_eq!(rec(w), vec![w], "{}", w);
        }
    }

    #[test]
    fn test_split_compound_recursive_splits_each_part_again() {
        // A part that is itself a compound is split again, so the result is
        // the same as splitting the parts one by one.
        let rule = SplitRule::PLAIN;
        for w in ["ธรรมวินัย", "สัมมาสติ", "ข้าพเจ้าได้สดับ"] {
            let ranges = split_compound_recursive(w, rule);
            for &(a, b) in &ranges {
                assert_eq!(split_compound(&w[a..b], rule).len(), 1, "{:?} part {:?}", w, &w[a..b]);
            }
            assert_eq!(ranges.first().unwrap().0, 0);
            assert_eq!(ranges.last().unwrap().1, w.len());
        }
    }

    #[test]
    fn test_th_seg2_content_folds_and_splits() {
        assert_eq!(seg2_content("ภิกษุมีสติ"), vec!["ภิกษุ", "มี", "สติ"]);
        // Phinthu removed: the Pāli spelling with and without it is the same.
        assert_eq!(seg2_content("ปฏิจฺจสมุปฺปาท"), seg2_content("ปฏิจจสมุปปาท"));
        assert_eq!(seg2_content("กําหนดรู้"), seg2_content("กำหนดรู้"));
        assert_eq!(seg2_content("อริยสัจ ๔"), seg2_content("อริยสัจ 4"));
        assert_eq!(seg2_content("ป\u{F700}ม"), seg2_content("ปฐม"));
    }

    #[test]
    fn test_th_seg2_exact_keeps_pali_chunks_whole_and_thai_unsplit() {
        assert_eq!(seg2_exact("ภิกษุมีสติ"), vec!["ภิกษุ", "มีสติ"]);
        // A Pāli chunk is one token with its phinthu, trimmed of punctuation.
        let t = seg2_exact("บทว่า “ปฏิจฺจสมุปฺปาโท” คือ");
        assert!(t.contains(&"ปฏิจฺจสมุปฺปาโท".to_string()), "{:?}", t);
        assert!(t.contains(&"บท".to_string()) || t.contains(&"บทว่า".to_string()), "{:?}", t);
        // Pāli joined to Thai: the whole chunk is one token.
        assert_eq!(seg2_exact("บทว่าธมฺโม"), vec!["บทว่าธมฺโม"]);
        // A decomposed ำ is Thai, folded and segmented.
        assert_eq!(seg2_exact("กําหนด"), seg2_exact("กำหนด"));
    }

    #[test]
    fn test_th_seg2_tokens_point_into_the_original_text() {
        let text = "กําหนด ๑๒ มีสติ ปฏิจฺจ";
        let mut tok = ThaiSeg2ContentTokenizer;
        let mut stream = tok.token_stream(text);
        let mut seen = Vec::new();
        let mut positions = Vec::new();
        while stream.advance() {
            let t = stream.token();
            seen.push((t.text.clone(), text[t.offset_from..t.offset_to].to_string()));
            positions.push(t.position);
        }
        assert!(seen.contains(&("กำหนด".to_string(), "กําหนด".to_string())), "{:?}", seen);
        assert!(seen.contains(&("12".to_string(), "๑๒".to_string())), "{:?}", seen);
        assert!(seen.contains(&("มี".to_string(), "มี".to_string())), "{:?}", seen);
        assert!(seen.contains(&("สติ".to_string(), "สติ".to_string())), "{:?}", seen);
        assert_eq!(positions, (0..positions.len()).collect::<Vec<_>>());
        // Every token is the fold of the original text its offsets point to.
        for (token, original) in &seen {
            assert_eq!(&thai_fold(original, TH_SEG2_CONTENT_FOLD).text, token, "{:?}", seen);
        }
        assert_eq!(seen.iter().map(|t| t.1.as_str()).collect::<String>(), "กําหนด๑๒มีสติปฏิจฺจ");

        let mut tok = ThaiSeg2ExactTokenizer;
        let mut stream = tok.token_stream(text);
        let mut exact = Vec::new();
        while stream.advance() {
            let t = stream.token();
            exact.push((t.text.clone(), text[t.offset_from..t.offset_to].to_string()));
        }
        assert!(exact.contains(&("มีสติ".to_string(), "มีสติ".to_string())), "{:?}", exact);
        assert!(exact.contains(&("ปฏิจฺจ".to_string(), "ปฏิจฺจ".to_string())), "{:?}", exact);
    }

    #[test]
    fn test_trimmed_whitespace_chunks() {
        let s = " “ก ข”  (ค) , ";
        let chunks: Vec<&str> = trimmed_whitespace_chunks(s).into_iter().map(|(a, b)| &s[a..b]).collect();
        assert_eq!(chunks, vec!["ก", "ข", "ค"]);
    }
}
