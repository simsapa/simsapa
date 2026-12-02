//! Export of the sutta reader page ("Export page as..."): the request the page
//! sends, and the format-neutral document that the HTML, Markdown, Org-Mode
//! and Word writers turn into files.
//!
//! The document is built from the data the renderer uses, never from the
//! page's HTML: the tab's columns are resolved by the server as for a render
//! (`resolve_sutta_display_options()`, with Repeat Pāli off), and each text is
//! taken from `sutta_to_segments_json()` or its standard rendering. Each
//! text's HTML is parsed once, and the writers share the result.
//!
//! The Bilara template is not self-contained per segment (a block opens in one
//! segment's template entry and closes in a later one), so the aligned layouts
//! never cut the document into per-segment blocks: the opened text's template
//! is parsed once as a whole, with a placeholder element for each segment, and
//! the block each segment belongs to is read from that parse.
//!
//! See docs/sutta-page-export.md.

use std::collections::HashMap;
use std::sync::OnceLock;

use anyhow::{anyhow, Context, Result};
use indexmap::IndexMap;
use scraper::{ElementRef, Html, Node};
use serde::{Deserialize, Serialize};

use crate::app_data::AppData;
use crate::app_settings::{RepeatPali, SuttaDisplayDefaults, SuttaFontFamilyKind, SuttaFontGroup, SuttaLayout};
use crate::db::appdata_models::Sutta;
use crate::footnotes::{footnote_id_prefix, Footnote};
use crate::opentipitaka::{is_ot_english_uid, ot_footer_html};
use crate::sutta_display::{columns_can_align, SuttaDisplayOverrides};
use crate::thai_pali::is_thai_script_pali_uid;
use crate::thai_pali_lookup::thai_pali_text_to_roman;

// --- The request ----------------------------------------------------------

/// What the export window sends: the page's display state at the moment the
/// menu item was chosen (which can differ from the saved defaults), and the
/// window's choices.
#[derive(Debug, Clone, Deserialize)]
pub struct SuttaExportRequest {
    /// `SUTTA_UID`: the text the page was opened with.
    pub opened_uid: String,
    /// The texts on the page, in display order: the opened text in Solo,
    /// otherwise the column bar's list.
    #[serde(default)]
    pub shown_uids: Vec<String>,
    #[serde(default)]
    pub layout: SuttaLayout,
    #[serde(default)]
    pub show_references: bool,
    /// Whether the page shows a Siam Rath Pāli text romanized: the setting,
    /// or the one-off menu action.
    #[serde(default)]
    pub romanize_thai_pali: bool,
    #[serde(default = "default_pali_font")]
    pub pali_font: SuttaFontGroup,
    #[serde(default)]
    pub translation_font: SuttaFontGroup,
    #[serde(default)]
    pub author_ink_colors: IndexMap<String, String>,
    #[serde(default)]
    pub author_bg_colors: IndexMap<String, String>,
    /// The window's Content choice: the translations shown in the tab, or
    /// this text only.
    #[serde(default)]
    pub with_translations: bool,
    /// Whether the app theme is light. The colours are exported only then:
    /// the dark-theme palette would give light text on a white page.
    #[serde(default)]
    pub light_theme: bool,
    /// The formats to write (`html`, `md`, `org`, `docx`). Read by the
    /// bridge, not by the document builder.
    #[serde(default)]
    pub formats: Vec<String>,
    /// Echoed in the result, so that the window that started this export
    /// takes its result and no other: the result signal is on the shared
    /// bridge, and two reader windows can export at once.
    #[serde(default)]
    pub export_id: String,
}

/// The `export_id` of a request that may not parse as a whole, so that a
/// failure is still reported to the window that started the export.
pub fn sutta_export_request_id(request_json: &str) -> String {
    #[derive(Deserialize)]
    struct IdOnly {
        #[serde(default)]
        export_id: String,
    }
    serde_json::from_str::<IdOnly>(request_json).map(|r| r.export_id).unwrap_or_default()
}

fn default_pali_font() -> SuttaFontGroup {
    SuttaDisplayDefaults::default().pali_font
}

// --- The document model ---------------------------------------------------

/// A piece of a block's text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Inline {
    Text { text: String, bold: bool, italic: bool },
    /// A new line starts here, at this indent level: the lines of a verse, or
    /// a `<br>`. A marker at the start of a block gives the first line's
    /// indent.
    Line { indent: u32 },
    /// A footnote reference: the note's number in its text's `notes`.
    NoteRef(u32),
    /// A segment's reference number (`1.11.0`), when Show references is on.
    Reference(String),
}

impl Inline {
    pub fn text(text: &str) -> Self {
        Inline::Text { text: text.to_string(), bold: false, italic: false }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BlockKind {
    Paragraph,
    /// `h1`..`h6`.
    Heading(u8),
    ListItem,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    /// Inside a `blockquote` (the gāthā of the SuttaCentral templates).
    pub quote: bool,
    pub inlines: Vec<Inline>,
}

/// One line of a block, split at its `Inline::Line` markers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BlockLine<'a> {
    pub indent: u32,
    pub inlines: &'a [Inline],
}

impl Block {
    /// The block's lines. A block without line markers is one line.
    pub fn lines(&self) -> Vec<BlockLine<'_>> {
        split_lines(&self.inlines)
    }

    /// Whether the block is verse: more than one line, or an indented line.
    pub fn is_verse(&self) -> bool {
        inlines_are_verse(&self.inlines)
    }
}

/// Splits inlines at their `Inline::Line` markers.
pub fn split_lines(inlines: &[Inline]) -> Vec<BlockLine<'_>> {
    let mut lines = Vec::new();
    let mut indent = 0;
    let mut start = 0;
    for (i, inline) in inlines.iter().enumerate() {
        if let Inline::Line { indent: next } = inline {
            if i > start {
                lines.push(BlockLine { indent, inlines: &inlines[start..i] });
            }
            indent = *next;
            start = i + 1;
        }
    }
    if start < inlines.len() {
        lines.push(BlockLine { indent, inlines: &inlines[start..] });
    }
    lines
}

