//! HTML, Markdown and Org-Mode writers for the sutta page export. They turn
//! the format-neutral [`SuttaExportDocument`] into one file each; the Word
//! writer is in `sutta_export_docx.rs`. See docs/sutta-page-export.md.
//!
//! The body, per layout:
//! - one text (Solo, "This text only", the Lines-mode drop): the text as one
//!   document;
//! - Lines: per segment, each text's part in column order, one group per
//!   segment. In Markdown and Org the translations are set in italics (their
//!   own italics stand upright, as nested `<em>` does); in HTML each text has
//!   its own style;
//! - Columns, and texts that cannot be aligned: the whole texts one after
//!   another, each under its label.
//!
//! Notes: HTML lists each text's notes after the text (after the whole body
//! in Lines), with back-links; Markdown and Org define every note at the end.
//! The labels carry each text's prefix (`fn-<prefix>-<n>`), so they stay
//! unique with several texts in one document.
//!
//! Verse lines: HTML writes one block per line with a left padding per level,
//! Markdown a hard line break (a trailing `\`) after each line and the indent
//! as non-breaking spaces (leading spaces would make a code block), and Org a
//! `#+begin_verse` block, which keeps line breaks and leading spaces.

use std::borrow::Cow;

use crate::app_settings::SuttaFontFamilyKind;
use crate::sutta_export::{
    aligned_text_blocks, inlines_are_verse, split_lines, AlignedLayout, AlignedSegment, Block, BlockKind,
    ExportBody, ExportNote, ExportText, Inline, NoteKind, SuttaExportDocument, TextStyle,
};
use crate::text_export::{escape_html, normalize, TextFormat};

/// Lets Org see an emphasis marker next to a letter, and keeps a line-start
/// character from being read as markup.
const ZWSP: char = '\u{200b}';
const NBSP: char = '\u{a0}';
/// Spaces (Org) or non-breaking spaces (Markdown) per verse indent level. The
/// page indents a level by 1em.
const INDENT_PER_LEVEL: usize = 2;
/// The page styles indent levels 1 to 8.
const MAX_INDENT_LEVEL: u32 = 8;

/// The export document in one of the text formats.
pub fn sutta_export_text(doc: &SuttaExportDocument, format: TextFormat) -> String {
    let out = match format {
        TextFormat::Html => html_document(doc),
        TextFormat::Markdown => text_document(doc, Markup::Markdown),
        TextFormat::OrgMode => text_document(doc, Markup::Org),
    };
    let mut out = normalize(&out);
    out.push('\n');
    out
}

// --- Shared ----------------------------------------------------------------

/// The body as the text formats and HTML lay it out.
enum Plan<'a> {
    Single(&'a [Block]),
    Lines(&'a [AlignedSegment]),
    /// Whole texts, in column order, each under its label.
    Sections(Vec<Cow<'a, [Block]>>),
}

fn plan(doc: &SuttaExportDocument) -> Plan<'_> {
    match &doc.body {
        ExportBody::Single(blocks) => Plan::Single(blocks),
        ExportBody::Aligned { layout: AlignedLayout::Lines, rows } => Plan::Lines(rows),
        ExportBody::Aligned { layout: AlignedLayout::Columns, rows } => Plan::Sections(
            (0..doc.texts.len()).map(|column| Cow::Owned(aligned_text_blocks(rows, column))).collect(),
        ),
        ExportBody::Unaligned(bodies) => Plan::Sections(bodies.iter().map(|b| Cow::Borrowed(b.as_slice())).collect()),
    }
}

/// The document title, and the lines under it: reference and uid, the texts,
/// and each licence line that is present.
pub(crate) fn header(doc: &SuttaExportDocument) -> (String, Vec<String>) {
    let title = if doc.title.trim().is_empty() { doc.uid.clone() } else { doc.title.trim().to_string() };
    let mut lines = Vec::new();
    if doc.reference.trim().is_empty() {
        lines.push(doc.uid.clone());
    } else {
        lines.push(format!("{} · {}", doc.reference.trim(), doc.uid));
    }
    let labels: Vec<&str> = doc.texts.iter().map(|t| t.label.as_str()).collect();
    match labels.len() {
        0 => {}
        1 => lines.push(format!("Text: {}", labels[0])),
        _ => lines.push(format!("Texts: {}", labels.join(", "))),
    }
    for text in &doc.texts {
        if let Some(licence) = &text.licence_line {
            if doc.texts.len() == 1 {
                lines.push(licence.clone());
            } else {
                lines.push(format!("{}: {}", text.label, licence));
            }
        }
    }
    (title, lines)
}

/// In Lines, which texts are set in italics: the translations, or every text
/// after the first when none is Pāli.
fn marked_columns(doc: &SuttaExportDocument) -> Vec<bool> {
    let any_pali = doc.texts.iter().any(|t| t.is_pali);
    doc.texts
        .iter()
        .enumerate()
        .map(|(i, t)| if any_pali { !t.is_pali } else { i > 0 })
        .collect()
}

fn note_label(prefix: &str, number: u32) -> String {
    if prefix.is_empty() { number.to_string() } else { format!("{}-{}", prefix, number) }
}

/// A Lines cell with the segment's reference in front of it, after a leading
/// indent marker so that the reference stays on the first line.
pub(crate) fn with_reference(cell: &[Inline], reference: Option<&String>) -> Vec<Inline> {
    let mut out = cell.to_vec();
    if let Some(reference) = reference {
        let at = if matches!(out.first(), Some(Inline::Line { .. })) { 1 } else { 0 };
        out.insert(at, Inline::Reference(reference.clone()));
    }
    out
}

/// The non-empty cells of a Lines row, with their column, the reference on
/// the first one.
pub(crate) fn row_cells(row: &AlignedSegment) -> Vec<(usize, Vec<Inline>)> {
    let mut first = true;
    let mut cells = Vec::new();
    for (column, cell) in row.cells.iter().enumerate() {
        if cell.is_empty() {
            continue;
        }
        let reference = if first { row.reference.as_ref() } else { None };
        first = false;
        cells.push((column, with_reference(cell, reference)));
    }
    cells
}

fn heading_level(level: u8, offset: u8) -> usize {
    level as usize + offset as usize
}

// --- Markdown and Org-Mode -------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Markup {
    Markdown,
    Org,
}

