# Tasks: Thai Tipiṭaka bundle

Source PRD: [2026-11-24-174219-prd---thai-tipitaka-bundle.md](./2026-11-24-174219-prd---thai-tipitaka-bundle.md)

## Phases

The feature ships in two phases (PRD §1, §4.3a):

- **Phase 1 (this task list): DN and MN.** The four canon editions with the Mahamakut commentary (task 14.0), and every app-side part of the feature.
- **Phase 2: SN, AN, KN, Vinaya, Abhidhamma.** Done in the alignment tool, with its own task list (task 13.0). It needs no app code change, only the tool, its overrides and a re-bootstrap.

**First, a usable bundle (maintainer, 2026-11-25).** The work goes first to what is needed to download, import, read and remove the bundle: 4.0, then 6.0, 7.0, 8.0 and the parts of 9.0 that reading needs. Refinements are kept here as sub-tasks marked **Deferred**, to do after that. The Thai fulltext index (5.0) is done: the bundle archive carries its two index folders.

Alignment lives in the **alignment tool** (`thai-tipitaka-parser`, in `bootstrap-assets-resources/thai-tipitaka/`, its own git repo) from the start. The bootstrap reads only the tool's aligned database.

## Relevant Files

### Alignment tool (`bootstrap-assets-resources/thai-tipitaka/thai-tipitaka-parser/`, own git repo)