/// Whether these inlines make more than one line, or an indented one.
pub fn inlines_are_verse(inlines: &[Inline]) -> bool {
    let lines = split_lines(inlines);
    lines.len() > 1 || lines.iter().any(|l| l.indent > 0)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NoteKind {
    /// A translator's note or a SuttaCentral comment.
    Note,
    /// A note marked as the editor's (`ssp-fn-editor`).
    EditorNote,
    /// A variant reading (including the CST ⧫ notes): "Variant: …".
    Variant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportNote {
    /// 1, 2, 3… in reading order, per text.
    pub number: u32,
    pub kind: NoteKind,
    pub inlines: Vec<Inline>,
}

/// How one text is set in HTML and Word. Follows the page: a text read alone
/// takes the reading font at the "read alone" size, and only texts read
/// beside another take the font group's family, line height, weight, style
/// and the author colours. See
/// docs/sutta-display-settings-and-multi-column-view.md §1 "Text size".
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TextStyle {
    pub family: SuttaFontFamilyKind,
    /// Percent of the document's body size.
    pub size_percent: usize,
    pub line_height_percent: usize,
    pub bold: bool,
    pub italic: bool,
    /// `#rrggbb`-style colour from the author maps; light theme only.
    pub ink: Option<String>,
    pub bg: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExportText {
    pub uid: String,
    /// The column heading: "Pāli", "Pāli (CST)", "English — Sujato".
    pub label: String,
    pub language: String,
    pub is_pali: bool,
    /// The colour-map key: the author uid, `pali` for a Pāli text.
    pub author_key: String,
    /// "© … · Licence: … · Source: …", from the record's columns; `None` when
    /// it has none of them.
    pub licence_line: Option<String>,
    /// The per-text part of the footnote labels (`fn-<prefix>-<n>`), so they
    /// stay unique when several texts are in one document.
    pub note_prefix: String,
    pub notes: Vec<ExportNote>,
    /// Thai script (a Thai translation, or a Siam Rath Pāli text that is not
    /// romanized), which the reading fonts do not cover.
    pub thai_script: bool,
    /// The text's introduction, shown above the aligned rows. Empty in the
    /// single and unaligned bodies, where it is part of the text's blocks.
    pub introduction: Vec<Block>,
    pub style: TextStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlignedLayout {
    /// Per segment, each text's segment in column order.
    Lines,
    /// Side by side: a table row per segment in Word, whole texts under
    /// headings in the text formats.
    Columns,
}

/// One segment of the aligned layouts, with each text's part of it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AlignedSegment {
    pub key: String,
    /// The short reference (`1.11.0`) when Show references is on.
    pub reference: Option<String>,
    /// The block the segment is in, in the opened text's template.
    pub kind: BlockKind,
    pub quote: bool,
    /// The segment starts a new block (a paragraph, heading, …).
    pub starts_block: bool,
    /// The template marks the segment a verse line (`span.verse-line`).
    pub verse_line: bool,
    /// One cell per text, in column order. A text without the segment has an
    /// empty cell.
    pub cells: Vec<Vec<Inline>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExportBody {
    /// One text, read alone: `texts[0]`.
    Single(Vec<Block>),
    /// Texts aligned segment by segment, on the opened text's template.
    Aligned { layout: AlignedLayout, rows: Vec<AlignedSegment> },
    /// Texts that cannot be aligned: each whole text, in column order.
    Unaligned(Vec<Vec<Block>>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SuttaExportDocument {
    /// The title of the chosen text.
    pub title: String,
    /// Its reference, e.g. "MN 10".
    pub reference: String,
    pub uid: String,
    /// The file name without extension: `mn10_pli_ms`,
    /// `mn10_pli_ms_with-translations`.
    pub file_stem: String,
    /// The exported texts, in column order.
    pub texts: Vec<ExportText>,
    pub body: ExportBody,
    /// Shown once at the end: the OpenTipitaka AI notice and licence, when an
    /// aligned body uses a template that lacks them.
    pub footer: Vec<Block>,
    /// Colours were set for the texts but left out, for the dark theme.
    pub colours_left_out: bool,
}

impl SuttaExportDocument {
    /// Whether two or more texts are read together (the per-language sizes).
    pub fn is_multi_text(&self) -> bool {
        !matches!(self.body, ExportBody::Single(_))
    }

    pub fn has_thai_script(&self) -> bool {
        self.texts.iter().any(|t| t.thai_script)
    }
}

/// The whole of one text of an aligned body, as blocks: consecutive segments
/// of one template block make one block. Used where the format shows the
/// texts one after another (Columns in HTML, Markdown and Org).
pub fn aligned_text_blocks(rows: &[AlignedSegment], column: usize) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut open = false;
    for row in rows {
        let cell = match row.cells.get(column) {
            Some(cell) if !cell.is_empty() => cell,
            _ => continue,
        };
        let same_block = open
            && !row.starts_block
            && blocks.last().map(|b| b.kind == row.kind && b.quote == row.quote).unwrap_or(false);
        if !same_block {
            blocks.push(Block { kind: row.kind, quote: row.quote, inlines: Vec::new() });
            open = true;
        }
        let block = blocks.last_mut().expect("a block was pushed");
        if !block.inlines.is_empty() {
            if row.verse_line {
                block.inlines.push(Inline::Line { indent: 0 });
            } else if !matches!(cell.first(), Some(Inline::Line { .. })) {
                block.inlines.push(Inline::text(" "));
            }
        }
        if let Some(reference) = &row.reference {
            block.inlines.push(Inline::Reference(reference.clone()));
        }
        block.inlines.extend(cell.iter().cloned());
    }
    blocks
}

// --- Building the document -------------------------------------------------

/// The texts on the page: the opened text when the page sent none.
fn shown_uids(req: &SuttaExportRequest) -> Vec<String> {
    if req.shown_uids.is_empty() {
        vec![req.opened_uid.clone()]
    } else {
        req.shown_uids.clone()
    }
}

/// The text the export is named after and headed by, and whether its
/// translations go with it. The text is the opened one, unless the column bar
/// took it off the page: then the page shows the first remaining column.
fn export_scope(req: &SuttaExportRequest) -> (String, bool) {
    let shown = shown_uids(req);
    let chosen = if shown.iter().any(|u| u == &req.opened_uid) {
        req.opened_uid.clone()
    } else {
        shown[0].clone()
    };
    let with_translations = req.with_translations && shown.len() >= 2 && req.layout != SuttaLayout::Solo;
    (chosen, with_translations)
}

/// The file name without extension: `mn10_pli_ms`,
/// `mn10_pli_ms_with-translations`.
pub fn sutta_export_file_stem(req: &SuttaExportRequest) -> String {
    let (chosen, with_translations) = export_scope(req);
    let mut stem = chosen.replace('/', "_");
    if with_translations {
        stem.push_str("_with-translations");
    }
    stem
}

/// Builds the export document for a request: resolves the chosen text and the
/// tab's columns, and parses each text once.
pub fn build_sutta_export(app_data: &AppData, req: &SuttaExportRequest) -> Result<SuttaExportDocument> {
    let opened = app_data
        .dbm
        .appdata
        .get_sutta(&req.opened_uid)
        .ok_or_else(|| anyhow!("Unknown sutta uid: {}", req.opened_uid))?;

    let shown = shown_uids(req);
    let (chosen_uid, with_translations) = export_scope(req);
    let chosen = if chosen_uid == opened.uid {
        opened.clone()
    } else {
        app_data
            .dbm
            .appdata
            .get_sutta(&chosen_uid)
            .ok_or_else(|| anyhow!("Unknown sutta uid: {}", chosen_uid))?
    };

    let mut texts_suttas: Vec<Sutta> = Vec::new();
    let mut footer: Vec<Block> = Vec::new();
    let mut texts_notes: Vec<Vec<ExportNote>> = Vec::new();
    let mut texts_intros: Vec<Vec<Block>> = Vec::new();

    let body = if !with_translations {
        let (blocks, notes) = single_text_blocks(app_data, &chosen, req, None)?;
        texts_suttas.push(chosen.clone());
        texts_notes.push(notes);
        texts_intros.push(Vec::new());
        ExportBody::Single(blocks)
    } else {
        // Each text once: the page's list is already arranged, so its
        // repeated Pāli collapses to one column under Repeat Pāli off.
        let overrides = SuttaDisplayOverrides {
            layout: Some(req.layout),
            columns: Some(shown.clone()),
            repeat_pali: Some(RepeatPali::Off),
            show_references: Some(req.show_references),
            romanize_thai_pali: Some(req.romanize_thai_pali),
        };
        let options = app_data.resolve_sutta_display_options(&opened, &overrides);
        let column_suttas = app_data.resolve_column_suttas(&opened, &options)?;

        let all_segmented = column_suttas.iter().all(is_segmented);
        let column_uids: Vec<&str> = column_suttas.iter().map(|s| s.uid.as_str()).collect();

        if column_suttas.len() >= 2 && all_segmented && columns_can_align(&opened.uid, &column_uids) {
            let layout = if req.layout == SuttaLayout::SideBySide {
                AlignedLayout::Columns
            } else {
                AlignedLayout::Lines
            };
            let mut cells_per_column: Vec<HashMap<String, Vec<Inline>>> = Vec::new();
            for col in &column_suttas {
                let prefix = footnote_id_prefix(&col.uid);
                let rendered = app_data
                    .sutta_to_segments_json(col, false, false, &prefix)
                    .with_context(|| format!("Failed to generate segments for column {}", col.uid))?;
                let mut notes = NoteCollector::from_footnotes(&rendered.footnotes);
                cells_per_column.push(segment_cells(&rendered.segments, &mut notes));
                texts_notes.push(notes.notes);
                texts_intros.push(introduction_blocks(col.description.as_deref()));
            }
            let tmpl = opened
                .content_json_tmpl
                .as_deref()
                .ok_or_else(|| anyhow!("Sutta {} has no template for the aligned export", opened.uid))?;
            let rows = aligned_rows(tmpl, &cells_per_column, req.show_references)?;
            if column_uids.iter().any(|u| is_ot_english_uid(u)) {
                footer = html_to_blocks(&ot_footer_html(), &mut NoteCollector::default());
            }
            texts_suttas = column_suttas;
            ExportBody::Aligned { layout, rows }
        } else if column_suttas.len() >= 2 {
            let mut bodies = Vec::new();
            for (n, col) in column_suttas.iter().enumerate() {
                let (blocks, notes) = single_text_blocks(app_data, col, req, Some(n))?;
                bodies.push(blocks);
                texts_notes.push(notes);
                texts_intros.push(Vec::new());
            }
            texts_suttas = column_suttas;
            ExportBody::Unaligned(bodies)
        } else {
            // One column left (the Lines-mode drop): read alone.
            let only = column_suttas.into_iter().next().unwrap_or_else(|| chosen.clone());
            let (blocks, notes) = single_text_blocks(app_data, &only, req, None)?;
            texts_suttas.push(only);
            texts_notes.push(notes);
            texts_intros.push(Vec::new());
            ExportBody::Single(blocks)
        }
    };

    let read_alone = matches!(body, ExportBody::Single(_));
    let mut colours_left_out = false;
    let texts: Vec<ExportText> = texts_suttas
        .iter()
        .zip(texts_notes)
        .zip(texts_intros)
        .map(|((s, notes), introduction)| {
            let author_key = author_key(s);
            let has_colour = req.author_ink_colors.contains_key(&author_key)
                || req.author_bg_colors.contains_key(&author_key);
            if !read_alone && !req.light_theme && has_colour {
                colours_left_out = true;
            }
            ExportText {
                uid: s.uid.clone(),
                label: text_label(s),
                language: s.language.clone(),
                is_pali: s.language == "pli",
                licence_line: licence_line(s),
                note_prefix: footnote_id_prefix(&s.uid),
                notes,
                thai_script: s.language == "th" || (is_thai_script_pali_uid(&s.uid) && !req.romanize_thai_pali),
                introduction,
                style: text_style(s.language == "pli", &author_key, req, read_alone),
                author_key,
            }
        })
        .collect();

    let title_text = chosen.title.clone().unwrap_or_default();
    let title = if req.romanize_thai_pali && is_thai_script_pali_uid(&chosen.uid) {
        thai_pali_text_to_roman(&title_text)
    } else {
        title_text
    };

    let file_stem = sutta_export_file_stem(req);

    Ok(SuttaExportDocument {
        title,
        reference: chosen.sutta_ref.clone(),
        uid: chosen.uid.clone(),
        file_stem,
        texts,
        body,
        footer,
        colours_left_out,
    })
}

fn is_segmented(s: &Sutta) -> bool {
    s.content_json.as_deref().map(|c| !c.is_empty()).unwrap_or(false)
}

/// One text's standard rendering, as the page shows a text read alone or in a
/// block column, made into blocks. The footnote definitions the rendering
/// lists after the text become the text's notes.
fn single_text_blocks(
    app_data: &AppData,
    sutta: &Sutta,
    req: &SuttaExportRequest,
    column: Option<usize>,
) -> Result<(Vec<Block>, Vec<ExportNote>)> {
    let html = app_data.render_sutta_standard_body(sutta, req.show_references, req.romanize_thai_pali, column)?;
    let fragment = Html::parse_fragment(&html);
    let mut notes = NoteCollector::from_definitions(&fragment);
    let mut walker = Walker::new(&mut notes, Mode::Blocks);
    walker.walk_children(fragment.root_element());
    let blocks = walker.finish_blocks();
    Ok((blocks, notes.notes))
}

fn introduction_blocks(description: Option<&str>) -> Vec<Block> {
    match description.map(str::trim).filter(|d| !d.is_empty()) {
        Some(d) => html_to_blocks(d, &mut NoteCollector::default()),
        None => Vec::new(),
    }
}

/// The colour-map key of a text, as `display_columns_json()` gives it.
fn author_key(s: &Sutta) -> String {
    if s.language == "pli" {
        "pali".to_string()
    } else {
        s.source_uid.clone().unwrap_or_else(|| s.language.clone())
    }
}

fn text_style(is_pali: bool, author_key: &str, req: &SuttaExportRequest, read_alone: bool) -> TextStyle {
    let group = if is_pali { &req.pali_font } else { &req.translation_font };
    if read_alone {
        // A text read alone keeps the reading font; Pāli is scaled by 1.25,
        // so that its 80% default gives the body size.
        let size_percent = if is_pali { (group.size_percent * 125 + 50) / 100 } else { group.size_percent };
        return TextStyle {
            family: SuttaFontFamilyKind::Serif,
            size_percent,
            line_height_percent: 150,
            bold: false,
            italic: false,
            ink: None,
            bg: None,
        };
    }
    let colour = |map: &IndexMap<String, String>| {
        if req.light_theme {
            map.get(author_key).filter(|c| !c.trim().is_empty()).cloned()
        } else {
            None
        }
    };
    TextStyle {
        family: group.family_kind,
        size_percent: group.size_percent,
        line_height_percent: group.line_height_percent,
        bold: group.bold,
        italic: group.italic,
        ink: colour(&req.author_ink_colors),
        bg: colour(&req.author_bg_colors),
    }
}

/// "Pāli", "Pāli (CST)" for another edition, "English — Sujato".
pub fn text_label(s: &Sutta) -> String {
    let source = s.source_uid.as_deref().unwrap_or("");
    if s.language == "pli" {
        if source.is_empty() || source == "ms" {
            "Pāli".to_string()
        } else {
            format!("Pāli ({})", source.to_uppercase())
        }
    } else if source.is_empty() {
        language_name(&s.language)
    } else {
        format!("{} — {}", language_name(&s.language), capitalize_name(source))
    }
}

fn capitalize_name(source_uid: &str) -> String {
    let mut out = String::with_capacity(source_uid.len());
    let mut start = true;
    for c in source_uid.chars() {
        if c == '_' {
            out.push(' ');
            start = true;
        } else if start {
            out.extend(c.to_uppercase());
            start = c == '-';
        } else {
            out.push(c);
            start = c == '-';
        }
    }
    out
}

/// The language's own name from `languages.json`, or the code.
fn language_name(code: &str) -> String {
    #[derive(Deserialize)]
    struct LanguageEntry {
        code: String,
        name: String,
    }
    static NAMES: OnceLock<HashMap<String, String>> = OnceLock::new();
    let names = NAMES.get_or_init(|| {
        serde_json::from_str::<Vec<LanguageEntry>>(crate::app_settings::LANGUAGES_JSON)
            .map(|entries| entries.into_iter().map(|e| (e.code, e.name)).collect())
            .unwrap_or_default()
    });
    match code {
        "pli" => "Pāli".to_string(),
        "en" => "English".to_string(),
        _ => names.get(code).cloned().unwrap_or_else(|| code.to_string()),
    }
}

/// The source and licence line, from whichever of the columns are present.
pub fn licence_line(s: &Sutta) -> Option<String> {
    let present = |v: &Option<String>| v.as_deref().map(str::trim).filter(|v| !v.is_empty()).map(str::to_string);
    let mut parts = Vec::new();
    if let Some(c) = present(&s.copyright) {
        parts.push(format!("© {}", c));
    }
    if let Some(l) = present(&s.license) {
        parts.push(format!("Licence: {}", l));
    }
    if let Some(i) = present(&s.source_info) {
        parts.push(format!("Source: {}", i));
    }
    if parts.is_empty() { None } else { Some(parts.join(" · ")) }
}

// --- Aligned rows ----------------------------------------------------------

/// The element standing for a segment in the parsed template and in a
/// column's parsed segments. Not a known HTML element, so a stray end tag in
/// a segment cannot close it.
const SEGMENT_ELEMENT: &str = "ssp-seg";

fn escape_attr(value: &str) -> String {
    value.replace('&', "&amp;").replace('\'', "&#39;").replace('<', "&lt;")
}

/// Each segment of a column made into inlines, keyed by segment key. The
/// column's segments are parsed as one fragment, in their order, so the notes
/// are numbered in reading order.
fn segment_cells(segments: &IndexMap<String, String>, notes: &mut NoteCollector) -> HashMap<String, Vec<Inline>> {
    let mut html = String::new();
    for (key, segment) in segments {
        html.push_str(&format!("<{0} data-k='{1}'>{2}</{0}>", SEGMENT_ELEMENT, escape_attr(key), segment));
    }
    let fragment = Html::parse_fragment(&html);
    let mut cells = HashMap::new();
    for el in fragment.root_element().descendants().filter_map(ElementRef::wrap) {
        if el.value().name() != SEGMENT_ELEMENT {
            continue;
        }
        let Some(key) = el.value().attr("data-k") else { continue };
        let mut walker = Walker::new(notes, Mode::Inline);
        walker.walk_children(el);
        cells.insert(key.to_string(), walker.finish_inline());
    }
    cells
}

/// A segment's place in the template: the block it is in.
#[derive(Debug, Clone, PartialEq, Eq)]
struct SkeletonSegment {
    key: String,
    kind: BlockKind,
    quote: bool,
    block_id: u32,
    verse_line: bool,
}

/// Parses the template once, with a placeholder per segment, and reads the
/// block of each segment. The template's own text is left out.
fn template_skeleton(tmpl_json: &str) -> Result<Vec<SkeletonSegment>> {
    let tmpl: IndexMap<String, String> =
        serde_json::from_str(tmpl_json).context("Failed to parse the template JSON for the export")?;
    let mut html = String::new();
    for (key, entry) in &tmpl {
        let placeholder = format!("<{0} data-k='{1}'></{0}>", SEGMENT_ELEMENT, escape_attr(key));
        html.push_str(&entry.replace("{}", &placeholder));
    }
    let fragment = Html::parse_fragment(&html);
    let mut notes = NoteCollector::default();
    let mut walker = Walker::new(&mut notes, Mode::Skeleton);
    walker.walk_children(fragment.root_element());
    Ok(walker.skeleton)
}

/// The rows of an aligned body, in template order. A row that every text
/// leaves empty is left out.
fn aligned_rows(
    tmpl_json: &str,
    cells_per_column: &[HashMap<String, Vec<Inline>>],
    show_references: bool,
) -> Result<Vec<AlignedSegment>> {
    let skeleton = template_skeleton(tmpl_json)?;
    let mut rows = Vec::new();
    let mut previous_block: Option<u32> = None;
    let mut block_has_row = false;
    for seg in skeleton {
        if previous_block != Some(seg.block_id) {
            block_has_row = false;
            previous_block = Some(seg.block_id);
        }
        let cells: Vec<Vec<Inline>> = cells_per_column
            .iter()
            .map(|c| c.get(&seg.key).cloned().unwrap_or_default())
            .collect();
        if cells.iter().all(|c| c.is_empty()) {
            continue;
        }
        let reference = if show_references {
            seg.key.split(':').nth(1).map(str::to_string)
        } else {
            None
        };
        rows.push(AlignedSegment {
            key: seg.key,
            reference,
            kind: seg.kind,
            quote: seg.quote,
            starts_block: !block_has_row,
            verse_line: seg.verse_line,
            cells,
        });
        block_has_row = true;
    }
    Ok(rows)
}

// --- Notes -----------------------------------------------------------------

/// The notes of one text: where their text comes from, and the notes in the
/// order their references were met, numbered from 1.
#[derive(Debug, Default)]
struct NoteCollector {
    /// Source note number → (editor's note, HTML).
    sources: HashMap<u32, (bool, String)>,
    notes: Vec<ExportNote>,
}

impl NoteCollector {
    fn from_footnotes(footnotes: &[Footnote]) -> Self {
        let mut sources = HashMap::new();
        for n in footnotes {
            sources.entry(n.number).or_insert_with(|| (n.editor, n.html.clone()));
        }
        NoteCollector { sources, notes: Vec::new() }
    }

    /// From the definitions list the standard rendering puts after the text
    /// (`definitions_html()`): `section.ssp-footnotes li[value]`; and from the
    /// notes list in the stored HTML of Ānandajoti's pages:
    /// `section.notes li[value]`.
    fn from_definitions(fragment: &Html) -> Self {
        let mut sources = HashMap::new();
        for el in fragment.root_element().descendants().filter_map(ElementRef::wrap) {
            if el.value().name() != "li" {
                continue;
            }
            let in_notes_section = || {
                el.ancestors().filter_map(ElementRef::wrap).any(|a| {
                    a.value().name() == "section" && a.value().classes().any(|c| c == "notes")
                })
            };
            if !el.value().classes().any(|c| c == "ssp-fn-def") && !in_notes_section() {
                continue;
            }
            let Some(number) = el.value().attr("value").and_then(|v| v.trim().parse::<u32>().ok()) else {
                continue;
            };
            let editor = el.value().classes().any(|c| c == "ssp-fn-editor");
            sources.entry(number).or_insert_with(|| (editor, el.inner_html()));
        }
        NoteCollector { sources, notes: Vec::new() }
    }

    /// The export number of the note a marker refers to, or `None` when the
    /// text has no such note.
    fn note(&mut self, source_number: u32) -> Option<u32> {
        let (editor, html) = self.sources.get(&source_number)?.clone();
        let inlines = html_to_inlines(&html);
        let number = self.notes.len() as u32 + 1;
        self.notes.push(ExportNote {
            number,
            kind: if editor { NoteKind::EditorNote } else { NoteKind::Note },
            inlines,
        });
        Some(number)
    }

    /// Whether the text has notes defined in a list (read before the walk).
    fn has_sources(&self) -> bool {
        !self.sources.is_empty()
    }

    /// A note given where it is referenced, not in a list.
    fn inline_note(&mut self, inlines: Vec<Inline>) -> u32 {
        let number = self.notes.len() as u32 + 1;
        self.notes.push(ExportNote { number, kind: NoteKind::Note, inlines });
        number
    }

    fn variant(&mut self, reading: Vec<Inline>) -> u32 {
        let number = self.notes.len() as u32 + 1;
        let mut inlines = vec![Inline::text("Variant: ")];
        inlines.extend(reading);
        self.notes.push(ExportNote { number, kind: NoteKind::Variant, inlines });
        number
    }
}

/// HTML (a note, a variant) as one run of inlines.
fn html_to_inlines(html: &str) -> Vec<Inline> {
    let fragment = Html::parse_fragment(html);
    let mut notes = NoteCollector::default();
    let mut walker = Walker::new(&mut notes, Mode::Inline);
    walker.walk_children(fragment.root_element());
    walker.finish_inline()
}

/// HTML as blocks. Footnote markers without a note in `notes` are dropped.
fn html_to_blocks(html: &str, notes: &mut NoteCollector) -> Vec<Block> {
    let fragment = Html::parse_fragment(html);
    let mut walker = Walker::new(notes, Mode::Blocks);
    walker.walk_children(fragment.root_element());
    walker.finish_blocks()
}

// --- The HTML walker -------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// A document: block elements start blocks.
    Blocks,
    /// One run of text (a segment, a note): block elements only separate.
    Inline,
    /// A template with segment placeholders: records each segment's block,
    /// leaves the text out.
    Skeleton,
}

/// Walks parsed HTML into blocks and inlines. Keeps headings, paragraphs,
/// list items, quotes, bold, italic, line breaks, verse lines, references,
/// footnote markers and variant readings; drops other markup and keeps its
/// text. Sutta glosses and the footnote definitions list are left out.
struct Walker<'n> {
    mode: Mode,
    notes: &'n mut NoteCollector,
    blocks: Vec<Block>,
    current: Vec<Inline>,
    kind: BlockKind,
    quote_depth: u32,
    pre_depth: u32,
    header_depth: u32,
    verse_line_depth: u32,
    bold: u32,
    italic: u32,
    block_id: u32,
    skeleton: Vec<SkeletonSegment>,
}

const BLOCK_ELEMENTS: &[&str] = &[
    "address", "article", "aside", "blockquote", "body", "center", "dd", "div", "dl", "dt", "figcaption",
    "figure", "footer", "h1", "h2", "h3", "h4", "h5", "h6", "header", "hr", "html", "li", "main", "nav", "ol",
    "p", "pre", "section", "table", "tbody", "td", "tfoot", "th", "thead", "tr", "ul",
];

const SKIPPED_ELEMENTS: &[&str] = &["head", "img", "script", "style", "svg", "template", "title", "audio", "video"];

impl<'n> Walker<'n> {
    fn new(notes: &'n mut NoteCollector, mode: Mode) -> Self {
        Walker {
            mode,
            notes,
            blocks: Vec::new(),
            current: Vec::new(),
            kind: BlockKind::Paragraph,
            quote_depth: 0,
            pre_depth: 0,
            header_depth: 0,
            verse_line_depth: 0,
            bold: 0,
            italic: 0,
            block_id: 0,
            skeleton: Vec::new(),
        }
    }

    fn walk_children(&mut self, el: ElementRef) {
        for child in el.children() {
            match child.value() {
                Node::Text(t) => {
                    if self.mode != Mode::Skeleton {
                        self.text(t);
                    }
                }
                Node::Element(_) => {
                    if let Some(child_el) = ElementRef::wrap(child) {
                        self.element(child_el);
                    }
                }
                _ => {}
            }
        }
    }

    fn element(&mut self, el: ElementRef) {
        let name = el.value().name();
        let has_class = |c: &str| el.value().classes().any(|x| x == c);

        // The page hides `a.ref` (the source's own anchors, such as "Nya 1"
        // or "Vin.2.49"); the references it shows are `span.reference`.
        // The notes lists are read into the notes before the walk (and a
        // note's back-link is not text of the note).
        if SKIPPED_ELEMENTS.contains(&name)
            || (name == "a" && (has_class("ref") || has_class("footnote-backref")))
            || has_class("ssp-footnotes")
            || (name == "section" && has_class("notes") && self.notes.has_sources())
            || has_class("gloss-wrap")
            || (name == "div" && has_class("gloss"))
        {
            return;
        }

        if name == SEGMENT_ELEMENT {
            if self.mode == Mode::Skeleton
                && let Some(key) = el.value().attr("data-k")
            {
                self.skeleton.push(SkeletonSegment {
                    key: key.to_string(),
                    kind: self.kind,
                    quote: self.quote_depth > 0,
                    block_id: self.block_id,
                    verse_line: self.verse_line_depth > 0,
                });
            }
            self.walk_children(el);
            return;
        }

        if self.mode == Mode::Skeleton {
            self.structure_element(el, name, has_class("verse-line"));
            return;
        }

        // The renderer's `span.footnote-reference`, and the
        // `sup.footnote-reference` of the stored HTML of Ānandajoti's pages.
        if (name == "span" || name == "sup") && has_class("footnote-reference") {
            if let Some(source) = marker_number(el)
                && let Some(number) = self.notes.note(source)
            {
                self.note_ref(number);
            }
            return;
        }
        // A note written where it is referenced, in the stored HTML of a few
        // texts: `span.footnote-anchor` holds the mark (`*`) and the note in
        // `span.footnote`. The mark is not exported.
        if name == "span" && has_class("footnote-anchor") {
            let note = el
                .descendants()
                .filter_map(ElementRef::wrap)
                .find(|d| d.value().name() == "span" && d.value().classes().any(|c| c == "footnote"))
                .map(|n| html_to_inlines(&n.inner_html()))
                .unwrap_or_default();
            if !note.is_empty() {
                let number = self.notes.inline_note(note);
                self.note_ref(number);
            }
            return;
        }
        if name == "span" && has_class("variant-wrap") {
            let reading = el
                .descendants()
                .filter_map(ElementRef::wrap)
                .find(|d| d.value().classes().any(|c| c == "variant"))
                .map(|v| variant_reading(&v.text().collect::<String>()))
                .unwrap_or_default();
            if !reading.is_empty() {
                let number = self.notes.variant(vec![Inline::text(&reading)]);
                self.note_ref(number);
            }
            return;
        }
        if name == "span" && has_class("reference") {
            let reference = collapse_whitespace(&el.text().collect::<String>()).trim().to_string();
            if !reference.is_empty() {
                self.current.push(Inline::Reference(reference));
            }
            return;
        }
        if name == "span" && has_class("ssp-line") {
            let indent = el
                .value()
                .classes()
                .find_map(|c| c.strip_prefix("ssp-indent-").and_then(|n| n.parse::<u32>().ok()))
                .unwrap_or(0);
            self.line(indent);
            self.walk_children(el);
            return;
        }
        if name == "br" {
            self.line(0);
            return;
        }
        match name {
            "b" | "strong" => {
                self.bold += 1;
                self.walk_children(el);
                self.bold -= 1;
                return;
            }
            "i" | "em" | "cite" | "dfn" => {
                self.italic += 1;
                self.walk_children(el);
                self.italic -= 1;
                return;
            }
            _ => {}
        }
        self.structure_element(el, name, has_class("verse-line"));
    }

    /// Block elements, verse lines, and the inline elements whose text is kept.
    fn structure_element(&mut self, el: ElementRef, name: &str, verse_line: bool) {
        if name == "span" && verse_line {
            if self.mode != Mode::Skeleton {
                self.line(0);
            }
            self.verse_line_depth += 1;
            self.walk_children(el);
            self.verse_line_depth -= 1;
            return;
        }
        if !BLOCK_ELEMENTS.contains(&name) {
            self.walk_children(el);
            return;
        }
        if self.mode == Mode::Inline {
            // Inside one run of text, a block only separates words.
            self.space();
            self.walk_children(el);
            self.space();
            return;
        }

        let saved_kind = self.kind;
        self.flush();
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.kind = BlockKind::Heading(name[1..].parse().unwrap_or(1));
            }
            "li" if self.header_depth == 0 => self.kind = BlockKind::ListItem,
            "li" | "p" | "dd" | "dt" | "td" | "th" | "figcaption" if !matches!(self.kind, BlockKind::Heading(_)) => {
                self.kind = BlockKind::Paragraph;
            }
            _ => {}
        }
        let quote = name == "blockquote";
        let pre = name == "pre";
        let header = name == "header";
        if quote {
            self.quote_depth += 1;
        }
        if pre {
            self.pre_depth += 1;
        }
        if header {
            self.header_depth += 1;
        }
        self.walk_children(el);
        self.flush();
        if quote {
            self.quote_depth -= 1;
        }
        if pre {
            self.pre_depth -= 1;
        }
        if header {
            self.header_depth -= 1;
        }
        self.kind = saved_kind;
    }

    fn text(&mut self, raw: &str) {
        if self.pre_depth > 0 {
            for (n, part) in raw.split('\n').enumerate() {
                if n > 0 {
                    self.line(0);
                }
                self.push_text(&collapse_whitespace(part));
            }
            return;
        }
        self.push_text(&collapse_whitespace(raw));
    }

    fn push_text(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        // No space at the start of a block or a line.
        let at_line_start = matches!(self.current.last(), None | Some(Inline::Line { .. }));
        let text = if at_line_start || self.ends_with_space() { text.trim_start() } else { text };
        if text.is_empty() {
            return;
        }
        let bold = self.bold > 0;
        let italic = self.italic > 0;
        if let Some(Inline::Text { text: last, bold: b, italic: i }) = self.current.last_mut()
            && *b == bold
            && *i == italic
        {
            last.push_str(text);
            return;
        }
        self.current.push(Inline::Text { text: text.to_string(), bold, italic });
    }

    fn ends_with_space(&self) -> bool {
        match self.current.last() {
            None | Some(Inline::Line { .. }) => true,
            Some(Inline::Text { text, .. }) => text.ends_with(' '),
            Some(_) => false,
        }
    }

    fn space(&mut self) {
        if !self.ends_with_space() {
            let bold = self.bold > 0;
            let italic = self.italic > 0;
            self.current.push(Inline::Text { text: " ".to_string(), bold, italic });
        }
    }

    /// A note marker sits against the word before it: the renderer puts
    /// whitespace before a segment's variants.
    fn note_ref(&mut self, number: u32) {
        self.trim_end();
        self.current.push(Inline::NoteRef(number));
    }

    /// A new line starts. Two markers with nothing between them are one.
    fn line(&mut self, indent: u32) {
        self.trim_end();
        if let Some(Inline::Line { indent: last }) = self.current.last_mut() {
            *last = indent;
            return;
        }
        self.current.push(Inline::Line { indent });
    }

    fn trim_end(&mut self) {
        while let Some(Inline::Text { text, .. }) = self.current.last_mut() {
            let trimmed_len = text.trim_end().len();
            if trimmed_len == 0 {
                self.current.pop();
            } else {
                text.truncate(trimmed_len);
                break;
            }
        }
    }

    fn take_inlines(&mut self) -> Vec<Inline> {
        self.trim_end();
        while matches!(self.current.last(), Some(Inline::Line { .. })) {
            self.current.pop();
            self.trim_end();
        }
        // A leading marker without indent says nothing.
        if matches!(self.current.first(), Some(Inline::Line { indent: 0 })) {
            self.current.remove(0);
        }
        std::mem::take(&mut self.current)
    }

    fn flush(&mut self) {
        self.block_id += 1;
        let inlines = self.take_inlines();
        let has_content = inlines.iter().any(|i| match i {
            Inline::Text { text, .. } => !text.trim().is_empty(),
            Inline::Line { .. } => false,
            Inline::NoteRef(_) | Inline::Reference(_) => true,
        });
        if has_content {
            self.blocks.push(Block { kind: self.kind, quote: self.quote_depth > 0, inlines });
        }
    }

    fn finish_blocks(mut self) -> Vec<Block> {
        self.flush();
        self.blocks
    }

    fn finish_inline(mut self) -> Vec<Inline> {
        let inlines = self.take_inlines();
        // The text of a run with nothing in it.
        if inlines.iter().all(|i| matches!(i, Inline::Line { .. })) {
            return Vec::new();
        }
        inlines
    }
}

/// The note number of a footnote marker: the end of its `#fn-…-N` link, or
/// its text.
fn marker_number(el: ElementRef) -> Option<u32> {
    el.descendants()
        .filter_map(ElementRef::wrap)
        .find(|d| d.value().name() == "a")
        .and_then(|a| a.value().attr("href"))
        .and_then(|href| href.rsplit('-').next())
        .and_then(|n| n.trim().parse::<u32>().ok())
        .or_else(|| el.text().collect::<String>().trim().parse::<u32>().ok())
}

/// A variant's text without the parentheses the renderer puts around it.
fn variant_reading(text: &str) -> String {
    let text = collapse_whitespace(text);
    let text = text.trim();
    let text = text.strip_prefix('(').unwrap_or(text);
    let text = text.strip_suffix(')').unwrap_or(text);
    text.trim().to_string()
}

/// HTML whitespace: every run of whitespace is one space.
fn collapse_whitespace(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut in_space = false;
    for c in text.chars() {
        // A non-breaking space is text, not layout.
        if c.is_whitespace() && c != '\u{a0}' {
            if !in_space {
                out.push(' ');
                in_space = true;
            }
        } else {
            out.push(c);
            in_space = false;
        }
    }
    out
}

// --- Writing the files -----------------------------------------------------

/// A document format the export window offers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuttaExportFormat {
    Html,
    Markdown,
    OrgMode,
    Docx,
}

