//! Custom Tantivy tokenizer filters and the analyzers of the indexes.
//!
//! - `NiggahitaNormalizer`: normalizes ṃ→ṁ, strips √
//! - `StemmerFilter`: applies a Snowball stemmer
//! - `register_tokenizers()`: registers every analyzer an index may name
//! - `analyzer_set_for_target()`: the analyzers a sutta index folder is built with
//!
//! The Thai analyzers (`th_seg2_*`, `pli_thai2_*` and the earlier versions) are
//! described in docs/thai-tipitaka-bundle.md §8.
//!
//! **Never change the analyzer behind a registered name.** An index records the
//! names in its schema, and a query is tokenized with whatever is registered
//! under them today. A changed analyzer gets a new name, and the old one stays
//! registered for the indexes built with it. See docs/thai-tipitaka-bundle.md §8.

use std::mem;

use tantivy::tokenizer::{
    AsciiFoldingFilter, LowerCaser, RemoveLongFilter, SimpleTokenizer, StopWordFilter, TextAnalyzer,
    Token, TokenFilter, TokenStream, Tokenizer,
};

use crate::snowball::{self, Algorithm, Stemmer};

use super::siam_rath_terms::{PaliThai2ContentTokenizer, PaliThai2ExactTokenizer};
use super::thai_segmenter::{ThaiSeg1Tokenizer, ThaiSeg2ContentTokenizer, ThaiSeg2ExactTokenizer};

// ---------------------------------------------------------------------------
// NiggahitaNormalizer
// ---------------------------------------------------------------------------

/// Normalizes niggahīta (ṃ U+1E43 → ṁ U+1E41) and strips root marker (√ U+221A).
#[derive(Clone)]
pub struct NiggahitaNormalizer;

impl TokenFilter for NiggahitaNormalizer {
    type Tokenizer<T: Tokenizer> = NiggahitaWrapper<T>;

    fn transform<T: Tokenizer>(self, tokenizer: T) -> Self::Tokenizer<T> {
        NiggahitaWrapper {
            inner: tokenizer,
            buffer: String::new(),
        }
    }
}

#[derive(Clone)]
pub struct NiggahitaWrapper<T> {
    inner: T,
    buffer: String,
}

impl<T: Tokenizer> Tokenizer for NiggahitaWrapper<T> {
    type TokenStream<'a> = NiggahitaStream<'a, T::TokenStream<'a>>;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
        self.buffer.clear();
        NiggahitaStream {
            tail: self.inner.token_stream(text),
            buffer: &mut self.buffer,
        }
    }
}

pub struct NiggahitaStream<'a, T> {
    tail: T,
    buffer: &'a mut String,
}

impl<T: TokenStream> NiggahitaStream<'_, T> {
    fn needs_normalization(text: &str) -> bool {
        // Ṃ = U+1E42
        // ṃ = U+1E43
        // √ = U+221A
        text.contains('ṃ') || text.contains('Ṃ') || text.contains('√')
    }

    fn normalize(src: &str, dst: &mut String) {
        dst.clear();
        for ch in src.chars() {
            match ch {
                'ṃ' => dst.push('ṁ'),
                'Ṃ' => dst.push('Ṁ'),
                '√' => {} // strip
                _ => dst.push(ch),
            }
        }
    }
}

impl<T: TokenStream> TokenStream for NiggahitaStream<'_, T> {
    fn advance(&mut self) -> bool {
        if !self.tail.advance() {
            return false;
        }
        if Self::needs_normalization(&self.tail.token().text) {
            Self::normalize(&self.tail.token().text, self.buffer);
            mem::swap(&mut self.tail.token_mut().text, self.buffer);
        }
        true
    }

    fn token(&self) -> &Token {
        self.tail.token()
    }

    fn token_mut(&mut self) -> &mut Token {
        self.tail.token_mut()
    }
}

// ---------------------------------------------------------------------------
// StemmerFilter
// ---------------------------------------------------------------------------

