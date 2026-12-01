//! Thai fulltext search: a language's several index folders (`th` and
//! `th.thai_tipitaka`), the `th_seg2_*` and `pli_thai2_*` analyzers (compound
//! parts, character folds, phinthu), indexes that still name `th_seg1_*` or
//! the legacy `th_stem`, and the snippet highlights on Thai.
//!
//! Every index is built in a temporary folder; nothing reads or writes the
//! dist database.

use std::path::Path;

use tantivy::doc;
use tantivy::schema::Schema;

use simsapa_backend::search::indexer::open_or_create_index;
use simsapa_backend::search::schema::{build_sutta_schema_for_target, build_sutta_schema_with};
use simsapa_backend::search::searcher::{field_tokenizer_name, FulltextSearcher, SearchFilters};
use simsapa_backend::search::tokenizer::{
    AnalyzerSet, PLI_THAI1_NORMALIZE, PLI_THAI1_STEM, TH_SEG1_FOLD, TH_SEG1_NORMALIZE, TH_SEG1_STEM,
};

fn th_seg1_set() -> AnalyzerSet {
    AnalyzerSet { stem: TH_SEG1_STEM.to_string(), normalize: TH_SEG1_NORMALIZE.to_string(), fold: TH_SEG1_FOLD.to_string() }
}

fn legacy_th_set() -> AnalyzerSet {
    AnalyzerSet { stem: "th_stem".to_string(), normalize: "th_normalize".to_string(), fold: "simple_fold".to_string() }
}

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
        ("th", "th", "th_seg2_stem", "th_seg2_fold"),
        ("th.thai_tipitaka", "th", "th_seg2_stem", "th_seg2_fold"),
        ("pli.thai_tipitaka", "pli", "pli_thai2_stem", "simple_fold"),
        ("pli", "pli", "pli_stem", "simple_fold"),
    ] {
        let index = open_or_create_index(&suttas_dir.join(folder), build_sutta_schema_for_target(lang, folder), lang).unwrap();
        assert_eq!(field_tokenizer_name(&index, "content").as_deref(), Some(content), "{folder}");
        assert_eq!(field_tokenizer_name(&index, "title").as_deref(), Some(title), "{folder}");
    }
}

/// One searcher holds an index that names the legacy `th_stem` (as the 1.3
/// release built it) beside one with `th_seg2_*`, and parses the query of each
/// with that index's own analyzers.
#[test]
fn test_a_legacy_th_stem_index_and_a_th_seg2_index_are_both_searched() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    // The legacy analyzer splits at spaces only, so its text is spaced.
    write_index(
        &suttas_dir.join("th"),
        build_sutta_schema_with(&legacy_th_set()),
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
    assert!(debug.contains("Tokens (th_seg2_stem):"), "{debug}");
    assert!(debug.contains("index folder th.thai_tipitaka"), "{debug}");
}

/// Indexes built with the v1 analyzers (`th_seg1_*`, `pli_thai1_*`) still
/// open and search: their names stay registered with their own behaviour.
#[test]
fn test_v1_indexes_still_open_and_search() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    write_index(
        &suttas_dir.join("th.thai_tipitaka"),
        build_sutta_schema_with(&th_seg1_set()),
        "th",
        &[("mn1/th/royal", "royal", "ภิกษุทั้งหลายมีสติ")],
    );
    let siam_v1 = AnalyzerSet {
        stem: PLI_THAI1_STEM.to_string(),
        normalize: PLI_THAI1_NORMALIZE.to_string(),
        fold: "simple_fold".to_string(),
    };
    write_index(
        &suttas_dir.join("pli.thai_tipitaka"),
        build_sutta_schema_with(&siam_v1),
        "pli",
        &[("dn1/pli/siam", "siam", "เอวมฺเม สุตํ ฯ")],
    );
    let searcher = open_searcher(&suttas_dir);
    assert_eq!(found_uids(&searcher, "ภิกษุ", &lang_filter("th")), vec!["mn1/th/royal"]);
    // v1 keeps compounds whole: a part is not found.
    assert!(found_uids(&searcher, "สติ", &lang_filter("th")).is_empty());
    assert_eq!(found_uids(&searcher, "มีสติ", &lang_filter("th")), vec!["mn1/th/royal"]);
    assert_eq!(found_uids(&searcher, "สุตํ", &lang_filter("pli")), vec!["dn1/pli/siam"]);
}