impl SuttaExportFormat {
    pub fn parse(name: &str) -> Result<SuttaExportFormat> {
        match name.to_lowercase().as_str() {
            "html" => Ok(SuttaExportFormat::Html),
            "md" | "markdown" => Ok(SuttaExportFormat::Markdown),
            "org" | "orgmode" | "org-mode" => Ok(SuttaExportFormat::OrgMode),
            "docx" | "word" => Ok(SuttaExportFormat::Docx),
            other => Err(anyhow!("Unknown export format: {}", other)),
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            SuttaExportFormat::Html => "html",
            SuttaExportFormat::Markdown => "md",
            SuttaExportFormat::OrgMode => "org",
            SuttaExportFormat::Docx => "docx",
        }
    }

    /// The document in this format, as the bytes of its file.
    pub fn render(self, doc: &SuttaExportDocument) -> Result<Vec<u8>> {
        use crate::sutta_export_docx::sutta_export_docx;
        use crate::sutta_export_text::sutta_export_text;
        use crate::text_export::TextFormat;
        let text = |format| sutta_export_text(doc, format).into_bytes();
        Ok(match self {
            SuttaExportFormat::Html => text(TextFormat::Html),
            SuttaExportFormat::Markdown => text(TextFormat::Markdown),
            SuttaExportFormat::OrgMode => text(TextFormat::OrgMode),
            SuttaExportFormat::Docx => sutta_export_docx(doc)?,
        })
    }
}

