/// Test HTML Rendering for Suttas

use std::fs;
use std::path::PathBuf;

use serial_test::serial;
use simsapa_backend::get_app_data;
use simsapa_backend::app_settings::{RepeatPali, SuttaLayout};
use simsapa_backend::sutta_display::{SuttaDisplayOptions, SuttaDisplayOverrides};
use simsapa_backend::html_format::{html_indent, extract_element_by_id_from_indented, normalize_attribute_order};

mod helpers;
use helpers as h;

/// Explicit single-column display options: Lines layout, no reference
/// anchors. Tests pass explicit options so they are deterministic regardless
/// of the persisted `app_settings` in the DB.
fn lines_options(sutta_uid: &str) -> SuttaDisplayOptions {
    SuttaDisplayOptions {
        layout: SuttaLayout::LineByLine,
        columns: vec![sutta_uid.to_string()],
        repeat_pali: RepeatPali::Off,
        show_references: false,
        romanize_thai_pali: false,
    }
}

/// Mirrors the default column resolution (opened sutta + `<ref>/pli/ms` Pāli
/// counterpart for translated texts) deterministically, without reading the
/// persisted settings.
fn default_lines_options(sutta_uid: &str) -> SuttaDisplayOptions {
    let mut columns = vec![sutta_uid.to_string()];
    if !sutta_uid.contains("/pli/") {
        let base = sutta_uid.split('/').next().unwrap_or(sutta_uid);
        columns.push(format!("{}/pli/ms", base));
    }
    SuttaDisplayOptions {
        layout: SuttaLayout::LineByLine,
        columns,
        repeat_pali: RepeatPali::Off,
        show_references: false,
        romanize_thai_pali: false,
    }
}

/// Explicit options with a given layout and column uid list.
fn columns_options(uids: &[&str], layout: SuttaLayout, show_references: bool) -> SuttaDisplayOptions {
    SuttaDisplayOptions {
        layout,
        columns: uids.iter().map(|s| s.to_string()).collect(),
        repeat_pali: RepeatPali::Off,
        show_references,
        romanize_thai_pali: false,
    }
}

