// The sutta page export's document: which texts, in which body, with which
// notes, for the page states the reader can be in. Reads the dist database and
// writes nothing to it.

use indexmap::IndexMap;
use serial_test::serial;

use simsapa_backend::get_app_data;
use simsapa_backend::sutta_export::{
    build_sutta_export, run_sutta_export, sutta_export_request_id, AlignedLayout, ExportBody, Inline, NoteKind, SuttaExportDocument, SuttaExportRequest,
};
use simsapa_backend::sutta_export_docx::sutta_export_docx;
use simsapa_backend::sutta_export_text::sutta_export_text;
use simsapa_backend::text_export::TextFormat;

mod helpers;
use helpers as h;

fn request(opened: &str, shown: &[&str], layout: &str, with_translations: bool) -> SuttaExportRequest {
    let json = serde_json::json!({
        "opened_uid": opened,
        "shown_uids": shown,
        "layout": layout,
        "with_translations": with_translations,
        "light_theme": true,
    });
    serde_json::from_value(json).unwrap()
}

fn build(req: &SuttaExportRequest) -> SuttaExportDocument {
    h::app_data_setup();
    build_sutta_export(get_app_data(), req).unwrap()
}

/// Every note reference of a text, in body order.
fn note_refs(doc: &SuttaExportDocument, text: usize) -> Vec<u32> {
    let refs_of = |inlines: &[Inline]| -> Vec<u32> {
        inlines.iter().filter_map(|i| if let Inline::NoteRef(n) = i { Some(*n) } else { None }).collect()
    };
    match &doc.body {
        ExportBody::Single(blocks) => blocks.iter().flat_map(|b| refs_of(&b.inlines)).collect(),
        ExportBody::Unaligned(bodies) => bodies[text].iter().flat_map(|b| refs_of(&b.inlines)).collect(),
        ExportBody::Aligned { rows, .. } => rows.iter().flat_map(|r| refs_of(&r.cells[text])).collect(),
    }
}

/// Each note is referenced once, in number order.
fn assert_notes_resolve(doc: &SuttaExportDocument, text: usize) {
    let refs = note_refs(doc, text);
    let expected: Vec<u32> = (1..=doc.texts[text].notes.len() as u32).collect();
    assert_eq!(refs, expected, "the note references of {}", doc.texts[text].uid);
}

fn variant_count(uid: &str) -> usize {
    use diesel::prelude::*;
    use simsapa_backend::db::appdata_schema::sutta_variants;
    h::app_data_setup();
    let conn = &mut get_app_data().dbm.appdata.get_conn().unwrap();
    let json: Option<String> = sutta_variants::table
        .filter(sutta_variants::sutta_uid.eq(uid))
        .select(sutta_variants::content_json)
        .first::<Option<String>>(conn)
        .optional()
        .unwrap()
        .flatten();
    let map: IndexMap<String, String> = json.map(|j| serde_json::from_str(&j).unwrap()).unwrap_or_default();
    map.values().filter(|v| !v.trim().is_empty()).count()
}

fn all_text(doc: &SuttaExportDocument) -> String {
    let text_of = |inlines: &[Inline]| -> String {
        inlines.iter().map(|i| match i {
            Inline::Text { text, .. } => text.clone(),
            _ => " ".to_string(),
        }).collect()
    };
    let mut out = String::new();
    match &doc.body {
        ExportBody::Single(blocks) => blocks.iter().for_each(|b| out.push_str(&text_of(&b.inlines))),
        ExportBody::Unaligned(bodies) => bodies.iter().flatten().for_each(|b| out.push_str(&text_of(&b.inlines))),
        ExportBody::Aligned { rows, .. } => rows.iter().flat_map(|r| r.cells.iter()).for_each(|c| out.push_str(&text_of(c))),
    }
    doc.footer.iter().for_each(|b| out.push_str(&text_of(&b.inlines)));
    out
}

