use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use anyhow::Result;
use tantivy::collector::{Count, TopDocs};
use tantivy::query::{BooleanQuery, ConstScoreQuery, Occur, QueryParser, RegexQuery, TermQuery};
use tantivy::schema::{IndexRecordOption, Value};
use tantivy::{Index, IndexReader, Term};

use crate::logger::{debug, info, warn};
use crate::types::SearchResult;
use crate::highlight::{literal_ranges, wrap_ranges};
use crate::helpers::normalize_plain_text;
use crate::query_task::SearchQueryTask;
use crate::AppGlobalPaths;

use super::lenient_directory::LenientLockMmapDirectory;
use super::phrase_highlight::{query_patterns, QueryPatterns};
use super::schema::{build_dict_schema, build_library_schema, build_sutta_schema_for_target};
use super::tokenizer::register_tokenizers;
pub use super::types::SearchFilters;

/// Identifies the type of index for schema selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum IndexType {
    Sutta,
    Dict,
    Library,
}

/// How one search area (sutta / dict / library) fared at open time.
///
/// `dir_present` is recorded here rather than re-derived later because the two
/// zero-index states have different causes and different remedies: an **absent**
/// index directory means the user has not built or downloaded an index, while a
/// **present** one that yielded nothing means the files could not be read. See
/// `crate::fulltext_status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FulltextAreaStatus {
    /// Index folders successfully opened for this area. A language can have
    /// more than one (`th` and `th.thai_tipitaka`).
    pub opened: usize,
    /// Whether the area's index directory exists at all.
    pub dir_present: bool,
    /// Per-language index directories that were attempted and failed.
    ///
    /// Counted per area rather than derived later from
    /// `crate::searcher_open_failures()` by matching path fragments: the area a
    /// failure belongs to is known here, at the moment it happens, and matching
    /// `/suttas/` against a path would break the day a user's storage location
    /// happens to contain that word.
    pub failed: usize,
}

/// The per-area open counts, captured when the searcher was built.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct FulltextIndexCounts {
    pub sutta: FulltextAreaStatus,
    pub dict: FulltextAreaStatus,
    pub library: FulltextAreaStatus,
}

impl FulltextIndexCounts {
    pub fn total_opened(&self) -> usize {
        self.sutta.opened + self.dict.opened + self.library.opened
    }

    pub fn any_dir_present(&self) -> bool {
        self.sutta.dir_present || self.dict.dir_present || self.library.dir_present
    }
}

/// Holds open indexes for fulltext searching.
///
/// The dict index unifies dict_words rows and DPD bold-definition rows; both
/// kinds of doc share the dict schema and are distinguished by the
/// `is_bold_definition: bool` field.
pub struct FulltextSearcher {
    /// Map of index folder name → (Index, IndexReader) for sutta indexes. The
    /// folder is `<lang>` or `<lang>.<bundle>` (`th.thai_tipitaka`); a language
    /// filter selects every folder of its language (`folder_language()`).
    sutta_indexes: HashMap<String, (Index, IndexReader)>,
    /// Map of language → (Index, IndexReader) for dict_word indexes (also
    /// houses bold-definition docs under the "pli" key).
    dict_indexes: HashMap<String, (Index, IndexReader)>,
    /// Map of language → (Index, IndexReader) for library book chapter indexes
    library_indexes: HashMap<String, (Index, IndexReader)>,
    /// Captured at open time. The map lengths give the counts, but not whether
    /// a directory existed — and that distinction is the whole point.
    counts: FulltextIndexCounts,
}

/// Returned by `FulltextSearcher::debug_query()`: the formatted debug text
/// plus an optional parse-error message.
#[derive(Debug)]
pub struct DebugQueryResult {
    pub debug_text: String,
    pub parse_error: Option<String>,
}

impl FulltextSearcher {
    /// Reset the per-directory open-failure record kept for the storage
    /// diagnostics.
    ///
    /// Called by **both** constructors, before any index is opened. There are
    /// two, and both call `open_indexes()` three times — clearing in only one
    /// of them leaves the other appending to a list that is never reset, so an
    /// entry recorded before a storage recovery would be reported as a live
    /// fault forever.
    fn begin_open_session() {
        crate::clear_searcher_open_failures();
    }

    /// Open all available per-language indexes under the given paths.
    pub fn open(paths: &AppGlobalPaths) -> Result<Self> {
        Self::begin_open_session();
        let (sutta_indexes, sutta) = Self::open_indexes(&paths.suttas_index_dir, IndexType::Sutta)?;
        let (dict_indexes, dict) = Self::open_indexes(&paths.dict_words_index_dir, IndexType::Dict)?;
        let (library_indexes, library) = Self::open_indexes(&paths.library_index_dir, IndexType::Library)?;

        let counts = FulltextIndexCounts { sutta, dict, library };

        info(&format!(
            "FulltextSearcher opened: {} sutta index folders, {} dict language indexes, {} library language indexes",
            sutta_indexes.len(),
            dict_indexes.len(),
            library_indexes.len(),
        ));

        Ok(Self {
            sutta_indexes,
            dict_indexes,
            library_indexes,
            counts,
        })
    }

    /// The per-area open counts captured when this searcher was built, plus
    /// whether each area's index directory existed at all.
    ///
    /// Read through `crate::fulltext_index_counts()`, which is what the search
    /// UI, Database Validation and `/health` all go through — one source, so
    /// they cannot disagree.
    ///
    /// The `has_*_indexes()` predicates answer a different question — "is there
    /// at least one" — and are not a substitute where the count itself is the
    /// reported fact.
    pub fn index_counts(&self) -> FulltextIndexCounts {
        self.counts
    }

    /// Open indexes from explicit directory paths (without needing AppGlobalPaths).
    ///
    /// Useful for CLI tools or tests that manage index directories directly.
    /// Pass an empty or non-existent path to skip sutta, dict, or library indexes.
    pub fn open_from_dirs(suttas_index_dir: &Path, dict_words_index_dir: &Path, library_index_dir: Option<&Path>) -> Result<Self> {
        Self::begin_open_session();
        let (sutta_indexes, sutta) = Self::open_indexes(suttas_index_dir, IndexType::Sutta)?;
        let (dict_indexes, dict) = Self::open_indexes(dict_words_index_dir, IndexType::Dict)?;
        let (library_indexes, library) = if let Some(dir) = library_index_dir {
            Self::open_indexes(dir, IndexType::Library)?
        } else {
            (HashMap::new(), FulltextAreaStatus::default())
        };

        let counts = FulltextIndexCounts { sutta, dict, library };

        Ok(Self {
            sutta_indexes,
            dict_indexes,
            library_indexes,
            counts,
        })
    }

    /// Scan a directory for per-language subdirectories and open each as a
    /// Tantivy index.
    ///
    /// Returns the opened indexes **and this area's status** — whether the base
    /// directory existed, and how many per-language directories were attempted
    /// and failed. An empty map means "nothing opened", which on its own cannot
    /// tell an absent index tree from one that would not open.
    fn open_indexes(
        base_dir: &Path,
        index_type: IndexType,
    ) -> Result<(HashMap<String, (Index, IndexReader)>, FulltextAreaStatus)> {
        let mut map = HashMap::new();
        let mut failed = 0usize;

        match base_dir.try_exists() {
            Ok(true) => {}
            _ => {
                return Ok((
                    map,
                    FulltextAreaStatus { opened: 0, dir_present: false, failed: 0 },
                ))
            }
        }

        let entries = std::fs::read_dir(base_dir)?;
        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }

            let folder = match path.file_name().and_then(|n| n.to_str()) {
                Some(name) => name.to_string(),
                None => continue,
            };

