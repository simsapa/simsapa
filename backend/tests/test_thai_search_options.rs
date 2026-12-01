//! The search options over the Thai Tipiṭaka records: "Siam Rath Mūla in
//! Search" (`include_siam_mula`), "Commentaries in Search"
//! (`include_cst_commentary`, which covers every commentary, `…att/th/mbu`
//! too), and the rule that a `siam` record is never a Pāli edition twin, so a
//! Thai-script query finds it under every `pali_edition` preference.
//!
//! Runs in its own test binary, on a database and indexes built in a temporary
//! folder, because `SIMSAPA_DIR` must point there before the process-global app
//! data is initialized. The records are `dummy-` fixtures: the dist database
//! has no Thai commentary records yet.
//!
//! See docs/thai-tipitaka-bundle.md §7.

use std::fs;
use std::path::Path;

use diesel::prelude::*;
use diesel_migrations::MigrationHarness;

use simsapa_backend::app_settings::PaliEditionPreference;
use simsapa_backend::db::fts_scripts::{run_fts5_script, FtsScript};
use simsapa_backend::db::APPDATA_MIGRATIONS;
use simsapa_backend::query_task::SearchQueryTask;
use simsapa_backend::search::indexer::{build_sutta_index_target, get_sutta_index_targets};
use simsapa_backend::types::{SearchArea, SearchMode, SearchParams};
use simsapa_backend::{get_app_data, get_app_globals, init_app_data, init_fulltext_searcher};

const SIAM_UID: &str = "dummy-mn1/pli/siam";
const MS_UID: &str = "dummy-mn1/pli/ms";
const CST_UID: &str = "dummy-mn1/pli/cst";
const ROYAL_UID: &str = "dummy-mn1/th/royal";
const MBU_COMMENTARY_UID: &str = "dummy-mn1.att/th/mbu";

/// A Thai-script Pāli word of the Siam Rath text, in its content and title.
const SIAM_WORD: &str = "มูลปริยาย";
/// A Thai word of the Royal text and of the Mahamakut commentary.
const THAI_WORD: &str = "ภิกษุ";

fn insert_sutta(conn: &mut SqliteConnection, uid: &str, language: &str, source: &str, title: &str, text: &str) {
    diesel::sql_query(
        "INSERT INTO suttas (uid, sutta_ref, nikaya, language, source_uid, title, title_ascii, content_plain) \
         VALUES (?, 'MN 1', 'mn', ?, ?, ?, ?, ?)",
    )
        .bind::<diesel::sql_types::Text, _>(uid)
        .bind::<diesel::sql_types::Text, _>(language)
        .bind::<diesel::sql_types::Text, _>(source)
        .bind::<diesel::sql_types::Text, _>(title)
        // The bootstrap's `title_ascii` of a Thai title is the Thai title.
        .bind::<diesel::sql_types::Text, _>(title.replace('ū', "u").replace('ā', "a"))
        .bind::<diesel::sql_types::Text, _>(text)
        .execute(conn)
        .expect("insert sutta");
}

fn write_appdata(path: &Path) {
    let mut conn = SqliteConnection::establish(path.to_str().unwrap()).expect("open db");
    conn.run_pending_migrations(APPDATA_MIGRATIONS).expect("appdata migrations");
    run_fts5_script(&mut conn, FtsScript::Appdata).expect("appdata FTS script");

    insert_sutta(&mut conn, SIAM_UID, "pli", "siam",
                 &format!("{}สุตฺตํ", SIAM_WORD), &format!("เอวมฺเม สุตํ {} ภควา", SIAM_WORD));
    insert_sutta(&mut conn, MS_UID, "pli", "ms", "Mūlapariyāyasutta", "evaṁ me sutaṁ mūlapariyāya bhagavā");
    insert_sutta(&mut conn, CST_UID, "pli", "cst", "Mūlapariyāyasutta", "evaṁ me sutaṁ mūlapariyāya bhagavā");
    insert_sutta(&mut conn, ROYAL_UID, "th", "royal",
                 &format!("{}สูตร", THAI_WORD), &format!("พระผู้มีพระภาคตรัสเรียก{}ทั้งหลาย", THAI_WORD));
    insert_sutta(&mut conn, MBU_COMMENTARY_UID, "th", "mbu",
                 &format!("อรรถกถา{}สูตร", THAI_WORD), &format!("อรรถกถา {} ทั้งหลาย", THAI_WORD));

    // MS and CST are twins, as the CST import records them. Siam Rath never is.
    for uid in [MS_UID, CST_UID] {
        diesel::sql_query("INSERT INTO pali_edition_twins (uid) VALUES (?)")
            .bind::<diesel::sql_types::Text, _>(uid)
            .execute(&mut conn)
            .expect("insert twin");
    }
}

