//! The Mahamakut commentary records of the real Thai Tipiṭaka bundle, installed
//! as the app installs a download: the archive's database imported into an
//! empty appdata, and its index folders used as they come.
//!
//! - "Commentaries in Search" (`include_cst_commentary`) hides the
//!   `…att/th/mbu` records in Fulltext, Contains and Title search;
//! - they are listed in the translations only with "Commentaries in
//!   Translations";
//! - the **a** button opens `mn1.att/th/mbu` from `mn1/th/royal` and `mn1/pli/siam`.
//!
//! Ignored: it needs a bundle archive. Build one with the bootstrap's real-data
//! test, then point `THAI_TIPITAKA_BUNDLE_DIR` at the same folder:
//!
//! ``` sh
//! cd bootstrap_cli && THAI_TIPITAKA_BUNDLE_DIR=/tmp/thai-bundle \
//!     cargo test test_real_data_bundle_step -- --ignored
//! cd backend && THAI_TIPITAKA_BUNDLE_DIR=/tmp/thai-bundle \
//!     cargo test --test test_thai_tipitaka_real_commentary -- --ignored
//! ```
//!
//! Runs in its own test binary, on a temporary `SIMSAPA_DIR`, because the
//! process-global app data is initialized from it. The `dummy-` version of the
//! search checks is `test_thai_search_options.rs`.
//!
//! See docs/thai-tipitaka-bundle.md §7.

use std::fs;
use std::path::PathBuf;

use diesel::prelude::*;
use diesel_migrations::MigrationHarness;

use simsapa_backend::app_settings::PaliEditionPreference;
use simsapa_backend::asset_helpers::import_suttas_from_db;
use simsapa_backend::db::fts_scripts::{run_fts5_script, FtsScript};
use simsapa_backend::db::APPDATA_MIGRATIONS;
use simsapa_backend::helpers::{RelatedTextLookup, SuttaRefKind};
use simsapa_backend::query_task::SearchQueryTask;
use simsapa_backend::types::{SearchArea, SearchMode, SearchParams};
use simsapa_backend::{get_app_data, init_app_data, init_fulltext_searcher};

fn params(mode: &SearchMode, include_commentary: bool) -> SearchParams {
    SearchParams {
        mode: mode.clone(),
        page_len: Some(200),
        pali_edition: PaliEditionPreference::Both,
        include_cst_commentary: include_commentary,
        ..Default::default()
    }
}

fn found_uids(query: &str, params: SearchParams) -> Vec<String> {
    let mode = params.mode.clone();
    let mut task = SearchQueryTask::new(&get_app_data().dbm, query.to_string(), params, SearchArea::Suttas);
    task.results_page(0)
        .unwrap_or_else(|e| panic!("{:?} {}: {}", mode, query, e))
        .into_iter()
        .map(|r| r.uid)
        .collect()
}

fn is_thai_commentary(uid: &str) -> bool {
    uid.ends_with(".att/th/mbu")
}

