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

use std::sync::LazyLock;

use nlpo3::tokenizer::newmm::NewmmTokenizer;
use nlpo3::tokenizer::tokenizer_trait::Tokenizer as _;
use tantivy::tokenizer::{Token, TokenStream, Tokenizer};

use crate::logger::warn;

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