/// Applies a Snowball stemmer (for any language) to each token.
#[derive(Clone)]
pub struct StemmerFilter {
    algorithm: Algorithm,
}

impl StemmerFilter {
    pub fn new(algorithm: Algorithm) -> Self {
        Self { algorithm }
    }
}

impl TokenFilter for StemmerFilter {
    type Tokenizer<T: Tokenizer> = StemmerWrapper<T>;

    fn transform<T: Tokenizer>(self, tokenizer: T) -> Self::Tokenizer<T> {
        StemmerWrapper {
            inner: tokenizer,
            stemmer: Stemmer::create(self.algorithm),
            buffer: String::new(),
        }
    }
}

#[derive(Clone)]
pub struct StemmerWrapper<T> {
    inner: T,
    stemmer: Stemmer,
    buffer: String,
}

impl<T: Tokenizer> Tokenizer for StemmerWrapper<T> {
    type TokenStream<'a> = StemmerStream<'a, T::TokenStream<'a>>;

    fn token_stream<'a>(&'a mut self, text: &'a str) -> Self::TokenStream<'a> {
        self.buffer.clear();
        StemmerStream {
            tail: self.inner.token_stream(text),
            stemmer: &self.stemmer,
            buffer: &mut self.buffer,
        }
    }
}

pub struct StemmerStream<'a, T> {
    tail: T,
    stemmer: &'a Stemmer,
    buffer: &'a mut String,
}

impl<T: TokenStream> TokenStream for StemmerStream<'_, T> {
    fn advance(&mut self) -> bool {
        if !self.tail.advance() {
            return false;
        }
        let stemmed = self.stemmer.stem(&self.tail.token().text);
        self.buffer.clear();
        self.buffer.push_str(&stemmed);
        mem::swap(&mut self.tail.token_mut().text, self.buffer);
        true
    }

    fn token(&self) -> &Token {
        self.tail.token()
    }

    fn token_mut(&mut self) -> &mut Token {
        self.tail.token_mut()
    }
}

// ---------------------------------------------------------------------------
// Analyzer sets
// ---------------------------------------------------------------------------

/// The analyzers of a sutta index's three text fields: `content`,
/// `content_exact` and `title`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AnalyzerSet {
    pub stem: String,
    pub normalize: String,
    pub fold: String,
}

/// The Thai analyzers, version 1: the `nlpo3` newmm segmenter with the
/// `th_seg1` word lists, no fold, no stemmer. Indexes built with them keep
/// searching; new ones use `th_seg2_*`.
pub const TH_SEG1_STEM: &str = "th_seg1_stem";
pub const TH_SEG1_NORMALIZE: &str = "th_seg1_normalize";
pub const TH_SEG1_FOLD: &str = "th_seg1_fold";

/// The Siam Rath Pāli analyzers, version 1 (Thai script, space separated):
/// no Niggahita normalizer, ASCII folding or stemmer, which do nothing on Thai
/// script. Indexes built with them keep searching; new ones use `pli_thai2_*`.
pub const PLI_THAI1_STEM: &str = "pli_thai1_stem";
pub const PLI_THAI1_NORMALIZE: &str = "pli_thai1_normalize";

/// The Thai analyzers, version 2 (`thai_segmenter.rs`): the character fold
/// (`thai_fold()`), newmm with the `th_seg1` word lists, and in `content` and
/// `title` the compound parts (`th_seg2_split_rule()`) with phinthu removed.
/// `content_exact` keeps newmm's whole words, and a Thai-script Pāli chunk
/// whole with its phinthu.
pub const TH_SEG2_STEM: &str = "th_seg2_stem";
pub const TH_SEG2_NORMALIZE: &str = "th_seg2_normalize";
pub const TH_SEG2_FOLD: &str = "th_seg2_fold";

