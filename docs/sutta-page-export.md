# Sutta page export ("Export page as...")

The sutta reader's hamburger menu has an **"Export page as..."** item. It opens
a window where the reader checks one or more formats (HTML, Markdown,
Org-Mode, Word .docx), chooses **This text only** or **With the translations
shown in the tab**, and picks a folder. Each checked format is written as one
file. The export follows the tab as it is on screen: its layout, its column
list, Show references, Romanize, the fonts and the author colours.

Source PRD: `tasks/2026-12-02-134701-prd---sutta-page-export.md` (moved to
`tasks/archive/` once complete).

## 1. The flow, end to end

| Step | Where |
|---|---|
| Menu item `data-action="export-page"`, Tab group | `assets/templates/menu.html` |
| Enabled only on a sutta-table text page (`window.SUTTA_DISPLAY` set) | `sync_export_menu_item()`, `page_is_sutta_text()` in `src-ts/display_settings.ts`, called on every page load from `src-ts/simsapa.ts` |
| The page's display state as JSON | `export_page_payload()` (`display_settings.ts`), exposed as `window.ssp_export_page_payload` |
| Sent in the `text` field of `POST /sutta_menu_action` (empty on a non-sutta page) | `runAction()` in `assets/js/suttas.js` |
| The `export-page` case, with the `is_sutta_content()` check | `open_sutta_export_window()` in `SuttaSearchWindow.qml` |
| The window (declared inline in `SuttaSearchWindow.qml`) | `bridges/assets/qml/SuttaExportWindow.qml` |
| File names for the overwrite check (no database) | `SuttaBridge.sutta_page_export_file_names()` → `sutta_export_file_names()` |
| The export, on a worker thread | `SuttaBridge.sutta_page_export_background()` → `run_sutta_export()` |
| Result signal `suttaPageExportReady(result_json)` | `bridges/src/sutta_bridge.rs`, via `queue_or_log()` |
| The document model and its builder | `backend/src/sutta_export.rs` |
| HTML, Markdown, Org-Mode writers | `backend/src/sutta_export_text.rs` |
| Word writer | `backend/src/sutta_export_docx.rs` on `docx_export.rs`'s `build_docx_package()` |

## 2. The request: the page's state, not the saved settings

The reader can change the layout, the columns (column bar), Show references,
Romanize, the fonts and the colours without saving them. The export must match
the screen, so the page sends what it shows:

- the render parameters (layout, Show references, Romanize, and through
  `shown_uids()` the column list in display order) from `window.SUTTA_DISPLAY`,
  which `content_reload.ts` updates after each re-render;
- the fonts and colours from `display_settings.ts`'s current settings, which
  apply at once as CSS variables.

The window adds `formats` (in the list's order, not the order they were
checked), `with_translations`, `light_theme` and `export_id`. The fields are
those of `SuttaExportRequest` (`backend/src/sutta_export.rs`); the TypeScript
side is `ExportPagePayload`. Never resolve the columns from the saved settings:
the column bar's list can differ from them.

The window's choices are not saved. Each open starts with no format checked,
and the content radio defaults to "With the translations…" when the page shows
two or more **distinct** texts (Repeat Pāli lists the Pāli more than once),
otherwise "This text only", with the second option disabled.

## 3. Which texts, in which body

`build_sutta_export()` decides, in this order:

1. **The chosen text** (`export_scope()`): the opened text (`opened_uid`) when
   it is among the shown texts, otherwise the first shown text. The column bar
   can take the opened text off the page, and the page then renders the
   remaining column. The chosen text gives the title, reference, uid and the
   file name.
2. **This text only, Solo, or fewer than two shown texts:** `Single`, the
   chosen text's standard rendering (`render_sutta_standard_body()`).
3. **With translations:** the columns are resolved by the server exactly as
   for a render, `resolve_sutta_display_options()` with explicit overrides
   (layout, the page's column list, **`repeat_pali = Off`**, Show references,
   Romanize) and `resolve_column_suttas()`. The page's list is already
   arranged; with Repeat Pāli off, `arrange_repeat_pali()` collapses the
   repeated Pāli to one column, so each text appears once. Then:
   - every column segmented and `columns_can_align()` → `Aligned` (Lines or
     Columns), on the **opened text's template**;
   - two or more columns otherwise (a text without segments, or texts of two
     families such as CST and SuttaCentral) → `Unaligned`, each whole text;
   - one column left (the Lines-mode drop of a text that cannot align) →
     `Single`, read alone.

