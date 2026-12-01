//! `import_suttas_from_db()`, the copy used by the language and bundle
//! downloads: rows are replaced by uid, never duplicated, NULL range columns
//! are filled from the uid, filled ones are kept, and the FTS5 index stays in
//! step.
//!
//! Runs on databases built in a temporary folder by the migrations and the
//! `scripts/` SQL, never on the dist database.

use std::fs;
use std::path::Path;

use diesel::prelude::*;
use diesel::sql_types::{BigInt, Nullable, Text};
use diesel_migrations::MigrationHarness;

use simsapa_backend::asset_helpers::{import_suttas_from_db, is_sutta_import_db_name};
use simsapa_backend::db::fts5_integrity_check;
use simsapa_backend::db::fts_scripts::{run_fts5_script, FtsScript};
use simsapa_backend::db::APPDATA_MIGRATIONS;

fn open(path: &Path) -> SqliteConnection {
    SqliteConnection::establish(path.to_str().unwrap()).expect("open db")
}

fn insert_sutta(conn: &mut SqliteConnection, uid: &str, text: &str, range_group: Option<&str>) {
    diesel::sql_query(
        "INSERT INTO suttas (uid, sutta_ref, nikaya, language, source_uid, title, content_plain, \
         sutta_range_group, sutta_range_start, sutta_range_end) \
         VALUES (?, 'REF', 'mn', 'th', 'dummy', 'Title', ?, ?, \
         CASE WHEN ? IS NULL THEN NULL ELSE 7 END, CASE WHEN ? IS NULL THEN NULL ELSE 7 END)",
    )
    .bind::<Text, _>(uid)
    .bind::<Text, _>(text)
    .bind::<Nullable<Text>, _>(range_group)
    .bind::<Nullable<Text>, _>(range_group)
    .bind::<Nullable<Text>, _>(range_group)
    .execute(conn)
    .expect("insert sutta");
}

#[derive(QueryableByName, Debug, PartialEq)]
struct Row {
    #[diesel(sql_type = Text)]
    uid: String,
    #[diesel(sql_type = Nullable<Text>)]
    content_plain: Option<String>,
    #[diesel(sql_type = Nullable<Text>)]
    sutta_range_group: Option<String>,
    #[diesel(sql_type = Nullable<BigInt>)]
    sutta_range_start: Option<i64>,
}

fn rows(conn: &mut SqliteConnection) -> Vec<Row> {
    diesel::sql_query(
        "SELECT uid, content_plain, sutta_range_group, CAST(sutta_range_start AS INTEGER) AS sutta_range_start \
         FROM suttas ORDER BY uid",
    )
    .load(conn)
    .expect("rows")
}

#[test]
fn test_import_replaces_by_uid_and_fills_ranges() {
    let tmp = tempfile::tempdir().unwrap();
    let appdata_path = tmp.path().join("appdata.sqlite3");
    {
        let mut conn = open(&appdata_path);
        conn.run_pending_migrations(APPDATA_MIGRATIONS).expect("appdata migrations");
        run_fts5_script(&mut conn, FtsScript::Appdata).expect("appdata FTS script");
        insert_sutta(&mut conn, "mn1/th/dummy", "the old alphaword text", Some("old"));
        insert_sutta(&mut conn, "mn9/th/dummy", "a kept zuluword text", Some("kept"));
    }

    // A folder name that a `file:` URI would have to escape.
    let import_dir = tmp.path().join("a #dir? 100%");
    fs::create_dir_all(&import_dir).unwrap();
    let import_path = import_dir.join("suttas_bundle_dummy.sqlite3");
    {
        let mut conn = open(&import_path);
        conn.run_pending_migrations(APPDATA_MIGRATIONS).expect("import db migrations");
        // Replaces mn1, with NULL range columns: filled from the uid.
        insert_sutta(&mut conn, "mn1/th/dummy", "the new bravoword text", None);
        // New, with filled range columns: kept as they are.
        insert_sutta(&mut conn, "mn2/th/dummy", "an added charlieword text", Some("fromdb"));
    }

    import_suttas_from_db(&import_path, appdata_path.to_str().unwrap()).expect("import");
    // A second import of the same file replaces again, with no duplicates.
    import_suttas_from_db(&import_path, appdata_path.to_str().unwrap()).expect("second import");

    let mut conn = open(&appdata_path);
    fts5_integrity_check(&mut conn, "suttas_fts").expect("suttas_fts integrity");
    let got = rows(&mut conn);
    assert_eq!(
        got,
        vec![
            Row { uid: "mn1/th/dummy".into(), content_plain: Some("the new bravoword text".into()), sutta_range_group: Some("mn".into()), sutta_range_start: Some(1) },
            Row { uid: "mn2/th/dummy".into(), content_plain: Some("an added charlieword text".into()), sutta_range_group: Some("fromdb".into()), sutta_range_start: Some(7) },
            Row { uid: "mn9/th/dummy".into(), content_plain: Some("a kept zuluword text".into()), sutta_range_group: Some("kept".into()), sutta_range_start: Some(7) },
        ]
    );

    // The import database is detached: nothing holds it open.
    fs::remove_file(&import_path).expect("remove import db");
}