/// The Siam Rath Pāli analyzers, version 2 (`siam_rath_terms.rs`): `content`
/// is romanized, phinthu-insensitive and stemmed (`pali_thai_term()`), Roman
/// tokens dropped; `content_exact` is the folded token with its phinthu.
pub const PLI_THAI2_STEM: &str = "pli_thai2_stem";
pub const PLI_THAI2_NORMALIZE: &str = "pli_thai2_normalize";

/// `RemoveLongFilter` counts bytes, not characters. Thai script is 3 bytes a
/// character, so the limit of 50 used for Roman script would drop every Thai
/// token over 16 characters (`ปฏิจฺจสมุปฺปาทปจฺจยาการวิภงฺค` is 29 characters,
/// 87 bytes).
const THAI_SCRIPT_TOKEN_BYTE_LIMIT: usize = 150;

/// Thai punctuation that Unicode counts as letters: `ฯ`, `ๆ`, `๏`, `๚`, `๛`.
const THAI_PUNCTUATION_LETTERS: [&str; 5] = ["\u{0E2F}", "\u{0E46}", "\u{0E4F}", "\u{0E5A}", "\u{0E5B}"];

/// The analyzers a sutta index folder is built with (`build_sutta_schema()`).
///
/// - `th`, `th.thai_tipitaka`: `th_seg2_*`
/// - `pli.thai_tipitaka` (Siam Rath, Thai script): `pli_thai2_*`, titles
///   `simple_fold`
/// - every other folder: `{lang}_stem`, `{lang}_normalize`, `simple_fold`
///
/// The dictionary and library schemas use `analyzer_set_for_dict_or_library()`.
pub fn analyzer_set_for_target(language: &str, folder: &str) -> AnalyzerSet {
    let bundle = crate::sutta_bundles::parse_index_folder_name(folder).and_then(|(_, b)| b);
    match (language, bundle) {
        ("th", _) => AnalyzerSet {
            stem: TH_SEG2_STEM.to_string(),
            normalize: TH_SEG2_NORMALIZE.to_string(),
            fold: TH_SEG2_FOLD.to_string(),
        },
        ("pli", Some("thai_tipitaka")) => AnalyzerSet {
            stem: PLI_THAI2_STEM.to_string(),
            normalize: PLI_THAI2_NORMALIZE.to_string(),
            fold: "simple_fold".to_string(),
        },
        _ => AnalyzerSet {
            stem: format!("{language}_stem"),
            normalize: format!("{language}_normalize"),
            fold: "simple_fold".to_string(),
        },
    }
}

/// The analyzers of a dictionary or library index's `content` and
/// `content_exact` fields (`build_dict_schema()`, `build_library_schema()`):
/// `th_seg2_*` for `th`, `{lang}_stem` / `{lang}_normalize` otherwise. Their
/// other text fields stay `simple_fold`, so `fold` is always `simple_fold`.
pub fn analyzer_set_for_dict_or_library(language: &str) -> AnalyzerSet {
    match language {
        "th" => AnalyzerSet {
            stem: TH_SEG2_STEM.to_string(),
            normalize: TH_SEG2_NORMALIZE.to_string(),
            fold: "simple_fold".to_string(),
        },
        _ => AnalyzerSet {
            stem: format!("{language}_stem"),
            normalize: format!("{language}_normalize"),
            fold: "simple_fold".to_string(),
        },
    }
}

/// The character fold (`thai_fold()`) an analyzer applies before it
/// segments, or `None` for an analyzer without one. The query debug report
/// shows the folded query with it.
pub fn fold_options_for_analyzer(name: &str) -> Option<crate::search::thai_fold::FoldOptions> {
    use crate::search::siam_rath_terms::{SIAM_RATH_CONTENT_FOLD, SIAM_RATH_EXACT_FOLD};
    use crate::search::thai_segmenter::{TH_SEG2_CONTENT_FOLD, TH_SEG2_EXACT_FOLD};
    match name {
        TH_SEG2_STEM | TH_SEG2_FOLD => Some(TH_SEG2_CONTENT_FOLD),
        TH_SEG2_NORMALIZE => Some(TH_SEG2_EXACT_FOLD),
        PLI_THAI2_STEM => Some(SIAM_RATH_CONTENT_FOLD),
        PLI_THAI2_NORMALIZE => Some(SIAM_RATH_EXACT_FOLD),
        _ => None,
    }
}