#[test]
#[serial]
fn columns_with_translations_are_aligned_segment_by_segment() {
    let doc = build(&request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "sidebyside", true));
    let ExportBody::Aligned { layout, rows } = &doc.body else { panic!("not aligned: {:?}", doc.body) };
    assert_eq!(*layout, AlignedLayout::Columns);
    assert!(rows.len() > 100);
    assert!(rows.iter().all(|r| r.cells.len() == 2));
    let labels: Vec<&str> = doc.texts.iter().map(|t| t.label.as_str()).collect();
    assert_eq!(labels, ["Pāli", "English — Sujato"]);
    assert_eq!(doc.file_stem, "mn10_pli_ms_with-translations");
    assert_eq!(doc.uid, "mn10/pli/ms");
    assert_eq!(doc.reference, "MN 10");
    assert!(doc.is_multi_text());
    assert!(doc.footer.is_empty());
    assert_notes_resolve(&doc, 0);
    assert_notes_resolve(&doc, 1);
}

#[test]
#[serial]
fn variants_are_notes_whatever_the_variants_setting_says() {
    let doc = build(&request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "linebyline", true));
    let variants = doc.texts[0].notes.iter().filter(|n| n.kind == NoteKind::Variant).count();
    assert!(variants > 0);
    assert_eq!(variants, variant_count("mn10/pli/ms"));
    let first = doc.texts[0].notes.iter().find(|n| n.kind == NoteKind::Variant).unwrap();
    assert_eq!(first.inlines[0], Inline::text("Variant: "));
    assert!(!all_text(&doc).contains('⧫'));
}

#[test]
#[serial]
fn lines_layout_is_aligned_too() {
    let doc = build(&request("mn10/en/sujato", &["mn10/pli/ms", "mn10/en/sujato"], "linebyline", true));
    let ExportBody::Aligned { layout, .. } = &doc.body else { panic!("not aligned") };
    assert_eq!(*layout, AlignedLayout::Lines);
    assert_eq!(doc.uid, "mn10/en/sujato", "the title is the opened text's");
    assert_eq!(doc.texts[0].uid, "mn10/pli/ms", "the texts keep the column order");
}

#[test]
#[serial]
fn the_pali_repeated_by_repeat_pali_is_exported_once() {
    let doc = build(&request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato", "mn10/pli/ms"], "sidebyside", true));
    let uids: Vec<&str> = doc.texts.iter().map(|t| t.uid.as_str()).collect();
    assert_eq!(uids, ["mn10/pli/ms", "mn10/en/sujato"]);
}

#[test]
#[serial]
fn this_text_only_exports_one_text() {
    let doc = build(&request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "sidebyside", false));
    assert!(matches!(doc.body, ExportBody::Single(_)));
    assert_eq!(doc.texts.len(), 1);
    assert_eq!(doc.texts[0].uid, "mn10/pli/ms");
    assert_eq!(doc.file_stem, "mn10_pli_ms");
    assert!(!doc.is_multi_text());
    assert_notes_resolve(&doc, 0);
}

#[test]
#[serial]
fn solo_exports_one_text_even_with_translations_chosen() {
    let doc = build(&request("mn10/en/sujato", &["mn10/en/sujato"], "solo", true));
    assert!(matches!(doc.body, ExportBody::Single(_)));
    assert_eq!(doc.file_stem, "mn10_en_sujato");
    assert!(!doc.texts[0].notes.is_empty(), "Sujato's notes are notes in Solo too");
    assert_notes_resolve(&doc, 0);
}

#[test]
#[serial]
fn without_the_opened_text_the_first_shown_text_is_the_text() {
    let doc = build(&request("mn10/pli/ms", &["mn10/en/sujato"], "linebyline", false));
    assert_eq!(doc.texts[0].uid, "mn10/en/sujato");
    assert_eq!(doc.uid, "mn10/en/sujato");
    assert_eq!(doc.file_stem, "mn10_en_sujato");
}

