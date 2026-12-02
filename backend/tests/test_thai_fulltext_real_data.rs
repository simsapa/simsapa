//! The Thai fulltext analyzers (`th_seg2_*`, `pli_thai2_*`) on the real Thai
//! data, installed as the app installs a download: the `suttas_lang_th` and
//! `suttas_bundle_thai_tipitaka` archives imported into an empty appdata, and
//! their index folders used as they come. Checks the success metrics of
//! docs/thai-tipitaka-bundle.md §8, so that a later change that loses recall
//! fails:
//!
//! - words inside Thai compounds (`สติ` in `มีสติ`) are found, at least as
//!   many documents as measured when the split rule was chosen;
//! - no private-use glyph is left in the Mahamakut text (the source writes
//!   `ฐ` as U+F700; the alignment tool maps it), and `ปฐมฌาน`, `ทิฏฐิ` find
//!   every Mahamakut document Contains finds. `ฐาน` has a floor instead:
//!   Contains also finds it inside other words (`ฐานะ`, `อธิษฐาน`,
//!   `หลักฐาน`), which Fulltext rightly does not;
//! - `ปฏิจฺจสมุปฺปาท` in Siam Rath: Fulltext finds at least what Contains finds;
//! - each Pāli query finds the same documents with and without phinthu, in
//!   Siam Rath and in the Mahamakut commentary's Pāli quotes;
//! - a Roman-script query finds no Siam Rath record.
//!
//! Ignored: it needs the two archives of a bootstrap run with
//! `--only-languages th` (the bundle comes with `th`). Point
//! `THAI_RELEASE_DIR` at the release folder that holds `databases/`:
//!
//! ``` sh
//! cd backend && THAI_RELEASE_DIR=../../releases/<date>-dev \
//!     cargo test --test test_thai_fulltext_real_data -- --ignored --nocapture
//! ```
//!
//! Runs in its own test binary, on a temporary `SIMSAPA_DIR`, because the
//! process-global app data is initialized from it. Nothing reads or writes
//! the dist folder.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use diesel::prelude::*;
use diesel_migrations::MigrationHarness;

use simsapa_backend::app_settings::PaliEditionPreference;
use simsapa_backend::asset_helpers::import_suttas_from_db;
use simsapa_backend::db::fts_scripts::{run_fts5_script, FtsScript};
use simsapa_backend::db::APPDATA_MIGRATIONS;
use simsapa_backend::query_task::SearchQueryTask;
use simsapa_backend::types::{SearchArea, SearchMode, SearchParams};
use simsapa_backend::{get_app_data, init_app_data, init_fulltext_searcher};

const PHINTHU: char = '\u{0E3A}';

/// The Thai sources the split rule was measured on, as uid suffixes: the
/// search filters a source by its uid suffix (`source` is not applied by
/// sutta Contains).
const THAI_SOURCES: &[&str] = &["/th/royal", "/th/mcu", "/th/mbu", "/th/siam_rath"];
const MAHAMAKUT: &str = "/th/mbu";
const SIAM_RATH: &str = "/pli/siam";

/// Words inside Thai compounds, with the documents Fulltext must find at
/// least (summed over `THAI_SOURCES`): the numbers measured when the split
/// rule was chosen (docs/thai-tipitaka-bundle.md §8). Contains finds
/// `ทุกข์`, `นิพพาน`, `สมาธิ` in the same documents; for the others it also
/// counts other words that hold the query (`ตา` in `ตาม`, `อัตตา`).
const COMPOUND_PART_FLOORS: &[(&str, usize)] = &[
    ("สติ", 835),
    ("ทุกข์", 1274),
    ("ธรรม", 2527),
    ("นิพพาน", 588),
    ("ฌาน", 507),
    ("สมาธิ", 788),
    ("ศีล", 693),
    ("กาม", 798),
    ("รูป", 1459),
    ("จิต", 1171),
    ("ตา", 521),
];

