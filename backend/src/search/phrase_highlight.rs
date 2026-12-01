//! Highlight ranges for a fulltext query, by whole patterns.
//!
//! A query word that the `content` analyzer cuts into several tokens
//! (`ได้สดับ` → `ได้`·`สดับ`), and a quoted phrase (`"evaṁ me sutaṁ"`), are
//! searched as a phrase. Highlighting must follow the same rule: a highlight
//! is one occurrence of a whole pattern, never a lone part of it. See
//! docs/search-snippet-highlight-pipeline.md §5.
//!
//! The patterns are built from the query text the way Tantivy's query parser
//! reads it (Tantivy does not expose a phrase query's term positions), then
//! checked against the terms of the parsed query, so a part the lenient parser
//! dropped is never highlighted.

use std::collections::{HashMap, HashSet};
use std::ops::Range;

use tantivy::query::Query;
use tantivy::tokenizer::TextAnalyzer;
use tantivy::Index;

use super::searcher::field_tokenizer_name;

/// One pattern: its tokens (as the `content` analyzer gives them) with their
/// positions relative to the first token. A token the analyzer removed (a stop
/// word, a too-long token) leaves a hole in the positions, as it does in the
/// indexed text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pattern {
    pub tokens: Vec<(usize, String)>,
}

/// The patterns of one query for one index folder, and that folder's
/// `content` analyzer.
#[derive(Clone)]
pub struct QueryPatterns {
    pub patterns: Vec<Pattern>,
    /// No pattern survived the check against the parsed query: the patterns
    /// are the query's single tokens, and the normal snippet keeps Tantivy's
    /// own per-term highlights.
    pub fallback: bool,
    analyzer: Option<TextAnalyzer>,
}

impl QueryPatterns {
    /// Byte ranges in `text` of every occurrence of every pattern, in
    /// document order (sorted by start, then end). Occurrences may overlap.
    pub fn ranges(&self, text: &str) -> Vec<Range<usize>> {
        match &self.analyzer {
            Some(a) => pattern_ranges_with(a, text, &self.patterns),
            None => Vec::new(),
        }
    }

    /// True when there is nothing to highlight with.
    pub fn is_empty(&self) -> bool {
        self.patterns.is_empty() || self.analyzer.is_none()
    }
}

/// A query word or quoted span as the query parser sees it.
#[derive(Debug, PartialEq, Eq)]
struct QueryPart {
    /// A word, or a quoted span without slop, which is one pattern even when
    /// it holds spaces.
    text: String,
    excluded: bool,
}

/// Split a (normalized) query into its words and quoted spans, at whitespace
/// outside `"…"`. Excluded parts (`-word`, `-"a b"`) are marked. `+`, `(`,
/// `)`, a `field:` prefix and a trailing `^n` / `~n` are stripped. A quoted
/// span with slop (`"a b"~2`) and an unclosed quote are read as plain words.
fn split_query(query_text: &str) -> Vec<QueryPart> {
    let mut parts: Vec<QueryPart> = Vec::new();
    let chars: Vec<char> = query_text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_whitespace() {
            i += 1;
            continue;
        }
        // Leading operators of a part.
        let mut excluded = false;
        while i < chars.len() && matches!(chars[i], '+' | '-' | '(' | ')') {
            if chars[i] == '-' {
                excluded = true;
            }
            i += 1;
        }
        if i >= chars.len() {
            break;
        }
        if chars[i].is_whitespace() {
            // A lone operator: nothing to highlight.
            continue;
        }

        if chars[i] == '"' {
            let close = chars[i + 1..].iter().position(|&c| c == '"').map(|p| i + 1 + p);
            match close {
                Some(close) => {
                    let inner: String = chars[i + 1..close].iter().collect();
                    let mut j = close + 1;
                    let mut has_slop = false;
                    // A trailing `~n` (slop) or `^n` (boost), then whatever
                    // runs up to the next whitespace.
                    while j < chars.len() && !chars[j].is_whitespace() {
                        if chars[j] == '~' {
                            let digits: String = chars[j + 1..]
                                .iter()
                                .take_while(|c| c.is_ascii_digit())
                                .collect();
                            if digits.parse::<u32>().map(|n| n > 0).unwrap_or(false) {
                                has_slop = true;
                            }
                        }
                        j += 1;
                    }
                    if has_slop {
                        for w in inner.split_whitespace() {
                            if let Some(t) = clean_word(w) {
                                parts.push(QueryPart { text: t, excluded });
                            }
                        }
                    } else if !inner.trim().is_empty() {
                        parts.push(QueryPart { text: inner.trim().to_string(), excluded });
                    }
                    i = j;
                }
                None => {
                    // Unclosed quote: the rest is read word by word.
                    i += 1;
                }
            }
            continue;
        }

        let start = i;
        while i < chars.len() && !chars[i].is_whitespace() && chars[i] != '"' {
            i += 1;
        }
        let word: String = chars[start..i].iter().collect();
        if let Some(t) = clean_word(&word) {
            parts.push(QueryPart { text: t, excluded });
        }
    }
    parts
}

