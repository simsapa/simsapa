//! Word (.docx) writer for the sutta page export. It turns the format-neutral
//! [`SuttaExportDocument`] into a package built by `docx_export.rs`, with the
//! Gloss export's styles, margins and embedded fonts. See
//! docs/sutta-page-export.md.
//!
//! The body, per layout:
//! - one text (Solo, "This text only", the Lines-mode drop): the text's
//!   paragraphs;
//! - Lines: per segment, each text's part as its own paragraph, in column
//!   order, with a gap after each segment group;
//! - Columns: a borderless table with a header row of labels and one row per
//!   segment, a cell per text, so that the sentences line up;
//! - texts that cannot be aligned: the same table with a single row, each
//!   whole text in its own cell.
//!
//! Each text has its own paragraph style (`SuttaText0`, `SuttaText1`, …) with
//! the tab's font family, size, line height, weight, style and colours, so the
//! reader can restyle a text in Word in one place. A text's background is the
//! shading of its paragraphs, and of its cells in the tables.
//!
//! Verse lines: lines at one indent level are one paragraph, joined by
//! `<w:br/>`; a change of level starts a new paragraph with that level's left
//! indent and no space between.
//!
//! Notes are real Word footnotes (`word/footnotes.xml`), which Word numbers
//! through the document. Runs with Thai script set Sarabun as the
//! complex-script font. A font style is embedded only when a run uses it.

use anyhow::Result;

use crate::app_settings::SuttaFontFamilyKind;
use crate::docx_export::{
    build_docx_package, escape_xml, numbering_xml, table_spacer, wrap_document_body, FontFamily, NumberingRegistry,
    PackageExtras, ABHAYA_LIBRE_X, CRIMSON_PRO, FOOTNOTES_XML_END, FOOTNOTES_XML_START, INDENT_STEP_TWIPS,
    SARABUN, SOURCE_SANS_3, TABLE_TEXT_WIDTH_TWIPS,
};
use crate::sutta_export::{
    split_lines, AlignedLayout, AlignedSegment, Block, BlockKind, ExportBody, ExportText, Inline, SuttaExportDocument,
    TextStyle,
};
use crate::sutta_export_text::{header, row_cells, with_reference};

/// The body size in half-points (10 pt), as the Gloss export's Body Text. A
/// text's size percent scales it.
const BODY_HALF_POINTS: usize = 20;
/// Left indent of a quoted block (the gāthā blockquote), as the Gloss
/// export's Vocab Quote Block.
const QUOTE_INDENT_TWIPS: u32 = 397;
/// The page indents verse levels 1 to 8.
const MAX_INDENT_LEVEL: u32 = 8;
/// Space after a segment group in Lines.
const GROUP_GAP_TWIPS: u32 = 200;
/// Space after a segment in a table cell, and before a row that starts a new
/// paragraph of the text.
const CELL_SEGMENT_GAP_TWIPS: u32 = 60;
const CELL_BLOCK_GAP_TWIPS: u32 = 160;

/// The sutta page export as a Word document.
pub fn sutta_export_docx(doc: &SuttaExportDocument) -> Result<Vec<u8>> {
    let mut writer = DocxWriter::new(doc);
    let body = writer.body();
    let styles = writer.styles();
    let footnotes_xml = if writer.footnotes.is_empty() {
        None
    } else {
        Some(format!("{}{}{}", FOOTNOTES_XML_START, writer.footnotes, FOOTNOTES_XML_END))
    };
    let extras = PackageExtras { footnotes_xml, styles, fonts: Some(writer.fonts.families()) };
    build_docx_package(&wrap_document_body(&body), &numbering_xml(&writer.numbering), &extras)
}

// --- Fonts -----------------------------------------------------------------

/// The face a run is set in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Face {
    Serif,
    Sans,
    /// The Title and Heading styles' Abhaya Libre X.
    Heading,
}

impl Face {
    fn of(kind: SuttaFontFamilyKind) -> Self {
        match kind {
            SuttaFontFamilyKind::Serif => Face::Serif,
            SuttaFontFamilyKind::Sans => Face::Sans,
        }
    }

    fn font_name(self) -> &'static str {
        match self {
            Face::Serif => "Crimson Pro",
            Face::Sans => "Source Sans 3",
            Face::Heading => "Abhaya Libre X",
        }
    }
}

/// Which styles of a family the document uses.
#[derive(Debug, Default, Clone, Copy)]
struct StyleUse {
    used: bool,
    bold: bool,
    italic: bool,
    bold_italic: bool,
}

impl StyleUse {
    fn record(&mut self, bold: bool, italic: bool) {
        self.used = true;
        match (bold, italic) {
            (true, true) => self.bold_italic = true,
            (true, false) => self.bold = true,
            (false, true) => self.italic = true,
            (false, false) => {}
        }
    }

    fn family(&self, family: FontFamily) -> FontFamily {
        family.with_styles(self.bold, self.italic, self.bold_italic)
    }
}

#[derive(Debug, Default)]
struct FontUse {
    serif: StyleUse,
    sans: StyleUse,
    thai: StyleUse,
}

impl FontUse {
    fn record(&mut self, face: Face, bold: bool, italic: bool) {
        match face {
            Face::Serif => self.serif.record(bold, italic),
            Face::Sans => self.sans.record(bold, italic),
            Face::Heading => {}
        }
    }

    /// The fonts to embed: the title and heading font and Crimson Pro (the
    /// document default) always, Source Sans 3 and Sarabun when used; of each,
    /// regular and the styles that runs use.
    fn families(&self) -> Vec<FontFamily> {
        let mut families = vec![ABHAYA_LIBRE_X, self.serif.family(CRIMSON_PRO)];
        if self.sans.used {
            families.push(self.sans.family(SOURCE_SANS_3));
        }
        if self.thai.used {
            families.push(self.thai.family(SARABUN));
        }
        families
    }
}

fn has_thai(text: &str) -> bool {
    text.chars().any(|c| ('\u{0e00}'..='\u{0e7f}').contains(&c))
}

