use std::path::{Path, PathBuf};
use std::error::Error;

use diesel::prelude::*;
use diesel::RunQueryDsl;
use diesel::connection::SimpleConnection;

use crate::logger::{info, error};
use crate::db::appdata_schema::suttas;
use crate::{normalize_lexically, normalize_path_for_sqlite};
use crate::helpers::sutta_range_from_ref;

/// Import suttas from language and bundle database files into appdata
///
/// Finds all `suttas_lang_*.sqlite3` and `suttas_bundle_*.sqlite3` files in
/// extract_temp_dir and imports them to appdata, then runs one `ANALYZE`.
///
/// Each database that imported is removed. A database that failed is logged
/// and left in place, the others are still imported, and the call returns an
/// error naming the failed ones, so that the caller does not report success
/// or install the archive's index folders for records that are not there.
pub fn import_suttas_lang_to_appdata(extract_temp_dir: &Path, target_database_url: &str) -> Result<(), Box<dyn Error>> {
    info(&format!("import_suttas_lang_to_appdata() to: {}", target_database_url));

    // Find all suttas_lang_*.sqlite3 files in extract_temp_dir
    let entries = match std::fs::read_dir(extract_temp_dir) {
        Ok(e) => e,
        Err(e) => {
            error(&format!("Failed to read extract_temp_dir: {}", e));
            return Err(Box::new(e));
        }
    };

    let mut imported_any = false;
    let mut failed: Vec<String> = Vec::new();
    for entry in entries {
        let entry = match entry {
            Ok(e) => e,
            Err(e) => {
                error(&format!("Failed to read directory entry: {}", e));
                continue;
            }
        };

        let path = entry.path();
        if !path.is_file() {
            continue;
        }

        let file_name = match path.file_name().and_then(|n| n.to_str()) {
            Some(n) => n,
            None => continue,
        };

        if is_sutta_import_db_name(file_name) {
            info(&format!("Importing suttas from: {}", file_name));

            match import_suttas_from_db(&path, target_database_url) {
                Ok(_) => {
                    info(&format!("Successfully imported {}", file_name));
                    // Remove the db file after successful import
                    let _ = std::fs::remove_file(&path);
                    imported_any = true;
                }
                Err(e) => {
                    error(&format!("Failed to import {}: {}", file_name, e));
                    failed.push(format!("{}: {}", file_name, e));
                }
            }
        }
    }

    // Refresh stats on appdata: a language or bundle download bulk-inserts thousands of
    // suttas, shifting selectivity for the Suttas query path. See
    // docs/user-data-and-sqlite-analyze.md.
    if imported_any {
        match SqliteConnection::establish(target_database_url) {
            Ok(mut conn) => {
                if let Err(e) = conn.batch_execute("ANALYZE;") {
                    error(&format!("ANALYZE on appdata after sutta import failed: {}", e));
                } else {
                    info("ANALYZE on appdata after sutta import: done");
                }
            }
            Err(e) => error(&format!("Failed to open appdata for post-import ANALYZE: {}", e)),
        }
    }

    if !failed.is_empty() {
        failed.sort();
        return Err(format!("not imported: {}", failed.join("; ")).into());
    }
    Ok(())
}

/// A database file that [`import_suttas_lang_to_appdata`] imports: a language
/// (`suttas_lang_<code>.sqlite3`) or a bundle (`suttas_bundle_<code>.sqlite3`).
pub fn is_sutta_import_db_name(file_name: &str) -> bool {
    (file_name.starts_with("suttas_lang_") || file_name.starts_with("suttas_bundle_"))
        && file_name.ends_with(".sqlite3")
}

/// The `suttas` columns copied by [`import_suttas_from_db`], in the order of
/// the `suttas` table in `appdata_schema.rs`, without `id` (the target assigns
/// it, and the FTS5 triggers index the row under it).
const SUTTAS_IMPORT_COLUMNS: &str = "uid, sutta_ref, nikaya, language, source_uid, source_language, \
group_path, group_index, order_index, sutta_range_group, sutta_range_start, sutta_range_end, \
title, title_ascii, title_pali, title_trans, copyright, license, message, source_info, \
content_plain, description, content_json_tmpl, content_json, content_html";

#[derive(QueryableByName)]
struct UidRow {
    #[diesel(sql_type = diesel::sql_types::Text)]
    uid: String,
}