            match Self::open_single_index(&path, &folder, index_type) {
                Ok((index, reader)) => {
                    map.insert(folder, (index, reader));
                }
                Err(e) => {
                    failed += 1;
                    warn(&format!("Failed to open index at {}: {}", path.display(), e));
                    // Same information, kept where the storage diagnostics
                    // report can read it back. No behaviour change.
                    crate::record_searcher_open_failure(
                        &path.display().to_string(),
                        &e.to_string(),
                    );
                }
            }
        }

        let status = FulltextAreaStatus {
            opened: map.len(),
            dir_present: true,
            failed,
        };
        Ok((map, status))
    }

    /// Open one index folder. `folder` is the folder name, `<lang>` or
    /// `<lang>.<bundle>`; the tokenizers are registered for its language.
    fn open_single_index(dir: &Path, folder: &str, index_type: IndexType) -> Result<(Index, IndexReader)> {
        let lang = folder_language(folder);
        let schema = match index_type {
            IndexType::Sutta => build_sutta_schema_for_target(lang, folder),
            IndexType::Dict => build_dict_schema(lang),
            IndexType::Library => build_library_schema(lang),
        };

        // `LenientLockMmapDirectory`, not a bare `MmapDirectory`: on a volume
        // whose `flock(2)` answers ENOSYS the reader build below fails on every
        // index and the searcher ends up holding none. On a normal filesystem
        // the wrapper delegates to `MmapDirectory` unchanged. See
        // `docs/fulltext-index-storage-and-file-locking.md`.
        let mmap_dir = LenientLockMmapDirectory::open(dir)?;

        // Read path: open what is there, and only create when the directory
        // genuinely holds no index. Creating an index from the *search* path is
        // never correct — it would leave an empty index behind and report
        // success. `Index::open_or_create` stays in `indexer.rs`'s write paths.
        //
        // Neither `Index::exists` nor `Index::open` takes a lock (both are
        // `load_metas` over the directory), so this is hygiene, not part of the
        // lock fix.
        let index = if Index::exists(&mmap_dir)? {
            Index::open(mmap_dir)?
        } else {
            Index::open_or_create(mmap_dir, schema)?
        };
        register_tokenizers(&index, lang);

        // `ReloadPolicy::Manual`, not the default `OnCommitWithDelay`. This is
        // an **independent improvement, not an alternative to the wrapper**:
        // `open_segment_readers` takes `META_LOCK` whatever the policy, so the
        // lenient directory above is still what makes the open succeed.
        //
        // The default spawns one polling thread per index that re-reads and
        // CRC32s `meta.json` every 500 ms for the life of the process
        // (`directory/file_watcher.rs`). With six indexes open that is six
        // threads and ~12 file reads per second against the user's storage
        // volume, growing with every downloaded language. Nothing depends on the
        // auto-reload: every index mutation is followed by an explicit
        // `crate::reinit_fulltext_searcher()`.
        let reader = index
            .reader_builder()
            .reload_policy(tantivy::ReloadPolicy::Manual)
            .try_into()?;
        Ok((index, reader))
    }

    /// Run the named tokenizer on `text` and return the resulting tokens as a
    /// comma-separated string.
    pub fn tokenize_to_string(index: &Index, tokenizer_name: &str, text: &str) -> Result<String> {
        let mut tokenizer = index
            .tokenizers()
            .get(tokenizer_name)
            .ok_or_else(|| anyhow::anyhow!("tokenizer '{}' not registered", tokenizer_name))?;

        let mut stream = tokenizer.token_stream(text);
        let mut tokens: Vec<String> = Vec::new();
        while stream.advance() {
            tokens.push(stream.token().text.clone());
        }
        Ok(tokens.join(", "))
    }

    /// Build a human-readable debug report for the given query.
    ///
    /// For each relevant language index (respecting `filters.lang`) the report
    /// includes:
    /// - tokenization results with the analyzers of its `content` and `content_exact` fields
    /// - for the Thai analyzers, the query after their character fold
    /// - whether stemming (or, for the Thai analyzers, compound splitting,
    ///   phinthu removal, romanization) changed any tokens
    /// - parsed query ASTs for `content` and `content_exact` fields
    /// - total document count
    ///
    /// The queries are parsed leniently, as the search parses them. The parts
    /// the parser dropped are listed, and the first one is returned as
    /// `parse_error`, so the user sees why part of the query was ignored.
    pub fn debug_query(&self, query_text: &str, filters: &SearchFilters) -> Result<DebugQueryResult> {
        let mut out = String::new();
        let mut first_parse_error: Option<String> = None;

        let indexes = &self.sutta_indexes;
        if indexes.is_empty() {
            return Ok(DebugQueryResult {
                debug_text: "No sutta indexes available.".to_string(),
                parse_error: None,
            });
        }

        // Determine which index folders to search (same logic as search_indexes)
        let mut sorted_folders: Vec<&String> = Self::folders_to_search(indexes, filters);
        sorted_folders.sort();

        for folder in sorted_folders {
            let Some((index, reader)) = indexes.get(folder) else {
                continue;
            };

            if folder_language(folder) == folder.as_str() {
                writeln!(out, "=== Language: {} ===", folder)?;
            } else {
                writeln!(out, "=== Language: {} (index folder {}) ===", folder_language(folder), folder)?;
            }
            writeln!(out)?;

            // --- Tokenization ---
            // The analyzer names come from the index's own schema: they are
            // versioned (`th_seg2_stem`), not always `{lang}_stem`.
            let stem_name = field_tokenizer_name(index, "content").unwrap_or_default();
            let norm_name = field_tokenizer_name(index, "content_exact").unwrap_or_default();

            let stem_tokens = Self::tokenize_to_string(index, &stem_name, query_text)
                .unwrap_or_else(|e| format!("(error: {})", e));
            let norm_tokens = Self::tokenize_to_string(index, &norm_name, query_text)
                .unwrap_or_else(|e| format!("(error: {})", e));

            // The Thai analyzers fold characters before they segment: show the
            // text each one segments (`ํา` → `ำ`, Thai digits, phinthu removed
            // in `content`).
            let stem_fold = super::tokenizer::fold_options_for_analyzer(&stem_name);
            let norm_fold = super::tokenizer::fold_options_for_analyzer(&norm_name);
            if let Some(opts) = stem_fold {
                writeln!(out, "Folded text ({}):      {}", stem_name, super::thai_fold::thai_fold(query_text, opts).text)?;
            }
            if let Some(opts) = norm_fold {
                writeln!(out, "Folded text ({}): {}", norm_name, super::thai_fold::thai_fold(query_text, opts).text)?;
            }

            writeln!(out, "Tokens ({}):      {}", stem_name, stem_tokens)?;
            writeln!(out, "Tokens ({}): {}", norm_name, norm_tokens)?;

            if stem_fold.is_some() || norm_fold.is_some() {
                // `content` differs from `content_exact` by more than a
                // stemmer here: compound parts, phinthu, romanization.
                if stem_tokens != norm_tokens {
                    writeln!(out, "content differs from content_exact")?;
                } else {
                    writeln!(out, "content and content_exact give the same tokens")?;
                }
            } else if stem_tokens != norm_tokens {
                writeln!(out, "Stemming effect: stemmed differs from exact")?;
            } else {
                writeln!(out, "Stemming effect: no change (stemmed == exact)")?;
            }
            writeln!(out)?;

            // --- Parsed queries ---
            let schema = index.schema();
            if let Ok(content_field) = schema.get_field("content") {
                let (q, errors) = Self::parse_strict_or_lenient(index, content_field, query_text);
                for e in &errors {
                    let err_msg = format!("Part of the query was ignored: {}", e);
                    writeln!(out, "Parsed query (content): {}", err_msg)?;
                    if first_parse_error.is_none() {
                        first_parse_error = Some(err_msg);
                    }
                }
                writeln!(out, "Parsed query (content):\n{:#?}", q)?;
                writeln!(out)?;
            }

            if let Ok(content_exact_field) = schema.get_field("content_exact") {
                let (q, errors) = Self::parse_strict_or_lenient(index, content_exact_field, query_text);
                for e in &errors {
                    let err_msg = format!("Part of the query was ignored: {}", e);
                    writeln!(out, "Parsed query (content_exact): {}", err_msg)?;
                    if first_parse_error.is_none() {
                        first_parse_error = Some(err_msg);
                    }
                }
                writeln!(out, "Parsed query (content_exact):\n{:#?}", q)?;
                writeln!(out)?;
            }

            // --- Doc count ---
            let num_docs = reader.searcher().num_docs();
            writeln!(out, "Total docs in index: {}", num_docs)?;
            writeln!(out)?;
        }

        Ok(DebugQueryResult {
            debug_text: out,
            parse_error: first_parse_error,
        })
    }


    /// Check if any sutta indexes are available.
    pub fn has_sutta_indexes(&self) -> bool {
        !self.sutta_indexes.is_empty()
    }

    /// Check if any dict indexes are available.
    pub fn has_dict_indexes(&self) -> bool {
        !self.dict_indexes.is_empty()
    }

    /// Search sutta indexes, returning (total_hits, results).
    pub fn search_suttas_with_count(
        &self,
        query_text: &str,
        filters: &SearchFilters,
        page_len: usize,
        page_num: usize,
    ) -> Result<(usize, Vec<SearchResult>)> {
        self.search_indexes(query_text, filters, page_len, page_num, &self.sutta_indexes, IndexType::Sutta)
    }

    /// Search dict_word indexes, returning (total_hits, results).
    pub fn search_dict_words_with_count(
        &self,
        query_text: &str,
        filters: &SearchFilters,
        page_len: usize,
        page_num: usize,
    ) -> Result<(usize, Vec<SearchResult>)> {
        self.search_indexes(query_text, filters, page_len, page_num, &self.dict_indexes, IndexType::Dict)
    }

    /// Search library indexes, returning (total_hits, results).
    pub fn search_library_with_count(
        &self,
        query_text: &str,
        filters: &SearchFilters,
        page_len: usize,
        page_num: usize,
    ) -> Result<(usize, Vec<SearchResult>)> {
        self.search_indexes(query_text, filters, page_len, page_num, &self.library_indexes, IndexType::Library)
    }

    /// Check if any library indexes are available.
    pub fn has_library_indexes(&self) -> bool {
        !self.library_indexes.is_empty()
    }

    /// The index folders a search covers: every folder of the filter's
    /// language (`th` and `th.thai_tipitaka` for `th`), or all of them.
    fn folders_to_search<'a>(
        indexes: &'a HashMap<String, (Index, IndexReader)>,
        filters: &SearchFilters,
    ) -> Vec<&'a String> {
        match filters.lang {
            Some(ref lang) if filters.lang_include && !lang.is_empty() && lang != "Language" => {
                indexes.keys().filter(|k| folder_language(k) == lang).collect()
            }
            _ => indexes.keys().collect(),
        }
    }

    /// Search one area's index folders for one page, returning (total_hits,
    /// results).
    ///
    /// Slice first, then load: each folder returns only the scores and
    /// addresses of its top `(page_num + 1) * page_len` hits and its hit
    /// count; the hits of all folders are merged by score and the page is cut
    /// out; only the page's records are then loaded and given snippets. The
    /// search itself takes well under a millisecond, while loading a record
    /// and building its snippet is what a page costs, so a later page costs
    /// about what the first one does.
    fn search_indexes(
        &self,
        query_text: &str,
        filters: &SearchFilters,
        page_len: usize,
        page_num: usize,
        indexes: &HashMap<String, (Index, IndexReader)>,
        index_type: IndexType,
    ) -> Result<(usize, Vec<SearchResult>)> {
        if indexes.is_empty() {
            return Ok((0, Vec::new()));
        }

        // Determine which index folders to search
        let langs_to_search: Vec<&String> = Self::folders_to_search(indexes, filters);

        // Fetch enough hits from each index to cover all pages up to the requested one
        let limit = (page_num + 1) * page_len;

        // The hits of all folders, each with its folder key. A DocAddress is
        // only valid with the Searcher that produced it, so each folder's
        // Searcher is kept for loading the page's records.
        let mut all_scored: Vec<(f32, String, tantivy::DocAddress)> = Vec::new();
        let mut searchers: HashMap<String, tantivy::Searcher> = HashMap::new();
        let mut total_hits: usize = 0;

        for lang in langs_to_search {
            if let Some((index, reader)) = indexes.get(lang) {
                match Self::search_single_index(query_text, filters, limit, index, reader, index_type) {
                    Ok((count, searcher, hits)) => {
                        total_hits += count;
                        for (score, addr) in hits {
                            all_scored.push((score, lang.clone(), addr));
                        }
                        searchers.insert(lang.clone(), searcher);
                    }
                    Err(e) => {
                        warn(&format!("Fulltext search error for index folder {}: {}", lang, e));
                    }
                }
            }
        }

        // Sort by score descending (interleaved by score, not grouped by language)
        all_scored.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));

        // Slice the requested page at the **record** level so a page always
        // holds at most `page_len` records, regardless of snippet expansion.
        let sliced: Vec<(f32, String, tantivy::DocAddress)> = all_scored
            .into_iter()
            .skip(page_num * page_len)
            .take(page_len)
            .collect();

        // Load the page's records. One snippet generator and one set of
        // highlight patterns per folder that has a record on the page, reused
        // for all of that folder's records.
        let mut highlighters: HashMap<String, FolderHighlight> = HashMap::new();
        let mut page: Vec<(String, tantivy::DocAddress, SearchResult)> = Vec::with_capacity(sliced.len());
        for (score, lang, addr) in sliced {
            let (Some((index, _)), Some(searcher)) = (indexes.get(&lang), searchers.get(&lang)) else {
                continue;
            };
            if !highlighters.contains_key(&lang) {
                match Self::folder_highlight(index, searcher, query_text) {
                    Ok(h) => {
                        highlighters.insert(lang.clone(), h);
                    }
                    Err(e) => {
                        warn(&format!("Snippet generator error for index folder {}: {}", lang, e));
                        continue;
                    }
                }
            }
            let highlight = &highlighters[&lang];
            match self.load_result(index, searcher, highlight, addr, score, index_type, query_text) {
                Ok(r) => page.push((lang, addr, r)),
                Err(e) => warn(&format!("Fulltext result load error for index folder {}: {}", lang, e)),
            }
        }

        // Per-occurrence expansion happens **after** the slice so its cost is
        // bounded to `page_len` records. Only Suttas + Library honour it; the
        // Dict index stays single-snippet.
        let expand = filters.show_all_snippets
            && matches!(index_type, IndexType::Sutta | IndexType::Library);

        let (all_chars_before, all_chars_after) = match crate::try_get_app_data() {
            Some(app_data) => (app_data.get_snippet_all_chars_before(), app_data.get_snippet_all_chars_after()),
            None => (30, 200),
        };
        let results: Vec<SearchResult> = if expand {
            let mut out: Vec<SearchResult> = Vec::with_capacity(page.len());
            for (lang, addr, base) in page {
                match (indexes.get(&lang), searchers.get(&lang), highlighters.get(&lang)) {
                    (Some((index, _)), Some(searcher), Some(highlight)) => {
                        match Self::expand_doc_occurrences(&highlight.patterns, index, searcher, addr, &base, all_chars_before, all_chars_after) {
                            Ok(mut rows) => out.append(&mut rows),
                            Err(e) => {
                                warn(&format!("Snippet expansion error for index folder {}: {}", lang, e));
                                out.push(base);
                            }
                        }
                    }
                    _ => out.push(base),
                }
            }
            out
        } else {
            page.into_iter().map(|(_, _, r)| r).collect()
        };

        Ok((total_hits, results))
    }

    /// Expand one matched record into one focal-highlighted `SearchResult` per
    /// occurrence of a query pattern in its stored `content` (a whole phrase,
    /// never a lone part of it; see `phrase_highlight`). Each occurrence gets
    /// its own window (`fragment_around_offset`) and only that occurrence is
    /// highlighted (`wrap_ranges` with the focal range), satisfying the
    /// focal-only rule.
    /// `is_snippet` is set so QML can group rows by record. If no occurrence is
    /// found (analyzer/normalization edge case) the single best snippet (`base`)
    /// is emitted so the record still appears. See
    /// docs/search-snippet-highlight-pipeline.md.
    fn expand_doc_occurrences(
        patterns: &QueryPatterns,
        index: &Index,
        searcher: &tantivy::Searcher,
        doc_address: tantivy::DocAddress,
        base: &SearchResult,
        all_chars_before: usize,
        all_chars_after: usize,
    ) -> Result<Vec<SearchResult>> {
        let schema = index.schema();
        let doc: tantivy::TantivyDocument = searcher.doc(doc_address)?;
        let content = Self::get_text_field(&doc, &schema, "content");
        if content.is_empty() {
            return Ok(vec![base.clone()]);
        }

        let ranges = patterns.ranges(&content);
        if ranges.is_empty() {
            return Ok(vec![base.clone()]);
        }

        let mut out: Vec<SearchResult> = Vec::with_capacity(ranges.len());
        for r in ranges {
            let (window, focal) = SearchQueryTask::fragment_around_offset(&content, r.start, r.end - r.start, all_chars_before, all_chars_after);
            let mut row = base.clone();
            row.snippet = wrap_ranges(&window, &[focal]);
            row.is_snippet = true;
            out.push(row);
        }
        Ok(out)
    }

    /// Search one index folder: its hit count, the Searcher the hits belong
    /// to, and the (score, address) of its top `limit` hits.
    fn search_single_index(
        query_text: &str,
        filters: &SearchFilters,
        limit: usize,
        index: &Index,
        reader: &IndexReader,
        index_type: IndexType,
    ) -> Result<(usize, tantivy::Searcher, Vec<(f32, tantivy::DocAddress)>)> {
        let searcher = reader.searcher();
        let schema = index.schema();

        let content_field = schema.get_field("content")?;
        let content_exact_field = schema.get_field("content_exact")?;

        // Build dual-field query: content (Must) + content_exact (Should, boosted)
        let content_query = Self::parse_lenient(index, content_field, query_text);
        let content_exact_query = Self::parse_lenient(index, content_exact_field, query_text);

        let boosted_exact = tantivy::query::BoostQuery::new(
            Box::new(content_exact_query),
            2.0,
        );

        let mut subqueries: Vec<(Occur, Box<dyn tantivy::query::Query>)> = vec![
            (Occur::Must, Box::new(content_query)),
            (Occur::Should, Box::new(boosted_exact)),
        ];

        // Add filter term queries
        match index_type {
            IndexType::Sutta => Self::add_sutta_filters(&mut subqueries, filters, &schema)?,
            IndexType::Dict => Self::add_dict_filters(&mut subqueries, filters, &schema)?,
            IndexType::Library => Self::add_library_filters(&mut subqueries, filters, &schema)?,
        }

        let combined_query = BooleanQuery::new(subqueries);

        let (top_docs, count) = searcher.search(&combined_query, &(TopDocs::with_limit(limit).order_by_score(), Count))?;

        Ok((count, searcher, top_docs))
    }

    /// Parse a typed query for one field, leniently: a part the grammar cannot
    /// read (an unbalanced `"` or `(`, a trailing `+` or `-`, an unknown
    /// `field:`) is dropped and the rest is searched, where the strict parser
    /// failed the whole query. The query has already been through
    /// `normalize_fulltext_query()`, whose Pāli rules (apostrophes, iti
    /// sandhi, edge slashes) the lenient parser does not know. `+`, `-` and
    /// `"…"` keep their meaning: a query of excluded words only (`-dhamma`)
    /// matches every record without them. The dropped parts are logged at
    /// debug level and listed by `debug_query()`.
    ///
    /// A query the strict parser reads is parsed strictly, so a valid query
    /// is exactly what it was: the lenient parser builds its query by another
    /// path (its own grammar entry, no AST simplification).
    fn parse_lenient(index: &Index, field: tantivy::schema::Field, query_text: &str) -> Box<dyn tantivy::query::Query> {
        let (query, errors) = Self::parse_strict_or_lenient(index, field, query_text);
        if !errors.is_empty() {
            let dropped: Vec<String> = errors.iter().map(|e| e.to_string()).collect();
            debug(&format!("Fulltext query '{}': parts ignored: {}", query_text, dropped.join("; ")));
        }
        query
    }

    /// The strict parse of `query_text`, or, when it fails, the lenient parse
    /// and the parts it dropped.
    fn parse_strict_or_lenient(
        index: &Index,
        field: tantivy::schema::Field,
        query_text: &str,
    ) -> (Box<dyn tantivy::query::Query>, Vec<tantivy::query::QueryParserError>) {
        let parser = QueryParser::for_index(index, vec![field]);
        match parser.parse_query(query_text) {
            Ok(query) => (query, Vec::new()),
            Err(_) => parser.parse_query_lenient(query_text),
        }
    }

    /// The snippet generator of one folder's `content` field for this query,
    /// and the query's highlight patterns, from one parse of the query.
    fn folder_highlight(
        index: &Index,
        searcher: &tantivy::Searcher,
        query_text: &str,
    ) -> Result<FolderHighlight> {
        let content_field = index.schema().get_field("content")?;
        let parsed = Self::parse_lenient(index, content_field, query_text);
        let mut snippet_gen = tantivy::snippet::SnippetGenerator::create(searcher, &parsed, content_field)?;
        snippet_gen.set_max_num_chars(SNIPPET_MAX_CHARS);
        let patterns = query_patterns(index, query_text, parsed.as_ref());
        Ok(FolderHighlight { snippet_gen, patterns, content_field })
    }

    /// Load one hit's stored document and turn it into a `SearchResult` with
    /// its snippet.
    #[allow(clippy::too_many_arguments)]
    fn load_result(
        &self,
        index: &Index,
        searcher: &tantivy::Searcher,
        highlight: &FolderHighlight,
        doc_address: tantivy::DocAddress,
        score: f32,
        index_type: IndexType,
        query_text: &str,
    ) -> Result<SearchResult> {
        let schema = index.schema();
        let doc: tantivy::TantivyDocument = searcher.doc(doc_address)?;

        let result = match index_type {
            IndexType::Sutta => self.sutta_doc_to_result(&doc, &schema, score, highlight, query_text)?,
            IndexType::Dict => {
                // Dict index unifies dict_words + bold-definition rows;
                // dispatch per-doc so bold rows render via their own
                // projection (group path, ref_code, etc.).
                let is_bold = schema
                    .get_field("is_bold_definition")
                    .ok()
                    .and_then(|f| doc.get_first(f))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
                if is_bold {
                    self.bold_definition_doc_to_result(&doc, &schema, score, highlight, query_text)?
                } else {
                    self.dict_doc_to_result(&doc, &schema, score, highlight, query_text)?
                }
            }
            IndexType::Library => self.library_doc_to_result(&doc, &schema, score, highlight, query_text)?,
        };
        Ok(result)
    }

    /// A required filter clause that never adds to the score. A scored filter
    /// term adds a BM25 amount that depends on its frequency in that index
    /// folder, and `search_indexes()` merges the folders by raw score, so it
    /// would reorder the hits of different folders. Tantivy skips the inner
    /// scoring of a `ConstScoreQuery`. A `MustNot` clause is never scored and
    /// needs no wrapper.
    fn filter_clause(query: Box<dyn tantivy::query::Query>) -> (Occur, Box<dyn tantivy::query::Query>) {
        (Occur::Must, Box::new(ConstScoreQuery::new(query, 0.0)))
    }

    /// Push down uid prefix and suffix filters as exact regex queries against
    /// the `raw`-tokenized uid + reversed-uid fields. Both reduce to anchored
    /// prefix-on-some-field, so the term dictionary's btree handles them in
    /// O(log N) on number of unique terms — no full-corpus scan, no
    /// over-match. Stored uids are lowercase by invariant; we lowercase the
    /// user input to match.
    fn add_uid_filters(
        subqueries: &mut Vec<(Occur, Box<dyn tantivy::query::Query>)>,
        filters: &SearchFilters,
        schema: &tantivy::schema::Schema,
        uid_field_name: &str,
        uid_rev_field_name: &str,
    ) -> Result<()> {
        if let Some(ref uid_prefix) = filters.uid_prefix
            && !uid_prefix.is_empty()
        {
            let field = schema.get_field(uid_field_name)?;
            let pattern = format!("{}.*", regex::escape(&uid_prefix.to_lowercase()));
            subqueries.push(Self::filter_clause(Box::new(RegexQuery::from_pattern(&pattern, field)?)));
        }

        if let Some(ref uid_suffix) = filters.uid_suffix
            && !uid_suffix.is_empty()
        {
            let field = schema.get_field(uid_rev_field_name)?;
            let reversed: String = uid_suffix.to_lowercase().chars().rev().collect();
            let pattern = format!("{}.*", regex::escape(&reversed));
            subqueries.push(Self::filter_clause(Box::new(RegexQuery::from_pattern(&pattern, field)?)));
        }

        Ok(())
    }

    fn add_sutta_filters(
        subqueries: &mut Vec<(Occur, Box<dyn tantivy::query::Query>)>,
        filters: &SearchFilters,
        schema: &tantivy::schema::Schema,
    ) -> Result<()> {
        if let Some(ref source) = filters.source_uid
            && filters.source_include && !source.is_empty()
        {
            let field = schema.get_field("source_uid")?;
            let term = Term::from_field_text(field, source);
            subqueries.push(Self::filter_clause(Box::new(TermQuery::new(term, IndexRecordOption::Basic))));
        }

        if let Some(ref nikaya) = filters.nikaya_prefix
            && !nikaya.is_empty()
        {
            let field = schema.get_field("nikaya")?;
            let pattern = format!("{}.*", regex::escape(&nikaya.to_lowercase()));
            let regex_query = RegexQuery::from_pattern(&pattern, field)?;
            subqueries.push(Self::filter_clause(Box::new(regex_query)));
        }

        Self::add_uid_filters(subqueries, filters, schema, "uid", "uid_rev")?;

        if let Some(ref sutta_ref) = filters.sutta_ref
            && !sutta_ref.is_empty()
        {
            let field = schema.get_field("sutta_ref")?;
            let term = Term::from_field_text(field, sutta_ref);
            subqueries.push(Self::filter_clause(Box::new(TermQuery::new(term, IndexRecordOption::Basic))));
        }

        // CST mula/commentary filtering: only exclude CST-sourced texts, not all sources.
        // This matches the SQL behavior in ContainsMatch which filters on uid LIKE '%/cst'.
        if !filters.include_cst_mula {
            let is_mula_field = schema.get_field("is_mula")?;
            let source_field = schema.get_field("source_uid")?;
            // Build: is_mula=true AND source_uid="cst"
            let cst_mula_query = BooleanQuery::new(vec![
                (Occur::Must, Box::new(TermQuery::new(Term::from_field_bool(is_mula_field, true), IndexRecordOption::Basic)) as Box<dyn tantivy::query::Query>),
                (Occur::Must, Box::new(TermQuery::new(Term::from_field_text(source_field, "cst"), IndexRecordOption::Basic))),
            ]);
            subqueries.push((Occur::MustNot, Box::new(cst_mula_query)));
        }

        // MS Mūla exclusion: exclude is_mula=true AND source_uid="ms" texts.
        if !filters.include_ms_mula {
            let is_mula_field = schema.get_field("is_mula")?;
            let source_field = schema.get_field("source_uid")?;
            let ms_mula_query = BooleanQuery::new(vec![
                (Occur::Must, Box::new(TermQuery::new(Term::from_field_bool(is_mula_field, true), IndexRecordOption::Basic)) as Box<dyn tantivy::query::Query>),
                (Occur::Must, Box::new(TermQuery::new(Term::from_field_text(source_field, "ms"), IndexRecordOption::Basic))),
            ]);
            subqueries.push((Occur::MustNot, Box::new(ms_mula_query)));
        }

        // Siam Rath exclusion: every `siam` record is mūla, so the source alone
        // decides, as in the SQL paths.
        if !filters.include_siam_mula {
            let source_field = schema.get_field("source_uid")?;
            subqueries.push((Occur::MustNot, Box::new(TermQuery::new(Term::from_field_text(source_field, "siam"), IndexRecordOption::Basic))));
        }

        // Edition preference: hide the other edition's records that are in both
        // Pāli editions. An index built before `has_other_edition` existed has
        // no such field; search then shows both editions, and never fails.
        if let Some(hidden) = filters.pali_edition.hidden_edition(filters.include_ms_mula, filters.include_cst_mula) {
            match schema.get_field("has_other_edition") {
                Ok(has_other_edition_field) => {
                    let source_field = schema.get_field("source_uid")?;
                    let twin_query = BooleanQuery::new(vec![
                        (Occur::Must, Box::new(TermQuery::new(Term::from_field_bool(has_other_edition_field, true), IndexRecordOption::Basic)) as Box<dyn tantivy::query::Query>),
                        (Occur::Must, Box::new(TermQuery::new(Term::from_field_text(source_field, hidden), IndexRecordOption::Basic))),
                    ]);
                    subqueries.push((Occur::MustNot, Box::new(twin_query)));
                }
                Err(_) => {
                    static LOGGED: std::sync::Once = std::sync::Once::new();
                    LOGGED.call_once(|| {
                        warn("Sutta index has no has_other_edition field (built by an older version); search shows both Pāli editions");
                    });
                }
            }
        }

        // A commentary is any record whose reference ends in `.att` or `.tik`,
        // whatever its source: the CST Pāli, the OpenTipitaka English, or another
        // translation such as `dhp21-32.att/en/anandajoti`. The mūla exclusion
        // above stays CST only: `mn1/en/opentipitaka` is listed like any other
        // English translation.
        if !filters.include_cst_commentary {
            let is_commentary_field = schema.get_field("is_commentary")?;
            let commentary_query = TermQuery::new(Term::from_field_bool(is_commentary_field, true), IndexRecordOption::Basic);
            subqueries.push((Occur::MustNot, Box::new(commentary_query)));
        }

        Ok(())
    }

    fn add_dict_filters(
        subqueries: &mut Vec<(Occur, Box<dyn tantivy::query::Query>)>,
        filters: &SearchFilters,
        schema: &tantivy::schema::Schema,
    ) -> Result<()> {
        if let Some(ref source) = filters.source_uid
            && filters.source_include && !source.is_empty()
        {
            let field = schema.get_field("source_uid")?;
            let term = Term::from_field_text(field, source);
            subqueries.push(Self::filter_clause(Box::new(TermQuery::new(term, IndexRecordOption::Basic))));
        }

        Self::add_uid_filters(subqueries, filters, schema, "uid", "uid_rev")?;

        // Combine the bold-definition gate with the dict_source_uids
        // inclusion set. Bold rows are gated by `include_bold_definitions`;
        // non-bold dict_words rows are restricted by `dict_source_uids`
        // when supplied. The two are OR-ed under a Must clause so that:
        //   - bold-only:    Some([]),          include_bold = true   -> only bold rows
        //   - non-bold-only: Some([labels..]), include_bold = false  -> only those labels
        //   - both: Some([labels..]),         include_bold = true   -> bold OR labels
        //   - neither: Some([]),              include_bold = false  -> nothing matches
        // When `dict_source_uids` is `None`, only the legacy bold gate applies.
        let is_bold_field = schema.get_field("is_bold_definition")?;
        let source_uid_field = schema.get_field("source_uid")?;

        match &filters.dict_source_uids {
            None => {
                if !filters.include_bold_definitions {
                    let term = Term::from_field_bool(is_bold_field, true);
                    subqueries.push((
                        Occur::MustNot,
                        Box::new(TermQuery::new(term, IndexRecordOption::Basic)),
                    ));
                }
            }
            Some(set) => {
                // Build a Should-of-MustClauses: at least one branch must match.
                let mut shoulds: Vec<(Occur, Box<dyn tantivy::query::Query>)> = Vec::new();

                if !set.is_empty() {
                    // Branch A: NOT bold AND source_uid IN (set)
                    let mut uid_disj: Vec<(Occur, Box<dyn tantivy::query::Query>)> =
                        Vec::with_capacity(set.len());
                    for src in set {
                        if src.is_empty() { continue; }
                        let term = Term::from_field_text(source_uid_field, src);
                        uid_disj.push((
                            Occur::Should,
                            Box::new(TermQuery::new(term, IndexRecordOption::Basic)),
                        ));
                    }
                    if !uid_disj.is_empty() {
                        let non_bold = vec![
                            (
                                Occur::Must,
                                Box::new(TermQuery::new(
                                    Term::from_field_bool(is_bold_field, false),
                                    IndexRecordOption::Basic,
                                )) as Box<dyn tantivy::query::Query>,
                            ),
                            (Occur::Must, Box::new(BooleanQuery::new(uid_disj))),
                        ];
                        shoulds.push((Occur::Should, Box::new(BooleanQuery::new(non_bold))));
                    }
                }

                if filters.include_bold_definitions {
                    // Branch B: is_bold = true
                    let term = Term::from_field_bool(is_bold_field, true);
                    shoulds.push((
                        Occur::Should,
                        Box::new(TermQuery::new(term, IndexRecordOption::Basic)),
                    ));
                }

                if shoulds.is_empty() {
                    // No branch — force zero results via a contradiction.
                    let term = Term::from_field_bool(is_bold_field, true);
                    let must_bold = TermQuery::new(term.clone(), IndexRecordOption::Basic);
                    let must_not_bold = TermQuery::new(term, IndexRecordOption::Basic);
                    subqueries.push(Self::filter_clause(Box::new(must_bold)));
                    subqueries.push((Occur::MustNot, Box::new(must_not_bold)));
                } else {
                    subqueries.push(Self::filter_clause(Box::new(BooleanQuery::new(shoulds))));
                }
            }
        }

        Ok(())
    }

    fn add_library_filters(
        subqueries: &mut Vec<(Occur, Box<dyn tantivy::query::Query>)>,
        filters: &SearchFilters,
        schema: &tantivy::schema::Schema,
    ) -> Result<()> {
        Self::add_uid_filters(subqueries, filters, schema, "spine_item_uid", "spine_item_uid_rev")?;

        Ok(())
    }

    fn sutta_doc_to_result(
        &self,
        doc: &tantivy::TantivyDocument,
        schema: &tantivy::schema::Schema,
        score: f32,
        highlight: &FolderHighlight,
        query_text: &str,
    ) -> Result<SearchResult> {
        let uid = Self::get_text_field(doc, schema, "uid");
        let title = Self::get_text_field(doc, schema, "title");
        let language = Self::get_text_field(doc, schema, "language");
        let source_uid = Self::get_text_field(doc, schema, "source_uid");
        let sutta_ref = Self::get_text_field(doc, schema, "sutta_ref");
        let nikaya = Self::get_text_field(doc, schema, "nikaya");

        let snippet = Self::render_snippet(highlight, doc, query_text);

        Ok(SearchResult {
            uid,
            schema_name: "appdata".to_string(),
            table_name: "suttas".to_string(),
            source_uid: Some(source_uid).filter(|s| !s.is_empty()),
            title,
            sutta_ref: Some(sutta_ref).filter(|s| !s.is_empty()),
            nikaya: Some(nikaya).filter(|s| !s.is_empty()),
            author: None,
            lang: Some(language).filter(|s| !s.is_empty()),
            snippet,
            page_number: None,
            score: Some(score),
            rank: None,
            is_section_header: false,
            is_snippet: false,
        })
    }

    fn dict_doc_to_result(
        &self,
        doc: &tantivy::TantivyDocument,
        schema: &tantivy::schema::Schema,
        score: f32,
        highlight: &FolderHighlight,
        query_text: &str,
    ) -> Result<SearchResult> {
        let uid = Self::get_text_field(doc, schema, "uid");
        let word = Self::get_text_field(doc, schema, "word");
        let language = Self::get_text_field(doc, schema, "language");
        let source_uid = Self::get_text_field(doc, schema, "source_uid");

        let snippet = Self::render_snippet(highlight, doc, query_text);

        Ok(SearchResult {
            uid,
            schema_name: "appdata".to_string(),
            table_name: "dict_words".to_string(),
            source_uid: Some(source_uid).filter(|s| !s.is_empty()),
            title: word,
            sutta_ref: None,
            nikaya: None,
            author: None,
            lang: Some(language).filter(|s| !s.is_empty()),
            snippet,
            page_number: None,
            score: Some(score),
            rank: None,
            is_section_header: false,
            is_snippet: false,
        })
    }

    fn library_doc_to_result(
        &self,
        doc: &tantivy::TantivyDocument,
        schema: &tantivy::schema::Schema,
        score: f32,
        highlight: &FolderHighlight,
        query_text: &str,
    ) -> Result<SearchResult> {
        let uid = Self::get_text_field(doc, schema, "spine_item_uid");
        let title = Self::get_text_field(doc, schema, "title");
        let book_title = Self::get_text_field(doc, schema, "book_title");
        let author = Self::get_text_field(doc, schema, "author");
        let language = Self::get_text_field(doc, schema, "language");

        // Use book_title as source_uid for display purposes
        let display_title = if !book_title.is_empty() && !title.is_empty() {
            format!("{} — {}", book_title, title)
        } else if !title.is_empty() {
            title
        } else {
            book_title.clone()
        };

        let snippet = Self::render_snippet(highlight, doc, query_text);

        Ok(SearchResult {
            uid,
            schema_name: "appdata".to_string(),
            table_name: "book_spine_items".to_string(),
            source_uid: Some(book_title).filter(|s| !s.is_empty()),
            title: display_title,
            sutta_ref: None,
            nikaya: None,
            author: Some(author).filter(|s| !s.is_empty()),
            lang: Some(language).filter(|s| !s.is_empty()),
            snippet,
            page_number: None,
            score: Some(score),
            rank: None,
            is_section_header: false,
            is_snippet: false,
        })
    }

    fn bold_definition_doc_to_result(
        &self,
        doc: &tantivy::TantivyDocument,
        schema: &tantivy::schema::Schema,
        score: f32,
        highlight: &FolderHighlight,
        query_text: &str,
    ) -> Result<SearchResult> {
        let uid = Self::get_text_field(doc, schema, "uid");
        let bold = Self::get_text_field(doc, schema, "word");
        let ref_code = Self::get_text_field(doc, schema, "source_uid");
        let group_path = Self::get_text_field(doc, schema, "nikaya_group_path");

        let snippet = Self::render_snippet(highlight, doc, query_text);

        Ok(SearchResult {
            uid,
            schema_name: "dpd".to_string(),
            table_name: "bold_definitions".to_string(),
            // In bold_definitions, the equivalent of source_uid is the ref_code field (e.g. vina, mna, vvt)
            source_uid: Some(ref_code.clone()),
            title: bold,
            // ref_code also serves as the sutta_ref (Vinaya, Majjhima, etc. origin)
            sutta_ref: Some(ref_code),
            // The constructed nikaya / book / title / subhead path is surfaced via the
            // `nikaya` slot for display; the bare nikaya is no longer indexed
            // separately.
            nikaya: Some(group_path).filter(|s| !s.is_empty()),
            author: None,
            lang: Some("pli".to_string()),
            snippet,
            page_number: None,
            score: Some(score),
            rank: None,
            is_section_header: false,
            is_snippet: false,
        })
    }

    fn get_text_field(doc: &tantivy::TantivyDocument, schema: &tantivy::schema::Schema, field_name: &str) -> String {
        schema
            .get_field(field_name)
            .ok()
            .and_then(|f| doc.get_first(f))
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string()
    }

    /// Render a single document's snippet with the folder's pre-built
    /// `SnippetGenerator` and highlight patterns (built once per folder per
    /// page).
    ///
    /// Highlighting is **producer-owned and range-based** (see
    /// docs/search-snippet-highlight-pipeline.md §5): Tantivy picks the
    /// fragment; the highlights are the occurrences of the query's patterns
    /// in it (a whole phrase, never a lone part of it; stemmed forms such as
    /// pajahati → pajahitvā included), unioned with literal occurrences of the
    /// normalized query, and `wrap_ranges` emits one non-nested
    /// `<span class='match'>` per merged range.
    ///
    /// Tantivy scores fragments by term, so it can pick one holding only lone
    /// parts of a phrase: the snippet is then re-centred on the first
    /// occurrence in the whole `content`. When the document holds none, or
    /// the patterns are the per-token fallback, Tantivy's own highlights are
    /// kept.
    fn render_snippet(
        highlight: &FolderHighlight,
        doc: &tantivy::TantivyDocument,
        query_text: &str,
    ) -> String {
        let snippet = highlight.snippet_gen.snippet_from_doc(doc);
        let fragment = snippet.fragment();
        if fragment.is_empty() {
            return String::new();
        }
        let norm_query = normalize_plain_text(query_text);
        let patterns = &highlight.patterns;

        let mut ranges: Vec<std::ops::Range<usize>> = Vec::new();
        if !patterns.fallback && !patterns.is_empty() {
            ranges = patterns.ranges(fragment);
            if ranges.is_empty() {
                let content = doc
                    .get_first(highlight.content_field)
                    .and_then(|v| v.as_str())
                    .unwrap_or("");
                if let Some(r) = patterns.ranges(content).into_iter().next() {
                    let len_chars = content[r.clone()].chars().count();
                    let budget = SNIPPET_MAX_CHARS.saturating_sub(len_chars);
                    let before = budget / 2;
                    let after = budget - before;
                    let (window, focal) =
                        SearchQueryTask::fragment_around_offset(content, r.start, r.end - r.start, before, after);
                    let mut window_ranges = patterns.ranges(&window);
                    window_ranges.push(focal);
                    window_ranges.extend(literal_ranges(&window, &norm_query));
                    return wrap_ranges(&window, &window_ranges);
                }
            }
        }
        if ranges.is_empty() {
            ranges = snippet.highlighted().to_vec();
        }
        ranges.extend(literal_ranges(fragment, &norm_query));
        wrap_ranges(fragment, &ranges)
    }
}