#[test]
#[serial]
fn a_text_without_segments_is_a_block_in_columns_and_dropped_in_lines() {
    let doc = build(&request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/nyanamoli-thera"], "sidebyside", true));
    let ExportBody::Unaligned(bodies) = &doc.body else { panic!("not unaligned") };
    assert_eq!(bodies.len(), 2);
    assert!(!bodies[1].is_empty());
    assert!(!all_text(&doc).contains("Nya 1"), "the page hides the source's a.ref anchors");
    assert_notes_resolve(&doc, 0);

    let doc = build(&request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/nyanamoli-thera"], "linebyline", true));
    assert!(matches!(doc.body, ExportBody::Single(_)), "the Lines-mode drop leaves the Pāli alone");
    assert_eq!(doc.texts.len(), 1);
}

#[test]
#[serial]
fn texts_of_two_families_are_not_aligned() {
    let doc = build(&request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/opentipitaka"], "sidebyside", true));
    assert!(matches!(doc.body, ExportBody::Unaligned(_)));
}

#[test]
#[serial]
fn the_ai_footer_is_shown_once() {
    let doc = build(&request("mn10/pli/cst", &["mn10/pli/cst", "mn10/en/opentipitaka"], "sidebyside", true));
    assert!(matches!(doc.body, ExportBody::Aligned { .. }));
    assert_eq!(all_text(&doc).matches("produced by AI").count(), 1);

    let doc = build(&request("mn10/en/opentipitaka", &["mn10/pli/cst", "mn10/en/opentipitaka"], "sidebyside", true));
    assert_eq!(all_text(&doc).matches("produced by AI").count(), 1, "the opened English's template text is left out");

    let doc = build(&request("mn10/en/opentipitaka", &["mn10/en/opentipitaka"], "solo", false));
    assert_eq!(all_text(&doc).matches("produced by AI").count(), 1);
    assert!(doc.texts[0].licence_line.is_some());
}

#[test]
#[serial]
fn references_are_exported_when_shown() {
    let mut req = request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "sidebyside", true);
    req.show_references = true;
    let doc = build(&req);
    let ExportBody::Aligned { rows, .. } = &doc.body else { panic!("not aligned") };
    assert!(rows.iter().any(|r| r.reference.as_deref() == Some("1.1")));

    req.with_translations = false;
    let doc = build(&req);
    let ExportBody::Single(blocks) = &doc.body else { panic!("not single") };
    assert!(blocks.iter().flat_map(|b| b.inlines.iter()).any(|i| *i == Inline::Reference("1.1".into())));

    req.show_references = false;
    let doc = build(&req);
    let ExportBody::Single(blocks) = &doc.body else { panic!("not single") };
    assert!(!blocks.iter().flat_map(|b| b.inlines.iter()).any(|i| matches!(i, Inline::Reference(_))));
}

#[test]
#[serial]
fn colours_are_left_out_for_the_dark_theme() {
    let mut req = request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "sidebyside", true);
    req.author_ink_colors.insert("sujato".into(), "#663399".into());
    let doc = build(&req);
    assert_eq!(doc.texts[1].style.ink.as_deref(), Some("#663399"));
    assert!(!doc.colours_left_out);

    req.light_theme = false;
    let doc = build(&req);
    assert_eq!(doc.texts[1].style.ink, None);
    assert!(doc.colours_left_out);
}

#[test]
#[serial]
fn the_licence_line_is_left_out_when_the_record_has_none() {
    let doc = build(&request("mn10/en/sujato", &["mn10/en/sujato"], "solo", false));
    assert_eq!(doc.texts[0].licence_line, None);
}

/// Each footnote marker has one definition, and the definitions are the
/// notes, comments and variants of the exported texts.
fn assert_text_formats_resolve(doc: &SuttaExportDocument) {
    use std::collections::HashMap;
    let note_count: usize = doc.texts.iter().map(|t| t.notes.len()).sum();
    for (format, pattern, definition) in [
        (TextFormat::Markdown, r"\[\^([^\]]+)\]", "]:"),
        (TextFormat::OrgMode, r"\[fn:([^\]]+)\]", "] "),
    ] {
        let out = sutta_export_text(doc, format);
        let re = regex::Regex::new(pattern).unwrap();
        let mut seen: HashMap<String, (usize, usize)> = HashMap::new();
        for m in re.captures_iter(&out) {
            let whole = m.get(0).unwrap();
            let at_line_start = whole.start() == 0 || out.as_bytes()[whole.start() - 1] == b'\n';
            let is_definition = at_line_start && out[whole.end() - 1..].starts_with(definition);
            let entry = seen.entry(m[1].to_string()).or_default();
            if is_definition { entry.1 += 1 } else { entry.0 += 1 }
        }
        assert_eq!(seen.len(), note_count, "{:?} labels of {}", format, doc.file_stem);
        for (label, (markers, definitions)) in &seen {
            assert_eq!((*markers, *definitions), (1, 1), "{:?} {} in {}", format, label, doc.file_stem);
        }
    }

    let out = sutta_export_text(doc, TextFormat::Html);
    assert_eq!(out.matches("<li id=\"fn-").count(), note_count);
    let re = regex::Regex::new(r##"href="#fn-([^"]+)""##).unwrap();
    let mut refs = 0;
    for m in re.captures_iter(&out) {
        refs += 1;
        assert_eq!(out.matches(&format!("id=\"fn-{}\"", &m[1])).count(), 1, "{} in {}", &m[1], doc.file_stem);
        assert_eq!(out.matches(&format!("id=\"fr-{}\"", &m[1])).count(), 1, "{} in {}", &m[1], doc.file_stem);
    }
    assert_eq!(refs, note_count);
    assert!(!out.contains("://"), "the HTML file opens offline");

    let docx = sutta_export_docx(doc).unwrap();
    let document = docx_part(&docx, "word/document.xml").unwrap();
    let refs = document.matches("<w:footnoteReference ").count();
    assert_eq!(refs, note_count, "Word footnote references of {}", doc.file_stem);
    if note_count > 0 {
        let footnotes = docx_part(&docx, "word/footnotes.xml").unwrap();
        for id in 1..=note_count {
            assert_eq!(document.matches(&format!(r#"<w:footnoteReference w:id="{}"/>"#, id)).count(), 1);
            assert_eq!(footnotes.matches(&format!(r#"<w:footnote w:id="{}">"#, id)).count(), 1);
        }
        assert_eq!(footnotes.matches("<w:footnote w:id=").count(), note_count);
    }
}

fn docx_part(docx: &[u8], name: &str) -> Option<String> {
    use std::io::Read;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(docx)).unwrap();
    let mut file = archive.by_name(name).ok()?;
    let mut content = String::new();
    file.read_to_string(&mut content).unwrap();
    Some(content)
}

#[test]
#[serial]
fn word_columns_is_a_table_row_per_segment() {
    let doc = build(&request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "sidebyside", true));
    let ExportBody::Aligned { rows, .. } = &doc.body else { panic!("not aligned") };
    let document = docx_part(&sutta_export_docx(&doc).unwrap(), "word/document.xml").unwrap();
    assert_eq!(document.matches("<w:tbl>").count(), 1);
    // The label row and one row per segment (mn10 has no introduction).
    assert_eq!(document.matches("<w:tr>").count(), 1 + rows.len());
    assert_eq!(document.matches("<w:tc>").count(), 2 * (1 + rows.len()));

    // Lines and one text alone have no table.
    let lines = build(&request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "linebyline", true));
    let document = docx_part(&sutta_export_docx(&lines).unwrap(), "word/document.xml").unwrap();
    assert!(!document.contains("<w:tbl>"));
}

#[test]
#[serial]
fn every_writer_resolves_every_note_in_every_layout() {
    let pages = [
        request("mn10/pli/ms", &["mn10/pli/ms"], "solo", false),
        request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "linebyline", true),
        request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "sidebyside", true),
        request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/nyanamoli-thera"], "sidebyside", true),
    ];
    for req in &pages {
        let doc = build(req);
        assert!(doc.texts.iter().any(|t| !t.notes.is_empty()), "{} has notes", doc.file_stem);
        assert_text_formats_resolve(&doc);
    }
}

#[test]
#[serial]
fn lines_markdown_alternates_pali_and_english() {
    let mut req = request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "linebyline", true);
    req.show_references = true;
    let doc = build(&req);
    let md = sutta_export_text(&doc, TextFormat::Markdown);
    let group = md
        .split("\n\n")
        .find(|g| g.starts_with("`1.1` "))
        .unwrap_or_else(|| panic!("no group for segment 1.1:\n{}", &md[..2000.min(md.len())]));
    let lines: Vec<&str> = group.lines().collect();
    assert_eq!(lines.len(), 2, "the Pāli line and the English line: {:?}", lines);
    assert!(lines[0].ends_with('\\'), "a hard break after the Pāli: {:?}", lines);
    assert!(lines[1].starts_with('*'), "the English in italics: {:?}", lines);
}

#[test]
#[serial]
fn run_writes_every_format_and_reports_each_failure() {
    h::app_data_setup();
    let mut req = request("mn10/pli/ms", &["mn10/pli/ms", "mn10/en/sujato"], "sidebyside", true);
    req.formats = vec!["html".into(), "md".into(), "org".into(), "docx".into(), "csv".into()];

    let mut written: Vec<(String, usize)> = Vec::new();
    let result = run_sutta_export(get_app_data(), &req, |name, bytes| {
        if name.ends_with(".org") {
            return Err("disk full".to_string());
        }
        written.push((name.to_string(), bytes.len()));
        Ok(())
    });

    assert_eq!(result.saved, vec![
        "mn10_pli_ms_with-translations.html",
        "mn10_pli_ms_with-translations.md",
        "mn10_pli_ms_with-translations.docx",
    ]);
    assert_eq!(written.len(), 3);
    assert!(written.iter().all(|(_, len)| *len > 1000));
    let failed: Vec<(&str, &str)> = result.failed.iter().map(|f| (f.name.as_str(), f.error.as_str())).collect();
    assert_eq!(failed, vec![
        ("mn10_pli_ms_with-translations.org", "disk full"),
        ("csv", "Unknown export format: csv"),
    ]);
}

#[test]
#[serial]
fn run_fails_every_format_when_the_text_is_unknown() {
    h::app_data_setup();
    let mut req = request("dummy-no-such-text/pli/ms", &[], "solo", false);
    req.formats = vec!["html".into(), "docx".into()];
    req.export_id = "export-7".into();
    let result = run_sutta_export(get_app_data(), &req, |_, _| Ok(()));
    assert_eq!(result.export_id, "export-7", "the window that started it takes the result");
    assert!(result.saved.is_empty());
    assert_eq!(result.failed.len(), 2);
    assert_eq!(result.failed[0].name, "dummy-no-such-text_pli_ms.html");
    assert!(result.failed[0].error.contains("Unknown sutta uid"));
}

#[test]
#[serial]
fn the_notes_list_of_a_stored_html_text_becomes_footnotes() {
    // Ānandajoti's pages: `sup.footnote-reference` markers and a
    // `section.notes` list, numbered from where the previous page stopped.
    let doc = build(&request("dhp1-20.att/en/anandajoti", &["dhp1-20.att/en/anandajoti"], "solo", false));
    assert_eq!(doc.texts[0].notes.len(), 83);
    assert_notes_resolve(&doc, 0);
    let first = &doc.texts[0].notes[0];
    assert_eq!(first.kind, NoteKind::Note);
    let Inline::Text { text, .. } = &first.inlines[0] else { panic!("the note has no text") };
    assert!(text.starts_with("AJ:"), "{}", text);
    let body = all_text(&doc);
    assert!(!body.contains('↩'), "the back-links are left out");
    assert!(!body.contains("AJ: normally the commentary"), "the notes are not in the body");
    let ExportBody::Single(blocks) = &doc.body else { panic!("not one text") };
    assert!(!blocks.iter().any(|b| b.inlines == [Inline::text("Notes")]), "the notes heading is left out");

    for format in [TextFormat::Markdown, TextFormat::OrgMode, TextFormat::Html] {
        let out = sutta_export_text(&doc, format);
        assert!(!out.contains('↩') || format == TextFormat::Html, "{:?}", format);
    }
    let md = sutta_export_text(&doc, TextFormat::Markdown);
    assert_eq!(md.matches("]: ").count(), 83);
}

#[test]
#[serial]
fn a_note_written_at_its_anchor_becomes_a_footnote() {
    // `span.footnote-anchor` with the note in `span.footnote`.
    let doc = build(&request("snp5.5/en/mills", &["snp5.5/en/mills"], "solo", false));
    assert_eq!(doc.texts[0].notes.len(), 1);
    assert_notes_resolve(&doc, 0);
    let note: String = doc.texts[0].notes[0]
        .inlines
        .iter()
        .filter_map(|i| if let Inline::Text { text, .. } = i { Some(text.as_str()) } else { None })
        .collect();
    assert!(note.starts_with("Sujato: The term translated"), "{}", note);
    let body = all_text(&doc);
    assert!(!body.contains("Sujato: The term translated"), "the note is not in the verse");
    assert!(!body.contains("end*"), "the anchor's mark is left out");
}

#[test]
fn the_export_id_is_read_from_a_request_that_does_not_parse() {
    assert_eq!(sutta_export_request_id(r#"{"export_id": "e1", "layout": "no-such-layout"}"#), "e1");
    assert_eq!(sutta_export_request_id("not json"), "");
}
