//! Measures the disk and time cost of importing the Thai language and the Thai
//! Tipiṭaka bundle into appdata, and of the compaction after their removal
//! (`docs/thai-tipitaka-bundle.md`, "Disk space").
//!
//! Works on a copy of the dist appdata in `target/tmp`, never on the dist
//! database. Needs about 2.6 GB free there. Run with:
//!
//! ``` sh
//! cargo test --test test_bundle_import_cost -- --ignored --nocapture
//! ```

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use diesel::prelude::*;

use simsapa_backend::appdata_vacuum::{vacuum_appdata_if_marked, write_vacuum_marker, VacuumOutcome};
use simsapa_backend::asset_helpers::import_suttas_from_db;
use simsapa_backend::db::appdata::delete_sutta_language_rows;

const DIST_APP_ASSETS: &str =
    "/home/gambhiro/prods/apps/simsapa-ng-project/bootstrap-assets-resources/dist/simsapa/app-assets";

fn dir_bytes(dir: &Path) -> u64 {
    std::fs::read_dir(dir)
        .map(|entries| entries.flatten().filter_map(|e| e.metadata().ok()).map(|m| m.len()).sum())
        .unwrap_or(0)
}

fn file_bytes(path: &Path) -> u64 {
    std::fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

/// Samples the folder total and the rollback journal every 10 ms while `work`
/// runs; returns (elapsed, peak folder bytes, peak journal bytes).
fn measure<F: FnOnce()>(dir: &Path, db: &Path, work: F) -> (Duration, u64, u64) {
    let journal: PathBuf = PathBuf::from(format!("{}-journal", db.display()));
    let stop = Arc::new(AtomicBool::new(false));
    let peak_dir = Arc::new(AtomicU64::new(dir_bytes(dir)));
    let peak_journal = Arc::new(AtomicU64::new(0));
    let sampler = {
        let (stop, peak_dir, peak_journal, dir) = (stop.clone(), peak_dir.clone(), peak_journal.clone(), dir.to_path_buf());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                peak_dir.fetch_max(dir_bytes(&dir), Ordering::Relaxed);
                peak_journal.fetch_max(file_bytes(&journal), Ordering::Relaxed);
                std::thread::sleep(Duration::from_millis(10));
            }
        })
    };
    let started = Instant::now();
    work();
    let elapsed = started.elapsed();
    stop.store(true, Ordering::Relaxed);
    sampler.join().unwrap();
    (elapsed, peak_dir.load(Ordering::Relaxed), peak_journal.load(Ordering::Relaxed))
}

const MB: f64 = 1024.0 * 1024.0;

#[test]
#[ignore = "copies the 1.2 GB dist appdata; run by hand"]
fn test_measure_bundle_import_and_vacuum_cost() {
    let assets = Path::new(DIST_APP_ASSETS);
    let tmp = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let db = tmp.path().join("appdata.sqlite3");
    std::fs::copy(assets.join("appdata.sqlite3"), &db).unwrap();
    println!("dist appdata copy: {:.1} MB", file_bytes(&db) as f64 / MB);

    // Remove th and the bundle, as the Sutta Languages window does.
    let (t, _, peak_journal) = measure(tmp.path(), &db, || {
        let mut conn = SqliteConnection::establish(db.to_str().unwrap()).unwrap();
        let n = delete_sutta_language_rows(&mut conn, "th").unwrap();
        println!("removed rows: {}", n);
    });
    println!("removal: {:?}, peak journal {:.1} MB, file {:.1} MB", t, peak_journal as f64 / MB, file_bytes(&db) as f64 / MB);

    // The compaction at the next start.
    let marker = tmp.path().join("vacuum_appdata.txt");
    write_vacuum_marker(&marker).unwrap();
    let base = dir_bytes(tmp.path());
    let mut outcome = VacuumOutcome::NoMarker;
    let (t, peak_dir, _) = measure(tmp.path(), &db, || {
        outcome = vacuum_appdata_if_marked(&db, &marker, |_| None);
    });
    println!(
        "vacuum: {:?}, {:?}, peak extra disk {:.1} MB",
        t, outcome, peak_dir.saturating_sub(base) as f64 / MB
    );
    assert!(matches!(outcome, VacuumOutcome::Vacuumed { .. }));

    // The download's import: the language DB, then the bundle DB, each in one
    // transaction (the FTS5 trigram index is filled by the insert trigger).
    for name in ["suttas_lang_th.sqlite3", "suttas_bundle_thai_tipitaka.sqlite3"] {
        let src = assets.join(name);
        let before = file_bytes(&db);
        let base = dir_bytes(tmp.path());
        let (t, peak_dir, peak_journal) = measure(tmp.path(), &db, || {
            import_suttas_from_db(&src, db.to_str().unwrap()).unwrap();
        });
        let after = file_bytes(&db);
        println!(
            "import {} ({:.1} MB): {:?}, appdata growth {:.1} MB, peak journal {:.1} MB, peak extra disk {:.1} MB",
            name,
            file_bytes(&src) as f64 / MB,
            t,
            (after as f64 - before as f64) / MB,
            peak_journal as f64 / MB,
            peak_dir.saturating_sub(base) as f64 / MB
        );
    }
}