/// The length of a normal snippet, in characters.
const SNIPPET_MAX_CHARS: usize = 200;

/// What one index folder needs to give its records snippets for one query.
struct FolderHighlight {
    snippet_gen: tantivy::snippet::SnippetGenerator,
    patterns: QueryPatterns,
    content_field: tantivy::schema::Field,
}

/// The language of an index folder: `th` for `th` and `th.thai_tipitaka`. A
/// name that is not a valid folder name is its own language, as before
/// bundle folders existed.
pub fn folder_language(folder: &str) -> &str {
    crate::sutta_bundles::parse_index_folder_name(folder)
        .map(|(lang, _)| lang)
        .unwrap_or(folder)
}

/// The name of the analyzer a text field is indexed with, from the index's
/// own schema. Never built from the language: the names are versioned.
pub fn field_tokenizer_name(index: &Index, field_name: &str) -> Option<String> {
    let schema = index.schema();
    let field = schema.get_field(field_name).ok()?;
    match schema.get_field_entry(field).field_type() {
        tantivy::schema::FieldType::Str(opts) => opts.get_indexing_options().map(|o| o.tokenizer().to_string()),
        _ => None,
    }
}

/// Get the path to the sutta index dir for inspection (e.g., checking if indexes exist).
pub fn sutta_index_dir(paths: &AppGlobalPaths) -> &PathBuf {
    &paths.suttas_index_dir
}