/// How one text's inlines are written.
#[derive(Debug, Clone, Copy)]
struct TextCtx<'a> {
    markup: Markup,
    note_prefix: &'a str,
    /// The text is told apart by italics (a translation in Lines): its own
    /// italics stand upright.
    marked: bool,
}

impl<'a> TextCtx<'a> {
    fn plain(markup: Markup) -> Self {
        TextCtx { markup, note_prefix: "", marked: false }
    }

    fn of(markup: Markup, text: &'a ExportText, marked: bool) -> Self {
        TextCtx { markup, note_prefix: &text.note_prefix, marked }
    }
}

/// Writes one line of Markdown or Org from inlines: emphasis, escaping, note
/// markers and references.
struct LineWriter<'a> {
    ctx: TextCtx<'a>,
    out: String,
    /// Nothing is written on the line yet: line-start markup is escaped.
    at_line_start: bool,
    /// Org: an emphasis marker was just closed, and Org reads it as one only
    /// when a space or punctuation follows.
    after_close: bool,
}

impl<'a> LineWriter<'a> {
    fn new(ctx: TextCtx<'a>, at_line_start: bool) -> Self {
        LineWriter { ctx, out: String::new(), at_line_start, after_close: false }
    }

    fn inlines(&mut self, inlines: &[Inline]) {
        for inline in inlines {
            match inline {
                Inline::Text { text, bold, italic } => self.text(text, *bold, *italic),
                // A line break where the context has only one line.
                Inline::Line { .. } => self.space(),
                Inline::NoteRef(number) => self.note_ref(*number),
                Inline::Reference(reference) => self.reference(reference),
            }
        }
    }

    fn finish(self) -> String {
        self.out.trim_end_matches(' ').to_string()
    }

    fn text(&mut self, text: &str, bold: bool, italic: bool) {
        let italic = italic != self.ctx.marked;
        let core = text.trim_matches(' ');
        if core.is_empty() {
            self.space();
            return;
        }
        if text.starts_with(' ') {
            self.space();
        }
        let escaped = self.escape(core);
        // Emphasis on punctuation alone shows nothing, and Markdown does not
        // open it between a letter and punctuation (`sutta*.*`).
        if (bold || italic) && core.chars().any(char::is_alphanumeric) {
            self.emphasis(&escaped, bold, italic);
        } else {
            self.raw(&escaped);
        }
        if text.ends_with(' ') {
            self.space();
        }
    }

    fn space(&mut self) {
        if !self.out.is_empty() && !self.out.ends_with(' ') {
            self.raw(" ");
        }
    }

    fn escape(&self, text: &str) -> String {
        match self.ctx.markup {
            Markup::Markdown => {
                let mut out = String::with_capacity(text.len());
                for c in text.chars() {
                    if matches!(c, '\\' | '*' | '_' | '[' | ']' | '#' | '`' | '<' | '~') {
                        out.push('\\');
                    }
                    out.push(c);
                }
                if self.at_line_start { markdown_escape_line_start(out) } else { out }
            }
            Markup::Org => {
                let out = text.replace("[fn:", &format!("[{}fn:", ZWSP));
                if self.at_line_start && org_line_start_is_markup(&out) {
                    format!("{}{}", ZWSP, out)
                } else {
                    out
                }
            }
        }
    }

    fn emphasis(&mut self, core: &str, bold: bool, italic: bool) {
        let (open, close) = match (self.ctx.markup, bold, italic) {
            (Markup::Markdown, true, true) => ("***", "***"),
            (Markup::Markdown, true, false) => ("**", "**"),
            (Markup::Markdown, false, _) => ("*", "*"),
            (Markup::Org, true, true) => ("*/", "/*"),
            (Markup::Org, true, false) => ("*", "*"),
            (Markup::Org, false, _) => ("/", "/"),
        };
        self.open_marker(open);
        self.out.push_str(core);
        self.close_marker(close);
    }

    fn open_marker(&mut self, open: &str) {
        let separate = match self.ctx.markup {
            // `**a***b*` would read as one run of delimiters.
            Markup::Markdown => self.out.ends_with('*'),
            // Org opens emphasis only after a space or one of `-('"{`.
            Markup::Org => match self.out.chars().last() {
                None => false,
                Some(c) => !(c.is_whitespace() || c == ZWSP || "-('\"{".contains(c)),
            },
        };
        if separate {
            self.out.push(ZWSP);
        }
        self.out.push_str(open);
        self.after_close = false;
        self.at_line_start = false;
    }

    fn close_marker(&mut self, close: &str) {
        self.out.push_str(close);
        self.after_close = self.ctx.markup == Markup::Org;
    }

    fn raw(&mut self, s: &str) {
        let Some(first) = s.chars().next() else { return };
        if self.after_close {
            // Org closes emphasis only before a space or one of these.
            if !(first.is_whitespace() || "-.,;:!?'\")}[\\".contains(first)) {
                self.out.push(ZWSP);
            }
            self.after_close = false;
        }
        self.out.push_str(s);
        self.at_line_start = false;
    }

    fn note_ref(&mut self, number: u32) {
        let label = note_label(self.ctx.note_prefix, number);
        match self.ctx.markup {
            Markup::Markdown => self.raw(&format!("[^{}]", label)),
            Markup::Org => {
                // At column 0, `[fn:…]` would start a definition.
                if self.at_line_start {
                    self.out.push(ZWSP);
                }
                self.raw(&format!("[fn:{}]", label));
            }
        }
    }