/// A th index with v2: compound parts, character variants and phinthu.
fn th_v2_layout(suttas_dir: &Path) {
    write_index(
        &suttas_dir.join("th.thai_tipitaka"),
        build_sutta_schema_for_target("th", "th.thai_tipitaka"),
        "th",
        &[
            ("mn1/th/royal", "royal", "ภิกษุนั้นเป็นผู้มีสติ"),
            ("mn2/th/royal", "royal", "ท่านจงกําหนดรู้ทุกข์"),
            ("mn3/th/royal", "royal", "อริยสัจ ๔ ประการ"),
            ("mn4/th/mbu", "mbu", "บรรลุป\u{F700}มฌาน"),
            ("mn5/th/mbu", "mbu", "บทว่า ปฏิจฺจสมุปฺปาโท คือ"),
        ],
    );
}

#[test]
fn test_th_seg2_finds_compound_parts_and_character_variants() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    th_v2_layout(&suttas_dir);
    let searcher = open_searcher(&suttas_dir);
    let th = lang_filter("th");

    // A compound part (`มีสติ` → `มี·สติ`).
    assert_eq!(found_uids(&searcher, "สติ", &th), vec!["mn1/th/royal"]);
    assert_eq!(found_uids(&searcher, "มีสติ", &th), vec!["mn1/th/royal"]);
    // `ํา` in the text, `ำ` in the query, and the reverse.
    assert_eq!(found_uids(&searcher, "กำหนดรู้", &th), vec!["mn2/th/royal"]);
    assert_eq!(found_uids(&searcher, "กําหนดรู้", &th), vec!["mn2/th/royal"]);
    // Thai digits in the text, Arabic in the query, and the reverse.
    assert_eq!(found_uids(&searcher, "อริยสัจ 4", &th), vec!["mn3/th/royal"]);
    assert_eq!(found_uids(&searcher, "๔", &th), vec!["mn3/th/royal"]);
    // The private-use ฐ in the text.
    assert_eq!(found_uids(&searcher, "ปฐมฌาน", &th), vec!["mn4/th/mbu"]);
    assert_eq!(found_uids(&searcher, "ปฐม", &th), vec!["mn4/th/mbu"]);
    // A Pāli quote, with and without phinthu.
    assert_eq!(found_uids(&searcher, "ปฏิจฺจสมุปฺปาโท", &th), vec!["mn5/th/mbu"]);
    assert_eq!(found_uids(&searcher, "ปฏิจจสมุปปาโท", &th), vec!["mn5/th/mbu"]);
}

#[test]
fn test_siam_rath_v2_stems_ignores_phinthu_and_drops_roman_queries() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    bundle_layout(&suttas_dir);
    write_index(
        &suttas_dir.join("pli.thai_tipitaka"),
        build_sutta_schema_for_target("pli", "pli.thai_tipitaka"),
        "pli",
        &[
            ("dn1/pli/siam", "siam", "เอวมฺเม สุตํ ฯ เอกํ สมยํ ภควา"),
            ("sn12.1/pli/siam", "siam", "อยํ วุจฺจติ ภิกฺขเว ปฏิจฺจสมุปฺปาโท ฯ"),
        ],
    );
    let searcher = open_searcher(&suttas_dir);
    let pli = lang_filter("pli");

    // Another inflected form, and the spelling without phinthu.
    assert_eq!(found_uids(&searcher, "ปฏิจฺจสมุปฺปาท", &pli), vec!["sn12.1/pli/siam"]);
    assert_eq!(found_uids(&searcher, "ปฏิจจสมุปปาท", &pli), vec!["sn12.1/pli/siam"]);
    // A Roman query never finds Siam Rath, only the Roman edition.
    assert_eq!(found_uids(&searcher, "evam", &pli), vec!["dn1/pli/ms"]);
    assert_eq!(found_uids(&searcher, "sutam", &SearchFilters::default()), vec!["dn1/pli/ms"]);
    // A mixed query: the Roman word drops out of the Siam Rath query.
    assert_eq!(found_uids(&searcher, "ภิกฺขเว bhikkhave", &pli), vec!["sn12.1/pli/siam"]);
}

