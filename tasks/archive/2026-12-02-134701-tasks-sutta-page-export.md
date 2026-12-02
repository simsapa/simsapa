# Tasks: Export the Sutta Page ("Export page as...")

PRD: [2026-12-02-134701-prd---sutta-page-export.md](./2026-12-02-134701-prd---sutta-page-export.md)

## Relevant Files

- `backend/src/sutta_export.rs` — the export request (the page's display state and the window's choices), the format-neutral export document, and its builder: chosen text, columns resolved with Repeat Pāli off, Single / Aligned (Lines, Columns) / Unaligned bodies, notes and variants, verse lines, references, styles, licence line; the formats, the file names (`sutta_export_file_names()`, no database needed) and `run_sutta_export()`, which builds the document once and writes each format through a callback, collecting `{saved, failed}`; unit tests.
- `backend/src/sutta_export_text.rs` — (`header()`, `row_cells()` and `with_reference()` shared with the Word writer) the HTML (own small `<style>`, fonts named, not embedded), Markdown and Org-Mode writers for the export document: header, Single / Lines / whole-texts-under-labels bodies, verse lines (HTML line blocks, Markdown NBSP indents + hard breaks, Org `#+begin_verse`), escaping, emphasis boundaries, per-text footnote labels; fixed-input unit tests.
- `backend/src/sutta_export_docx.rs` — the Word writer for the export document: per-text paragraph styles (font, size, line height, weight, style, ink, background), Lines paragraphs, the Columns table (a row per segment) and the one-row table of texts that cannot be aligned, verse lines as `<w:br/>` with per-level indents, real Word footnotes, Sarabun for Thai-script runs, and embedding only the font styles in use; fixed-input unit tests.
- `backend/src/docx_export.rs` — `build_docx_package()` takes `PackageExtras` (a footnotes part with its relationship, content type, `footnotePr` and styles; extra styles; the font set) and embeds Source Sans 3 and Sarabun on request; the Gloss and Prompts packages pass none and are unchanged (pinned by a test); package helpers made `pub(crate)`.
- `backend/src/text_export.rs` — `normalize()` and `escape_html()` made `pub(crate)` for the page export writers.
- `backend/src/lib.rs` — registers the `sutta_export`, `sutta_export_text` and `sutta_export_docx` modules.
- `backend/src/app_data.rs` — `render_sutta_standard_body()` and `resolve_column_suttas()` made `pub(crate)` for the export.
- `bridges/src/sutta_bridge.rs` — `SaveFolder` (a `Send` form of the picked folder, desktop path or Android SAF tree URI) behind `save_bytes_to_folder()`; `sutta_page_export_file_names()` for the overwrite check; `sutta_page_export_background()` running the export on a worker thread and reporting with the `suttaPageExportReady` signal through `queue_or_log()`.
- `bridges/assets/qml/com/profoundlabs/simsapa/SuttaBridge.qml` — qmllint stub: the two export functions and the `suttaPageExportReady` signal.
- `assets/templates/menu.html` — the "Export page as..." item (`data-action="export-page"`) in the Tab group, disabled by default with a title saying why.
- `src-ts/display_settings.ts` — `page_is_sutta_text()` (keyed on `window.SUTTA_DISPLAY`), `sync_export_menu_item()` (enabled state and title), and `export_page_payload()`: the page's on-screen display state (opened uid, shown texts, layout, references, romanize from `SUTTA_DISPLAY`; fonts and colours from the unsaved settings) in `SuttaExportRequest`'s field names.
- `src-ts/simsapa.ts` — syncs the export item on every page load and exposes `window.ssp_export_page_payload`.
- `assets/js/suttas.js` — `runAction("export-page")` sends the payload JSON in `text` (empty on a non-sutta page) and `SUTTA_UID` in `uid`.
- `assets/js/simsapa.min.js` — the rebuilt webpack bundle.
- `src-ts/display_settings.test.ts` — the export item's enabled state and title, the payload reading the on-screen state (not the saved defaults), Solo showing the opened text.
- `bridges/assets/qml/SuttaExportWindow.qml` — the "Export page as..." window: formats, the content choice (distinct shown texts, with-translations default), the read-only layout line, the dark-theme colour note; builds the request from the page state, folder pick, one overwrite confirmation, the background export with its "Exporting…" state, the `sutta_page_export` keep-screen-on holder and the "initiated here" guard; the result in a dialog, or to the reader when the window was closed.
- `bridges/assets/qml/tst_SuttaExportWindow.qml` — QML tests of the window: content default, repeated Pāli counted once, request fields and format order, reset on open, the result guard, the result going to the reader.
- `bridges/assets/qml/SuttaSearchWindow.qml` — the `export-page` action (`open_sutta_export_window()`, with the `is_sutta_content()` check) and the inline `SuttaExportWindow`, showing a result that arrives after the export window was closed.
- `bridges/assets/qml/SuttaHtmlView.qml` — `is_sutta_content()` passed through from the loaded view.
- `bridges/build.rs` — `assets/qml/SuttaExportWindow.qml` in `qml_files`.
- `docs/window-lifecycle-and-reuse.md` — §5b row for `SuttaSearchWindow` and the page export.
- `docs/sutta-page-export.md` — the feature doc: the flow end to end, the on-screen request, which texts in which body, building from the data, notes and variants, layouts and verse lines per format, fonts and colours, `PackageExtras`, the background export and its result guard, the tests.
- `docs/sutta-display-settings-and-multi-column-view.md` — related-docs link to the page export doc.
- `docs/README.md` — the index entry for the page export doc.
- `AGENTS.md` (`CLAUDE.md`) — the page export doc in the feature docs list.
- `PROJECT_MAP.md` — the export modules, window and test file, `PackageExtras`, `SaveFolder`.
- `backend/tests/test_sutta_page_export.rs` — the export document against the dist database: Solo, Lines, Columns, block fallback, Lines-mode drop, Repeat Pāli collapse, chosen-text rule, notes and variants, references, AI footer, colours, licence line; `run_sutta_export()` writing every format and reporting each failure; every note marker of the HTML, Markdown, Org and Word writers resolving in each layout; Lines Markdown alternating Pāli and English; the Word Columns table with a row per segment.

