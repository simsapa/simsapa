# Tasks: Export the Sutta Page ("Export page as...")

PRD: [2026-12-02-134701-prd---sutta-page-export.md](./2026-12-02-134701-prd---sutta-page-export.md)

## Relevant Files

- `backend/src/sutta_export.rs` — the export request (the page's display state and the window's choices), the format-neutral export document, and its builder: chosen text, columns resolved with Repeat Pāli off, Single / Aligned (Lines, Columns) / Unaligned bodies, notes and variants, verse lines, references, styles, licence line; unit tests.
- `backend/src/sutta_export_text.rs` — the HTML (own small `<style>`, fonts named, not embedded), Markdown and Org-Mode writers for the export document: header, Single / Lines / whole-texts-under-labels bodies, verse lines (HTML line blocks, Markdown NBSP indents + hard breaks, Org `#+begin_verse`), escaping, emphasis boundaries, per-text footnote labels; fixed-input unit tests.
- `backend/src/text_export.rs` — `normalize()` and `escape_html()` made `pub(crate)` for the page export writers.
- `backend/src/lib.rs` — registers the `sutta_export` and `sutta_export_text` modules.
- `backend/src/app_data.rs` — `render_sutta_standard_body()` and `resolve_column_suttas()` made `pub(crate)` for the export.
- `backend/tests/test_sutta_page_export.rs` — the export document against the dist database: Solo, Lines, Columns, block fallback, Lines-mode drop, Repeat Pāli collapse, chosen-text rule, notes and variants, references, AI footer, colours, licence line; every note marker of the HTML, Markdown and Org writers resolving in each layout; Lines Markdown alternating Pāli and English.

## Instructions for Completing Tasks

**IMPORTANT:** As you complete each task, you must check it off in this markdown file by changing `- [ ]` to `- [x]`. This helps track progress and ensures you don't skip any steps.

Example:
- `- [ ] 1.1 Read file` → `- [x] 1.1 Read file` (after completing)

Update the file after completing each sub-task, not just after completing an entire parent task.

## Tasks

- [x] 1.0 Backend: the export request and the export document model (`backend/src/sutta_export.rs`) — resolve the chosen text and the tab's columns (with `repeat_pali = Off`) into a format-neutral document: header (incl. licence fields where present), Solo / interleaved Lines / aligned Columns / unaligned blocks, footnotes incl. variants collected whatever `show_all_variant_readings` says (glosses left out), verse lines, references, romanization, Thai-script flag, light-theme-only colours; each text's HTML parsed once; unit tests
- [x] 2.0 Backend: HTML (with its own small `<style>`, fonts named not embedded), Markdown and Org-Mode writers for the export document — verse lines as NBSP indents + hard breaks (Markdown) and `#+begin_verse` (Org), escaping, per-text footnote labels — with fixed-input unit tests
- [ ] 3.0 Backend: Word (.docx) writer — per-segment column table, interleaved Lines, real Word footnotes (separators, `footnotePr`, rels, content types, styles), fonts (Crimson Pro, Source Sans 3, Sarabun for Thai script; only the styles used are embedded) and author colours — with `build_docx_package()` taking these as optional inputs so the Gloss and Prompts .docx output is unchanged (pinned by a test)
- [ ] 4.0 Bridge: one background `SuttaBridge` export call — build the document once, write every checked format with `save_bytes_to_folder()` (desktop and Android SAF) on a worker thread, report through `queue_or_log()` with a result signal — plus the qmllint stub
- [ ] 5.0 Reader page: the "Export page as..." menu item, its enabled state keyed on `window.SUTTA_DISPLAY`, and the display-state payload (opened uid, shown texts, layout, references, romanize, fonts, colours) sent in the `text` field of the `export-page` action
- [ ] 6.0 QML: `SuttaExportWindow.qml` (declared inline in `SuttaSearchWindow.qml`) and the `export-page` handling — `is_sutta_content()` guard, formats, content scope with the "this text" rule, read-only layout line, dark-theme colour note, folder pick, overwrite confirm, busy state, keep-screen-awake holder, "initiated here" guard, result message, window-lifecycle §5b row
- [ ] 7.0 Docs, PROJECT_MAP and the full test run (Rust, TypeScript, QML lint/tests, `make build -B`), plus a timed export of `pli-tv-bu-vb-pj1.tik/en/opentipitaka` beside `/pli/cst` for the commit message