// ---------------------------------------------------------------------------
// Registration
// ---------------------------------------------------------------------------

/// Register the versioned analyzers, which do not depend on the index's
/// language. Registered on every index: cheap, since the Thai dictionary is
/// built on first use only.
fn register_versioned_analyzers(index: &tantivy::Index) {
    let th_seg1 = || {
        TextAnalyzer::builder(ThaiSeg1Tokenizer)
            .filter(RemoveLongFilter::limit(THAI_SCRIPT_TOKEN_BYTE_LIMIT))
            .filter(LowerCaser)
            .build()
    };
    index.tokenizers().register(TH_SEG1_STEM, th_seg1());
    index.tokenizers().register(TH_SEG1_NORMALIZE, th_seg1());
    index.tokenizers().register(
        TH_SEG1_FOLD,
        TextAnalyzer::builder(ThaiSeg1Tokenizer)
            .filter(LowerCaser)
            .filter(AsciiFoldingFilter)
            .build(),
    );

    // `SimpleTokenizer` keeps `ฯ` and `ๆ` as tokens (Unicode counts them as
    // letters); `ฯ` ends every Siam Rath sentence.
    let pli_thai1 = || {
        TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(THAI_SCRIPT_TOKEN_BYTE_LIMIT))
            .filter(LowerCaser)
            .filter(StopWordFilter::remove(THAI_PUNCTUATION_LETTERS.iter().map(|s| s.to_string())))
            .build()
    };
    index.tokenizers().register(PLI_THAI1_STEM, pli_thai1());
    index.tokenizers().register(PLI_THAI1_NORMALIZE, pli_thai1());

    // `RemoveLongFilter` runs after the compound split, so it drops only a
    // part or a whole Pāli chunk over the limit, never a whole compound.
    index.tokenizers().register(
        TH_SEG2_STEM,
        TextAnalyzer::builder(ThaiSeg2ContentTokenizer)
            .filter(RemoveLongFilter::limit(THAI_SCRIPT_TOKEN_BYTE_LIMIT))
            .filter(LowerCaser)
            .build(),
    );
    index.tokenizers().register(
        TH_SEG2_NORMALIZE,
        TextAnalyzer::builder(ThaiSeg2ExactTokenizer)
            .filter(RemoveLongFilter::limit(THAI_SCRIPT_TOKEN_BYTE_LIMIT))
            .filter(LowerCaser)
            .build(),
    );
    index.tokenizers().register(
        TH_SEG2_FOLD,
        TextAnalyzer::builder(ThaiSeg2ContentTokenizer)
            .filter(LowerCaser)
            .filter(AsciiFoldingFilter)
            .build(),
    );
    index.tokenizers().register(
        PLI_THAI2_STEM,
        TextAnalyzer::builder(PaliThai2ContentTokenizer)
            .filter(RemoveLongFilter::limit(THAI_SCRIPT_TOKEN_BYTE_LIMIT))
            .build(),
    );
    index.tokenizers().register(
        PLI_THAI2_NORMALIZE,
        TextAnalyzer::builder(PaliThai2ExactTokenizer)
            .filter(RemoveLongFilter::limit(THAI_SCRIPT_TOKEN_BYTE_LIMIT))
            .build(),
    );
}

