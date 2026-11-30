//! Compacting appdata.sqlite3 after a language removal (`vacuum_appdata.txt`).
//!
//! Runs on a small database built in a temporary folder, never on the dist
//! database.

use diesel::prelude::*;
use diesel::sql_types::Text;
use diesel_migrations::MigrationHarness;

use simsapa_backend::appdata_vacuum::{vacuum_appdata_if_marked, vacuum_temp_path, write_vacuum_marker, VacuumOutcome};
use simsapa_backend::db::appdata::delete_sutta_language_rows;
use simsapa_backend::db::APPDATA_MIGRATIONS;

/// A temp appdata with 300 `dummy` rows of 8 KB each, then those rows deleted,
/// so the file holds a few MB of free pages.
fn appdata_with_free_pages(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("appdata.sqlite3");
    let mut conn = SqliteConnection::establish(path.to_str().unwrap()).expect("open db");
    conn.run_pending_migrations(APPDATA_MIGRATIONS).expect("migrations");
    let body = "x".repeat(8 * 1024);
    for i in 0..300 {
        diesel::sql_query(
            "INSERT INTO suttas (uid, sutta_ref, nikaya, language, source_uid, content_html) \
             VALUES (?, 'REF', 'mn', 'dummy', 'dummysrc', ?)",
        )
        .bind::<Text, _>(format!("dummy-{}/dummy/dummysrc", i))
        .bind::<Text, _>(&body)
        .execute(&mut conn)
        .expect("insert");
    }
    diesel::sql_query(
        "INSERT INTO suttas (uid, sutta_ref, nikaya, language, source_uid) \
         VALUES ('dummy-keep/pli/ms', 'REF', 'mn', 'pli', 'ms')",
    )
    .execute(&mut conn)
    .expect("insert kept row");
    delete_sutta_language_rows(&mut conn, "dummy").expect("delete");
    path
}

fn uids(path: &std::path::Path) -> Vec<String> {
    #[derive(QueryableByName)]
    struct Row {
        #[diesel(sql_type = Text)]
        uid: String,
    }
    let mut conn = SqliteConnection::establish(path.to_str().unwrap()).expect("open db");
    diesel::sql_query("SELECT uid FROM suttas ORDER BY uid")
        .load::<Row>(&mut conn)
        .expect("uids")
        .into_iter()
        .map(|r| r.uid)
        .collect()
}

#[test]
fn test_vacuum_consumes_the_marker_and_shrinks_the_file() {
    let tmp = tempfile::tempdir().unwrap();
    let db = appdata_with_free_pages(tmp.path());
    let marker = tmp.path().join("vacuum_appdata.txt");
    write_vacuum_marker(&marker).unwrap();
    let before = std::fs::metadata(&db).unwrap().len();

    let outcome = vacuum_appdata_if_marked(&db, &marker, |_| Some(u64::MAX));

    let after = std::fs::metadata(&db).unwrap().len();
    assert_eq!(outcome, VacuumOutcome::Vacuumed { bytes_before: before, bytes_after: after });
    assert!(after < before, "{} -> {}", before, after);
    assert!(!marker.exists(), "the marker is consumed");
    assert!(!vacuum_temp_path(&db).exists(), "no compacted copy is left beside it");
    assert_eq!(uids(&db), vec!["dummy-keep/pli/ms".to_string()]);
}

#[test]
fn test_vacuum_keeps_the_marker_when_space_is_short() {
    let tmp = tempfile::tempdir().unwrap();
    let db = appdata_with_free_pages(tmp.path());
    let marker = tmp.path().join("vacuum_appdata.txt");
    write_vacuum_marker(&marker).unwrap();
    let before = std::fs::metadata(&db).unwrap().len();

    let outcome = vacuum_appdata_if_marked(&db, &marker, |_| Some(before));

    assert!(matches!(outcome, VacuumOutcome::Skipped(_)), "{:?}", outcome);
    assert!(marker.exists(), "the marker is kept for the next start");
    assert_eq!(std::fs::metadata(&db).unwrap().len(), before, "the database is untouched");
}

#[test]
fn test_vacuum_without_marker_does_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let db = appdata_with_free_pages(tmp.path());
    let marker = tmp.path().join("vacuum_appdata.txt");
    let before = std::fs::metadata(&db).unwrap().len();

    let outcome = vacuum_appdata_if_marked(&db, &marker, |_| panic!("no free-space check without a marker"));

    assert_eq!(outcome, VacuumOutcome::NoMarker);
    assert_eq!(std::fs::metadata(&db).unwrap().len(), before);
}

#[test]
fn test_vacuum_replaces_a_leftover_copy_and_drops_marker_without_database() {
    let tmp = tempfile::tempdir().unwrap();
    let db = appdata_with_free_pages(tmp.path());
    let marker = tmp.path().join("vacuum_appdata.txt");

    // A copy left by an interrupted attempt does not stop the next one.
    std::fs::write(vacuum_temp_path(&db), b"partial").unwrap();
    write_vacuum_marker(&marker).unwrap();
    let outcome = vacuum_appdata_if_marked(&db, &marker, |_| None);
    assert!(matches!(outcome, VacuumOutcome::Vacuumed { .. }), "{:?}", outcome);
    assert_eq!(uids(&db), vec!["dummy-keep/pli/ms".to_string()]);

    // No database: nothing to compact, the marker goes.
    let missing = tmp.path().join("missing.sqlite3");
    write_vacuum_marker(&marker).unwrap();
    assert_eq!(vacuum_appdata_if_marked(&missing, &marker, |_| None), VacuumOutcome::NoDatabase);
    assert!(!marker.exists());
}
