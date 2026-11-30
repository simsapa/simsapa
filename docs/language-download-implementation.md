# Language Download Implementation

## Overview

This document describes the implementation of the language database download mechanism in the Simsapa app. The feature allows users to download and import sutta translations in various languages beyond the default Pāli and English.

## Architecture

The implementation follows the existing download/extraction pattern but adds language-specific logic:

1. **User Interface (QML)**: `DownloadAppdataWindow.qml` provides language selection UI
2. **Bridge Layer (Rust)**: `asset_manager.rs` handles downloads and database imports
3. **Backend (Rust)**: `lookup.rs` provides language code mappings via `LANG_CODE_TO_NAME`

## Components

### DownloadAppdataWindow.qml

**Location**: `bridges/assets/qml/DownloadAppdataWindow.qml`

**Key Features**:
- Language input field accepting comma-separated codes (e.g., "hu, pt, it") or "*" for all languages
- Scrollable list displaying available languages with codes and names
- Language validation before download
- Auto-initialization from `download_languages.txt` file

**Properties**:
```qml
property string init_add_languages: ""  // Initial languages from file
property var available_languages: []    // List of "code|Name" strings
```

**Functions**:
- `validate_and_run_download()`: Validates language codes against available languages
- `run_download()`: Generates download URLs for selected languages

### AssetManager (Rust Bridge)

**Location**: `bridges/src/asset_manager.rs`

**New Functions**:

1. `get_available_languages() -> QStringList`
   - Returns language codes and names in format "code|Name"
   - Filters out base languages (en, pli, san)
   - Source: `LANG_CODE_TO_NAME` from `backend/src/lookup.rs`

2. `get_init_languages() -> QString`
   - Reads `download_languages.txt` from app_assets_dir
   - Returns comma-separated language codes
   - Deletes the file after reading

3. `import_suttas_lang_to_appdata(extract_temp_dir, appdata_database_url)`
   (`backend/src/asset_helpers.rs`)
   - Finds `suttas_lang_*.sqlite3` and `suttas_bundle_*.sqlite3` files in the
     extract directory (`is_sutta_import_db_name()`)
   - Imports each into the appdata database, then runs one `ANALYZE`
   - Called after extraction, before moving files to assets

4. `import_suttas_from_db(import_db_path, appdata_database_url)`
   - Copies in SQLite, never through memory: `ATTACH ? AS imp` with the plain
     path bound (made absolute lexically, never `canonicalize()`; not a
     `file:` URI, which would need `?`, `#`, `%` escaped), then in one
     transaction `DELETE … WHERE uid IN (SELECT uid FROM imp.suttas)` and
     `INSERT INTO suttas (<columns, no id>) SELECT … FROM imp.suttas`, then
     `DETACH`. SQLite refuses `ATTACH` inside a transaction, so the two
     bracket it. The FTS5 triggers index the rows as they are inserted.
   - The column list is `SUTTAS_IMPORT_COLUMNS`; keep it in step with the
     `suttas` table.
   - Rows whose `sutta_range_*` are NULL (an archive from before the bootstrap
     filled them) get them from `sutta_range_from_ref()` in a second pass.

5. `clear_replaced_sutta_index_dirs(extract_temp_dir, app_assets_dir)`
   - Before the move, removes each `index/suttas/<folder>/` the archive brings
     a new copy of. `move_folder_contents()` merges file by file, so without
     it a re-download would leave the old Tantivy segments beside the new
     `meta.json`. `simsapa setup` calls it too.

**Type Definition**: `bridges/assets/qml/com/profoundlabs/simsapa/AssetManager.qml`

## Download Flow

1. User opens DownloadAppdataWindow
2. Component reads `download_languages.txt` if present (auto-initialization)
3. Component fetches available languages from AssetManager
4. User enters language codes or "*" for all
5. User clicks Download button
6. Validation checks entered codes against available languages
7. URLs are generated: `https://github.com/simsapa/simsapa-assets/releases/download/{version}/suttas_lang_{lang}.tar.bz2`,
   followed by `suttas_bundle_{bundle}.tar.bz2` for a language that brings a
   bundle (see "Language bundles" below)
8. AssetManager downloads each tar.bz2 file
9. AssetManager extracts to temp folder
10. AssetManager detects `suttas_lang_*` / `suttas_bundle_*` archives and imports their databases to appdata
11. AssetManager removes the installed copy of each sutta index folder the archive brings, then moves the remaining files to app-assets
12. Download completes

## Database Import Details

The import process for language databases:

1. **Detection**: After extracting each archive, check if filename matches `suttas_lang_*.tar.bz2` or `suttas_bundle_*.tar.bz2`
2. **Import**: Call `import_suttas_lang_to_appdata()` before moving files
3. **Replace and insert**: `import_suttas_from_db()`, one transaction over the attached database (above)
4. **Cleanup**: Remove the database file after successful import

## Language bundles