The `/en/opentipitaka` AI footer and licence is added once as the document's
`footer` when an aligned body includes such a text (the template the body is
built on lacks it).

## 4. Building from the data, not from the page's HTML

Each text is taken from `sutta_to_segments_json()` (aligned bodies) or its
standard rendering (single and unaligned bodies), and each text's HTML is
parsed **once**; the four writers share the resulting `SuttaExportDocument`.

Traps:

- **The Bilara template is not self-contained per segment** (a block opens in
  one entry and closes in a later one). The aligned body never parses entries
  one by one: `template_skeleton()` substitutes a placeholder element for every
  segment into the whole template, parses it once, and reads the block each
  segment is in. A column's segments are likewise parsed as one fragment
  (`segment_cells()`), so notes are numbered in reading order.
- **Never pass `content_json` through `serde_json::Value`**: it is read into an
  `IndexMap` to keep the text order.
- The walker (`Walker` in `sutta_export.rs`) keeps headings, paragraphs, list
  items, quotes, bold, italic, `<br>`, verse lines, references, note markers
  and variants, and drops other markup keeping its text. It skips the hidden
  `a.ref` source anchors (the visible references are `span.reference`),
  note back-links, the notes lists (read into the notes first) and sutta
  glosses (`span.gloss-wrap`, `div.gloss`).

## 5. Notes and variants

All of these become numbered footnotes, numbered per text in reading order:

- translator notes and SuttaCentral comments (the structured `Footnote` values
  of `sutta_to_segments_json()`), editor's notes (`ssp-fn-editor`) included;
- the definitions list a standard rendering puts after the text
  (`section.ssp-footnotes li.ssp-fn-def[value]`), and the stored notes list of
  Ānandajoti's pages (`section.notes li[value]`);
- **variant readings**, CST ⧫ notes included, **whatever
  `show_all_variant_readings` says**: the renderer always emits them, hidden
  as `span.variant.hide` inside `span.variant-wrap` when the setting is off.
  A variant note reads "Variant: <reading>". The ⧫ mark is not exported.

Per format: Word real footnotes (`word/footnotes.xml`, numbered by Word through
the document); Markdown `[^label]` with definitions at the end; Org `[fn:label]`
with a `* Footnotes` section; HTML superscript links to a notes list after
each text (after the whole body in Lines), with back-links. The labels carry
the text's prefix (`fn-<footnote_id_prefix(uid)>-<n>`), as the multi-column
view does, so they stay unique with several texts in one document.

## 6. Layouts per format

| Body | HTML | Markdown / Org | Word |
|---|---|---|---|
| Single | one text | one text | one text |
| Aligned, Lines | per segment, each text's part in column order, one group per segment; each text its own CSS class | the same; translations in italics (their own italics set upright) | each text's part its own paragraph, a gap after each group |
| Aligned, Columns | whole texts one after another under their labels | the same | borderless table: a header row of labels, **one row per segment**, a cell per text |
| Unaligned | whole texts under labels | the same | the same table with one row, each whole text in its cell |

Labels: "Pāli", "Pāli (CST)" for another edition, "English — Sujato"
(`text_label()`).

**Verse lines** (`span.ssp-line.ssp-indent-N` from `render_verse_lines()`):

- HTML: one `span.line.ind-N` block per line, with a left padding per level;
- Markdown: a trailing `\` hard break after each line, and the indent as
  **non-breaking spaces** — plain leading spaces would make a code block;
- Org: the verse inside `#+begin_verse` … `#+end_verse`, which keeps line
  breaks and leading spaces (a plain paragraph drops both);
- Word: lines of one level are one paragraph joined by `<w:br/>`; a change of
  level starts a paragraph with that level's left indent.

**Escaping:** Markdown escapes `\ * _ [ ] #` and backticks, and a line-start
`-`, `+` or `N.`; Org guards a line starting with `*` or `#+` and `[fn:`-like
text; HTML escapes `& < >`.

## 7. Fonts and colours (HTML and Word)

