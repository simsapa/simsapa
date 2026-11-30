//! Removing a language with a bundle (`th` and the Thai Tipiṭaka) deletes the
//! bundle's rows under other languages (`pli/siam`) and keeps the other Pāli
//! editions; the installed-bundle query; the languages written to
//! `download_languages.txt` for the upgrade download.
//!
//! Runs on a database built in a temporary folder by the migrations, never on
//! the dist database, so the real `th` rows are not touched.

use diesel::prelude::*;
use diesel::sql_types::Text;
use diesel_migrations::MigrationHarness;

use simsapa_backend::app_data::download_languages_to_export;
use simsapa_backend::db::appdata::{delete_sutta_language_rows, installed_bundle_codes};
use simsapa_backend::db::APPDATA_MIGRATIONS;

fn temp_appdata(dir: &std::path::Path) -> SqliteConnection {
    let path = dir.join("appdata.sqlite3");
    let mut conn = SqliteConnection::establish(path.to_str().unwrap()).expect("open db");
    conn.run_pending_migrations(APPDATA_MIGRATIONS).expect("migrations");
    conn
}

fn insert(conn: &mut SqliteConnection, uid: &str) {
    let parts: Vec<&str> = uid.split('/').collect();
    diesel::sql_query(
        "INSERT INTO suttas (uid, sutta_ref, nikaya, language, source_uid) VALUES (?, 'REF', 'mn', ?, ?)",
    )
    .bind::<Text, _>(uid)
    .bind::<Text, _>(parts[1])
    .bind::<Text, _>(parts[2])
    .execute(conn)
    .expect("insert");
}

#[derive(QueryableByName)]
struct UidRow {
    #[diesel(sql_type = Text)]
    uid: String,
}

fn uids(conn: &mut SqliteConnection) -> Vec<String> {
    diesel::sql_query("SELECT uid FROM suttas ORDER BY uid")
        .load::<UidRow>(conn)
        .expect("uids")
        .into_iter()
        .map(|r| r.uid)
        .collect()
}

fn langs(conn: &mut SqliteConnection) -> Vec<String> {
    diesel::sql_query("SELECT DISTINCT language AS uid FROM suttas ORDER BY language")
        .load::<UidRow>(conn)
        .expect("langs")
        .into_iter()
        .map(|r| r.uid)
        .collect()
}

#[test]
fn test_removing_th_removes_the_bundle_and_keeps_other_pali() {
    let tmp = tempfile::tempdir().unwrap();
    let mut conn = temp_appdata(tmp.path());
    for uid in [
        "mn1/th/royal", "mn1/th/mbu", "mn1/th/dhiranando", "mn1/pli/siam",
        "mn1/pli/ms", "mn1/pli/cst", "mn1/en/sujato",
    ] {
        insert(&mut conn, uid);
    }
    assert_eq!(installed_bundle_codes(&mut conn).unwrap(), vec!["thai_tipitaka"]);

    let deleted = delete_sutta_language_rows(&mut conn, "th").unwrap();
    assert_eq!(deleted, 4);
    assert_eq!(uids(&mut conn), vec!["mn1/en/sujato", "mn1/pli/cst", "mn1/pli/ms"]);
    assert!(installed_bundle_codes(&mut conn).unwrap().is_empty());

    // A language without a bundle removes only its own rows.
    assert_eq!(delete_sutta_language_rows(&mut conn, "en").unwrap(), 1);
    assert_eq!(uids(&mut conn), vec!["mn1/pli/cst", "mn1/pli/ms"]);
}

#[test]
fn test_th_is_exported_with_bundle_rows_only_and_with_suttacentral_rows_only() {
    let tmp = tempfile::tempdir().unwrap();

    // Only the bundle: Thai translations and the Siam Rath Pāli.
    let mut conn = temp_appdata(&tmp.path().join("a").tap_mkdir());
    for uid in ["mn1/th/royal", "mn1/pli/siam", "mn1/pli/ms", "mn1/en/sujato"] {
        insert(&mut conn, uid);
    }
    let bundles = installed_bundle_codes(&mut conn).unwrap();
    assert_eq!(download_languages_to_export(langs(&mut conn), &bundles), vec!["th"]);

    // Only SuttaCentral Thai: no bundle.
    let mut conn = temp_appdata(&tmp.path().join("b").tap_mkdir());
    for uid in ["mn1/th/dhiranando", "mn1/pli/ms", "mn1/de/sabbamitta"] {
        insert(&mut conn, uid);
    }
    let bundles = installed_bundle_codes(&mut conn).unwrap();
    assert!(bundles.is_empty());
    assert_eq!(download_languages_to_export(langs(&mut conn), &bundles), vec!["de", "th"]);

    // A bundle whose only rows are under another language still brings back
    // its language.
    assert_eq!(
        download_languages_to_export(vec!["pli".into(), "en".into()], &["thai_tipitaka".to_string()]),
        vec!["th"]
    );
}

