# PRD: Export the Sutta Page ("Export page as...")

## 1. Introduction / Overview

A reader who has a sutta open, alone or with translations beside it, has no
way to keep the page as a document: to print it, share it, annotate it in a
word processor or keep it in notes. The Gloss tab can export to HTML,
Markdown, Org-Mode and Word, but the reader page cannot.

This feature adds an **"Export page as..."** item to the sutta reader's
hamburger menu. It opens an export window modelled on the Gloss tab's
`GlossExportWindow.qml`: the user checks one or more document formats, chooses
whether to export **only the opened text** or **the opened text with the
translations shown in the tab**, then picks a folder. Each checked format is
written as one file.

The export follows the tab's current display state: its layout (Solo, Lines,
Columns), its column list, Show references, Romanize, the font and colour
settings, and verse line breaks.

**Goal:** a reader can save the page they are reading, as they see it, in the
formats the Gloss export already supports, without leaving the reader.

## 2. Goals

1. Export the opened sutta-table text to **HTML, Markdown, Org-Mode and Word
   (.docx)** in one action, with several formats at once.
2. Offer two content scopes: **This text only** and **With the translations
   shown in the tab**.
3. Keep the layout's structure: per-segment interleave for Lines, aligned
   table rows (in .docx) for Columns, whole texts under headings where the
   format cannot show columns.
4. Carry the tab's display settings (references, romanization, fonts, colours,
   verse lines) into the export.
5. Keep translator notes, SuttaCentral comments and variant readings as
   **footnotes**.
6. Reuse the Gloss export's file-writing path (folder pick, overwrite confirm,
   Android SAF) and its clean document style.

## 3. User Stories

- **US-1:** As a reader, I want to export the sutta I'm reading to Word, so
  that I can print it or annotate it in a word processor.
- **US-2:** As a reader comparing the Pāli with Sujato's English in Columns
  mode, I want the Word export to keep the two texts side by side, sentence by
  sentence, so that the printed page reads like the screen.
- **US-3:** As a reader in Lines mode, I want the Markdown export to keep each
  Pāli line followed by its translation, so that I can study it in my notes
  app.
- **US-4:** As a reader, I want to export only the Pāli text, even though
  translations are shown in the tab, so that I get a clean copy of the root
  text.
- **US-5:** As a reader of a Siam Rath text that I read romanized, I want the
  export to be romanized too.
- **US-6:** As a reader, I want translator notes and variant readings kept as
  footnotes, so that the export loses nothing that the page shows.
- **US-7:** As a reader on Android, I want to save the export to a folder I
  pick, as the Gloss export does.

## 4. Functional Requirements

### 4.1 The menu item

1. The reader's hamburger menu (`assets/templates/menu.html`) must gain an
   item **"Export page as..."** in the **Tab** group, with
   `data-action="export-page"`.
2. The item must be **enabled only on pages showing a sutta-table text**
   (suttas, commentaries `.att`/`.tik`, sub-commentaries, CST texts, bundle
   texts such as `/pli/siam`). On dictionary entries, DPD headwords, bold
   definitions, library book chapters and the Timeline it must be shown
   **disabled**, as "Romanize Thai-script Pāli" is (`disabled` class and
   `aria-disabled="true"`), with a `title` explaining why.
   `menu.html` is shared by all reader pages, so the page decides by whether
   `window.SUTTA_DISPLAY` is set (only a sutta render injects it), the same
   way `sync_romanize_menu_item()` keeps the Romanize item's state. QML checks
   again with `is_sutta_content()` (`SuttaHtmlView_*.qml`) and shows a
   transient message instead of the window if the page is not a sutta.