/// Import suttas from a language or bundle database into the target database
/// (appdata), replacing any existing suttas with the same uid.
///
/// The copy runs in SQLite (`ATTACH`, then `DELETE` and `INSERT … SELECT` in
/// one transaction), so the rows are never all in memory: a bundle holds
/// hundreds of MB of text. The path is made absolute lexically, never with
/// `canonicalize()`, and bound as a plain path, not a `file:` URI (which would
/// need `?`, `#` and `%` escaped). `ATTACH` and `DETACH` cannot run inside a
/// transaction, so they bracket it.
///
/// Rows with a NULL `sutta_range_group` (an archive from before the bootstrap
/// filled the range columns) get them from `sutta_range_from_ref()` in a second
/// pass. A row with a group but no start or end, such as a whole text
/// (`pli-tv-bu-pm/th/jayasaro`), was filled by the bootstrap and is left as is.
pub fn import_suttas_from_db(import_db_path: &PathBuf, target_database_url: &str) -> Result<(), Box<dyn Error>> {
    info(&format!("import_suttas_from_db(): {:?} -> {}", import_db_path, target_database_url));

    let import_abs_path = normalize_path_for_sqlite(normalize_lexically(&std::path::absolute(import_db_path)?));
    let import_path_str = import_abs_path.to_str().ok_or("Path conversion error")?.to_string();
    match import_abs_path.try_exists() {
        Ok(true) => {}
        Ok(false) => return Err(format!("Import database not found: {}", import_path_str).into()),
        Err(e) => return Err(format!("Cannot access import database {}: {}", import_path_str, e).into()),
    }

    let mut conn = SqliteConnection::establish(target_database_url)
        .map_err(|e| format!("Failed to connect to target database: {}", e))?;

    diesel::sql_query("ATTACH DATABASE ? AS imp")
        .bind::<diesel::sql_types::Text, _>(&import_path_str)
        .execute(&mut conn)
        .map_err(|e| format!("Failed to attach import database: {}", e))?;

    let copied = conn.transaction::<(usize, usize), diesel::result::Error, _>(|conn| {
        diesel::sql_query("DELETE FROM suttas WHERE uid IN (SELECT uid FROM imp.suttas)")
            .execute(conn)?;
        let inserted = diesel::sql_query(format!(
            "INSERT INTO suttas ({cols}) SELECT {cols} FROM imp.suttas",
            cols = SUTTAS_IMPORT_COLUMNS
        ))
        .execute(conn)?;

        let missing_range: Vec<UidRow> = diesel::sql_query(
            "SELECT uid FROM suttas WHERE uid IN (SELECT uid FROM imp.suttas) \
             AND sutta_range_group IS NULL",
        )
        .load(conn)?;
        let mut filled = 0;
        for row in &missing_range {
            // No range for this uid: the row keeps its NULLs.
            let Some(range) = sutta_range_from_ref(&row.uid) else { continue };
            let (group, start, end) = (Some(range.group), range.start.map(|s| s as i32), range.end.map(|e| e as i32));
            filled += 1;
            diesel::update(suttas::table.filter(suttas::uid.eq(&row.uid)))
                .set((
                    suttas::sutta_range_group.eq(group),
                    suttas::sutta_range_start.eq(start),
                    suttas::sutta_range_end.eq(end),
                ))
                .execute(conn)?;
        }
        Ok((inserted, filled))
    });

    let detached = diesel::sql_query("DETACH DATABASE imp").execute(&mut conn);

    let (count, ranges_filled) = copied.map_err(|e| format!("Failed to import suttas: {}", e))?;
    detached.map_err(|e| format!("Failed to detach import database: {}", e))?;

    info(&format!("Successfully imported {} suttas ({} with range columns filled from the uid)", count, ranges_filled));
    Ok(())
}

/// Remove each `index/suttas/<folder>/` under `app_assets_dir` that the
/// extracted archive in `extract_dir` brings a new copy of, so that the move
/// does not leave the old Tantivy segment files beside the new `meta.json`
/// (`move_folder_contents()` merges file by file). Only folder names that
/// pass `parse_index_folder_name()` are touched. Returns the folders removed;
/// a folder that cannot be removed is logged and left to the merge.
pub fn clear_replaced_sutta_index_dirs(extract_dir: &Path, app_assets_dir: &Path) -> Vec<String> {
    let src_root = extract_dir.join("index").join("suttas");
    let dest_root = app_assets_dir.join("index").join("suttas");
    let mut removed = Vec::new();

    let entries = match std::fs::read_dir(&src_root) {
        Ok(e) => e,
        Err(_) => return removed, // The archive has no sutta index.
    };
    for entry in entries.flatten() {
        let name = match entry.file_name().into_string() {
            Ok(n) => n,
            Err(_) => continue,
        };
        if !entry.path().is_dir() || crate::sutta_bundles::parse_index_folder_name(&name).is_none() {
            continue;
        }
        let target = dest_root.join(&name);
        match target.try_exists() {
            Ok(true) => match std::fs::remove_dir_all(&target) {
                Ok(_) => {
                    info(&format!("Removed the old sutta index folder before the move: {}", name));
                    removed.push(name);
                }
                Err(e) => error(&format!("Failed to remove the old sutta index folder {}: {}", name, e)),
            },
            Ok(false) => {}
            Err(e) => error(&format!("Cannot check the sutta index folder {}: {}", name, e)),
        }
    }
    removed.sort();
    removed
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn test_clear_replaced_sutta_index_dirs() {
        let tmp = tempfile::tempdir().unwrap();
        let extract = tmp.path().join("extract");
        let assets = tmp.path().join("assets");
        for folder in ["th", "th.thai_tipitaka"] {
            fs::create_dir_all(extract.join("index/suttas").join(folder)).unwrap();
            fs::write(extract.join("index/suttas").join(folder).join("meta.json"), "new").unwrap();
        }
        for folder in ["th", "th.thai_tipitaka", "pli"] {
            fs::create_dir_all(assets.join("index/suttas").join(folder)).unwrap();
            fs::write(assets.join("index/suttas").join(folder).join("old.segment"), "old").unwrap();
        }

        let removed = clear_replaced_sutta_index_dirs(&extract, &assets);
        assert_eq!(removed, vec!["th".to_string(), "th.thai_tipitaka".to_string()]);
        assert!(!assets.join("index/suttas/th").exists());
        assert!(!assets.join("index/suttas/th.thai_tipitaka").exists());
        // A folder the archive does not bring is kept.
        assert!(assets.join("index/suttas/pli/old.segment").exists());

        crate::move_folder_contents(&extract, &assets).unwrap();
        assert!(assets.join("index/suttas/th/meta.json").exists());
        assert!(!assets.join("index/suttas/th/old.segment").exists());

        // An archive without an index removes nothing.
        let empty = tmp.path().join("empty");
        fs::create_dir_all(&empty).unwrap();
        assert!(clear_replaced_sutta_index_dirs(&empty, &assets).is_empty());
    }
}