- `src/load.rs` - Checks the dumps' sha256s and row counts, streams the bzip2 SQL into `tmp/d-tipitaka.sqlite3` in batches.
- `src/layout.rs` - Layout normalization: indents, line joining (Pāli with a space, Thai without, except after numbers and punctuation), space collapsing.
- `src/parse.rs` - Pages → notes and body lines → blocks (`heading`, `paragraph`, `text`, `verse`, `end_line`) and footnotes, per edition; the observed layout is documented at its top; issues for the report.
- `src/aligned_db.rs` - The aligned DB schema (`SCHEMA_SQL`, `SCHEMA_VERSION`).
- `src/edition.rs`, `src/paths.rs`, `src/main.rs` - Editions, default paths, CLI (`load`, `parse`, `stats`, `align`).
- `src/lib.rs` - Includes the one romanizer with `#[path = "../../../../simsapa/backend/src/thai_pali.rs"]`.
- `src/sc.rs` - SuttaCentral inputs: tree order, first `sya` reference (a Siam Rath page), `/pli/ms` titles (read-only), the sc-data commit.
- `src/align.rs` - Siam Rath alignment (`sya` page, title, close title, order), the Thai editions by shared paragraph numbers, the Mahamakut canon cut, footnote assignment, acceptance and thresholds.
- `src/overrides.rs` - Parses `../alignment-overrides.toml`.
- `src/pipeline.rs` - The `align` run and outputs; the real-data tests (sya pages, pinned placements, romanizer vs `/pli/ms` and `vidyut-lipi`).
- `src/report.rs` - `thai-tipitaka-alignment-report.md` / `.tsv`.
- `docs/alignment.md` - The alignment, its findings and how to read the report.
- `Cargo.toml` - `serde_json` (`preserve_order`); `vidyut-lipi =0.2.0` as a dev-dependency only.
- `src/commentary.rs` - **New** (14.0). The Mahamakut commentary gaps (from `align::cut_mbu_canon`) cut into sections: introduction, commentary (opening to the last closing, its end lines, a book's conclusion), unclassified (reported, left out); opening/closing forms with the source's typos; heading counts per volume; `commentary_title_differs`. `align.rs`: `VolumeAlignment.commentary_gaps`, `owner_footnotes()` (notes over placements and sections), a canon's second closing line and vagga closing stay with it. `aligned_db.rs` writes `commentary_sections` / `commentary_section_uids` and their blocks and notes; `report.rs` the "Mahamakut commentary" part; `pipeline.rs` the ignored `test_real_mbu_commentary_sections`.
- `CLAUDE.md`, `README.md`, `tasks/`, `docs/aligned-db.md`, `docs/source-layout.md` - Scope and rules, the aligned DB contract with the bootstrap, the source layout and the parser's decisions.

### Bootstrap (`bootstrap_cli/`)

- `bootstrap_cli/src/bootstrap/thai_tipitaka.rs` - **New.** The bundle step. Done: read the aligned DB (accepted collections only, `schema_version` checked), `render_html()` / `render_plain()` (header list, `<h1>`, `siam-<n>` anchors, MCU's `siam-ref` class, endnotes via `footnotes::marker_html()` / `definitions_html()`), `build_records()`, `insert_records()`, `load_pali_titles()`; fixture tests and the ignored real-data test; `bootstrap_bundle()` writes the bundle DB, the `.sizes.json` sidecar (`BundleSidecar`) and the DB-only archive, and copies the report next to the archive; `royal_nikayas()`, `check_lang_th_without_bundled_royal()`, `source_counts()`; ignored `test_real_data_bundle_step`. `build_bundle_indexes()`: the bundle's index folders go into the archive and their sizes into the sidecar. `CommentarySection`, read where the Mahamakut canon is accepted; `build_commentary_records()` merges sections into CST units (`<unit>/th/mbu`), `CommentaryMergeReport`, `log_commentary_report()`; `bootstrap_bundle()` takes the `att_units`.
- `bootstrap_cli/src/bootstrap/tipitaka_xml.rs` - `att_units()`: the CST aṭṭhakathā unit of each mūla text, from the fragments DB (`kept_commentary_rows()`, shared with `store_commentary_table()`).
- `backend/tests/test_thai_tipitaka_real_commentary.rs` - **New, ignored.** The real bundle archive installed into a temporary app folder: "Commentaries in Search" in three modes, "Commentaries in Translations", the **a** button.
- `bootstrap_cli/src/bootstrap/source_paths.rs` - `THAI_TIPITAKA_DIR`, `THAI_TIPITAKA_ALIGNED_DB_SUBFILE`, `THAI_TIPITAKA_REPORT_SUBFILES`, `thai_tipitaka_aligned_db()`.
- `bootstrap_cli/src/bootstrap/preflight.rs` - `PreflightSteps::thai_tipitaka` (by `th` or `--only-bundles`), `language_filter()`; the aligned DB is a required source under it.
- `bootstrap_cli/src/bootstrap/mod.rs` - Reads the aligned DB before the languages, runs the bundle step after them, then the `suttas_lang_th` guard; `write_release_info()` writes the `bundle` object (`BundleInfo`, `attach_bundles()`) and `suttas_bundles`; `create_language_archive()` takes a list of index folders.
- `bootstrap_cli/src/bootstrap/suttacentral.rs` - `SuttaCentralImporter::with_bundled_royal_nikayas()`, `drop_bundled_siam_rath()`: the `th` import leaves out the `siam_rath` texts of the nikayas the bundle carries in Royal.
- `bootstrap_cli/src/main.rs` - `--only-bundles <codes>` (conflicts with `--skip-languages`); `--only-languages th` also selects the bundle.
- `bootstrap-assets-resources/thai-tipitaka/` - **New folder** (outside the repo): `D-tipitaka/` (clone of the upstream dumps, read from `1.2/`), `README.md` (URL, commit SHA, sha256s), `alignment-overrides.toml` (tool inputs); `thai-tipitaka-aligned.sqlite3` and the report (tool outputs, bootstrap input).

### Backend (`backend/`)

- `backend/src/sutta_bundles.rs` - **New.** The one bundle registry table: language, bundle code, sources, index folder names; `bundle_for_language()`, `bundle_by_code()`, `bundle_for_source()`, `index_folder_for_record()`, `is_bundle_source()`, `same_bundle_family()`, `parse_index_folder_name()`, `removal_other_language_sources()`, `removal_index_folders()`; `LanguageBundleEntry`, `language_bundles_from_json()`, `collections_label()` (the `bundle` objects of `languages.json` for the download windows and `simsapa setup`).
- `backend/src/thai_pali_lookup.rs` - **New.** The app's lookup wrappers over `thai_pali_to_roman()`: `thai_pali_query_to_roman()` (`ฯ` → `.`), `selection_text_for_lookup()`, `dpd_search_query_to_roman()`. Kept out of `thai_pali.rs`, which holds only what the alignment tool shares.
- `backend/src/thai_pali.rs` - **New.** `thai_pali_to_roman()`, `is_thai_script_pali_uid()`, `has_thai_script()`, and the shared Thai digit helpers `thai_digit_value()` / `thai_digits_to_arabic()` / `parse_thai_number()` / `thai_digits()` (Arabic → Thai, for the printed paragraph numbers). Std-only (the tool includes it); `ฎ` unmapped, `์` / `ั` silent (they occur in `pali_siam` only as stray line-end characters).
- `backend/src/lib.rs` - Register the new modules; `check_remove_lang_index_dirs()` accepts `<code>.<bundle>` (done, via `parse_index_folder_name()`); `check_vacuum_appdata()` (STARTUP-TRACE bracketed) and the `vacuum_appdata_marker` path; `write_vacuum_appdata_marker()` (done).
- `cpp/gui.cpp` - Runs `check_vacuum_appdata()` on a thread behind `AppdataVacuumWindow.qml`, just before `init_app_data()` (done; `backend_cli/src/startup.rs` runs it with a stderr line).
- `bridges/assets/qml/AppdataVacuumWindow.qml` - **New.** "Freeing disk space…" startup window; no bridge, refuses to close.
- `backend/src/appdata_vacuum.rs` - **New.** `vacuum_appdata_if_marked()`: free-space check, `VACUUM INTO` a copy beside the database, sync, rename; `VacuumOutcome`.
- `backend/tests/test_appdata_vacuum.rs` - **New.** The marker is consumed and the file shrinks; kept when space is short; a leftover copy; no database.
- `backend/tests/test_bundle_import_cost.rs` - **New, ignored.** Times the `th` and bundle imports and the compaction on a copy of the dist appdata in `target/tmp`.
- `backend/src/search/thai_segmenter.rs` - **New.** `ThaiSeg1Tokenizer`: `nlpo3` newmm with the embedded word lists, word-like segments with byte offsets; the pinned-list test.
- `backend/src/search/thai_words/` - **New.** `words_th.txt` (PyThaiNLP, CC0, pinned commit), `simsapa_words_th.txt` (names, Pāli terms), `README.md` (source, sha256, the new-analyzer rule).
- `backend/src/search/tokenizer.rs` - `AnalyzerSet`, `analyzer_set_for_target()`; `th_seg1_*` and `pli_thai1_*` registered on every index beside the legacy `{lang}_*`.
- `backend/src/search/schema.rs` - `build_sutta_schema_for_target()`, `build_sutta_schema_with()`; the title field takes the set's `fold`.
- `backend/src/search/searcher.rs` - Sutta indexes keyed by folder, `folder_language()`, `folders_to_search()`; `field_tokenizer_name()` for the Show All Snippets ranges and the debug report.
- `backend/src/search/indexer.rs` - `SuttaIndexTarget`, `build_sutta_index_target()`, `get_sutta_index_targets()`, `IndexStep.folder`; a folder with another schema is rebuilt from empty.
- `backend/src/cli_support.rs` - Sutta index steps per folder; `index_dirs_for()` of a language includes its bundle folders.
- `backend/src/storage_diagnostics.rs` - Registers the folder's language; `fulltext_status.rs` unchanged (counts folders).
- `backend/tests/test_thai_fulltext.rs` - **New.** Multi-folder search, Siam Rath under `pli`, per-folder analyzers, a legacy `th_stem` index beside `th_seg1`, Thai highlights, a rebuild over a legacy index.
- `backend/tests/test_search_normalization.rs` - Thai Contains hits and Thai query normalization.
- `backend/tests/test_pali_edition_uid_match.rs` - A bare `mn1` lists `mn1/pli/siam` too when the DB holds it.
- `backend/tests/data/gloss_headwords_snapshot/SN15.1_p2.json`, `skip_common.json` - Regenerated for the shipped `paṭhamaṁ` agent-checked row.
- `backend/src/asset_helpers.rs` - `import_suttas_lang_to_appdata()` also imports `suttas_bundle_*.sqlite3` (`is_sutta_import_db_name()`); `ATTACH`-based `import_suttas_from_db()` in one transaction with no `canonicalize()` (`SUTTAS_IMPORT_COLUMNS`); `clear_replaced_sutta_index_dirs()` removes an `index/suttas/<folder>/` before an archive's new copy is moved in.
- `backend/src/db/appdata.rs` - `remove_sutta_languages()` removes the linked bundle through `delete_sutta_language_rows()` and writes every folder of `removal_index_folders()` to the marker; `installed_bundle_codes()` / `installed_bundles()`; writes `vacuum_appdata.txt` when rows were deleted; `sort_suttas()` puts `siam` after `cst` (done).
- `backend/src/db/mod.rs` - `installed_bundles()` pass-through.
- `backend/src/app_data.rs` - `export_download_languages()` through `download_languages_to_export()` (adds an installed bundle's language); `default_english_for_pali()` (a `siam` text takes `th/royal`, done), `refresh_language_caches()`.
- `backend/src/helpers.rs` - `related_text_lookup()` same-bundle tier and `pli/` step excluding `siam` (done); `normalize_dpd_search_query_split()`, the Dictionary DPD stream's query (a Thai-script query romanized), used by `query_task.rs` `dpd_query_text`.
- `backend/tests/test_thai_pali_lookups.rs` - **New.** A `/pli/siam` selection finds `puthujjana`, a `/th/` one is unchanged, the Dictionary DPD stream romanizes while Contains keeps the Thai.
- `backend/src/sutta_display.rs` - `columns_can_align()` with `text_family()`: the bundle family (done).
- `backend/src/pali_edition.rs` - Comment at `hide_twins_sql()`: a `siam` record is never a twin (done).
- `backend/src/types.rs`, `backend/src/search/types.rs`, `backend/src/query_task.rs`, `backend/src/search/searcher.rs`, `backend/src/app_settings.rs`, `backend/src/app_data.rs` - `include_siam_mula` filter (SQL by uid suffix `SIAM_UID_LIKE_PATTERN`, Tantivy by `source_uid`), setting `include_siam_mula_in_search_results` and its getter/setter.
- `backend/src/db/appdata.rs` - `has_siam_records()`.
- `backend/src/search/indexer.rs` - Comment at the twins load: why a `siam` record is never a twin.
- `backend/tests/test_thai_search_options.rs` - **New.** Own binary on a temporary database and indexes: the Siam Rath option, a `siam` record under every `pali_edition`, "Commentaries in Search" hiding `…att/th/mbu`, in Fulltext, Contains and Title search.
- `backend/examples/fts_bench.rs`, `backend/tests/*` (filter literals) - `include_siam_mula: true`.
- `docs/text-processing-for-contains-match-and-fulltext-match-search.md` - Siam Rath is never a twin.
- `backend/src/cli_support.rs` - CLI filters pass `include_siam_mula: true`.
- `backend/tests/test_import_suttas_from_db.rs` - **New.** The `ATTACH` import on temp DBs: replace by uid, range fill, FTS5 integrity, a path with `#`, `?`, `%`.
- `backend/tests/test_related_sutta_uids.rs`, `backend/tests/test_cst_column_alignment.rs`, `backend/tests/test_fulltext_search_results.rs` - Thai Tipiṭaka cases: commentary tier, Siam Rath default column, Repeat Pāli with Siam Rath, sort order.
- `backend/tests/test_sutta_bundle_removal.rs` - **New.** Removal of `th` with the bundle on a temp DB, `installed_bundle_codes()`, `download_languages_to_export()`; the rebuild's folders and one folder per record.
- `backend/src/update_checker.rs` - Tolerates `suttas_bundles` (no change); `test_release_entry_with_suttas_bundles`.
- `backend/Cargo.toml` - `nlpo3 = "=1.4.0"`.
- `assets/languages.json` - The `th` entry gains a `bundle` object.

### API, CLI

- `api/src/helpers.rs` - API filters pass `include_siam_mula: true`.
- `backend_cli/src/setup.rs` - `install_archives()` imports `suttas_bundle_*` and clears a replaced index folder before the move (done; test `test_bundle_archive_is_imported_and_replaces_its_index_folder`). `available_languages()` reads the `bundle` object (`LanguageInfo.bundle`); `setup_urls()` adds the bundle URL for `th`; `bundle_notes()`.
- `backend_cli/src/db_upgrade.rs` - The upgrade's URLs include the bundle (`test_upgrade_urls_with_th_fetch_the_bundle`), and its archive list names it.

### Bridges and QML (`bridges/`)

- `bridges/src/asset_manager.rs` - `download_urls_and_extract()` imports `suttas_bundle_*.tar.bz2` and clears a replaced index folder before the move; `get_available_languages()` keeps `code|name|count`; `get_language_bundles()` (JSON), `get_installed_bundles()`.
- `bridges/src/sutta_bridge.rs` - `get/set_include_siam_mula_in_search_results`, `has_siam_records()`.
- `bridges/assets/qml/com/profoundlabs/simsapa/AssetManager.qml`, `.../SuttaBridge.qml` - qmllint stubs.
- `bridges/assets/qml/LanguageBundleHelper.qml` - **New.** The shared language ↔ bundle rule: `is_bundle_checked()`, `toggled_input_text()`, `urls_for_languages()`, the description, size and removal texts.
- `bridges/assets/qml/LanguageBundleCheckBox.qml` - **New.** The bundle checkbox with description and size, bound to a selector's selection.
- `bridges/assets/qml/tst_LanguageBundleHelper.qml` - **New.** QML test of the helper and of the checkbox wired to a `LanguageListSelector`.
- `bridges/assets/qml/DownloadAppdataWindow.qml` - Thai Tipiṭaka checkbox, URL list, size warning.
- `bridges/assets/qml/SuttaLanguagesWindow.qml` - Download and Remove checkboxes.
- `bridges/assets/qml/LanguageListSelector.qml` - Unchanged API; used by the helper.
- `bridges/assets/qml/SuttaSearchWindow.qml` - "Siam Rath Mūla in Search" checkbox; relabelled commentary options. (No change for the lookups: the text arrives romanized.)
- `bridges/assets/qml/WordSummary.qml` - Unchanged: receives the romanized query.
- `bridges/src/api.rs` - `/summary_query?uid=` and `/sutta_menu_action` `uid`: romanize a Siam Rath selection (`selection_text_for_lookup()`) for lookup-selection and gloss-selection.
- `bridges/src/sutta_bridge.rs` - The break-down selector in `results_page()` takes `normalize_dpd_search_query_split()`.
- `bridges/build.rs` - Add new QML files to `qml_files`.

### Reader (`src-ts/`)

- `src-ts/column_bar.ts`, `src-ts/column_bar.test.ts` - Labels of `siam`, `royal`, `mcu`, `mbu` (tests only; the order comes from the route).
- `assets/sass/suttas.sass`, `assets/css/suttas.css` - `.suttacentral.thai-tipitaka` takes Sarabun, also for the Thai-script `/pli/siam`; bold paragraph numbers, the lighter MCU `.siam-ref`, the centred `p.end-line`.
- `src-ts/pali_word.ts`, `src-ts/pali_word.test.ts`, `src-ts/simsapa.ts` - `source_uid_of_node()` / `selection_source_uid()` (exposed as `window.ssp_source_uid_of_node`): the record a selection is in.
- `assets/js/suttas.js` - Sends the source uid with `/summary_query` and `/sutta_menu_action`; caches it with the mobile selection text.

### Docs

- `docs/thai-tipitaka-bundle.md` - **New** feature doc.
- `CLAUDE.md`, `docs/README.md`, `PROJECT_MAP.md`, `docs/sutta-navigation-tree.md`, `docs/fulltext-index-storage-and-file-locking.md`, `docs/user-data-and-sqlite-analyze.md`, `docs/language-download-implementation.md`, `docs/backend-cli-and-npm-package.md`, `docs/simsapa-cli-and-localhost-api.md`, `docs/releases-info-and-fallback.md`, `docs/bootstrap-preflight.md`, `docs/sutta-display-settings-and-multi-column-view.md` (§9: the bundle family, the Siam Rath default column, done) - Updates (`docs/sutta-navigation-tree.md`: the bundle tier of the source preference, done; `docs/bootstrap-preflight.md`: the `thai_tipitaka` step flag and `--only-bundles`, done; `docs/language-download-implementation.md` "Language bundles", the CLI docs and `PROJECT_MAP.md`: the bundle download, done in 8.0).

### Notes

- Backend tests run against the dist `appdata.sqlite3`; fixtures use `dummy-` uids and delete exactly what they insert.
- Build through the `Makefile` (`make build -B`), never `cmake` directly.
- Rust tests: `cd backend && cargo test`, `cd bootstrap_cli && cargo test`, `cd api && cargo test`, `cd backend_cli && cargo test`; `make rust-test` runs all four. QML: `make qml-test`. TypeScript: `npx jest src-ts/column_bar.test.ts`.
- The full bootstrap and the ignored real-data tests are heavy jobs: check language servers, `free -h`, `df -h .` in the dist folder, and run them under `systemd-run --user --scope -p MemoryMax=… -p MemorySwapMax=2G` with limited parallelism. Tell the maintainer the cap before a bootstrap.
- Adding a crate to `backend/Cargo.toml` triggers a large rebuild: warn first, and run the build capped.
- A fresh `backend/target` for the full `cargo test` with debug info takes over 40 GB (about 95 test binaries) and filled the disk on 2026-11-25. Run it with `CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0` (about 4 GB), and check `df -h .` first.

## Instructions for Completing Tasks

**IMPORTANT:** As you complete each task, you must check it off in this markdown file by changing `- [ ]` to `- [x]`. This helps track progress and ensures you don't skip any steps.

Example:
- `- [ ] 1.1 Read file` → `- [x] 1.1 Read file` (after completing)

Update the file after completing each sub-task, not just after completing an entire parent task.

## Tasks

### 1.0 Backend foundations

**Specs.**

- The registry is a `const` table, the only place the bundle's facts are written:
  ```rust
  pub struct SuttaBundle {
      pub code: &'static str,             // "thai_tipitaka"
      pub language: &'static str,         // "th" — the selection that brings it
      pub sources: &'static [(&'static str, &'static str)], // (language, source_uid): ("pli","siam"), ("th","royal"), ("th","mcu"), ("th","mbu")
  }
  pub const SUTTA_BUNDLES: &[SuttaBundle] = &[ … ];
  ```
  Derived helpers: `bundle_for_language(lang) -> Option<&SuttaBundle>`, `bundle_index_folder(bundle, lang) -> String` (`"th.thai_tipitaka"`), `index_folder_for_record(language, source_uid) -> String` (the bundle folder or the language), `same_bundle_family(lang_source_a, lang_source_b) -> bool`, `parse_index_folder_name(name) -> Option<(lang, Option<bundle>)>`.
- **`same_bundle_family()` requires the same language as well as one bundle.** `th/royal` ~ `th/mbu` is true; `pli/siam` ~ `th/mbu` is false. Otherwise the `source_rank` tier of task 9.1 would rank `mn1.att/th/mbu` above `mn1.att/pli/cst` from `mn1/pli/siam`, against PRD item 11 ("From `mn1/pli/siam` the Pāli commentary still opens").
- `thai_pali_to_roman(&str) -> String` is pure, and the same function is used by alignment (task 3, in the tool via `#[path]`), selection lookups (task 10) and the Dictionary search. `thai_pali.rs` stays std-only for that reason.

**Depends on:** nothing.

- [x] 1.0 Backend foundations: the bundle registry table and `thai_pali_to_roman()` (PRD §4.5 items 29, 31; §4.7 item 37; §4.8 item 42)
  - [x] 1.1 Read `docs/language-download-implementation.md`, `docs/fulltext-index-storage-and-file-locking.md` and `docs/sutta-navigation-tree.md` ("The m | a | t buttons").
  - [x] 1.2 Create `backend/src/sutta_bundles.rs` with `SuttaBundle`, `SUTTA_BUNDLES` and the derived helpers above; register it in `backend/src/lib.rs`.
  - [x] 1.3 `parse_index_folder_name()`: `"th"` → `("th", None)`, `"th.thai_tipitaka"` → `("th", Some("thai_tipitaka"))`; each part non-empty `[A-Za-z0-9_-]+`; refuse `..`, `/`, `\`, empty parts, a second `.`. Unit tests, including `../x` and `th..x`.
  - [x] 1.4 Unit tests for `index_folder_for_record()` (`("pli","siam")` → `pli.thai_tipitaka`, `("pli","ms")` → `pli`, `("th","royal")` → `th.thai_tipitaka`, `("th","dhiranando")` → `th`) and `same_bundle_family()` (`th/royal`~`th/mbu` true; `th/royal`~`pli/siam` false; `pli/siam`~`th/mbu` false; `en/sujato`~`pli/cst` false; `th/dhiranando`~`th/royal` false).
  - [x] 1.5 Create `backend/src/thai_pali.rs` with `thai_pali_to_roman()`: consonant table with inherent `a`; `ฺ` as virama; `ํ` → `ṁ` (the app-wide niggahīta); `ญ` → `ñ`, retroflexes `ฏ ฐ ฑ ฒ ณ` → `ṭ ṭh ḍ ḍh ṇ`, `ฬ` → `ḷ`; independent vowels `อ`-based (`อ`, `อา`, `อิ`, `อี`, `อุ`, `อู`, `เอ`, `โอ`); dependent vowels `า ิ ี ุ ู` and pre-posed `เ` `โ` `ไ` (reorder before the consonant cluster they precede); Thai digits `๐–๙`. Cross-check the tables against Aksharamukha / `paliscript`.
  - [x] 1.6 Unit tests on a hand-made list (at least: `ปุถุชฺชโน` → `puthujjano`, `ปฏิจฺจสมุปฺปาโท`, `สํยุตฺต`, `พฺรหฺมชาล`, `เมตฺตา`, `ไตฺร`/edge cases, `๑๒๓` → `123`). The full heading test against `/pli/ms` titles is added in task 3 (it needs the data).
  - [x] 1.7 Add `is_thai_script_pali_uid(uid) -> bool` (`uid` ends with `/pli/siam`) in `thai_pali.rs`, with tests.
  - [x] 1.8 `cd backend && cargo test sutta_bundles thai_pali` passes; `make build -B` builds.

### 2.0 Alignment tool: project, loading and parsing (phase 1: DN, MN)

**Specs.**

- The project `thai-tipitaka-parser` in `bootstrap-assets-resources/thai-tipitaka/` (settled with the maintainer, PRD §8 Q11), with its own `CLAUDE.md`, `tasks/`, tests and git repo (PRD §4.3a). It is not a crate of the simsapa workspace. It reads the dumps from the `D-tipitaka/` clone there.
- Dumps: `pali_siam`, `thai_royal`, `thai_mcu`, `thai_mbu` from kit119/D-tipitaka 1.2. They are **SQLite dumps** (`CREATE TABLE`, `INSERT INTO "…" VALUES(…)`), so the load is bzip2 decompression plus `execute_batch`, with no statement rewriting. About 555 MB, seconds. Loaded into a temp DB in the tool's temp folder, never in the dist folder.
- Schemas: `pali_siam (volume, page, items, content)`, `thai_royal (volume, page, items, content)`, `thai_mcu (volume, page, items, header, footer, display, content)`, `thai_mbu (volume, volumn_orig, page, items, content)`. `items` lists the paragraph numbers on the page.
- Parsing produces, per edition and volume, a sequence `Vec<Block>`: `Block::Heading { text, page }`, `Block::Paragraph { number: Option<u32>, mcu_own_number: Option<u32>, text, page }`, `Block::EndLine { text, page }` (`ปฐมํ ฯ`, `จบสูตรที่ ๑`), plus footnotes keyed by marker.
- Observed layout:
  - Siam Rath footnotes are page-end lines starting with `#` (`#๑ ม. ยุ. เทเสสฺสามิ ฯ`), with inline digit markers in the text (`เทสิสฺสามิ ๑ ตํ`).
  - A page can end mid-paragraph, and the footnote lines then sit between the two halves.
  - Headings are tab-indented lines.
  - Royal also has in-sutta section headings (`กำหนดภูมินัยที่ ๑ …`).
  - Mahamakut footnotes are inline `๑. ปาฐะ…` lines, the same form as numbered lists (PRD item 12).
- Layout normalization only: join pages, join `-\n` broken words, collapse runs of spaces to one, convert Thai digits in numbers. Keep single spaces. No text repair.
- The romanizer is `simsapa/backend/src/thai_pali.rs`, included by `#[path]` (PRD item 18d). Do not copy it.

**Depends on:** 1.0 (`thai_pali.rs`).

- [x] 2.0 Alignment tool: project, loading and parsing (PRD §4.1, §4.3a, §4.2 items 8–9, 12)
  - [x] 2.1 Download the four `1.2/*.sql.bz2` files into `bootstrap-assets-resources/thai-tipitaka/`; write `README.md` with the upstream URL, the pinned commit SHA and each file's sha256. (The maintainer cloned the repo to `thai-tipitaka/D-tipitaka/`; the tool reads `1.2/` from the clone, commit `645aa338…`.)
  - [x] 2.2 Settle the tool's name and home with the maintainer (PRD §8 Q11); create the project: `Cargo.toml` (edition 2024, `anyhow`, `rusqlite` or `diesel`, `bzip2`, `regex`, `serde`, `toml`, `clap`), `CLAUDE.md` (scope, the never-repair rule, the memory-cap rule for real-data tests), `tasks/`, `README.md`.
  - [x] 2.3 Include `simsapa/backend/src/thai_pali.rs` with `#[path]`; add a test in the tool that uses it, and a comment at the top of `thai_pali.rs` that it must stay std-only because the tool includes it.
  - [x] 2.4 `load_dumps(dir, temp_db_path)`: stream bzip2 into `execute_batch`; check that the row counts (21,915 / 19,697 / 25,155 / 62,380) and the sha256s match the README.
  - [x] 2.5 Define the aligned DB schema (PRD item 18c): `placements`, `blocks`, `footnotes`, `commentary_sections`, `acceptance`, `meta`. Write it down in the tool's docs as a contract with the bootstrap. Phase 2 adds rows, not columns.
  - [x] 2.6 Inspect DN and MN (volumes 9–14; Mahamakut `volumn_orig` 9–14) in all four editions: headings, `[n]` / `{n}`, footnote markers and blocks, end lines, Mahamakut commentary headings and closings. Record the patterns in a comment block at the top of the parser and in the tool's docs.
  - [x] 2.6a Count the Thai spelling-style marks in `pali_siam`: `์` (thanthakhat), `ั` (mai han-akat, as in the `สังฆ` spelling), `ึ`, `ะ`, `ำ`, and `ฎ`. `thai_pali_to_roman()` follows the Siam Rath style (`ฺ` / `ํ`) and treats `์` and `ั` as silent, while Aksharamukha's "Sajjhaya" spelling reads `์` as a virama and `ัง` as `ังฺ`. If `์` or `ั` occur in Pāli text, adopt that handling in `thai_pali.rs` (written from the behaviour, not ported: Aksharamukha is GPL/AGPL and Simsapa is Apache-2.0) and add tests; if `ฎ` never occurs, drop its mapping.
  - [x] 2.7 `join_pages()` per volume (and per `volumn_orig` for Mahamakut), keeping a page index per block for the report; footnote lines that fall inside a page-broken paragraph are lifted out, and the paragraph is joined.
  - [x] 2.8 `normalize_layout()`: line-break hyphen joining (`ของ-\nพระอริยะ` → `ของพระอริยะ`), collapse space runs, keep single spaces.
  - [x] 2.9 `parse_blocks()`: headings, end lines, `[n]` paragraphs (Siam Rath, Royal, Mahamakut), `{n}` + `[n]` for MCU (`{n}` = Siam Rath number, `[n]` = MCU's own), Thai → Arabic digits for the numbers only.
  - [x] 2.10 `parse_footnotes()`: Siam Rath `#` page-end notes and MCU `footer`; drop MCU `header` and `display`; Mahamakut inline notes identified by the marker in the text above (PRD item 12), unplaced lines reported.
  - [x] 2.11 Fixture-based unit tests (small excerpts copied into the test module): page joining with a footnote between the halves, hyphen joining, space collapsing, `[n]`/`{n}` parsing, end lines, footnote extraction, MCU chrome dropped, a Mahamakut footnote vs. a numbered list.
  - [x] 2.12 The tool's tests pass.

### 3.0 Alignment and the report (phase 1: DN, MN)

**Specs.**

- Input: `sc-data/sc_bilara_data/reference/pli/ms/**/*_reference.json` (first `sya<vol>.<n>` per sutta), SuttaCentral sutta order per volume, `/pli/ms` titles from the dist appdata (read only).
- Output: `placements` rows `{ edition, collection, sc_uid, method: sya | title_order | override | range, volume, first_paragraph, last_paragraph, pages }` and their `blocks`, plus `Disagreement { uid, sc_ref, found_paragraph }`, plus left-out entries with a reason.
- **Boundaries in DN and MN** come from the Siam Rath sutta heading before the first `[n]`. The title check is the romanized heading against the `/pli/ms` title. Measured (PRD item 15): DN 30/34 and MN 136/152 land directly on a boundary line in Siam Rath; the "other line before" cases are mostly footnote lines or page breaks; DN 1 and MN 4 are numbering offsets (MN 47) for overrides.
- Overrides TOML, keyed by edition, volume and uid (pattern of `navigation-blurb-overrides.toml`):
  ```toml
  [[override]]
  edition = "siam"     # siam | royal | mcu | mbu
  volume = 12
  uid = "mn47"
  paragraph = 535      # or heading = "…"
  ```
- Acceptance per edition × collection: uid order, no paragraph assigned twice, coverage ≥ threshold (config, default 0.95), stored in `acceptance`. Every collection other than DN and MN is `not_attempted`.

**Depends on:** 2.0.

- [x] 3.0 Alignment and the report (PRD §4.3, §4.3a)
  - [x] 3.1 Load the SuttaCentral `sya` references: map each mūla uid to its first `sya<vol>.<n>`, and list the suttas of each volume in SuttaCentral order. **`<n>` is the Siam Rath page, not the paragraph number** (`mn2`: `sya12.12`–`sya12.20`, the pages of its paragraphs 10–19); the aligner places a sutta at a heading on that page.
  - [x] 3.2 Siam Rath aligner for DN and MN, per volume: place each sutta at the heading before its `sya` paragraph, and check that the romanized heading matches the `/pli/ms` title (normalized comparison: lowercase, diacritics-insensitive, strip `suttaṃ` / `suttanta` endings and numbers).
  - [x] 3.3 Fallback (step 14.4): when `sya` disagrees or is missing, place by title and order between already placed neighbours; log a `Disagreement`.
  - [x] 3.4 Parse `alignment-overrides.toml` and apply overrides before the automatic steps; an override naming an unknown uid or paragraph is an error. Add the DN/MN overrides the report asks for (none needed: the file holds only its format comment).
  - [x] 3.5 Align Royal (`[n]`), MCU (`{n}`) and the Mahamakut canon (`[n]` within `volumn_orig`) to the Siam Rath placements by the shared paragraph numbers; check that the Royal sutta heading (`๑. มูลปริยายสูตร`) stands at the same boundary, and report where not. A Mahamakut placement ends at the canon's closing line (`มูลปริยายสูตรที่ ๑ จบ.`); the commentary after it goes to the commentary sections (14.0).
  - [x] 3.6 Acceptance checks and the per-collection threshold config (a `const` table, maintainer-editable); write `acceptance` rows, `not_attempted` for every collection outside phase 1. MCU MN passes at 145/152 (0.954) because the dump's MCU volume 13 stops at MN 93; the maintainer keeps it in (2026-11-25), to revisit later.
  - [x] 3.7 Write the report beside the aligned DB: `thai-tipitaka-alignment-report.md` and `.tsv`, with per edition × collection counts (by `sya`, title/order, override, range, left out), every `Disagreement`, and the Mahamakut commentary (heading counts, sections, unclassified runs; 14.2). Also the parser's issues per edition and volume (`parse::IssueKind`: merged pages, notes without markers, markers without notes, misnumbered markers — in Siam Rath volume 13 the marker ๔ is nearly always printed ๓ — stray line-end marks, paragraphs missing from `items`, unplaced note lines) and missing paragraph numbers (Mahamakut DN 230).
  - [x] 3.8 Ignored regression test against the real dumps (PRD item 15): for each `*_reference.json`, first `sya<vol>.<n>`. Done as `test_real_sya_references_are_siam_pages`: all 4,640 name a page of `pali_siam`. The counts planned here (Royal 4,274 / MCU 4,192 / Mahamakut 4,157 / Siam Rath 4,273) read `<n>` as a paragraph number and are not asserted.
  - [x] 3.9 Ignored test that pins the accepted DN and MN placements (counts per method and edition), so phase-2 rule changes cannot move them unnoticed.
  - [x] 3.10 Ignored test: `thai_pali_to_roman()` of every DN/MN Siam Rath heading that aligned by `sya` matches its `/pli/ms` title (report the mismatch list; fix the romanizer, not the data). Also convert each heading with `vidyut-lipi` (MIT; `Scheme::Thai` → `Scheme::Iast`), a **dev-dependency of the tool only**, never shipped (it pulls in `clap` and `wasm-bindgen`). Report every heading where the two romanizers disagree beside the `/pli/ms` mismatches. Its Thai tests are Sanskrit-only, so a disagreement is a lead to check, not a verdict.
  - [x] 3.11 Unit tests on fixtures for 3.2–3.5 (a two-sutta volume, a disagreement, an override, a Royal heading off by one paragraph).

### 4.0 Record rendering (bootstrap)

The Mahamakut commentary is task 14.0: the Mahamakut canon placements end at the canon's closing line (task 3.2), and the commentary after it is cut into `commentary_sections`.

**Specs.**

- **Bootstrap:** record shape per PRD §4.2 item 6: `uid`, `language`, `source_uid`, `sutta_ref`, `nikaya` (SuttaCentral form), `title` (Thai heading), `title_ascii` = `title`, `title_pali` from `/pli/ms`, `content_html`, `content_plain` (Thai script, also for Siam Rath), `sutta_range_*` from `sutta_range_from_ref()`, `content_json` NULL, `source_info` / `copyright` attribution.
- Anchors: `id="siam-<n>"` on Siam Rath `[n]` and MCU `{n}`; visible numbers keep Thai digits. Footnotes as per-record endnotes, using the existing footnote markup (`docs/sutta-display-settings-and-multi-column-view.md` §8, §10).

**Depends on:** 3.0.

- [x] 4.0 Record rendering (PRD §4.2 items 6–9)
  - [x] 4.1 Tool: write the aligned DB for DN and MN; read the report with the maintainer. (The DB and report from task 3 are current: all eight edition × collection pairs accepted. The report goes to the maintainer with the 4.0 review.)
  - [x] 4.2 Bootstrap: read the anchor and footnote sections (§8, §10) of `docs/sutta-display-settings-and-multi-column-view.md` and an existing record's `content_html` with endnotes, and copy its markup.
  - [x] 4.3 Bootstrap: in `bootstrap_cli/src/bootstrap/thai_tipitaka.rs`, read the aligned DB (accepted collections only) and write `render_html()` / `render_plain()` from a placement's blocks: headings, paragraphs with anchors, footnote markers linked to endnotes. `content_plain` gets the same text processing as other records (`docs/text-processing-for-contains-match-and-fulltext-match-search.md`), checked to leave Thai intact.
  - [x] 4.4 Bootstrap: build `Sutta` rows for Siam Rath, Royal, MCU and the Mahamakut canon, with attribution strings per §4.1 item 5. The MCU attribution names no printing year until §8 Q2 is answered (4.8).
  - [x] 4.5 Bootstrap unit tests on a fixture aligned DB: anchors (`siam-<n>`, Arabic digits, Thai visible), MCU `[n]` shown without anchor, endnote links, a `not_attempted` and a `failed` collection left out.
  - [x] 4.6 Run the step on DN and MN end to end into a scratch DB and inspect a few records by hand (`mn1/pli/siam`, `mn1/th/royal`, `mn1/th/mcu`, `mn1/th/mbu`). Done by the ignored `test_real_data_thai_tipitaka_records` (737 records; `THAI_TIPITAKA_INSPECT_DIR=<dir>` writes the records DB and the four MN 1 pages there).
  - [ ] 4.7 **Deferred (refinement):** verse pādas are shown one per line; Siam Rath prints the two pādas of a line side by side. Render a line's pādas together if the reading shows it is worth it.
  - [ ] 4.8 **Deferred:** the MCU printing year in its attribution (§8 Q2).
  - [ ] 4.9 **Deferred (tool):** some verse lines come out of the parser as `heading` blocks (Mahamakut DN 21, `ไหว้ท้าวติมพร …`), and are rendered as `<h2>`. Fix in the tool's parser, not in the bootstrap.

### 5.0 Thai fulltext search and multi-folder indexes

**Specs.**

- Analyzer sets per language:
  ```rust
  pub struct AnalyzerSet { pub stem: &'static str, pub normalize: &'static str, pub fold: &'static str }
  pub fn analyzer_set_for_language(lang: &str) -> AnalyzerSet  // "th" → th_seg1_stem / th_seg1_normalize / th_seg1_fold; others → "{lang}_stem" / "{lang}_normalize" / "simple_fold"
  ```
  `register_tokenizers()` registers every known name, including older `th_segN_*` sets **and the legacy `th_stem` / `th_normalize`**, so that older indexes keep matching. An index opened before its database release replaces it, such as the 1.3 `th` sutta index, still names `th_stem`. So does a dictionary or library index a user built for `th`.
- **The mapping changes the sutta schema only.** `build_dict_schema()` and `build_library_schema()` keep `{lang}_*` in this PRD. Moving them to the segmenter changes in-app-built user indexes and would be a separate decision.
- **`RemoveLongFilter` counts bytes, not characters** (Tantivy 0.25: "longer than a given number of bytes (in UTF-8 representation)"). Thai is 3 bytes a character, so `limit(50)` drops any Thai or Thai-script Pāli token over 16 characters. A Siam Rath compound such as `ปฏิจฺจสมุปฺปาทปจฺจยาการวิภงฺค` is 29 characters, 87 bytes. The Thai analyzers and the Siam Rath analyzer need a byte limit sized for Thai script, about 150. That is a changed analyzer, so `pli.thai_tipitaka` cannot keep `pli_stem` / `pli_normalize` (PRD item 33): it gets its own set (`pli_thai1_stem`, `pli_thai1_normalize`; no stemmer, which does nothing on Thai script anyway).
- `SimpleTokenizer` splits on `!char::is_alphanumeric()`. This was checked: `ฺ` (U+0E3A), `ํ` (U+0E4D) and the vowel signs are alphanumeric and stay in the token. The Thai tone marks `่` `็` `์` are not, so `SimpleTokenizer` breaks Thai words at them. That is one more reason the Thai translations need the segmenter, and it is harmless for Siam Rath Pāli, which has no tone marks.
- **The code builds analyzer names from the language in two more places:** `searcher.rs:345` (the debug report) and `searcher.rs:567` (`enumerate_match_ranges()`, the snippet highlight ranges), both as `format!("{lang}_stem")`. With versioned names, or with a folder key like `th.thai_tipitaka`, they ask for a tokenizer that is not registered. They must read the tokenizer name from the field's indexing options in the index's own schema.
- Searcher: `sutta_indexes: HashMap<String, Vec<(Index, IndexReader)>>` (or a key `(lang, folder)` with a language lookup), searching all folders of the selected language.
- Indexer target:
  ```rust
  pub struct SuttaIndexTarget { pub language: String, pub folder: String, pub source_filter: SourceFilter }  // SourceFilter::Only(&[..]) | Except(&[..])
  ```
  `has_other_edition` only when `folder == "pli"`.

**Depends on:** 1.0 (registry, folder-name parsing).

- [x] 5.0 Thai fulltext search and multi-folder indexes (PRD §4.6)
  - [x] 5.1 Write the planned segmenter test (§4.6 item 34) as an ignored test or `backend/examples/thai_segmenter_bench.rs`: 200 Royal suttas (or the SuttaCentral `th` texts until the bundle DB exists), candidates `icu_segmenter` dictionary vs. LSTM, `nlpo3`, `charabia`; the query list (common terms, `ปฏิจจสมุปบาท`, names, mis-splittable words) goes in the feature doc. Measure hits vs. FTS5 trigram Contains, highlight boundaries, index size, build time, Android binary size. Also measure **query/index consistency**: segment a word alone, as a query is segmented, and inside sentences, as it is indexed, and count the mismatches. The LSTM is context-dependent and the dictionary less so, and a mismatch is a silently missed hit.
    - `icu_segmenter` 2.4.0 (checked on docs.rs): `WordSegmenter::new_dictionary(WordBreakInvariantOptions)` / `new_lstm(…)` / `new_auto(…)` return `WordSegmenterBorrowed<'static>`. The default features are `auto` (which enables `lstm`) and `compiled_data`, so measure binary size with `default-features = false` plus `compiled_data` (dictionary), and plus `lstm` (LSTM). The baked data covers every complex script (the dictionary build also carries the Chinese/Japanese dictionary). If the size is too large, a Thai-only data build with `icu4x-datagen` is the fallback; note its size too.
    - (2026-11-30: run as a standalone crate outside the repo, so that `backend/Cargo.toml` is not touched before the choice: Tantivy 0.25 with each candidate on the dist DB's Royal, MCU, Mahamakut and SuttaCentral `siam_rath` records, plus the size crates built for `aarch64-linux-android`. The method, query list and results are in `docs/thai-tipitaka-bundle.md` §8. `nlpo3` newmm had the fewest wrong splits; the LSTM is context-dependent; the ICU dictionary splits Pāli names wrongly. The Thai-only `icu4x-datagen` build was not measured, because the ICU dictionary lost on quality, not on size.)
  - [x] 5.2 Show the results to the maintainer and get the segmenter choice (§8 Q4) before adding it to `backend/Cargo.toml` with `=x.y.z` (warn before the manifest edit; rebuild capped). (2026-11-30: the maintainer chose `nlpo3` newmm, `nlpo3 = "=1.4.0"`, with PyThaiNLP's `words_th.txt` pinned to a commit (CC0-1.0) plus a project list of names and Pāli terms, both in `backend/src/search/thai_words/` with a README; `test_thai_word_lists_are_pinned` holds their sha256.)
  - [x] 5.3 Implement the Thai tokenizer (segmenter → drop whitespace/punctuation segments → `RemoveLongFilter` with a Thai-sized byte limit → `LowerCaser`, no stemmer) and register `th_seg1_stem`, `th_seg1_normalize`, `th_seg1_fold`. Keep registering the legacy `th_stem` / `th_normalize` unchanged. The Tantivy `Tokenizer` impl must be `Clone + Send + Sync + 'static` (`WordSegmenterBorrowed<'static>` is a cheap copy). (Done in `backend/src/search/thai_segmenter.rs`, `ThaiSeg1Tokenizer` over a `LazyLock<NewmmTokenizer>` built on first use; `ฯ` `ๆ` `๏` `๚` `๛` are dropped as well, being letters to Unicode.)
  - [x] 5.4 Add `analyzer_set_for_target(language, folder)`, which returns `th_seg1_*` for `th` and `th.thai_tipitaka`, `pli_thai1_*` for `pli.thai_tipitaka` and `{lang}_*` otherwise. Make `build_sutta_schema()` take names from it. Leave `build_dict_schema()` / `build_library_schema()` on `{lang}_*`.
  - [x] 5.4a Replace `format!("{lang}_stem")` / `format!("{}_normalize", lang)` in `searcher.rs` (`enumerate_match_ranges()` ~567, the debug report ~345) with the tokenizer name read from the `content` / `content_exact` field's indexing options in `index.schema()`. Test the highlight ranges on a `th_seg1_*` index. (`field_tokenizer_name()` in `searcher.rs`; `build_sutta_schema_for_target()` and `build_sutta_schema_with()` in `schema.rs`, `build_sutta_schema(lang)` keeps its callers.)
  - [x] 5.5 Tokenizer tests: Thai tokens for a few phrases; Latin text inside Thai lowercased; snippet highlight on a Thai match.
  - [x] 5.6 Siam Rath analyzers (item 33): register `pli_thai1_stem` / `pli_thai1_normalize` (`SimpleTokenizer` → `RemoveLongFilter` with a Thai-sized byte limit → `LowerCaser`, no Niggahita/ASCII folding/stemmer), leaving `pli_stem` unchanged. Tests: `ฺ` and `ํ` stay in the tokens, and a 29-character compound is kept, not dropped. (`ฯ` and `ๆ` are removed with a `StopWordFilter`.)
  - [x] 5.7 Change `open_indexes()` to accept `<lang>.<bundle>` folder names via `parse_index_folder_name()`, open each folder with its language's schema, and store several indexes per language; `search_indexes()` searches all folders of the selected language (and all folders when no language filter). Pass the **language** (not the folder name) to `register_tokenizers()` and wherever `search_single_index()` uses the key. `FulltextAreaStatus.opened` and `has_sutta_indexes()` count folders; check that the fulltext status text in `fulltext_status.rs` still reads right. (The maps stay keyed by folder name, with `folder_language()` for the filter, rather than a `Vec` per language: Show All Snippets finds a hit's index again by its key. The status reads "4 sutta indexes", counting folders, which is right.)
  - [x] 5.8 Update every walker of `index/suttas/`: indexer per-folder loops (`delete_from_dict_index_by_source_uid()` and the sutta equivalents), `get_sutta_languages()` in `indexer.rs`, the Search Index Rebuild path, `storage_diagnostics.rs`, `fulltext_status.rs` counts, `cli_support.rs`, `query_task.rs`. (`IndexStep` gained `folder`; `index_dirs_for()` / `delete_index_dirs()` of a language include its bundle folders; the dict walkers and the storage diagnostics register the folder's language; `query_task.rs` only asks `has_sutta_indexes()`, unchanged.)
  - [x] 5.9 Change `build_sutta_index()` to take a `SuttaIndexTarget`; keep a thin wrapper so the bootstrap's existing calls (`mod.rs:568`, `:799`, `:880`) keep their meaning; select rows with the source filter; `has_other_edition` only for folder `pli`. (`SuttaIndexTarget { language, folder }` without a `SourceFilter`: the rows are selected by `index_folder_for_record() == folder`, the one rule removal and the bootstrap also read. `build_sutta_index_target()`; `build_sutta_index(lang)` is the base-folder wrapper. A folder whose schema names other analyzers (a 1.3 `th` with `th_stem`) is emptied and rebuilt, since Tantivy refuses to open it with the new schema.)
  - [x] 5.10 The in-app rebuild of `th` rebuilds `th/` and `th.thai_tipitaka/`; of `pli`, `pli/` and `pli.thai_tipitaka/` when bundle rows exist. Each record goes to exactly one folder (`index_folder_for_record()`). Call `reinit_fulltext_searcher()` after the in-app rebuild as today. (`get_sutta_index_targets()` plans the folders from the records; the rebuild path and its searcher reinit are unchanged.)
  - [x] 5.11 Tests: `open_indexes()` with `th` + `th.thai_tipitaka` dummy folders; search of `th` finds docs in both; two indexes with `th_seg1_*` and a test-only second set are each searched correctly by one searcher; a rebuild puts no bundle record in the base folder. (`backend/tests/test_thai_fulltext.rs`; the "second set" is the legacy `th_stem`, as a 1.3 index has it; `test_rebuild_targets_put_each_record_in_one_folder` in `test_sutta_bundle_removal.rs`.)
  - [x] 5.12 Contains Match check: a Thai query via FTS5 trigram returns results (add to the query list test). (`test_search_normalization.rs`: Thai and Siam Rath Contains hits on the dist DB, and both query normalizations leave Thai intact.)
  - [x] 5.13 `cd backend && cargo test` (capped) passes; `make build -B` builds. (2026-11-30: 1802 passed, 3 failed, 30 ignored. Two failures are the known `test_gloss_headwords_snapshot` cases (7.12). The third, `test_bare_reference_follows_the_preference`, came from the bundle in the dist DB: bare `mn1` also returns `mn1/pli/siam`, which is right (a `siam` record is never a twin); the test now expects it when the DB holds it. The two snapshot cases were data drift: a shipped `built-in-agent-checked` row (`gloss-data-cache/agent-checked/pwsm-sn56.11_p13-14.json`) resolves `paṭhamaṁ` in the one-word context "Paṭhamaṁ." to `paṭhama 1` (ordinal); the snapshots were regenerated, one line each. `api`, `backend_cli`, `bootstrap_cli` `cargo check --tests` clean; `make build -B` builds.)

### 6.0 Bootstrap archive and release info

**Specs.**

- Bundle DB: `dist/…/suttas_bundle_thai_tipitaka.sqlite3`, appdata schema via `run_migrations`, only the bundle's `suttas` rows. **No FTS5 script**: the `suttas_lang_*` DBs carry no `suttas_fts` either, because the app's insert trigger indexes the rows on import. A trigram table in the archive would be dead weight.
- Archive `suttas_bundle_thai_tipitaka.tar.bz2`: the DB + `index/suttas/th.thai_tipitaka/` + `index/suttas/pli.thai_tipitaka/`.
- `languages.json` `th` entry:
  ```json
  {"code": "th", "name": "ไทย", "sutta_count": 3239,
   "bundle": {"code": "thai_tipitaka", "title": "Thai Tipiṭaka",
              "archive_bytes": 0, "installed_bytes": 0,
              "counts": {"siam": 0, "royal": 0, "mcu": 0, "mbu": 0}}}
  ```
- `release_info.toml`: `suttas_bundles = ["thai_tipitaka"]`.

**Depends on:** 4.0, 5.0.

- [x] 6.0 Bootstrap archive and release info (PRD §4.4, item 10)
  - [x] 6.0a Add `THAI_TIPITAKA_DIR` and `THAI_TIPITAKA_ALIGNED_DB` to `source_paths.rs` (done in 4.0: `THAI_TIPITAKA_DIR`, `THAI_TIPITAKA_ALIGNED_DB_SUBFILE`, `THAI_TIPITAKA_REPORT_SUBFILES`, `thai_tipitaka_aligned_db()`); add a `thai_tipitaka` flag to `PreflightSteps` (selected by `!skip_languages` with `th`, by `--only-languages th`, by `--only-bundles thai_tipitaka`); add the aligned DB to `bootstrap_sources()` as `required` under it. Update `docs/bootstrap-preflight.md` if it lists sources. Run `cd bootstrap_cli && cargo test test_full_bootstrap_sources -- --ignored`. (Done: `PreflightSteps::thai_tipitaka`, `language_filter()`; the ignored test passes.)
  - [x] 6.1 Add `--only-bundles <codes>` to `bootstrap_cli/src/main.rs`; make `--only-languages th` also select the bundle; wire both into `PreflightSteps` (6.0a). (Done: `--only-bundles` conflicts with `--skip-languages`; an unknown code stops the run; without `--only-languages` it imports no language.)
  - [x] 6.1a Guard `--only-bundles thai_tipitaka` without `th`: the `suttas_lang_th` in dist is then not rebuilt. If it still holds `source_uid = 'siam_rath'` rows of a collection the aligned DB now accepts in Royal, the release would ship that part of the Royal translation twice, under `…/th/siam_rath` and `…/th/royal`. Check that database and stop with a message to rebuild `th` as well. Rows of collections not yet accepted are expected and pass. (Done as `check_lang_th_without_bundled_royal()`, run after the bundle step on the dist `suttas_lang_th`. **Note:** `clean_and_create_folders()` empties `dist/` on every run, so after `--only-bundles` alone there is no `suttas_lang_th` to check; the step then logs a warning that the bundle must be released only with a `suttas_lang_th` built together with it. With `th` in the run, the check confirms 6.2 worked.)
  - [x] 6.2 In `SuttaCentralImporter::import_for_language()`, when the bundle step runs in the same invocation, skip a `siam_rath` text for `th` only when its collection is accepted in Royal in the aligned DB (pass the set of collections in); other languages unchanged. Tests: without the bundle all `siam_rath` texts stay; with DN and MN accepted, `dn*` / `mn*` are dropped and `sn*` / `an*` / `snp*` stay. (Done by the nikayas of the accepted Royal placements, `royal_nikayas()`, not a hand-kept table; `drop_bundled_siam_rath()` with its test.)
  - [x] 6.3 Write the bundle DB: create, `run_migrations`, insert rows in one transaction (no FTS5 script, see the specs).
  - [x] 6.4 Build both bundle indexes with `SuttaIndexTarget`s reading the bundle DB. (2026-11-30: `build_bundle_indexes()` in `thai_tipitaka.rs`, into `<app-assets>/index/suttas/`, after `vacuum_db()` / `analyze_db()`.)
  - [x] 6.5 Create the bundle archive with the DB only (`create_database_archive()`).
  - [x] 6.5a Generalize `create_language_archive()` to take a list of index folders (keep the one-folder callers working), add the two bundle folders, run `cleanup_language_index_dir()` on them; write their sizes into the sidecar's `index_bytes`. (`create_language_archive()` takes `&[PathBuf]` and refuses a folder outside `assets_dir`; the two language callers pass one. `test_real_data_bundle_step` checks both folders in `tar tjf` and the sidecar: archive 24 MB, `th.thai_tipitaka` 19.6 MB (551 records), `pli.thai_tipitaka` 6.2 MB (186). Both name their versioned analyzers in `meta.json`. The next bootstrap run writes the new archive and `index_bytes` into `languages.json`.)
  - [x] 6.6 Call `ensure_archivable_db()`, `vacuum_db()`, `analyze_db()` on the bundle DB.
  - [x] 6.7 `write_release_info()`: write the `bundle` object into the `th` entry (counts per source, archive bytes from the tarball, installed bytes); add `suttas_bundles` to `release_info.toml`. `write_release_info()` runs after `cleanup_language_index_dir()` has deleted the index folders, so measure their sizes in the bundle step and write them to a small sidecar (`suttas_bundle_thai_tipitaka.sizes.json` beside the DB) that `write_release_info()` reads. `installed_bytes` is the DB size plus the index folders plus the estimated trigram growth (about 0.12 × `content_plain` bytes, from the measured ratio). (The Pāli titles come from ArangoDB `names` (`get_titles("pli")`), not from the appdata, so an `--only-bundles` run, which has no appdata, still has them. A bundle built without its language takes the language's entry from the compiled `assets/languages.json`.)
  - [x] 6.6a Copy the tool's report (`.md` and `.tsv`) from beside the aligned DB to dist, next to the archive. (Into the release's `databases/` folder.)
  - [x] 6.7c Write `collections` into the `bundle` object: the collections accepted in any edition, in canon order (phase 1: `["dn", "mn"]`).
  - [x] 6.7a `th.sutta_count` becomes the `suttas_lang_th` count: in phase 1 Dhīranando, Jayasāro and the SuttaCentral Royal SN and AN; about 5 once every Royal collection is in the bundle. Make sure the language lists show the bundle's counts beside it (8.4, 8.6), so Thai does not look nearly empty. (The count is automatic; showing the bundle's counts beside it is 8.4 / 8.6.)
  - [x] 6.7b `languages.json` is copied into `assets/` on a full run only (PRD item 22): after an `--only-languages th` / `--only-bundles` run, copy it by hand or run the full bootstrap before an app release build. (Unchanged behaviour; the copy happens on a run with neither `--only-languages` nor `--only-bundles`. Recheck in 12.4.)
  - [x] 6.8 `update_checker.rs`: confirm `ReleaseEntry` tolerates the unknown `suttas_bundles` key (no `deny_unknown_fields`), or add it with `#[serde(default)]`; add a test parsing an entry with the key; run the `releases-fallback.json` tests. (No change needed: no `deny_unknown_fields`; `test_release_entry_with_suttas_bundles` added.)
  - [x] 6.9 Write the bundle step into `bootstrap/mod.rs` after the SuttaCentral languages step, reading the aligned DB read-only; log timings and peak sizes.
  - [x] 6.10 Run `bootstrap --only-bundles thai_tipitaka` (capped, after telling the maintainer the cap); check the archive's contents with `tar tjf`. Run by the maintainer (2026-11-25, without `--skip-*`, so appdata and DPD were rebuilt too; 28:34 in all, the bundle step 8.7 s): 737 records (siam 186, royal 186, mcu 179, mbu 186), DB 84.9 MB, archive 4.4 MB holding the DB only, `content_plain` 39.7 MB, installed estimate 89.6 MB; the report next to the archive; `languages.json` and `release_info.toml` as specified. The ignored `test_real_data_bundle_step` runs the same step into a scratch folder without emptying `dist/`.

### 7.0 App-side import, upgrade and removal

**Specs.**

- `import_suttas_from_db(import_db_path, target_database_url)`: one transaction — `ATTACH '<uri>' AS imp`, `DELETE FROM suttas WHERE uid IN (SELECT uid FROM imp.suttas)`, `INSERT INTO suttas (<cols, no id>) SELECT <cols> FROM imp.suttas`, `COMMIT`, `DETACH`; then an `UPDATE` pass filling NULL `sutta_range_*` via `sutta_range_from_ref()` for old archives. URI from `normalize_path_for_sqlite()`, no `canonicalize()`.
- Removal of `["th"]`: delete `language = 'th'`; delete `language = 'pli' AND source_uid = 'siam'`; markers `th`, `th.thai_tipitaka`, `pli.thai_tipitaka` — all taken from the registry.

**Depends on:** 1.0; tested with a language archive, and with the bundle archive from 6.0.

- [x] 7.0 App-side import, upgrade and removal (PRD §4.5 items 25, 27, 29)
  - [x] 7.1 Rewrite `import_suttas_from_db()` as specified; list the columns from the `suttas` table definition once (a `const` string), matching column order with `appdata_schema.rs`. (Done: `SUTTAS_IMPORT_COLUMNS`; `ATTACH` and `DETACH` bracket the transaction, since SQLite refuses `ATTACH` inside one; the path is made absolute by `std::path::absolute()` + `normalize_lexically()`, and a missing file is an error before `ATTACH` could create it.) For `ATTACH`, bind the plain path as a parameter (`ATTACH ? AS imp`). Diesel already opens with `SQLITE_OPEN_URI`, but a `file:` URI needs `?` / `#` / `%` escaping that a plain path avoids. `normalize_path_for_sqlite()` still strips the Windows `\\?\` prefix.
  - [x] 7.1a Measure the one-transaction cost on the dist DB copy: time, peak WAL/journal size, and peak disk use (archive + extracted DB and indexes + journal + appdata growth). Put the peak in the feature doc. If the peak free space it needs is well above `installed_bytes`, show the peak in the mobile warning (8.4), not only the installed size. (2026-11-30, ignored `test_bundle_import_cost.rs`, desktop NVMe: `th` 2.8 s, appdata +37 MB, journal 3.9 MB; bundle 5.5 s, +83 MB, journal 4.6 MB. The archive is deleted before the import, so the peak is the extracted DB and indexes beside the grown appdata, about 195 MB against about 110 MB installed. `BundleSidecar::peak_bytes()` (installed + DB) goes into the `bundle` object as `peak_bytes`, `LanguageBundleEntry` reads it, and the mobile warning names it when it is above the installed size. The compiled `assets/languages.json` gets the field, and the current `installed_bytes` with the indexes, at the next bootstrap.)
  - [x] 7.2 Test with a `dummy-` language DB built in the test (rows with and without range columns): rows replaced by uid, range columns filled, no duplicate, cleanup by the same uid list.
  - [x] 7.3 Generalize `import_suttas_lang_to_appdata()` to also import `suttas_bundle_*.sqlite3`; keep the single `ANALYZE`; update the log text.
  - [x] 7.4 `download_urls_and_extract()`: treat `suttas_bundle_*.tar.bz2` like `suttas_lang_*` (import, `refresh_language_caches()`, then `move_folder_contents()` moves `index/suttas/<lang>.<bundle>/`). No searcher reinit (the flow ends on the Quit screen). `move_folder_contents()` merges into an existing folder file by file, so a re-download would leave the old Tantivy segment files orphaned beside the new `meta.json`. For the bundle's (and the language's) `index/suttas/<folder>/`, remove the target folder before the move. This is a pre-existing gap for languages; fixing it for both is a small change. (Done: `clear_replaced_sutta_index_dirs()` in `asset_helpers.rs`, called before the move in the GUI and in `simsapa setup`.)
  - [x] 7.5 Add the row for the bundle import to the table in `docs/user-data-and-sqlite-analyze.md`.
  - [x] 7.6 `remove_sutta_languages()`: for a language with a bundle, also delete the bundle's other-language rows (`pli`/`siam`) and append the bundle index folders to the marker; leave `pali_edition_twins` alone.
  - [x] 7.6a Reclaim disk space after removal (PRD item 29): `remove_sutta_languages()` writes `vacuum_appdata.txt` (new `AppGlobalPaths.vacuum_appdata_marker`) when it deleted rows. (`write_vacuum_appdata_marker()`.)
  - [x] 7.6b Add `check_vacuum_appdata()` (`#[unsafe(no_mangle)] extern "C"` in `backend/src/lib.rs`, declared and called in `cpp/gui.cpp` right after `check_remove_lang_index_dirs()`, inside the storage-reachable branch). It checks free space on the DB's volume with `fs4::statvfs()` (≥ DB size plus a margin), runs `VACUUM` on its own short-lived connection, and deletes the marker on success. It keeps the marker and logs when space is short or `VACUUM` fails. Use `try_exists()`, never `.exists()`. (Done in `backend/src/appdata_vacuum.rs`, also called by the CLI's `run_headless_preamble()`. **Not a plain `VACUUM`:** the bundled SQLite is built with `SQLITE_TEMP_STORE=3` on Android, which would build the 1.2 GB copy in memory; it runs `VACUUM INTO` a file beside the database, syncs it and renames it over the database. Free space needed: DB size + 64 MB.)
  - [ ] 7.6c Bracket it with `STARTUP-TRACE` logs; ask the maintainer to time it on a device after removing Thai. If it is too slow, show a "Freeing disk space…" message, or move it to the end of the removal job (record the outcome in the feature doc). (STARTUP-TRACE lines done. Desktop NVMe: 1164 → 1055 MB in 6 s after removing Thai. The message is built, as a startup window: `gui.cpp` runs the compaction on a thread just before `init_app_data()` while `AppdataVacuumWindow.qml` shows "Freeing disk space…", keep-screen-on held as `"appdata-vacuum"`. Not at the end of the removal job: the connection pool has the database open there. **Waiting on the maintainer's timing on a phone.**)
  - [x] 7.6d Tests on a temp copy of a small database (never the dist one): the marker is consumed after `VACUUM` and the file shrinks; the marker is kept when the free-space check is forced to fail. Add the `VACUUM` row to `docs/user-data-and-sqlite-analyze.md`; also mention it in `docs/startup-sequence-and-caches.md`. (`test_appdata_vacuum.rs`; both docs updated.)
  - [x] 7.7 (Done with 7.6, which now writes `<lang>.<bundle>` names to the marker; the refusals are tested in `test_parse_index_folder_name`.) `check_remove_lang_index_dirs()`: accept names that pass `parse_index_folder_name()`; tests that `../x`, `th..x`, `a/b`, `.` are refused.
  - [x] 7.8 Test: insert `dummy-` rows `…/th/royal`, `…/pli/siam`, `…/pli/ms`, `…/pli/cst` (use a `dummy` language code mapped in a test-only bundle, or a temp DB, so real `th` rows are not touched); removal deletes the bundle rows, lists the three folders, keeps `/pli/ms` and `/pli/cst`.
  - [x] 7.9 Add a backend query `installed_bundles()` (any row with a bundle source) and expose it through `db/mod.rs`.
  - [x] 7.10 `export_download_languages()` / `get_sutta_languages()`: `th` is written when only bundle rows exist and when only SuttaCentral `th` rows exist; tests for both. (Done: `download_languages_to_export()` also adds the language of each installed bundle; `tests/test_sutta_bundle_removal.rs`.)
  - [x] 7.11 `backend_cli/src/setup.rs`: `install_archives()` / `import_language_archive()` accept `suttas_bundle_*` archives and DBs; `is_language_archive()` covers both.
  - [x] 7.12 `cd backend && cargo test`, `cd backend_cli && cargo test` (capped) pass. (2026-11-25: backend 1770 passed, 2 failed; the two are `test_gloss_headwords_snapshot` (`selected_index` 0 → 2), which fails the same way on the unchanged HEAD against the re-bootstrapped dist DB. backend_cli 229 passed; `make build -B` builds.)

### 8.0 Download and language UI

**Specs.**

- Bridge: `get_available_languages()` unchanged (`code|name|count`); new `get_language_bundles(): QStringList` of `lang|bundle_code|title|archive_bytes|installed_bytes|collections` (or a JSON string), read from the compiled `LANGUAGES_JSON`; `get_installed_bundles(): QStringList`.
- Shared helper (one file, used by both windows):
  ```js
  function is_bundle_checked(selected_languages, bundle_lang)   // binding source
  function toggled_input_text(input_text, bundle_lang, checked) // returns the new language_input.text
  function urls_for_languages(github_repo, version, codes, bundles) // suttas_lang_<code> + suttas_bundle_<bundle> for linked codes
  ```
- Checkbox: `checked: root.selected_languages.indexOf(bundle_lang) > -1`; `onToggled` only sets `language_input.text`.

**Depends on:** 6.0 (`languages.json` shape), 7.0 (import, installed query).

- [ ] 8.0 Download and language UI (PRD §4.5 items 23–24, 26, 28, 30)
  - [x] 8.1 Add `get_language_bundles()` and `get_installed_bundles()` to `bridges/src/asset_manager.rs` and the `AssetManager.qml` stub; make the JSON parsing accept entries with and without `bundle`. (Done: `get_language_bundles()` returns a JSON string from `sutta_bundles::language_bundles_from_json()`, which also writes `collections_label` ("DN, MN", short labels since 2026-11-30, `collections_label()`); a bundle the registry does not know, or under the wrong language, is skipped. Tests in `sutta_bundles.rs`.)
  - [x] 8.2 Create the shared helper (`LanguageBundleHelper.js` as a `.pragma library`, or a QML singleton) and add it to `qml_files` in `bridges/build.rs`. (Done: `LanguageBundleHelper.qml`, a `QtObject` like `TitleUtils.qml`, and `LanguageBundleCheckBox.qml`, the checkbox with its description and size, used by both windows. A click breaks the `checked` binding, so `onToggled` reports the choice and binds again.)
  - [x] 8.3 `tst_LanguageBundleHelper.qml`: typing `th` → checked; ticking → `th` added to the text; unticking → removed; URL lists equal from either direction; pre-filled `th` (marker) gives both URLs.
  - [x] 8.4 `DownloadAppdataWindow.qml`: replace the commented-out "Include additional texts" slot with the Thai Tipiṭaka `CheckBox` + description (with the collections from the `bundle` object's `collections`, as names) + size line; shown only when a bundle is described; build URLs in `run_download()` (line ~464) with the helper; include the bundle size in the Idx 2 mobile large-download warning.
  - [x] 8.5 Check the `download_languages.txt` pre-selection path (`onCompleted` → `sync_selection_from_input()`) ticks the checkbox with no extra code. (It does: the input text drives the selection, and the checkbox binds to it; `test_prefilled_th_gives_both_urls`.)
  - [x] 8.6 `SuttaLanguagesWindow.qml` download section: the same checkbox above the "Download Languages" selector; "Download Selected Languages" fetches both archives for `th`.
  - [x] 8.7 `SuttaLanguagesWindow.qml` remove section: "Remove Thai Tipiṭaka" checkbox with the remove selector's polarity, shown when `get_installed_bundles()` has it; the confirmation text names everything removed (§6). (Shown by what is installed, even when the build's `languages.json` has no `bundle` object; the confirmation reads "ไทย (th): SuttaCentral texts and the Thai Tipiṭaka, including the Siam Rath Pāli".)
  - [x] 8.8 Keep-screen-on: the download window already brackets downloads with its `"download-appdata-window"` holder; check whether `SuttaLanguagesWindow.qml` has its own; add `"sutta-languages-download"` only where no holder covers the download and import (PRD item 30), released in the completion handler. (No new holder: `SuttaLanguagesWindow.qml` holds `"sutta-languages-window"` for the window's lifetime on mobile, which covers its downloads and imports.)
  - [x] 8.9 Window rules check: `onActivated` for any ComboBox, `Dialog` width clamp and `DialogHeader` for any new dialog, `Logger` not `console`.
  - [x] 8.10 `backend_cli/src/setup.rs`: `available_languages()` reads the bundle; `setup_urls()` adds `suttas_bundle_thai_tipitaka.tar.bz2` for `th`; the interactive flow mentions the Thai Tipiṭaka when `th` is chosen; tests for `setup_urls()` with and without `th`. (Done: `LanguageInfo.bundle`; `setup_urls()` takes the available languages; `bundle_notes()` prints "Language th includes the Thai Tipiṭaka (DN, MN)." after the archive list; `--list-languages` shows the bundle under `th`. There is no interactive language question, so the note is in the archive list.)
  - [x] 8.11 `backend_cli/src/db_upgrade.rs`: the upgrade from the marker file with `th` fetches both archives; test.
  - [x] 8.12 `make qml-test` (no new lint warnings in touched files), `make build -B`, `cd backend_cli && cargo test` pass. (2026-11-25: QML 209 passed, no lint warning in a touched file; backend_cli all passed; `make build -B` builds.)
  - [ ] 8.13 Ask the maintainer to try both windows by hand (first-run download with the checkbox, typing `th`, removal), listing the steps.

### 9.0 Reading

**Specs.**

- `source_rank`: 0 same lang/source; **1 same bundle family** (`same_bundle_family()`: same language, both sources in one bundle); 2 `pli/cst`; 3 `pli/ms`; 4 any `pli/` except `siam` (`is_thai_script_pali_uid()`); 5 anything else.
- Candidates already reach the ranking: `related_sutta_uids_like_pattern()` matches by the range group (`mn1.att/th/mbu` matches `mn1%`), and the commentary-table branch adds every candidate whose base is a `cst_commentaries` unit (`pool.extend(…)`). So the uid scheme alone makes the Thai commentary a candidate, and the only change is the rank.
- Labels: "royal (th)", "mbu (th, comm)", "Pāli (siam)"; `siam` sorts after `ms` and `cst`.

**Depends on:** 1.0; manual checks need the bundle records from 6.0/7.0.

- [x] 9.0 Reading (PRD §4.2 item 11, §4.8, §6)
  - [x] 9.1 Add the same-bundle-family tier (`same_bundle_family()`) to `source_rank` in `related_text_lookup()`; exclude `siam` from the "any `pli/`" tier. Keep the ranks of `pli/cst` and `pli/ms` relative to each other unchanged, because the existing `related_text_lookup` tests depend on them.
  - [x] 9.2 Tests with `dummy-`-free in-memory candidate lists: from `mn1/th/royal` → `mn1.att/th/mbu`; from `mn1/en/sujato` → `mn1.att/pli/cst`; from `mn1/pli/siam` → `mn1.att/pli/cst`; from `an1.5/th/mcu` → `an1.1-10.att/th/mbu`. (In `backend/tests/test_related_sutta_uids.rs`, with the commentary-table path, the way back to the mūla, and `pli/siam` out of the any-Pāli tier.)
  - [x] 9.3 `default_english_for_pali()`: a `siam` record takes `<base>/th/royal` as its default column when it exists. (Else the English as for any Pāli text; test `a_siam_rath_text_opens_beside_the_royal_thai`.)
  - [x] 9.4 Find the Repeat-Pāli column arrangement code and exclude `siam` through `is_thai_script_pali_uid()`; settle §8 Q6 with the maintainer (proposal: `siam` as the Pāli column for a Thai reader when installed). (Q6 was already implemented as proposed: `get_pali_for_translated()` pairs a Thai text without segments with `/pli/siam`. `arrange_repeat_pali()` therefore keeps `siam` as a Pāli column, not excluded: excluding it would move the Pāli out of the first column on `mn1/th/royal`. Test `the_siam_rath_pali_is_the_repeated_pali_column` (AtEnd, Alternate); PRD §8 Q6 marked settled.)
  - [x] 9.5 `columns_can_align()`: bundle records form their own family; test. (`text_family()`: the family spans the bundle's languages, so `pli/siam` aligns with `th/royal`; the SuttaCentral `th` texts stay SuttaCentral.)
  - [x] 9.6 `/translations_for_sutta` and `src-ts/column_bar.ts` `text_kind_label()` / sorting: labels for the new sources; `sort_translations()` puts `siam` after `ms`, `cst`; `column_bar.test.ts` cases. (The labels needed no code change; `sort_suttas()` puts `siam` after the `cst` records of its kind, mūla or commentary, so it serves search results too; `test_sort_translations_places_the_thai_tipitaka_records`.)
  - [x] 9.6a The Thai font for `/pli/siam` pages: the page body gets `lang-pli` (`app_data.rs`, `body_class`), so the `body.lang-th` Sarabun rule in `suttas.sass` does not apply to Thai-script Pāli. Give a `siam` record the Thai font (a `lang-th`/`script-thai` body class, or a rule on `.thai-tipitaka`, the bundle records' wrapper class). (Done with `.suttacentral.thai-tipitaka` in `suttas.sass`, so it applies in every column and outranks the `.suttacentral header` fonts.)
  - [x] 9.6b Styling of the bundle records: `.paranum` is bold only inside `.cst`; the MCU own number `[n]` and the Siam Rath `{n}` could be told apart; `p.end-line` has no style. (The bootstrap gives MCU's `{n}` the class `paranum siam-ref`, and `RE_NOT_PLAIN` matches it, test in `plain_text_keeps_thai_and_leaves_out_notes_and_numbers`; `suttas.sass`: numbers bold, `siam-ref` normal weight at 0.6 opacity, `p.end-line` centred. The class reaches the app with the next bundle build.)
  - [x] 9.7 Check the bundled font stack renders Thai with `ฺ` and `ํ` on tall consonants (ask the maintainer to look at a `/pli/siam` page); note the result in the feature doc. (Sarabun's shaping is checked with `hb-shape` and noted in the doc §6; the maintainer checked a `/pli/siam` page in the app, 2026-11-30: it renders correctly.)
  - [x] 9.8 `cd backend && cargo test helpers sutta_display`, `npx jest src-ts/column_bar.test.ts` pass. (2026-11-25: lib filters 165 passed; `test_related_sutta_uids` 37, `test_cst_column_alignment` 35, `test_fulltext_search_results` 4 passed; jest 19 passed. Full `cargo test --no-fail-fast`: 1778 passed, 2 failed, the two `test_gloss_headwords_snapshot` cases (`selected_index` 0 → 2), the known failure against the re-bootstrapped dist DB noted in 7.12. `make build -B` builds.)

### 10.0 Pāli lookups from Thai-script Pāli

**Specs.**

- Decide one mechanism and use it on every path: either the reader page romanizes the selection before sending it (TS port of the function — two copies to keep in step), or the page sends `is_thai_script_pali: true` with the selection and QML passes it to the backend, which calls `thai_pali_to_roman()` before `normalize_dpd_query_text()`. **Recommended:** the flag, so there is one romanizer.
- Dictionary search: a query detected as Thai-script Pāli (Thai block characters including `ฺ` / `ํ`, or any Thai text — decide) is romanized for the DPD stream only; other dictionaries get the query as typed; no fallback.

**Depends on:** 1.0.

- [x] 10.0 Pāli lookups from Thai-script Pāli (PRD §4.7 items 38–40)
  - [x] 10.1 Trace every reader selection path: word summary (selection / double-click), DPD lookup, gloss, Word in Sentence (start from `SuttaSearchWindow.qml:1025`, `WordSummary.qml` `lookup_from_outside()`, `src-ts/pali_word.ts`, `bridges/src/api.rs` routes); list them in the feature doc. (Table in `docs/thai-tipitaka-bundle.md` §6.1. Every path leaves the page through one of two GUI routes: `GET /summary_query` (double-click, tap, mobile selection) and `POST /sutta_menu_action` (Lookup Selection, Gloss Selection and the Gloss button; Word in Sentence is a gloss format). The Gloss tab's `requestWordSummary` sends a word that is already Roman.)
  - [x] 10.2 Pick the mechanism (recommended: flag) and implement it on each path; the page's uid tells whether it is `/pli/siam`; `/th/` pages never romanize. (A variant of the flag: the page sends the **uid of the record** the text is in, so the `/pli/siam` test stays in the backend (`is_thai_script_pali_uid()`) as well as the romanizer. `source_uid_of_node()` in `src-ts/pali_word.ts` reads the column's `data-uid`, else `SUTTA_UID`; `assets/js/suttas.js` sends `?uid=` on `/summary_query` and `uid` in the `/sutta_menu_action` body, and on mobile caches it with the selection text. The routes romanize before the QML: lookup-selection and gloss-selection only; copy and the AI prompts get the text as selected.)
  - [x] 10.3 Backend: romanize before `normalize_dpd_query_text()`; pass the query on with `normalize_dpd_query_split()`. (`selection_text_for_lookup()` and `thai_pali_query_to_roman()` in `thai_pali_lookup.rs`; the latter also turns `ฯ` into `.`. `thai_pali_to_roman()` writes the app-wide `ṁ` for the niggahīta (`ปจฺจสฺโสสุํ` → `paccassosuṁ`); the tool's title matching folds `ṃ` and `ṁ`, so the alignment is unaffected, and the tool's `test_shared_romanizer_compiles_here` now expects `mūlapariyāyasuttaṁ`. The text reaches WordSummary and the Gloss tab in Roman script, and they normalize it as before.)
  - [x] 10.4 Dictionary search area: romanized query for the DPD stream of the three-stream page (`docs/search-snippet-highlight-pipeline.md`); other streams unchanged. (Detection: any Thai-script text (`has_thai_script()`), since the DPD has no Thai headwords and many Pāli words have neither `ฺ` nor `ํ`. `normalize_dpd_search_query_split()` feeds `SearchQueryTask::dpd_query_text` and the break-down selector in `results_page()`, so both stay one memo entry. The bold-definition and Fulltext streams keep the Thai text.)
  - [x] 10.5 Tests: `ปุถุชฺชโน` from a `/pli/siam` selection yields DPD `puthujjana`; a `/th/royal` selection is passed unchanged; the Dictionary DPD stream finds `puthujjana` for the Thai-script query while the other streams see the Thai text. (`backend/tests/test_thai_pali_lookups.rs`, 3 passed; `thai_pali` and `thai_pali_lookup` unit tests; `source_uid_of_node` jest cases in `src-ts/pali_word.test.ts`, 31 passed. `dict_modes_filtering` 11 and `test_deconstructor_result_pagination` 13 still pass.)
  - [x] 10.6 qmllint stubs for any new bridge function; `make qml-test`, `make build -B`. (No new bridge function. `make qml-test`: 209 passed.)

### 11.0 Search options: Siam Rath as a third Pāli edition

**Specs.**

- Setting `include_siam_mula_in_search_results: bool` (default `true`) in `AppSettings`; bridge `get/set_include_siam_mula_in_search_results`; filter field `include_siam_mula`.
- SQL: `AND NOT (s.source_uid = 'siam')` when unchecked, in Fulltext, Contains and Title search; Tantivy: the same `source_uid` exclusion.
- No change to the "Text in both editions" dropdown, `PaliEditionPreference`, `hidden_edition()`, API/CLI `pali_edition`.

**Depends on:** 5.0 (Tantivy side).

- [x] 11.0 Search options (PRD §4.8b)
  - [x] 11.1 Add the setting with `#[serde(default = …true)]` so older settings JSON loads; add the bridge getter/setter and the `SuttaBridge.qml` stub. (Also `has_siam_records()` on the appdata handle and the bridge, with its stub.)
  - [x] 11.2 Add `include_siam_mula` to the filter struct in `types.rs` and `query_task.rs` (default `true`), and to every place that builds it (`api/src/helpers.rs`, `cli_support.rs`, `backend/examples/fts_bench.rs`) with `true`. (The three structs `SearchParams`, `SearchFilters`, `SearchQueryTask`; `#[serde(default = "default_true")]` on the two deserialized ones; every literal, tests included.)
  - [x] 11.3 Apply the exclusion in the Contains (FTS5), Title and Fulltext (Tantivy) paths, next to the `include_ms_mula` clauses (`query_task.rs:690` and the searcher filter). (SQL by the uid suffix, `NOT (uid LIKE '%/pli/siam')`, not `source_uid`, which walks each row's overflow pages (`hide_twins_sql()`); Tantivy by `source_uid` `siam`. `filter_suttas_query()` also serves the Uid Match paths, as the MS option does.)
  - [x] 11.4 `SuttaSearchWindow.qml`: "Siam Rath Mūla in Search" checkbox beside the MS / CST ones, shown when `has_siam_records()` is true; the dropdown untouched. (`has_siam_records` is read once per window; the related-sutta-not-found commentary search passes `include_siam_mula: false` with the other mūla options.)
  - [x] 11.4a Relabel the commentary options (PRD item 46b): in `SuttaSearchWindow.qml`, "CST Commentaries in Search" → "Commentaries in Search" and "CST Commentary in Translations" → "Commentaries in Translations", with the info dialog title and text updated. The behaviour is unchanged: `filter_out_commentary()`, Tantivy's `is_commentary` and `related_sutta_uids()` already go by the uid's text kind, so they cover `…att/th/mbu`. Settings keys, bridge functions, the `include_cst_commentary` filter field and the API keep their names.
  - [x] 11.4b Test: with `include_cst_commentary: false`, a Thai query matching an `…att/th/mbu` record does not return it in Fulltext, Contains or Title search; with `true` it does. (`backend/tests/test_thai_search_options.rs`, `dummy-` records in a temporary database with indexes built by the app's indexer. The check against real data is 14.8.)
  - [x] 11.5 Write the never-a-twin rule as a comment at `hide_twins_sql()` (and at the `has_other_edition` computation in the indexer).
  - [x] 11.6 Tests: unchecked hides `siam` records in Fulltext, Contains and Title search; a Thai-script query finds `siam` records under `pali_edition` MS, CST and Both. (Same test; it also checks that the MS/CST twin filter still applies to Roman queries.)
  - [x] 11.7 `cd backend && cargo test`, `cd api && cargo test`, `make qml-test`, `make build -B` pass. (2026-11-30: backend 1806 passed, 0 failed; api 22, backend_cli 231, bootstrap_cli 375 passed; QML 209 passed, no lint warning in a touched file; `make build -B` builds.)

### 12.0 Full bootstrap (phase 1), measurements and documentation

**Depends on:** all previous tasks.

- [x] 12.0 Full bootstrap (phase 1), measurements and documentation (PRD §4.9 item 49, §7.1)
  - [x] 12.1 Before the run: check language servers, `free -h`, `df -h .` in the dist folder; tell the maintainer the memory cap and parallelism. (The maintainer ran the bootstrap. The real-data tests and `make test` after it ran with no language server open, under `MemoryMax=12G`, 4 jobs, debug info off.)
  - [x] 12.2 Run the full bootstrap (or `--only-languages th` plus the general steps needed) capped; collect timings and sizes. (2026-11-30, `--only-languages=hu,th`, by the maintainer: 28 min 23 s in all; the bundle step 19.9 s (records 4.9 s, `th.thai_tipitaka` index 4.7 s, archive 8.2 s). 923 records, 202 commentary sections in 186 records. Archive 37.1 MB, database 112.7 MB, indexes 32.4 MB (`th`) and 6.2 MB (`pli`), `installed_bytes` 157.8 MB, `peak_bytes` 270.5 MB. Import on a dist copy: bundle 1.9 s, appdata +106 MiB; removal of `th` with the bundle 3 976 rows, compaction 1.5 s, 1192 → 1059 MiB. In the feature doc §2, §3, §5.)
  - [x] 12.3 Review the alignment report with the maintainer: DN and MN thresholds (§8 Q3), overrides to add; re-run the tool and the bundle step if overrides change. Settle §8 Q12 (release with DN and MN only, or wait for phase-2 collections). (2026-11-30: all eight edition × collection pairs accepted with no override, MCU MN the lowest at 0.954 (MN 94–100 missing from its dump). Q3: 0.95 kept. Q12: the maintainer releases when ready; the checkbox now names the collections by short labels ("Collections: DN, MN."), `collections_label()` in `sutta_bundles.rs`, so the line stays short as collections are added. No re-run needed. Report summary in the feature doc §1.1.)
  - [x] 12.3a A partial run's `languages.json` lists only the languages built in that run (an `--only-bundles` run: only `th`), so never copy one into `assets/` by hand; take it from a full run. (In the feature doc §2. For this run the maintainer patched the `th` entry by hand, commit f4b605ca.)
  - [x] 12.4 Confirm `languages.json` carries the measured `archive_bytes`, `installed_bytes` and counts; rebuild the app so the compiled copy has them. (They match the bootstrap log and the sidecar: 37 100 503 / 157 788 081 / peak 270 514 097; siam 186, royal 186, mcu 179, mbu 372; `["dn", "mn"]`. `make build -B` builds.)
  - [x] 12.5 Import the bundle into a copy of the dist appdata (never commit any `*.sqlite3`) and run the ignored real-data tests and the search query list. (The maintainer imported it into the dist appdata. Passed: `test_thai_tipitaka_real_commentary` on the release archive, `test_bundle_import_cost` (dist copy), the bootstrap's `test_real_data_thai_tipitaka_records` and `test_real_data_bundle_step`, and the tool's six real-data tests. The unrelated `suttas_core::test_real_data_thanissaro_map` failed on data drift (`thag3.8` is now mapped); its expected list is updated. `align` was re-run from the committed tool (`56762b1`): only `meta.tool_version` changed, every other table and the report are identical, so the bundle was not rebuilt. The query list of §8.1 with the repo's `simsapa search` on dist, Fulltext against Contains: equal for names and doctrinal terms, fewer in Fulltext for short words inside longer ones; Siam Rath stems match only whole tokens. Summary in the feature doc §8.2.)
  - [x] 12.6 Write `docs/thai-tipitaka-bundle.md`: sources and pinned SHA, uids, alignment method, report, overrides, tokenizer and versioned analyzer names, romanization, selection paths, bundle download / import / removal, the never-a-twin rule, the segmenter test results, the two phases and which collections the bundle holds, a pointer to the alignment tool (whose own docs hold the alignment rules and the aligned-DB contract). (Written through the earlier tasks; added §1.1, the report and acceptance, the phases, and the new import and removal figures.)
  - [x] 12.7 Add a line to CLAUDE.md's feature list and an entry in `docs/README.md`; update `PROJECT_MAP.md`, `docs/sutta-navigation-tree.md` (Thai commentary records), `docs/fulltext-index-storage-and-file-locking.md` (`<lang>.<bundle>` folders), `docs/language-download-implementation.md`, `docs/backend-cli-and-npm-package.md`, `docs/simsapa-cli-and-localhost-api.md` (self-contained: no links or paths), `docs/releases-info-and-fallback.md`. (Most came with the earlier tasks; added the Thai commentary to the commentary-kind rule in `sutta-navigation-tree.md`, the ignored `suttas_bundles` key in `releases-info-and-fallback.md`, and the short collection labels in `language-download-implementation.md`.)
  - [x] 12.8 `make test` passes; `git status` shows no database files. (2026-11-30: backend 1818, bootstrap_cli 378, api 22, backend_cli 231, QML 209, jest 235 passed, no lint warning in a touched file. `tests/test_search.rs` did not compile, missing the `vacuum_appdata_marker` field of `AppGlobalPaths`; fixed. No database in `git status`.)

### 13.0 Phase 2: the other collections (a sub-project in the alignment tool)

**Specs.**

- Phase 2 is planned and tracked in the alignment tool's own `tasks/`, not here. This task only starts it and records the hand-over.
- Findings to carry into its PRD (measured 2026-11-25, PRD §4.2 item 11, §4.3 items 13–15):
  - **SN and AN:** Siam Rath has no sutta headings; suttas end with an ordinal line (`ปฐมํ ฯ`) and titles appear only in the uddāna. Royal has numbered, titled sutta headings (`๑ เทศนาสูตร`) and `จบสูตรที่ ๑`. Boundaries come from both.
  - **`sya<vol>.<n>` is a Siam Rath page, not a paragraph number** (found in task 3; the tool's `docs/alignment.md`). The per-collection "hit / miss" counts of PRD item 15 read it as a paragraph number and must be re-measured by page. In SN and AN a page holds several suttas, so the `sya` page narrows the search to a page, and the ordinal end lines and Royal headings find the boundary on it.
  - **Files without `sya`:** SN 574 of 1,816; AN 864 of 1,407 (volume 22 has none). These need the order-and-title fallback and the range records.
  - **KN, Vinaya, Abhidhamma:** `sya` on 1,525 of 2,351, 371 of 419 and 773 of 1,102 SuttaCentral files. Vinaya and Abhidhamma uids are per rule or section over continuous paragraphs.
  - **Mahamakut commentary** exists in the Vinaya (Samantapāsādikā; headings not yet identified) and the Abhidhamma (Kathāvatthu closes with `อรรถกถา<title> จบ`). Opening and closing counts disagree in several volumes (32: 21/270, 34: 53/2), so the heading forms are per volume.
  - The Abhidhamma commentary uid scheme (PRD §8 Q1).
- Each collection joins the bundle when it is `accepted`; then a re-bootstrap. Item 10's per-collection rule moves its SuttaCentral Royal texts out of `suttas_lang_th` in the same run.

**Depends on:** 2.0–4.0 (the tool and the aligned DB contract); can start once phase 1's aligned DB is stable, in parallel with 5.0–12.0.

- [x] 13.0 Phase 2 hand-over (PRD §4.3a item 18f)
  - [x] 13.1 With the maintainer, choose the order of the phase-2 collections. (2026-11-30: SN, AN, KN, Vinaya, Abhidhamma. One PRD for SN and AN first, the Mahamakut SN and AN commentary included; whether SN ships alone when accepted, the maintainer decides at the time.)
  - [x] 13.2 Write the phase-2 PRD and task list in the tool's `tasks/`, from the findings above. (A handover draft, `tasks/2026-11-30-185439-prd---phase-2-sn-and-an.md` in the tool: the findings above, an outline of requirements, and a planned examination of the range approach (the maintainer asked for one, comparing `tipitaka-xml-parser` and other options, before the PRD rule of step 14.5 is kept). The maintainer fleshes out the full PRD and its task list later.)
  - [x] 13.3 Note in `docs/thai-tipitaka-bundle.md` that collections are added by the tool and a re-bootstrap, with no app change, and how to check a new collection (report, acceptance, `--only-bundles thai_tipitaka`, the item-10 guard). (§1.2, "Adding a collection".)

### 14.0 Mahamakut commentary

Needs no schema change: `commentary_sections` and `commentary_section_uids` are in the aligned DB from the start.

**Specs.**

- **Tool:** classify Mahamakut DN/MN blocks into canon and commentary, and write `commentary_sections` (text blocks plus the `sc_uid`s each section covers, an introduction flag). In MN the pattern is regular: sutta heading, `[n]` paragraphs, `อรรถกถา<title>`, commentary, a closing in one of the forms of PRD item 11 (`จบอรรถกถา…`, `จบ อรรถกถา…`, `จบ อรรถกถาแห่ง…`), `จบสูตรที่ ๑`.
- Commentary records: `<cst_att_text_code>/th/mbu`, the unit from the `att` row of `cst_commentaries` for each covered `sc_uid` (every DN and MN text has one), merged in order by the bootstrap.

**Depends on:** 3.0, 4.0.

- [x] 14.0 Mahamakut commentary sections (PRD §4.2 items 11–12)
  - [x] 14.1 Tool: classify Mahamakut DN/MN blocks into canon / commentary (openings `อรรถกถา<title>สูตร` and the other forms of item 11; closings in all three forms; book and vagga introductions). Unclassified paragraphs are reported and left out. The parser keeps the commentary's citations of canon paragraphs (`(๒๖)` / `[๒๖]` at a block start, number not above the last canon paragraph) as `text` and reports them as `commentary_paragraph_citation`; they can help assign sections to suttas.
  - [x] 14.2 Tool: assign commentary sections to suttas by order and by the number or title in the heading; write `commentary_sections`; count openings and closings per volume for the report, and list unclassified Mahamakut paragraphs and multi-unit sections in it. (By order: every DN and MN sutta has a Mahamakut placement, so the blocks after a sutta's canon, to the next placement, are its commentary. The heading's title is compared with the canon heading and a difference reported (`commentary_title_differs`, 38, spelling differences such as `จุลล` / `จูฬ`). DN and MN: 186 commentary sections and 16 introductions; 15 runs left out, the vaggas' sutta lists, a title page, MN 9's summary and MN 120's topic list; no multi-unit section.)
  - [x] 14.3 Tool: fixture tests for the canon/commentary split, the closing forms and the introductions.
  - [x] 14.4 Bootstrap: merge commentary sections into `<text_code>/th/mbu` records through `cst_commentaries`; introductions at the start of the unit of the vagga's first sutta; a section covering several units in its first sutta's unit, reported.
  - [x] 14.5 Bootstrap unit tests: unit merging, introductions placement.
  - [x] 14.6 Re-run the tool and the step; inspect `mn1.att/th/mbu` and `dn1.att/th/mbu` by hand. (The step was run by the ignored `test_real_data_bundle_step` into a scratch folder, not by a bootstrap into dist: 923 records, mbu 372; archive 37 MB, `th` index 32.6 MB. The release bootstrap, and the `bundle` object in `assets/languages.json` after it, are the maintainer's. Read by hand: `mn1.att`, `dn1.att` (opens with the Sumaṅgalavilāsinī introduction), `mn11.att` (the vagga introduction). The DN introduction's verse lines come out as separate `heading` / `text` blocks, the parser's layout guess of 4.9.)
  - [x] 14.7 Add "and the Mahamakut commentaries" to the Thai Tipiṭaka description in `LanguageBundleHelper.description_text()` (PRD item 24).
  - [x] 14.8 Against the real records (with the bundle's index folders): unticking "Commentaries in Search" hides `…att/th/mbu` records in Fulltext, Contains and Title search, and they are listed in the translations only with "Commentaries in Translations". (11.4b checks this on `dummy-` records only.)