    fn reference(&mut self, reference: &str) {
        self.space();
        match self.ctx.markup {
            Markup::Markdown => self.raw(&format!("`{}`", reference)),
            Markup::Org => {
                self.open_marker("~");
                self.out.push_str(reference);
                self.close_marker("~");
            }
        }
        self.raw(" ");
    }
}

/// A line-start `-`, `+`, `=`, `>` or `N.` / `N)` would make a list, a
/// heading underline or a quote.
fn markdown_escape_line_start(text: String) -> String {
    match text.chars().next() {
        Some('-' | '+' | '=' | '>') => format!("\\{}", text),
        Some(c) if c.is_ascii_digit() => {
            let digits = text.bytes().take_while(u8::is_ascii_digit).count();
            if matches!(text[digits..].chars().next(), Some('.' | ')')) {
                format!("{}\\{}", &text[..digits], &text[digits..])
            } else {
                text
            }
        }
        _ => text,
    }
}

/// A line-start `*` (heading), `#` (keyword, comment), `-` / `+` / `N.` /
/// `N)` (list), `|` (table) or `:` (fixed width).
fn org_line_start_is_markup(text: &str) -> bool {
    match text.chars().next() {
        Some('*' | '#' | '-' | '+' | '|' | ':') => true,
        Some(c) if c.is_ascii_digit() => {
            let digits = text.bytes().take_while(u8::is_ascii_digit).count();
            matches!(text[digits..].chars().next(), Some('.' | ')'))
        }
        _ => false,
    }
}

fn line_text(ctx: TextCtx, inlines: &[Inline], at_line_start: bool) -> String {
    let mut writer = LineWriter::new(ctx, at_line_start);
    writer.inlines(inlines);
    writer.finish()
}

fn text_heading(markup: Markup, level: usize, content: &str) -> String {
    match markup {
        Markup::Markdown => format!("{} {}", "#".repeat(level.clamp(1, 6)), content),
        Markup::Org => format!("{} {}", "*".repeat(level.max(1)), content),
    }
}

/// The separator between the lines of one paragraph or list item.
fn hard_break(markup: Markup, continuation_indent: &str) -> String {
    match markup {
        Markup::Markdown => format!("\\\n{}", continuation_indent),
        Markup::Org => format!(" \\\\\n{}", continuation_indent),
    }
}

fn indent(markup: Markup, level: u32) -> String {
    let c = match markup {
        Markup::Markdown => NBSP,
        Markup::Org => ' ',
    };
    std::iter::repeat_n(c, level as usize * INDENT_PER_LEVEL).collect()
}

/// Verse lines: hard breaks in Markdown, a verse block in Org.
fn text_verse(ctx: TextCtx, cells: &[&[Inline]]) -> String {
    let lines: Vec<String> = cells
        .iter()
        .flat_map(|cell| split_lines(cell))
        .map(|line| format!("{}{}", indent(ctx.markup, line.indent), line_text(ctx, line.inlines, true)))
        .collect();
    match ctx.markup {
        Markup::Markdown => lines.join(&hard_break(Markup::Markdown, "")),
        Markup::Org => format!("#+begin_verse\n{}\n#+end_verse", lines.join("\n")),
    }
}

fn text_quote(markup: Markup, body: &str) -> String {
    match markup {
        Markup::Markdown => body
            .split('\n')
            .map(|line| if line.is_empty() { ">".to_string() } else { format!("> {}", line) })
            .collect::<Vec<_>>()
            .join("\n"),
        Markup::Org => format!("#+begin_quote\n{}\n#+end_quote", body),
    }
}

fn text_block(block: &Block, ctx: TextCtx, heading_offset: u8) -> String {
    let markup = ctx.markup;
    let body = match block.kind {
        BlockKind::Heading(level) => {
            text_heading(markup, heading_level(level, heading_offset), &line_text(ctx, &block.inlines, false))
        }
        BlockKind::ListItem => {
            let lines: Vec<String> = block.lines().iter().map(|l| line_text(ctx, l.inlines, true)).collect();
            format!("- {}", lines.join(&hard_break(markup, "  ")))
        }
        BlockKind::Paragraph => {
            if block.is_verse() {
                text_verse(ctx, &[&block.inlines])
            } else {
                line_text(ctx, &block.inlines, true)
            }
        }
    };
    if block.quote { text_quote(markup, &body) } else { body }
}

fn text_blocks(blocks: &[Block], ctx: TextCtx, heading_offset: u8, parts: &mut Vec<String>) {
    for block in blocks {
        let out = text_block(block, ctx, heading_offset);
        if !out.trim().is_empty() {
            parts.push(out);
        }
    }
}

/// One segment group of Lines: each text's part, in column order.
fn text_lines_group(row: &AlignedSegment, ctxs: &[TextCtx], heading_offset: u8) -> String {
    let cells = row_cells(row);
    let Some(&(first_column, _)) = cells.first() else { return String::new() };
    let markup = ctxs[first_column].markup;
    if let BlockKind::Heading(level) = row.kind {
        return cells
            .iter()
            .map(|(column, cell)| {
                text_heading(markup, heading_level(level, heading_offset), &line_text(ctxs[*column], cell, false))
            })
            .collect::<Vec<_>>()
            .join("\n");
    }
    let verse = cells.iter().any(|(_, cell)| inlines_are_verse(cell));
    if verse && markup == Markup::Org {
        let lines: Vec<String> = cells
            .iter()
            .flat_map(|(column, cell)| {
                let ctx = ctxs[*column];
                split_lines(cell)
                    .into_iter()
                    .map(move |line| format!("{}{}", indent(markup, line.indent), line_text(ctx, line.inlines, true)))
                    .collect::<Vec<_>>()
            })
            .collect();
        return format!("#+begin_verse\n{}\n#+end_verse", lines.join("\n"));
    }
    let lines: Vec<String> = cells
        .iter()
        .flat_map(|(column, cell)| {
            let ctx = ctxs[*column];
            split_lines(cell)
                .into_iter()
                .map(move |line| format!("{}{}", indent(markup, line.indent), line_text(ctx, line.inlines, true)))
                .collect::<Vec<_>>()
        })
        .collect();
    lines.join(&hard_break(markup, ""))
}