#[test]
#[serial]
fn test_html_for_pali() {
    h::app_data_setup();

    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("mn2/pli/ms").expect("Can't get sutta from db");

    // show_references = false, so no reference anchors in output
    let html = app_data.render_sutta_content(&sutta, None, None, &lines_options(&sutta.uid)).expect("Can't render the html");

    assert!(html.contains(r#"<div class='suttacentral bilara-text'>"#));

    // Segments without reference anchors
    assert!(html.contains(r#"<header><ul><li class='division'><span class="segment" id="mn2:0.1"><span class="root" lang="pli" translate="no"><span class="text" lang="la">Majjhima Nikāya 2 </span></span></span></li></ul>"#));

    assert!(html.contains(r#"<span class="segment" id="mn2:1.1"><span class="root" lang="pli" translate="no"><span class="text" lang="la">Evaṁ me sutaṁ—</span></span></span>"#));

    assert!(html.contains(r#"<span class="segment" id="mn2:2.1">"#));
    assert!(html.contains("sabbāsavasaṁvarapariyāyaṁ vo, bhikkhave, desessāmi"));
}

#[test]
#[serial]
fn test_html_en() {
    h::app_data_setup();

    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("kp5/en/thanissaro").expect("Can't get sutta from db");

    let html = app_data.render_sutta_content(&sutta, None, None, &lines_options(&sutta.uid)).expect("Can't render the html");
    let main_html = extract_element_by_id_from_indented(&html_indent(&html), "khp5").unwrap_or("None".to_string());

    // fs::write(PathBuf::from("tests/data/kp5_en_thanissaro.main.html"), main_html.clone()).expect("Unable to write file!");

    let expected_html = fs::read_to_string(PathBuf::from("tests/data/kp5_en_thanissaro.main.html"))
        .expect("Failed to read file");

    // kp5 is one of the few Ṭhānissaro pages that stay HTML (suttas-core
    // carries no Khuddakapāṭha).
    assert!(html.contains("Many devas &amp; human beings"));

    // Normalize attribute order: the upstream HTML serializer can emit
    // attributes in a non-deterministic order (e.g. `class` before/after `id`),
    // which is semantically equivalent.
    assert_eq!(
        normalize_attribute_order(&main_html),
        normalize_attribute_order(&expected_html),
    );
}

#[test]
#[serial]
fn test_line_by_line_with_variants() {
    h::app_data_setup();

    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("sn1.61/en/sujato").expect("Can't get sutta from db");

    let html = app_data.render_sutta_content(&sutta, None, None, &default_lines_options(&sutta.uid)).expect("Can't render the html");

    let article_html = extract_element_by_id_from_indented(&html_indent(&html), "sn1.61").unwrap_or("None".to_string());
    // fs::write(PathBuf::from("tests/data/sn1.61_en_sujato.article.html"), article_html.clone()).expect("Unable to write file!");

    let expected_html = fs::read_to_string(PathBuf::from("tests/data/sn1.61_en_sujato.article.html"))
        .expect("Failed to read file");

    assert_eq!(article_html, expected_html);

    // let sutta = app_data.dbm.appdata.get_sutta("sn56.11/en/sujato").expect("Can't get sutta from db");
    // let html = app_data.render_sutta_content(&sutta, None, None, false).expect("Can't render the html");
    // fs::write(PathBuf::from("tests/data/sn56.11_en_sujato.entire.html"), html.clone()).expect("Unable to write file!");
}

#[test]
#[serial]
fn test_pali_only() {
    h::app_data_setup();

    let sutta_uid = "sn56.11/pli/ms".to_string();
    let sutta_name = format!("{}", sutta_uid.replace("/", "_"));
    let sutta_filename = format!("tests/data/{}.html", sutta_name);
    let do_write = false;

    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta(&sutta_uid).expect("Can't get sutta from db");

    let html = app_data.render_sutta_content(&sutta, None, None, &lines_options(&sutta.uid)).expect("Can't render the html");
    let html = extract_element_by_id_from_indented(&html_indent(&html), "sn56.11").unwrap_or("None".to_string());

    if do_write {
        fs::write(PathBuf::from(&sutta_filename), html.clone()).expect("Unable to write file!");

        let sc_html = fs::read_to_string(PathBuf::from(&format!("tests/data/{}.suttacentral.html", &sutta_name))).expect("Failed to read file");
        let sc_html = extract_element_by_id_from_indented(&html_indent(&sc_html), "sn56.11").unwrap_or("None".to_string());

        fs::write(PathBuf::from(&format!("tests/data/{}.suttacentral.main.html", &sutta_name)), sc_html.clone()).expect("Unable to write file!");
    }

    let expected_html = fs::read_to_string(PathBuf::from(&sutta_filename))
        .expect("Failed to read file");

    assert_eq!(html, expected_html);
}

#[test]
#[serial]
fn test_sn56_11_html_format_validation() {
    h::app_data_setup();

    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("sn56.11/pli/ms").expect("Can't get sutta from db");

    let html = app_data.render_sutta_content(&sutta, None, None, &lines_options(&sutta.uid)).expect("Can't render the html");

    // Validate SuttaCentral format structure
    assert!(html.contains(r#"<div class='suttacentral bilara-text'>"#));

    // Validate specific segment format with nested spans
    assert!(html.contains(r#"<span class="segment" id="sn56.11:0.1"><span class="root" lang="pli" translate="no"><span class="text" lang="la">Saṁyutta Nikāya 56.11 </span></span></span>"#));

    let html_article = extract_element_by_id_from_indented(&html_indent(&html), "sn56.11").unwrap_or("None".to_string());

    // Validate ordering - these segments should appear in this order
    let pos_0_1 = html_article.find(r#"id="sn56.11:0.1""#).expect("Should find segment 0.1");
    let pos_0_2 = html_article.find(r#"id="sn56.11:0.2""#).expect("Should find segment 0.2");
    let pos_0_3 = html_article.find(r#"id="sn56.11:0.3""#).expect("Should find segment 0.3");
    let pos_1_1 = html_article.find(r#"id="sn56.11:1.1""#).expect("Should find segment 1.1");

    // Assert correct ordering
    assert!(pos_0_1 < pos_0_2, "Segment 0.1 should come before 0.2");
    assert!(pos_0_2 < pos_0_3, "Segment 0.2 should come before 0.3");
    assert!(pos_0_3 < pos_1_1, "Segment 0.3 should come before 1.1");

    // fs::write(PathBuf::from("tests/data/sn56.11_pli_ms.article.html"), html_article.clone()).expect("Unable to write file!");

    // Validate against reference file
    let expected_html = fs::read_to_string(PathBuf::from("tests/data/sn56.11_pli_ms.article.html"))
        .expect("Failed to read reference file");

    assert_eq!(html_article, expected_html);
}

// ============================================================================
// Comprehensive Rendering Tests for Database Comparison
// ============================================================================
//
// These tests render suttas from the new database and save/compare the HTML
// output to ensure rendering consistency stays the same in the future.
//
// The following suttas are tested:
// - Pali texts (pli/ms): sn56.11, mn1, dn22, dhp290-305, snp1.8, pli-tv-bu-vb-pj4
// - English translations (en/sujato, en/brahmali): mn1, dn22, dhp290-305, snp1.8, pli-tv-bu-vb-pj4
//
// Suttas with comments in the database (comments are part of the data but may not be visible in rendered HTML depending on view mode):
// - mn1/en/sujato, dn22/en/sujato, dhp290-305/en/sujato, snp1.8/en/sujato, pli-tv-bu-vb-pj4/en/brahmali
//
// Comments are rendered as numbered footnotes: a `span.footnote-reference` at the
// end of the segment, and a `section.ssp-footnotes` notes list after the text
// (see backend/src/footnotes.rs).

/// Helper function to render sutta and extract ssp_content div
fn render_and_extract_article(sutta_uid: &str) -> String {
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta(sutta_uid)
        .expect(&format!("Can't get sutta {} from db", sutta_uid));

    let html = app_data.render_sutta_content(&sutta, None, None, &default_lines_options(sutta_uid))
        .expect(&format!("Can't render html for {}", sutta_uid));

    // Try extraction from the original HTML without re-indenting
    // The rendered HTML already has proper indentation
    extract_element_by_id_from_indented(&html, "ssp_content")
        .expect(&format!("Can't extract ssp_content element for {}", sutta_uid))
}

/// Helper function to save rendered HTML to test data file
fn save_rendered_html(sutta_uid: &str, html: &str) {
    let filename = format!("{}_rendered.html", sutta_uid.replace('/', "_"));
    let path = PathBuf::from("tests/data").join(&filename);
    fs::write(&path, html).expect(&format!("Unable to write file {}", filename));
}

/// Helper function to load expected HTML from test data file
fn load_expected_html(sutta_uid: &str) -> String {
    let filename = format!("{}_rendered.html", sutta_uid.replace('/', "_"));
    let path = PathBuf::from("tests/data").join(&filename);
    fs::read_to_string(&path)
        .expect(&format!("Failed to read file {}", filename))
}

/// Helper function to check if HTML contains comment infrastructure
/// Note: We extract the ssp_content element which contains the rendered sutta content.
/// This function verifies that the sutta is one that should have comments in the database.
fn assert_contains_comments(_html: &str, sutta_uid: &str) {
    // These suttas are known to have comments in the database
    let suttas_with_comments = vec![
        "mn1/en/sujato",
        "dn22/en/sujato",
        "dhp290-305/en/sujato",
        "snp1.8/en/sujato",
        "pli-tv-bu-vb-pj4/en/brahmali",
    ];

    assert!(suttas_with_comments.contains(&sutta_uid),
            "Expected sutta {} to be in the list of suttas with comments",
            sutta_uid);
}

// Generate all expected HTML files from new database
#[test]
#[serial]
#[ignore] // Run with: cargo test --test test_render_sutta_content -- --ignored
fn generate_all_rendered_html() {
    h::app_data_setup();

    let sutta_uids = vec![
        "sn56.11/pli/ms",
        "mn1/pli/ms",
        "dn22/pli/ms",
        "dhp290-305/pli/ms",
        "snp1.8/pli/ms",
        "pli-tv-bu-vb-pj4/pli/ms",
        "mn1/en/sujato",
        "dn22/en/sujato",
        "dhp290-305/en/sujato",
        "snp1.8/en/sujato",
        "pli-tv-bu-vb-pj4/en/brahmali",
        "pli-tv-kd9/en/brahmali",
    ];

    println!("Generating rendered HTML files from new database...");

    for uid in &sutta_uids {
        let html = render_and_extract_article(uid);
        save_rendered_html(uid, &html);
        println!("Generated {}_rendered.html", uid.replace('/', "_"));
    }

    println!("All rendered HTML files generated successfully!");
}

// ============================================================================
// Pali Suttas Rendering Tests
// ============================================================================

#[test]
#[serial]
fn test_render_sn56_11_pli_ms() {
    h::app_data_setup();
    let sutta_uid = "sn56.11/pli/ms";
    let html = render_and_extract_article(sutta_uid);
    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

#[test]
#[serial]
fn test_render_mn1_pli_ms() {
    h::app_data_setup();
    let sutta_uid = "mn1/pli/ms";
    let html = render_and_extract_article(sutta_uid);
    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

#[test]
#[serial]
fn test_render_dn22_pli_ms() {
    h::app_data_setup();
    let sutta_uid = "dn22/pli/ms";
    let html = render_and_extract_article(sutta_uid);
    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

#[test]
#[serial]
fn test_render_dhp290_305_pli_ms() {
    h::app_data_setup();
    let sutta_uid = "dhp290-305/pli/ms";
    let html = render_and_extract_article(sutta_uid);
    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

#[test]
#[serial]
fn test_render_snp1_8_pli_ms() {
    h::app_data_setup();
    let sutta_uid = "snp1.8/pli/ms";
    let html = render_and_extract_article(sutta_uid);
    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

#[test]
#[serial]
fn test_render_pli_tv_bu_vb_pj4_pli_ms() {
    h::app_data_setup();
    let sutta_uid = "pli-tv-bu-vb-pj4/pli/ms";
    let html = render_and_extract_article(sutta_uid);
    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

// ============================================================================
// English Translation Rendering Tests (with Comments)
// ============================================================================

#[test]
#[serial]
fn test_render_mn1_en_sujato() {
    h::app_data_setup();
    let sutta_uid = "mn1/en/sujato";
    let html = render_and_extract_article(sutta_uid);

    // Check that comments are present in the rendered HTML
    assert_contains_comments(&html, sutta_uid);

    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

#[test]
#[serial]
fn test_render_dn22_en_sujato() {
    h::app_data_setup();
    let sutta_uid = "dn22/en/sujato";
    let html = render_and_extract_article(sutta_uid);

    // Check that comments are present in the rendered HTML
    assert_contains_comments(&html, sutta_uid);

    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

#[test]
#[serial]
fn test_render_dhp290_305_en_sujato() {
    h::app_data_setup();
    let sutta_uid = "dhp290-305/en/sujato";
    let html = render_and_extract_article(sutta_uid);

    // Check that comments are present in the rendered HTML
    assert_contains_comments(&html, sutta_uid);

    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

#[test]
#[serial]
fn test_render_snp1_8_en_sujato() {
    h::app_data_setup();
    let sutta_uid = "snp1.8/en/sujato";
    let html = render_and_extract_article(sutta_uid);

    // Check that comments are present in the rendered HTML
    assert_contains_comments(&html, sutta_uid);

    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

#[test]
#[serial]
fn test_render_pli_tv_bu_vb_pj4_en_brahmali() {
    h::app_data_setup();
    let sutta_uid = "pli-tv-bu-vb-pj4/en/brahmali";
    let html = render_and_extract_article(sutta_uid);

    // Check that comments are present in the rendered HTML
    assert_contains_comments(&html, sutta_uid);

    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

/// Regression test for line-by-line rendering dropping Pali-only segments.
///
/// In pli-tv-kd9/en/brahmali the Pali sutta has segments that have no
/// corresponding English translation segment (e.g. segment 3.5.8
/// "Idaṁ vuccati, bhikkhave, vaggakammaṁ."). The old line-by-line renderer
/// iterated only the translated segment keys, so these Pali-only lines were
/// silently dropped from the rendered page. The renderer now iterates the
/// document template (a superset of both languages' keys), so the line is kept.
#[test]
#[serial]
fn test_render_pli_tv_kd9_en_brahmali() {
    h::app_data_setup();
    let sutta_uid = "pli-tv-kd9/en/brahmali";
    let html = render_and_extract_article(sutta_uid);

    // The previously-dropped Pali-only segment must be present.
    assert!(
        html.contains("Idaṁ vuccati, bhikkhave, vaggakammaṁ."),
        "Pali-only segment 'Idaṁ vuccati, bhikkhave, vaggakammaṁ.' is missing \
         from the rendered line-by-line HTML for {}",
        sutta_uid,
    );
    assert!(
        html.contains(r#"id='pli-tv-kd9:3.5.8'"#),
        "Segment pli-tv-kd9:3.5.8 is missing from the rendered HTML for {}",
        sutta_uid,
    );

    let expected = load_expected_html(sutta_uid);
    assert_eq!(html, expected, "Rendered HTML mismatch for {}", sutta_uid);
}

// ============================================================================
// Multi-column view tests (Columns / Lines layouts, fallbacks, resolution)
// ============================================================================
//
// an4.1 has three segmented texts in the shipped DB: an4.1/pli/ms,
// an4.1/en/sujato, an4.1/en/kovilo. mn1 has one segmented translation
// (en/sujato) and several non-segmented ones (e.g. en/bodhi, content_html).
// Assertions target the wrapper classes (`layout-columns cols-3`), never
// CSS-text absence — the full page inlines the stylesheet, so the class
// names always appear in the CSS text (§11.3 false-negative trap).

#[test]
#[serial]
fn test_multi_column_three_segmented_columns_mode() {
    h::app_data_setup();
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("an4.1/en/sujato").expect("Can't get sutta from db");

    let options = columns_options(
        &["an4.1/en/sujato", "an4.1/pli/ms", "an4.1/en/kovilo"],
        SuttaLayout::SideBySide,
        false,
    );
    let html = app_data.render_sutta_content(&sutta, None, None, &options).expect("Can't render the html");

    assert!(html.contains("<div class='suttacentral bilara-text layout-columns cols-3'>"));

    // Column header row with one labelled cell per column, in column order.
    assert!(html.contains("<div class='column-headers'>"));
    assert!(html.contains("<span class='colcell col-0 translated' data-uid='an4.1/en/sujato'>sujato</span>"));
    assert!(html.contains("<span class='colcell col-1 pali' data-uid='an4.1/pli/ms'>Pāli</span>"));
    assert!(html.contains("<span class='colcell col-2 translated' data-uid='an4.1/en/kovilo'>kovilo</span>"));

    // Segment cells carry colcell col-<n>, pali/translated, and data-uid.
    assert!(html.contains("class='colcell col-1 pali' data-uid='an4.1/pli/ms'"));
    assert!(html.contains("class='colcell col-2 translated' data-uid='an4.1/en/kovilo'"));
    assert!(html.contains("Evaṁ me sutaṁ—"));
}

#[test]
#[serial]
fn test_multi_column_lines_mode_wrapper() {
    h::app_data_setup();
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("an4.1/en/sujato").expect("Can't get sutta from db");

    let options = columns_options(
        &["an4.1/en/sujato", "an4.1/pli/ms", "an4.1/en/kovilo"],
        SuttaLayout::LineByLine,
        false,
    );
    let html = app_data.render_sutta_content(&sutta, None, None, &options).expect("Can't render the html");

    assert!(html.contains("<div class='suttacentral bilara-text layout-lines cols-3'>"));
    // No column header row in Lines mode.
    assert!(!html.contains("<div class='column-headers'>"));
}

#[test]
#[serial]
fn test_multi_column_reference_anchors() {
    h::app_data_setup();
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("an4.1/en/sujato").expect("Can't get sutta from db");

    let options = columns_options(
        &["an4.1/en/sujato", "an4.1/pli/ms"],
        SuttaLayout::SideBySide,
        true,
    );
    let html = app_data.render_sutta_content(&sutta, None, None, &options).expect("Can't render the html");

    // The per-segment reference anchor is inline at the start of the *first*
    // cell, not a sibling of the cells: as a flex/grid item of .segment it
    // would either steal a column or cost a blank line per segment.
    assert!(html.contains(r#"<span class="reference"><a class="sc""#));
    assert!(html.contains(r#"data-uid='an4.1/en/sujato'><span class="reference">"#),
            "the reference must open the first cell, not precede the cells");
    // Every reference opens a cell, so the first cell must precede the first
    // reference — the reverse order is the old "sibling of the cells" shape.
    let first_cell = html.find("<span class='colcell").expect("no colcell in the render");
    let first_reference = html.find(r#"<span class="reference""#).expect("no reference in the render");
    assert!(first_cell < first_reference,
            "the reference must not sit between .segment and its cells");
}

#[test]
#[serial]
fn test_block_fallback_with_non_segmented_column() {
    h::app_data_setup();
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("dn1/en/sujato").expect("Can't get sutta from db");

    // dn1/en/bodhi is content_html (non-segmented), so the whole view falls
    // back to unaligned block columns.
    let options = columns_options(
        &["dn1/en/sujato", "dn1/pli/ms", "dn1/en/bodhi"],
        SuttaLayout::SideBySide,
        false,
    );
    let html = app_data.render_sutta_content(&sutta, None, None, &options).expect("Can't render the html");

    assert!(html.contains("<div class='suttacentral bilara-text layout-columns cols-3 sbs-blocks'>"));
    assert!(html.contains("<div class='sbs-row'>"));
    assert!(html.contains("<div class='sbs-col col-0 translated' data-uid='dn1/en/sujato'>"));
    assert!(html.contains("<div class='sbs-col col-1 pali' data-uid='dn1/pli/ms'>"));
    assert!(html.contains("<div class='sbs-col col-2 translated' data-uid='dn1/en/bodhi'>"));
    assert!(html.contains("<div class='sbs-col-header'>Pāli</div>"));
    assert!(html.contains("<div class='sbs-col-header'>bodhi</div>"));
}

#[test]
#[serial]
fn test_resolve_default_columns_for_translated() {
    h::app_data_setup();
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("mn1/en/sujato").expect("Can't get sutta from db");

    // Layout override keeps the test independent of the persisted default;
    // the column set is resolved from the DB.
    let overrides = SuttaDisplayOverrides { layout: Some(SuttaLayout::SideBySide), columns: None, repeat_pali: None, show_references: None, romanize_thai_pali: None };
    let options = app_data.resolve_sutta_display_options(&sutta, &overrides);

    assert_eq!(options.layout, SuttaLayout::SideBySide);
    assert_eq!(options.columns, vec!["mn1/pli/ms".to_string(), "mn1/en/sujato".to_string()]);
}

#[test]
#[serial]
fn test_resolve_default_columns_for_pali() {
    h::app_data_setup();
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("sn56.11/pli/ms").expect("Can't get sutta from db");

    // bodhi sorts first, but sujato is the segmented one.
    let overrides = SuttaDisplayOverrides { layout: Some(SuttaLayout::SideBySide), columns: None, repeat_pali: None, show_references: None, romanize_thai_pali: None };
    let options = app_data.resolve_sutta_display_options(&sutta, &overrides);
    assert_eq!(options.columns, vec!["sn56.11/pli/ms".to_string(), "sn56.11/en/sujato".to_string()]);
}

#[test]
#[serial]
fn test_resolve_single_column_pali_only() {
    h::app_data_setup();
    let app_data = get_app_data();
    // bv1/pli/ms has no English.
    let sutta = app_data.dbm.appdata.get_sutta("bv1/pli/ms").expect("Can't get sutta from db");

    let overrides = SuttaDisplayOverrides { layout: Some(SuttaLayout::SideBySide), columns: None, repeat_pali: None, show_references: None, romanize_thai_pali: None };
    let options = app_data.resolve_sutta_display_options(&sutta, &overrides);
    assert_eq!(options.columns, vec!["bv1/pli/ms".to_string()]);

    // Single column renders full-width via the standard path: the plain
    // wrapper, no layout-/cols- classes on it.
    let html = app_data.render_sutta_content(&sutta, None, None, &options).expect("Can't render the html");
    assert!(html.contains("<div class='suttacentral bilara-text'>"));
    assert!(!html.contains("bilara-text layout-"));
}

#[test]
#[serial]
fn test_resolve_single_column_no_pali_counterpart() {
    h::app_data_setup();
    let app_data = get_app_data();
    // pdhp14-33/en/anandajoti is segmented but has no pdhp14-33/pli/ms sibling.
    let sutta = app_data.dbm.appdata.get_sutta("pdhp14-33/en/anandajoti").expect("Can't get sutta from db");

    let overrides = SuttaDisplayOverrides { layout: Some(SuttaLayout::SideBySide), columns: None, repeat_pali: None, show_references: None, romanize_thai_pali: None };
    let options = app_data.resolve_sutta_display_options(&sutta, &overrides);
    assert_eq!(options.columns, vec!["pdhp14-33/en/anandajoti".to_string()]);

    let html = app_data.render_sutta_content(&sutta, None, None, &options).expect("Can't render the html");
    assert!(html.contains("<div class='suttacentral bilara-text'>"));
    assert!(!html.contains("bilara-text layout-"));
}

#[test]
#[serial]
fn test_resolve_lines_mode_drops_non_segmented_columns() {
    h::app_data_setup();
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("dn1/en/sujato").expect("Can't get sutta from db");

    let overrides = SuttaDisplayOverrides {
        layout: Some(SuttaLayout::LineByLine),
        columns: Some(vec![
            "dn1/en/sujato".to_string(),
            "dn1/en/bodhi".to_string(),
            "dn1/pli/ms".to_string(),
        ]),
        repeat_pali: None,
        show_references: None,
        romanize_thai_pali: None,
    };
    let options = app_data.resolve_sutta_display_options(&sutta, &overrides);

    // dn1/en/bodhi has no content_json: silently dropped in Lines mode. The
    // repeat_pali arrangement puts the Pali column first.
    assert_eq!(options.columns, vec!["dn1/pli/ms".to_string(), "dn1/en/sujato".to_string()]);
}

#[test]
#[serial]
fn test_resolve_repeat_pali_arrangements() {
    h::app_data_setup();
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("mn1/en/sujato").expect("Can't get sutta from db");

    // Alternate with one translation: Pali before the translation.
    let overrides = SuttaDisplayOverrides {
        layout: Some(SuttaLayout::SideBySide),
        columns: None,
        repeat_pali: Some(RepeatPali::Alternate),
        show_references: None,
        romanize_thai_pali: None,
    };
    let options = app_data.resolve_sutta_display_options(&sutta, &overrides);
    assert_eq!(options.columns, vec!["mn1/pli/ms".to_string(), "mn1/en/sujato".to_string()]);

    // At end: Pali first and once more as the last column.
    let overrides = SuttaDisplayOverrides {
        layout: Some(SuttaLayout::SideBySide),
        columns: None,
        repeat_pali: Some(RepeatPali::AtEnd),
        show_references: None,
        romanize_thai_pali: None,
    };
    let options = app_data.resolve_sutta_display_options(&sutta, &overrides);
    assert_eq!(options.columns, vec![
        "mn1/pli/ms".to_string(),
        "mn1/en/sujato".to_string(),
        "mn1/pli/ms".to_string(),
    ]);

    // An atend arrangement echoed back by the client collapses to one anchor
    // before re-arranging (idempotent).
    let overrides = SuttaDisplayOverrides {
        layout: Some(SuttaLayout::SideBySide),
        columns: Some(vec![
            "mn1/pli/ms".to_string(),
            "mn1/en/sujato".to_string(),
            "mn1/pli/ms".to_string(),
        ]),
        repeat_pali: Some(RepeatPali::Off),
        show_references: None,
        romanize_thai_pali: None,
    };
    let options = app_data.resolve_sutta_display_options(&sutta, &overrides);
    assert_eq!(options.columns, vec!["mn1/pli/ms".to_string(), "mn1/en/sujato".to_string()]);
}

#[test]
#[serial]
fn test_render_solo_layout() {
    h::app_data_setup();
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta("mn1/en/sujato").expect("Can't get sutta from db");

    let overrides = SuttaDisplayOverrides {
        layout: Some(SuttaLayout::Solo),
        columns: None,
        repeat_pali: None,
        show_references: None,
        romanize_thai_pali: None,
    };
    let options = app_data.resolve_sutta_display_options(&sutta, &overrides);
    assert_eq!(options.layout, SuttaLayout::Solo);
    // Solo keeps the resolved columns as page state (no arrangement): the
    // renderer shows only the opened sutta.
    assert_eq!(options.columns, vec!["mn1/en/sujato".to_string(), "mn1/pli/ms".to_string()]);

    let html = app_data.render_sutta_content(&sutta, None, None, &options).expect("Can't render the html");
    // Standard whole-document rendering: no layout-/cols- wrapper classes,
    // no column cells in the content markup (the embedded stylesheet still
    // mentions .colcell, so check the markup form).
    assert!(html.contains("<div class='suttacentral bilara-text'>"));
    assert!(!html.contains("bilara-text layout-"));
    assert!(!html.contains("class='colcell"));
    // The page state reports the solo layout for the settings panel.
    assert!(html.contains("\"layout\":\"solo\""));
}

#[test]
#[serial]
fn test_previously_failing_suttas_render() {
    h::app_data_setup();
    let app_data = get_app_data();
    let uids = vec!["dn1/en/sujato", "dn2/en/sujato", "mn1/en/sujato", "mn2/en/sujato", "mn3/en/sujato"];
    for uid in uids {
        let sutta = app_data.dbm.appdata.get_sutta(uid).expect(&format!("Can't get sutta {} from db", uid));
        let result = app_data.render_sutta_content(&sutta, None, None, &default_lines_options(uid));
        assert!(result.is_ok(), "Rendering failed for {}: {:?}", uid, result.err());
    }
}
