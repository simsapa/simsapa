# Tasks: Thai fulltext analyzer v2 (`th_seg2_*`, `pli_thai2_*`)

PRD: `tasks/2026-12-01-100228-prd---thai-fulltext-analyzer-v2.md`

**Version names (decided, maintainer 2026-12-01):** v2 ships under new names,
`th_seg2_*` / `pli_thai2_*`. The v1 names `th_seg1_*` / `pli_thai1_*` stay
registered with their current behaviour. No published build had v1 (v1.3.4,
`29e664c0`, predates `fe669c45`). The new names were still chosen so that the
v1 dist indexes keep searching correctly until the re-bootstrap, the
schema-mismatch rebuild sees a different schema, and the bench can compare
the two versions.

## Relevant Files

- `backend/Cargo.toml` - `tantivy = "0.25"` → `"0.27"` (task 0.0; only `backend` names it directly).
- `backend/Cargo.lock`, `api/Cargo.lock`, `bridges/Cargo.lock`, `bootstrap_cli/Cargo.lock`, `backend_cli/Cargo.lock` - Each crate has its own lock file with `tantivy 0.25.0`; each is updated (task 0.0).
- `backend/src/search/lenient_directory.rs` - The app's `Directory` wrapper; compiled unchanged with 0.27.
- `backend/src/search/searcher.rs` (task 0.0) - `TopDocs::with_limit(n)` is no longer a `Collector` in 0.27: `.order_by_score()` added (same order, ties by doc id). Query-parser regression tests (inner slashes, `/…/` as a regex, repeated words, normalized slash queries).
- `backend/tests/test_search.rs` - `.order_by_score()` on its two `TopDocs`.
- `backend/src/helpers.rs` - `normalize_fulltext_query()` removes a `/` at a word's edge (`remove_edge_slashes()`), so 0.27 never parses `/dhamma/` as a regex; tests.
- `docs/pali-sandhi-and-quote-marks.md` - The fulltext query row names the slash rule.
- `backend/src/search/searcher.rs` (task A) - `filter_clause()`: every required filter is a `ConstScoreQuery(…, 0.0)`; `search_indexes()` slices the merged hits before `load_result()` loads only the page's records; `parse_lenient()`; tests `test_filters_do_not_change_the_merged_order`, `test_pages_are_cut_before_the_records_are_loaded`, `test_awkward_queries_are_parsed_leniently`, `test_debug_query_names_the_ignored_part`.
- `backend/tests/data/fulltext_search_so_ce_evam_vadeyya.json` - Regenerated (task A.1): the test's `source = ms` filter no longer scores, so every score is 1.0337 lower; total, uids, order and snippets unchanged.
- `backend/src/lib.rs` - `fulltext_searcher_generation()`, changed on every searcher open and close (task A).
- `bridges/src/sutta_bridge.rs` - The result-cache keys hold the searcher generation (task A).
- `docs/search-snippet-highlight-pipeline.md`, `docs/README.md` - Filters never score; slice first, then load; lenient query parsing; the generation in the cache keys (task A).
- `docs/pali-sandhi-and-quote-marks.md`, `docs/simsapa-cli-and-localhost-api.md` - The fulltext query is parsed leniently (task A).
- `backend/src/helpers.rs` (task A) - `sn12:2` / `SN12:2` added to the reference-to-uid test.
- `backend/src/search/thai_segmenter.rs` - The newmm tokenizer (`ThaiSeg1Tokenizer`, `seg1_word_ranges()`). Gets the v2 tokenizer: the fold pre-pass with an offset map (FR-2), the phinthu removal for `content` (FR-6.1), the whole-token Pāli words for `content_exact` (FR-6.2) and the compound splitting (FR-1). Unit tests in the same file.
- `backend/src/search/thai_fold.rs` - **New** (task 2.0). `thai_fold()`, `FoldedText` (folded text + `to_original` byte map), `FoldOptions`, the `THAI_PUA_FOLDS` table (U+F700–U+F71A, the legacy Windows Thai font layout; only U+F700 occurs in the dist data, Mahamakut 828). Not called yet. Unit tests in the same file.
- `backend/src/search/mod.rs` - Declares `thai_fold` (task 2.0).
- `PROJECT_MAP.md` (task 2.0) - `thai_fold.rs` listed.
- `backend/src/search/thai_segmenter.rs` (task 3.0) - `is_thai_script_pali_word()`, `SplitRule` (`min_part_chars`, `never_split`; `SplitRule::PLAIN`), `split_compound()` (fewest dictionary words, the whole token never a tiling, no part starts with a combining mark, ties by the longest first part), `SEG1_WORD_SET` (a `HashSet` of the `th_seg1` lists, no second trie). Not called yet.
- `backend/src/search/thai_fold.rs` (task 3.0) - `is_thai_combining_mark()` shared with the segmenter (`pub(crate)`).
- `backend/src/search/siam_rath_terms.rs` - **New** (task 4.0). The S-2 candidates `pali_thai_token_a/b/c/d()` and `skeleton_fold()`; Latin-letter tokens and punctuation-only tokens give `None`. Task 6.1 keeps only the chosen one. Unit tests in the same file.
- `backend/src/search/mod.rs` (task 4.0) - Declares `siam_rath_terms`.
- `backend/src/search/thai_segmenter.rs` (task 5.3c) - `SplitRule` gets `never_part` and `short_parts` (the two `min3-rec` lists), with tests.
- `backend/examples/thai_analyzer_bench.rs` (task 5.3b, 5.3c) - `--mbu`: the Mahamakut routing measurement (Pāli terms in a separate field, the joined-chunk cut-out); the `min3-rec-lists` candidate with the draft lists; `s1_word_freq.tsv`, part frequencies in `s1_split_words_*.tsv`, `s1_short_part_candidates.tsv`.
- `backend/src/search/siam_rath_terms.rs` (task 5.3a) - Candidate E `pali_thai_token_e()` and `skeleton_fold_diacritics()` (the fold before ASCII folding), with tests.
- `backend/examples/thai_analyzer_bench.rs` (task 5.3a) - S-2 runs E too; the merged-pair sample shows, for each A-term, its most frequent token that has the joined term.
- `backend/src/search/thai_words/` - The pinned word lists and their README. Task 6.2: `th_seg2_never_part.txt` and `th_seg2_short_parts.txt` (the two `min3-rec` lists), pinned in `test_thai_word_lists_are_pinned`; the README describes the split rule and the new-name rule for every list and the fold table.
- `backend/src/search/thai_segmenter.rs` (task 6.0) - `split_compound_recursive()`, `th_seg2_split_rule()`, `th_seg2_content_ranges()`, `th_seg2_exact_ranges()`, `ThaiSeg2ContentTokenizer`, `ThaiSeg2ExactTokenizer`; `SplitRule::never_split` removed. Tests for the rule, the ranges and the original-text offsets.
- `backend/src/search/siam_rath_terms.rs` (task 6.0) - Only candidate E is left, as `pali_thai_term()`; `pali_thai_exact_token()`, `siam_rath_word_runs()`, `PaliThai2ContentTokenizer`, `PaliThai2ExactTokenizer` (a dropped run leaves a position hole, as `ฯ` did in v1).
- `backend/src/search/thai_fold.rs` (task 6.2) - `test_thai_pua_fold_table_is_pinned`.
- `backend/src/search/tokenizer.rs` (task 6.0) - `TH_SEG2_*`, `PLI_THAI2_*` registered on every index; `analyzer_set_for_target()` returns them; tests through the registered names.
- `backend/tests/test_thai_fulltext.rs` (task 6.0) - v2 folder analyzers; compound parts, folds and phinthu through a real index; Siam Rath stemming, phinthu and Roman queries; whole word ranked above a compound part; snippet offsets after `ํา` / Thai digits; v1 indexes still search; a `th_stem` or `th_seg1` folder is replaced by the v2 build.
- `backend/src/helpers.rs` (task 6.9) - `test_normalize_fulltext_query_passes_thai_through`.
- `backend/examples/thai_analyzer_bench.rs` (task 6.1) - S-1 candidates without the never-split rules, the production rule as `th_seg2`; S-2 compares v1 with `pli_thai2` (`pali_thai_term()`); the merged-pair sample (against A) removed.
- `backend/src/search/phrase_highlight.rs`, `backend/src/search/searcher.rs` (task 6.0) - Comments name the v2 analyzers.
- `PROJECT_MAP.md` (task 6.0) - The Thai analyzers entry describes v2.
- `backend/src/search/tokenizer.rs` - Analyzer names, `analyzer_set_for_target()`, `register_versioned_analyzers()`, `register_tokenizers()`. Registers the v2 names; the analyzer set is extended to dictionary and library schemas (FR-4). Unit tests in the same file.
- `backend/src/search/schema.rs` - `build_sutta_schema_with()`, `build_dict_schema()`, `build_library_schema()` (FR-4).
- `backend/src/search/indexer.rs` - `open_or_create_index()`, the "built with another schema, rebuild from empty" path of `build_sutta_index_cancellable()` (to repeat for dictionary and library indexes, including the incremental dictionary import paths), `INDEX_VERSION` (FR-7.4).
- `backend/src/search/searcher.rs` - `field_tokenizer_name()`, `debug_query()` (FR-8), the snippet ranges; the dual-field query (`content` Must, `content_exact` Should ×2) that FR-1.3 relies on.
- `backend/src/search/phrase_highlight.rs` - **New** (task B). Query patterns (a whole phrase, not single terms) and their ranges in a text, for the snippet and all-snippets highlights.
- `backend/src/search/searcher.rs` (task B) - `render_snippet()`, `expand_doc_occurrences()`, `enumerate_match_ranges()` (replaced), `search_indexes()` (patterns built once per folder per page).
- `backend/src/search/mod.rs` - Declares `phrase_highlight` (task B).
- `backend/tests/data/fulltext_search_so_ce_evam_vadeyya.json` - Regenerated (task B.4): only `snippet_html` changed, `"so ce"` is one span and a lone `so` is no longer highlighted.
- `bridges/assets/qml/FulltextResults.qml` - `derive_find_query()` reads the first match span; unchanged by task B, but its result improves (the span is the whole phrase).
- `docs/search-snippet-highlight-pipeline.md` (task B) - §3 table, §5 steps 3–4 (patterns, re-windowing, fallback, cost), §7 (`find_query` reads a whole pattern), §10.
- `docs/README.md`, `PROJECT_MAP.md` (task B) - Fulltext highlights by whole patterns; `phrase_highlight.rs` listed.
- `backend/src/thai_pali.rs` - `thai_pali_to_roman()`, a candidate step of FR-5 (one copy shared with the parser by `#[path]`; std-only; never add a source correction).
- `backend/src/helpers.rs` - `normalize_fulltext_query()`: check that nothing in it changes Thai text before the analyzer.
- `backend/examples/thai_analyzer_bench.rs` - **New** (task 5.1). The S-1 / S-2 measurement harness (the §8.1 method of `docs/thai-tipitaka-bundle.md`, extended with wrong hits, whole-word / compound-part matches and phinthu-less queries), reading the dist database read-only. S-1 candidates: `v1`, `v2-whole`, `plain`, `plain-rec` (each part split again), `min2`, `min3`, `never`, `never-rec`; real Tantivy indexes per candidate for build time, size, latency and the top-10 order. S-2: v1 and A–D, merged-pair sample (seed 42), Roman queries. Also `min3-rec`, `min4-rec`, and `s1_split_words*.tsv` (every word a recursive rule splits, by frequency).
- `backend/examples/thai_analyzer_bench_wrong_hits.tsv` - **New** (task 5.1). The hand list of wrong hits (query, containing word); its containing words are also the never-split list of the `never*` candidates.
- `backend/tests/test_thai_fulltext.rs` - Existing Thai fulltext tests (folders, legacy index replaced, snippet highlight). Extended for v2, the dictionary and library indexes, and Roman queries not matching Siam Rath.
- `backend/tests/test_thai_search_options.rs` - Existing Siam Rath include-option tests; must still pass unchanged (FR-5.3).
- `backend/src/thai_pua.rs` - **New** (task 9.2). `THAI_PUA_FOLDS` and `thai_pua_standard()`, std-only, moved out of `thai_fold.rs` (which re-exports it; the pin test stays there) so the parser includes the same table by `#[path]`.
- `bootstrap-assets-resources/thai-tipitaka/thai-tipitaka-parser/` (its own git repo) - FR-3: map the private-use glyph variants, report them (`src/layout.rs` / `src/parse.rs`, `src/report.rs`, its `docs/`).
- `docs/thai-tipitaka-bundle.md` - §1 (FR-3), §7, §8 (v2 analyzers, measurements, chosen rules).
- `docs/fulltext-index-storage-and-file-locking.md` - §2 verified against 0.27 (lock-site lines); later the `INDEX_VERSION` bump.
- `docs/README.md` - The fulltext doc's summary names the 0.27 lock-site lines.
- `CLAUDE.md`, `PROJECT_MAP.md` - Only if a rule or a file listing changes.