/// The request's formats, each once, in the order given. A name that is not a
/// format is returned as its error.
fn requested_formats(req: &SuttaExportRequest) -> Vec<(String, Result<SuttaExportFormat>)> {
    let mut seen: Vec<SuttaExportFormat> = Vec::new();
    let mut out = Vec::new();
    for name in &req.formats {
        match SuttaExportFormat::parse(name) {
            Ok(f) if seen.contains(&f) => {}
            Ok(f) => {
                seen.push(f);
                out.push((name.clone(), Ok(f)));
            }
            Err(e) => out.push((name.clone(), Err(e))),
        }
    }
    out
}

/// The names of the files the request writes, in the order of its formats,
/// for the overwrite check before the export starts. Needs no database.
pub fn sutta_export_file_names(req: &SuttaExportRequest) -> Vec<String> {
    let stem = sutta_export_file_stem(req);
    requested_formats(req)
        .into_iter()
        .filter_map(|(_, f)| f.ok())
        .map(|f| format!("{}.{}", stem, f.extension()))
        .collect()
}

/// A file that could not be written, by its file name (or the format name, if
/// it was not a format), with the reason.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct SuttaExportFailure {
    pub name: String,
    pub error: String,
}

/// What an export wrote: the file names saved, and those that failed.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct SuttaExportResult {
    /// The request's `export_id`.
    pub export_id: String,
    pub saved: Vec<String>,
    pub failed: Vec<SuttaExportFailure>,
}