fn text_note(ctx: TextCtx, note: &ExportNote) -> String {
    let label = note_label(ctx.note_prefix, note.number);
    let content = line_text(ctx, &note.inlines, false);
    match ctx.markup {
        Markup::Markdown => format!("[^{}]: {}", label, content),
        Markup::Org => format!("[fn:{}] {}", label, content),
    }
}

fn text_document(doc: &SuttaExportDocument, markup: Markup) -> String {
    let mut parts: Vec<String> = Vec::new();
    let plain = TextCtx::plain(markup);

    let (title, meta) = header(doc);
    parts.push(text_heading(markup, 1, &line_text(plain, &[Inline::text(&title)], false)));
    for line in &meta {
        parts.push(line_text(plain, &[Inline::text(line)], true));
    }

    match plan(doc) {
        Plan::Single(blocks) => {
            if let Some(text) = doc.texts.first() {
                text_blocks(blocks, TextCtx::of(markup, text, false), 1, &mut parts);
            }
        }
        Plan::Lines(rows) => {
            let marked = marked_columns(doc);
            let ctxs: Vec<TextCtx> =
                doc.texts.iter().zip(&marked).map(|(t, m)| TextCtx::of(markup, t, *m)).collect();
            for (text, ctx) in doc.texts.iter().zip(&ctxs) {
                text_blocks(&text.introduction, *ctx, 1, &mut parts);
            }
            for row in rows {
                let group = text_lines_group(row, &ctxs, 1);
                if !group.trim().is_empty() {
                    parts.push(group);
                }
            }
        }
        Plan::Sections(bodies) => {
            for (text, blocks) in doc.texts.iter().zip(&bodies) {
                let ctx = TextCtx::of(markup, text, false);
                parts.push(text_heading(markup, 2, &line_text(plain, &[Inline::text(&text.label)], false)));
                text_blocks(&text.introduction, ctx, 2, &mut parts);
                text_blocks(blocks, ctx, 2, &mut parts);
            }
        }
    }

    text_blocks(&doc.footer, plain, 1, &mut parts);

    let definitions: Vec<String> = doc
        .texts
        .iter()
        .filter(|t| !t.notes.is_empty())
        .map(|t| {
            let ctx = TextCtx::of(markup, t, false);
            t.notes.iter().map(|n| text_note(ctx, n)).collect::<Vec<_>>().join("\n")
        })
        .collect();
    if !definitions.is_empty() {
        if markup == Markup::Org {
            parts.push("* Footnotes".to_string());
        }
        parts.push(definitions.join("\n\n"));
    }

    parts.join("\n\n")
}

// --- HTML ------------------------------------------------------------------

fn escape_attr(text: &str) -> String {
    escape_html(text).replace('"', "&quot;")
}

fn html_inlines(inlines: &[Inline], note_prefix: &str) -> String {
    let mut out = String::new();
    for inline in inlines {
        match inline {
            Inline::Text { text, bold, italic } => {
                let mut s = escape_html(text);
                if *italic {
                    s = format!("<i>{}</i>", s);
                }
                if *bold {
                    s = format!("<b>{}</b>", s);
                }
                out.push_str(&s);
            }
            Inline::Line { .. } => out.push_str("<br>\n"),
            Inline::NoteRef(number) => {
                let label = escape_attr(&note_label(note_prefix, *number));
                out.push_str(&format!(
                    "<sup class=\"fn-ref\"><a id=\"fr-{0}\" href=\"#fn-{0}\">{1}</a></sup>",
                    label, number
                ));
            }
            Inline::Reference(reference) => {
                out.push_str(&format!("<span class=\"ref\">{}</span> ", escape_html(reference)));
            }
        }
    }
    out
}

/// A block's content: one `span.line` per verse line, or the inlines.
fn html_content(inlines: &[Inline], note_prefix: &str) -> String {
    if !inlines_are_verse(inlines) {
        return html_inlines(inlines, note_prefix);
    }
    split_lines(inlines)
        .iter()
        .map(|line| {
            let level = line.indent.min(MAX_INDENT_LEVEL);
            let class = if level > 0 { format!("line ind-{}", level) } else { "line".to_string() };
            format!("<span class=\"{}\">{}</span>", class, html_inlines(line.inlines, note_prefix))
        })
        .collect::<Vec<_>>()
        .join("\n")
}

fn html_tag(kind: BlockKind, heading_offset: u8) -> String {
    match kind {
        BlockKind::Heading(level) => format!("h{}", heading_level(level, heading_offset).clamp(1, 6)),
        BlockKind::ListItem => "li".to_string(),
        BlockKind::Paragraph => "p".to_string(),
    }
}

fn html_blocks(blocks: &[Block], note_prefix: &str, heading_offset: u8) -> String {
    let mut out = String::new();
    let mut in_list = false;
    for block in blocks {
        let is_item = block.kind == BlockKind::ListItem;
        if is_item && !in_list {
            out.push_str("<ul>\n");
        } else if !is_item && in_list {
            out.push_str("</ul>\n");
        }
        in_list = is_item;
        let tag = html_tag(block.kind, heading_offset);
        let class = if block.quote { " class=\"quote\"" } else { "" };
        out.push_str(&format!("<{0}{1}>{2}</{0}>\n", tag, class, html_content(&block.inlines, note_prefix)));
    }
    if in_list {
        out.push_str("</ul>\n");
    }
    out
}