/// The query `สติ` ranks a whole-word match above a compound-part match:
/// `content_exact` keeps newmm's whole words and is boosted. The whole-word
/// document is the longer one, so length alone would rank it second.
#[test]
fn test_whole_word_ranks_above_compound_part() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    write_index(
        &suttas_dir.join("th"),
        build_sutta_schema_for_target("th", "th"),
        "th",
        &[("mn2/th/x", "x", "ภิกษุเป็นผู้มีสติ"), ("mn1/th/x", "x", "ภิกษุตั้ง สติ ไว้ดีแล้ว")],
    );
    let searcher = open_searcher(&suttas_dir);
    let (_, results) = searcher.search_suttas_with_count("สติ", &lang_filter("th"), 20, 0).unwrap();
    let uids: Vec<&str> = results.iter().map(|r| r.uid.as_str()).collect();
    assert_eq!(uids, vec!["mn1/th/x", "mn2/th/x"], "{:?}", results.iter().map(|r| r.score).collect::<Vec<_>>());
}

/// A hit on a compound part highlights the part only, and a hit after a
/// folded `ํา` or Thai digit highlights the right characters (the offsets map
/// back to the original text).
#[test]
fn test_th_seg2_snippet_highlights_point_into_the_original_text() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    write_index(
        &suttas_dir.join("th"),
        build_sutta_schema_for_target("th", "th"),
        "th",
        &[("mn1/th/x", "x", "กําหนด ๑๒ ครั้ง ภิกษุเป็นผู้มีสติ")],
    );
    let searcher = open_searcher(&suttas_dir);
    let th = lang_filter("th");

    let snippet_for = |q: &str| {
        let (_, results) = searcher.search_suttas_with_count(q, &th, 20, 0).unwrap();
        assert_eq!(results.len(), 1, "{q}");
        results[0].snippet.clone()
    };
    let s = snippet_for("สติ");
    assert!(s.contains("มี<span") && s.contains(">สติ</span>"), "{s}");
    assert!(s.contains("กําหนด ๑๒"), "{s}");
    let s = snippet_for("12");
    assert!(s.contains(">๑๒</span>"), "{s}");
    let s = snippet_for("กำหนด");
    assert!(s.contains(">กําหนด</span>"), "{s}");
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

/// A `th` folder built with the legacy `th_stem` or with `th_seg1_*` is
/// replaced by the build, which uses `th_seg2_*`; Tantivy would refuse to open
/// it with the new schema.
#[test]
fn test_building_over_a_legacy_th_index_replaces_it() {
    for old_set in [legacy_th_set(), th_seg1_set()] {
        building_over_an_old_th_index_replaces_it(&old_set);
    }
}

fn building_over_an_old_th_index_replaces_it(old_set: &AnalyzerSet) {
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
    write_index(&index_dir.join("th"), build_sutta_schema_with(old_set), "th", &[("old/th/x", "x", "ภิกษุ")]);

    let db = simsapa_backend::db::DatabaseHandle::new(db_path.to_str().unwrap()).unwrap();
    simsapa_backend::search::indexer::build_sutta_index(&db, &index_dir, "th").expect("build");

    let searcher = open_searcher(&index_dir);
    assert_eq!(found_uids(&searcher, "ภิกษุ", &lang_filter("th")), vec!["mn1/th/dhiranando"], "{}", old_set.stem);
    drop(searcher);
    let index = tantivy::Index::open_in_dir(index_dir.join("th")).unwrap();
    assert_eq!(field_tokenizer_name(&index, "content").as_deref(), Some("th_seg2_stem"), "{}", old_set.stem);
}