fn params(mode: &SearchMode) -> SearchParams {
    SearchParams {
        mode: mode.clone(),
        page_len: Some(100),
        pali_edition: PaliEditionPreference::Both,
        ..Default::default()
    }
}

fn found_uids(query: &str, params: SearchParams) -> Vec<String> {
    let mode = params.mode.clone();
    let mut task = SearchQueryTask::new(&get_app_data().dbm, query.to_string(), params, SearchArea::Suttas);
    let mut uids: Vec<String> = task.results_page(0)
        .unwrap_or_else(|e| panic!("{:?} {}: {}", mode, query, e))
        .into_iter()
        .map(|r| r.uid)
        .collect();
    uids.sort();
    uids.dedup();
    uids
}

const MODES: [SearchMode; 3] = [SearchMode::FulltextMatch, SearchMode::ContainsMatch, SearchMode::TitleMatch];

/// One test, in order, because the app data is initialized once per process.
#[test]
fn thai_tipitaka_search_options() {
    let tmp = tempfile::tempdir().expect("tempdir");
    let simsapa_dir = tmp.path().join("simsapa");
    let assets = simsapa_dir.join("app-assets");
    fs::create_dir_all(&assets).unwrap();
    write_appdata(&assets.join("appdata.sqlite3"));

    unsafe { std::env::set_var("SIMSAPA_DIR", &simsapa_dir); }
    init_app_data();

    // The index folders the records need, built by the app's own indexer:
    // `pli`, `pli.thai_tipitaka`, `th.thai_tipitaka`.
    let appdata = &get_app_data().dbm.appdata;
    let suttas_index_dir = get_app_globals().paths.suttas_index_dir.clone();
    let targets = get_sutta_index_targets(appdata).expect("index targets");
    let folders: Vec<&str> = targets.iter().map(|t| t.folder.as_str()).collect();
    assert_eq!(folders, vec!["pli", "pli.thai_tipitaka", "th.thai_tipitaka"]);
    for target in &targets {
        build_sutta_index_target(appdata, &suttas_index_dir, target).expect("build index");
    }
    init_fulltext_searcher();

    assert!(get_app_data().dbm.appdata.has_siam_records());

    for mode in &MODES {
        // --- "Siam Rath Mūla in Search"
        assert_eq!(found_uids(SIAM_WORD, params(mode)), vec![SIAM_UID], "{:?}: siam included", mode);
        let mut p = params(mode);
        p.include_siam_mula = false;
        assert!(found_uids(SIAM_WORD, p).is_empty(), "{:?}: siam excluded", mode);

        // --- A `siam` record is never a twin: found under every preference.
        for pref in [PaliEditionPreference::Ms, PaliEditionPreference::Cst, PaliEditionPreference::Both] {
            let mut p = params(mode);
            p.pali_edition = pref;
            assert_eq!(found_uids(SIAM_WORD, p), vec![SIAM_UID], "{:?}: siam under {:?}", mode, pref);
        }

        // --- "Commentaries in Search" covers the Thai commentary.
        assert_eq!(
            found_uids(THAI_WORD, params(mode)),
            vec![MBU_COMMENTARY_UID, ROYAL_UID],
            "{:?}: commentary included", mode,
        );
        let mut p = params(mode);
        p.include_cst_commentary = false;
        assert_eq!(found_uids(THAI_WORD, p), vec![ROYAL_UID], "{:?}: commentary excluded", mode);
    }

    // The Siam Rath option does not touch the MS and CST records, and the
    // twin filter still applies to them.
    for mode in &MODES {
        let query = if *mode == SearchMode::TitleMatch { "mulapariyaya" } else { "mūlapariyāya" };
        let mut p = params(mode);
        p.include_siam_mula = false;
        assert_eq!(found_uids(query, p), vec![CST_UID, MS_UID], "{:?}: roman, both editions", mode);
        let mut p = params(mode);
        p.pali_edition = PaliEditionPreference::Ms;
        assert_eq!(found_uids(query, p), vec![MS_UID], "{:?}: roman, MS preferred", mode);
    }
}
