//! Reclaim the disk space freed by a sutta language removal.
//!
//! `remove_sutta_languages()` writes the `vacuum_appdata.txt` marker when it
//! deleted rows. At the next start, before any database connection is opened,
//! `check_vacuum_appdata()` (in `lib.rs`) calls `vacuum_appdata_if_marked()`.
//!
//! The database is compacted with `VACUUM INTO` a file beside it, which is then
//! renamed over the database, not with a plain `VACUUM`: the bundled SQLite is
//! built with `SQLITE_TEMP_STORE=3` on Android, so a plain `VACUUM` would build
//! its copy of the whole database (over 1 GB) in memory. `VACUUM INTO` writes
//! the copy to a file and needs only page-cache memory. The original file is
//! not touched until the copy is complete and synced, so a full disk or a
//! failure leaves the database as it was, and the marker is kept for a retry.
//! `sqlite_stat*` tables are copied with the rest, so no `ANALYZE` follows.

use std::fs;
use std::path::{Path, PathBuf};

use diesel::prelude::*;
use diesel::sql_types::Text;

use crate::db::fts_scripts::open_db_path;
use crate::normalize_path_for_sqlite;
use crate::logger::info;

/// Free space required on top of the database size: the compacted copy is
/// never larger than the database, and this leaves room for the rest of the
/// device.
pub const VACUUM_SPACE_MARGIN_BYTES: u64 = 64 * 1024 * 1024;

/// What `vacuum_appdata_if_marked()` did. The marker is deleted for `Vacuumed`
/// and `NoDatabase`, and kept for `Skipped` and `Failed`.
#[derive(Debug, PartialEq, Eq)]
pub enum VacuumOutcome {
    NoMarker,
    /// The marker was there, but the database was not: nothing to compact.
    NoDatabase,
    Vacuumed { bytes_before: u64, bytes_after: u64 },
    /// Too little free space; the next start tries again.
    Skipped(String),
    Failed(String),
}

/// Write the marker asking the next start to compact the database.
pub fn write_vacuum_marker(marker_path: &Path) -> std::io::Result<()> {
    fs::write(marker_path, "vacuum\n")
}

/// Free space on the volume holding `path`, from the nearest existing folder.
/// `None` when it cannot be read.
pub fn volume_available_space(path: &Path) -> Option<u64> {
    let mut candidate = path;
    while !matches!(candidate.try_exists(), Ok(true)) {
        match candidate.parent() {
            Some(parent) if parent != candidate => candidate = parent,
            _ => break,
        }
    }
    fs4::statvfs(candidate).ok().map(|s| s.available_space())
}

/// The path of the compacted copy, beside the database (same volume, so the
/// rename is atomic).
pub fn vacuum_temp_path(db_path: &Path) -> PathBuf {
    let mut name = db_path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    name.push(".vacuum-tmp");
    db_path.with_file_name(name)
}

/// The size of a file, `None` when it is absent or unreadable.
fn file_len(path: &Path) -> Option<u64> {
    fs::metadata(path).ok().map(|m| m.len())
}

fn remove_temp(tmp: &Path) {
    if matches!(tmp.try_exists(), Ok(true)) {
        let _ = fs::remove_file(tmp);
    }
}

/// When `marker_path` exists, compact `db_path` and delete the marker.
///
/// `available_space` returns the free bytes on the database's volume (`None`
/// when unknown, which does not stop the work: a full disk fails the copy, not
/// the database). Tests pass their own to force the low-space branch.
pub fn vacuum_appdata_if_marked<F>(db_path: &Path, marker_path: &Path, available_space: F) -> VacuumOutcome
where
    F: FnOnce(&Path) -> Option<u64>,
{
    match marker_path.try_exists() {
        Ok(true) => {}
        Ok(false) => return VacuumOutcome::NoMarker,
        Err(e) => return VacuumOutcome::Failed(format!("Cannot check the marker {}: {}", marker_path.display(), e)),
    }

    let remove_marker = || {
        if let Err(e) = fs::remove_file(marker_path) {
            crate::logger::error(&format!("Failed to remove {}: {}", marker_path.display(), e));
        }
    };

    match db_path.try_exists() {
        Ok(true) => {}
        Ok(false) => {
            remove_marker();
            return VacuumOutcome::NoDatabase;
        }
        Err(e) => return VacuumOutcome::Failed(format!("Cannot check {}: {}", db_path.display(), e)),
    }

    let Some(bytes_before) = file_len(db_path) else {
        return VacuumOutcome::Failed(format!("Cannot read the size of {}", db_path.display()));
    };

    let required = bytes_before.saturating_add(VACUUM_SPACE_MARGIN_BYTES);
    if let Some(available) = available_space(db_path) {
        if available < required {
            return VacuumOutcome::Skipped(format!(
                "{} bytes free, {} needed to compact {} ({} bytes)",
                available, required, db_path.display(), bytes_before
            ));
        }
    }

    let tmp = vacuum_temp_path(db_path);
    // A copy left by an interrupted earlier attempt: VACUUM INTO refuses an
    // existing non-empty file.
    remove_temp(&tmp);

    let started = std::time::Instant::now();
    let copied = (|| -> Result<(), String> {
        let mut conn = open_db_path(db_path).map_err(|e| e.to_string())?;
        let tmp_str = normalize_path_for_sqlite(tmp.clone()).to_string_lossy().to_string();
        diesel::sql_query("VACUUM INTO ?")
            .bind::<Text, _>(&tmp_str)
            .execute(&mut conn)
            .map_err(|e| format!("VACUUM INTO failed: {}", e))?;
        Ok(())
        // The connection closes here, before the rename.
    })();
    if let Err(e) = copied {
        remove_temp(&tmp);
        return VacuumOutcome::Failed(e);
    }

    // A WAL with content would belong to the old file and be replayed onto the
    // new one. The app databases use the rollback journal, and closing the
    // last connection checkpoints a WAL, so this only guards the unexpected.
    let mut wal_name = db_path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    wal_name.push("-wal");
    if file_len(&db_path.with_file_name(wal_name)).unwrap_or(0) > 0 {
        remove_temp(&tmp);
        return VacuumOutcome::Failed(format!("{} has a non-empty WAL file; not replacing it", db_path.display()));
    }

    // VACUUM INTO does not sync its output; sync it before it replaces the
    // database, so that a power loss cannot leave a half-written file.
    if let Err(e) = fs::File::open(&tmp).and_then(|f| f.sync_all()) {
        remove_temp(&tmp);
        return VacuumOutcome::Failed(format!("Failed to sync {}: {}", tmp.display(), e));
    }

    let Some(bytes_after) = file_len(&tmp) else {
        remove_temp(&tmp);
        return VacuumOutcome::Failed(format!("Cannot read the size of {}", tmp.display()));
    };

    if let Err(e) = fs::rename(&tmp, db_path) {
        remove_temp(&tmp);
        return VacuumOutcome::Failed(format!("Failed to replace {} with the compacted copy: {}", db_path.display(), e));
    }

    info(&format!(
        "Compacted {}: {} -> {} bytes in {:?}",
        db_path.display(), bytes_before, bytes_after, started.elapsed()
    ));
    remove_marker();
    VacuumOutcome::Vacuumed { bytes_before, bytes_after }
}