#[test]
fn test_import_of_missing_file_is_an_error() {
    let tmp = tempfile::tempdir().unwrap();
    let appdata_path = tmp.path().join("appdata.sqlite3");
    open(&appdata_path).run_pending_migrations(APPDATA_MIGRATIONS).expect("migrations");
    let missing = tmp.path().join("suttas_lang_xx.sqlite3");
    assert!(import_suttas_from_db(&missing, appdata_path.to_str().unwrap()).is_err());
    // ATTACH would have created an empty file; the check comes first.
    assert!(!missing.exists());
}

#[test]
fn test_is_sutta_import_db_name() {
    assert!(is_sutta_import_db_name("suttas_lang_th.sqlite3"));
    assert!(is_sutta_import_db_name("suttas_bundle_thai_tipitaka.sqlite3"));
    assert!(!is_sutta_import_db_name("suttas_bundle_thai_tipitaka.tar.bz2"));
    assert!(!is_sutta_import_db_name("appdata.sqlite3"));
}

#[test]
fn test_a_row_with_a_range_group_is_not_refilled() {
    let tmp = tempfile::tempdir().unwrap();
    let appdata_path = tmp.path().join("appdata.sqlite3");
    open(&appdata_path).run_pending_migrations(APPDATA_MIGRATIONS).expect("migrations");
    let import_path = tmp.path().join("suttas_lang_dummy.sqlite3");
    {
        let mut conn = open(&import_path);
        conn.run_pending_migrations(APPDATA_MIGRATIONS).expect("import db migrations");
        // A whole text: the bootstrap gave it a group and no start or end.
        insert_sutta(&mut conn, "dummy-pm/th/dummy", "a whole text", None);
        diesel::sql_query("UPDATE suttas SET sutta_range_group = 'dummy-pm'").execute(&mut conn).unwrap();
    }
    import_suttas_from_db(&import_path, appdata_path.to_str().unwrap()).expect("import");
    let got = rows(&mut open(&appdata_path));
    assert_eq!(
        got,
        vec![Row { uid: "dummy-pm/th/dummy".into(), content_plain: Some("a whole text".into()), sutta_range_group: Some("dummy-pm".into()), sutta_range_start: None }]
    );
}

#[test]
fn test_a_failed_database_is_an_error_and_the_others_still_import() {
    use simsapa_backend::asset_helpers::import_suttas_lang_to_appdata;

    let tmp = tempfile::tempdir().unwrap();
    let appdata_path = tmp.path().join("appdata.sqlite3");
    open(&appdata_path).run_pending_migrations(APPDATA_MIGRATIONS).expect("migrations");

    let extract = tmp.path().join("extract");
    fs::create_dir_all(&extract).unwrap();
    {
        let mut conn = open(&extract.join("suttas_lang_dummy.sqlite3"));
        conn.run_pending_migrations(APPDATA_MIGRATIONS).expect("import db migrations");
        insert_sutta(&mut conn, "mn1/th/dummy", "a good text", Some("mn"));
    }
    // Not a database: its import fails.
    fs::write(extract.join("suttas_bundle_dummy.sqlite3"), "not a database").unwrap();

    let result = import_suttas_lang_to_appdata(&extract, appdata_path.to_str().unwrap());
    let err = result.expect_err("a failed database is an error").to_string();
    assert!(err.contains("suttas_bundle_dummy.sqlite3"), "{}", err);

    // The good one imported and was removed; the failed one is left in place.
    assert_eq!(rows(&mut open(&appdata_path)).len(), 1);
    assert!(!extract.join("suttas_lang_dummy.sqlite3").exists());
    assert!(extract.join("suttas_bundle_dummy.sqlite3").exists());
}