### Notes

- Backend tests: `cd backend && cargo test <name>`. They run against the dist database; tests here only read it. A full fresh `cargo test` with debug info fills the disk: use `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`, inside a memory-capped `systemd-run` scope, after checking for language servers (global instructions).
- Real-data tests and the bench are `#[ignore]` / examples, run by hand.
- **Never change the analyzer behind a name** (§8.3): v1 names stay registered and behave exactly as now.
- Timing-assertion failures in `cargo test` are known drift, not regressions.
- `INDEX_VERSION` is the index schema guard, not a release version, and the fulltext doc requires bumping it with a schema change. Still, ask the maintainer before the commit that bumps it.
- Never commit any `*.sqlite3`.

## Instructions for Completing Tasks

**IMPORTANT:** As you complete each task, you must check it off in this markdown file by changing `- [ ]` to `- [x]`. This helps track progress and ensures you don't skip any steps.

Example:
- `- [ ] 1.1 Read file` → `- [x] 1.1 Read file` (after completing)

Update the file after completing each sub-task, not just after completing an entire parent task.


## Tasks

- [ ] 0.0 Upgrade Tantivy 0.25.0 → 0.27.0 (PRD "Prerequisite: Tantivy 0.25 → 0.27")

  **Spec:**
  - Its own commit, with no analyzer change, so a search regression can be told from the Thai work.
  - The index format is unchanged (`INDEX_FORMAT_VERSION` 7 in both), so the existing indexes open in 0.27: no re-index, no `INDEX_VERSION` bump for this task.
  - Expected code changes: none, or only in `lenient_directory.rs` (`WritePtr` is now `BufWriter<Box<dyn TerminatingWrite + Send + Sync>>`). Fix whatever the compiler reports; do not change behaviour.
  - This is a heavy job: the manifest edit makes rust-analyzer re-analyse, and every crate that depends on `backend` rebuilds Tantivy. Follow the global rules: check for language servers (whose they are), memory and disk space on `~/prods`, and run every build in a memory-capped `systemd-run` scope with limited jobs. Warn the maintainer before the manifest edit.
  - Depends on: nothing. Blocks every other group.

  - [x] 0.1 Warn the maintainer, check language servers, `free -h` and `df -h .` in `backend/`.
  - [x] 0.2 Set `tantivy = "0.27"` in `backend/Cargo.toml`; run `cargo update -p tantivy` in `backend`, `api`, `bridges`, `bootstrap_cli` and `backend_cli` (capped). Check each `Cargo.lock` names `tantivy 0.27.0` and that no other crate moved more than Tantivy's own dependencies (`git diff --stat` on the locks; review new crates such as `frostem`).
  - [x] 0.3 Build `backend` and fix compile errors, if any (expected: none, or the `WritePtr` type in `lenient_directory.rs`).
  - [x] 0.4 Query-parser regression tests (in `backend/src/search/searcher.rs` tests or `backend/tests/`): a query `mn1/pli/ms` and `a / b` parses as before; a query `/dhamma/` (enclosing slashes) now errors with "Regex queries are not allowed" in raw Tantivy. Decide with the maintainer whether `normalize_fulltext_query()` strips the enclosing slashes so it keeps working; implement and test that. Also: a repeated word (`dhamma dhamma`) still finds the same documents.
  - [x] 0.5 Run the lenient-directory tests (`lenient_directory.rs`, `backend/tests/test_lenient_directory_benchmark.rs`) and the Thai fulltext tests (`test_thai_fulltext.rs`, `test_thai_search_options.rs`) against existing indexes built with 0.25: they must open and search unchanged.
  - [x] 0.6 `make rust-test` (capped, debug info off: `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0`), `make build -B`. Timing-assertion failures are known drift; anything else is a regression to investigate.
  - [x] 0.7 Compare search results before and after on the dist indexes: run a fixed query list (Pāli, English, Thai; the §8.1 list) with `simsapa search` built from 0.25 (before the change) and 0.27, and diff the result uids and counts. Expected differences: scores of queries that repeat a word (0.26 deduplication). Any other difference is investigated before going on.
  - [ ] 0.8 **Skipped for now (maintainer, 2026-12-01).** Optional, measured: `default-features = false, features = ["mmap", "lz4-compression", "columnar-zstd-compression"]` drops Tantivy's `stemmer` (`frostem`) and `stopwords`. The app's own analyzers do not use them (`StopWordFilter::remove` with a custom list does not need `stopwords`; check it compiles). Measure the Android arm64 `.so` size before/after; keep it only if the maintainer wants the saving. A change of the doc store compressor is not allowed: existing indexes must still open (test 0.5 again).
  - [ ] 0.9 **Deferred: the maintainer runs the Android build (2026-12-01).** `make android-apk-debug` or the arm64 beta debug build compiles (the NDK target with the new Tantivy); macOS and Windows builds are noted for the maintainer to run before a release (MSRV 1.88).
  - [x] 0.10 Update `docs/fulltext-index-storage-and-file-locking.md` §2: "Verified against tantivy 0.27.0", the lock sites at `reader/mod.rs:204` and `index/index.rs:685`, and the mmap directory's new path `directory/mmap_directory/mod.rs` (behaviour checked unchanged); also anything else about the directory wrapper that changed, and `PROJECT_MAP.md` if a dependency note lists the Tantivy version. Ask the maintainer before committing.