/// Write one `(uid, content)` record into a dictionary index folder.
fn write_dict_index(dir: &Path, schema: Schema, uid: &str, content: &str) {
    let index = open_or_create_index(dir, schema, "th").expect("index");
    let s = index.schema();
    let f = |name: &str| s.get_field(name).unwrap();
    let mut writer: tantivy::IndexWriter = index.writer(15_000_000).expect("writer");
    writer
        .add_document(doc!(
            f("uid") => uid,
            f("uid_rev") => uid.chars().rev().collect::<String>(),
            f("word") => "",
            f("synonyms") => "",
            f("language") => "th",
            f("source_uid") => "old",
            f("nikaya_group_path") => "",
            f("content") => content,
            f("content_exact") => content,
            f("is_bold_definition") => false,
        ))
        .expect("add");
    writer.commit().expect("commit");
}

/// Write one `(spine_item_uid, content)` record into a library index folder.
fn write_library_index(dir: &Path, schema: Schema, uid: &str, content: &str) {
    let index = open_or_create_index(dir, schema, "th").expect("index");
    let s = index.schema();
    let f = |name: &str| s.get_field(name).unwrap();
    let mut writer: tantivy::IndexWriter = index.writer(15_000_000).expect("writer");
    writer
        .add_document(doc!(
            f("spine_item_uid") => uid,
            f("spine_item_uid_rev") => uid.chars().rev().collect::<String>(),
            f("book_uid") => "old",
            f("book_title") => "",
            f("author") => "",
            f("title") => "",
            f("language") => "th",
            f("content") => content,
            f("content_exact") => content,
        ))
        .expect("add");
    writer.commit().expect("commit");
}

/// A Thai phrase typed without spaces, a word inside a compound, and the
/// record the old index held (which the rebuild removes).
fn assert_thai_queries(found: impl Fn(&str) -> Vec<String>, expected_uid: &str, what: &str) {
    assert_eq!(found("ได้สดับ"), vec![expected_uid.to_string()], "{what}: phrase");
    assert_eq!(found("สติ"), vec![expected_uid.to_string()], "{what}: compound part");
    assert!(found("เก่า").is_empty(), "{what}: the old index's record is gone");
}

const THAI_DOC_TEXT: &str = "ข้าพเจ้าได้สดับมาอย่างนี้ ภิกษุเป็นผู้มีสติ";

/// A `th` dictionary folder built with the legacy `th_stem` is replaced by a
/// full build, which uses `th_seg2_*`; a Thai phrase query then finds the
/// definition.
#[test]
fn test_a_thai_dictionary_index_is_rebuilt_with_th_seg2() {
    use diesel::prelude::*;
    use diesel_migrations::MigrationHarness;
    use simsapa_backend::search::schema::build_dict_schema_with;

    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("dictionaries.sqlite3");
    let mut conn = SqliteConnection::establish(db_path.to_str().unwrap()).unwrap();
    conn.run_pending_migrations(simsapa_backend::db::DICTIONARIES_MIGRATIONS).unwrap();
    diesel::sql_query(
        "INSERT INTO dictionaries (id, label, title, dict_type, is_user_imported, language) \
         VALUES (1, 'dummy-th', 'Dummy', 'stardict', 1, 'th')",
    )
    .execute(&mut conn)
    .unwrap();
    diesel::sql_query(format!(
        "INSERT INTO dict_words (id, dictionary_id, dict_label, uid, word, word_ascii, language, definition_plain) \
         VALUES (1, 1, 'dummy-th', 'สดับ/dummy-th', 'สดับ', 'sdab', 'th', '{THAI_DOC_TEXT}')"
    ))
    .execute(&mut conn)
    .unwrap();
    drop(conn);

    let index_dir = tmp.path().join("dict_words");
    write_dict_index(&index_dir.join("th"), build_dict_schema_with(&legacy_th_set()), "old/dummy", "เก่า");

    let db = simsapa_backend::db::DatabaseHandle::new(db_path.to_str().unwrap()).unwrap();
    simsapa_backend::search::indexer::build_dict_index(&db, &index_dir, "th").expect("build");

    let index = tantivy::Index::open_in_dir(index_dir.join("th")).unwrap();
    assert_eq!(field_tokenizer_name(&index, "content").as_deref(), Some("th_seg2_stem"));
    assert_eq!(field_tokenizer_name(&index, "content_exact").as_deref(), Some("th_seg2_normalize"));
    assert_eq!(field_tokenizer_name(&index, "word").as_deref(), Some("simple_fold"));
    drop(index);

    let searcher = FulltextSearcher::open_from_dirs(&tmp.path().join("no-suttas"), &index_dir, None).expect("open");
    let found = |q: &str| {
        let (_, results) = searcher.search_dict_words_with_count(q, &lang_filter("th"), 20, 0).expect("search");
        results.into_iter().map(|r| r.uid).collect::<Vec<_>>()
    };
    assert_thai_queries(found, "สดับ/dummy-th", "dictionary");
}