/// A bare word without its query syntax: a `field:` prefix, brackets, and a
/// trailing `^n` or `~n`.
fn clean_word(word: &str) -> Option<String> {
    let mut w = word.trim_matches(|c| matches!(c, '+' | '(' | ')'));
    // `field:word`: a field name is ASCII letters, digits and `_`.
    if let Some(p) = w.find(':') {
        let field = &w[..p];
        if !field.is_empty() && field.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            w = &w[p + 1..];
        }
    }
    // A trailing boost or fuzzy distance.
    if let Some(p) = w.rfind(['^', '~']) {
        let tail = &w[p + 1..];
        if tail.chars().all(|c| c.is_ascii_digit() || c == '.') {
            w = &w[..p];
        }
    }
    let w = w.trim_matches(|c| matches!(c, '+' | '(' | ')'));
    if w.is_empty() { None } else { Some(w.to_string()) }
}

/// The tokens of `text` with their positions relative to the first token.
fn pattern_of(analyzer: &mut TextAnalyzer, text: &str) -> Option<Pattern> {
    let mut tokens: Vec<(usize, String)> = Vec::new();
    let mut first: Option<usize> = None;
    let mut stream = analyzer.token_stream(text);
    while stream.advance() {
        let t = stream.token();
        let base = *first.get_or_insert(t.position);
        tokens.push((t.position.saturating_sub(base), t.text.clone()));
    }
    if tokens.is_empty() { None } else { Some(Pattern { tokens }) }
}

/// The highlight patterns of a query for one index folder.
///
/// `query_text` is the query as searched (after
/// `normalize_fulltext_query()`); `parsed` is the `content` field's parsed
/// query (from `parse_lenient()`). A pattern any of whose tokens is not among
/// the parsed query's terms is dropped. When none survives, the patterns are
/// the single tokens of the whole query and `fallback` is set.
pub fn query_patterns(index: &Index, query_text: &str, parsed: &dyn Query) -> QueryPatterns {
    let analyzer = field_tokenizer_name(index, "content").and_then(|name| index.tokenizers().get(&name));
    let Some(mut analyzer) = analyzer else {
        return QueryPatterns { patterns: Vec::new(), fallback: true, analyzer: None };
    };

    let mut terms: HashSet<String> = HashSet::new();
    parsed.query_terms(&mut |term, _| {
        if let Some(s) = term.value().as_str() {
            terms.insert(s.to_string());
        }
    });

    let mut patterns: Vec<Pattern> = Vec::new();
    for part in split_query(query_text) {
        if part.excluded {
            continue;
        }
        let Some(p) = pattern_of(&mut analyzer, &part.text) else {
            continue;
        };
        if !p.tokens.iter().all(|(_, t)| terms.contains(t)) {
            continue;
        }
        if !patterns.contains(&p) {
            patterns.push(p);
        }
    }

    if !patterns.is_empty() {
        return QueryPatterns { patterns, fallback: false, analyzer: Some(analyzer) };
    }

    // Fallback: every token of the query on its own.
    let mut singles: Vec<Pattern> = Vec::new();
    let mut stream = analyzer.token_stream(query_text);
    while stream.advance() {
        let p = Pattern { tokens: vec![(0, stream.token().text.clone())] };
        if !singles.contains(&p) {
            singles.push(p);
        }
    }
    drop(stream);
    QueryPatterns { patterns: singles, fallback: true, analyzer: Some(analyzer) }
}

/// Byte ranges in `text` of every occurrence of every pattern, tokenizing
/// `text` with the index's `content` analyzer. In document order.
pub fn pattern_ranges(index: &Index, text: &str, patterns: &[Pattern]) -> Vec<Range<usize>> {
    match field_tokenizer_name(index, "content").and_then(|name| index.tokenizers().get(&name)) {
        Some(a) => pattern_ranges_with(&a, text, patterns),
        None => Vec::new(),
    }
}