/// The uids in the sutta index at `dir`, a folder of `lang`.
fn indexed_uids(dir: &std::path::Path, lang: &str) -> Vec<String> {
    use tantivy::schema::Value;
    let folder = dir.file_name().and_then(|n| n.to_str()).unwrap();
    let index = simsapa_backend::search::indexer::open_or_create_index(
        dir,
        simsapa_backend::search::schema::build_sutta_schema_for_target(lang, folder),
        lang,
    )
    .expect("open index");
    let uid_field = index.schema().get_field("uid").unwrap();
    let searcher = index.reader().expect("reader").searcher();
    let mut out = Vec::new();
    for segment in searcher.segment_readers() {
        let store = segment.get_store_reader(1).expect("store");
        for doc_id in 0..segment.max_doc() {
            let doc: tantivy::TantivyDocument = store.get(doc_id).expect("doc");
            out.push(doc.get_first(uid_field).and_then(|v| v.as_str()).unwrap_or("").to_string());
        }
    }
    out.sort();
    out
}

#[test]
fn test_bundle_records_are_not_indexed_in_the_language_folders() {
    let tmp = tempfile::tempdir().unwrap();
    let mut conn = temp_appdata(tmp.path());
    for uid in ["mn1/th/royal", "mn1/th/dhiranando", "mn1/pli/siam", "mn1/pli/ms"] {
        insert(&mut conn, uid);
    }
    diesel::sql_query("UPDATE suttas SET content_plain = 'text'").execute(&mut conn).unwrap();
    drop(conn);

    let db = simsapa_backend::db::DatabaseHandle::new(tmp.path().join("appdata.sqlite3").to_str().unwrap())
        .expect("db handle");
    let index_dir = tmp.path().join("index");
    for lang in ["pli", "th"] {
        simsapa_backend::search::indexer::build_sutta_index(&db, &index_dir, lang).expect("build");
    }

    assert_eq!(indexed_uids(&index_dir.join("pli"), "pli"), vec!["mn1/pli/ms"]);
    assert_eq!(indexed_uids(&index_dir.join("th"), "th"), vec!["mn1/th/dhiranando"]);
}

/// The in-app rebuild plans one step per folder: the bundle's folders exist
/// only for a language that has bundle records, and each record is indexed in
/// exactly one folder.
#[test]
fn test_rebuild_targets_put_each_record_in_one_folder() {
    use simsapa_backend::search::indexer::{build_sutta_index_target, get_sutta_index_targets};

    let tmp = tempfile::tempdir().unwrap();
    let mut conn = temp_appdata(tmp.path());
    for uid in ["mn1/th/royal", "mn1/th/mbu", "mn1/th/dhiranando", "mn1/pli/siam", "mn1/pli/ms", "mn1/en/sujato"] {
        insert(&mut conn, uid);
    }
    diesel::sql_query("UPDATE suttas SET content_plain = 'text'").execute(&mut conn).unwrap();
    drop(conn);

    let db = simsapa_backend::db::DatabaseHandle::new(tmp.path().join("appdata.sqlite3").to_str().unwrap())
        .expect("db handle");
    let targets = get_sutta_index_targets(&db).expect("targets");
    let folders: Vec<(&str, &str)> = targets.iter().map(|t| (t.language.as_str(), t.folder.as_str())).collect();
    assert_eq!(folders, vec![
        ("en", "en"),
        ("pli", "pli"),
        ("pli", "pli.thai_tipitaka"),
        ("th", "th"),
        ("th", "th.thai_tipitaka"),
    ]);

    let index_dir = tmp.path().join("index");
    for t in &targets {
        build_sutta_index_target(&db, &index_dir, t).expect("build");
    }
    let schema_dir = |folder: &str| index_dir.join(folder);
    assert_eq!(indexed_uids(&schema_dir("pli"), "pli"), vec!["mn1/pli/ms"]);
    assert_eq!(indexed_uids(&schema_dir("th"), "th"), vec!["mn1/th/dhiranando"]);
    assert_eq!(indexed_uids(&schema_dir("th.thai_tipitaka"), "th"), vec!["mn1/th/mbu", "mn1/th/royal"]);
    assert_eq!(indexed_uids(&schema_dir("pli.thai_tipitaka"), "pli"), vec!["mn1/pli/siam"]);

    // Without Siam Rath rows there is no `pli.thai_tipitaka` step.
    let mut conn = SqliteConnection::establish(tmp.path().join("appdata.sqlite3").to_str().unwrap()).unwrap();
    diesel::sql_query("DELETE FROM suttas WHERE source_uid = 'siam'").execute(&mut conn).unwrap();
    drop(conn);
    let folders: Vec<String> = get_sutta_index_targets(&db).unwrap().into_iter().map(|t| t.folder).collect();
    assert!(!folders.contains(&"pli.thai_tipitaka".to_string()), "{folders:?}");
}

trait TapMkdir {
    fn tap_mkdir(self) -> Self;
}

impl TapMkdir for std::path::PathBuf {
    fn tap_mkdir(self) -> Self {
        std::fs::create_dir_all(&self).unwrap();
        self
    }
}