3. Choosing the item must send the action to QML, where
   `SuttaSearchWindow.qml` handles it in the same `switch` as `copy-tab-uid`.
   The message must carry the page's **current display state** as the page
   has it at that moment, not as the saved defaults say:
   - the opened text's uid (`SUTTA_UID`);
   - the effective layout (`solo` / `linebyline` / `sidebyside`);
   - the shown texts (`shown_uids()`: the opened text in Solo, otherwise the
     column list in display order, as the column bar holds it);
   - Show references (on/off);
   - whether the text is romanized (the setting, or the one-off menu action);
   - the font settings (Pāli and translation: family, size %, line-height %,
     bold, italic);
   - the per-author ink and background colours.

   The reader can change all of these on the page without saving them, so
   the export must read them from the page (`window.SUTTA_DISPLAY` and the
   display-settings state in `display_settings.ts`: `get_settings()` and
   `current_columns()` already hold "this view" settings that were never
   saved).

   The state travels as JSON in the `text` field of the existing
   `POST /sutta_menu_action` request (`assets/js/suttas.js` `runAction()`),
   which reaches `run_sutta_menu_action()` in `SuttaSearchWindow.qml`. No new
   route is needed.

### 4.2 The export window

4. A new window `SuttaExportWindow.qml` must open, built like
   `GlossExportWindow.qml`: an `ApplicationWindow` with a scrolling body and a
   fixed button bar (**Cancel** / **Export...**).
5. **Document formats:** checkboxes, more than one can be checked:
   - HTML
   - Markdown
   - Org-Mode
   - Word (.docx)

   No Anki CSV and no JSON. The help text under them reads: "Each checked
   format is saved as one file in the folder you choose next."
6. **Content:** two radio buttons:
   - **This text only**: one text, rendered as in Solo. That text is the
     opened text (`SUTTA_UID`) when it is one of the shown texts, otherwise
     the first shown text: the column bar can remove the opened text, and the
     page then renders the remaining column, so exporting `SUTTA_UID` would
     export a text that is not on the page.
   - **With the translations shown in the tab**: every column in the tab's
     column list, in its order, in the tab's layout.

   Default: "With the translations shown in the tab" when the tab shows more
   than one column, otherwise "This text only".
   When the tab shows only one text (fewer than two shown texts: Solo, or a
   single column), the second option must be **disabled**, with a short note: "The tab shows only
   this text. Use the column bar to add translations."
7. The window must show the layout being used, read-only, e.g.
   "Layout: Columns (from the tab's display settings)". There is no layout
   choice in this window.
8. There is **no Repeat Pāli option**, and the export ignores the tab's
   Repeat Pāli setting. Each text appears once. The page's column list is the
   already arranged one (`arrange_display_columns()`), which repeats the Pāli
   under `alternate` and `atend`, so the export resolves the columns with
   `repeat_pali = Off`; the server's `arrange_repeat_pali()` then collapses
   the repeated Pāli to one column.
9. **Export...** must be disabled while no format is checked.
10. The window's choices are **not saved as app settings**. Each time it
    opens, the formats start unchecked and the content radio takes its
    default (FR 6).
11. The window must follow
    [window-lifecycle-and-reuse.md](../docs/window-lifecycle-and-reuse.md):
    read §0 to choose its lifecycle family and complete the §7 checklist.

### 4.3 Writing the files

12. After **Export...**, the user picks **one folder** for all the checked
    formats, through the same folder picker and `save_bytes_to_folder()` path
    as the Gloss export (desktop paths and Android `content://` URIs; see
    [android-file-saving-saf.md](../docs/android-file-saving-saf.md)).
13. File names are built from the uid of the text chosen in FR 6 (normally the
    opened text), with `/` replaced by `_`,
    plus `_with-translations` when that option was chosen. For example:
    `mn10_pli_ms.html`, `mn10_pli_ms_with-translations.docx`,
    `.md`, `.org`.
14. If any of the files already exist, the user is asked **once** to confirm
    overwriting them all, as in the Gloss export.
15. When the export is done, **one message** lists the files that were
    written, or the error for any that failed. A failure in one format must
    not stop the others.
15a. **The export runs in the background.** The largest texts hold 1.1–1.7 MB
    of `content_json` (`pli-tv-bu-vb-pj1.tik/en/opentipitaka` and its
    `/pli/cst` twin, the CST `.att` / `.nrf` texts), and building the export on
    the GUI thread would freeze the window for seconds, longest on Android.
    One call builds the export document **once** and writes every checked
    format from it on a worker thread, then reports with a completion signal
    (as the Anki CSV export does). The Export... button is disabled while it
    runs, and the window shows "Exporting…".
