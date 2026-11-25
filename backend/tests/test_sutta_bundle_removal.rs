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

trait TapMkdir {
    fn tap_mkdir(self) -> Self;
}

impl TapMkdir for std::path::PathBuf {
    fn tap_mkdir(self) -> Self {
        std::fs::create_dir_all(&self).unwrap();
        self
    }
}
