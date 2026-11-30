//! Thai fulltext search: a language's several index folders (`th` and
//! `th.thai_tipitaka`), the `th_seg1_*` and `pli_thai1_*` analyzers, an index
//! that still names the legacy `th_stem`, and the snippet highlights on Thai.
//!
//! Every index is built in a temporary folder; nothing reads or writes the
//! dist database.

use std::path::Path;

use tantivy::doc;
use tantivy::schema::Schema;

use simsapa_backend::search::indexer::open_or_create_index;
use simsapa_backend::search::schema::{build_sutta_schema_for_target, build_sutta_schema_with};
use simsapa_backend::search::searcher::{field_tokenizer_name, FulltextSearcher, SearchFilters};
use simsapa_backend::search::tokenizer::AnalyzerSet;

/// Write `(uid, source_uid, content)` records into a new sutta index folder.
fn write_index(dir: &Path, schema: Schema, lang: &str, records: &[(&str, &str, &str)]) {
    let index = open_or_create_index(dir, schema, lang).expect("index");
    let s = index.schema();
    let f = |name: &str| s.get_field(name).unwrap();
    let mut writer: tantivy::IndexWriter = index.writer(15_000_000).expect("writer");
    for (uid, source, content) in records {
        writer
            .add_document(doc!(
                f("uid") => *uid,
                f("uid_rev") => uid.chars().rev().collect::<String>(),
                f("title") => "",
                f("language") => lang,
                f("source_uid") => *source,
                f("sutta_ref") => "",
                f("nikaya") => "mn",
                f("content") => *content,
                f("content_exact") => *content,
                f("is_mula") => true,
                f("is_commentary") => false,
                f("has_other_edition") => false,
            ))
            .expect("add");
    }
    writer.commit().expect("commit");
}

fn lang_filter(lang: &str) -> SearchFilters {
    SearchFilters { lang: Some(lang.to_string()), lang_include: true, ..Default::default() }
}

fn found_uids(searcher: &FulltextSearcher, query: &str, filters: &SearchFilters) -> Vec<String> {
    let (_, results) = searcher.search_suttas_with_count(query, filters, 20, 0).expect("search");
    let mut uids: Vec<String> = results.into_iter().map(|r| r.uid).collect();
    uids.sort();
    uids.dedup();
    uids
}

/// `th/` and `th.thai_tipitaka/` with the app's schemas, `pli.thai_tipitaka/`
/// with the Siam Rath analyzers, and `pli/`.
fn bundle_layout(suttas_dir: &Path) {
    write_index(
        &suttas_dir.join("th"),
        build_sutta_schema_for_target("th", "th"),
        "th",
        &[("mn1/th/dhiranando", "dhiranando", "ภิกษุทั้งหลายเราจักแสดงธรรม")],
    );
    write_index(
        &suttas_dir.join("th.thai_tipitaka"),
        build_sutta_schema_for_target("th", "th.thai_tipitaka"),
        "th",
        &[
            ("mn1/th/royal", "royal", "พระผู้มีพระภาคตรัสเรียกภิกษุทั้งหลายว่า"),
            ("mn2/th/royal", "royal", "ท่านอนาถบิณฑิกคฤหบดีเข้าไปเฝ้า"),
        ],
    );
    write_index(
        &suttas_dir.join("pli.thai_tipitaka"),
        build_sutta_schema_for_target("pli", "pli.thai_tipitaka"),
        "pli",
        &[("dn1/pli/siam", "siam", "เอวมฺเม สุตํ ฯ เอกํ สมยํ ภควา ปฏิจฺจสมุปฺปาทปจฺจยาการวิภงฺค")],
    );
    write_index(
        &suttas_dir.join("pli"),
        build_sutta_schema_for_target("pli", "pli"),
        "pli",
        &[("dn1/pli/ms", "ms", "evaṁ me sutaṁ ekaṁ samayaṁ bhagavā")],
    );
}

fn open_searcher(suttas_dir: &Path) -> FulltextSearcher {
    FulltextSearcher::open_from_dirs(suttas_dir, &suttas_dir.join("no-dict"), None).expect("open")
}

#[test]
fn test_a_language_filter_searches_every_folder_of_the_language() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    bundle_layout(&suttas_dir);
    let searcher = open_searcher(&suttas_dir);

    // Each folder is one index: the count is of folders, not of languages.
    assert_eq!(searcher.index_counts().sutta.opened, 4);

    assert_eq!(
        found_uids(&searcher, "ภิกษุ", &lang_filter("th")),
        vec!["mn1/th/dhiranando", "mn1/th/royal"]
    );
    // A word of the project list is found whole.
    assert_eq!(found_uids(&searcher, "อนาถบิณฑิก", &lang_filter("th")), vec!["mn2/th/royal"]);
    // No language filter: every folder.
    assert_eq!(
        found_uids(&searcher, "ภิกษุ", &SearchFilters::default()),
        vec!["mn1/th/dhiranando", "mn1/th/royal"]
    );
    // Another language's filter leaves the Thai folders out.
    assert!(found_uids(&searcher, "ภิกษุ", &lang_filter("en")).is_empty());
}

#[test]
fn test_siam_rath_is_found_under_pli() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    bundle_layout(&suttas_dir);
    let searcher = open_searcher(&suttas_dir);

    assert_eq!(found_uids(&searcher, "สุตํ", &lang_filter("pli")), vec!["dn1/pli/siam"]);
    // A 29-character compound is indexed, not dropped by the byte limit.
    assert_eq!(found_uids(&searcher, "ปฏิจฺจสมุปฺปาทปจฺจยาการวิภงฺค", &lang_filter("pli")), vec!["dn1/pli/siam"]);
    assert_eq!(found_uids(&searcher, "sutam", &lang_filter("pli")), vec!["dn1/pli/ms"]);
    assert!(found_uids(&searcher, "สุตํ", &lang_filter("th")).is_empty());
}