fn pattern_ranges_with(analyzer: &TextAnalyzer, text: &str, patterns: &[Pattern]) -> Vec<Range<usize>> {
    if patterns.is_empty() || text.is_empty() {
        return Vec::new();
    }
    let mut analyzer = analyzer.clone();

    // The text's tokens, and the token at each position.
    let mut tokens: Vec<(String, usize, usize)> = Vec::new();
    let mut at_position: HashMap<usize, usize> = HashMap::new();
    let mut positions: Vec<usize> = Vec::new();
    {
        let mut stream = analyzer.token_stream(text);
        while stream.advance() {
            let t = stream.token();
            at_position.insert(t.position, tokens.len());
            positions.push(t.position);
            tokens.push((t.text.clone(), t.offset_from, t.offset_to));
        }
    }

    // Patterns by their first token.
    let mut by_first: HashMap<&str, Vec<&Pattern>> = HashMap::new();
    for p in patterns {
        if let Some((_, first)) = p.tokens.first() {
            by_first.entry(first.as_str()).or_default().push(p);
        }
    }

    let mut ranges: Vec<Range<usize>> = Vec::new();
    for (i, (text_tok, from, _)) in tokens.iter().enumerate() {
        let Some(candidates) = by_first.get(text_tok.as_str()) else {
            continue;
        };
        let base = positions[i];
        for p in candidates {
            let mut end = tokens[i].2;
            let mut ok = true;
            for (rel, tok) in p.tokens.iter().skip(1) {
                match at_position.get(&(base + rel)) {
                    Some(&j) if tokens[j].0 == *tok => end = end.max(tokens[j].2),
                    _ => {
                        ok = false;
                        break;
                    }
                }
            }
            if ok && *from < end && text.is_char_boundary(*from) && text.is_char_boundary(end) {
                ranges.push(*from..end);
            }
        }
    }
    ranges.sort_by(|a, b| a.start.cmp(&b.start).then(a.end.cmp(&b.end)));
    ranges.dedup();
    ranges
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::search::schema::build_sutta_schema;
    use crate::search::tokenizer::register_tokenizers;
    use tantivy::query::QueryParser;

    fn ram_index(lang: &str) -> Index {
        let index = Index::create_in_ram(build_sutta_schema(lang));
        register_tokenizers(&index, lang);
        index
    }

    fn patterns_for(index: &Index, query: &str) -> QueryPatterns {
        let field = index.schema().get_field("content").unwrap();
        let parser = QueryParser::for_index(index, vec![field]);
        let parsed: Box<dyn Query> = match parser.parse_query(query) {
            Ok(q) => q,
            Err(_) => parser.parse_query_lenient(query).0,
        };
        query_patterns(index, query, parsed.as_ref())
    }

    fn token_texts(p: &Pattern) -> Vec<&str> {
        p.tokens.iter().map(|(_, t)| t.as_str()).collect()
    }

    #[test]
    fn test_split_query() {
        let parts = split_query(r#"+dhamma -sati "evaṁ me sutaṁ" title:bhikkhu x^2 (y "a b"~2 "open"#);
        let texts: Vec<(&str, bool)> = parts.iter().map(|p| (p.text.as_str(), p.excluded)).collect();
        assert_eq!(
            texts,
            vec![
                ("dhamma", false),
                ("sati", true),
                ("evaṁ me sutaṁ", false),
                ("bhikkhu", false),
                ("x", false),
                ("y", false),
                ("a", false),
                ("b", false),
                ("open", false),
            ]
        );
    }

    #[test]
    fn test_query_patterns_thai_word_is_one_pattern() {
        let index = ram_index("th");
        let qp = patterns_for(&index, "ได้สดับ");
        assert!(!qp.fallback);
        assert_eq!(qp.patterns.len(), 1);
        assert_eq!(token_texts(&qp.patterns[0]), vec!["ได้", "สดับ"]);
        assert_eq!(qp.patterns[0].tokens[1].0, 1);
    }

    #[test]
    fn test_query_patterns_quoted_phrase() {
        let index = ram_index("pli");
        let qp = patterns_for(&index, r#""evaṁ me sutaṁ""#);
        assert!(!qp.fallback);
        assert_eq!(qp.patterns.len(), 1);
        assert_eq!(qp.patterns[0].tokens.len(), 3);
    }

    #[test]
    fn test_query_patterns_words_and_operators() {
        let index = ram_index("pli");

        let qp = patterns_for(&index, "dhamma sati");
        assert_eq!(qp.patterns.len(), 2);
        assert!(qp.patterns.iter().all(|p| p.tokens.len() == 1));

        let qp = patterns_for(&index, "+dhamma -sati");
        assert_eq!(qp.patterns.len(), 1);
        assert_eq!(token_texts(&qp.patterns[0]), vec!["dhamma"]);

        let qp = patterns_for(&index, "(dhamma");
        assert!(!qp.fallback);
        assert_eq!(token_texts(&qp.patterns[0]), vec!["dhamma"]);

        let qp = patterns_for(&index, "dhamma^2");
        assert!(!qp.fallback);
        assert_eq!(token_texts(&qp.patterns[0]), vec!["dhamma"]);

        let qp = patterns_for(&index, r#""evaṁ me sutaṁ"~2"#);
        assert!(!qp.fallback);
        assert_eq!(qp.patterns.len(), 3);
        assert!(qp.patterns.iter().all(|p| p.tokens.len() == 1));
    }

    #[test]
    fn test_query_patterns_drops_a_pattern_the_parser_dropped() {
        let index = ram_index("pli");
        // `sn12:2` names a field that does not exist: the lenient parser drops
        // it, so `2` is not a term and is never highlighted.
        let qp = patterns_for(&index, "dhamma sn12:2");
        assert!(!qp.fallback);
        assert_eq!(qp.patterns.len(), 1);
        assert_eq!(token_texts(&qp.patterns[0]), vec!["dhamma"]);
    }

    #[test]
    fn test_query_patterns_falls_back_to_single_tokens() {
        let index = ram_index("pli");
        // A parsed query with none of the patterns' terms: the query's
        // single tokens are used and Tantivy's own highlights are kept.
        let empty = tantivy::query::EmptyQuery;
        let qp = query_patterns(&index, "dhamma sati", &empty);
        assert!(qp.fallback);
        assert_eq!(qp.patterns.len(), 2);
    }

    #[test]
    fn test_pattern_ranges_phrase_only() {
        let index = ram_index("th");
        let qp = patterns_for(&index, "ได้สดับ");
        let text = "ข้าพเจ้าได้สดับมาแล้ว ได้ ไป สดับ";
        let ranges = qp.ranges(text);
        assert_eq!(ranges.len(), 1, "{ranges:?}");
        assert_eq!(&text[ranges[0].clone()], "ได้สดับ");
    }

    #[test]
    fn test_pattern_ranges_with_a_hole() {
        // `ฯ` is removed by the `pli_thai1_stem` stop-word filter and leaves a
        // hole at its position, in the query and in the text alike.
        let index = Index::create_in_ram(crate::search::schema::build_sutta_schema_for_target("pli", "pli.thai_tipitaka"));
        register_tokenizers(&index, "pli");
        let name = field_tokenizer_name(&index, "content").unwrap();
        assert!(name.starts_with("pli_thai"), "{name}");
        let qp = patterns_for(&index, r#""ภิกฺขเว ฯ เอวํ""#);
        assert_eq!(qp.patterns.len(), 1, "{:?}", qp.patterns);
        assert_eq!(qp.patterns[0].tokens.len(), 2);
        assert_eq!(qp.patterns[0].tokens[1].0, 2);

        let text = "ภิกฺขเว ฯ เอวํ ภิกฺขเว เอวํ";
        let ranges = qp.ranges(text);
        assert_eq!(ranges.len(), 1, "{ranges:?}");
        assert_eq!(&text[ranges[0].clone()], "ภิกฺขเว ฯ เอวํ");
    }

    #[test]
    fn test_pattern_ranges_overlapping_and_in_order() {
        let index = ram_index("pli");
        let qp = patterns_for(&index, r#""tesaṁ tesaṁ" sattānaṁ"#);
        let text = "tesaṁ tesaṁ tesaṁ sattānaṁ";
        let ranges = qp.ranges(text);
        let got: Vec<&str> = ranges.iter().map(|r| &text[r.clone()]).collect();
        assert_eq!(got, vec!["tesaṁ tesaṁ", "tesaṁ tesaṁ", "sattānaṁ"]);
        assert!(ranges.windows(2).all(|w| w[0].start <= w[1].start));
        assert!(ranges[0].end > ranges[1].start, "the two phrase occurrences overlap");
        for r in &ranges {
            assert!(text.is_char_boundary(r.start) && text.is_char_boundary(r.end));
        }
    }

    #[test]
    fn test_pattern_ranges_stemmed_single_token() {
        let index = ram_index("pli");
        let qp = patterns_for(&index, "pajahati");
        let text = "pajahati na upādiyati pajahitvā ṭhito";
        let got: Vec<&str> = qp.ranges(text).iter().map(|r| &text[r.clone()]).collect();
        assert_eq!(got, vec!["pajahati", "pajahitvā"]);
    }
}