A bundle linked to a language (the Thai Tipiṭaka, linked to `th`) is one
selection with that language. Its facts are in `backend/src/sutta_bundles.rs`;
what the windows show comes from the `bundle` object of the language's entry
in the compiled `assets/languages.json`, read by
`language_bundles_from_json()` and served to QML as JSON by
`AssetManager.get_language_bundles()`. Without that object (an app built with
an older `languages.json`) no bundle is offered or downloaded.

`LanguageBundleHelper.qml` holds the rule for both windows, and
`LanguageBundleCheckBox.qml` is the control above the language selector:

- The checkbox is a **binding** on the selector's selection (`th` selected →
  ticked). A tick only edits the selector's input text
  (`toggled_input_text()`); after the click the checkbox binds again, since a
  click assignment breaks the binding.
- The description line names the bundle's collections by their short labels
  ("Collections: DN, MN."), from the `collections` of the `bundle` object
  through `collections_label()`, so it stays one line as collections are
  added. `simsapa setup` prints the same label.
- The URLs are built from the language codes alone
  (`urls_for_languages()`): `th` gives `suttas_lang_th` and
  `suttas_bundle_thai_tipitaka`. The checkbox is never a second source of
  URLs. `simsapa setup` builds the same list in `setup_urls()`.
- `download_languages.txt` pre-fills the input, so an upgrade download ticks
  the checkbox and fetches the bundle with no extra code.
- The Sutta Languages window's remove section has a "Remove Thai Tipiṭaka"
  checkbox with the remove selector's polarity (ticked = to be removed),
  shown when `AssetManager.get_installed_bundles()` lists the bundle, whether
  or not `languages.json` describes it. Removal goes through `th`.

`tst_LanguageBundleHelper.qml` tests the rule with the two controls wired as
the windows wire them.

## Removal

`remove_sutta_languages()` (`backend/src/db/appdata.rs`) deletes a language's
rows through `delete_sutta_language_rows()`. A language with a bundle
(`backend/src/sutta_bundles.rs`: `th` brings the Thai Tipiṭaka) also loses the
bundle's rows under other languages (`removal_other_language_sources()`: the
Siam Rath `pli/siam`); no other Pāli edition is touched. Every folder of
`removal_index_folders()` (`th`, `pli.thai_tipitaka`, `th.thai_tipitaka`) is
appended to `remove_lang_index_dirs.txt`, and `check_remove_lang_index_dirs()`
removes them at the next start; it accepts only names that pass
`parse_index_folder_name()`.

`download_languages_to_export()` (`backend/src/app_data.rs`) writes the
language of every installed bundle to `download_languages.txt`, so the
download after a database upgrade brings the bundle back.

## Language Code Format

Language codes follow ISO 639 standards where applicable. The `LANG_CODE_TO_NAME` map in `backend/src/lookup.rs` contains the complete mapping.

**Examples**:
- `hu` - Magyar (Hungarian)
- `pt` - Português (Portuguese)  
- `it` - Italiano (Italian)
- `fr` - Français (French)
- `de` - Deutsch (German)
- `th` - ไทย (Thai)

**Base languages** (always included, cannot be downloaded separately):
- `en` - English
- `pli` - Pāli
- `san` - Sanskrit

## File Naming Convention

- Archive files: `suttas_lang_{lang}.tar.bz2`
- Database files in archive: `suttas_lang_{lang}.sqlite3`
- Auto-init file: `download_languages.txt` (in app_assets_dir)

## Comparison with Legacy Python Implementation

### Similarities
- Same URL format for language databases
- Same import-to-database pattern (now targets the single `appdata.sqlite3`)
- Same `download_languages.txt` initialization mechanism
- Same language filtering (excluding en, pli, san)

### Differences
- **Simpler**: No separate AssetManagement class hierarchy
- **Integrated**: Import happens during download/extract, not as separate step
- **Type-safe**: Rust provides compile-time safety vs Python's runtime checking
- **Single-threaded import**: Python used workers; Rust uses single thread in download worker

## Testing

To test the language download feature:

1. Create `download_languages.txt` in app-assets folder with content: `"hu, pt"`
2. Build and run the app
3. Open Download Appdata Window
4. Verify the input field is pre-filled with "hu, pt"
5. Verify the languages list shows available languages
6. Click Download
7. Verify downloads and imports complete successfully
8. Check appdata.sqlite3 for imported suttas

## Single-Database Architecture

All user-generated and seeded data now lives in a single `appdata.sqlite3`. Rows carry an `is_user_added` boolean so export/import flows can filter user-generated content (default `TRUE` for runtime inserts; bootstrap seeds explicitly set `FALSE`). The legacy `userdata.sqlite3` is no longer created; alpha testers upgrading from it are handled by a one-shot bridge at startup (see PROJECT_MAP.md → "One-Shot Legacy Userdata Bridge").

## Future Enhancements

Potential improvements:
- Progress indication for database import step
- Language removal functionality (already exists in legacy version)
- Index management for imported languages
- Language-specific search index generation
- Display imported language statistics