#[test]
#[ignore]
fn thai_tipitaka_real_commentary_records() {
    let bundle_dir = PathBuf::from(
        std::env::var("THAI_TIPITAKA_BUNDLE_DIR").expect("set THAI_TIPITAKA_BUNDLE_DIR (see the module comment)"),
    );
    let archive = bundle_dir.join("databases").join("suttas_bundle_thai_tipitaka.tar.bz2");
    assert!(matches!(archive.try_exists(), Ok(true)), "no archive at {}", archive.display());

    let tmp = tempfile::tempdir().expect("tempdir");
    let simsapa_dir = tmp.path().join("simsapa");
    let assets = simsapa_dir.join("app-assets");
    fs::create_dir_all(&assets).unwrap();

    // An empty appdata, as a fresh install has before a download.
    let appdata = assets.join("appdata.sqlite3");
    {
        let mut conn = SqliteConnection::establish(appdata.to_str().unwrap()).expect("open db");
        conn.run_pending_migrations(APPDATA_MIGRATIONS).expect("appdata migrations");
        run_fts5_script(&mut conn, FtsScript::Appdata).expect("appdata FTS script");
    }

    // The archive: its database and `index/suttas/<lang>.thai_tipitaka/`.
    let status = std::process::Command::new("tar")
        .arg("xjf")
        .arg(&archive)
        .arg("-C")
        .arg(&assets)
        .status()
        .expect("run tar");
    assert!(status.success(), "tar failed");
    for folder in ["th.thai_tipitaka", "pli.thai_tipitaka"] {
        assert!(assets.join("index/suttas").join(folder).join("meta.json").is_file(), "{folder} not in the archive");
    }
    import_suttas_from_db(&assets.join("suttas_bundle_thai_tipitaka.sqlite3"), appdata.to_str().unwrap())
        .expect("import the bundle database");

    unsafe {
        std::env::set_var("SIMSAPA_DIR", &simsapa_dir);
    }
    init_app_data();
    init_fulltext_searcher();

    // --- "Commentaries in Search", in each mode. `ภิกษุ` and `มูลปริยาย` are
    // in the commentary and in the canon; `อรรถกถา` begins the commentary
    // titles.
    for (mode, query) in [
        (SearchMode::FulltextMatch, "ภิกษุ"),
        (SearchMode::ContainsMatch, "มูลปริยาย"),
        (SearchMode::TitleMatch, "อรรถกถา"),
    ] {
        let with = found_uids(query, params(&mode, true));
        assert!(with.iter().any(|u| is_thai_commentary(u)), "{:?} {}: no commentary record in {:?}", mode, query, with);
        let without = found_uids(query, params(&mode, false));
        let leaked: Vec<&String> = without.iter().filter(|u| is_thai_commentary(u)).collect();
        assert!(leaked.is_empty(), "{:?} {}: commentary records with the option off: {:?}", mode, query, leaked);
        if mode != SearchMode::TitleMatch {
            assert!(!without.is_empty(), "{:?} {}: the canon records are still found", mode, query);
        }
    }

    // --- "Commentaries in Translations"
    let appdata = &get_app_data().dbm.appdata;
    let off = appdata.get_translations_data_json_for_sutta_uid("mn1/th/royal", false, true);
    let on = appdata.get_translations_data_json_for_sutta_uid("mn1/th/royal", true, true);
    assert!(off.contains("mn1/th/mcu") && off.contains("mn1/pli/siam"), "{}", off);
    assert!(!off.contains("mn1.att/th/mbu"), "{}", off);
    assert!(on.contains("mn1.att/th/mbu"), "{}", on);
    // And from the commentary, its mūla records.
    let from_att = appdata.get_translations_data_json_for_sutta_uid("mn1.att/th/mbu", false, true);
    assert!(from_att.contains("mn1/th/mbu") && from_att.contains("mn1/th/royal"), "{}", from_att);

    // --- The **a** button: the Thai commentary from a Thai or Siam Rath record, the
    // mūla back from it.
    let lookups = appdata.related_texts_lookup("mn1/th/royal");
    let att = lookups.iter().find(|(k, _)| *k == SuttaRefKind::Atthakatha).map(|(_, l)| l.clone());
    assert_eq!(att, Some(RelatedTextLookup::Found("mn1.att/th/mbu".to_string())));
    let lookups = appdata.related_texts_lookup("mn1/pli/siam");
    let att = lookups.iter().find(|(k, _)| *k == SuttaRefKind::Atthakatha).map(|(_, l)| l.clone());
    assert_eq!(att, Some(RelatedTextLookup::Found("mn1.att/th/mbu".to_string())));
    let lookups = appdata.related_texts_lookup("dn1.att/th/mbu");
    let mula = lookups.iter().find(|(k, _)| *k == SuttaRefKind::Mula).map(|(_, l)| l.clone());
    assert_eq!(mula, Some(RelatedTextLookup::Found("dn1/th/mbu".to_string())));
}