// --- Small XML helpers -----------------------------------------------------

/// Text for a `w:t`: XML-escaped, with the characters XML 1.0 does not allow
/// (and line breaks, which a `w:t` does not show) made spaces.
fn xml_text(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .map(|c| if (c as u32) < 0x20 || c == '\u{fffe}' || c == '\u{ffff}' { ' ' } else { c })
        .collect();
    escape_xml(&cleaned)
}

fn xml_attr(text: &str) -> String {
    xml_text(text).replace('"', "&quot;")
}

/// `#rrggbb` or `#rgb` as Word's `RRGGBB`; anything else is left out.
fn hex_colour(value: &str) -> Option<String> {
    let hex = value.trim().strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match hex.len() {
        6 => Some(hex.to_ascii_uppercase()),
        3 => Some(hex.chars().flat_map(|c| [c, c]).collect::<String>().to_ascii_uppercase()),
        _ => None,
    }
}

fn shading(fill: &str) -> String {
    format!(r#"<w:shd w:val="clear" w:color="auto" w:fill="{}"/>"#, fill)
}

fn text_style_id(index: usize) -> String {
    format!("SuttaText{}", index)
}

fn half_points(style: &TextStyle) -> usize {
    ((BODY_HALF_POINTS * style.size_percent + 50) / 100).max(2)
}

fn line_twips(style: &TextStyle) -> u32 {
    ((240 * style.line_height_percent + 50) / 100).max(120) as u32
}

fn heading_style_id(level: u8, offset: u8) -> String {
    format!("Heading{}", (level as usize + offset as usize).clamp(1, 3))
}

// --- Paragraphs ------------------------------------------------------------

/// The properties of one `w:p`, in `CT_PPr` element order when written.
#[derive(Debug, Clone, Default)]
struct ParaProps {
    style: String,
    keep_next: bool,
    num_id: Option<u32>,
    before: Option<u32>,
    after: Option<u32>,
    /// The style's line spacing, repeated with a spacing override so that the
    /// override does not depend on attribute inheritance.
    line: Option<u32>,
    indent: u32,
}

impl ParaProps {
    fn styled(style: &str) -> Self {
        ParaProps { style: style.to_string(), ..Default::default() }
    }

    fn xml(&self, runs: &str) -> String {
        let mut ppr = format!(r#"<w:pStyle w:val="{}"/>"#, self.style);
        if self.keep_next {
            ppr.push_str("<w:keepNext/>");
        }
        if let Some(num_id) = self.num_id {
            ppr.push_str(&format!(r#"<w:numPr><w:ilvl w:val="0"/><w:numId w:val="{}"/></w:numPr>"#, num_id));
        }
        if self.before.is_some() || self.after.is_some() {
            let mut spacing = String::from("<w:spacing");
            if let Some(before) = self.before {
                spacing.push_str(&format!(r#" w:before="{}""#, before));
            }
            if let Some(after) = self.after {
                spacing.push_str(&format!(r#" w:after="{}""#, after));
            }
            if let Some(line) = self.line {
                spacing.push_str(&format!(r#" w:line="{}" w:lineRule="auto""#, line));
            }
            spacing.push_str("/>");
            ppr.push_str(&spacing);
        }
        if self.indent > 0 {
            // A list item's indent comes from its numbering level.
            let left = self.indent + if self.num_id.is_some() { INDENT_STEP_TWIPS } else { 0 };
            ppr.push_str(&format!(r#"<w:ind w:left="{}"/>"#, left));
        }
        format!("<w:p><w:pPr>{}</w:pPr>{}</w:p>", ppr, runs)
    }
}

/// A paragraph before it is written: its properties and runs.
struct Para {
    props: ParaProps,
    runs: String,
}

fn write_paras(paras: Vec<Para>) -> String {
    paras.iter().map(|p| p.props.xml(&p.runs)).collect()
}

// --- The writer ------------------------------------------------------------

/// How the runs of one text (or of the document's own lines) are written.
#[derive(Debug, Clone, Copy)]
struct RunCtx {
    /// The text whose notes the note references point to.
    text: Option<usize>,
    face: Face,
    /// The text's own weight and style, set by its paragraph style.
    bold: bool,
    italic: bool,
}

impl RunCtx {
    fn plain() -> Self {
        RunCtx { text: None, face: Face::Serif, bold: false, italic: false }
    }

    fn heading(self) -> Self {
        RunCtx { face: Face::Heading, bold: false, italic: false, ..self }
    }
}

struct DocxWriter<'a> {
    doc: &'a SuttaExportDocument,
    numbering: NumberingRegistry,
    /// The `w:footnote` elements of the notes, from id 1.
    footnotes: String,
    footnote_count: u32,
    fonts: FontUse,
}

impl<'a> DocxWriter<'a> {
    fn new(doc: &'a SuttaExportDocument) -> Self {
        let mut fonts = FontUse::default();
        // Crimson Pro is the document default (header lines, notes).
        fonts.serif.record(false, false);
        DocxWriter { doc, numbering: NumberingRegistry::default(), footnotes: String::new(), footnote_count: 0, fonts }
    }

    fn text_ctx(&self, index: usize) -> RunCtx {
        let style = &self.doc.texts[index].style;
        RunCtx { text: Some(index), face: Face::of(style.family), bold: style.bold, italic: style.italic }
    }

    // --- Runs ---

    fn run(&mut self, ctx: RunCtx, text: &str, bold: bool, italic: bool) -> String {
        if text.is_empty() {
            return String::new();
        }
        let thai = has_thai(text);
        self.fonts.record(ctx.face, bold || ctx.bold, italic || ctx.italic);
        if thai {
            self.fonts.thai.record(bold || ctx.bold, italic || ctx.italic);
        }
        let mut rpr = String::new();
        if thai {
            let name = ctx.face.font_name();
            rpr.push_str(&format!(r#"<w:rFonts w:ascii="{0}" w:hAnsi="{0}" w:cs="Sarabun"/>"#, name));
        }
        if bold {
            rpr.push_str("<w:b/><w:bCs/>");
        }
        if italic {
            rpr.push_str("<w:i/><w:iCs/>");
        }
        if thai {
            rpr.push_str(r#"<w:lang w:bidi="th-TH"/>"#);
        }
        let rpr = if rpr.is_empty() { String::new() } else { format!("<w:rPr>{}</w:rPr>", rpr) };
        format!(r#"<w:r>{}<w:t xml:space="preserve">{}</w:t></w:r>"#, rpr, xml_text(text))
    }

    fn line_break() -> &'static str {
        "<w:r><w:br/></w:r>"
    }

    fn inline_runs(&mut self, ctx: RunCtx, inlines: &[Inline]) -> String {
        let mut out = String::new();
        for inline in inlines {
            match inline {
                Inline::Text { text, bold, italic } => out.push_str(&self.run(ctx, text, *bold, *italic)),
                Inline::Line { .. } => out.push_str(Self::line_break()),
                Inline::NoteRef(number) => out.push_str(&self.note_ref(ctx, *number)),
                Inline::Reference(reference) => {
                    self.fonts.record(ctx.face, false, false);
                    out.push_str(&format!(
                        r#"<w:r><w:rPr><w:rStyle w:val="SuttaReference"/></w:rPr><w:t xml:space="preserve">{} </w:t></w:r>"#,
                        xml_text(reference)
                    ));
                }
            }
        }
        out
    }

    /// A footnote for the text's note `number`, and its reference mark.
    fn note_ref(&mut self, ctx: RunCtx, number: u32) -> String {
        let Some(text_index) = ctx.text else { return String::new() };
        let Some(note) = self.doc.texts[text_index].notes.iter().find(|n| n.number == number) else {
            return String::new();
        };
        let note_ctx = RunCtx::plain();
        let content = self.inline_runs(note_ctx, &note.inlines);
        self.footnote_count += 1;
        let id = self.footnote_count;
        self.footnotes.push_str(&format!(
            concat!(
                r#"<w:footnote w:id="{0}"><w:p><w:pPr><w:pStyle w:val="FootnoteText"/></w:pPr>"#,
                r#"<w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteRef/></w:r>"#,
                r#"<w:r><w:t xml:space="preserve"> </w:t></w:r>{1}</w:p></w:footnote>"#,
            ),
            id, content
        ));
        format!(r#"<w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="{}"/></w:r>"#, id)
    }

    // --- Blocks ---

    /// The paragraphs of inlines in a text's paragraph style: lines at one
    /// indent level make one paragraph, joined by line breaks; a new level
    /// starts a new paragraph, with no space between the paragraphs.
    fn line_paras(&mut self, ctx: RunCtx, props: &ParaProps, inlines: &[Inline]) -> Vec<Para> {
        let lines = split_lines(inlines);
        let mut paras: Vec<Para> = Vec::new();
        let mut current_indent: Option<u32> = None;
        for line in lines {
            let indent = line.indent.min(MAX_INDENT_LEVEL);
            let runs = self.inline_runs(ctx, line.inlines);
            if current_indent == Some(indent) {
                let para = paras.last_mut().expect("a paragraph is open");
                para.runs.push_str(Self::line_break());
                para.runs.push_str(&runs);
            } else {
                let mut p = props.clone();
                p.indent += indent * INDENT_STEP_TWIPS;
                paras.push(Para { props: p, runs });
                current_indent = Some(indent);
            }
        }
        if paras.is_empty() {
            paras.push(Para { props: props.clone(), runs: String::new() });
        }
        let last = paras.len() - 1;
        for para in &mut paras[..last] {
            para.props.after = Some(0);
        }
        paras
    }

    /// A text's paragraph properties: its style and line spacing.
    fn text_props(&self, text: Option<usize>) -> ParaProps {
        match text {
            Some(index) => ParaProps {
                style: text_style_id(index),
                line: Some(line_twips(&self.doc.texts[index].style)),
                ..Default::default()
            },
            None => ParaProps::styled("BodyText"),
        }
    }

    fn heading_para(&mut self, ctx: RunCtx, level: u8, offset: u8, inlines: &[Inline]) -> Para {
        let runs = self.inline_runs(ctx.heading(), inlines);
        Para { props: ParaProps::styled(&heading_style_id(level, offset)), runs }
    }

    /// Blocks of one text (`ctx.text`), or of the document's own lines.
    fn blocks(&mut self, ctx: RunCtx, blocks: &[Block], heading_offset: u8) -> Vec<Para> {
        let mut paras = Vec::new();
        let mut list: Option<u32> = None;
        for block in blocks {
            if block.kind != BlockKind::ListItem {
                list = None;
            }
            let quote = if block.quote { QUOTE_INDENT_TWIPS } else { 0 };
            match block.kind {
                BlockKind::Heading(level) => {
                    let mut para = self.heading_para(ctx, level, heading_offset, &block.inlines);
                    para.props.indent = quote;
                    paras.push(para);
                }
                BlockKind::ListItem => {
                    let num_id = *list.get_or_insert_with(|| self.numbering.allocate(false, 0, 1));
                    let mut props = self.text_props(ctx.text);
                    props.num_id = Some(num_id);
                    props.indent = quote;
                    // The item's lines stay in one paragraph, under its marker.
                    let runs = self.inline_runs(ctx, &block.inlines);
                    paras.push(Para { props, runs });
                }
                BlockKind::Paragraph => {
                    let mut props = self.text_props(ctx.text);
                    props.indent = quote;
                    paras.extend(self.line_paras(ctx, &props, &block.inlines));
                }
            }
        }
        paras
    }

    // --- The document ---

    fn body(&mut self) -> String {
        let doc = self.doc;
        let mut out = String::new();

        let (title, meta) = header(doc);
        let title_runs = self.run(RunCtx::plain().heading(), &title, false, false);
        out.push_str(&ParaProps::styled("Title").xml(&title_runs));
        for line in &meta {
            let runs = self.run(RunCtx::plain(), line, false, false);
            out.push_str(&ParaProps::styled("SuttaMeta").xml(&runs));
        }

        match &doc.body {
            ExportBody::Single(blocks) => {
                if !doc.texts.is_empty() {
                    let paras = self.blocks(self.text_ctx(0), blocks, 1);
                    out.push_str(&write_paras(paras));
                }
            }
            ExportBody::Aligned { layout: AlignedLayout::Lines, rows } => out.push_str(&self.lines_body(rows)),
            ExportBody::Aligned { layout: AlignedLayout::Columns, rows } => out.push_str(&self.columns_body(rows)),
            ExportBody::Unaligned(bodies) => out.push_str(&self.unaligned_body(bodies)),
        }

        if !doc.footer.is_empty() {
            let paras = self.blocks(RunCtx::plain(), &doc.footer, 1);
            out.push_str(&write_paras(paras));
        }
        out
    }

    fn introductions(&mut self) -> String {
        let mut out = String::new();
        for (index, text) in self.doc.texts.iter().enumerate() {
            if !text.introduction.is_empty() {
                let paras = self.blocks(self.text_ctx(index), &text.introduction, 1);
                out.push_str(&write_paras(paras));
            }
        }
        out
    }

    /// Lines: per segment, each text's part in column order, and a gap after
    /// the group.
    fn lines_body(&mut self, rows: &[AlignedSegment]) -> String {
        let mut out = self.introductions();
        for row in rows {
            let mut group: Vec<Para> = Vec::new();
            for (column, cell) in row_cells(row) {
                let ctx = self.text_ctx(column);
                match row.kind {
                    BlockKind::Heading(level) => group.push(self.heading_para(ctx, level, 1, &cell)),
                    _ => {
                        let mut props = self.text_props(Some(column));
                        props.indent = if row.quote { QUOTE_INDENT_TWIPS } else { 0 };
                        let mut paras = self.line_paras(ctx, &props, &cell);
                        if let Some(last) = paras.last_mut() {
                            last.props.after = Some(0);
                        }
                        group.extend(paras);
                    }
                }
            }
            if let Some(last) = group.last_mut() {
                if !last.props.style.starts_with("Heading") {
                    last.props.after = Some(GROUP_GAP_TWIPS);
                }
            }
            out.push_str(&write_paras(group));
        }
        out
    }

    /// The paragraphs of one cell of a segment row.
    fn segment_cell(&mut self, row: &AlignedSegment, column: usize, first_row: bool) -> Vec<Para> {
        let cell = &row.cells[column];
        if cell.is_empty() {
            return Vec::new();
        }
        let ctx = self.text_ctx(column);
        let cell = with_reference(cell, row.reference.as_ref());
        let mut paras = match row.kind {
            BlockKind::Heading(level) => vec![self.heading_para(ctx, level, 1, &cell)],
            _ => {
                let mut props = self.text_props(Some(column));
                props.indent = if row.quote { QUOTE_INDENT_TWIPS } else { 0 };
                let mut paras = self.line_paras(ctx, &props, &cell);
                if let Some(last) = paras.last_mut() {
                    last.props.after = Some(CELL_SEGMENT_GAP_TWIPS);
                }
                if row.starts_block && !first_row {
                    paras[0].props.before = Some(CELL_BLOCK_GAP_TWIPS);
                }
                paras
            }
        };
        if let Some(first) = paras.first_mut() {
            if first.props.style.starts_with("Heading") && first_row {
                first.props.before = Some(0);
            }
        }
        paras
    }

    /// Columns: a header row of labels, the introductions, and one row per
    /// segment.
    fn columns_body(&mut self, rows: &[AlignedSegment]) -> String {
        let n = self.doc.texts.len();
        let mut xml_rows = self.label_row();
        if self.doc.texts.iter().any(|t| !t.introduction.is_empty()) {
            let cells: Vec<Vec<Para>> = (0..n)
                .map(|index| {
                    let intro = self.doc.texts[index].introduction.clone();
                    self.blocks(self.text_ctx(index), &intro, 1)
                })
                .collect();
            xml_rows.push_str(&self.table_row(cells, false));
        }
        for (i, row) in rows.iter().enumerate() {
            let cells: Vec<Vec<Para>> = (0..n).map(|column| self.segment_cell(row, column, i == 0)).collect();
            xml_rows.push_str(&self.table_row(cells, false));
        }
        self.table(&xml_rows)
    }

    /// Texts that cannot be aligned: the header row, then one row with each
    /// whole text in its cell.
    fn unaligned_body(&mut self, bodies: &[Vec<Block>]) -> String {
        let mut xml_rows = self.label_row();
        let cells: Vec<Vec<Para>> = bodies
            .iter()
            .enumerate()
            .take(self.doc.texts.len())
            .map(|(index, blocks)| self.blocks(self.text_ctx(index), blocks, 1))
            .collect();
        xml_rows.push_str(&self.table_row(cells, false));
        self.table(&xml_rows)
    }

    fn column_twips(&self) -> u32 {
        TABLE_TEXT_WIDTH_TWIPS / self.doc.texts.len().max(1) as u32
    }

    /// The header row, repeated on each page: each text's label.
    fn label_row(&mut self) -> String {
        let cells: Vec<Vec<Para>> = (0..self.doc.texts.len())
            .map(|index| {
                let label = self.doc.texts[index].label.clone();
                let runs = self.run(RunCtx::plain().heading(), &label, false, false);
                vec![Para { props: ParaProps::styled("SuttaLabel"), runs }]
            })
            .collect();
        self.table_row(cells, true)
    }

    fn table_row(&self, cells: Vec<Vec<Para>>, header: bool) -> String {
        let width = self.column_twips();
        let mut xml = String::from("<w:tr>");
        if header {
            xml.push_str("<w:trPr><w:tblHeader/></w:trPr>");
        }
        for (index, paras) in cells.into_iter().enumerate() {
            let fill = if header { None } else { self.doc.texts.get(index).and_then(|t| t.style.bg.as_deref()).and_then(hex_colour) };
            let shd = fill.map(|f| shading(&f)).unwrap_or_default();
            let content = if paras.is_empty() {
                // A cell holds at least one paragraph.
                let style = if header { "SuttaLabel".to_string() } else { text_style_id(index) };
                ParaProps::styled(&style).xml("")
            } else {
                write_paras(paras)
            };
            xml.push_str(&format!(
                r#"<w:tc><w:tcPr><w:tcW w:w="{}" w:type="dxa"/>{}</w:tcPr>{}</w:tc>"#,
                width, shd, content
            ));
        }
        xml.push_str("</w:tr>");
        xml
    }

    /// A borderless table of equal fixed columns, like the Gloss vocabulary
    /// table; a small left margin when a text has a background, so that the
    /// text does not touch the edge of its shading.
    fn table(&self, xml_rows: &str) -> String {
        let n = self.doc.texts.len().max(1);
        let width = self.column_twips();
        let grid = format!(r#"<w:gridCol w:w="{}"/>"#, width).repeat(n);
        let shaded = self.doc.texts.iter().any(|t| t.style.bg.as_deref().and_then(hex_colour).is_some());
        let left = if shaded { 80 } else { 0 };
        format!(
            concat!(
                r#"<w:tbl><w:tblPr><w:tblW w:w="{0}" w:type="dxa"/><w:tblLayout w:type="fixed"/>"#,
                r#"<w:tblCellMar><w:top w:w="0" w:type="dxa"/><w:left w:w="{1}" w:type="dxa"/>"#,
                r#"<w:bottom w:w="0" w:type="dxa"/><w:right w:w="220" w:type="dxa"/></w:tblCellMar>"#,
                r#"</w:tblPr><w:tblGrid>{2}</w:tblGrid>{3}</w:tbl>{4}"#,
            ),
            width * n as u32,
            left,
            grid,
            xml_rows,
            table_spacer(227)
        )
    }

    // --- Styles ---

    /// The export's own styles: the header lines, the column labels, the
    /// segment references, a third heading level, and one paragraph style per
    /// text.
    fn styles(&mut self) -> String {
        let mut out = String::from(concat!(
            r#"<w:style w:type="paragraph" w:styleId="Heading3"><w:name w:val="heading 3"/><w:basedOn w:val="Normal"/><w:next w:val="BodyText"/><w:qFormat/>"#,
            r#"<w:pPr><w:keepNext/><w:spacing w:before="200" w:after="100" w:line="300" w:lineRule="atLeast"/><w:outlineLvl w:val="2"/></w:pPr>"#,
            r#"<w:rPr><w:rFonts w:ascii="Abhaya Libre X" w:hAnsi="Abhaya Libre X"/><w:b/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:style>"#,
            r#"<w:style w:type="paragraph" w:customStyle="1" w:styleId="SuttaMeta"><w:name w:val="Sutta Meta"/><w:basedOn w:val="Normal"/><w:qFormat/>"#,
            r#"<w:pPr><w:spacing w:after="40" w:line="276" w:lineRule="auto"/></w:pPr>"#,
            r#"<w:rPr><w:color w:val="555555"/><w:sz w:val="18"/><w:szCs w:val="18"/></w:rPr></w:style>"#,
            r#"<w:style w:type="paragraph" w:customStyle="1" w:styleId="SuttaLabel"><w:name w:val="Sutta Column Label"/><w:basedOn w:val="Normal"/><w:qFormat/>"#,
            r#"<w:pPr><w:keepNext/><w:pBdr><w:bottom w:val="single" w:sz="3" w:space="2" w:color="CCCCCC"/></w:pBdr><w:spacing w:before="0" w:after="160" w:line="300" w:lineRule="atLeast"/></w:pPr>"#,
            r#"<w:rPr><w:rFonts w:ascii="Abhaya Libre X" w:hAnsi="Abhaya Libre X"/><w:b/><w:sz w:val="22"/><w:szCs w:val="22"/></w:rPr></w:style>"#,
            r#"<w:style w:type="character" w:customStyle="1" w:styleId="SuttaReference"><w:name w:val="Sutta Reference"/>"#,
            r#"<w:rPr><w:b w:val="0"/><w:bCs w:val="0"/><w:i w:val="0"/><w:iCs w:val="0"/><w:color w:val="777777"/><w:sz w:val="15"/><w:szCs w:val="15"/></w:rPr></w:style>"#,
        ));
        let doc = self.doc;
        for (index, text) in doc.texts.iter().enumerate() {
            out.push_str(&self.text_style(index, text));
        }
        out
    }

    fn text_style(&mut self, index: usize, text: &ExportText) -> String {
        let style = &text.style;
        let face = Face::of(style.family);
        self.fonts.record(face, style.bold, style.italic);
        let size = half_points(style);
        let mut ppr = String::new();
        if let Some(bg) = style.bg.as_deref().and_then(hex_colour) {
            ppr.push_str(&shading(&bg));
        }
        ppr.push_str(&format!(r#"<w:spacing w:after="120" w:line="{}" w:lineRule="auto"/>"#, line_twips(style)));
        let mut rpr = format!(r#"<w:rFonts w:ascii="{0}" w:hAnsi="{0}" w:cs="{1}"/>"#, face.font_name(), if text.thai_script { "Sarabun" } else { face.font_name() });
        if style.bold {
            rpr.push_str("<w:b/><w:bCs/>");
        }
        if style.italic {
            rpr.push_str("<w:i/><w:iCs/>");
        }
        if let Some(ink) = style.ink.as_deref().and_then(hex_colour) {
            rpr.push_str(&format!(r#"<w:color w:val="{}"/>"#, ink));
        }
        rpr.push_str(&format!(r#"<w:sz w:val="{0}"/><w:szCs w:val="{0}"/>"#, size));
        format!(
            concat!(
                r#"<w:style w:type="paragraph" w:customStyle="1" w:styleId="{0}"><w:name w:val="Sutta Text {1} ({2})"/>"#,
                r#"<w:basedOn w:val="Normal"/><w:qFormat/><w:pPr>{3}</w:pPr><w:rPr>{4}</w:rPr></w:style>"#,
            ),
            text_style_id(index),
            index + 1,
            xml_attr(&text.label),
            ppr,
            rpr
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docx_export::xml_well_formed_check;
    use crate::sutta_export::{ExportNote, NoteKind};
    use std::io::{Cursor, Read};
    use zip::ZipArchive;

    fn t(text: &str) -> Inline {
        Inline::text(text)
    }

    fn i(text: &str) -> Inline {
        Inline::Text { text: text.to_string(), bold: false, italic: true }
    }

    fn para(inlines: Vec<Inline>) -> Block {
        Block { kind: BlockKind::Paragraph, quote: false, inlines }
    }

    fn note(number: u32, kind: NoteKind, text: &str) -> ExportNote {
        ExportNote { number, kind, inlines: vec![t(text)] }
    }

    fn style(family: SuttaFontFamilyKind) -> TextStyle {
        TextStyle {
            family,
            size_percent: 100,
            line_height_percent: 150,
            bold: false,
            italic: false,
            ink: None,
            bg: None,
        }
    }

    fn text(uid: &str, label: &str, notes: Vec<ExportNote>) -> ExportText {
        let is_pali = uid.contains("/pli/");
        ExportText {
            uid: uid.to_string(),
            label: label.to_string(),
            language: if is_pali { "pli" } else { "en" }.to_string(),
            is_pali,
            author_key: if is_pali { "pali".to_string() } else { "sujato".to_string() },
            licence_line: None,
            note_prefix: crate::footnotes::footnote_id_prefix(uid),
            notes,
            thai_script: false,
            introduction: Vec::new(),
            style: style(SuttaFontFamilyKind::Serif),
        }
    }

    fn doc(texts: Vec<ExportText>, body: ExportBody) -> SuttaExportDocument {
        SuttaExportDocument {
            title: "The Root of All Things".into(),
            reference: "MN 1".into(),
            uid: "mn1/pli/ms".into(),
            file_stem: "mn1_pli_ms".into(),
            texts,
            body,
            footer: Vec::new(),
            colours_left_out: false,
        }
    }

    fn single_doc() -> SuttaExportDocument {
        let blocks = vec![
            Block { kind: BlockKind::Heading(1), quote: false, inlines: vec![t("Mūlapariyāyasutta")] },
            para(vec![
                t("One"),
                Inline::NoteRef(1),
                Inline::Line { indent: 0 },
                t("Two"),
                Inline::Line { indent: 2 },
                t("Three"),
            ]),
            para(vec![t("A <tag> & "), i("italic"), t(".")]),
        ];
        doc(
            vec![text("mn1/pli/ms", "Pāli", vec![note(1, NoteKind::Variant, "Variant: other")])],
            ExportBody::Single(blocks),
        )
    }

    fn aligned_rows() -> Vec<AlignedSegment> {
        let row = |key: &str, kind: BlockKind, starts_block: bool, cells: Vec<Vec<Inline>>| AlignedSegment {
            key: key.to_string(),
            reference: None,
            kind,
            quote: false,
            starts_block,
            verse_line: false,
            cells,
        };
        let mut prose = row(
            "mn1:1.1",
            BlockKind::Paragraph,
            true,
            vec![vec![t("Evaṁ me sutaṁ"), Inline::NoteRef(1)], vec![t("So I heard."), Inline::NoteRef(1)]],
        );
        prose.reference = Some("1.1".into());
        vec![
            row("mn1:0.2", BlockKind::Heading(1), true, vec![vec![t("Mūlapariyāya")], vec![t("The Root")]]),
            prose,
            row("mn1:1.2", BlockKind::Paragraph, false, vec![vec![t("ekaṁ samayaṁ")], vec![]]),
            row(
                "mn1:2.1",
                BlockKind::Paragraph,
                true,
                vec![
                    vec![t("Gāthā one"), Inline::Line { indent: 1 }, t("Gāthā two")],
                    vec![t("Verse one"), Inline::Line { indent: 1 }, t("Verse two")],
                ],
            ),
        ]
    }

    fn two_texts() -> Vec<ExportText> {
        vec![
            text("mn1/pli/ms", "Pāli", vec![note(1, NoteKind::Variant, "Variant: sutaṃ")]),
            text("mn1/en/sujato", "English — Sujato", vec![note(1, NoteKind::Note, "A translator's note.")]),
        ]
    }

    fn read_part(docx: &[u8], name: &str) -> Option<String> {
        let mut archive = ZipArchive::new(Cursor::new(docx)).unwrap();
        let mut file = archive.by_name(name).ok()?;
        let mut content = String::new();
        file.read_to_string(&mut content).unwrap();
        Some(content)
    }

    fn part_names(docx: &[u8]) -> Vec<String> {
        let archive = ZipArchive::new(Cursor::new(docx)).unwrap();
        archive.file_names().map(str::to_string).collect()
    }

    /// The text of the `w:t` runs, `|` after each.
    fn runs_text(xml: &str) -> String {
        let mut out = String::new();
        for part in xml.split("<w:t xml:space=\"preserve\">").skip(1) {
            out.push_str(&part[..part.find("</w:t>").unwrap()]);
            out.push('|');
        }
        out
    }

    fn assert_in_order(haystack: &str, pieces: &[&str]) {
        let mut at = 0;
        for piece in pieces {
            let found = haystack[at..].find(piece).unwrap_or_else(|| panic!("{:?} not found after {}: {}", piece, at, haystack));
            at += found + piece.len();
        }
    }

    /// Every part parses, every footnote reference has its footnote, and the
    /// footnote parts are declared.
    fn check_package(docx: &[u8]) -> (String, Option<String>) {
        let document = read_part(docx, "word/document.xml").unwrap();
        xml_well_formed_check(&document);
        for name in ["word/styles.xml", "word/settings.xml", "word/fontTable.xml", "[Content_Types].xml", "word/_rels/document.xml.rels", "word/numbering.xml"] {
            xml_well_formed_check(&read_part(docx, name).unwrap());
        }
        let footnotes = read_part(docx, "word/footnotes.xml");
        let refs = document.matches("<w:footnoteReference ").count();
        match &footnotes {
            Some(f) => {
                xml_well_formed_check(f);
                let notes = f.matches("<w:footnote w:id=\"").count();
                assert_eq!(notes, refs, "one footnote per reference");
                for id in 1..=refs {
                    assert!(document.contains(&format!(r#"<w:footnoteReference w:id="{}"/>"#, id)));
                    assert!(f.contains(&format!(r#"<w:footnote w:id="{}">"#, id)));
                }
                assert!(f.contains(r#"<w:footnote w:type="separator" w:id="-1">"#));
                assert!(f.contains(r#"<w:footnote w:type="continuationSeparator" w:id="0">"#));
                let settings = read_part(docx, "word/settings.xml").unwrap();
                assert!(settings.contains(r#"<w:embedTrueTypeFonts/><w:footnotePr><w:footnote w:id="-1"/><w:footnote w:id="0"/></w:footnotePr>"#));
                assert!(read_part(docx, "[Content_Types].xml").unwrap().contains(r#"PartName="/word/footnotes.xml""#));
                assert!(read_part(docx, "word/_rels/document.xml.rels").unwrap().contains(r#"Target="footnotes.xml""#));
                let styles = read_part(docx, "word/styles.xml").unwrap();
                assert!(styles.contains(r#"w:styleId="FootnoteText""#));
                assert!(styles.contains(r#"w:styleId="FootnoteReference""#));
            }
            None => assert_eq!(refs, 0),
        }
        (document, footnotes)
    }

    fn font_table(docx: &[u8]) -> String {
        read_part(docx, "word/fontTable.xml").unwrap()
    }

    #[test]
    fn single_text_is_paragraphs_with_verse_lines_and_a_footnote() {
        let docx = sutta_export_docx(&single_doc()).unwrap();
        let (document, footnotes) = check_package(&docx);
        assert_in_order(
            &runs_text(&document),
            &["The Root of All Things|", "MN 1 · mn1/pli/ms|", "Text: Pāli|", "Mūlapariyāyasutta|", "One|", "Two|", "Three|", "A &lt;tag&gt; &amp; |", "italic|"],
        );
        // The text's h1 is a Heading 2 under the title.
        assert!(document.contains(r#"<w:pStyle w:val="Heading2"/></w:pPr><w:r><w:t xml:space="preserve">Mūlapariyāyasutta"#));
        // "One" and "Two" are one paragraph joined by a line break, without
        // space after it; "Three" is its own paragraph, indented two levels.
        assert!(document.contains(concat!(
            r#"<w:p><w:pPr><w:pStyle w:val="SuttaText0"/><w:spacing w:after="0" w:line="360" w:lineRule="auto"/></w:pPr>"#,
            r#"<w:r><w:t xml:space="preserve">One</w:t></w:r><w:r><w:rPr><w:rStyle w:val="FootnoteReference"/></w:rPr><w:footnoteReference w:id="1"/></w:r>"#,
            r#"<w:r><w:br/></w:r><w:r><w:t xml:space="preserve">Two</w:t></w:r></w:p>"#,
        )), "{}", document);
        assert!(document.contains(r#"<w:p><w:pPr><w:pStyle w:val="SuttaText0"/><w:ind w:left="720"/></w:pPr><w:r><w:t xml:space="preserve">Three</w:t></w:r></w:p>"#));
        assert!(document.contains(r#"<w:r><w:rPr><w:i/><w:iCs/></w:rPr><w:t xml:space="preserve">italic</w:t></w:r>"#));
        assert!(footnotes.unwrap().contains("Variant: other"));
    }

    #[test]
    fn lines_puts_each_texts_segment_in_column_order() {
        let d = doc(two_texts(), ExportBody::Aligned { layout: AlignedLayout::Lines, rows: aligned_rows() });
        let docx = sutta_export_docx(&d).unwrap();
        let (document, footnotes) = check_package(&docx);
        assert!(!document.contains("<w:tbl>"));
        assert_in_order(
            &runs_text(&document),
            &["Mūlapariyāya|", "The Root|", "1.1 |", "Evaṁ me sutaṁ|", "So I heard.|", "ekaṁ samayaṁ|", "Gāthā one|", "Gāthā two|", "Verse one|", "Verse two|"],
        );
        // The Pāli of a group has no space after it; the group's last
        // paragraph has the gap.
        assert!(document.contains(r#"<w:pStyle w:val="SuttaText0"/><w:spacing w:after="0" w:line="360" w:lineRule="auto"/></w:pPr><w:r><w:rPr><w:rStyle w:val="SuttaReference"/></w:rPr><w:t xml:space="preserve">1.1 </w:t>"#), "{}", document);
        assert!(document.contains(r#"<w:pStyle w:val="SuttaText1"/><w:spacing w:after="200" w:line="360" w:lineRule="auto"/></w:pPr><w:r><w:t xml:space="preserve">So I heard."#));
        // Two notes, one per text, numbered by Word through the document.
        let footnotes = footnotes.unwrap();
        assert_in_order(&runs_text(&footnotes), &["Variant: sutaṃ|", "A translator's note.|"]);
    }

    #[test]
    fn columns_is_a_table_row_per_segment() {
        let mut texts = two_texts();
        texts[1].style.bg = Some("#fff3e0".into());
        texts[1].style.ink = Some("#e65100".into());
        let d = doc(texts, ExportBody::Aligned { layout: AlignedLayout::Columns, rows: aligned_rows() });
        let docx = sutta_export_docx(&d).unwrap();
        let (document, _) = check_package(&docx);
        let table = &document[document.find("<w:tbl>").unwrap()..document.find("</w:tbl>").unwrap()];
        // A header row and one row per segment, two cells each.
        assert_eq!(table.matches("<w:tr>").count(), 1 + 4);
        assert_eq!(table.matches("<w:tc>").count(), 2 * 5);
        assert_eq!(table.matches("<w:tblHeader/>").count(), 1);
        assert!(!table.contains("<w:tblBorders>"));
        assert!(table.contains(r#"<w:gridCol w:w="5103"/><w:gridCol w:w="5103"/>"#));
        assert_in_order(&runs_text(table), &["Pāli|", "English — Sujato|", "Mūlapariyāya|", "The Root|", "Evaṁ me sutaṁ|", "So I heard.|", "ekaṁ samayaṁ|", "Gāthā one|", "Verse one|"]);
        // The English cells are shaded, the Pāli cells are not; the label
        // row is never shaded.
        assert_eq!(table.matches(r#"<w:shd w:val="clear" w:color="auto" w:fill="FFF3E0"/>"#).count(), 4);
        // A row without the English has an empty paragraph in its cell.
        assert!(table.contains(r#"<w:pStyle w:val="SuttaText1"/></w:pPr></w:p></w:tc>"#));
        // The colours are in the text's paragraph style.
        let styles = read_part(&docx, "word/styles.xml").unwrap();
        assert!(styles.contains(r#"w:styleId="SuttaText1"><w:name w:val="Sutta Text 2 (English — Sujato)"/>"#));
        assert!(styles.contains(r#"<w:color w:val="E65100"/>"#));
    }

    #[test]
    fn unaligned_texts_are_one_row_with_a_whole_text_per_cell() {
        let bodies = vec![
            vec![para(vec![t("Pāli one")]), para(vec![t("Pāli two")])],
            vec![para(vec![t("English one"), Inline::NoteRef(1)])],
        ];
        let d = doc(two_texts(), ExportBody::Unaligned(bodies));
        let docx = sutta_export_docx(&d).unwrap();
        let (document, _) = check_package(&docx);
        let table = &document[document.find("<w:tbl>").unwrap()..document.find("</w:tbl>").unwrap()];
        assert_eq!(table.matches("<w:tr>").count(), 2);
        assert_in_order(&runs_text(table), &["Pāli|", "English — Sujato|", "Pāli one|", "Pāli two|", "English one|"]);
    }

    #[test]
    fn only_the_font_styles_in_use_are_embedded() {
        // A serif text with italics: Crimson Pro regular and italic only.
        let docx = sutta_export_docx(&single_doc()).unwrap();
        let ft = font_table(&docx);
        assert!(ft.contains(r#"<w:font w:name="Crimson Pro">"#));
        assert!(!ft.contains("Source Sans 3"));
        assert!(!ft.contains("Sarabun"));
        let crimson = &ft[ft.find(r#"<w:font w:name="Crimson Pro">"#).unwrap()..];
        let crimson = &crimson[..crimson.find("</w:font>").unwrap()];
        assert!(crimson.contains("w:embedRegular") && crimson.contains("w:embedItalic"));
        assert!(!crimson.contains("w:embedBold"));
        // Abhaya Libre X 2 + Crimson Pro 2.
        let fonts = part_names(&docx).iter().filter(|n| n.starts_with("word/fonts/")).count();
        assert_eq!(fonts, 4);

        // A sans Pāli text in bold: Source Sans 3 regular and bold.
        let mut d = single_doc();
        d.texts[0].style.family = SuttaFontFamilyKind::Sans;
        d.texts[0].style.bold = true;
        let docx = sutta_export_docx(&d).unwrap();
        let ft = font_table(&docx);
        let sans = &ft[ft.find(r#"<w:font w:name="Source Sans 3">"#).unwrap()..];
        let sans = &sans[..sans.find("</w:font>").unwrap()];
        assert!(sans.contains(r#"<w:family w:val="swiss"/>"#));
        assert!(sans.contains("w:embedRegular") && sans.contains("w:embedBold") && sans.contains("w:embedBoldItalic"));
        assert!(!sans.contains("w:embedItalic"));
        let styles = read_part(&docx, "word/styles.xml").unwrap();
        assert!(styles.contains(r#"<w:rFonts w:ascii="Source Sans 3" w:hAnsi="Source Sans 3" w:cs="Source Sans 3"/><w:b/><w:bCs/>"#));
    }

    #[test]
    fn thai_script_runs_use_sarabun() {
        let mut d = single_doc();
        d.texts[0].thai_script = true;
        d.texts[0].language = "th".into();
        d.body = ExportBody::Single(vec![para(vec![t("เอวมฺเม สุตํ")])]);
        let docx = sutta_export_docx(&d).unwrap();
        let (document, _) = check_package(&docx);
        assert!(document.contains(r#"<w:rFonts w:ascii="Crimson Pro" w:hAnsi="Crimson Pro" w:cs="Sarabun"/><w:lang w:bidi="th-TH"/>"#));
        let ft = font_table(&docx);
        assert!(ft.contains(r#"<w:font w:name="Sarabun">"#));
        let styles = read_part(&docx, "word/styles.xml").unwrap();
        assert!(styles.contains(r#"w:cs="Sarabun""#));
    }

    #[test]
    fn text_sizes_and_line_heights_follow_the_style() {
        let mut d = single_doc();
        d.texts[0].style.size_percent = 80;
        d.texts[0].style.line_height_percent = 175;
        let docx = sutta_export_docx(&d).unwrap();
        let styles = read_part(&docx, "word/styles.xml").unwrap();
        assert!(styles.contains(r#"<w:spacing w:after="120" w:line="420" w:lineRule="auto"/>"#));
        assert!(styles.contains(r#"<w:sz w:val="16"/><w:szCs w:val="16"/>"#));
    }

    #[test]
    fn hex_colours() {
        assert_eq!(hex_colour("#e65100").as_deref(), Some("E65100"));
        assert_eq!(hex_colour(" #abc ").as_deref(), Some("AABBCC"));
        assert_eq!(hex_colour("red"), None);
        assert_eq!(hex_colour("#12345g"), None);
        assert_eq!(hex_colour("rgb(1,2,3)"), None);
    }

    #[test]
    fn xml_text_drops_control_characters() {
        assert_eq!(xml_text("a\u{1}b\nc & <d>"), "a b c &amp; &lt;d&gt;");
    }
}