/// Builds the export document once and writes every requested format with
/// `write(file_name, bytes)`. A failure in one format does not stop the
/// others; when the document cannot be built, every format fails with that
/// error.
pub fn run_sutta_export<W>(app_data: &AppData, req: &SuttaExportRequest, mut write: W) -> SuttaExportResult
where
    W: FnMut(&str, &[u8]) -> std::result::Result<(), String>,
{
    let mut result = SuttaExportResult { export_id: req.export_id.clone(), ..Default::default() };
    let formats = requested_formats(req);
    let stem = sutta_export_file_stem(req);
    let doc = build_sutta_export(app_data, req);

    for (name, format) in formats {
        let format = match format {
            Ok(f) => f,
            Err(e) => {
                result.failed.push(SuttaExportFailure { name, error: e.to_string() });
                continue;
            }
        };
        let file_name = format!("{}.{}", stem, format.extension());
        let written = match &doc {
            Ok(doc) => format.render(doc).and_then(|bytes| write(&file_name, &bytes).map_err(|e| anyhow!(e))),
            Err(e) => Err(anyhow!("{:#}", e)),
        };
        match written {
            Ok(()) => result.saved.push(file_name),
            Err(e) => result.failed.push(SuttaExportFailure { name: file_name, error: format!("{:#}", e) }),
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(text: &str) -> Inline {
        Inline::text(text)
    }

    fn italic(text: &str) -> Inline {
        Inline::Text { text: text.to_string(), bold: false, italic: true }
    }

    fn sutta(language: &str, source_uid: Option<&str>) -> Sutta {
        Sutta {
            id: 0,
            uid: String::new(),
            sutta_ref: String::new(),
            nikaya: String::new(),
            language: language.to_string(),
            source_uid: source_uid.map(str::to_string),
            source_language: None,
            group_path: None,
            group_index: None,
            order_index: None,
            sutta_range_group: None,
            sutta_range_start: None,
            sutta_range_end: None,
            title: None,
            title_ascii: None,
            title_pali: None,
            title_trans: None,
            copyright: None,
            license: None,
            message: None,
            source_info: None,
            content_plain: None,
            description: None,
            content_json_tmpl: None,
            content_json: None,
            content_html: None,
        }
    }

    fn blocks(html: &str) -> Vec<Block> {
        html_to_blocks(html, &mut NoteCollector::default())
    }

    #[test]
    fn headings_paragraphs_bold_and_italic_are_kept() {
        let b = blocks("<article><h1 class='sutta-title'>The <b>Root</b></h1><p>Thus <i>have</i> I   heard.</p></article>");
        assert_eq!(b.len(), 2);
        assert_eq!(b[0].kind, BlockKind::Heading(1));
        assert_eq!(
            b[0].inlines,
            vec![t("The "), Inline::Text { text: "Root".into(), bold: true, italic: false }]
        );
        assert_eq!(b[1].kind, BlockKind::Paragraph);
        assert_eq!(b[1].inlines, vec![t("Thus "), italic("have"), t(" I heard.")]);
    }

    #[test]
    fn other_markup_is_dropped_and_its_text_kept() {
        let b = blocks("<p><a href='x'>link</a> <span class='evam'>text</span><img src='a'><script>x()</script></p>");
        assert_eq!(b, vec![Block { kind: BlockKind::Paragraph, quote: false, inlines: vec![t("link text")] }]);
    }

    #[test]
    fn verse_lines_keep_their_breaks_and_indents() {
        let b = blocks(
            "<blockquote class='gatha'><p><span class='verse-line'>One</span><span class='verse-line'>\
             <span class='ssp-line ssp-indent-0'>Two</span>\n<span class='ssp-line ssp-indent-2'>Three</span></span></p></blockquote>",
        );
        assert_eq!(b.len(), 1);
        assert!(b[0].quote);
        assert!(b[0].is_verse());
        let lines = b[0].lines();
        assert_eq!(lines.len(), 3);
        assert_eq!((lines[0].indent, lines[0].inlines), (0, &[t("One")][..]));
        assert_eq!((lines[1].indent, lines[1].inlines), (0, &[t("Two")][..]));
        assert_eq!((lines[2].indent, lines[2].inlines), (2, &[t("Three")][..]));
    }

    #[test]
    fn a_first_line_keeps_its_indent() {
        let b = blocks("<p><span class='ssp-line ssp-indent-1'>In</span>\n<span class='ssp-line ssp-indent-0'>Out</span></p>");
        assert_eq!(b[0].inlines, vec![Inline::Line { indent: 1 }, t("In"), Inline::Line { indent: 0 }, t("Out")]);
    }

    #[test]
    fn prose_is_one_line() {
        let b = blocks("<p>Just prose.</p>");
        assert!(!b[0].is_verse());
    }

    #[test]
    fn notes_and_variants_are_numbered_in_reading_order() {
        let footnotes = vec![
            Footnote { number: 1, word_index: None, editor: false, html: "A <i>note</i>.".into() },
            Footnote { number: 2, word_index: None, editor: true, html: "Editor.".into() },
        ];
        let mut notes = NoteCollector::from_footnotes(&footnotes);
        let html = "<p>Word<span class='footnote-reference'><a href='#fn-mn1-pli-ms-2' id='fr-mn1-pli-ms-2'>2</a></span> more\
                    <span class='variant-wrap'><span class='mark'>⧫</span><span class='variant hide'>(other | reading)</span></span>\
                    end<span class='footnote-reference'><a href='#fn-mn1-pli-ms-1'>1</a></span>\
                    <span class='footnote-reference'><a href='#fn-mn1-pli-ms-9'>9</a></span></p>";
        let b = html_to_blocks(html, &mut notes);
        assert_eq!(
            b[0].inlines,
            vec![t("Word"), Inline::NoteRef(1), t(" more"), Inline::NoteRef(2), t("end"), Inline::NoteRef(3)]
        );
        assert_eq!(notes.notes.len(), 3, "the marker without a note is dropped");
        assert_eq!(notes.notes[0].kind, NoteKind::EditorNote);
        assert_eq!(notes.notes[0].inlines, vec![t("Editor.")]);
        assert_eq!(notes.notes[1].kind, NoteKind::Variant);
        assert_eq!(notes.notes[1].inlines, vec![t("Variant: "), t("other | reading")]);
        assert_eq!(notes.notes[2].inlines, vec![t("A "), italic("note"), t(".")]);
        assert!(!b[0].inlines.iter().any(|i| matches!(i, Inline::Text { text, .. } if text.contains('⧫'))));
    }

    #[test]
    fn a_marker_sits_against_the_word_before_it() {
        let html = "<p>passasati. <span class='variant-wrap'><span class='variant hide'>(sato)</span></span> Next</p>";
        let b = blocks(html);
        assert_eq!(b[0].inlines, vec![t("passasati."), Inline::NoteRef(1), t(" Next")]);
    }

    #[test]
    fn definitions_list_gives_the_notes_and_is_not_text() {
        let html = "<div><p>Text<span class='footnote-reference'><a href='#fn-x-1'>1</a></span></p>\
                    <section class='ssp-footnotes'><h2>Notes</h2><ol><li id='fn-x-1' value='1' class='ssp-fn-def'>The note.</li></ol></section></div>";
        let fragment = Html::parse_fragment(html);
        let mut notes = NoteCollector::from_definitions(&fragment);
        let mut walker = Walker::new(&mut notes, Mode::Blocks);
        walker.walk_children(fragment.root_element());
        let b = walker.finish_blocks();
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].inlines, vec![t("Text"), Inline::NoteRef(1)]);
        assert_eq!(notes.notes[0].inlines, vec![t("The note.")]);
    }

    #[test]
    fn glosses_are_left_out() {
        let b = blocks("<p>Text<span class='gloss-wrap'><span class='mark'>G</span></span><div class='gloss'>table</div></p>");
        let all: String = b.iter().flat_map(|b| b.inlines.iter()).map(|i| match i {
            Inline::Text { text, .. } => text.clone(),
            _ => String::new(),
        }).collect();
        assert_eq!(all, "Text");
    }

    #[test]
    fn references_are_kept() {
        let b = blocks("<p><span class='segment'><span class=\"reference\"><a class=\"sc\" id=\"1.1\" href=\"#1.1\">1.1</a></span>Text</span></p>");
        assert_eq!(b[0].inlines, vec![Inline::Reference("1.1".into()), t("Text")]);
    }

    #[test]
    fn hidden_source_anchors_are_left_out() {
        let b = blocks("<p><a class='ref nya' id='nya1' href='#nya1'>Nya 1</a><span class='evam'>Thus I heard</span>: \
                        <a class=\"ref pts-vp-pi\" id=\"Vin.2.49\">Vin.2.49</a>text</p>");
        assert_eq!(b[0].inlines, vec![t("Thus I heard: text")]);
    }

    #[test]
    fn preformatted_text_keeps_its_lines() {
        let b = blocks("<pre>one\ntwo</pre>");
        assert_eq!(b[0].inlines, vec![t("one"), Inline::Line { indent: 0 }, t("two")]);
    }

    #[test]
    fn header_list_items_are_paragraphs() {
        let b = blocks("<header><ul><li class='division'>Majjhima Nikāya 1</li></ul><h1>Title</h1></header><ul><li>Item</li></ul>");
        assert_eq!(b[0].kind, BlockKind::Paragraph);
        assert_eq!(b[1].kind, BlockKind::Heading(1));
        assert_eq!(b[2].kind, BlockKind::ListItem);
    }

    fn cells(pairs: &[(&str, &str)]) -> HashMap<String, Vec<Inline>> {
        let segments: IndexMap<String, String> =
            pairs.iter().map(|(k, v)| (k.to_string(), v.to_string())).collect();
        segment_cells(&segments, &mut NoteCollector::default())
    }

    const TEMPLATE: &str = r#"{
        "mn1:0.1": "<article id='mn1'><header><ul><li class='division'>{}</li></ul>",
        "mn1:0.2": "<h1 class='sutta-title'>{}</h1></header>",
        "mn1:1.1": "<p>{}",
        "mn1:1.2": "{}</p>",
        "mn1:2.1": "<blockquote class='gatha'><p><span class='verse-line'>{}</span>",
        "mn1:2.2": "<span class='verse-line'>{}</span></p></blockquote></article><footer>Template text</footer>"
    }"#;

    #[test]
    fn the_template_is_read_as_a_whole() {
        let skeleton = template_skeleton(TEMPLATE).unwrap();
        let keys: Vec<&str> = skeleton.iter().map(|s| s.key.as_str()).collect();
        assert_eq!(keys, ["mn1:0.1", "mn1:0.2", "mn1:1.1", "mn1:1.2", "mn1:2.1", "mn1:2.2"]);
        assert_eq!(skeleton[1].kind, BlockKind::Heading(1));
        assert_eq!(skeleton[2].block_id, skeleton[3].block_id, "a paragraph opened in one entry and closed in another");
        assert_ne!(skeleton[1].block_id, skeleton[2].block_id);
        assert!(skeleton[4].quote && skeleton[4].verse_line && skeleton[5].verse_line);
        assert!(!skeleton[2].verse_line);
    }

    #[test]
    fn aligned_rows_pair_the_texts_segment_by_segment() {
        let pali = cells(&[("mn1:0.2", "Mūlapariyāya"), ("mn1:1.1", "Evaṁ me sutaṁ"), ("mn1:1.2", "ekaṁ samayaṁ"), ("mn1:2.1", "Gāthā one"), ("mn1:2.2", "Gāthā two")]);
        let english = cells(&[("mn1:0.1", ""), ("mn1:0.2", "The Root"), ("mn1:1.1", "So I have heard."), ("mn1:2.1", "Verse one")]);
        let rows = aligned_rows(TEMPLATE, &[pali, english], true).unwrap();
        let keys: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["mn1:0.2", "mn1:1.1", "mn1:1.2", "mn1:2.1", "mn1:2.2"], "a row every text leaves empty is left out");
        assert_eq!(rows[0].kind, BlockKind::Heading(1));
        assert_eq!(rows[0].reference.as_deref(), Some("0.2"));
        assert!(rows[1].starts_block);
        assert!(!rows[2].starts_block);
        assert_eq!(rows[2].cells[1], Vec::<Inline>::new(), "a text without the segment has an empty cell");
        assert_eq!(rows[1].cells, vec![vec![t("Evaṁ me sutaṁ")], vec![t("So I have heard.")]]);
        assert!(rows[3].verse_line && rows[3].quote);
    }

    #[test]
    fn a_column_is_shown_whole_from_the_aligned_rows() {
        let pali = cells(&[("mn1:0.2", "Mūlapariyāya"), ("mn1:1.1", "Evaṁ me sutaṁ"), ("mn1:1.2", "ekaṁ samayaṁ"), ("mn1:2.1", "Gāthā one"), ("mn1:2.2", "Gāthā two")]);
        let english = cells(&[("mn1:1.1", "So I have heard.")]);
        let rows = aligned_rows(TEMPLATE, &[pali, english], false).unwrap();
        let b = aligned_text_blocks(&rows, 0);
        assert_eq!(b.len(), 3);
        assert_eq!(b[0].kind, BlockKind::Heading(1));
        assert_eq!(b[1].inlines, vec![t("Evaṁ me sutaṁ"), t(" "), t("ekaṁ samayaṁ")]);
        assert!(b[2].is_verse());
        assert_eq!(b[2].lines().len(), 2);
        let b = aligned_text_blocks(&rows, 1);
        assert_eq!(b.len(), 1);
    }

    #[test]
    fn a_stray_end_tag_in_a_segment_stays_in_its_segment() {
        let c = cells(&[("a:1", "one</span></p>"), ("a:2", "two")]);
        assert_eq!(c["a:1"], vec![t("one")]);
        assert_eq!(c["a:2"], vec![t("two")]);
    }

    #[test]
    fn segment_verse_lines_are_cells_with_lines() {
        let c = cells(&[("a:1", "<span class='ssp-line ssp-indent-0'>One</span>\n<span class='ssp-line ssp-indent-1'>Two</span>\n")]);
        assert_eq!(c["a:1"], vec![t("One"), Inline::Line { indent: 1 }, t("Two")]);
        assert!(inlines_are_verse(&c["a:1"]));
    }

    #[test]
    fn the_request_reads_the_page_state() {
        let req: SuttaExportRequest = serde_json::from_str(
            r##"{"opened_uid":"mn10/pli/ms","shown_uids":["mn10/pli/ms","mn10/en/sujato"],"layout":"sidebyside",
               "show_references":true,"pali_font":{"family_kind":"serif","size_percent":90},
               "author_ink_colors":{"sujato":"#663399"},"with_translations":true,"light_theme":true,"formats":["html","docx"]}"##,
        )
        .unwrap();
        assert_eq!(req.layout, SuttaLayout::SideBySide);
        assert_eq!(req.pali_font.family_kind, SuttaFontFamilyKind::Serif);
        assert_eq!(req.pali_font.line_height_percent, 150);
        assert_eq!(req.translation_font, SuttaFontGroup::default());

        let minimal: SuttaExportRequest = serde_json::from_str(r#"{"opened_uid":"mn10/pli/ms"}"#).unwrap();
        assert_eq!(minimal.pali_font, SuttaDisplayDefaults::default().pali_font);
        assert!(!minimal.light_theme, "colours stay out unless the theme is known to be light");
    }

    #[test]
    fn styles_follow_the_reading_mode_and_the_theme() {
        let mut req: SuttaExportRequest = serde_json::from_str(
            r##"{"opened_uid":"x","author_ink_colors":{"pali":"#112233"},"author_bg_colors":{"pali":"#eeeeee"}}"##,
        )
        .unwrap();
        let alone = text_style(true, "pali", &req, true);
        assert_eq!(alone.size_percent, 100, "80% Pāli read alone is the body size");
        assert_eq!(alone.family, SuttaFontFamilyKind::Serif);
        assert_eq!(alone.ink, None);

        let dark = text_style(true, "pali", &req, false);
        assert_eq!(dark.size_percent, 80);
        assert_eq!(dark.family, SuttaFontFamilyKind::Sans);
        assert_eq!((dark.ink, dark.bg), (None, None));

        req.light_theme = true;
        let light = text_style(true, "pali", &req, false);
        assert_eq!(light.ink.as_deref(), Some("#112233"));
        assert_eq!(light.bg.as_deref(), Some("#eeeeee"));
    }

    #[test]
    fn labels_name_the_language_and_the_author() {
        let mut s = sutta("en", Some("sujato"));
        assert_eq!(text_label(&s), "English — Sujato");
        s.source_uid = Some("rhysdavids-brasington".into());
        assert_eq!(text_label(&s), "English — Rhysdavids-Brasington");
        s.language = "pli".into();
        s.source_uid = Some("ms".into());
        assert_eq!(text_label(&s), "Pāli");
        s.source_uid = Some("cst".into());
        assert_eq!(text_label(&s), "Pāli (CST)");
        s.language = "de".into();
        s.source_uid = Some("sabbamitta".into());
        assert_eq!(text_label(&s), "Deutsch — Sabbamitta");
    }

    #[test]
    fn the_licence_line_has_only_what_is_present() {
        let mut s = sutta("en", None);
        assert_eq!(licence_line(&s), None);
        s.license = Some("CC BY-NC-ND 3.0".into());
        s.copyright = Some("Bhikkhu Bodhi".into());
        s.source_info = Some(" ".into());
        assert_eq!(licence_line(&s).as_deref(), Some("© Bhikkhu Bodhi · Licence: CC BY-NC-ND 3.0"));
    }

    fn files_request(opened: &str, shown: &[&str], layout: &str, with_translations: bool, formats: &[&str]) -> SuttaExportRequest {
        serde_json::from_value(serde_json::json!({
            "opened_uid": opened,
            "shown_uids": shown,
            "layout": layout,
            "with_translations": with_translations,
            "formats": formats,
        }))
        .unwrap()
    }

    #[test]
    fn file_names_follow_the_chosen_text_and_the_formats() {
        let req = files_request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "sidebyside", true,
                                &["html", "md", "org", "docx"]);
        assert_eq!(sutta_export_file_names(&req), vec![
            "mn10_pli_ms_with-translations.html",
            "mn10_pli_ms_with-translations.md",
            "mn10_pli_ms_with-translations.org",
            "mn10_pli_ms_with-translations.docx",
        ]);

        let req = files_request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "sidebyside", false, &["docx"]);
        assert_eq!(sutta_export_file_names(&req), vec!["mn10_pli_ms.docx"]);
    }

    #[test]
    fn file_names_without_translations_when_one_text_is_shown() {
        // Solo, or one column: the translations option does not apply.
        let req = files_request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "solo", true, &["md"]);
        assert_eq!(sutta_export_file_names(&req), vec!["mn10_pli_ms.md"]);
        let req = files_request("mn10/pli/ms", &["mn10/pli/ms"], "sidebyside", true, &["md"]);
        assert_eq!(sutta_export_file_names(&req), vec!["mn10_pli_ms.md"]);
        let req = files_request("mn10/pli/ms", &[], "solo", false, &["md"]);
        assert_eq!(sutta_export_file_names(&req), vec!["mn10_pli_ms.md"]);
    }

    #[test]
    fn file_names_use_the_first_shown_text_when_the_opened_one_is_gone() {
        let req = files_request("mn10/pli/ms", &["mn10/en/sujato"], "sidebyside", false, &["html"]);
        assert_eq!(sutta_export_file_names(&req), vec!["mn10_en_sujato.html"]);
    }

    #[test]
    fn file_names_skip_repeated_and_unknown_formats() {
        let req = files_request("mn10/pli/ms", &[], "solo", false, &["md", "markdown", "csv", "Org"]);
        assert_eq!(sutta_export_file_names(&req), vec!["mn10_pli_ms.md", "mn10_pli_ms.org"]);
        let formats = requested_formats(&req);
        assert_eq!(formats.len(), 3);
        assert!(formats[1].1.is_err());
    }
}