/// The same for a `th` library folder: a Thai EPUB's chapters.
#[test]
fn test_a_thai_library_index_is_rebuilt_with_th_seg2() {
    use diesel::prelude::*;
    use diesel_migrations::MigrationHarness;
    use simsapa_backend::search::schema::build_library_schema_with;

    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("appdata.sqlite3");
    let mut conn = SqliteConnection::establish(db_path.to_str().unwrap()).unwrap();
    conn.run_pending_migrations(simsapa_backend::db::APPDATA_MIGRATIONS).unwrap();
    diesel::sql_query(
        "INSERT INTO books (id, uid, document_type, title, author, language) \
         VALUES (1, 'dummy-th-book', 'epub', 'หนังสือ', 'ผู้แต่ง', 'th')",
    )
    .execute(&mut conn)
    .unwrap();
    diesel::sql_query(format!(
        "INSERT INTO book_spine_items (id, book_id, book_uid, spine_item_uid, spine_index, resource_path, title, content_plain) \
         VALUES (1, 1, 'dummy-th-book', 'dummy-th-book.0', 0, 'ch0.xhtml', 'บทที่หนึ่ง', '{THAI_DOC_TEXT}')"
    ))
    .execute(&mut conn)
    .unwrap();
    drop(conn);

    let index_dir = tmp.path().join("library");
    write_library_index(&index_dir.join("th"), build_library_schema_with(&legacy_th_set()), "old.0", "เก่า");

    let db = simsapa_backend::db::DatabaseHandle::new(db_path.to_str().unwrap()).unwrap();
    simsapa_backend::search::indexer::build_library_index(&db, &index_dir, "th").expect("build");

    let index = tantivy::Index::open_in_dir(index_dir.join("th")).unwrap();
    assert_eq!(field_tokenizer_name(&index, "content").as_deref(), Some("th_seg2_stem"));
    assert_eq!(field_tokenizer_name(&index, "content_exact").as_deref(), Some("th_seg2_normalize"));
    assert_eq!(field_tokenizer_name(&index, "title").as_deref(), Some("simple_fold"));
    drop(index);

    let searcher = FulltextSearcher::open_from_dirs(&tmp.path().join("no-suttas"), &tmp.path().join("no-dict"), Some(&index_dir)).expect("open");
    let found = |q: &str| {
        let (_, results) = searcher.search_library_with_count(q, &lang_filter("th"), 20, 0).expect("search");
        results.into_iter().map(|r| r.uid).collect::<Vec<_>>()
    };
    assert_thai_queries(found, "dummy-th-book.0", "library");
}