#[test]
fn test_each_folder_records_its_own_analyzers() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    bundle_layout(&suttas_dir);

    for (folder, lang, content, title) in [
        ("th", "th", "th_seg1_stem", "th_seg1_fold"),
        ("th.thai_tipitaka", "th", "th_seg1_stem", "th_seg1_fold"),
        ("pli.thai_tipitaka", "pli", "pli_thai1_stem", "simple_fold"),
        ("pli", "pli", "pli_stem", "simple_fold"),
    ] {
        let index = open_or_create_index(&suttas_dir.join(folder), build_sutta_schema_for_target(lang, folder), lang).unwrap();
        assert_eq!(field_tokenizer_name(&index, "content").as_deref(), Some(content), "{folder}");
        assert_eq!(field_tokenizer_name(&index, "title").as_deref(), Some(title), "{folder}");
    }
}

/// One searcher holds an index that names the legacy `th_stem` (as the 1.3
/// release built it) beside one with `th_seg1_*`, and parses the query of each
/// with that index's own analyzers.
#[test]
fn test_a_legacy_th_stem_index_and_a_th_seg1_index_are_both_searched() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    let legacy = AnalyzerSet {
        stem: "th_stem".to_string(),
        normalize: "th_normalize".to_string(),
        fold: "simple_fold".to_string(),
    };
    // The legacy analyzer splits at spaces only, so its text is spaced.
    write_index(
        &suttas_dir.join("th"),
        build_sutta_schema_with(&legacy),
        "th",
        &[("mn1/th/siam_rath", "siam_rath", "ภิกษุ ทั้งหลาย")],
    );
    write_index(
        &suttas_dir.join("th.thai_tipitaka"),
        build_sutta_schema_for_target("th", "th.thai_tipitaka"),
        "th",
        &[("mn1/th/royal", "royal", "ภิกษุทั้งหลาย")],
    );
    let searcher = open_searcher(&suttas_dir);
    assert_eq!(found_uids(&searcher, "ภิกษุ", &lang_filter("th")), vec!["mn1/th/royal", "mn1/th/siam_rath"]);

    let debug = searcher.debug_query("ภิกษุ", &lang_filter("th")).expect("debug").debug_text;
    assert!(debug.contains("Tokens (th_stem):"), "{debug}");
    assert!(debug.contains("Tokens (th_seg1_stem):"), "{debug}");
    assert!(debug.contains("index folder th.thai_tipitaka"), "{debug}");
}

#[test]
fn test_thai_snippet_highlights_the_whole_word() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    write_index(
        &suttas_dir.join("th.thai_tipitaka"),
        build_sutta_schema_for_target("th", "th.thai_tipitaka"),
        "th",
        &[("mn1/th/royal", "royal", "พระผู้มีพระภาคตรัสเรียกภิกษุทั้งหลายว่า ดูกรภิกษุทั้งหลาย")],
    );
    let searcher = open_searcher(&suttas_dir);

    let (_, results) = searcher.search_suttas_with_count("ภิกษุ", &lang_filter("th"), 20, 0).unwrap();
    assert_eq!(results.len(), 1);
    let snippet = &results[0].snippet;
    assert!(snippet.contains(">ภิกษุ</span>"), "{snippet}");
    assert!(!snippet.contains(">ภิกษุทั้งหลาย</span>"), "{snippet}");

    // Show All Snippets re-tokenizes the content with the index's own
    // analyzer, read from its schema: one row per occurrence.
    let filters = SearchFilters { show_all_snippets: true, ..lang_filter("th") };
    let (_, rows) = searcher.search_suttas_with_count("ภิกษุ", &filters, 20, 0).unwrap();
    assert_eq!(rows.len(), 2, "{:?}", rows.iter().map(|r| &r.snippet).collect::<Vec<_>>());
    for r in &rows {
        assert!(r.snippet.contains(">ภิกษุ</span>"), "{}", r.snippet);
    }
}

/// A `th` folder built with the legacy `th_stem` is replaced by the build,
/// which uses `th_seg1_*`; Tantivy would refuse to open it with the new schema.
#[test]
fn test_building_over_a_legacy_th_index_replaces_it() {
    use diesel::prelude::*;
    use diesel_migrations::MigrationHarness;

    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("appdata.sqlite3");
    let mut conn = SqliteConnection::establish(db_path.to_str().unwrap()).unwrap();
    conn.run_pending_migrations(simsapa_backend::db::APPDATA_MIGRATIONS).unwrap();
    diesel::sql_query(
        "INSERT INTO suttas (uid, sutta_ref, nikaya, language, source_uid, content_plain) \
         VALUES ('mn1/th/dhiranando', 'MN 1', 'mn', 'th', 'dhiranando', 'ภิกษุทั้งหลาย')",
    )
    .execute(&mut conn)
    .unwrap();
    drop(conn);

    let index_dir = tmp.path().join("suttas");
    let legacy = AnalyzerSet {
        stem: "th_stem".to_string(),
        normalize: "th_normalize".to_string(),
        fold: "simple_fold".to_string(),
    };
    write_index(&index_dir.join("th"), build_sutta_schema_with(&legacy), "th", &[("old/th/x", "x", "ภิกษุ")]);

    let db = simsapa_backend::db::DatabaseHandle::new(db_path.to_str().unwrap()).unwrap();
    simsapa_backend::search::indexer::build_sutta_index(&db, &index_dir, "th").expect("build");

    let searcher = open_searcher(&index_dir);
    assert_eq!(found_uids(&searcher, "ภิกษุ", &lang_filter("th")), vec!["mn1/th/dhiranando"]);
}