`text_style()` follows the page's two reading modes
([sutta-display-settings-and-multi-column-view.md](./sutta-display-settings-and-multi-column-view.md)
§1 "Text size: two reading modes"): a text read alone takes the reading font
(serif) at the read-alone size (Pāli × 1.25); texts read together take each
font group's family, size, line height, weight and style, and the author
colours (key `pali` for Pāli, else the text's `source_uid`).

**Colours only with the light theme.** The palette has light inks and dark
backgrounds for the dark theme, and an export is a white page. With the dark
theme both maps are left out, and the window says so in one line
(`colours_left_out` marks a document where this happened).

- **HTML:** a small `<style>` block of its own; fonts **named, not embedded**
  (`"Crimson Pro SSP", "Crimson Pro", serif`; `"Source Sans 3 SSP", "Source
  Sans 3", sans-serif`; `"Sarabun"` added as a fallback with Thai script). The
  reader's CSS is not embedded; the file opens offline.
- **Word:** a paragraph style per text (`SuttaText0`, `SuttaText1`, …), so a
  text can be restyled in Word in one place; a background becomes the
  shading of the text's paragraphs and cells. Serif is the embedded Crimson
  Pro, sans the embedded Source Sans 3. Thai-script runs (`/th/…`, and a
  `/pli/siam` text not romanized) set **Sarabun** as the complex-script font
  (`w:cs`). **A font style is embedded only when a run uses it** (regular
  always): Source Sans 3 is about 300 KB per style.

## 8. The Word package: `PackageExtras`

`build_docx_package()` (`docx_export.rs`) takes `PackageExtras`: an optional
footnotes part, extra styles, and the font set. With the footnotes part it also
writes the relationship, the `Override` content type, `<w:footnotePr>` in the
settings and the `FootnoteText` / `FootnoteReference` styles. The part starts
with the separator and continuation-separator entries (ids `-1` and `0`); real
notes count from `1`.

**The Gloss and Prompts packages pass `PackageExtras::default()` and must stay
as they are**: no footnotes part, no Source Sans 3 or Sarabun.
`test_gloss_and_chat_docx_have_no_sutta_export_parts` pins it.

## 9. Writing the files in the background

The largest texts hold 1.1–1.7 MB of `content_json`
(`pli-tv-bu-vb-pj1.tik/en/opentipitaka` and its `/pli/cst` twin, the CST
`.att` / `.nrf` texts), so the export never runs on the GUI thread.
`sutta_page_export_background(folder_url, request_json)` starts a
`std::thread` that calls `run_sutta_export()`: it builds the document **once**
and writes each format through `save_bytes_to_folder()`'s `SaveFolder` (a
`Send` form of the picked folder: a desktop path or an Android SAF tree URI,
see [android-file-saving-saf.md](./android-file-saving-saf.md)). A failure in
one format does not stop the others; when the document cannot be built, every
format fails with that error. It logs the time taken, then emits
`suttaPageExportReady` with `{export_id, saved: [...], failed: [{name,
error}]}` through `queue_or_log()`.

File names: the chosen text's uid with `/` → `_`, plus `_with-translations`
when that was chosen and the tab shows two or more texts outside Solo
(`sutta_export_file_stem()`):
`mn10_pli_ms.html`, `mn10_pli_ms_with-translations.docx`. Before the export
the window asks **once** to overwrite any that exist.

The window:

- disables Export... and shows "Exporting…" while `is_exporting`;
- holds the screen awake with its own holder,
  `set_keep_screen_on("sutta_page_export", …)`, released in the result
  handler on success and failure, never in `onClosing`
  ([keep-screen-awake.md](./keep-screen-awake.md));
- **guards the result**: the signal is on the shared bridge, and two reader
  windows can export at once, so a window takes a result only while
  `is_exporting` and only with its own `export_id` (a result that cannot be
  parsed is taken, or the screen hold would never be released);
- when the export window was closed during the export, the result goes to the
  reader as a transient message. The reader is pooled (hidden, never
  destroyed), so the result always has a receiver
  ([window-lifecycle-and-reuse.md](./window-lifecycle-and-reuse.md) §5b).

## 10. Tests

- `backend/src/sutta_export.rs`, `sutta_export_text.rs`,
  `sutta_export_docx.rs`: fixed-input unit tests of the walker, the notes, the
  file names and each writer per body.
- `backend/tests/test_sutta_page_export.rs`: the document against the dist
  database — Solo, Lines, Columns, the block fallback, the Lines-mode drop,
  the Repeat Pāli collapse, the chosen-text rule, notes and variants, every
  marker of every writer resolving, references, the AI footer, colours, the
  licence line, `run_sutta_export()`'s per-format failures.
- `src-ts/display_settings.test.ts`: the menu item's state and the payload
  read from the page, not the saved defaults.
- `bridges/assets/qml/tst_SuttaExportWindow.qml`: the window's defaults,
  request, reset on open and result guard.