fn html_lines_group(row: &AlignedSegment, texts: &[ExportText], heading_offset: u8) -> String {
    let cells = row_cells(row);
    if cells.is_empty() {
        return String::new();
    }
    let tag = match row.kind {
        BlockKind::Heading(_) => html_tag(row.kind, heading_offset),
        _ => "p".to_string(),
    };
    let mut out = format!("<div class=\"seg{}\">\n", if row.quote { " quote" } else { "" });
    for (column, cell) in &cells {
        out.push_str(&format!(
            "<{0} class=\"text text-{1}\">{2}</{0}>\n",
            tag,
            column,
            html_content(cell, &texts[*column].note_prefix)
        ));
    }
    out.push_str("</div>\n");
    out
}

fn html_notes(text: &ExportText, heading_tag: &str, heading: &str) -> String {
    if text.notes.is_empty() {
        return String::new();
    }
    let mut out = format!(
        "<section class=\"notes\">\n<{0}>{1}</{0}>\n<ol>\n",
        heading_tag,
        escape_html(heading)
    );
    for note in &text.notes {
        let label = escape_attr(&note_label(&text.note_prefix, note.number));
        let class = match note.kind {
            NoteKind::Note => "note",
            NoteKind::EditorNote => "note editor-note",
            NoteKind::Variant => "note variant",
        };
        out.push_str(&format!(
            "<li id=\"fn-{0}\" value=\"{1}\" class=\"{2}\">{3} <a class=\"fn-back\" href=\"#fr-{0}\" aria-label=\"Back to the text\">↩\u{fe0e}</a></li>\n",
            label,
            note.number,
            class,
            html_inlines(&note.inlines, &text.note_prefix)
        ));
    }
    out.push_str("</ol>\n</section>\n");
    out
}

fn font_stack(kind: SuttaFontFamilyKind, thai: bool) -> String {
    let (named, generic) = match kind {
        SuttaFontFamilyKind::Serif => ("\"Crimson Pro SSP\", \"Crimson Pro\"", "serif"),
        SuttaFontFamilyKind::Sans => ("\"Source Sans 3 SSP\", \"Source Sans 3\"", "sans-serif"),
    };
    if thai {
        format!("{}, \"Sarabun\", {}", named, generic)
    } else {
        format!("{}, {}", named, generic)
    }
}

/// A colour value safe to put in the style block, or `None`.
fn css_colour(value: &str) -> Option<&str> {
    let value = value.trim();
    let safe = !value.is_empty() && value.chars().all(|c| c.is_ascii_alphanumeric() || "#(),.% ".contains(c));
    safe.then_some(value)
}

fn text_css(index: usize, style: &TextStyle, thai: bool) -> String {
    let mut rules = vec![
        format!("font-family: {};", font_stack(style.family, thai)),
        format!("font-size: {}%;", style.size_percent),
        format!("line-height: {};", style.line_height_percent as f64 / 100.0),
    ];
    if style.bold {
        rules.push("font-weight: bold;".to_string());
    }
    if style.italic {
        rules.push("font-style: italic;".to_string());
    }
    if let Some(ink) = style.ink.as_deref().and_then(css_colour) {
        rules.push(format!("color: {};", ink));
    }
    if let Some(bg) = style.bg.as_deref().and_then(css_colour) {
        rules.push(format!("background-color: {};", bg));
        rules.push("padding: 0.1em 0.4em;".to_string());
    }
    format!("        .text-{} {{ {} }}\n", index, rules.join(" "))
}

/// The document's own small style block: fonts named, not embedded.
fn html_style(doc: &SuttaExportDocument) -> String {
    let mut css = String::new();
    css.push_str(&format!(
        "        body {{ font-family: {}; line-height: 1.5; }}\n",
        font_stack(SuttaFontFamilyKind::Serif, doc.has_thai_script())
    ));
    css.push_str("        .meta { color: #555555; margin: 0.2em 0; }\n");
    css.push_str("        .ref { font-size: 0.75em; color: #777777; }\n");
    css.push_str("        .line { display: block; padding-left: 2em; text-indent: -2em; }\n");
    for level in 1..=MAX_INDENT_LEVEL {
        css.push_str(&format!("        .line.ind-{} {{ padding-left: {}em; }}\n", level, 2 + level));
    }
    css.push_str("        .seg { margin: 0 0 1em; }\n");
    css.push_str("        .seg > * { margin: 0; }\n");
    css.push_str("        .quote { margin-left: 2em; }\n");
    css.push_str("        .label { border-bottom: 1px solid #cccccc; }\n");
    css.push_str("        .notes { font-size: 0.9em; }\n");
    css.push_str("        .fn-back { text-decoration: none; }\n");
    for (index, text) in doc.texts.iter().enumerate() {
        css.push_str(&text_css(index, &text.style, text.thai_script));
    }
    css
}