/// Get the path to the dict_words index dir.
pub fn dict_index_dir(paths: &AppGlobalPaths) -> &PathBuf {
    &paths.dict_words_index_dir
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::schema::build_sutta_schema;
    use crate::app_settings::PaliEditionPreference;
    use super::super::tokenizer::register_tokenizers;
    use tantivy::doc;

    /// Create a temporary in-memory sutta index with one document for the given language.
    fn create_test_index(lang: &str) -> (Index, IndexReader) {
        let schema = build_sutta_schema(lang);
        let index = Index::create_in_ram(schema.clone());
        register_tokenizers(&index, lang);

        let mut writer = index.writer_with_num_threads(1, 15_000_000).unwrap();

        let uid = schema.get_field("uid").unwrap();
        let title = schema.get_field("title").unwrap();
        let language = schema.get_field("language").unwrap();
        let source_uid = schema.get_field("source_uid").unwrap();
        let sutta_ref = schema.get_field("sutta_ref").unwrap();
        let nikaya = schema.get_field("nikaya").unwrap();
        let content = schema.get_field("content").unwrap();
        let content_exact = schema.get_field("content_exact").unwrap();

        writer
            .add_document(doc!(
                uid => "sn12.2/pli/ms",
                title => "Vibhaṅgasutta",
                language => lang,
                source_uid => "ms",
                sutta_ref => "SN 12.2",
                nikaya => "sn",
                content => "Katamo ca bhikkhave jarāmaraṇaṁ. Yā tesaṁ tesaṁ sattānaṁ.",
                content_exact => "Katamo ca bhikkhave jarāmaraṇaṁ. Yā tesaṁ tesaṁ sattānaṁ."
            ))
            .unwrap();

        writer.commit().unwrap();

        let reader = index.reader().unwrap();
        (index, reader)
    }

    /// Create an in-RAM sutta index with one document of the given content.
    fn create_test_index_with_content(lang: &str, doc_uid: &str, text: &str) -> (Index, IndexReader) {
        let schema = build_sutta_schema(lang);
        let index = Index::create_in_ram(schema.clone());
        register_tokenizers(&index, lang);

        let mut writer = index.writer_with_num_threads(1, 15_000_000).unwrap();
        let uid = schema.get_field("uid").unwrap();
        let title = schema.get_field("title").unwrap();
        let language = schema.get_field("language").unwrap();
        let source_uid = schema.get_field("source_uid").unwrap();
        let sutta_ref = schema.get_field("sutta_ref").unwrap();
        let nikaya = schema.get_field("nikaya").unwrap();
        let content = schema.get_field("content").unwrap();
        let content_exact = schema.get_field("content_exact").unwrap();

        writer
            .add_document(doc!(
                uid => doc_uid,
                title => "Test",
                language => lang,
                source_uid => "ms",
                sutta_ref => "CND 8",
                nikaya => "cnd",
                content => text,
                content_exact => text
            ))
            .unwrap();
        writer.commit().unwrap();
        let reader = index.reader().unwrap();
        (index, reader)
    }

    /// render_snippet must wrap both the stemmed match (pajahati → pajahitvā)
    /// and the literal query occurrence, each exactly once, with no nested
    /// spans. This is the regression guard for the old double-highlight bug.
    #[test]
    fn test_render_snippet_stemmed_and_literal_non_nested() {
        let text = "pajahati na upādiyati pajahitvā ṭhito";
        let (index, reader) = create_test_index_with_content("pli", "cnd8/pli/ms", text);
        let searcher = reader.searcher();
        let schema = index.schema();
        let content_field = schema.get_field("content").unwrap();

        let query_text = "pajahati";
        let parser = QueryParser::for_index(&index, vec![content_field]);
        let parsed = parser.parse_query(query_text).unwrap();
        let highlight = FulltextSearcher::folder_highlight(&index, &searcher, query_text).unwrap();

        let top = searcher.search(&parsed, &TopDocs::with_limit(1).order_by_score()).unwrap();
        assert_eq!(top.len(), 1, "expected the doc to match query 'pajahati'");
        let doc: tantivy::TantivyDocument = searcher.doc(top[0].1).unwrap();

        let snippet = FulltextSearcher::render_snippet(&highlight, &doc, query_text);

        assert!(
            !snippet.contains("class='match'><span"),
            "snippet has nested match spans: {snippet}"
        );
        assert_eq!(
            snippet.matches("class='match'").count(),
            2,
            "expected exactly two highlighted occurrences: {snippet}"
        );
        assert!(
            snippet.contains("<span class='match'>pajahati</span>"),
            "literal 'pajahati' not highlighted: {snippet}"
        );
        assert!(
            snippet.contains("<span class='match'>pajahitvā</span>"),
            "stemmed 'pajahitvā' not highlighted: {snippet}"
        );
    }

    /// With `show_all_snippets` on, a record containing two matched
    /// occurrences (one literal `pajahati`, one inflected `pajahitvā` that
    /// stems to the same root) expands into two `SearchResult` rows, each
    /// `is_snippet: true` and each highlighting **only its own** occurrence
    /// (single non-nested span). With the flag off, exactly one row.
    #[test]
    fn test_show_all_snippets_expands_per_occurrence() {
        let text = "pajahati na upādiyati pajahitvā ṭhito";
        let (index, reader) = create_test_index_with_content("pli", "cnd8/pli/ms", text);
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert("pli".to_string(), (index, reader));
        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            // These tests build a searcher by hand to exercise the search
            // methods; the open-time reporting counts are not what they are
            // about.
            counts: FulltextIndexCounts::default(),
        };

        // Flag off: one row per record, not flagged as a snippet.
        let off = SearchFilters { show_all_snippets: false, ..SearchFilters::default() };
        let (count_off, res_off) = searcher.search_suttas_with_count("pajahati", &off, 10, 0).unwrap();
        assert_eq!(count_off, 1, "record count is unaffected by expansion");
        assert_eq!(res_off.len(), 1, "flag off yields one row per record");
        assert!(!res_off[0].is_snippet);

        // Flag on: two rows, one per occurrence.
        let on = SearchFilters { show_all_snippets: true, ..SearchFilters::default() };
        let (count_on, res_on) = searcher.search_suttas_with_count("pajahati", &on, 10, 0).unwrap();
        assert_eq!(count_on, 1, "record count stays the record total, not the snippet count");
        assert_eq!(res_on.len(), 2, "two occurrences → two snippet rows");

        for r in &res_on {
            assert!(r.is_snippet, "expanded rows are flagged is_snippet");
            assert_eq!(r.uid, "cnd8/pli/ms");
            assert!(
                !r.snippet.contains("class='match'><span"),
                "no nested spans: {}",
                r.snippet
            );
            assert_eq!(
                r.snippet.matches("class='match'").count(),
                1,
                "each expanded snippet highlights exactly its focal occurrence: {}",
                r.snippet
            );
        }

        // Focal-only: one row highlights pajahati (not pajahitvā), the other
        // highlights pajahitvā (not pajahati).
        let hl_pajahati = res_on.iter().any(|r| {
            r.snippet.contains("<span class='match'>pajahati</span>")
                && !r.snippet.contains("<span class='match'>pajahitvā</span>")
        });
        let hl_pajahitva = res_on.iter().any(|r| {
            r.snippet.contains("<span class='match'>pajahitvā</span>")
                && !r.snippet.contains("<span class='match'>pajahati</span>")
        });
        assert!(hl_pajahati, "one snippet must focal-highlight pajahati only: {res_on:?}");
        assert!(hl_pajahitva, "one snippet must focal-highlight pajahitvā only: {res_on:?}");
    }

    /// A searcher over one sutta folder with one document.
    fn one_doc_searcher(lang: &str, uid: &str, text: &str) -> FulltextSearcher {
        let (index, reader) = create_test_index_with_content(lang, uid, text);
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert(lang.to_string(), (index, reader));
        FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            counts: FulltextIndexCounts::default(),
        }
    }

    /// The texts inside the `<span class='match'>` spans of a snippet.
    fn match_spans(snippet: &str) -> Vec<String> {
        let open = "<span class='match'>";
        snippet
            .split(open)
            .skip(1)
            .map(|s| s.split("</span>").next().unwrap_or("").to_string())
            .collect()
    }

    /// `ได้สดับ` is cut into `ได้`·`สดับ` and searched as a phrase. The
    /// highlights follow the phrase: a lone `ได้` or `สดับ` is never a match.
    const THAI_PHRASE_TEXT: &str = "เขา ได้ ไป แล้ว ข้าพเจ้าได้สดับมาอย่างนี้ เขา สดับ แล้ว";

    #[test]
    fn test_all_snippets_give_one_row_per_phrase_occurrence() {
        let s = one_doc_searcher("th", "an7.54/th/test", THAI_PHRASE_TEXT);
        let on = SearchFilters { show_all_snippets: true, ..SearchFilters::default() };
        let (count, rows) = s.search_suttas_with_count("ได้สดับ", &on, 10, 0).unwrap();
        assert_eq!(count, 1);
        assert_eq!(rows.len(), 1, "one row for the one phrase occurrence: {rows:?}");
        assert_eq!(match_spans(&rows[0].snippet), vec!["ได้สดับ".to_string()], "{}", rows[0].snippet);
    }

    #[test]
    fn test_snippet_highlights_the_phrase_only() {
        let s = one_doc_searcher("th", "an7.54/th/test", THAI_PHRASE_TEXT);
        let (_, rows) = s.search_suttas_with_count("ได้สดับ", &SearchFilters::default(), 10, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(match_spans(&rows[0].snippet), vec!["ได้สดับ".to_string()], "{}", rows[0].snippet);
    }

    #[test]
    fn test_snippet_is_recentred_on_a_phrase_beyond_the_fragment() {
        // Many lone parts first (never next to each other: `ได้ สดับ` is an
        // occurrence of the phrase), then filler, then the phrase: Tantivy's
        // fragment is at the start and holds no occurrence of the phrase.
        let lone = "ได้ ไป สดับ ".repeat(30);
        let filler = "ไป มา ".repeat(80);
        let text = format!("{lone}{filler}ข้าพเจ้าได้สดับมาอย่างนี้");
        let s = one_doc_searcher("th", "an7.54/th/test", &text);
        let (_, rows) = s.search_suttas_with_count("ได้สดับ", &SearchFilters::default(), 10, 0).unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(match_spans(&rows[0].snippet), vec!["ได้สดับ".to_string()], "{}", rows[0].snippet);
    }

    #[test]
    fn test_quoted_pali_phrase_never_highlights_a_lone_word() {
        let text = "tena kho pana samayena me bhagavā. evaṁ me sutaṁ ekaṁ samayaṁ.";
        let s = one_doc_searcher("pli", "dn1/pli/test", text);

        let on = SearchFilters { show_all_snippets: true, ..SearchFilters::default() };
        let (_, rows) = s.search_suttas_with_count(r#""evaṁ me sutaṁ""#, &on, 10, 0).unwrap();
        assert_eq!(rows.len(), 1, "no row for the lone 'me': {rows:?}");
        assert_eq!(match_spans(&rows[0].snippet), vec!["evaṁ me sutaṁ".to_string()], "{}", rows[0].snippet);

        let (_, rows) = s.search_suttas_with_count(r#""evaṁ me sutaṁ""#, &SearchFilters::default(), 10, 0).unwrap();
        assert_eq!(match_spans(&rows[0].snippet), vec!["evaṁ me sutaṁ".to_string()], "{}", rows[0].snippet);
    }

    #[test]
    fn test_tokenize_to_string_stem() {
        let (index, _reader) = create_test_index("pli");
        let result = FulltextSearcher::tokenize_to_string(&index, "pli_stem", "bhikkhūnaṁ dhammo").unwrap();
        assert_eq!(result, "bhikkhu, dhamma");
    }

    #[test]
    fn test_tokenize_to_string_normalize() {
        let (index, _reader) = create_test_index("pli");
        let result = FulltextSearcher::tokenize_to_string(&index, "pli_normalize", "bhikkhūnaṁ dhammo").unwrap();
        // normalize: lowercase + niggahita norm + ascii fold, but no stemming
        assert!(result.contains("bhikkhunam"));
        assert!(result.contains("dhammo"));
    }

    #[test]
    fn test_tokenize_to_string_unknown_tokenizer() {
        let (index, _reader) = create_test_index("pli");
        let result = FulltextSearcher::tokenize_to_string(&index, "nonexistent", "test");
        assert!(result.is_err());
        assert!(result.unwrap_err().to_string().contains("not registered"));
    }

    /// Words with inner slashes, and a lone slash between spaces, are plain
    /// text to the query parser.
    #[test]
    fn test_query_parser_inner_slashes_are_text() {
        let (index, _reader) = create_test_index("pli");
        let content_field = index.schema().get_field("content").unwrap();
        let parser = QueryParser::for_index(&index, vec![content_field]);
        for query in ["mn1/pli/ms", "a / b", "and/or"] {
            assert!(parser.parse_query(query).is_ok(), "{query} should parse as text");
        }
    }

    /// Tantivy's grammar reads a word written `/…/` (then a space, `)`, `^`
    /// or the end) as a regex, which the parser rejects unless regexes are
    /// allowed. The pattern may contain spaces, so `a / b / c` is one too.
    #[test]
    fn test_query_parser_enclosing_slashes_are_a_regex() {
        let (index, _reader) = create_test_index("pli");
        let content_field = index.schema().get_field("content").unwrap();
        let parser = QueryParser::for_index(&index, vec![content_field]);
        for query in ["/dhamma/", "sati /dhamma/", "a / b / c"] {
            let err = parser.parse_query(query).err().unwrap_or_else(|| panic!("{query} should fail"));
            assert!(err.to_string().contains("Regex queries are not allowed"), "{query}: {err}");
        }
    }

    /// `normalize_fulltext_query()` removes the slashes the grammar would read
    /// as a regex, so these queries search their words as before.
    #[test]
    fn test_normalized_slash_queries_parse() {
        let (index, _reader) = create_test_index("pli");
        let content_field = index.schema().get_field("content").unwrap();
        let parser = QueryParser::for_index(&index, vec![content_field]);
        for query in ["/dhamma/", "sati /dhamma/", "a / b / c", "(/dhamma/)", "+/dhamma/ -/sati/", "\"/evaṁ me/\"", "a//b", "(a)/(b)"] {
            let normalized = crate::helpers::normalize_fulltext_query(query);
            assert!(parser.parse_query(&normalized).is_ok(), "{query} → {normalized} should parse");
        }
    }

    /// The parser removes a repeated word from the query (`a a` = `a`); the
    /// documents found stay the same.
    #[test]
    fn test_query_parser_repeated_word_finds_the_same_documents() {
        let schema = build_sutta_schema("pli");
        let index = Index::create_in_ram(schema.clone());
        register_tokenizers(&index, "pli");
        let uid = schema.get_field("uid").unwrap();
        let content = schema.get_field("content").unwrap();
        let mut writer = index.writer_with_num_threads(1, 15_000_000).unwrap();
        for (doc_uid, text) in [
            ("dummy-1", "dhammo desito"),
            ("dummy-2", "dhammaṁ dhammaṁ deseti"),
            ("dummy-3", "bhikkhave"),
        ] {
            writer.add_document(doc!(uid => doc_uid, content => text)).unwrap();
        }
        writer.commit().unwrap();
        let searcher = index.reader().unwrap().searcher();
        let parser = QueryParser::for_index(&index, vec![content]);

        let found = |query: &str| -> Vec<String> {
            let parsed = parser.parse_query(query).unwrap();
            let top = searcher.search(&parsed, &TopDocs::with_limit(10).order_by_score()).unwrap();
            let mut uids: Vec<String> = top
                .iter()
                .map(|(_, addr)| {
                    let doc: tantivy::TantivyDocument = searcher.doc(*addr).unwrap();
                    doc.get_first(uid).and_then(|v| v.as_str()).unwrap().to_string()
                })
                .collect();
            uids.sort();
            uids
        };
        assert_eq!(found("dhamma"), vec!["dummy-1", "dummy-2"]);
        assert_eq!(found("dhamma dhamma"), found("dhamma"));
    }

    /// An in-RAM `pli` sutta index of 20 documents: `target_uid` with
    /// `target_text`, and 19 fillers of the same length. Only the target has
    /// source `ms` when `fillers_source` differs from it.
    fn create_filter_scoring_index(target_uid: &str, target_text: &str, fillers_source: &str) -> (Index, IndexReader) {
        let schema = build_sutta_schema("pli");
        let index = Index::create_in_ram(schema.clone());
        register_tokenizers(&index, "pli");
        let uid = schema.get_field("uid").unwrap();
        let source_uid = schema.get_field("source_uid").unwrap();
        let content = schema.get_field("content").unwrap();
        let content_exact = schema.get_field("content_exact").unwrap();
        let mut writer = index.writer_with_num_threads(1, 15_000_000).unwrap();
        writer
            .add_document(doc!(uid => target_uid, source_uid => "ms", content => target_text, content_exact => target_text))
            .unwrap();
        for i in 0..19 {
            let filler = "rūpaṁ vedanā saññā";
            writer
                .add_document(doc!(uid => format!("dummy-filler-{i}"), source_uid => fillers_source, content => filler, content_exact => filler))
                .unwrap();
        }
        writer.commit().unwrap();
        let reader = index.reader().unwrap();
        (index, reader)
    }

    /// The merged order of several index folders is decided by the content
    /// match only. A filter term (`source_uid`) is frequent in one folder and
    /// rare in the other; scored, its BM25 amount would lift the rare
    /// folder's hit above a better content match in the other.
    #[test]
    fn test_filters_do_not_change_the_merged_order() {
        let mut sutta_indexes = HashMap::new();
        // Better content match (the word twice), filter term in every doc.
        sutta_indexes.insert("pli".to_string(), create_filter_scoring_index("dummy-better", "dhammo dhammo saññā", "ms"));
        // Weaker content match, filter term in one doc of twenty.
        sutta_indexes.insert("pli.other".to_string(), create_filter_scoring_index("dummy-weaker", "dhammo vedanā saññā", "cst"));
        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            counts: FulltextIndexCounts::default(),
        };

        let uids = |filters: &SearchFilters| -> Vec<String> {
            let (_, results) = searcher.search_suttas_with_count("dhamma", filters, 10, 0).unwrap();
            results.into_iter().map(|r| r.uid).collect()
        };

        let unfiltered = uids(&SearchFilters::default());
        assert_eq!(unfiltered, vec!["dummy-better", "dummy-weaker"]);

        let by_source = SearchFilters {
            source_uid: Some("ms".to_string()),
            source_include: true,
            ..SearchFilters::default()
        };
        assert_eq!(uids(&by_source), unfiltered, "the source filter changed the order");

        let by_source_and_uid = SearchFilters {
            uid_prefix: Some("dummy-".to_string()),
            ..by_source.clone()
        };
        assert_eq!(uids(&by_source_and_uid), unfiltered, "the uid filter changed the order");
    }

    /// A page is cut from the merged hits before its records are loaded: the
    /// pages of 10 records, put together, are the first 30 records of one
    /// page of 30 (same records, order, scores and snippets), every page
    /// reports the whole total of both folders, merged by score. With every
    /// snippet shown, each record of a page expands as on
    /// the single page.
    #[test]
    fn test_pages_are_cut_before_the_records_are_loaded() {
        let build = |prefix: &str, n: usize| -> (Index, IndexReader) {
            let schema = build_sutta_schema("pli");
            let index = Index::create_in_ram(schema.clone());
            register_tokenizers(&index, "pli");
            let uid = schema.get_field("uid").unwrap();
            let content = schema.get_field("content").unwrap();
            let content_exact = schema.get_field("content_exact").unwrap();
            let mut writer = index.writer_with_num_threads(1, 15_000_000).unwrap();
            for i in 0..n {
                // Different term frequencies and lengths, so the scores differ.
                let text = format!("{} {}", "dhammo ".repeat(1 + i % 4), "rūpaṁ ".repeat(i % 7));
                writer
                    .add_document(doc!(uid => format!("dummy-{prefix}-{i}"), content => text.clone(), content_exact => text))
                    .unwrap();
            }
            writer.add_document(doc!(uid => format!("dummy-{prefix}-other"), content => "vedanā", content_exact => "vedanā")).unwrap();
            writer.commit().unwrap();
            let reader = index.reader().unwrap();
            (index, reader)
        };
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert("pli".to_string(), build("a", 17));
        sutta_indexes.insert("pli.other".to_string(), build("b", 12));
        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            counts: FulltextIndexCounts::default(),
        };
        type Row = (String, String, Option<f32>, bool);
        let page = |filters: &SearchFilters, page_len: usize, page_num: usize| -> (usize, Vec<Row>) {
            let (total, results) = searcher.search_suttas_with_count("dhamma", filters, page_len, page_num).unwrap();
            (total, results.into_iter().map(|r| (r.uid, r.snippet, r.score, r.is_snippet)).collect())
        };

        let one_snippet = SearchFilters::default();
        let (total, single) = page(&one_snippet, 30, 0);
        assert_eq!(total, 29);
        assert_eq!(single.len(), 29);
        assert!(single.iter().all(|r| r.1.contains("class='match'")), "every record has a highlighted snippet");
        assert!(single.windows(2).all(|w| w[0].2 >= w[1].2), "ordered by score");
        assert_eq!(single.iter().filter(|r| r.0.starts_with("dummy-a-")).count(), 17);
        assert_eq!(single.iter().filter(|r| r.0.starts_with("dummy-b-")).count(), 12);

        let mut paged: Vec<Row> = Vec::new();
        for page_num in 0..3 {
            let (page_total, rows) = page(&one_snippet, 10, page_num);
            assert_eq!(page_total, 29, "page {page_num}");
            paged.extend(rows);
        }
        assert_eq!(paged, single);
        assert!(page(&one_snippet, 10, 3).1.is_empty(), "no page past the last");

        let all_snippets = SearchFilters { show_all_snippets: true, ..SearchFilters::default() };
        let (_, single_all) = page(&all_snippets, 30, 0);
        let mut paged_all: Vec<Row> = Vec::new();
        for page_num in 0..3 {
            paged_all.extend(page(&all_snippets, 10, page_num).1);
        }
        assert_eq!(paged_all, single_all);
        assert!(single_all.iter().all(|r| r.3), "expanded rows are flagged is_snippet");
    }

    /// A typed query is parsed leniently: the part the grammar cannot read is
    /// dropped and the rest is searched (the strict parser failed the whole
    /// query, and the folder returned nothing). `+`, `-` and `"…"` keep their
    /// meaning. The queries go through `normalize_fulltext_query()` first, as
    /// in `SearchQueryTask`.
    #[test]
    fn test_awkward_queries_are_parsed_leniently() {
        let schema = build_sutta_schema("pli");
        let index = Index::create_in_ram(schema.clone());
        register_tokenizers(&index, "pli");
        let uid = schema.get_field("uid").unwrap();
        let content = schema.get_field("content").unwrap();
        let content_exact = schema.get_field("content_exact").unwrap();
        let mut writer = index.writer_with_num_threads(1, 15_000_000).unwrap();
        for (doc_uid, text) in [
            ("dummy-1", "evaṁ me sutaṁ dhammo"),
            ("dummy-2", "sati bhikkhave"),
            ("dummy-3", "dhammo sati"),
            ("dummy-4", "rūpaṁ vedanā"),
        ] {
            writer.add_document(doc!(uid => doc_uid, content => text, content_exact => text)).unwrap();
        }
        writer.commit().unwrap();
        let reader = index.reader().unwrap();
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert("pli".to_string(), (index, reader));
        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            counts: FulltextIndexCounts::default(),
        };
        let found = |query: &str| -> Vec<String> {
            let normalized = crate::helpers::normalize_fulltext_query(query);
            let (total, results) = searcher.search_suttas_with_count(&normalized, &SearchFilters::default(), 10, 0).unwrap();
            let mut uids: Vec<String> = results.into_iter().map(|r| r.uid).collect();
            assert_eq!(total, uids.len(), "{query}");
            uids.sort();
            uids
        };
        for (query, expected) in [
            // Strict-valid queries, unchanged.
            ("dhamma sati", vec!["dummy-1", "dummy-2", "dummy-3"]),
            ("+dhamma -sati", vec!["dummy-1"]),
            ("\"evaṁ me sutaṁ\"", vec!["dummy-1"]),
            ("-dhamma", vec!["dummy-2", "dummy-4"]),
            // Syntax errors: the unreadable part is dropped.
            ("\"evaṁ me sutaṁ", vec!["dummy-1"]),
            ("evaṁ me sutaṁ\"", vec!["dummy-1"]),
            ("(dhamma", vec!["dummy-1", "dummy-3"]),
            ("dhamma)", vec!["dummy-1", "dummy-3"]),
            ("dhamma +", vec!["dummy-1", "dummy-3"]),
            ("+ dhamma", vec!["dummy-1", "dummy-3"]),
            ("dhamma --sati", vec!["dummy-1"]),
            ("dhamma\\", vec!["dummy-1", "dummy-3"]),
            // A word read as an unknown field matches nothing, without an error.
            ("sn12:2", vec![]),
            ("+", vec![]),
        ] {
            assert_eq!(found(query), expected, "{query}");
        }
    }

    /// The debug report parses as the search does and names the ignored part.
    #[test]
    fn test_debug_query_names_the_ignored_part() {
        let (index, reader) = create_test_index("pli");
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert("pli".to_string(), (index, reader));
        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            counts: FulltextIndexCounts::default(),
        };
        let result = searcher.debug_query("(jarāmaraṇaṁ", &SearchFilters::default()).unwrap();
        let err = result.parse_error.expect("the ignored part is reported");
        assert!(err.starts_with("Part of the query was ignored: "), "{err}");
        assert!(result.debug_text.contains("Parsed query (content):\n"), "{}", result.debug_text);
        assert!(searcher.debug_query("jarāmaraṇaṁ", &SearchFilters::default()).unwrap().parse_error.is_none());
    }

    #[test]
    fn test_debug_query_basic() {
        let (index, reader) = create_test_index("pli");
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert("pli".to_string(), (index, reader));

        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            // These tests build a searcher by hand to exercise the search
            // methods; the open-time reporting counts are not what they are
            // about.
            counts: FulltextIndexCounts::default(),
        };

        let filters = SearchFilters {
            lang: None,
            lang_include: false,
            source_uid: None,
            source_include: false,
            nikaya_prefix: None,
            uid_prefix: None,
            uid_suffix: None,
            sutta_ref: None,
            include_cst_mula: true,
            include_cst_commentary: true,
            include_ms_mula: true,
            include_siam_mula: true,
            pali_edition: Default::default(),
            include_bold_definitions: true,
            dict_source_uids: None,
            show_all_snippets: false,
        };

        let result = searcher.debug_query("bhikkhave", &filters).unwrap();

        assert!(result.debug_text.contains("=== Language: pli ==="));
        assert!(result.debug_text.contains("Tokens (pli_stem):"));
        assert!(result.debug_text.contains("Tokens (pli_normalize):"));
        assert!(result.debug_text.contains("Parsed query (content):"));
        assert!(result.debug_text.contains("Parsed query (content_exact):"));
        assert!(result.debug_text.contains("Total docs in index: 1"));
        assert!(result.parse_error.is_none());
    }

    #[test]
    fn test_debug_query_invalid_query_partial_results() {
        let (index, reader) = create_test_index("pli");
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert("pli".to_string(), (index, reader));

        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            // These tests build a searcher by hand to exercise the search
            // methods; the open-time reporting counts are not what they are
            // about.
            counts: FulltextIndexCounts::default(),
        };

        let filters = SearchFilters {
            lang: None,
            lang_include: false,
            source_uid: None,
            source_include: false,
            nikaya_prefix: None,
            uid_prefix: None,
            uid_suffix: None,
            sutta_ref: None,
            include_cst_mula: true,
            include_cst_commentary: true,
            include_ms_mula: true,
            include_siam_mula: true,
            pali_edition: Default::default(),
            include_bold_definitions: true,
            dict_source_uids: None,
            show_all_snippets: false,
        };

        // An unbalanced quote is reported, and the rest of the report is still there
        let result = searcher.debug_query("\"unclosed quote", &filters).unwrap();

        // Tokens should still be present even if part of the query is ignored
        assert!(result.debug_text.contains("Tokens (pli_stem):"));
        assert!(result.debug_text.contains("Total docs in index: 1"));
        // Parse error should be reported
        assert!(result.parse_error.is_some());
    }

    #[test]
    fn test_debug_query_stemming_effect() {
        let (index, reader) = create_test_index("pli");
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert("pli".to_string(), (index, reader));

        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            // These tests build a searcher by hand to exercise the search
            // methods; the open-time reporting counts are not what they are
            // about.
            counts: FulltextIndexCounts::default(),
        };

        let filters = SearchFilters {
            lang: None,
            lang_include: false,
            source_uid: None,
            source_include: false,
            nikaya_prefix: None,
            uid_prefix: None,
            uid_suffix: None,
            sutta_ref: None,
            include_cst_mula: true,
            include_cst_commentary: true,
            include_ms_mula: true,
            include_siam_mula: true,
            pali_edition: Default::default(),
            include_bold_definitions: true,
            dict_source_uids: None,
            show_all_snippets: false,
        };

        // "bhikkhūnaṁ" should stem differently than normalize
        let result = searcher.debug_query("bhikkhūnaṁ", &filters).unwrap();
        assert!(result.debug_text.contains("Stemming effect: stemmed differs from exact"));
    }

    #[test]
    fn test_ascii_query_matches_pali_text() {
        // ASCII "bhikkhave" should match Pāli "bhikkhave" in the test document
        let (index, reader) = create_test_index("pli");
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert("pli".to_string(), (index, reader));

        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            // These tests build a searcher by hand to exercise the search
            // methods; the open-time reporting counts are not what they are
            // about.
            counts: FulltextIndexCounts::default(),
        };

        let filters = SearchFilters {
            lang: Some("pli".to_string()),
            lang_include: true,
            source_uid: None,
            source_include: false,
            nikaya_prefix: None,
            uid_prefix: None,
            uid_suffix: None,
            sutta_ref: None,
            include_cst_mula: true,
            include_cst_commentary: true,
            include_ms_mula: true,
            include_siam_mula: true,
            pali_edition: Default::default(),
            include_bold_definitions: true,
            dict_source_uids: None,
            show_all_snippets: false,
        };

        // "sattanam" is the ASCII-folded form of "sattānaṁ" in the test document.
        // The stemmer now operates on ASCII input, so it stems "sattanam" → "satta"
        // matching the indexed stem of "sattānaṁ" → fold → "sattanam" → stem → "satta".
        let (count, results) = searcher.search_suttas_with_count("sattanam", &filters, 10, 0).unwrap();
        assert!(count > 0, "ASCII query 'sattanam' should match Pāli 'sattānaṁ'");
        assert!(!results.is_empty());
        assert_eq!(results[0].uid, "sn12.2/pli/ms");
    }

    #[test]
    fn test_ascii_query_jaramaranam() {
        // "jaramaranam" should match "jarāmaraṇaṁ"
        let (index, reader) = create_test_index("pli");
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert("pli".to_string(), (index, reader));

        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            // These tests build a searcher by hand to exercise the search
            // methods; the open-time reporting counts are not what they are
            // about.
            counts: FulltextIndexCounts::default(),
        };

        let filters = SearchFilters {
            lang: Some("pli".to_string()),
            lang_include: true,
            source_uid: None,
            source_include: false,
            nikaya_prefix: None,
            uid_prefix: None,
            uid_suffix: None,
            sutta_ref: None,
            include_cst_mula: true,
            include_cst_commentary: true,
            include_ms_mula: true,
            include_siam_mula: true,
            pali_edition: Default::default(),
            include_bold_definitions: true,
            dict_source_uids: None,
            show_all_snippets: false,
        };

        let (count, results) = searcher.search_suttas_with_count("jaramaranam", &filters, 10, 0).unwrap();
        assert!(count > 0, "ASCII query 'jaramaranam' should match Pāli 'jarāmaraṇaṁ'");
        assert!(!results.is_empty());
    }

    #[test]
    fn test_ascii_query_with_declensions() {
        // "vinnanam" should match documents containing multiple declensions of viññāṇa
        let lang = "pli";
        let schema = build_sutta_schema(lang);
        let index = Index::create_in_ram(schema.clone());
        register_tokenizers(&index, lang);

        let mut writer = index.writer_with_num_threads(1, 15_000_000).unwrap();

        let uid = schema.get_field("uid").unwrap();
        let title = schema.get_field("title").unwrap();
        let language = schema.get_field("language").unwrap();
        let source_uid = schema.get_field("source_uid").unwrap();
        let sutta_ref = schema.get_field("sutta_ref").unwrap();
        let nikaya = schema.get_field("nikaya").unwrap();
        let content = schema.get_field("content").unwrap();
        let content_exact = schema.get_field("content_exact").unwrap();

        let text = "viññāṇaṁ viññāṇena viññāṇassa viññāṇānaṁ";
        writer
            .add_document(doc!(
                uid => "sn12.1/pli/ms",
                title => "Test",
                language => lang,
                source_uid => "ms",
                sutta_ref => "SN 12.1",
                nikaya => "sn",
                content => text,
                content_exact => text
            ))
            .unwrap();

        writer.commit().unwrap();

        let reader = index.reader().unwrap();
        let mut sutta_indexes = HashMap::new();
        sutta_indexes.insert("pli".to_string(), (index, reader));

        let searcher = FulltextSearcher {
            sutta_indexes,
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            // These tests build a searcher by hand to exercise the search
            // methods; the open-time reporting counts are not what they are
            // about.
            counts: FulltextIndexCounts::default(),
        };

        let filters = SearchFilters {
            lang: Some("pli".to_string()),
            lang_include: true,
            source_uid: None,
            source_include: false,
            nikaya_prefix: None,
            uid_prefix: None,
            uid_suffix: None,
            sutta_ref: None,
            include_cst_mula: true,
            include_cst_commentary: true,
            include_ms_mula: true,
            include_siam_mula: true,
            pali_edition: Default::default(),
            include_bold_definitions: true,
            dict_source_uids: None,
            show_all_snippets: false,
        };

        let (count, results) = searcher.search_suttas_with_count("vinnanam", &filters, 10, 0).unwrap();
        assert!(count > 0, "ASCII query 'vinnanam' should match documents with viññāṇa declensions");
        assert!(!results.is_empty());
    }

    #[test]
    fn test_debug_query_no_indexes() {
        let searcher = FulltextSearcher {
            sutta_indexes: HashMap::new(),
            dict_indexes: HashMap::new(),
            library_indexes: HashMap::new(),
            // These tests build a searcher by hand to exercise the search
            // methods; the open-time reporting counts are not what they are
            // about.
            counts: FulltextIndexCounts::default(),
        };

        let filters = SearchFilters {
            lang: None,
            lang_include: false,
            source_uid: None,
            source_include: false,
            nikaya_prefix: None,
            uid_prefix: None,
            uid_suffix: None,
            sutta_ref: None,
            include_cst_mula: true,
            include_cst_commentary: true,
            include_ms_mula: true,
            include_siam_mula: true,
            pali_edition: Default::default(),
            include_bold_definitions: true,
            dict_source_uids: None,
            show_all_snippets: false,
        };

        let result = searcher.debug_query("test", &filters).unwrap();
        assert_eq!(result.debug_text, "No sutta indexes available.");
        assert!(result.parse_error.is_none());
    }

    /// Build an in-memory sutta index containing one doc per uid in `uids`.
    /// Each doc carries the same content so a content match doesn't filter
    /// any out — the only differentiator is `uid` / `uid_rev`.
    fn create_uid_test_index(uids: &[&str]) -> (Index, IndexReader) {
        let lang = "en";
        let schema = build_sutta_schema(lang);
        let index = Index::create_in_ram(schema.clone());
        register_tokenizers(&index, lang);

        let mut writer = index.writer_with_num_threads(1, 15_000_000).unwrap();

        let uid_field = schema.get_field("uid").unwrap();
        let uid_rev_field = schema.get_field("uid_rev").unwrap();
        let title_field = schema.get_field("title").unwrap();
        let language_field = schema.get_field("language").unwrap();
        let source_uid_field = schema.get_field("source_uid").unwrap();
        let sutta_ref_field = schema.get_field("sutta_ref").unwrap();
        let nikaya_field = schema.get_field("nikaya").unwrap();
        let content_field = schema.get_field("content").unwrap();
        let content_exact_field = schema.get_field("content_exact").unwrap();

        for u in uids {
            let lower = u.to_lowercase();
            let rev: String = lower.chars().rev().collect();
            writer
                .add_document(doc!(
                    uid_field => *u,
                    uid_rev_field => rev.as_str(),
                    title_field => "T",
                    language_field => lang,
                    source_uid_field => "ms",
                    sutta_ref_field => "",
                    nikaya_field => "",
                    content_field => "lorem ipsum dolor sit amet",
                    content_exact_field => "lorem ipsum dolor sit amet",
                ))
                .unwrap();
        }
        writer.commit().unwrap();

        let reader = index.reader().unwrap();
        (index, reader)
    }

    #[test]
    fn test_add_uid_filters_prefix_and_suffix_exact() {
        // Mixed uids; only "an1.1/..." rows match prefix "an" AND suffix "1.1".
        let uids = [
            "an1.1/en/sujato",      // matches both
            "an1.1/pli/ms",         // suffix is "ms" — no
            "an1.10/en/sujato",     // prefix yes, suffix no
            "sn12.1/en/sujato",     // prefix no
            "an2.1/en/sujato",      // prefix yes, suffix no (ends in "sujato")
            "dn1.1/en/sujato",      // prefix no
        ];

        let (index, reader) = create_uid_test_index(&uids);
        let schema = index.schema();

        let filters = SearchFilters {
            lang: None,
            lang_include: false,
            source_uid: None,
            source_include: false,
            nikaya_prefix: None,
            uid_prefix: Some("an".to_string()),
            uid_suffix: Some("1.1".to_string()),
            sutta_ref: None,
            include_cst_mula: true,
            include_cst_commentary: true,
            include_ms_mula: true,
            include_siam_mula: true,
            pali_edition: Default::default(),
            include_bold_definitions: true,
            dict_source_uids: None,
            show_all_snippets: false,
        };

        // suffix "1.1" matches uids ending in "1.1" — only "an1.1/en/sujato" if we
        // require both prefix and suffix to apply to the uid as a whole. But our
        // suffix matches against the uid_rev — i.e. the original uid ends with
        // the suffix string. None of these uids actually *end* with "1.1"
        // (they end with "/sujato" etc.), so the right test suffix is one that
        // some uids actually end with. Adjust:
        let filters = SearchFilters {
            uid_suffix: Some("sujato".to_string()),
            ..filters
        };

        let mut subqueries: Vec<(Occur, Box<dyn tantivy::query::Query>)> = Vec::new();
        // Add a match-all so the BooleanQuery has a positive clause.
        subqueries.push((
            Occur::Must,
            Box::new(tantivy::query::AllQuery) as Box<dyn tantivy::query::Query>,
        ));
        FulltextSearcher::add_uid_filters(&mut subqueries, &filters, &schema, "uid", "uid_rev")
            .unwrap();
        let query = BooleanQuery::new(subqueries);

        let s = reader.searcher();
        let count = s.search(&query, &Count).unwrap();
        // prefix "an" AND suffix "sujato": an1.1/en/sujato, an1.10/en/sujato, an2.1/en/sujato
        assert_eq!(count, 3, "expected exactly the an*-prefixed, sujato-suffixed uids");
    }

    #[test]
    fn test_add_uid_filters_no_overmatch() {
        // raw uid field means a regex against the uid is anchored to the full
        // term, not against tokens — so "an" prefix must NOT match "san1.1".
        let uids = ["an1.1/en/sujato", "san1.1/en/sujato"];
        let (index, reader) = create_uid_test_index(&uids);
        let schema = index.schema();

        let filters = SearchFilters {
            lang: None,
            lang_include: false,
            source_uid: None,
            source_include: false,
            nikaya_prefix: None,
            uid_prefix: Some("an".to_string()),
            uid_suffix: None,
            sutta_ref: None,
            include_cst_mula: true,
            include_cst_commentary: true,
            include_ms_mula: true,
            include_siam_mula: true,
            pali_edition: Default::default(),
            include_bold_definitions: true,
            dict_source_uids: None,
            show_all_snippets: false,
        };

        let mut subqueries: Vec<(Occur, Box<dyn tantivy::query::Query>)> = Vec::new();
        subqueries.push((Occur::Must, Box::new(tantivy::query::AllQuery)));
        FulltextSearcher::add_uid_filters(&mut subqueries, &filters, &schema, "uid", "uid_rev")
            .unwrap();
        let query = BooleanQuery::new(subqueries);

        let count = reader.searcher().search(&query, &Count).unwrap();
        assert_eq!(count, 1, "prefix 'an' must not match 'san1.1/...'");
    }

    /// The uids left by `add_sutta_filters` on an index holding one doc per
    /// `(uid, source_uid)`, with `is_commentary` read from the uid as the
    /// indexer reads it.
    fn uids_after_sutta_filters(docs: &[(&str, &str)], filters: &SearchFilters) -> Vec<String> {
        uids_after_sutta_filters_with_twins(docs, &[], filters)
    }

    /// As `uids_after_sutta_filters`, with `has_other_edition` true for the
    /// uids in `twins`.
    fn uids_after_sutta_filters_with_twins(docs: &[(&str, &str)], twins: &[&str], filters: &SearchFilters) -> Vec<String> {
        let schema = build_sutta_schema("en");
        let index = Index::create_in_ram(schema.clone());
        register_tokenizers(&index, "en");

        let mut writer = index.writer_with_num_threads(1, 15_000_000).unwrap();
        let uid_field = schema.get_field("uid").unwrap();
        let source_uid_field = schema.get_field("source_uid").unwrap();
        let is_mula_field = schema.get_field("is_mula").unwrap();
        let is_commentary_field = schema.get_field("is_commentary").unwrap();
        let has_other_edition_field = schema.get_field("has_other_edition").unwrap();

        for (uid, source_uid) in docs {
            let before_first_slash = uid.split('/').next().unwrap();
            let is_commentary = before_first_slash.contains(".att") || before_first_slash.contains(".tik");
            writer
                .add_document(doc!(
                    uid_field => *uid,
                    source_uid_field => *source_uid,
                    is_mula_field => !is_commentary,
                    is_commentary_field => is_commentary,
                    has_other_edition_field => twins.contains(uid),
                ))
                .unwrap();
        }
        writer.commit().unwrap();

        let mut subqueries: Vec<(Occur, Box<dyn tantivy::query::Query>)> = Vec::new();
        subqueries.push((Occur::Must, Box::new(tantivy::query::AllQuery)));
        FulltextSearcher::add_sutta_filters(&mut subqueries, filters, &schema).unwrap();
        let query = BooleanQuery::new(subqueries);

        let searcher = index.reader().unwrap().searcher();
        let top_docs = searcher.search(&query, &TopDocs::with_limit(docs.len()).order_by_score()).unwrap();
        let mut uids: Vec<String> = top_docs
            .into_iter()
            .map(|(_score, address)| {
                let stored: tantivy::TantivyDocument = searcher.doc(address).unwrap();
                stored.get_first(uid_field).and_then(|v| v.as_str()).unwrap().to_string()
            })
            .collect();
        uids.sort();
        uids
    }

    fn cst_filters(include_cst_mula: bool, include_cst_commentary: bool) -> SearchFilters {
        SearchFilters {
            lang: None,
            lang_include: false,
            source_uid: None,
            source_include: false,
            nikaya_prefix: None,
            uid_prefix: None,
            uid_suffix: None,
            sutta_ref: None,
            include_cst_mula,
            include_cst_commentary,
            include_ms_mula: true,
            include_siam_mula: true,
            pali_edition: Default::default(),
            include_bold_definitions: true,
            dict_source_uids: None,
            show_all_snippets: false,
        }
    }

    const CST_FILTER_DOCS: [(&str, &str); 6] = [
        ("mn1.att/en/opentipitaka", "opentipitaka"),
        ("mn1.att/pli/cst", "cst"),
        ("mn1.tik/en/opentipitaka", "opentipitaka"),
        ("mn1/en/opentipitaka", "opentipitaka"),
        ("mn1/en/sujato", "sujato"),
        ("mn1/pli/cst", "cst"),
    ];

    /// Two texts in both editions, one in MS only, one in CST only, and an
    /// English translation.
    const EDITION_DOCS: [(&str, &str); 7] = [
        ("an5.303-1152/pli/cst", "cst"),
        ("an5.303/pli/ms", "ms"),
        ("mn1/en/sujato", "sujato"),
        ("mn1/pli/cst", "cst"),
        ("mn1/pli/ms", "ms"),
        ("thag1.1/pli/ms", "ms"),
        ("vin01m.mul0.xml/pli/cst", "cst"),
    ];
    const EDITION_TWINS: [&str; 4] = ["an5.303-1152/pli/cst", "an5.303/pli/ms", "mn1/pli/cst", "mn1/pli/ms"];

    fn edition_filters(pali_edition: PaliEditionPreference, include_cst_mula: bool) -> SearchFilters {
        SearchFilters { pali_edition, ..cst_filters(include_cst_mula, true) }
    }

    #[test]
    fn test_ms_preference_hides_the_cst_twins() {
        let uids = uids_after_sutta_filters_with_twins(&EDITION_DOCS, &EDITION_TWINS, &edition_filters(PaliEditionPreference::Ms, true));
        assert_eq!(uids, ["an5.303/pli/ms", "mn1/en/sujato", "mn1/pli/ms", "thag1.1/pli/ms", "vin01m.mul0.xml/pli/cst"]);
    }

    #[test]
    fn test_cst_preference_hides_the_ms_twins() {
        let uids = uids_after_sutta_filters_with_twins(&EDITION_DOCS, &EDITION_TWINS, &edition_filters(PaliEditionPreference::Cst, true));
        assert_eq!(uids, ["an5.303-1152/pli/cst", "mn1/en/sujato", "mn1/pli/cst", "thag1.1/pli/ms", "vin01m.mul0.xml/pli/cst"]);
    }

    #[test]
    fn test_both_preference_hides_nothing() {
        let uids = uids_after_sutta_filters_with_twins(&EDITION_DOCS, &EDITION_TWINS, &edition_filters(PaliEditionPreference::Both, true));
        assert_eq!(uids.len(), EDITION_DOCS.len());
    }

    /// With CST mūla excluded, the `cst` preference does not hide the MS twins:
    /// the exclusion alone decides.
    #[test]
    fn test_preference_is_inert_when_cst_mula_is_excluded() {
        let uids = uids_after_sutta_filters_with_twins(&EDITION_DOCS, &EDITION_TWINS, &edition_filters(PaliEditionPreference::Cst, false));
        assert_eq!(uids, ["an5.303/pli/ms", "mn1/en/sujato", "mn1/pli/ms", "thag1.1/pli/ms"]);
    }

    /// An index built before `has_other_edition` existed: the clause is
    /// skipped, both editions are returned, and the filters do not fail.
    #[test]
    fn test_index_without_has_other_edition_shows_both_editions() {
        let mut builder = tantivy::schema::Schema::builder();
        let raw = tantivy::schema::STRING | tantivy::schema::STORED;
        let uid_field = builder.add_text_field("uid", raw.clone());
        builder.add_text_field("uid_rev", raw.clone());
        let source_uid_field = builder.add_text_field("source_uid", raw);
        let is_mula_field = builder.add_bool_field("is_mula", tantivy::schema::INDEXED | tantivy::schema::STORED);
        let is_commentary_field = builder.add_bool_field("is_commentary", tantivy::schema::INDEXED | tantivy::schema::STORED);
        let schema = builder.build();

        let index = Index::create_in_ram(schema.clone());
        let mut writer = index.writer_with_num_threads(1, 15_000_000).unwrap();
        for (uid, source_uid) in EDITION_DOCS {
            writer
                .add_document(doc!(
                    uid_field => uid,
                    source_uid_field => source_uid,
                    is_mula_field => true,
                    is_commentary_field => false,
                ))
                .unwrap();
        }
        writer.commit().unwrap();

        let mut subqueries: Vec<(Occur, Box<dyn tantivy::query::Query>)> = Vec::new();
        subqueries.push((Occur::Must, Box::new(tantivy::query::AllQuery)));
        FulltextSearcher::add_sutta_filters(&mut subqueries, &edition_filters(PaliEditionPreference::Ms, true), &schema).unwrap();
        let count = index.reader().unwrap().searcher().search(&BooleanQuery::new(subqueries), &Count).unwrap();
        assert_eq!(count, EDITION_DOCS.len());
    }

    #[test]
    fn test_commentary_filter_covers_the_opentipitaka_english() {
        let uids = uids_after_sutta_filters(&CST_FILTER_DOCS, &cst_filters(true, false));
        assert_eq!(uids, ["mn1/en/opentipitaka", "mn1/en/sujato", "mn1/pli/cst"]);
    }

    /// A Dhammapada vagga and its commentary, each in CST Pāli and in a
    /// translation whose source is neither `cst` nor `opentipitaka`.
    const DHP_FILTER_DOCS: [(&str, &str); 4] = [
        ("dhp21-32.att/en/anandajoti", "anandajoti"),
        ("dhp21-32.att/pli/cst", "cst"),
        ("dhp21-32/en/anandajoti", "anandajoti"),
        ("dhp21-32/pli/cst", "cst"),
    ];

    #[test]
    fn test_commentary_filter_covers_every_source() {
        let uids = uids_after_sutta_filters(&DHP_FILTER_DOCS, &cst_filters(true, false));
        assert_eq!(uids, ["dhp21-32/en/anandajoti", "dhp21-32/pli/cst"]);
    }

    /// A Jātaka and its commentary, in CST Pāli and in translations.
    const JA_FILTER_DOCS: [(&str, &str); 4] = [
        ("ja62.att/en/anandajoti", "anandajoti"),
        ("ja62.att/pli/cst", "cst"),
        ("ja62/en/sujato", "sujato"),
        ("ja62/pli/cst", "cst"),
    ];

    #[test]
    fn test_commentary_filter_covers_the_jataka_commentary() {
        let uids = uids_after_sutta_filters(&JA_FILTER_DOCS, &cst_filters(true, false));
        assert_eq!(uids, ["ja62/en/sujato", "ja62/pli/cst"]);
        let uids = uids_after_sutta_filters(&JA_FILTER_DOCS, &cst_filters(true, true));
        assert_eq!(uids.len(), JA_FILTER_DOCS.len());
    }

    #[test]
    fn test_commentary_filter_on_keeps_every_dhammapada_record() {
        let uids = uids_after_sutta_filters(&DHP_FILTER_DOCS, &cst_filters(true, true));
        assert_eq!(uids.len(), DHP_FILTER_DOCS.len());
    }

    #[test]
    fn test_mula_filter_hides_only_the_cst_dhammapada_vagga() {
        let uids = uids_after_sutta_filters(&DHP_FILTER_DOCS, &cst_filters(false, true));
        assert_eq!(uids, ["dhp21-32.att/en/anandajoti", "dhp21-32.att/pli/cst", "dhp21-32/en/anandajoti"]);
    }

    #[test]
    fn test_mula_filter_leaves_the_opentipitaka_english() {
        let uids = uids_after_sutta_filters(&CST_FILTER_DOCS, &cst_filters(false, true));
        assert_eq!(
            uids,
            [
                "mn1.att/en/opentipitaka",
                "mn1.att/pli/cst",
                "mn1.tik/en/opentipitaka",
                "mn1/en/opentipitaka",
                "mn1/en/sujato",
            ]
        );
    }
}