15b. The export holds the screen awake with its own holder,
    `AssetManager.set_keep_screen_on("sutta_page_export", true)`, released in
    the completion handler on success and on failure, never in `onClosed`
    ([keep-screen-awake.md](../docs/keep-screen-awake.md)).

### 4.4 Document content: all formats

16. **Header block** at the top of each document:
    - the title of the text chosen in FR 6 (normally the opened text);
    - its reference (e.g. "MN 10") and uid;
    - the author or translator of each exported text;
    - the source and licence line, from the text's `license`, `copyright` and
      `source_info` columns, each only where present. Most texts have none
      (only 16,604 of 45,097 rows have `license`; `mn10/pli/ms`,
      `mn10/en/sujato` and `mn1/pli/cst` have none), and then the line is
      left out.
17. **Show references on:** each segment's reference number (e.g. `1.11.0`)
    appears before its text, as on the page. **Off:** no numbers.
18. **Romanize:** a `/pli/siam` text that is romanized in the tab is exported
    in Roman letters, through the same server-side romanization the page
    uses.
19. **Verse lines:** line breaks and indent levels in verse segments
    (`span.ssp-line.ssp-indent-N` from `render_verse_lines()`) are kept in
    every format:
    - **HTML:** one block per line, indented by a left margin per level.
    - **Word:** `<w:br/>` line breaks, with a left indent per level.
    - **Markdown:** a hard line break (a trailing `\`) after each line, and
      the indent written as non-breaking spaces (U+00A0). Never plain leading
      spaces: four or more make the line a code block.
    - **Org-Mode:** the verse inside `#+begin_verse` … `#+end_verse`, which
      keeps line breaks and leading spaces. A plain Org paragraph drops both.
19a. **Escaping in the text formats:** text that Markdown or Org would read as
    markup must be escaped: in Markdown the characters `\ * _ [ ] #` and
    backticks, and a line-start `-`, `+` or `N.`; in Org, a line starting with
    `*` or `#+`, and `[fn:`-like text. HTML escapes `& < >` as usual.
20. **Footnotes:** translator notes, SuttaCentral comments **and variant
    readings** (including the CST ⧫ notes) are all exported as numbered
    footnotes:
    - **Word:** real Word footnotes (`word/footnotes.xml`).
    - **Markdown:** `[^n]` markers with `[^n]: …` definitions.
    - **Org-Mode:** `[fn:n]` markers with an `* Footnotes` section.
    - **HTML:** superscript links to a numbered notes list at the end of each
      text, with back-links.

    Each text numbers its own notes, and in Markdown, Org and HTML the labels
    carry a per-text prefix so they stay unique, as the multi-column view does
    (`fn-<uid sanitised>-<n>`). A variant footnote reads like
    "Variant: <reading>", so it can be told apart from a translator's note.

    Variants are collected **whatever `show_all_variant_readings` says**: when
    that setting is off, the renderer still emits them, as
    `<span class='variant hide'>(…)</span>` inside `span.variant-wrap`
    (`bilara_text_to_segments()` in `helpers.rs`), and the export reads them
    from there or from the variants JSON directly. A variant has no word
    position: its marker goes at the end of its segment. The ⧫ mark itself is
    not exported.
20a. **Sutta glosses** (`sutta_glosses`, `span.gloss-wrap` + `div.gloss`) are
    left out of the export. The table has no rows today.
21. Headings, paragraphs, bold and italic in the source text are kept. Other
    markup is dropped and its text kept.

### 4.5 Layouts per format

22. **Solo, or "This text only":** the text chosen in FR 6 as one continuous
    document in every format.
23. **Lines layout, with translations:**
    - **HTML, Markdown, Org-Mode, Word:** per segment, the Pāli segment
      followed by each translation's segment, in column order. The texts are
      told apart by style: a different font size or colour in HTML and Word
      (FR 26–27), and a fixed marker in Markdown and Org (e.g. the
      translation line in italics). A blank line separates one segment group
      from the next.
24. **Columns layout, with translations:**
    - **Word:** a table with **one row per segment**, so the sentences line up,
      and one cell per text in column order. A header row names each column
      ("Pāli", the author). The table is borderless, styled like the Gloss
      vocabulary table.
    - **HTML, Markdown, Org-Mode:** whole texts one after another, each under
      a heading with its label ("Pāli", "English — Sujato", …), in column
      order.
25. **Columns that cannot be aligned** (the block fallback: a text without
    segments, or texts from different families such as CST and SuttaCentral;
    see `columns_can_align()`):
    - **Word:** a single table row with each whole text in its own cell.
    - **HTML, Markdown, Org-Mode:** whole texts under headings, as in FR 24.

    In Lines mode the server already leaves out the columns that cannot align
    (the Lines-mode drop). The export uses the same server-resolved column
    list, so it matches the page.

### 4.6 Display settings in HTML and Word

26. **Fonts (HTML and Word only):** the Pāli and translation font settings
    (family serif/sans, size %, line-height %, bold, italic) apply to the
    Pāli and translation text, with the same reading-mode rule as the page: a
    one-language document uses the "read alone" sizes, a two-language document
    the per-language sizes (see
    [sutta-display-settings-and-multi-column-view.md](../docs/sutta-display-settings-and-multi-column-view.md)
    §1 "Text size: two reading modes"). In Word, "serif" maps to the embedded
    Crimson Pro, and "sans" to **Source Sans 3**, the reader's sans font for
    Pāli (`"Source Sans 3 SSP"` in `_suttacentral.sass`). Source Sans 3 is
    embedded the same way as Crimson Pro, from
    `assets/fonts/source-sans-3/` (Regular, Bold, It, BoldIt).

    The default Pāli font is sans (`display_settings.ts`), so nearly every
    export with Pāli embeds Source Sans 3 (about 300 KB per style, against
    about 135 KB for Crimson Pro). To keep files small, a font **style** is
    embedded only when the document uses it: regular always, bold / italic /
    bold italic only when a text or setting needs them.

    **Thai script:** `/th/royal`, `/th/mcu`, `/th/mbu` and a `/pli/siam` text
    that is not romanized are in Thai script, which neither Crimson Pro nor
    Source Sans 3 covers. In Word their runs set **Sarabun** as the
    complex-script font (`w:rFonts w:cs="Sarabun"` with `w:cs` sizes), and
    Sarabun (`assets/fonts/sarabun/`) is embedded only when a Thai-script text
    is exported. In HTML the font stacks add `"Sarabun"` as a fallback.
27. **Colours (HTML and Word only):** each text's ink and background colours
    come from the author-keyed maps (`author_ink_colors`,
    `author_bg_colors`, key `"pali"` for the Pāli). In Word, the background
    becomes the shading of that text's cells or paragraphs. Markdown and Org
    have no colours.

    The colours are exported **only when the app theme is light**. The
    palette offers light ink colours and dark backgrounds for the dark theme
    (`display_settings.ts`), and an export is a white page, so dark-theme
    colours would give light text on white. With the dark theme, both maps
    are left out and the texts use the document's default colours. The
    window says so in one line when it applies: "Colours are left out: they
    are set for the dark theme."
28. **Style:** HTML and Word use the **same clean, self-contained style as
    the Gloss exports**: in Word, the `docx_export.rs` package (styles,
    embedded fonts, margins); in HTML, the same plain document structure as
    `gloss_export_document()`. That function writes a bare `<head>` with no
    CSS, so the page export adds a **small `<style>` block of its own** in the
    `<head>`, for the font settings, the author colours, the verse indents, the
    footnotes list and the Lines / column headings. Fonts are **named, not
    embedded**: `"Crimson Pro SSP", "Crimson Pro", serif` and
    `"Source Sans 3 SSP", "Source Sans 3", sans-serif` (embedding them as
    base64 would add 1–1.5 MB to every file). The reader's own CSS is **not**
    embedded. The HTML file must open correctly on its own, with no network
    access.

## 5. Non-Goals (Out of Scope)

- Anki CSV and JSON exports of the page.
- PDF, ODT or plain-text output (LibreOffice opens .docx).
- Exporting dictionary entries, DPD pages, library book chapters or the
  Timeline.
- A layout choice in the export window. The export always uses the tab's
  layout.
- Repeat Pāli in the export.
- The reader's own CSS look in the HTML export.
- Saving the window's choices as app settings.
- Sutta glosses (`sutta_glosses`).
- Embedding fonts in the HTML export.
- Author colours set for the dark theme.
- A `simsapa` CLI command or a localhost API route for this export.
- Exporting a text selection only, or several tabs at once.
- Changing the page or the saved display settings in any way.

## 6. Design Considerations

- The window copies the layout and wording of `GlossExportWindow.qml`:
  section titles ("Document formats", "Content"), help text under each,
  Cancel / Export... in a fixed button bar, and the same mobile-friendly
  scrolling body.
- The read-only layout line (FR 7) tells the user why the export looks the
  way it does, and where to change it (the cogwheel display settings).
- Any confirm or error `Dialog` follows the project's dialog rules: width
  clamped to the overlay, `wrapMode: Text.WordWrap`, a `DialogHeader`
  ([qml-dialog-sizing.md](../docs/qml-dialog-sizing.md)).
- Text inputs: none are planned. If one is added, apply
  [android-soft-keyboard.md](../docs/android-soft-keyboard.md).

## 7. Technical Considerations

- **Build from segment data, not from the page's HTML.** The exports should be
  generated in Rust from the same data the renderer uses: the resolved
  `SuttaDisplayOptions`, the server-resolved column list
  (`display_columns_json`), and per column `sutta_to_segments_json()` with its
  variants and comments. Suggested home: a new `backend/src/sutta_export.rs`,
  with format writers beside `text_export.rs` and `docx_export.rs`, and the
  shared structs in `export_types.rs`. Unit-test the writers against fixed
  input, as the Gloss writers are (`backend/tests/test_gloss_export_contract.rs`
  is the model).
- **The Bilara template is not self-contained per segment** (a block tag opens
  in one segment and closes in a later one). The writers must walk the
  template and segments as a stream and not cut the document into
  per-segment blocks before parsing it (display doc §3, §7).
- **Never pass `content_json` through `serde_json::Value` or sort it**: its
  key order is the order of the text.
- **Alignment rules:** use `columns_can_align()` and the text-family rules
  (display doc §9). Never align columns by key across families.
- **Texts without segments** (non-segmented HTML translations, bundle texts
  such as `/pli/siam`) need an HTML → Markdown / Org / OOXML conversion.
  `markdown_convert.rs` goes Markdown → Org/OOXML only, so a small HTML walker
  is needed. It must keep headings, paragraphs, bold/italic, line breaks and
  footnotes (FR 20–21).
- **The AI footer and licence** of `/en/opentipitaka` texts (display doc §9,
  "The AI footer") must appear once in the export, as on the page.
- **Word footnotes** need more than the `word/footnotes.xml` part:
  - the part must start with the two special entries Word expects, a
    `w:type="separator"` and a `w:type="continuationSeparator"` footnote
    (ids `-1` and `0`), and the real notes count from `1`;
  - `word/settings.xml` gets a `<w:footnotePr>` naming those two ids;
  - a relationship in `word/_rels/document.xml.rels` and an `Override` for
    `/word/footnotes.xml` in `[Content_Types].xml`;
  - the `FootnoteText` and `FootnoteReference` styles in `styles.xml`.

  `build_docx_package()` (`docx_export.rs`) writes a fixed `SETTINGS_XML`,
  `CONTENT_TYPES_XML` and a fixed font list today. These become **optional
  inputs** (a footnotes part, the font families to embed), so that the Gloss
  and Prompts packages stay exactly as they are. A test pins that: the
  Gloss .docx has no footnotes part and no Source Sans 3 or Sarabun font.
  `docx_export.rs` already has 33 tests to keep green.
- **Background export (FR 15a):** follow the Anki CSV export's pattern: a
  `SuttaBridge` function starts a `std::thread`, builds the export document
  once, writes each format with `save_bytes_to_folder()`, and reports back
  through `crate::queue_or_log(&qt_thread, "sutta_page_export", …)` with a
  signal carrying a result JSON (`{saved: [...], failed: [{name, error}]}`).
  Never `qt_thread.queue(…).unwrap()`. The reader window (a pooled
  `SuttaSearchWindow`) can be closed during the export, so add a row for it
  to §5b of [window-lifecycle-and-reuse.md](../docs/window-lifecycle-and-reuse.md),
  and guard the result handler with an "initiated here" boolean, because the
  signal is on the shared bridge.
- **Parse each text's HTML once:** the segments and the standard bodies are
  HTML fragments, and the document model is built by walking them with
  `scraper`/`html5ever` (already dependencies). Parse each text once, not once
  per format.
- **Embedded Source Sans 3 in Word:** add the four `source-sans-3` TTFs to
  the embedded font parts (`include_bytes!`, obfuscated `.odttf`,
  `fontTable.xml` entries), as Crimson Pro is done in `docx_export.rs`. The
  Gloss and Prompts .docx exports must not change.
- **Bridge:** new `SuttaBridge` functions (e.g.
  `sutta_page_export(request_json) -> bytes or text per format`) each need a
  matching function in the qmllint stub
  `bridges/assets/qml/com/profoundlabs/simsapa/SuttaBridge.qml`.
- **New QML file:** add `"assets/qml/SuttaExportWindow.qml"` to `qml_files` in
  `bridges/build.rs`, exactly in that form ([cxx-qt-fork.md](../docs/cxx-qt-fork.md) §5).
- **QML logging:** `Logger { id: logger }`, never `console`.
- **No `println!`/`eprintln!`** in `backend/`.
- **Page → QML message:** the existing action messages reach
  `SuttaSearchWindow.qml`'s action `switch`. The `export-page` message carries
  the display-state payload in its `text` field (FR 3). The page's column list
  can differ from the saved defaults once the reader uses the column bar, so
  the export must not resolve the columns from the settings.
- **Reuse:** `resolve_sutta_display_options()` with explicit overrides (layout,
  columns, `repeat_pali = Off`, show references, romanize),
  `resolve_column_suttas()`, `columns_can_align()`, `sutta_to_segments_json()`
  (footnotes come back as structured `Footnote` values), `ot_footer_html()`,
  `check_file_exists_in_folder()`, `save_bytes_to_folder()`, and GlossTab's
  `run_export()` / `show_export_result()` flow. `GlossExportWindow` is declared
  inline in `GlossTab.qml`, and `SuttaExportWindow` can be declared inline in
  `SuttaSearchWindow.qml` the same way.
- **Docs:** add a section to
  [sutta-display-settings-and-multi-column-view.md](../docs/sutta-display-settings-and-multi-column-view.md),
  or a new `docs/sutta-page-export.md` listed in `CLAUDE.md` and
  `docs/README.md`, and update `PROJECT_MAP.md`.

## 8. Success Metrics

1. With Pāli + Sujato in Columns mode, the .docx opens in LibreOffice and Word
   without repair prompts, and shows one table row per segment, the Pāli and
   English side by side, sentence by sentence.
2. With the same tab in Lines mode, the Markdown export alternates Pāli and
   English segment by segment, and renders correctly in a common Markdown
   viewer, footnotes included.
3. With "This text only", every format holds only one text (FR 6), even when
   translations are shown in the tab.
4. Footnote counts in each export equal the notes, comments and variants of
   the exported texts. Every marker resolves to its definition.
5. A romanized `/pli/siam` page exports in Roman letters. With Show
   references on, the segment numbers appear.
6. The HTML export opens offline and matches the Gloss HTML export's style.
7. The export works on Android with a SAF folder.
8. Unit tests cover each writer for Solo, Lines, Columns and the block
   fallback, with fixed input.
9. Exporting `pli-tv-bu-vb-pj1.tik/en/opentipitaka` beside its `/pli/cst`
   twin, in all four formats, keeps the window responsive (the work runs in
   the background), and the time it takes is recorded in the commit.
10. The Gloss and Prompts .docx exports are unchanged (the existing tests,
    plus the no-footnotes / no-extra-fonts test).
11. With the Repeat Pāli setting on `alternate`, the export has the Pāli once.

## 9. Open Questions

1. **Three or more texts in Columns mode (.docx):** this PRD assumes one cell
   per text (Pāli + two translations = three cells). Should it cap the table at
   two cells and put further translations below it under headings instead?
2. **Markdown/Org marker for Lines mode (FR 23):** italics for the
   translation line, or a label prefix such as `**Sujato:**`?
3. **Saving the choices:** the Gloss export remembers its formats. The answers
   to the clarifying questions left this out (FR 10). Confirm that the
   window should start empty each time.