/// Pāli in Siam Rath spelling, with phinthu.
const PALI_QUERIES: &[&str] = &[
    "ภิกฺขุ", "ภิกฺขเว", "ภิกฺขูนํ", "ภควา", "ธมฺม", "ธมฺมสฺส", "นิพฺพาน", "ทุกฺข", "สมาธิ", "ปญฺญา", "สีล", "ตถาคต",
    "พฺราหฺมณ", "เทวตา", "อุเปกฺขา", "เมตฺตา", "ปฏิจฺจสมุปฺปาท", "อริยสจฺจ", "สติปฏฺฐาน", "อานาปานสติ", "อวิชฺชา",
    "ตณฺหา", "วิญฺญาณ", "เวทนา", "สงฺขาร", "นีวรณ", "จตุตฺถชฺฌาน", "ปฐมชฺฌาน", "อนตฺตา", "อนาคามี", "สกทาคามี",
    "โสตาปนฺน", "อรหนฺต", "สมฺมาสมฺพุทฺธ", "สารีปุตฺต", "สารีปุตฺตสฺส", "อานนฺท", "โมคฺคลฺลาน", "สาวตฺถิ", "เชตวนํ",
    "อนาถปิณฺฑิก", "ราชคห", "เวสาลี", "จกฺขุ", "รูป", "กาม", "มาร", "สญฺญา", "สุข", "อนิจฺจ", "สติ", "ทิฏฺฐิ",
];

const ROMAN_QUERIES: &[&str] = &["paticcasamuppada", "paṭiccasamuppāda", "bhikkhave", "dhamma", "Sāriputta"];

/// Every result is wanted: the largest set here is a few thousand records.
const ALL: usize = 10_000;

fn params(mode: SearchMode, lang: &str, uid_suffix: &str, page_len: usize) -> SearchParams {
    SearchParams {
        mode,
        page_len: Some(page_len),
        lang: Some(lang.to_string()),
        lang_include: true,
        uid_suffix: Some(uid_suffix.to_string()),
        pali_edition: PaliEditionPreference::Both,
        include_cst_commentary: true,
        include_siam_mula: true,
        ..Default::default()
    }
}

fn run(query: &str, params: SearchParams) -> (usize, BTreeSet<String>) {
    let mode = params.mode.clone();
    let mut task = SearchQueryTask::new(&get_app_data().dbm, query.to_string(), params, SearchArea::Suttas);
    let uids = task
        .results_page(0)
        .unwrap_or_else(|e| panic!("{:?} {}: {}", mode, query, e))
        .into_iter()
        .map(|r| r.uid)
        .collect();
    (task.total_hits() as usize, uids)
}

fn count(query: &str, mode: SearchMode, lang: &str, source: &str) -> usize {
    run(query, params(mode, lang, source, 1)).0
}

fn uids(query: &str, mode: SearchMode, lang: &str, source: &str) -> BTreeSet<String> {
    let (total, uids) = run(query, params(mode.clone(), lang, source, ALL));
    assert!(total <= ALL, "{:?} {} {}: {} hits, more than one page", mode, query, source, total);
    uids
}

fn without_phinthu(s: &str) -> String {
    s.chars().filter(|c| *c != PHINTHU).collect()
}

fn extract(archive: &Path, into: &Path) {
    let status = std::process::Command::new("tar")
        .arg("xjf")
        .arg(archive)
        .arg("-C")
        .arg(into)
        .status()
        .expect("run tar");
    assert!(status.success(), "tar failed on {}", archive.display());
}