/// Register custom tokenizers with a Tantivy index for the given language
/// (the language, never an index folder name such as `th.thai_tipitaka`).
///
/// Registers:
/// - `{lang}_stem`: full stemming pipeline
/// - `simple_fold`: lowercase + ASCII folding (no stemming)
/// - `{lang}_normalize`: normalization without stemming
/// - the versioned analyzers (`th_seg1_*`, `pli_thai1_*`, `th_seg2_*`,
///   `pli_thai2_*`)
///
/// `{lang}_*` stays registered for every language, `th` included: an index
/// built before the versioned names, or a dictionary or library index a user
/// built for `th`, names `th_stem` / `th_normalize`.
pub fn register_tokenizers(index: &tantivy::Index, lang: &str) {
    register_versioned_analyzers(index);

    let algorithm = snowball::lang_to_algorithm(lang);

    let lang_stem = TextAnalyzer::builder(SimpleTokenizer::default())
        .filter(RemoveLongFilter::limit(50))
        .filter(LowerCaser)
        .filter(NiggahitaNormalizer)
        .filter(AsciiFoldingFilter)
        .filter(StemmerFilter::new(algorithm))
        .build();

    index
        .tokenizers()
        .register(&format!("{lang}_stem"), lang_stem);

    let simple_fold = TextAnalyzer::builder(SimpleTokenizer::default())
        .filter(LowerCaser)
        .filter(AsciiFoldingFilter)
        .build();

    index.tokenizers().register("simple_fold", simple_fold);

    let lang_normalize = TextAnalyzer::builder(SimpleTokenizer::default())
        .filter(RemoveLongFilter::limit(50))
        .filter(LowerCaser)
        .filter(NiggahitaNormalizer)
        .filter(AsciiFoldingFilter)
        .build();

    index
        .tokenizers()
        .register(&format!("{lang}_normalize"), lang_normalize);
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use tantivy::tokenizer::Token;

    /// Helper: run text through a tokenizer and collect resulting tokens.
    fn tokenize(analyzer: &mut TextAnalyzer, text: &str) -> Vec<Token> {
        let mut tokens = Vec::new();
        let mut stream = analyzer.token_stream(text);
        while let Some(tok) = stream.next() {
            tokens.push(tok.clone());
        }
        tokens
    }

    fn pali_stem_analyzer() -> TextAnalyzer {
        let algorithm = snowball::lang_to_algorithm("pli");

        TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(RemoveLongFilter::limit(50))
            .filter(LowerCaser)
            .filter(NiggahitaNormalizer)
            .filter(AsciiFoldingFilter)
            .filter(StemmerFilter::new(algorithm))
            .build()
    }

    fn simple_fold_analyzer() -> TextAnalyzer {
        TextAnalyzer::builder(SimpleTokenizer::default())
            .filter(LowerCaser)
            .filter(AsciiFoldingFilter)
            .build()
    }

    #[test]
    fn test_pali_stem_basic() {
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "viññāṇānaṁ");
        assert_eq!(tokens.len(), 1);
        // stemmed and folded to ascii
        assert_eq!(tokens[0].text, "vinnana");
    }

    #[test]
    fn test_pali_stem_multiple_words() {
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "bhikkhūnaṁ dhammo");
        assert_eq!(tokens.len(), 2);
        assert_eq!(tokens[0].text, "bhikkhu");
        assert_eq!(tokens[1].text, "dhamma");
    }

    #[test]
    fn test_niggahita_normalization() {
        let mut a = pali_stem_analyzer();
        // ṃ should produce the same result as ṁ
        let tokens_m_dot_below = tokenize(&mut a, "dhammaṃ");
        let tokens_m_dot_above = tokenize(&mut a, "dhammaṁ");
        assert_eq!(tokens_m_dot_below[0].text, tokens_m_dot_above[0].text);
    }

    #[test]
    fn test_root_marker_stripped() {
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "√gam");
        assert_eq!(tokens.len(), 1);
        // √ stripped, "gam" is 3 chars, too short for stemming, passes through
        assert_eq!(tokens[0].text, "gam");
    }

    #[test]
    fn test_ascii_folding() {
        let mut a = pali_stem_analyzer();
        // After stemming "dhammā" → "dhamma", folding is a no-op since dhamma is ASCII.
        // But let's test a word where the stem retains diacritics: "vijjā" stays "vijja" after fold.
        let tokens = tokenize(&mut a, "vijjā");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].text, "vijja");
    }

    #[test]
    fn test_short_words_unchanged() {
        let mut a = pali_stem_analyzer();
        for word in &["ca", "na", "hi", "pi", "so", "te"] {
            let tokens = tokenize(&mut a, word);
            assert_eq!(tokens.len(), 1, "expected 1 token for '{word}'");
            assert_eq!(tokens[0].text, *word, "short word '{word}' should pass through unchanged");
        }
    }

    #[test]
    fn test_simple_fold_no_stemming() {
        let mut a = simple_fold_analyzer();
        // simple_fold should lowercase and fold but NOT stem
        let tokens = tokenize(&mut a, "Dhammaṁ");
        assert_eq!(tokens.len(), 1);
        // lowercased + folded: diacritics removed but no stemming
        assert_eq!(tokens[0].text, "dhammam");
    }

    #[test]
    fn test_offsets_preserved() {
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "dhammo bhikkhūnaṁ");
        assert_eq!(tokens[0].offset_from, 0);
        assert_eq!(tokens[0].offset_to, 6); // "dhammo" = 6 bytes
        assert_eq!(tokens[1].offset_from, 7);
        // "bhikkhūnaṁ" = 7 ASCII + ū(2 bytes) + na + ṁ(2 bytes) = 13 bytes
        assert_eq!(tokens[1].offset_to, 7 + 13);
    }

    #[test]
    fn test_ascii_input_matches_diacritical() {
        let mut a = pali_stem_analyzer();
        let ascii_tokens = tokenize(&mut a, "vinnanam");
        let diacritical_tokens = tokenize(&mut a, "viññāṇaṁ");
        assert_eq!(ascii_tokens[0].text, diacritical_tokens[0].text,
            "ASCII 'vinnanam' and diacritical 'viññāṇaṁ' should produce the same stem");
    }

    #[test]
    fn test_ascii_stem_anabhijanam() {
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "anabhijanam");
        assert_eq!(tokens.len(), 1);
        // anam suffix (a-stem gen pl) is longest match, same as ānaṁ in original
        assert_eq!(tokens[0].text, "anabhija");
    }

    #[test]
    fn test_ascii_stem_bhikkhunam() {
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "bhikkhunam");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].text, "bhikkhu");
    }

    #[test]
    fn test_ascii_stem_sattanam() {
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "sattanam");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].text, "satta");
    }

    #[test]
    fn test_ascii_stem_nibbanam() {
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "nibbanam");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].text, "nibbana");
    }

    #[test]
    fn test_ascii_stem_dhammo() {
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "dhammo");
        assert_eq!(tokens.len(), 1);
        assert_eq!(tokens[0].text, "dhamma");
    }

    // Suffix collision tests: verify correct behavior for merged suffixes
    #[test]
    fn test_collision_ayo_uses_a_stem() {
        // 'ayo' suffix collision: i-stem (<-'i') vs a-stem (<-'a')
        // Resolved to a-stem. E.g. "kannayo" (kaññāyo, fem nom pl of kaññā)
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "kannayo");
        assert_eq!(tokens[0].text, "kanna");
    }

    #[test]
    fn test_collision_inam_merged() {
        // 'inam' from both {ii}na{.m} and ina{.m}, both (<- 'i')
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "agginam");
        assert_eq!(tokens[0].text, "aggi");
    }

    #[test]
    fn test_collision_usu_merged() {
        // 'usu' from both {uu}su and usu, both (<- 'u')
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "bhikkhusu");
        assert_eq!(tokens[0].text, "bhikkhu");
    }

    #[test]
    fn test_identity_noop_prevents_verb_match() {
        // 'a' <- 'a' is a no-op but prevents verb_suffix from firing
        // "dhamma" should stay "dhamma", not be incorrectly verb-stemmed
        let mut a = pali_stem_analyzer();
        let tokens = tokenize(&mut a, "dhamma");
        assert_eq!(tokens[0].text, "dhamma");
    }

    fn registered(name: &str) -> TextAnalyzer {
        let index = tantivy::Index::create_in_ram(crate::search::schema::build_sutta_schema("pli"));
        register_tokenizers(&index, "pli");
        index.tokenizers().get(name).unwrap_or_else(|| panic!("{name} not registered"))
    }

    fn texts(analyzer: &mut TextAnalyzer, text: &str) -> Vec<String> {
        tokenize(analyzer, text).into_iter().map(|t| t.text).collect()
    }

    #[test]
    fn test_analyzer_set_for_target() {
        let th = analyzer_set_for_target("th", "th");
        assert_eq!((th.stem.as_str(), th.normalize.as_str(), th.fold.as_str()), (TH_SEG2_STEM, TH_SEG2_NORMALIZE, TH_SEG2_FOLD));
        assert_eq!(analyzer_set_for_target("th", "th.thai_tipitaka"), th);
        let siam = analyzer_set_for_target("pli", "pli.thai_tipitaka");
        assert_eq!((siam.stem.as_str(), siam.normalize.as_str(), siam.fold.as_str()), (PLI_THAI2_STEM, PLI_THAI2_NORMALIZE, "simple_fold"));
        let pli = analyzer_set_for_target("pli", "pli");
        assert_eq!((pli.stem.as_str(), pli.normalize.as_str(), pli.fold.as_str()), ("pli_stem", "pli_normalize", "simple_fold"));
        assert_eq!(analyzer_set_for_target("en", "en").stem, "en_stem");
    }

    #[test]
    fn test_analyzer_set_for_dict_or_library() {
        let th = analyzer_set_for_dict_or_library("th");
        assert_eq!((th.stem.as_str(), th.normalize.as_str(), th.fold.as_str()), (TH_SEG2_STEM, TH_SEG2_NORMALIZE, "simple_fold"));
        let en = analyzer_set_for_dict_or_library("en");
        assert_eq!((en.stem.as_str(), en.normalize.as_str(), en.fold.as_str()), ("en_stem", "en_normalize", "simple_fold"));
        assert_eq!(analyzer_set_for_dict_or_library("pli").stem, "pli_stem");
    }

    #[test]
    fn test_every_index_registers_the_versioned_and_legacy_names() {
        let index = tantivy::Index::create_in_ram(crate::search::schema::build_sutta_schema("en"));
        register_tokenizers(&index, "th");
        for name in [
            TH_SEG2_STEM,
            TH_SEG2_NORMALIZE,
            TH_SEG2_FOLD,
            PLI_THAI2_STEM,
            PLI_THAI2_NORMALIZE,
            TH_SEG1_STEM,
            TH_SEG1_NORMALIZE,
            TH_SEG1_FOLD,
            PLI_THAI1_STEM,
            PLI_THAI1_NORMALIZE,
            "th_stem",
            "th_normalize",
            "simple_fold",
        ] {
            assert!(index.tokenizers().get(name).is_some(), "{name} not registered");
        }
    }

    #[test]
    fn test_th_seg1_segments_thai_and_lowercases_latin() {
        let mut a = registered(TH_SEG1_STEM);
        assert_eq!(texts(&mut a, "ภิกษุทั้งหลาย"), vec!["ภิกษุ", "ทั้งหลาย"]);
        let tokens = texts(&mut a, "มูลปริยายสูตร Sutta");
        assert!(tokens.contains(&"sutta".to_string()), "{:?}", tokens);
        // No stemmer: the normalize analyzer gives the same tokens.
        let mut n = registered(TH_SEG1_NORMALIZE);
        assert_eq!(texts(&mut n, "ภิกษุทั้งหลาย"), texts(&mut a, "ภิกษุทั้งหลาย"));
    }

    #[test]
    fn test_th_seg1_keeps_thai_tokens_over_16_characters() {
        // 20 characters, 60 bytes: over the limit of 50 bytes of `th_stem`.
        let word = "เนวสัญญานาสัญญายตนะ";
        assert!(word.len() > 50);
        let mut a = registered(TH_SEG1_STEM);
        assert_eq!(texts(&mut a, word), vec![word]);
    }

    #[test]
    fn test_pli_thai1_keeps_phinthu_and_niggahita_and_long_compounds() {
        let mut a = registered(PLI_THAI1_STEM);
        assert_eq!(texts(&mut a, "เอวมฺเม สุตํ ฯ ปุนปฺปุนํ ๆ"), vec!["เอวมฺเม", "สุตํ", "ปุนปฺปุนํ"]);
        // 29 characters, 87 bytes.
        let compound = "ปฏิจฺจสมุปฺปาทปจฺจยาการวิภงฺค";
        assert_eq!(compound.chars().count(), 29);
        assert_eq!(texts(&mut a, compound), vec![compound]);
        // `pli_stem` drops it: its byte limit is sized for Roman script.
        let mut legacy = registered("pli_stem");
        assert!(texts(&mut legacy, compound).is_empty());
    }

    #[test]
    fn test_th_seg2_finds_compound_parts_and_folded_variants() {
        let mut stem = registered(TH_SEG2_STEM);
        let mut exact = registered(TH_SEG2_NORMALIZE);
        // A compound part: in content, not in content_exact.
        assert_eq!(texts(&mut stem, "มีสติ"), vec!["มี", "สติ"]);
        assert_eq!(texts(&mut exact, "มีสติ"), vec!["มีสติ"]);
        assert!(texts(&mut stem, "ภิกษุมีสติ").contains(&"สติ".to_string()));
        assert!(!texts(&mut exact, "ภิกษุมีสติ").contains(&"สติ".to_string()));
        // Folded variants give the query's tokens, in both fields.
        for a in [&mut stem, &mut exact] {
            assert_eq!(texts(a, "กําหนดรู้"), texts(a, "กำหนดรู้"));
            assert_eq!(texts(a, "อริยสัจ ๔"), texts(a, "อริยสัจ 4"));
            assert_eq!(texts(a, "ป\u{F700}ม"), texts(a, "ปฐม"));
        }
        // Phinthu: removed in content, kept in content_exact.
        assert_eq!(texts(&mut stem, "ปฏิจจสมุปปาท"), texts(&mut stem, "ปฏิจฺจสมุปฺปาท"));
        assert_eq!(texts(&mut exact, "ปฏิจฺจสมุปฺปาท"), vec!["ปฏิจฺจสมุปฺปาท"]);
        // Latin is lowercased; the title analyzer folds it too.
        assert!(texts(&mut stem, "Sutta").contains(&"sutta".to_string()));
        let mut fold = registered(TH_SEG2_FOLD);
        assert_eq!(texts(&mut fold, "Sutta"), vec!["sutta"]);
        assert_eq!(texts(&mut fold, "มีสติ"), vec!["มี", "สติ"]);
    }

    #[test]
    fn test_pli_thai2_stems_and_drops_roman_tokens() {
        let mut stem = registered(PLI_THAI2_STEM);
        assert!(texts(&mut stem, "paticcasamuppada").is_empty());
        assert!(texts(&mut stem, "paṭiccasamuppāda").is_empty());
        let base = texts(&mut stem, "ปฏิจฺจสมุปฺปาท");
        assert_eq!(base, vec!["paticcasamuppada"]);
        assert_eq!(texts(&mut stem, "ปฏิจฺจสมุปฺปาโท"), base);
        assert_eq!(texts(&mut stem, "ปฏิจจสมุปปาท"), base);
        assert_eq!(texts(&mut stem, "ภิกฺขเว dhamma"), texts(&mut stem, "ภิกฺขเว"));
        assert_eq!(texts(&mut stem, "๔"), texts(&mut stem, "4"));
        let mut exact = registered(PLI_THAI2_NORMALIZE);
        assert_eq!(texts(&mut exact, "เอวํ เม สุตํ ฯ"), vec!["เอวํ", "เม", "สุตํ"]);
        assert!(texts(&mut exact, "dhamma").is_empty());
    }
}