## Instructions for Completing Tasks

**IMPORTANT:** As you complete each task, you must check it off in this markdown file by changing `- [ ]` to `- [x]`. This helps track progress and ensures you don't skip any steps.

Example:
- `- [ ] 1.1 Read file` → `- [x] 1.1 Read file` (after completing)

Update the file after completing each sub-task, not just after completing an entire parent task.

## Tasks

- [x] 1.0 Backend: the export request and the export document model (`backend/src/sutta_export.rs`) — resolve the chosen text and the tab's columns (with `repeat_pali = Off`) into a format-neutral document: header (incl. licence fields where present), Solo / interleaved Lines / aligned Columns / unaligned blocks, footnotes incl. variants collected whatever `show_all_variant_readings` says (glosses left out), verse lines, references, romanization, Thai-script flag, light-theme-only colours; each text's HTML parsed once; unit tests
- [x] 2.0 Backend: HTML (with its own small `<style>`, fonts named not embedded), Markdown and Org-Mode writers for the export document — verse lines as NBSP indents + hard breaks (Markdown) and `#+begin_verse` (Org), escaping, per-text footnote labels — with fixed-input unit tests
- [x] 3.0 Backend: Word (.docx) writer — per-segment column table, interleaved Lines, real Word footnotes (separators, `footnotePr`, rels, content types, styles), fonts (Crimson Pro, Source Sans 3, Sarabun for Thai script; only the styles used are embedded) and author colours — with `build_docx_package()` taking these as optional inputs so the Gloss and Prompts .docx output is unchanged (pinned by a test)
- [x] 4.0 Bridge: one background `SuttaBridge` export call — build the document once, write every checked format with `save_bytes_to_folder()` (desktop and Android SAF) on a worker thread, report through `queue_or_log()` with a result signal — plus the qmllint stub
- [x] 5.0 Reader page: the "Export page as..." menu item, its enabled state keyed on `window.SUTTA_DISPLAY`, and the display-state payload (opened uid, shown texts, layout, references, romanize, fonts, colours) sent in the `text` field of the `export-page` action
- [x] 6.0 QML: `SuttaExportWindow.qml` (declared inline in `SuttaSearchWindow.qml`) and the `export-page` handling — `is_sutta_content()` guard, formats, content scope with the "this text" rule, read-only layout line, dark-theme colour note, folder pick, overwrite confirm, busy state, keep-screen-awake holder, "initiated here" guard, result message, window-lifecycle §5b row
- [x] 7.0 Docs, PROJECT_MAP and the full test run (Rust, TypeScript, QML lint/tests, `make build -B`), plus a timed export of `pli-tv-bu-vb-pj1.tik/en/opentipitaka` beside `/pli/cst` for the commit message