#[test]
#[ignore]
fn thai_fulltext_real_data() {
    let release_dir =
        PathBuf::from(std::env::var("THAI_RELEASE_DIR").expect("set THAI_RELEASE_DIR (see the module comment)"));
    let databases = release_dir.join("databases");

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
    for name in ["suttas_lang_th", "suttas_bundle_thai_tipitaka"] {
        let archive = databases.join(format!("{name}.tar.bz2"));
        assert!(matches!(archive.try_exists(), Ok(true)), "no archive at {}", archive.display());
        extract(&archive, &assets);
        import_suttas_from_db(&assets.join(format!("{name}.sqlite3")), appdata.to_str().unwrap())
            .unwrap_or_else(|e| panic!("import {name}: {e}"));
    }
    for folder in ["th", "th.thai_tipitaka", "pli.thai_tipitaka"] {
        assert!(assets.join("index/suttas").join(folder).join("meta.json").is_file(), "{folder} not in the archives");
    }

    unsafe {
        std::env::set_var("SIMSAPA_DIR", &simsapa_dir);
    }
    init_app_data();
    init_fulltext_searcher();

    let mut failures: Vec<String> = Vec::new();

    // --- Words inside Thai compounds.
    println!("\nCompound parts, documents in {:?}:", THAI_SOURCES);
    println!("{:<8} {:>9} {:>9} {:>6}", "query", "fulltext", "contains", "floor");
    for (query, floor) in COMPOUND_PART_FLOORS {
        let fulltext: usize = THAI_SOURCES.iter().map(|s| count(query, SearchMode::FulltextMatch, "th", s)).sum();
        let contains: usize = THAI_SOURCES.iter().map(|s| count(query, SearchMode::ContainsMatch, "th", s)).sum();
        println!("{:<8} {:>9} {:>9} {:>6}", query, fulltext, contains, floor);
        if fulltext < *floor {
            failures.push(format!("{query}: Fulltext {fulltext} documents, below the floor {floor}"));
        }
    }

    // --- The private-use `ฐ` of the Mahamakut source.
    let pua_records = {
        #[derive(QueryableByName)]
        struct Count {
            #[diesel(sql_type = diesel::sql_types::BigInt)]
            n: i64,
        }
        let mut conn = SqliteConnection::establish(appdata.to_str().unwrap()).expect("open db");
        diesel::sql_query(
            "SELECT count(*) AS n FROM suttas WHERE uid LIKE '%/th/mbu' \
             AND content_plain GLOB '*[' || char(63232) || '-' || char(63258) || ']*'",
        )
        .get_result::<Count>(&mut conn)
        .expect("count")
        .n
    };
    println!("\nMahamakut records with a private-use glyph: {pua_records}");
    if pua_records != 0 {
        failures.push(format!("{pua_records} Mahamakut records still hold a private-use glyph (U+F700–U+F71A)"));
    }
    let fulltext = count("ฐาน", SearchMode::FulltextMatch, "th", MAHAMAKUT);
    println!("Mahamakut ฐาน: fulltext {fulltext}, floor 138");
    if fulltext < 138 {
        failures.push(format!("ฐาน: Mahamakut Fulltext {fulltext} documents, below the floor 138"));
    }
    println!("Mahamakut, Fulltext ⊇ Contains:");
    for query in ["ปฐมฌาน", "ทิฏฐิ"] {
        let fulltext = uids(query, SearchMode::FulltextMatch, "th", MAHAMAKUT);
        let contains = uids(query, SearchMode::ContainsMatch, "th", MAHAMAKUT);
        let missed: Vec<&String> = contains.difference(&fulltext).collect();
        println!("{:<8} fulltext {:>4} contains {:>4} missed {}", query, fulltext.len(), contains.len(), missed.len());
        if !missed.is_empty() {
            failures.push(format!("{query}: Fulltext misses {} Mahamakut records Contains finds: {:?}", missed.len(), missed));
        }
    }

    // --- Siam Rath stemming.
    let query = "ปฏิจฺจสมุปฺปาท";
    let fulltext = count(query, SearchMode::FulltextMatch, "pli", SIAM_RATH);
    let contains = count(query, SearchMode::ContainsMatch, "pli", SIAM_RATH);
    println!("\nSiam Rath {query}: fulltext {fulltext}, contains {contains}");
    if fulltext < contains || fulltext == 0 {
        failures.push(format!("{query}: Siam Rath Fulltext {fulltext} < Contains {contains}"));
    }

    // --- The same documents with and without phinthu.
    for (lang, source) in [("pli", SIAM_RATH), ("th", MAHAMAKUT)] {
        let mut same = 0;
        for query in PALI_QUERIES {
            let with = uids(query, SearchMode::FulltextMatch, lang, source);
            let bare = without_phinthu(query);
            let without = uids(&bare, SearchMode::FulltextMatch, lang, source);
            if with == without {
                same += 1;
            } else {
                failures.push(format!(
                    "{source} {query}: {} documents with phinthu, {} without ({bare})",
                    with.len(),
                    without.len()
                ));
            }
        }
        println!("\n{source}: the same documents with and without phinthu for {same} / {}", PALI_QUERIES.len());
    }

    // --- A Roman-script query never finds Siam Rath.
    for query in ROMAN_QUERIES {
        let found = count(query, SearchMode::FulltextMatch, "pli", SIAM_RATH);
        if found != 0 {
            failures.push(format!("Roman query {query} found {found} Siam Rath records"));
        }
    }
    // A Thai word beside it still does.
    let mixed = count("ภิกฺขเว dhamma", SearchMode::FulltextMatch, "pli", SIAM_RATH);
    if mixed == 0 {
        failures.push("ภิกฺขเว dhamma found no Siam Rath record".to_string());
    }

    assert!(failures.is_empty(), "\n{}", failures.join("\n"));
}
