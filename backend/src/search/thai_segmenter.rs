//! Thai word segmentation for the Thai sutta analyzers (`th_seg1_*`).
//!
//! Thai is written without spaces between words, so `SimpleTokenizer` turns a
//! phrase into one long token. This tokenizer splits Thai text into words with
//! `nlpo3`'s newmm and the word lists in `thai_words/`, keeps the segments that
//! hold a letter or digit, and passes Latin and digit runs through as their own
//! segments.
//!
//! The word lists and the `nlpo3` version are part of the analyzer: an index
//! built with one list misses hits for a query segmented with another. A change
//! to either needs a new analyzer version (`th_seg2_*`); see
//! `thai_words/README.md` and docs/thai-tipitaka-bundle.md §8.

use std::collections::HashSet;
use std::sync::LazyLock;

use nlpo3::tokenizer::newmm::NewmmTokenizer;
use nlpo3::tokenizer::tokenizer_trait::Tokenizer as _;
use tantivy::tokenizer::{Token, TokenStream, Tokenizer};

use crate::logger::warn;
use crate::search::thai_fold::is_thai_combining_mark;

/// PyThaiNLP's `words_th.txt`, unchanged.
pub const UPSTREAM_WORDS_TH: &str = include_str!("thai_words/words_th.txt");

/// The names and Pāli terms the app adds to the upstream list.
pub const SIMSAPA_WORDS_TH: &str = include_str!("thai_words/simsapa_words_th.txt");

/// The words of both lists, without comments and blank lines.
fn seg1_word_list() -> Vec<String> {
    UPSTREAM_WORDS_TH
        .lines()
        .chain(SIMSAPA_WORDS_TH.lines())
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(str::to_string)
        .collect()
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
/// lists, in text order.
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
    /// Tokens that are never split.
    pub never_split: &'static [&'static str],
    /// Dictionary words that are never a part (a bound prefix such as `ประ`,
    /// so `ประการ` is not split into `ประ·การ`).
    pub never_part: &'static [&'static str],
    /// Dictionary words shorter than `min_part_chars` that may still be a
    /// part (`มี`, so `มีสติ` splits into `มี·สติ`).
    pub short_parts: &'static [&'static str],
}

impl SplitRule {
    /// Every dictionary word may be a part; nothing is exempt.
    pub const PLAIN: SplitRule = SplitRule { min_part_chars: 1, never_split: &[], never_part: &[], short_parts: &[] };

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
    if token.is_empty() || rule.never_split.contains(&token) {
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

/// The Tantivy tokenizer of the `th_seg1_*` analyzers.
#[derive(Clone, Default)]
pub struct ThaiSeg1Tokenizer;

pub struct ThaiTokenStream {
    tokens: Vec<Token>,
    /// The index of the current token plus one; 0 before the first `advance()`.
    next: usize,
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
            "words_th.txt changed: th_seg1 must keep its list, add th_seg2 for a new one"
        );
        assert_eq!(
            sha256_hex(SIMSAPA_WORDS_TH),
            "978885139d5f372af9f88f740cb1e48436805aaf451df8b0a1b90447aad56746",
            "simsapa_words_th.txt changed: th_seg1 must keep its list, add th_seg2 for a new one"
        );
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
        // The candidates S-1 measures.
        assert_eq!(parts("ธรรมดา", SplitRule::PLAIN), vec!["ธรรม", "ดา"]);
        let never = SplitRule { never_split: &["ธรรมดา", "อัตตา"], ..SplitRule::PLAIN };
        assert_eq!(parts("ธรรมดา", never), vec!["ธรรมดา"]);
        assert_eq!(parts("อัตตา", never), vec!["อัตตา"]);
        assert_eq!(parts("มีสติ", never), vec!["มี", "สติ"]);
        // มี is 2 chars: a 3-char minimum keeps มีสติ whole.
        let min3 = SplitRule { min_part_chars: 3, ..SplitRule::PLAIN };
        assert_eq!(parts("มีสติ", min3), vec!["มีสติ"]);
        assert_eq!(parts("ปรินิพพาน", min3), vec!["ปริ", "นิพพาน"]);
        // An allowed short part, and a word that is never a part.
        let lists = SplitRule { min_part_chars: 3, never_split: &[], never_part: &["ประ"], short_parts: &["มี"] };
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
}