fn html_document(doc: &SuttaExportDocument) -> String {
    let (title, meta) = header(doc);
    let mut body = String::new();

    body.push_str(&format!("<header>\n<h1>{}</h1>\n", escape_html(&title)));
    for line in &meta {
        body.push_str(&format!("<p class=\"meta\">{}</p>\n", escape_html(line)));
    }
    body.push_str("</header>\n");

    let several = doc.texts.len() > 1;
    match plan(doc) {
        Plan::Single(blocks) => {
            if let Some(text) = doc.texts.first() {
                body.push_str(&format!(
                    "<div class=\"text text-0\">\n{}</div>\n",
                    html_blocks(blocks, &text.note_prefix, 1)
                ));
                body.push_str(&html_notes(text, "h2", "Notes"));
            }
        }
        Plan::Lines(rows) => {
            for (index, text) in doc.texts.iter().enumerate() {
                if !text.introduction.is_empty() {
                    body.push_str(&format!(
                        "<div class=\"text text-{}\">\n{}</div>\n",
                        index,
                        html_blocks(&text.introduction, &text.note_prefix, 1)
                    ));
                }
            }
            for row in rows {
                body.push_str(&html_lines_group(row, &doc.texts, 1));
            }
            for text in &doc.texts {
                let heading = if several { format!("Notes — {}", text.label) } else { "Notes".to_string() };
                body.push_str(&html_notes(text, "h2", &heading));
            }
        }
        Plan::Sections(bodies) => {
            for (index, (text, blocks)) in doc.texts.iter().zip(&bodies).enumerate() {
                body.push_str(&format!(
                    "<section>\n<h2 class=\"label\">{}</h2>\n<div class=\"text text-{}\">\n{}{}</div>\n",
                    escape_html(&text.label),
                    index,
                    html_blocks(&text.introduction, &text.note_prefix, 2),
                    html_blocks(blocks, &text.note_prefix, 2)
                ));
                body.push_str(&html_notes(text, "h3", "Notes"));
                body.push_str("</section>\n");
            }
        }
    }

    if !doc.footer.is_empty() {
        body.push_str(&format!("<footer>\n{}</footer>\n", html_blocks(&doc.footer, "", 1)));
    }

    format!(
        concat!(
            "<!doctype html>\n<html>\n<head>\n",
            "    <meta charset=\"utf-8\">\n",
            "    <meta http-equiv=\"x-ua-compatible\" content=\"ie=edge\">\n",
            "    <title>{}</title>\n",
            "    <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n",
            "    <style>\n{}    </style>\n",
            "</head>\n<body>\n{}</body>\n</html>"
        ),
        escape_html(&title),
        html_style(doc),
        body
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t(text: &str) -> Inline {
        Inline::text(text)
    }

    fn i(text: &str) -> Inline {
        Inline::Text { text: text.to_string(), bold: false, italic: true }
    }

    fn b(text: &str) -> Inline {
        Inline::Text { text: text.to_string(), bold: true, italic: false }
    }

    fn para(inlines: Vec<Inline>) -> Block {
        Block { kind: BlockKind::Paragraph, quote: false, inlines }
    }

    fn heading(level: u8, text: &str) -> Block {
        Block { kind: BlockKind::Heading(level), quote: false, inlines: vec![t(text)] }
    }

    fn note(number: u32, kind: NoteKind, text: &str) -> ExportNote {
        ExportNote { number, kind, inlines: vec![t(text)] }
    }

    fn style() -> TextStyle {
        TextStyle {
            family: SuttaFontFamilyKind::Serif,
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
            style: style(),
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

    /// One text: a heading, a verse with a note, markup characters, and
    /// text that starts like markup.
    fn single_doc() -> SuttaExportDocument {
        let blocks = vec![
            heading(1, "Mūlapariyāyasutta"),
            heading(2, "1. The Pairs"),
            para(vec![
                t("One"),
                Inline::NoteRef(1),
                Inline::Line { indent: 2 },
                t("Two"),
                Inline::Line { indent: 0 },
                t("Three"),
            ]),
            para(vec![t("A *star* [x] #1 `c` _u_ <b> & back\\slash.")]),
            para(vec![t("1. Not a list")]),
            para(vec![t("- not a bullet")]),
            para(vec![t("* not a heading [fn:x]")]),
            para(vec![t("#+title: not a keyword")]),
        ];
        doc(
            vec![text("mn1/pli/ms", "Pāli", vec![note(1, NoteKind::Variant, "Variant: other")])],
            ExportBody::Single(blocks),
        )
    }

    /// Two texts, aligned: a heading row, a prose row with a reference, a
    /// row only the Pāli has, and a verse row.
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
            vec![vec![t("Evaṁ me sutaṁ"), Inline::NoteRef(1)], vec![t("So I heard the "), i("sutta"), t("."), Inline::NoteRef(1)]],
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
        let mut en = text("mn1/en/sujato", "English — Sujato", vec![note(1, NoteKind::Note, "A translator's note.")]);
        en.licence_line = Some("© Sujato · Licence: CC0".into());
        vec![text("mn1/pli/ms", "Pāli", vec![note(1, NoteKind::Variant, "Variant: sutaṃ")]), en]
    }

    fn lines_doc() -> SuttaExportDocument {
        doc(two_texts(), ExportBody::Aligned { layout: AlignedLayout::Lines, rows: aligned_rows() })
    }

    fn columns_doc() -> SuttaExportDocument {
        doc(two_texts(), ExportBody::Aligned { layout: AlignedLayout::Columns, rows: aligned_rows() })
    }

    fn markdown(doc: &SuttaExportDocument) -> String {
        sutta_export_text(doc, TextFormat::Markdown)
    }

    fn org(doc: &SuttaExportDocument) -> String {
        sutta_export_text(doc, TextFormat::OrgMode)
    }

    fn html(doc: &SuttaExportDocument) -> String {
        sutta_export_text(doc, TextFormat::Html)
    }

    /// Every footnote label occurs twice: the marker and the definition.
    fn assert_labels_resolve(out: &str, open: &str, labels: &[&str]) {
        for label in labels {
            let needle = format!("{}{}]", open, label);
            assert_eq!(out.matches(&needle).count(), 2, "{} in:\n{}", needle, out);
        }
    }

    #[test]
    fn markdown_single_text() {
        let out = markdown(&single_doc());
        assert!(out.starts_with("# The Root of All Things\n\nMN 1 · mn1/pli/ms\n\nText: Pāli\n\n## Mūlapariyāyasutta\n\n"), "{}", out);
        let nb = NBSP.to_string().repeat(4);
        assert!(out.contains(&format!("One[^mn1-pli-ms-1]\\\n{}Two\\\nThree\n", nb)), "{}", out);
        assert!(out.contains("A \\*star\\* \\[x\\] \\#1 \\`c\\` \\_u\\_ \\<b> & back\\\\slash."), "{}", out);
        assert!(out.contains("\n1\\. Not a list\n"));
        assert!(out.contains("\n### 1. The Pairs\n"), "a heading's text is not a line start: {}", out);
        assert!(out.contains("\n\\- not a bullet\n"));
        assert!(out.ends_with("[^mn1-pli-ms-1]: Variant: other\n"), "{}", out);
        assert_labels_resolve(&out, "[^", &["mn1-pli-ms-1"]);
        assert!(!out.lines().any(|l| l.starts_with("    ")), "no line is a code block");
    }

    #[test]
    fn orgmode_single_text() {
        let out = org(&single_doc());
        assert!(out.starts_with("* The Root of All Things\n\nMN 1 · mn1/pli/ms\n\nText: Pāli\n\n** Mūlapariyāyasutta\n\n"), "{}", out);
        assert!(out.contains("#+begin_verse\nOne[fn:mn1-pli-ms-1]\n    Two\nThree\n#+end_verse"), "{}", out);
        assert!(out.contains(&format!("\n{}* not a heading [{}fn:x]\n", ZWSP, ZWSP)), "{}", out);
        assert!(out.contains(&format!("\n{}#+title: not a keyword", ZWSP)));
        assert!(out.contains(&format!("\n{}1. Not a list", ZWSP)));
        assert!(out.contains("\n*** 1. The Pairs\n"), "{}", out);
        assert!(out.ends_with("* Footnotes\n\n[fn:mn1-pli-ms-1] Variant: other\n"), "{}", out);
        assert_labels_resolve(&out, "[fn:", &["mn1-pli-ms-1"]);
    }

    #[test]
    fn emphasis_next_to_letters() {
        let inlines = [t("the "), i("sutta"), t("s and "), b("bold"), i("it"), t(".")];
        assert_eq!(
            line_text(TextCtx::plain(Markup::Markdown), &inlines, true),
            format!("the *sutta*s and **bold**{}*it*.", ZWSP)
        );
        assert_eq!(
            line_text(TextCtx::plain(Markup::Org), &inlines, true),
            format!("the /sutta/{0}s and *bold*{0}/it/.", ZWSP)
        );
        let quoted = [t("“"), i("Evaṁ"), t("”")];
        assert_eq!(line_text(TextCtx::plain(Markup::Org), &quoted, true), format!("“{0}/Evaṁ/{0}”", ZWSP));
    }

    #[test]
    fn markdown_lines_alternate_segment_by_segment() {
        let out = markdown(&lines_doc());
        assert!(out.contains("\n## Mūlapariyāya\n## *The Root*\n"), "{}", out);
        assert!(
            out.contains("\n`1.1` Evaṁ me sutaṁ[^mn1-pli-ms-1]\\\n*So I heard the* sutta.[^mn1-en-sujato-1]\n\nekaṁ samayaṁ\n\n"),
            "{}",
            out
        );
        let nb = NBSP.to_string().repeat(2);
        assert!(out.contains(&format!("Gāthā one\\\n{0}Gāthā two\\\n*Verse one*\\\n{0}*Verse two*", nb)), "{}", out);
        assert!(out.contains("Texts: Pāli, English — Sujato\n\nEnglish — Sujato: © Sujato · Licence: CC0\n"));
        assert_labels_resolve(&out, "[^", &["mn1-pli-ms-1", "mn1-en-sujato-1"]);
    }

    #[test]
    fn orgmode_lines_alternate_segment_by_segment() {
        let out = org(&lines_doc());
        assert!(out.contains("\n** Mūlapariyāya\n** /The Root/\n"), "{}", out);
        assert!(
            out.contains("\n~1.1~ Evaṁ me sutaṁ[fn:mn1-pli-ms-1] \\\\\n/So I heard the/ sutta.[fn:mn1-en-sujato-1]\n"),
            "{}",
            out
        );
        assert!(out.contains("#+begin_verse\nGāthā one\n  Gāthā two\n/Verse one/\n  /Verse two/\n#+end_verse"), "{}", out);
        assert_labels_resolve(&out, "[fn:", &["mn1-pli-ms-1", "mn1-en-sujato-1"]);
    }

    #[test]
    fn columns_in_the_text_formats_are_whole_texts_under_labels() {
        let out = markdown(&columns_doc());
        let pali = out.find("\n## Pāli\n").expect("the Pāli label");
        let english = out.find("\n## English — Sujato\n").expect("the English label");
        assert!(pali < english);
        assert!(out.contains("\n### Mūlapariyāya\n\n`1.1` Evaṁ me sutaṁ[^mn1-pli-ms-1] ekaṁ samayaṁ\n"), "{}", out);
        assert!(out.contains("\n### The Root\n\n`1.1` So I heard the *sutta*.[^mn1-en-sujato-1]\n"), "the texts are not marked: {}", out);
        assert_labels_resolve(&out, "[^", &["mn1-pli-ms-1", "mn1-en-sujato-1"]);

        let out = org(&columns_doc());
        assert!(out.contains("\n** Pāli\n\n*** Mūlapariyāya\n"), "{}", out);
        assert!(out.contains("\n** English — Sujato\n\n*** The Root\n"), "{}", out);
    }

    #[test]
    fn unaligned_texts_are_whole_texts_under_labels() {
        let bodies = vec![
            vec![para(vec![t("Evaṁ me sutaṁ"), Inline::NoteRef(1)])],
            vec![heading(2, "The Discourse"), para(vec![t("Thus have I heard."), Inline::NoteRef(1)])],
        ];
        let d = doc(two_texts(), ExportBody::Unaligned(bodies));
        let out = markdown(&d);
        assert!(out.contains("## Pāli\n\nEvaṁ me sutaṁ[^mn1-pli-ms-1]\n\n## English — Sujato\n\n#### The Discourse\n\nThus have I heard.[^mn1-en-sujato-1]"), "{}", out);
        let out = html(&d);
        assert!(out.contains("<section>\n<h2 class=\"label\">English — Sujato</h2>\n<div class=\"text text-1\">\n<h4>The Discourse</h4>"), "{}", out);
        assert!(out.contains("<h3>Notes</h3>"));
    }

    #[test]
    fn html_single_text() {
        let out = html(&single_doc());
        assert!(out.starts_with("<!doctype html>\n<html>\n<head>\n    <meta charset=\"utf-8\">"));
        assert!(out.contains("<title>The Root of All Things</title>"));
        assert!(out.contains("<h1>The Root of All Things</h1>\n<p class=\"meta\">MN 1 · mn1/pli/ms</p>"));
        assert!(out.contains("<div class=\"text text-0\">\n<h2>Mūlapariyāyasutta</h2>"), "{}", out);
        assert!(out.contains(
            "<p><span class=\"line\">One<sup class=\"fn-ref\"><a id=\"fr-mn1-pli-ms-1\" href=\"#fn-mn1-pli-ms-1\">1</a></sup></span>\n\
             <span class=\"line ind-2\">Two</span>\n<span class=\"line\">Three</span></p>"
        ), "{}", out);
        assert!(out.contains("A *star* [x] #1 `c` _u_ &lt;b&gt; &amp; back\\slash."));
        assert!(out.contains("<li id=\"fn-mn1-pli-ms-1\" value=\"1\" class=\"note variant\">Variant: other <a class=\"fn-back\" href=\"#fr-mn1-pli-ms-1\""));
        assert!(out.contains(".line.ind-2 { padding-left: 4em; }"));
        assert!(out.contains("body { font-family: \"Crimson Pro SSP\", \"Crimson Pro\", serif;"));
        assert!(!out.contains("://"), "the file opens offline");
        assert!(!out.contains("<link") && !out.contains("<script") && !out.contains("@font-face"));
    }

    #[test]
    fn html_lines_and_styles() {
        let mut d = lines_doc();
        d.texts[0].style = TextStyle {
            family: SuttaFontFamilyKind::Sans,
            size_percent: 80,
            line_height_percent: 140,
            bold: true,
            italic: false,
            ink: Some("#112233".into()),
            bg: Some("red; } body { display: none".into()),
        };
        d.texts[1].thai_script = true;
        let out = html(&d);
        assert!(out.contains(
            ".text-0 { font-family: \"Source Sans 3 SSP\", \"Source Sans 3\", sans-serif; font-size: 80%; line-height: 1.4; font-weight: bold; color: #112233; }"
        ), "{}", out);
        assert!(out.contains(".text-1 { font-family: \"Crimson Pro SSP\", \"Crimson Pro\", \"Sarabun\", serif;"), "{}", out);
        assert!(!out.contains("display: none"), "an unsafe colour is left out");
        assert!(out.contains(
            "<div class=\"seg\">\n<p class=\"text text-0\"><span class=\"ref\">1.1</span> Evaṁ me sutaṁ<sup"
        ), "{}", out);
        assert!(out.contains("<p class=\"text text-1\">So I heard the <i>sutta</i>.<sup"), "{}", out);
        assert!(out.contains("<div class=\"seg\">\n<h2 class=\"text text-0\">Mūlapariyāya</h2>\n<h2 class=\"text text-1\">The Root</h2>\n</div>"));
        assert!(out.contains("<h2>Notes — Pāli</h2>") && out.contains("<h2>Notes — English — Sujato</h2>"));
        for label in ["mn1-pli-ms-1", "mn1-en-sujato-1"] {
            assert_eq!(out.matches(&format!("href=\"#fn-{}\"", label)).count(), 1);
            assert_eq!(out.matches(&format!("id=\"fn-{}\"", label)).count(), 1);
            assert_eq!(out.matches(&format!("href=\"#fr-{}\"", label)).count(), 1);
            assert_eq!(out.matches(&format!("id=\"fr-{}\"", label)).count(), 1);
        }
    }

    #[test]
    fn the_footer_is_written_once_at_the_end() {
        let mut d = columns_doc();
        d.footer = vec![para(vec![t("This translation was produced by AI.")])];
        for format in [TextFormat::Html, TextFormat::Markdown, TextFormat::OrgMode] {
            let out = sutta_export_text(&d, format);
            assert_eq!(out.matches("produced by AI").count(), 1, "{:?}", format);
        }
    }

    #[test]
    fn quotes_and_list_items() {
        let blocks = vec![
            Block { kind: BlockKind::Paragraph, quote: true, inlines: vec![t("Line one"), Inline::Line { indent: 0 }, t("Line two")] },
            Block { kind: BlockKind::ListItem, quote: false, inlines: vec![t("2. Item")] },
        ];
        let d = doc(vec![text("mn1/pli/ms", "Pāli", vec![])], ExportBody::Single(blocks));
        let out = markdown(&d);
        assert!(out.contains("> Line one\\\n> Line two\n\n- 2\\. Item"), "{}", out);
        let out = org(&d);
        assert!(out.contains(&format!("#+begin_quote\n#+begin_verse\nLine one\nLine two\n#+end_verse\n#+end_quote\n\n- {}2. Item", ZWSP)), "{}", out);
        let out = html(&d);
        assert!(out.contains("<p class=\"quote\"><span class=\"line\">Line one</span>\n<span class=\"line\">Line two</span></p>\n<ul>\n<li>2. Item</li>\n</ul>"), "{}", out);
    }

    #[test]
    fn markdown_line_start_escapes() {
        assert_eq!(markdown_escape_line_start("12) x".into()), "12\\) x");
        assert_eq!(markdown_escape_line_start("12 x".into()), "12 x");
        assert_eq!(markdown_escape_line_start("> x".into()), "\\> x");
        assert_eq!(markdown_escape_line_start("=== x".into()), "\\=== x");
        assert!(!org_line_start_is_markup("1 x"));
        assert!(org_line_start_is_markup("| x"));
    }
}