- [x] A.0 Search scoring and speed with Tantivy 0.27 (not part of the Thai PRD; follows from the upgrade)

  **Spec:**
  - **Why before the Thai work:** A.1 changes how results from several index folders are ranked against each other (`th` + `th.thai_tipitaka`, `pli` + `pli.thai_tipitaka`). The S-1 measurement in 5.0 checks the ranking, so it must run on the final scoring.
  - **A.1 Filters must not score.** `search_single_index()` (`backend/src/search/searcher.rs`) adds the filters of `add_sutta_filters()`, `add_dict_filters()`, `add_library_filters()` and `add_uid_filters()` as `Occur::Must` `TermQuery` / `RegexQuery`. A scored `TermQuery` adds a BM25 amount that depends on the term's frequency in that index, and `search_indexes()` merges the folders by raw score, so a filter can lift one folder's hits above another's. Wrap every filter clause in `ConstScoreQuery::new(q, 0.0)` (0.27 then skips the inner scoring, #3059). `Occur::MustNot` clauses are not scored and stay as they are. The content clauses (`content` Must, `content_exact` Should ×2) are unchanged.
  - **A.2 Slice first, then load (replaces "count once per search", maintainer 2026-12-01).** Measured: skipping `Count` on later pages gained nothing (Tantivy's search, with or without `Count`, is under 0.2 ms per folder). The page cost was `search_single_index()` loading and snippeting every hit up to `(page_num + 1) × page_len` in every folder before the merge sliced the page. Now each folder returns its count and the `(score, DocAddress)` of its top hits with its `Searcher`; the merged hits are sliced, and only the page's records are loaded. Every page still counts, so `hits` / the total is reported as before. The cache keys hold the searcher generation, so no cached page outlives an index change.
  - **A.3 Lenient parsing, decided after measuring.** `parse_query_lenient()` drops the unparseable parts of a query instead of failing it; 0.27 fixed its panics and endless loop on malformed input (#3099). Today `normalize_fulltext_query()` works around syntax errors by stripping characters. Compare both on a list of awkward queries before changing anything; the user must still be able to use `+`, `-` and `"…"`.
  - Depends on: 0.0.

  - [x] A.1.1 Test first: two small temp-dir indexes with different filter-term frequencies, one query, and the same content in each; today the merged order is decided by the filter, show it in a test that fails.
  - [x] A.1.2 Wrap the filter clauses in `ConstScoreQuery(…, 0.0)` in one helper (`fn filter_clause(q) -> (Occur, Box<dyn Query>)`) used by all four `add_*_filters()` functions. The A.1.1 test passes.
  - [x] A.1.3 Check that every filter still filters: the existing searcher tests for source, nikaya, uid prefix/suffix, the Pāli edition options, `include_siam_mula` and the commentary options pass unchanged (`backend/tests/test_thai_search_options.rs` and the `searcher.rs` tests).
  - [x] A.1.4 Ranking check on the dist indexes: run the 0.0.7 query list before and after, with the language filter off and on; the result sets must be equal, and only the order may change. Show the maintainer the queries whose top 10 changed.
    - **Result (2026-12-01):** CLI, 80 queries × pages 1–2, language filter off and on (+ dict `--source dpd`): totals, result sets and order all identical (the language filter selects folders and adds no clause; the default sutta filters are `MustNot`). Backend example with the GUI-only filters (`dict_source_uids`, sutta source / nikāya / uid prefix), top 20: totals identical; sutta filters unchanged; only the dictionary inclusion set changed order (`dhamma`, `vedanā` top 10; `sāriputta`, `jetavana`, `bhikkhu` below 10). With every dictionary selected, the filtered order now equals the unfiltered order in 10/10 queries (before 5/10): e.g. `dhamma` before put DPD rows 2nd–9th, after the DPPN entries lead as in the unfiltered search.
  - [x] A.2.1 (Measured first, then dropped:) a `known_total` passed down so later pages skip `Count`. No gain: `search_page()` page 1 / 2 / 5, counted vs known total, best of 7: `dhamma` 35 / 57 / 109 ms both; `bhikkhave` 36 / 85 / 490 ms both; `ภิกษุ` 188 / 302 / 680 ms both; `ธรรม` 293 / 462 / 834 ms both. Removed.
  - [x] A.2.2 `search_indexes()` / `search_single_index()`: folders return count + `(score, DocAddress)` + `Searcher`; merge, slice, then `load_result()` (one `SnippetGenerator` per folder on the page); `expand_doc_occurrences()` reads with the same `Searcher`.
  - [x] A.2.3 `RESULTS_PAGE_CACHE` was never cleared on an index change. `fulltext_searcher_generation()` (`backend/src/lib.rs`) changes on every searcher open and close; both bridge cache keys hold it.
  - [x] A.2.4 Test `test_pages_are_cut_before_the_records_are_loaded`: pages of 10 put together equal one page of 30 (records, order, scores, snippets), with one and with all snippets, across two folders; every page reports the full total.
  - [x] A.2.5 Dist indexes: `filter_rank_cmp` (70 filter cases, top 20 with snippets) byte-identical to the A.1 run. Page latency, `search_suttas_with_count()`, page_len 20, best of 7, HEAD → now, pages 0 / 1 / 2 / 5: `dhamma` 24→17 / 36→9 / 57→19 / 109→10 ms; `bhikkhave` 11→6 / 36→24 / 86→35 / 494→3; `ภิกษุ` 86→18 / 192→17 / 304→17 / 681→11; `ธรรม` 172→10 / 300→9 / 480→7 / 881→7; `dhamma` all snippets 409→370 / 98→69 / 229→180 / 190→90.
  - [x] A.3.1 Write a list of awkward typed queries (unbalanced `"`, `(`, `[`, a lone `+` or `-`, `:` inside a word, `/x/`, `AND`/`OR` alone, apostrophes in Pāli, Thai with `ฯ`). Run each through today's path and through `parse_query_lenient()`; record which fail, which change meaning, and which work.
    - **Result (2026-12-01)**, 57 queries on the dist `pli` / `th` folders (`content` field; temporary example, table kept out of the repo). `normalize_fulltext_query()` lowercases, so `AND` / `OR` / `NOT` are plain words today (`dhamma AND sati` = `dhamma OR sati`, 9 106).
      - **Fail today (Syntax Error → the folder is skipped, 0 hits, no message), found by lenient parsing of the normalized query:** unbalanced `"` (`"evaṁ me sutaṁ` 973, `evaṁ me sutaṁ"` 10 417, `ภิกษุ "ทั้งหลาย` 2 696), unbalanced `(` / `)` (`(dhamma` 8 393, `(ภิกษุ` 2 469), `dhamma]`, a trailing `+` / `-` (`dhamma +` 8 393), `+ dhamma`, `dhamma --sati` (6 706), `:dhamma`, `dhamma\`.
      - **Fail today, still 0 hits with lenient:** `[dhamma`, `[1, 2]`, a lone `+` / `-`, `^dhamma`, `dhamma:`, `sn12:2` and `10:30` (read as field `sn12`, `10`: "Field does not exist"), `{a TO b}`.
      - **Changes meaning with lenient:** `- dhamma` (a hyphen typed before a word) → "only excluding terms": 12 095 hits, every record *without* `dhamma`. Today an error.
      - **Lenient on the raw query (without `normalize_fulltext_query()`) is wrong:** it loses the Pāli rules (`manopubbaṅ'gamā` 0 instead of 55, `dhammā'ti` 580 instead of 16 651, `Buddha's` 0), and `/dhamma/` becomes an unsupported regex (0).
      - **Work the same either way:** `+dhamma -sati`, `title:dhamma`, `/x/`, `a / b / c`, `dham*`, `dhamma~1`, `dhamma^2`, `&&` / `||` / `!`, `*`, Thai with `ฯ`.
  - [x] A.3.2 Show the table to the maintainer; change the parsing only if they choose to. If they do, keep `normalize_fulltext_query()`'s Pāli rules (iti sandhi, apostrophes inside compounds) and log the dropped parts at debug level.
    - **Decided (maintainer, 2026-12-01):** lenient parsing of the normalized query, **no guard**: `-dhamma` keeps Tantivy's meaning (every record without `dhamma`), so a user trying out `+` / `-` sees them work; such a query is not slow (search + count 0.3 ms over the 6 sutta folders; `*`, 43 303 hits, 12 ms a page). `parse_lenient()` in `searcher.rs` (search, snippets); `debug_query()` parses the same way and returns "Part of the query was ignored: …" (the Query tab and the warning icon). `sn12:2`: the Sutta Search window already turns a whole reference into a Uid Match (`whole_sutta_ref()` reads `:` as `.`); `sn12:2` / `SN12:2` added to its test. `10:30` may find nothing. The CLI `search` and `POST /search` stay strict about the mode (no reference detection), as documented. Tests: `test_awkward_queries_are_parsed_leniently`, `test_debug_query_names_the_ignored_part`. A query the strict parser reads is parsed strictly (exactly as before); only a failed one is parsed leniently. Ranking check, dist sutta indexes, 12 repaired queries against their valid equivalents (`(dhamma` / `dhamma`, `dhamma --sati` / `dhamma -sati`, `"evaṁ me sutaṁ` / `"evaṁ me sutaṁ"`, `(ภิกษุ` / `ภิกษุ`, …): same total, same top 20 in the same order, scores equal to 4 decimals. Docs: `search-snippet-highlight-pipeline.md`, `pali-sandhi-and-quote-marks.md`, `simsapa-cli-and-localhost-api.md` ("Fulltext query syntax"), `docs/README.md`.
  - [x] A.4 `make rust-test` (capped), `make build -B`; update `docs/search-snippet-highlight-pipeline.md` or the fulltext doc for the filter scoring and the count reuse (current behaviour only). Ask the maintainer before committing.
    - **Result (2026-12-01):** backend 1 844 passed (`--no-fail-fast`), bootstrap_cli 378, api 22, backend_cli 231, 0 failed. `make build -B` builds (the only warning is Qt's own `-Wsfinae-incomplete`, there before). One fixture regenerated (`fulltext_search_so_ce_evam_vadeyya.json`, scores only, see Relevant Files).

- [x] B.0 Phrase-aware highlighting (not part of the Thai PRD; needed before FR-1's compound splitting)

  **Spec:**
  - **The problem (measured 2026-12-01, release CLI, dist `th` folders, `th_seg1`).** A query word that the analyzer cuts into several tokens is searched as a `PhraseQuery` (the hits are right), but both highlight paths treat each token on its own:
    - `simsapa search suttas 'ได้สดับ' --lang th`: the snippet of `an5.48/th/siam_rath` highlights `ได้`, `สดับ` *and* `ได้สดับ`, i.e. lone parts elsewhere in the fragment.
    - The same with `--all-snippets --page-len 1`: **23 rows for one sutta** (`an7.54/th/siam_rath`), each a lone `ได้` or `สดับ`; the first row does not hold the phrase at all.
    - `มีสติ` and `ความทุกข์` are fine today only because `th_seg1` keeps them as one token. With `th_seg2` (FR-1) `มีสติ` → `มี`·`สติ`, so every `มี` in a text would be highlighted and listed as its own all-snippets row. This makes the issue common rather than occasional, and test 6.6 would not catch it.
    - Pāli has the same issue with quoted phrases (`"evaṁ me sutaṁ"`: every `me`), rarer.
    - The find-bar jump depends on it too: `derive_find_query()` (`bridges/assets/qml/FulltextResults.qml`) takes the **first** `<span class='match'>` of the snippet plus two words, so a lone `ได้` first sends the find bar to the wrong passage.
  - **Why it happens.** Normal snippet: `render_snippet()` (`backend/src/search/searcher.rs`) uses Tantivy's `SnippetGenerator`, which collects the query's terms with `Query::query_terms()` and highlights every occurrence of every term; it also picks the fragment by per-term score, so it can centre on a frequent part. All-snippets: `enumerate_match_ranges()` tokenizes the whole query into one set of tokens and keeps every content token in that set; `expand_doc_occurrences()` makes one row per range.
  - **The rule.** A query is a list of *patterns*; a pattern is a sequence of tokens with their relative positions. A highlight range is one occurrence of a whole pattern in the text: the content tokens at positions `b + p_i` equal the pattern's tokens, and the range runs from the first token's `offset_from` to the last token's `offset_to`. A single-token pattern behaves as today (so stemmed matches such as `pajahati` → `pajahitvā` still highlight, and a single-word `สติ` still highlights `สติ` inside `มีสติ` under `th_seg2`, which 6.6 expects). Compound parts are consecutive positions by design (FR-1, "Decompounding and positions"), so `มีสติ` matches `มีสติ` and `มี สติ`, never a lone `มี`.
  - **Where the patterns come from: the query text, not the parsed `Query`.** Tantivy 0.27 does not make what is needed public: `PhraseQuery::phrase_terms()` returns the terms without their position offsets, and its `slop` has no getter; `BoostQuery` (a typed `^2`) has no accessor for its inner query. So build the patterns the way the query parser does (PRD "How Tantivy parses the query"): from the query after `normalize_fulltext_query()`, split at whitespace outside `"…"`; a quoted span is one pattern; a bare word is one pattern; drop the words marked `-` (excluded: never highlighted); strip `+`, `(`, `)`, a `field:` prefix and a trailing `^n` / `~n` from a word. Run each pattern's text through the folder's `content` analyzer (the name from `field_tokenizer_name(index, "content")`, as `enumerate_match_ranges()` does) and keep each token's **position**, not only its order: a filter that removes a token leaves a hole (`StopWordFilter` of `ฯ` in `pli_thai1_*`, `RemoveLongFilter`), and the content side has the same hole.
  - **Check against what was actually searched.** Collect the parsed `content` query's terms with `query.query_terms(&mut |term, _| …)` (the query from `parse_lenient()`, so the parts the lenient parser dropped are gone). A pattern any of whose tokens is not among those terms is dropped. A phrase with slop (`"a b"~2`) falls back to single-token patterns for its tokens. If no pattern survives, fall back to the current per-term behaviour, so a query shape this misses is never worse than today.
  - **Code shape.** Pure functions in a new `backend/src/search/phrase_highlight.rs` (add it to `search/mod.rs` and `PROJECT_MAP.md`): `query_patterns(index, query_text, parsed_query) -> Vec<Pattern>` and `pattern_ranges(index, text, &patterns) -> Vec<Range<usize>>` (document order, byte offsets into `text`). Build the patterns **once per folder per page**, beside the `SnippetGenerator` in `search_indexes()` (it is already built once per folder on the page), and pass them into `load_result()` → the `*_doc_to_result()` builders → `render_snippet()`, and into `expand_doc_occurrences()`. `enumerate_match_ranges()` is replaced by `pattern_ranges()`.
  - **All-snippets.** One row per pattern occurrence (`pattern_ranges()` over the whole `content`), windowed with `SearchQueryTask::fragment_around_offset()` as now; the focal range is the whole phrase. Zero occurrences → the single best snippet, as now.
  - **Normal snippet.** Keep Tantivy's fragment, and replace its per-term `highlighted()` ranges with the pattern ranges inside the fragment. Tokenize the fragment text first (cheap); a pattern occurrence fully inside it is enough. If the fragment has none (Tantivy centred on a lone part), tokenize the whole stored `content`, take the first occurrence, and re-window around it with `fragment_around_offset()` within the same 200-character budget (`set_max_num_chars(200)`). `Snippet::fragment_range()` (new in 0.27) gives the fragment's byte range in the document, to map between the two. Keep the union with `literal_ranges(fragment, normalized query)` and `wrap_ranges()` (non-nested, by construction). `render_snippet()` is shared by the sutta, dictionary, bold-definition and library builders: all four get the change.
  - **Cost.** The normal snippet now tokenizes its fragment (and, when it holds no occurrence, the whole document), at most `page_len` records per page since A.2. Thai tokenization (newmm) is the slow case. Measure with the A.2.5 method (`search_suttas_with_count()`, page_len 20, best of 7, pages 0 / 1 / 2 / 5) for `dhamma`, `bhikkhave`, `ภิกษุ`, `ธรรม`, `ได้สดับ`, `"evaṁ me sutaṁ"`, with one snippet and with all snippets, before and after. Show the maintainer any page that gets more than ~20 % slower.
  - **Docs.** `docs/search-snippet-highlight-pipeline.md` §5 step 4 (single snippet and all-snippets: patterns, not single terms; the fallback), §7a (the first match span is now a whole phrase), §10 (the new file). Current behaviour only.
  - Depends on: A.0 (slice first, then load; `parse_lenient()`). Does not depend on the Thai analyzer work, and fixes `th_seg1` and Pāli phrases now. Blocks 6.6 (its snippet test must run on this highlighting).

  - [x] B.1 Tests first (they fail today): an in-RAM `th` index with `th_seg1` and a text holding `ได้สดับ` once plus a lone `ได้` and a lone `สดับ` elsewhere: (a) all-snippets for `ได้สดับ` gives exactly one row, its focal range covering `ได้สดับ`; (b) the normal snippet's match spans are exactly that phrase; (c) when the phrase lies beyond the 200-character fragment that Tantivy picks (lone parts near the start, the phrase near the end), the snippet is re-centred and holds the phrase. A Pāli case: `"evaṁ me sutaṁ"` against a text with a lone `me` gives no row for it.
  - [x] B.2 Write `query_patterns()` with unit tests: `ได้สดับ` → one pattern of two tokens; `"evaṁ me sutaṁ"` → one pattern of three; `dhamma sati` → two single-token patterns; `+dhamma -sati` → `dhamma` only; `(dhamma` (lenient) → `dhamma`; `"a b"~2` → single-token patterns; `dhamma^2` → `dhamma`; a pattern with a token missing from the parsed query's terms is dropped.
  - [x] B.3 Write `pattern_ranges()` with unit tests: positions with a hole (a `pli_thai1_stem` pattern spanning a `ฯ`, removed by its `StopWordFilter`); overlapping occurrences; ranges in document order and on char boundaries; a stemmed single-token match (`pajahati` → `pajahitvā`) still found.
  - [x] B.4 Wire it in: patterns built once per folder per page in `search_indexes()`; `render_snippet()` (fragment first, then whole-document re-window) and `expand_doc_occurrences()` use them; `enumerate_match_ranges()` removed. B.1 passes; the existing snippet tests (`render_snippet` non-nested, stemmed highlight, `test_pages_are_cut_before_the_records_are_loaded`) pass unchanged.
  - [x] B.5 Real-data check with the release CLI (`simsapa search suttas … --lang th --json`, `SIMSAPA_DIR` = the dist folder): `ได้สดับ` snippets hold no lone part; its all-snippets rows for `an7.54/th/siam_rath` equal the phrase's real occurrences in that text (count them with Contains or SQL on `content_plain`); `มีสติ`, `ความทุกข์` unchanged; a Pāli query and `"evaṁ me sutaṁ"` with `--all-snippets` on `pli`. Record the numbers here.
    - **Result (2026-12-01)**, match spans of page 1 (20 records), before → after. `ได้สดับ`: `ได้สดับ` 24, `ได้` 4, `สดับ` 1 → `ได้สดับ` 24, `ได้ สดับ` 1 (a real occurrence: the phrase query matches it too). All-snippets, `an7.54/th/siam_rath`: 23 rows, every one a lone `ได้` (12) or `สดับ` (11) → 11 rows, each the phrase; its `content_plain` holds `ได้สดับ` 10 times and `ได้ สดับ` once. `มีสติ` (26 spans; all-snippets 8 rows), `ความทุกข์` (21; 8), `bhikkhave` (71 `bhikkhave` + stemmed `bhikkhu` 13, `bhikkhū` 5, …; all-snippets 142 rows) unchanged. `"evaṁ me sutaṁ"`: `evaṁ` / `me` / `sutaṁ` 20 each → `evaṁ me sutaṁ` 20; all-snippets `sn19.11/pli/ms` 3 rows → 1. Hits unchanged throughout.
  - [x] B.6 Measure the cost (Spec "Cost") and record it here.
    - **Result (2026-12-01)**, `search_suttas_with_count()`, all sutta folders, page_len 20, best of 7, pages 0 / 1 / 2 / 5, before → after (ms). One snippet: `dhamma` 17/9/19/10 → 17/9/18/10; `bhikkhave` 6/23/34/3 → 6/23/34/3; `ภิกษุ` 18/18/18/12 → 17/18/18/12; `ธรรม` 11/9/7/7 → 11/10/7/7; `ได้สดับ` 15/13/7/7 → 14/13/7/7; `"evaṁ me sutaṁ"` 4/1/1/2 → 4/2/2/2. All snippets: `dhamma` 384/69/185/92 → 385/71/189/93; `bhikkhave` 13/48/71/8 → 15/55/81/9 (+15 % on pages 1–2, the largest change); `ภิกษุ` 48/44/45/28 → 46/43/43/26; `ธรรม` 26/22/15/15 → 25/21/14/14; `ได้สดับ` 32/29/14/14 → 29/26/13/13 (rows 401/276/130/117 → 154/90/40/29); `"evaṁ me sutaṁ"` 7/2/2/4 → 8/2/3/4 (rows 74/67/68/79 → 20 each). No page over +20 %.
  - [x] B.7 Docs (Spec "Docs"); `PROJECT_MAP.md`. `make rust-test` (capped, debug info off), `make qml-test` (the `derive_find_query` tests), `make build -B`. Ask the maintainer before committing.
    - **Result (2026-12-01):** backend 1 858 passed (`--no-fail-fast`), bootstrap_cli 378, api 22, backend_cli 231, 0 failed; `make qml-test` 211 passed; `make build -B` builds. Docs: `search-snippet-highlight-pipeline.md` §3, §5 steps 3–4, §7, §10; `docs/README.md`; `PROJECT_MAP.md`.

- [x] 1.0 Settle the version names (PRD Open Question 1)

  **Spec:** §8.3 of `docs/thai-tipitaka-bundle.md`: a name never changes behaviour. `th_seg1_*` / `pli_thai1_*` were added on 2026-11-30 (`fe669c45`) and are in no release tag (latest `v1.3.2`).

  - [x] 1.1 Ask the maintainer whether any build with `th_seg1` was distributed (Android beta package, AppImage, CLI npm). Record the answer in the PRD's Open Question 1.
  - [x] 1.2 Write the decision at the top of this file. **Default if a build went out:** add `th_seg2_*` / `pli_thai2_*`, keep v1 registered unchanged. **If none went out:** the maintainer may choose to replace v1 in place; then every task below that says "v2 name" means the v1 name, and the v1 code is removed rather than kept.

- [x] 2.0 Character fold pre-pass with an offset map (FR-2, FR-6.1)

  **Spec:**
  - New `pub fn thai_fold(text: &str, opts: FoldOptions) -> FoldedText` in `backend/src/search/thai_segmenter.rs` (or a new `thai_fold.rs` beside it, then add it to `search/mod.rs`).
  - `FoldedText { text: String, to_original: Vec<usize> }`: `to_original[i]` is the byte offset in the original text of folded byte `i`, plus one final entry for the end. A token `[a, b)` in the folded text maps to `[to_original[a], to_original[b])`.
  - `FoldOptions { strip_phinthu: bool, fold_sara_am: bool }`: phinthu removal only for `content` analyzers; `ํา` → `ำ` only for the Thai analyzers (FR-2.1).
  - Folds, in this order: private-use glyphs (a fixed table, U+F700 → U+0E10 first; list only the variants with one standard character, e.g. U+F70F → ญ, U+F700 → ฐ; check each against the Thai PUA convention before adding it); `ํา` → `ำ`; Thai digits → ASCII digits; tone mark (U+0E48–U+0E4B) before an upper vowel (U+0E31, U+0E34–U+0E37, U+0E47) or a lower vowel (U+0E38, U+0E39) swapped; a combining mark repeated directly → once; phinthu removed.
  - Depends on: nothing. Nothing calls it yet, so the app is unchanged after this task.

  - [x] 2.1 Write `thai_fold()` and `FoldedText` with the offset map. Keep the fold table a `const` slice so it can be pinned with the analyzer.
  - [x] 2.2 Unit tests, each as a pair (variant → standard, standard unchanged): `ป\u{F700}ม` → `ปฐม`; `กําหนด` → `กำหนด`; `อริยสัจ ๔` → `อริยสัจ 4`; `ที่` typed tone-first → `ที่`; doubled `ิิ` → `ิ`; `ปฏิจฺจ` → `ปฏิจจ` only with `strip_phinthu`.
  - [x] 2.3 Offset tests: for text `กําหนด ๑๒ ปฐม`, every folded token range maps back to a char-boundary range of the original whose original text is the variant spelling. Include a fold at the very start and at the very end.
  - [x] 2.4 Test that a text with no foldable character comes back unchanged with an identity map (the common case must stay cheap: skip the copy when nothing folds, if the profiler shows it matters).
  - [x] 2.5 `cd backend && cargo test thai_fold` passes.

- [x] 3.0 Pāli-word detection and the compound-splitting candidates (FR-6.2, FR-1)

  **Spec:**
  - `fn is_thai_script_pali_word(word: &str) -> bool`: true when the whitespace-separated word holds U+0E3A, or U+0E4D not followed by U+0E32 (FR-6.2). Test it on the folded text *before* phinthu removal.
  - `fn split_compound(token: &str, rule: SplitRule) -> Vec<(usize, usize)>`: byte ranges of the parts inside the token, or the whole token when it is not fully covered by dictionary words. Depends only on the token (FR-1.2).
  - `enum SplitRule { Plain, MinPartChars(usize), NeverSplit(&'static [&'static str]) }`, or one struct combining them: the S-1 candidates. Only one survives into task 6.
  - The dictionary is the same word set as `seg1_word_list()` (the newmm trie's words); build a `HashSet<String>` (or reuse the trie) lazily, like `SEG1`.
  - "Fewest parts" tiling by dynamic programming; the whole token itself is never a candidate tiling; a part must not start with a combining mark.
  - Depends on: nothing (2.0 is not needed to unit-test these). Nothing calls them yet.

  - [x] 3.1 Write `is_thai_script_pali_word()` with tests: `ภิกฺขเว`, `เอวํ` → true; `กำหนด`, `ทำ`, `กําหนด` → false; a Thai word with a stray phinthu is true (accepted: Royal has 16).
  - [x] 3.2 Write `split_compound()` with tests from the review: `มีสติ` → มี·สติ, `เป็นทุกข์` → เป็น·ทุกข์, `ปรินิพพาน` → ปริ·นิพพาน, `ตาม` / `เมตตา` / `อนัตตา` whole; part offsets are sub-ranges of the token.
  - [x] 3.3 Test that `split_compound()` of a token gives the same parts whether the token is alone or was cut out of a sentence by newmm (context independence, FR-1.2).
  - [x] 3.4 `cd backend && cargo test thai_segmenter` passes.

- [x] 4.0 Siam Rath candidates A / B / C (FR-5, spike S-2)

  **Spec:**
  - Three functions `pali_thai_token_a/b/c(token: &str) -> Option<String>`, each returning the index term for one Siam Rath token, or `None` to drop it.
  - **A:** `thai_pali_to_roman()` → the same steps as `pli_stem` (lowercase, `NiggahitaNormalizer`, ASCII folding, Pāli snowball stemmer). **B:** strip phinthu, then A. **C:** A, then a fold of the romanized stem applied the same way to every token (start with: a vowel `a` between two identical consonants removed, `ṁ`/`ṅ` before a consonant unified); define it precisely in code comments.
  - Every candidate returns `None` for a token that holds a Latin letter, checked before romanization (FR-5.3: Roman-script queries never match Siam Rath). Digits are kept, so `4` finds `๔`. A Roman-only query then parses to `EmptyQuery` for `content` and matches nothing (verified in Tantivy 0.25 `trim_ast()` / `convert_to_query()`).
  - Reuse the existing filters from `tokenizer.rs` by running a small `TextAnalyzer` over the romanized string, so the stemmer is the one `pli_stem` uses.
  - Depends on: 2.0 (fold before romanizing). Nothing calls them yet.

  - [x] 4.1 Write the three candidates.
    - **Added (2026-12-01): candidate D** = strip phinthu → romanize → ASCII fold → `skeleton_fold()` → stem. C folds the stem *after* the stemmer, which has already read a phinthu-less ending wrongly (`-ssa` romanized `-sasa`); D folds before it, so the stemmer sees the restored cluster, and stays phinthu-insensitive by construction like B. Measured with A/B/C in S-2. `skeleton_fold()` (ASCII): an `a` between a consonant and the same consonant or its aspirate dropped; an `a` between `n` and `k g c j t d`, or `m` and `p b`, dropped; `m` before `k g c j t d` → `n`.
  - [x] 4.2 Unit tests per candidate: `ปฏิจฺจสมุปฺปาโท`, `ปฏิจฺจสมุปฺปาทํ`, `ปฏิจฺจสมุปฺปาท` give one term; `paticcasamuppada` gives `None`; `4` and `๔` give the same term; for B and C, `ปฏิจจสมุปปาท` (no phinthu) gives the same term as with phinthu; a short list of different words must give different terms (`ภิกฺขุ` / `ภิกฺขเว` the same; `ธมฺม` / `ธาม` different).
  - [x] 4.3 `cd backend && cargo test` for the new tests passes.

- [x] 5.0 Measurement harness; spikes S-1 and S-2; maintainer's choice

  **Spec:**
  - `backend/examples/thai_analyzer_bench.rs`, run with `cargo run --release --example thai_analyzer_bench -- <appdata.sqlite3> <out-dir>`. Reads the dist database read-only (`?mode=ro`). Writes a Markdown table and a TSV per spike into `<out-dir>` (use the scratchpad, not the repo).
  - **S-1 (Thai):** for Royal, MCU, Mahamakut and SuttaCentral `siam_rath`, tokenize `content_plain` with fold → newmm → each `SplitRule`. For the §8.1 query list plus `สติ ทุกข์ ธรรม นิพพาน ฌาน สมาธิ ศีล กาม รูป จิต ตา`, count per rule: occurrences and documents found (query tokens as a consecutive run of text tokens), against substring containment (Contains); "aligned, different tokens" (must be 0); wrong hits from a hand list (`wrong_hits.tsv`: query, containing word, e.g. `ธรรม ธรรมดา`, `ตา อัตตา`, `ตา ตาม`). Also: for every query with phinthu in Mahamakut, the documents found with and without phinthu must be equal (FR-6.4), and the Thai words that phinthu removal merges with another word.
  - **Costs, per rule against v1** (PRD "Performance"): index build time and index size for Royal (build real Tantivy indexes in a temp dir for this); query latency of the 10 slowest queries on the full `th` + `th.thai_tipitaka` folders; the count of `content_exact` tokens over 150 bytes; the count of whitespace chunks that join a Pāli word to Thai words (FR-6.3).
  - **S-2 (Siam Rath):** for each candidate A/B/C: documents found against Contains for the §8.1 list in Siam Rath spelling and in a phinthu-less spelling of each; a sample of 200 token pairs merged into one term (seeded random), written out for hand review; check that no Roman query term matches.
  - Memory: the dist database is large; stream the rows. Run under `systemd-run --user --scope -p MemoryMax=…` with `RAYON_NUM_THREADS` capped.

  - [x] 5.1 Write the harness and `wrong_hits.tsv` (in `backend/examples/`, small and committed with the harness).
  - [x] 5.2 Run S-1. Record the table in this file's notes for the maintainer.
    - **Result (2026-12-01)**, dist database, 3 790 `th` records; 59 queries (§8.1, compound parts, variants) over Royal, MCU, Mahamakut, SuttaCentral `siam_rath`; Contains = the folded query in the folded text. Full report and TSVs in the scratchpad (`s1.md`). Occurrences summed:

      | Candidate | Whole | Part | Wrong (hand list) | Aligned, diff | Inside | Crossing | Docs found / Contains | Missed |
      |---|---|---|---|---|---|---|---|---|
      | v1 | 242 720 | 0 | 0 | 0 | 143 635 | 2 767 | 31 761 / 39 709 | 7 974 |
      | v2-whole (fold only) | 242 722 | 0 | 0 | 0 | 143 803 | 2 846 | 31 766 | 7 969 |
      | plain (fewest words) | 242 722 | 47 259 | 2 531 | **11 207** | 79 877 | 5 775 | 35 771 | 3 970 |
      | plain-rec | 242 722 | 65 443 | 3 046 | 0 | 72 329 | 5 831 | 36 438 | 3 304 |
      | min2 | 242 722 | 47 234 | 2 531 | **11 207** | 79 902 | 5 775 | 35 769 | 3 972 |
      | min3 | 242 722 | 27 758 | 0 | **8** | 116 022 | 2 861 | 33 912 | 5 827 |
      | never | 242 722 | 47 259 | 0 | **10 692** | 82 923 | 5 775 | 35 705 | 4 036 |
      | never-rec | 242 722 | 65 377 | 0 | 0 | 75 441 | 5 831 | 36 368 | 3 374 |

      - **Fewest-parts splitting is context-dependent** (11 207 "aligned, different"): a word typed alone is split, but the same word as a part of a compound is not split again (`ธรรม` alone → `ธร·รม`; in `ธรรมวินัย` → `ธรรม·วินัย`, so `ธรรม` misses it). Splitting each part again until nothing splits (`-rec`) gives 0, and the best recall (compound-part queries: `สติ` 837 / 899 docs, v1 517; `ทุกข์`, `นิพพาน`, `สมาธิ`, `ศีล` = Contains; `ธรรม` 2 584 / 2 700, v1 2 251).
      - **But splitting also cuts simple dictionary words into fragments**, every rule alike: `ธรรม` → `ธร·รม`, `เวทนา` → `เวท·นา`, `เทวดา` → `เทว·ดา`, `อานนท์` → `อา·นนท์`, `สารีบุตร` → `สา·รี·บุตร`. Consistent between query and text (so no misses), but a query `อา` or `สา` would then find `อานนท์`, `สารีบุตร`. The "Wrong" column counts only the 6 pairs of the hand list, so it understates this. No list tells simple words from compounds: all of these, compounds included, are in the upstream `words_th.txt`.
      - Ranking: every candidate, top 10 of all 11 compound-part queries led by whole-word matches, 0 inversions (the `content_exact` ×2 boost works).
      - Costs (Tantivy, 4 threads, positions, no stored text): Royal build 628 ms (v1) → 703–759 ms; Royal size 3.74 → 3.78–3.91 MB; all `th` 19.7 → 20.3–21.1 MB. Slowest query `พระผู้มีพระภาค` 2.74 → 3.4 ms; `ธรรม` 0.07 → 0.39 ms (plain-rec); everything else under 0.7 ms.
      - FR-6.4 (Mahamakut Pāli quotes): every v2 candidate finds the same documents with and without phinthu (52 / 52; v1 27 / 52); docs missed against Contains 695 (v1) → 343 (plain-rec).
      - FR-6.3: whitespace chunks joining a Pāli word to Thai words: Mahamakut 1 725 occurrences (1 689 distinct, e.g. `บทว่าธมฺโม`, `ภิกฺขเวดูก่อนภิกษุทั้งหลาย`), other sources 22. `content_exact` tokens over 150 bytes: 37, all such chunks. Common enough in Mahamakut for the FR-6.3 fallback (cut the Pāli run out at newmm boundaries).
      - **Second run (2026-12-01), after the maintainer chose plain-rec + a never-split list:** plain-rec splits 10 560 distinct words (1.13 M occurrences), mostly simple words cut into syllable entries of `words_th.txt` (`เหตุ` → `เห·ตุ`, `แสดง` → `แส·ดง`, `กรรม` → `กร·รม`, `ชาติ` → `ชา·ติ`): too many for a hand list. Measured two more rules, both 0 "aligned, different": **min3-rec** (parts ≥ 3 chars, split again) splits 7 359 words, real compounds plus the prefix `ประ` (`ประ·การ`, `ประ·กอบ`), docs found 33 997 (`สติ` 709 / 899: `มี` is 2 chars, so `มีสติ` stays whole; `ธรรม` 2 527, `นิพพาน`, `ทุกข์` = Contains); **min4-rec** splits 2 321 words, all real compounds (`ธรรม·วินัย`, `เป็น·ทุกข์`, `ภิกษุ·สงฆ์`), docs found 32 486 (`สติ`, `นิพพาน`, `ฌาน`, `กาม` back to v1). Both lead every top 10 with whole words; costs as above. Choice back to the maintainer.
      - Thai words with phinthu (not Mahamakut), phinthu removal: `เทฺวธาวิตักกสูตร`, `มาลุงโกฺยวาทสูตร`, `วิสุทฺธิ`, … (Royal 16, MCU 6 occurrences); none merges with an unrelated Thai word.
  - [x] 5.3 Run S-2. Hand-review the 200 merged pairs with the maintainer. (Run done; the review is 5.3a.)
    - **Run (2026-12-01); hand review pending.** 186 Siam Rath records, 32 575 distinct tokens; 52 Pāli queries (Siam Rath spelling). Report `s2.md`, sample `s2_merged_pairs.tsv` (200 pairs per candidate, seed 42) in the scratchpad.

      | Candidate | Docs found | Contains | Missed | Same without phinthu | Terms | A-terms joined (pairs) | A-terms split |
      |---|---|---|---|---|---|---|---|
      | v1 | 783 | 2 986 | 2 203 | 34 / 52 | – | – | – |
      | A | 2 625 | 2 986 | 1 006 | 18 / 52 | 21 832 | – | – |
      | B | 2 217 | 2 986 | 1 215 | 52 / 52 | 24 395 | 316 | 2 022 |
      | C | 2 625 | 2 986 | 1 006 | 48 / 52 | 21 722 | 111 | 0 |
      | D | 2 566 | 2 986 | 1 048 | 52 / 52 | 22 531 | 225 | 755 |

      - `ปฏิจฺจสมุปฺปาท`: 4 / 4 for A–D (v1 0), and the phinthu-less spelling the same for B, C, D.
      - B loses stems to the `-sasa` misreading (`อนาถปิณฺฑิก` 2 / 76, `วิญฺญาณ` 10 / 69, `ธมฺมสฺส` 25). C fails phinthu insensitivity on inflected forms (`ธมฺมสฺส`, `พฺราหฺมณ`, `ตณฺหา`, `สารีปุตฺตสฺส` without phinthu: 0). D is phinthu-insensitive on all 52 and within 2 % of A's recall.
      - D's joins beyond A mix useful ones (Siam Rath's own missing phinthu, `อุปปนฺนา` / `อุปฺปนฺนํ`, `ติปป` / `ติปฺปา`; `saṁ` / `saṅ`) with wrong ones (`สุตํ` / `สุตฺเต`, `อนนฺตํ` / `อญฺญาตํ`, `นาม` / `นมฺหิ`, `ยาว` / `ยฺวาสฺส`).
      - Roman queries give no term in A–D (v1 keeps them as terms, 0 docs); `ภิกฺขเว dhamma` keeps only the Thai term. `4` and `๔` give the same term.
  - [x] 5.4 Ask the maintainer to choose the split rule (FR-1.4) and the Siam Rath candidate (FR-5.5; phinthu insensitivity wins over stemming, FR-5.2). Record both choices and their numbers in the PRD (Open Question 2 → settled). (Chosen: see Decisions below; recording in the PRD is 5.4a.)

  **Decisions (maintainer, 2026-12-01), after the S-1 / S-2 runs.** Three kinds of text, three approaches. Each field keeps **one** analyzer; the routing between Thai and Pāli happens inside the tokenizer, per whitespace chunk.

  - **(1) Siam Rath, Pāli in Thai script (`pli.thai_tipitaka`, `pli_thai2_*`): candidate E** (D with its fold narrowed, task 5.3a).
    - `content` (`pli_thai2_stem`): split at whitespace and punctuation (runs of letters, digits, Thai marks and the private-use glyphs; `(`, `[` split, as the bench's `word_runs()`), fold (no `ํา` fold), then E: phinthu removed → `thai_pali_to_roman()` → lowercase, `NiggahitaNormalizer` → `skeleton_fold_diacritics()` → ASCII folding → Pāli Snowball stemmer. A token holding a Latin letter is dropped (FR-5.3), as is a punctuation-only token (`ฯ`).
    - `content_exact` (`pli_thai2_normalize`): the folded token with its phinthu, so the exact spelling ranks first.
    - **Why D:** the only candidate that is phinthu-insensitive on all 52 Pāli queries *and* stems (docs found 2 566, A 2 625, v1 783; `ปฏิจฺจสมุปฺปาท` 4 / 4, v1 0; `ธมฺมสฺส` finds what `ธมฺม` finds). B misreads clusters as `-sasa` and loses stems (`อนาถปิณฺฑิก` 2 / 76); C folds after the stemmer and fails on inflected forms typed without phinthu. FR-5.2: phinthu insensitivity wins.
    - **Settled by 5.3a (E):** D's its skeleton fold joins 225 pairs of different A-terms, some useful (Siam Rath's own missing phinthu, `อุปปนฺนา` / `อุปฺปนฺนํ`; `saṁ` / `saṅ`), some wrong (`สุตํ` / `สุตฺเต`, `อนนฺตํ` / `อญฺญาตํ`, `นาม` / `นมฺหิ`, `ยาว` / `ยฺวาสฺส`), and sends 755 A-terms to two or more terms (small recall loss: `ธมฺม` 157 vs A 166, `อนตฺตา` 4 vs 7). The wrong joins came mostly from ASCII folding before the fold (a written `ā` dropped, `n ñ ṇ ṅ` one letter); E folds before ASCII folding: docs 2 591, 52 / 52, 178 joins (116 right / 62 wrong), 504 split.
    - **Accepted limitation:** Pāli compounds are not split (`ปฐมชฺฌาน` finds 1 of the 6 docs Contains finds, the rest inside `ปฐมชฺฌานสมาปตฺติยา` etc.). Roman Pāli (`pli_stem`) has the same limitation; splitting Pāli compounds is separate work for both scripts, not part of this PRD.

  - **(2) Pāli quoted in Thai text (the Mahamakut commentary; also Royal's 16 and MCU's 6 stray Pāli words): treated as Thai in `content`; whole words in `content_exact`.** (Revised by the maintainer after 5.3b, 2026-12-01: the stacked Siam Rath term was dropped, because Tantivy requires every token of a query word, stacked ones included; a separate Pāli field was measured and not taken.) FR-6.5 stands as written: the quotes are found by their own spelling, with or without phinthu, not by their stem.
    - **Pāli chunk:** a whitespace chunk (trimmed of punctuation) for which `is_thai_script_pali_word()` is true (a phinthu, or a niggahita not followed by `า`), tested on the text folded *before* phinthu removal.
    - `content` (`th_seg2_stem`): a Pāli chunk takes the Thai path like any other text (fold, phinthu removed, newmm, the split rule of (3)). No Pāli term, no stacking.
    - `content_exact` (`th_seg2_normalize`): the Pāli chunk is one whole token, folded, phinthu kept (FR-6.2), so a query typed with phinthu ranks the exact spelling first.
    - **Pāli joined to Thai without a space (FR-6.3): no cut-out.** The whole chunk (`บทว่าธมฺโม`) is one `content_exact` token, as FR-6.3 first said; its words are found through `content`. Mahamakut has 1 725 such chunks; all 37 `content_exact` tokens over 150 bytes are of this kind and are dropped by `RemoveLongFilter(150)` (their words still in `content`). The cut-out was measured in 5.3b and is not needed without a Pāli term.
    - Measured (Thai path, `min3-rec` without lists): Mahamakut, 52 Pāli queries, the same documents with and without phinthu (52 / 52); 2 731 docs found, 467 missed against Contains (a Pāli field would have given 2 994 / 404).

  - **(3) Thai text (Royal, MCU, SuttaCentral `siam_rath`, Mahamakut's Thai, Thai library books and dictionaries; `th_seg2_*`): fold → newmm → `min3-rec` with two short lists.** The aim here is the PRD's own: Thai words inside Thai compounds (`มีสติ`, `เป็นทุกข์`, `ปรินิพพาน`), with whole-word matches first.
    - **`min3-rec`:** split a newmm word into the fewest dictionary words of at least 3 chars each (chars = code points, marks included), then split each part again the same way until no part splits (`Split::Recursive` in the bench, over `split_compound()`). The recursion is what makes the split context-independent: every rule without it had "aligned, different" tokens (plain 11 207, min3 8), because a word typed alone is split but the same word as a part of a compound is not split again (`ธรรม` alone → `ธร·รม`, inside `ธรรมวินัย` → `ธรรม·วินัย`). Every `-rec` rule measured 0.
    - **List 1, "never a part":** dictionary entries that may not be a part of a split (a prefix such as `ประ`, so `ประการ`, `ประกอบ`, `ประโยชน์` stay whole and a query `การ` does not find `ประการ`).
    - **List 2, "allowed short parts":** words under 3 chars that may still be a part (`มี`, so `มีสติ` → `มี·สติ`). Each entry is checked against the words it would split.
    - Both lists are drafted from the bench output (`s1_split_words_min3-rec.tsv`, the 2-char first parts of frequent compounds such as `มีสติ`) and reviewed by the maintainer; they are analyzer data, pinned by sha256 like the word lists (6.2), and a later change needs a new analyzer name. `SplitRule` gets the two lists (today it has `min_part_chars` and `never_split`; the whole-token never-split list may still be kept for words like `ธรรมดา`).
    - **Why not the others:** `plain-rec` has the best recall (docs 36 438, `สติ` 837 / 899) but splits 10 560 distinct words, mostly simple words cut into the syllable entries of `words_th.txt` (`เหตุ` → `เห·ตุ`, `แสดง` → `แส·ดง`, `กรรม` → `กร·รม`, `อานนท์` → `อา·นนท์`), so short queries find unrelated words, and no hand list can cover that many. `min4-rec` splits only 2 321 words, all real compounds, but leaves `สติ`, `นิพพาน`, `ฌาน`, `กาม` at v1 recall (`สติ` 508 / 899), which fails goal 1. `min3-rec` as measured splits 7 359 words, real compounds plus the `ประ` prefix, docs 33 997, `สติ` 709 / 899 (`มีสติ` stays whole: `มี` is 2 chars); the two lists fix exactly those two gaps.
    - `content_exact`: newmm whole words, no splitting; the ×2 boost keeps whole-word matches first (0 inversions in the top 10 of all 11 compound-part queries, every rule).
    - Costs are small for every rule: Royal index 3.74 → ~3.8 MB, build 0.62 → ~0.77 s, slowest query `พระผู้มีพระภาค` 2.7 → 3.5 ms.
    - A term list of Pāli words in Thai spelling (`ธรรม`, `สติ`) anchoring the splits was discussed and **dropped**: the goal "common Pāli words and terminology should find good results" is about Pāli in Thai script, (1) and (2), not about the Thai translations.

  **Remaining steps of 5.0** (the bench is `backend/examples/thai_analyzer_bench.rs`; run it as in its header, under `systemd-run … MemoryMax=10G`, output to the scratchpad; a full S-1 run with indexes takes about 2 minutes, S-2 a few seconds; the outputs of the 2026-12-01 runs lived in that session's scratchpad, so re-run the bench to get `s1_split_words_min3-rec.tsv` and `s2_merged_pairs.tsv` again; the seed makes the sample the same):

  - [x] 5.3a D merge review: mark each of the 200 D pairs of `s2_merged_pairs.tsv` (column `verdict`: right / wrong), group the wrong ones by the skeleton-fold rule that joined them; show the maintainer the marks. If a rule causes most wrong joins, narrow it in `siam_rath_terms.rs`, re-run S-2, and compare (docs found, phinthu-less 52 / 52 must hold).
    - **Decided (maintainer, 2026-12-01): E replaces D** for `pli_thai2_stem` and for the stacked terms of (2). Marks done. The sample showed each A-term by its most frequent token, which D did not always join (D splits some A-terms); the bench now shows the most frequent token that has the joined term (same 200 pairs, same seed). Marked file: `s2_merged_pairs_marked.tsv` (scratchpad).
    - **D: 109 right, 91 wrong of 200.** By what joined the pair (each rule switched off in turn): `ṁ` → `ṅ` before a stop 38 right / 0 wrong (`saṁkhāra` / `saṅkhāra`); geminate `a` dropped 10 / 17 (+ 1 with the nasal rule); nasal-cluster `a` dropped 7 / 9; both with `ṁ` 2 / 0; phinthu removal alone (B joins them too) 52 / 64.
    - **Cause of most of the fold's wrong joins:** ASCII folding runs before the fold, so it drops a written `ā` and treats `n ñ ṇ ṅ` as one letter: `ปชานาติ` (894) `pajānāti` → `pajanti` = `ปชาติ`; `วนานิ` → `vanni` = `วณฺณิยํ`; `อนนฺตํ` = `อญฺญาตํ`; `ปานานํ` = `ปญฺญาย`; `ปริเยสนาติ` = `ปริเยสติ`.
    - **Narrowed: candidate E** = D with `skeleton_fold_diacritics()` on the romanization *before* ASCII folding: drops only a short `a`, a geminate is the same letter, a nasal cluster is a nasal before a stop of its own class, `ṁ` before a stop → that class's nasal. S-2: docs found **2 591** (D 2 566, A 2 625), phinthu-less **52 / 52**, A-terms joined **178** (D 225), A-terms split **504** (D 755). All 178 E joins marked: **116 right, 62 wrong**. Of D's 91 wrong sampled pairs E separates 34; of D's 109 right ones it separates 11, mostly pairs the Pāli stemmer already splits in A (`ญาณํ` / `ญาณาย`, `อนุญฺญาโต` / `อนุญฺญาตํ`), which D's fold joined by chance.
    - **E's remaining wrong joins** are not a fold rule. Either the phinthu-less spelling is another word (`อุปปชฺชติ` upapajjati "is reborn" 128 / `อุปฺปชฺชติ` uppajjati "arises"; `อุปปนฺน`, `สุตวา` / `สุตฺวา`, `เทวา` / `เทฺว`, `ตาว` / `ตฺวํ`), or the stemmer strips an ending that the inserted `a` creates (`นาม` / `นมฺหิ` → `namahi`, `ตโม` / `ตมฺหิ`, `ยาว` / `ยฺวาสฺส`), with ASCII folding of vowel length as in `pli_stem`. FR-5.2 accepts the first kind; the second could be narrowed by an `a` before `h` rule (`mah` → `mh`), not tried (it would also fold `mahā`).
  - [x] 5.3b Bench: the Mahamakut routing of (2): the stacked D term plus the Thai-path tokens, and the joined-chunk cut-out. Measure Mahamakut documents found for the Pāli list with and without phinthu against Contains (now 343–610 missed), the number of joined runs cut out (with a sample), and how many quoted phrases would cross a Pāli chunk.
    - **Run (2026-12-01). Decided (maintainer): (2) becomes "treated as Thai" (see Decisions (2)).** **Stacking in `content` does not work:** Tantivy's query parser turns a query word with two or more tokens into a phrase that requires *every* token at its position, stacked ones included (`generate_literals_for_str()`, `query_parser.rs:973` in 0.27). A query `ธมฺโม` would need the Thai token `ธมโม` *and* the E term at position 0: it finds no other inflection, and no text written without phinthu. Measured instead: the E terms in a field of their own, OR-ed with `content` (bench `--mbu`, report `mbu.md`, `mbu_queries.tsv`, `mbu_joined_runs.tsv` in the scratchpad).
    - Mahamakut, 372 records, 52 Pāli queries: docs found, Thai tokens only **2 731** → Thai tokens OR E terms **2 994**; missed against Contains **467 → 404**. Examples: `ธมฺม` 29 → 69 (Contains 88), `ภิกฺขูนํ` 3 → 61, `ธมฺมสฺส` 7 → 59, `สารีปุตฺตสฺส` 1 → 10, `สติปฏฺฐาน` 1 → 6 (Contains 5). Without phinthu = Thai only on 52 / 52.
    - Joined chunks (FR-6.3 cut-out at newmm word boundaries): 16 057 Pāli chunks, 1 725 joined, 1 707 runs cut out, 20 joined chunks with no run, 30 newmm words gluing a Pāli mark to Thai letters (left to the Thai path). Two boundary errors to fix: the Thai `ความ` (Pāli letters only) is absorbed at the end of 234 runs (`นตฺถิความ`); 50 runs start inside a syllable because newmm glued its first consonant to the Thai word before (`ว่าย·ํ` → run `ํ`, `ว่าน·ตฺถิ` → run `ตฺถิ`).
    - Quoted phrases crossing a Pāli chunk: not measured; the problem was specific to the stacked term.
  - [x] 5.3c Bench: `min3-rec` with the two lists. Draft the lists from `s1_split_words_min3-rec.tsv` (all `ประ…` splits; the frequent compounds whose first part is a 2-char word, `มี`, …); the maintainer reviews them; re-run S-1 and record: words split, "aligned, different" (must be 0), compound-part docs found (`สติ` target near plain-rec's 837), wrong hits, ranking, costs.
    - **Run (2026-12-01). Lists accepted as drafted (maintainer, 2026-12-01).** `SplitRule` has the two lists (`never_part`, `short_parts`). Draft, from `s1_split_words_min3-rec.tsv`, `s1_word_freq.tsv` and `s1_short_part_candidates.tsv` (for each free word under 3 chars, every word whose split changes when it is allowed; scratchpad):
      - **Never a part:** `ประ` (a part 43 836 times, a free word 316; 149 words: `ประการ`, `ประทับ`, `ประโยชน์` stay whole, `ประกอบด้วย` → `ประกอบ·ด้วย`), `เกีย` (`เกีย·รติ`: the Pāli `รติ` would find `เกียรติ`), `อันต` (`อันต·ราย`), `เณร` (`สาม·เณร`).
      - **Allowed short parts:** `มี` (104 words, all `มี` + a word: `มีสติ` 1 366, `มีอายุ`, `มีโทษ`, `มีสมาธิ`), `ผล` (`อรหัตผล`, `มรรคผล`, `โสดาปัตติผล`), `บท` (`สิกขาบท`, `ธรรมบท`), `ภพ` (`กามภพ`, `รูปภพ`, `อรูปภพ`). Not proposed, because allowing them also re-tiles unrelated words: `มา` (`อุป·มา`, `มา·ลัย`), `ทำ` (`ทำ·ลาย`, `ทำ·นาย`), `ตา` (`อัต·ตา`), `จะ` (`สัจ·จะ`), `ใจ` (217 words, `เข้า·ใจ`), `คำ` (`คำ·นับ`, `คำ·ราม`).
      - **S-1, `min3-rec-lists` against `min3-rec` / `plain-rec`:** words split 7 450 (7 359 / 10 560); aligned, different **0**; wrong hits **0** (0 / 3 046); docs found 34 201 (33 997 / 36 438), missed 5 538. Compound parts, docs / Contains: `สติ` **835** / 899 (709 / 837), `ทุกข์`, `นิพพาน`, `สมาธิ` = Contains, `ธรรม` 2 527 / 2 700, `กาม` 798 / 845, `รูป` 1 459 / 1 476, `ศีล` 693 / 701, `ตา` 521 (v1 522; the `อัตตา` / `ตาม` wrong hits not taken). Ranking: 11 / 11 queries led by whole words, 0 inversions. Mahamakut Pāli list: 52 / 52 same with and without phinthu, missed 452 (min3-rec 467). Costs: Royal build 896 ms (v1 700, v2-whole 827), Royal 3.77 MB (v1 3.73), all `th` 20.27 MB (v1 19.73); slowest query `พระผู้มีพระภาค` 3.36 ms (v1 2.58).
  - [x] 5.4a Record the final choices and their numbers in the PRD: FR-1.4 (rule and lists), FR-5.5 (candidate E, the narrowed D of 5.3a), FR-6.3 (no cut-out: a joined chunk is one `content_exact` token), FR-6.5 (unchanged: quotes are Thai in `content`; why the stacked term and the Pāli field were not taken), Open Question 2 → settled. Then update task 6.0's tokenizer specs if anything differs from the lines below.

- [x] 6.0 Register the v2 analyzers and use them for the sutta indexes (FR-1, FR-5, FR-6, FR-7.1–7.3)

  **Spec:**
  - New tokenizers in `thai_segmenter.rs`:
    - `ThaiSeg2ContentTokenizer`: fold (`strip_phinthu: true`, `fold_sara_am: true`) → newmm → keep word-like segments → `min3-rec` with its two lists → tokens with offsets mapped to the original text; parts are consecutive positions. Pāli quotes take the same path (5.0 Decisions (2)); no stacking.
    - `ThaiSeg2ExactTokenizer`: fold (`strip_phinthu: false`) → for each whitespace-separated word (trimmed of punctuation), `is_thai_script_pali_word()` ? one whole token : newmm word-like segments. A chunk joining Pāli to Thai is one whole token. No splitting.
    - `PaliThai2ContentTokenizer`: split at whitespace and punctuation → fold → candidate E (drop `None`).
    - `PaliThai2ExactTokenizer`: whitespace split → fold (phinthu kept) → token; Thai punctuation letters removed as in v1.
  - Register in `register_versioned_analyzers()`: `th_seg2_stem` (content + `RemoveLongFilter(150)` + `LowerCaser`), `th_seg2_normalize` (exact + same filters), `th_seg2_fold` (content tokenizer + `LowerCaser` + `AsciiFoldingFilter`, no length limit, like `th_seg1_fold`), `pli_thai2_stem`, `pli_thai2_normalize`.
  - `analyzer_set_for_target()` returns v2 for `th`, `th.thai_tipitaka`, `pli.thai_tipitaka`. The Siam Rath title stays `simple_fold`.
  - v1 names stay registered and unchanged (FR-7.2).
  - Reuse the existing `SEG1` newmm tokenizer (same word lists) and one lazily built word set for splitting; never build a second trie. `RemoveLongFilter(150)` runs after splitting.
  - Depends on: 2.0, 3.0, 4.0, 5.0 (the choices); B.0 (6.6 tests the phrase-aware highlighting: a query `มีสติ` must not highlight a lone `มี`).

  - [x] 6.1 Remove the losing candidates from 3.0 / 4.0 (keep only `min3-rec` with the lists and candidate E; `never_split` goes if no list uses it; the bench keeps its own copies of A–D if it still needs them).
  - [x] 6.2 Put the two split lists of 5.0 Decisions (3) (`never_part`: ประ เกีย อันต เณร; `short_parts`: มี ผล บท ภพ; no whole-token never-split list) in `backend/src/search/thai_words/`, document them in the README, and add its sha256 to `test_thai_word_lists_are_pinned`. Pin the PUA fold table the same way (a test with the table's hash).
  - [x] 6.3 Write the four tokenizers and register the five names.
  - [x] 6.4 Switch `analyzer_set_for_target()`; update `test_analyzer_set_for_target` and `test_every_index_registers_the_versioned_and_legacy_names` (v2, v1 and legacy names).
  - [x] 6.5 Analyzer tests through the registered names: `สติ` matches a text with `มีสติ` (content), not `content_exact`; `กำหนดรู้` matches `กําหนดรู้`; `อริยสัจ 4` matches `อริยสัจ ๔`; `ปฐม` matches `ป\u{F700}ม`; `ปฏิจจสมุปปาท` and `ปฏิจฺจสมุปฺปาท` give the same `th_seg2_stem` tokens; `paticcasamuppada` gives no `pli_thai2_stem` token.
  - [x] 6.6 Snippet test in `backend/tests/test_thai_fulltext.rs`: a hit on a compound part highlights the part only, and a hit after a `ํา` or a Thai digit highlights the right characters (offset map).
  - [x] 6.7 Ranking test: two in-memory documents, one with `สติ` alone and one with `มีสติ`; the query `สติ` ranks the first above the second.
  - [x] 6.8 Test that a `th/` folder built with `th_seg1` is replaced when rebuilt with v2 (extend `test_building_over_a_legacy_th_index_replaces_it`), and that a v1 index still opens and searches (its names stay registered).
  - [x] 6.9 Check `normalize_fulltext_query()` on Thai input: it must pass every Thai character through unchanged (add a test with `ปฏิจฺจ`, `ํ`, `ฯ`, Thai digits).
  - [x] 6.10 `cd backend && cargo test` (capped, debug info off) and `cd api && cargo test` pass.

- [ ] 7.0 Thai dictionary and library indexes on v2; `INDEX_VERSION` (FR-4, FR-7.4)

  **Spec:**
  - `build_dict_schema(lang)` and `build_library_schema(lang)` take an analyzer set like the sutta schema: a new `analyzer_set_for_dict_or_library(lang)` returning v2 for `th` and `{lang}_stem` / `{lang}_normalize` otherwise. Only `content` / `content_exact` change; `word`, `synonyms`, `title`, `book_title`, `author` stay `simple_fold` (FR-4.4).
  - **When this matters:** a release upgrade deletes the whole `index/` folder (`check_delete_files_for_upgrade()` in `backend/src/lib.rs`), and the reconciliation pass re-indexes the restored dictionaries into the new folder, so that path needs no code. The mismatch handling below is for an install that kept an old `th` dictionary or library folder (beta / pre-release builds). Today `build_library_index()` on such a folder fails with a Tantivy schema error, so a Thai book import would fail to index.
  - **Every write path that opens a dictionary or library index with `open_or_create_index()`** must handle an index built with another schema the way `build_sutta_index_cancellable()` does (Tantivy `SchemaError` → empty the folder → build from empty). Call sites: `build_dict_index_cancellable()` (indexer.rs ~262), `append_dict_label_to_dict_index()` (~362), `append_bold_definitions_cancellable()` (~475), `build_library_index_cancellable()` (~586), `index_dict_words_into_dict_index()` (~1159), `delete_bold_definitions_from_dict_index()` (~1235), and the two functions at ~1266 / ~1316 that rebuild the schema by hand.
  - **The incremental paths cannot just empty the folder** (it holds other dictionaries): on a schema mismatch they must fail with a clear error that makes the app run a full rebuild of that language's dictionary index, or trigger it themselves. Decide which with the maintainer after reading how the startup reconciliation pass calls them.
  - The read path (`open_single_index()`) opens with the stored schema, so an old index keeps working until rebuilt (its names stay registered).
  - Bump `INDEX_VERSION` (`"1.1"` → `"1.2"`) in the same commit as the schema change, after asking the maintainer.
  - Depends on: 6.0.

  - [ ] 7.1 Write `analyzer_set_for_dict_or_library()` and use it in both schema builders.
  - [ ] 7.2 Add the schema-mismatch handling to the full-build paths (dictionary, library), with tests that build a `th` index with `th_stem`, then rebuild, and assert the new field analyzers via `field_tokenizer_name()`.
  - [ ] 7.3 Read the reconciliation pass and the import paths that call the incremental functions; agree with the maintainer on the mismatch behaviour; implement it with a test.
  - [ ] 7.4 Test that a Thai phrase query finds a document in a `th` dictionary index and in a `th` library index (in-memory or temp-dir indexes; no dist writes).
  - [ ] 7.4a Check, without changing it, whether books restored by `import_user_books()` after an upgrade get a library index (no `build_library_index()` call was found on that path). If they do not, report it to the maintainer as a separate, pre-existing issue.
  - [ ] 7.5 Check `storage_diagnostics.rs` (opens indexes, registers tokenizers) still reports correctly for a v2 index.
  - [ ] 7.6 Bump `INDEX_VERSION`; update `docs/fulltext-index-storage-and-file-locking.md` (which version came with which schema change).
  - [ ] 7.7 `cd backend && cargo test`, `cd backend_cli && cargo test` pass.

- [ ] 8.0 Debug report (FR-8)

  **Spec:** `FulltextSearcher::debug_query()` (searcher.rs ~309). For a folder whose analyzers are `th_seg2_*` or `pli_thai2_*`, add a line "Folded text:" with the query after the fold (content and exact options), before the token lines. The token lines already read the names from the schema. The "Stemming effect" line becomes "content differs from content_exact" for these folders (wording only).

  - [ ] 8.1 Add the folded-text line and adjust the wording.
  - [ ] 8.2 Test: the debug text for `มีสติ` on a v2 index shows `มี, สติ` for content and `มีสติ` for content_exact.

- [ ] 9.0 thai-tipitaka-parser: private-use glyphs (FR-3)

  **Spec:** in `bootstrap-assets-resources/thai-tipitaka/thai-tipitaka-parser/` (own git repo, own tests). The mapping is an encoding normalization, applied in the same layer as the layout normalization (find where the parser joins line-broken words, likely `src/layout.rs`). The report lists each mapped character with counts per edition and volume in the source-issues section. Use the same mapping table as the analyzer fold (2.1); since the parser includes `thai_pali.rs` by `#[path]`, put the table in a std-only file it can include the same way, or copy it with a test in each repo that pins the same hash.

  - [x] 9.1 Find all private-use characters in all four dumps (all volumes, not only DN/MN), list them with counts; confirm each mapping with the maintainer.
  - [x] 9.2 Implement the mapping and the report section; the parser's tests pass; its `docs/` describe the rule.
  - [x] 9.3 Re-run `align`: only the mapped characters and `meta.tool_version` change (diff the aligned database tables and the report).
  - [ ] 9.4 Draft the upstream issue for kit119/D-tipitaka (characters, counts, volumes, examples) for the maintainer to send.
  - [x] 9.5 Update `docs/thai-tipitaka-bundle.md` §1 (the source rules: glyph encoding mapped, not repaired; reported upstream).

- [ ] 10.0 Real-data tests, re-bootstrap, metrics, docs

  **Spec:** the success metrics of the PRD §8. The re-bootstrap is the maintainer's long job: tell them the memory cap and parallelism before it starts.

  - [ ] 10.1 Ignored real-data test in `backend/tests/test_thai_fulltext.rs` against the dist indexes (read-only): the compound-part queries reach the S-1 numbers; `ปฐมฌาน`, `ทิฏฐิ`, `ฐาน` find every Mahamakut document Contains finds; `ปฏิจฺจสมุปฺปาท` in Siam Rath Fulltext ≥ Contains; each Pāli query gives the same documents with and without phinthu; a Roman query returns no `siam` result.
  - [ ] 10.2 Ask the maintainer to re-bootstrap `--only-bundles thai_tipitaka --only-languages th` (doc §1.2 step 3), with the cap and parallelism stated; then run 10.1 and the existing Thai tests (`test_thai_search_options`, `test_thai_tipitaka_real_commentary`).
  - [ ] 10.3 Re-run the bench (5.0) on the rebuilt data and check the PRD success metrics; write the numbers into the doc.
  - [ ] 10.4 `docs/thai-tipitaka-bundle.md` §8: the v2 analyzers table, the fold, phinthu handling, compound splitting, the measured results; §7: Roman queries never match Siam Rath. Describe current behaviour only (no history).
  - [ ] 10.5 `PROJECT_MAP.md` (new files), `docs/README.md` / `CLAUDE.md` only if a rule changed.
  - [ ] 10.6 `make test` passes (QML and Rust); `make build -B` builds.
  - [ ] 10.7 Ask the maintainer to try a few Thai searches in the app by hand (list them: `สติ`, `ปฐมฌาน`, `กำหนดรู้`, `อริยสัจ 4`, `ปฏิจจสมุปปาท` in Siam Rath).