/// After a release upgrade the restored books are added to the library index
/// of their language (`index_restored_books()`); the chapter language rule is
/// `effective_library_language()`. Without an `index/` folder nothing is
/// written: the app builds every index then.
#[test]
fn test_restored_books_are_added_to_the_library_index() {
    use diesel::prelude::*;
    use diesel_migrations::MigrationHarness;
    use simsapa_backend::search::indexer::{effective_library_language, index_restored_books};

    assert_eq!(effective_library_language(Some("TH"), Some("en")), "th");
    assert_eq!(effective_library_language(Some(""), Some("th")), "th");
    assert_eq!(effective_library_language(None, None), "en");

    let tmp = tempfile::tempdir().unwrap();
    let db_path = tmp.path().join("appdata.sqlite3");
    let mut conn = SqliteConnection::establish(db_path.to_str().unwrap()).unwrap();
    conn.run_pending_migrations(simsapa_backend::db::APPDATA_MIGRATIONS).unwrap();
    diesel::sql_query(
        "INSERT INTO books (id, uid, document_type, title, author, language) \
         VALUES (1, 'dummy-th-book', 'epub', 'หนังสือ', 'ผู้แต่ง', 'th')",
    )
    .execute(&mut conn)
    .unwrap();
    diesel::sql_query(format!(
        "INSERT INTO book_spine_items (id, book_id, book_uid, spine_item_uid, spine_index, resource_path, title, content_plain) \
         VALUES (1, 1, 'dummy-th-book', 'dummy-th-book.0', 0, 'ch0.xhtml', 'บทที่หนึ่ง', '{THAI_DOC_TEXT}')"
    ))
    .execute(&mut conn)
    .unwrap();
    drop(conn);
    let db = simsapa_backend::db::DatabaseHandle::new(db_path.to_str().unwrap()).unwrap();
    let langs: std::collections::BTreeSet<String> = ["th".to_string()].into();

    // No index folder: nothing is created.
    let index_dir = tmp.path().join("index");
    let library_dir = index_dir.join("library");
    index_restored_books(&db, &index_dir, &library_dir, &langs).expect("no index");
    assert!(!index_dir.exists());

    // The upgrade's index folder, without a `th` library folder.
    std::fs::create_dir_all(&library_dir).unwrap();
    index_restored_books(&db, &index_dir, &library_dir, &langs).expect("index");
    let searcher = FulltextSearcher::open_from_dirs(&tmp.path().join("no-suttas"), &tmp.path().join("no-dict"), Some(&library_dir)).expect("open");
    let (_, results) = searcher.search_library_with_count("ได้สดับ", &lang_filter("th"), 20, 0).expect("search");
    assert_eq!(results.into_iter().map(|r| r.uid).collect::<Vec<_>>(), vec!["dummy-th-book.0"]);
}

/// The query debug report on a `th_seg2` folder shows the folded query and
/// the tokens of both fields: `มีสติ` is split in `content` and whole in
/// `content_exact`. A `pli_thai2` folder shows the phinthu removed in
/// `content` only. A Roman-script folder keeps the stemming line.
#[test]
fn test_debug_query_shows_the_fold_and_both_fields_on_thai_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let suttas_dir = tmp.path().join("suttas");
    bundle_layout(&suttas_dir);
    let searcher = open_searcher(&suttas_dir);

    let th = searcher.debug_query("มีสติ", &lang_filter("th")).expect("debug").debug_text;
    assert!(th.contains("Tokens (th_seg2_stem):      มี, สติ"), "{th}");
    assert!(th.contains("Tokens (th_seg2_normalize): มีสติ"), "{th}");
    assert!(th.contains("Folded text (th_seg2_stem):      มีสติ"), "{th}");
    assert!(th.contains("content differs from content_exact"), "{th}");
    assert!(!th.contains("Stemming effect"), "{th}");

    let variant = searcher.debug_query("กําหนด ๔", &lang_filter("th")).expect("debug").debug_text;
    assert!(variant.contains("Folded text (th_seg2_stem):      กำหนด 4"), "{variant}");
    assert!(variant.contains("Folded text (th_seg2_normalize): กำหนด 4"), "{variant}");

    let siam = searcher.debug_query("ปฏิจฺจ", &lang_filter("pli")).expect("debug").debug_text;
    assert!(siam.contains("Folded text (pli_thai2_stem):      ปฏิจจ"), "{siam}");
    assert!(siam.contains("Folded text (pli_thai2_normalize): ปฏิจฺจ"), "{siam}");
    // The `pli` folder has no fold.
    assert!(siam.contains("Stemming effect"), "{siam}");
}
