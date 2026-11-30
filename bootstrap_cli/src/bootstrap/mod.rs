pub mod helpers;
pub mod appdata;
pub mod suttacentral;
pub mod dhammatalks_org;
pub mod suttas_core;
pub mod thanissaro_uid_map;
pub mod thanissaro_intro;
pub mod footnote_sutta_links;
pub mod dhammapada_munindo;
pub mod dhammapada_suttacentral;
pub mod dhammapada_tipitaka;
pub mod anandajoti_epub;
pub mod dhammapada_commentary_anandajoti;
pub mod jataka_commentary_anandajoti;
pub mod nyanadipa;
pub mod segment_files;
pub mod buddha_ujja;
pub mod cst_coverage;
pub mod tipitaka_xml;
pub mod dpd;
pub mod dppn;
pub mod completions;
pub mod library_imports;
pub mod chanting_practice;
pub mod parse_cips_index;
pub mod navigation_tree;
pub mod preflight;
pub mod source_paths;
pub mod thai_tipitaka;

use anyhow::{Result, Context};
use chrono::{DateTime, Local};

use std::path::{Path, PathBuf};
use std::{fs, env, thread, time};

use diesel::prelude::*;
use diesel_migrations::MigrationHarness;

use simsapa_backend::db::{
    fts5_integrity_check_all, DatabaseHandle, APPDATA_FTS_TABLES, APPDATA_MIGRATIONS,
    DICTIONARIES_FTS_TABLES, DICTIONARIES_MIGRATIONS, DPD_FTS_TABLES,
};
use simsapa_backend::{init_app_data, get_app_data, get_app_globals, get_create_simsapa_dir, get_create_simsapa_app_assets_path, normalize_lexically, logger};
use simsapa_backend::search::indexer;
use simsapa_backend::dictionary_manager_core::import_user_zip;
use simsapa_backend::db::fts_scripts::{analyze_db, journal_mode, vacuum_db};
use simsapa_backend::stardict_parse::StardictImportProgress;

pub use helpers::SuttaData;
pub use appdata::{AppdataBootstrap, DB_VERSION};
pub use dhammatalks_org::DhammatalksSuttaImporter;
pub use suttas_core::SuttasCoreImporter;
pub use dhammapada_munindo::DhammapadaMunindoImporter;
pub use dhammapada_suttacentral::DhammapadaSuttaCentralImporter;
pub use dhammapada_tipitaka::DhammapadaTipitakaImporter;
pub use dhammapada_commentary_anandajoti::import::DhammapadaCommentaryAnandajotiImporter;
pub use jataka_commentary_anandajoti::import::JatakaCommentaryAnandajotiImporter;
pub use nyanadipa::NyanadipaImporter;
pub use suttacentral::SuttaCentralImporter;
pub use buddha_ujja::BuddhaUjjaImporter;
pub use library_imports::LibraryImportsImporter;
pub use chanting_practice::ChantingPracticeImporter;
pub use tipitaka_xml::TipitakaXmlImporter;

pub trait SuttaImporter {
    fn import(&mut self, conn: &mut SqliteConnection) -> Result<()>;
}

pub fn create_database_connection(db_path: &Path) -> Result<SqliteConnection> {
    let db_url = db_path.to_str()
        .ok_or_else(|| anyhow::anyhow!("Invalid database path"))?;

    let conn = SqliteConnection::establish(db_url)?;
    Ok(conn)
}

pub fn run_migrations(conn: &mut SqliteConnection) -> Result<()> {
    conn.run_pending_migrations(APPDATA_MIGRATIONS)
        .map_err(|e| anyhow::anyhow!("Failed to execute pending database migrations: {}", e))?;
    Ok(())
}

/// Run the FTS5 integrity check on each of a database's external-content FTS
/// tables, after its last import. FTS5 reports no error when such an index is
/// out of step with its content table, so a failure stops the bootstrap.
pub fn check_fts_tables(db_path: &Path, tables: &[&str]) -> Result<()> {
    logger::info(&format!("=== FTS5 integrity check: {} ===", db_path.display()));
    let mut conn = create_database_connection(db_path)?;
    fts5_integrity_check_all(&mut conn, tables)
}

/// Create `dictionaries.sqlite3` and apply the dictionaries migrations.
///
/// The bootstrap starts from an emptied `dist/` folder, so this is the **only**
/// place the dictionaries schema comes into existence. The runtime deliberately
/// refuses to fabricate a dictionaries DB when the file is missing
/// (`DbManager::new()`, see docs/database-migrations.md) — a fabricated file is
/// not zero bytes, so `ensure_no_empty_db_files()` would never reclaim it and
/// the "was missing" diagnosis would be lost. That refusal is correct for the
/// app; it means the bootstrap has to create the DB explicitly, exactly as
/// `AppdataBootstrap` does for `appdata.sqlite3`.
///
/// Must run **before** `init_app_data()`, which opens the dictionaries DB and
/// immediately queries it (e.g. `refresh_dict_source_uid_caches`).
pub fn init_dictionaries_db(dict_db_path: &Path) -> Result<()> {
    logger::info(&format!("=== Create dictionaries.sqlite3: {} ===", dict_db_path.display()));

    if let Some(parent) = dict_db_path.parent() {
        ensure_directory_exists(parent)?;
    }

    let mut conn = create_database_connection(dict_db_path)
        .with_context(|| format!("Failed to connect to {}", dict_db_path.display()))?;

    let applied = conn.run_pending_migrations(DICTIONARIES_MIGRATIONS)
        .map_err(|e| anyhow::anyhow!("Failed to execute pending dictionaries migrations: {}", e))?;
    logger::info(&format!("Applied {} dictionaries migration(s)", applied.len()));

    Ok(())
}

pub fn ensure_directory_exists(path: &Path) -> Result<()> {
    if !path.exists() {
        fs::create_dir_all(path)?;
    }
    Ok(())
}

/// Main bootstrap function - orchestrates the entire bootstrap process
/// The options of the `bootstrap` command (see its `--help`).
#[derive(Debug, Default, Clone)]
pub struct BootstrapOptions {
    pub write_new_dotenv: bool,
    pub skip_appdata: bool,
    pub skip_dpd: bool,
    pub skip_languages: bool,
    pub only_languages: Option<String>,
    /// `--only-bundles`: comma-separated bundle codes.
    pub only_bundles: Option<String>,
    pub limit: Option<i32>,
    /// Also skips the `VACUUM` of each database: it only shrinks the files
    /// for their archives.
    pub skip_archives: bool,
}

/// Set by `bootstrap()` when `--limit` is given. See `skip_under_limit()`.
static LIMITED_RUN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `--limit` imports only the first N suttas of each limited source, so the
/// records a later step depends on (a `…/pli/ms` template, a SuttaCentral
/// record whose text it replaces, a CST record a commentary is grouped under)
/// are missing for most texts. A step that meets such a missing dependency
/// calls this: under `--limit` it logs a warning and returns `true`, and the
/// step skips that one text; in a full run it returns `false`, and the step
/// keeps failing, so a release can never ship with a text left out.
///
/// **A new import step that reads records another step wrote must go through
/// this for a missing record**, or `--limit` runs stop at that step. Only the
/// "record not there" case: a record that is there and wrong stays an error.
pub fn skip_under_limit(what: &str) -> bool {
    if LIMITED_RUN.load(std::sync::atomic::Ordering::Relaxed) {
        logger::warn(&format!("--limit: skipping {}", what));
        true
    } else {
        false
    }
}

pub fn bootstrap(options: BootstrapOptions) -> Result<()> {
    let BootstrapOptions {
        write_new_dotenv,
        skip_appdata,
        skip_dpd,
        skip_languages,
        only_languages,
        only_bundles,
        limit,
        skip_archives,
    } = options;
    logger::info("=== bootstrap() ===");
    if skip_archives {
        logger::info("--skip-archives flag set: the release .tar.bz2 archives will not be created, nor the databases vacuumed");
    }
    if skip_appdata {
        logger::info("--skip-appdata flag set: Appdata initialization and bootstrap will be skipped");
    }
    if skip_dpd {
        logger::info("--skip-dpd flag set: DPD initialization and bootstrap will be skipped");
    }
    if skip_languages {
        logger::info("--skip-languages flag set: Additional languages bootstrap will be skipped ('en', 'pli' will be still included)");
    }

    let parse_codes = |codes: &Option<String>| -> Option<Vec<String>> {
        codes.as_ref().map(|codes| {
            codes.split(',')
                .map(|s| s.trim().to_lowercase())
                .filter(|s| !s.is_empty())
                .collect()
        })
    };
    let only_bundles_vec = parse_codes(&only_bundles);
    if let Some(ref codes) = only_bundles_vec {
        for code in codes {
            if simsapa_backend::sutta_bundles::bundle_by_code(code).is_none() {
                anyhow::bail!("--only-bundles: unknown bundle code: {}", code);
            }
        }
        logger::info(&format!("--only-bundles flag set: Building bundles: {:?}", codes));
    }
    // `--only-bundles` without `--only-languages` imports no language.
    let only_languages_vec = preflight::language_filter(
        parse_codes(&only_languages).as_deref(), only_bundles_vec.as_deref());

    if let Some(ref langs) = only_languages_vec {
        logger::info(&format!("--only-languages flag set: Only importing languages: {:?}", langs));
    }

    let start_time: DateTime<Local> = Local::now();
    let iso_date = start_time.format("%Y-%m-%d").to_string();

    if let Some(lim) = limit {
        logger::info(&format!("Limit set to {}; texts whose source records the limit left out are skipped", lim));
    }
    LIMITED_RUN.store(limit.is_some(), std::sync::atomic::Ordering::Relaxed);

    // Running the binary with 'cargo run', the PWD is simsapa/bootstrap_cli/.
    // The asset folders are one level above simsapa/.
    //
    // The path is made **absolute against the current working directory** on
    // purpose. `SIMSAPA_DIR` is derived from it below, and
    // `get_create_simsapa_dir()` resolves a *relative* `SIMSAPA_DIR` against the
    // executable's directory first (a Windows portable-install requirement, see
    // docs/windows-portable-install.md). With `cargo run` the exe lives in
    // `bootstrap_cli/target/debug/`, so a relative `../../bootstrap-assets-resources/...`
    // would resolve to `bootstrap_cli/bootstrap-assets-resources/...` and be created
    // there — inputs read from the project-level folder, outputs written under
    // `bootstrap_cli/`. An absolute value sidesteps that rule entirely.
    let bootstrap_assets_dir = normalize_lexically(
        &env::current_dir()
            .context("Failed to get current working directory")?
            .join(source_paths::BOOTSTRAP_ASSETS_DIR_FROM_CRATE));

    if !bootstrap_assets_dir.exists() {
        anyhow::bail!(
            "Bootstrap assets directory not found: {}",
            bootstrap_assets_dir.display()
        );
    }

    // Check every source the selected steps read, and ArangoDB, before
    // anything is written: `clean_and_create_folders()` below empties `dist/`,
    // so a source found missing later costs the previous build as well.
    let steps = preflight::PreflightSteps::from_flags(
        skip_appdata, skip_dpd, skip_languages, only_languages_vec.as_deref(), only_bundles_vec.as_deref());
    let run_sc_languages = steps.sc_languages;
    preflight::run_preflight(&bootstrap_assets_dir, &steps)?;

    let release_dir = bootstrap_assets_dir
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| PathBuf::from("."))
        .join(format!("releases/{}-dev/", iso_date));
    let release_databases_dir = release_dir.join("databases/");
    let dist_dir = bootstrap_assets_dir.join("dist");
    let sc_data_dir = bootstrap_assets_dir.join(source_paths::SC_DATA_DIR);
    let cst_xml_dir = bootstrap_assets_dir.join(source_paths::CST_XML_DIR);
    let cst_fragments_db_path = bootstrap_assets_dir.join(source_paths::CST_FRAGMENTS_DB);

    // During bootstrap, don't touch the user's Simsapa dir (~/.local/share/simsapa)
    // Create files in the dist/ folder instead.
    // Setting the env var here to override any previous value.
    unsafe { env::set_var("SIMSAPA_DIR", dist_dir.join("simsapa")); }

    let simsapa_dir = get_create_simsapa_dir()
        .map_err(|e| anyhow::anyhow!("Failed to get simsapa directory: {}", e))?;
    let assets_dir = get_create_simsapa_app_assets_path();

    logger::info(&format!("Bootstrap simsapa_dir: {:?}", simsapa_dir));

    let dot_env_content = format!(
        r#"SIMSAPA_DIR={}
BOOTSTRAP_ASSETS_DIR={}
USE_TEST_DATA=false
DISABLE_LOG=false
ENABLE_PRINT_LOG=true
START_NEW_LOG=false
ENABLE_WIP_FEATURES=false
SAVE_STATS=false
RELEASE_CHANNEL=development
"#,
        simsapa_dir.display(),
        bootstrap_assets_dir.display()
    );

    // Only write .env file if it doesn't exist or if explicitly requested
    let dot_env_path = Path::new(".env");
    if write_new_dotenv || !dot_env_path.exists() {
        fs::write(dot_env_path, dot_env_content)
            .context("Failed to write .env file")?;
        logger::info("Created .env file");
    } else {
        logger::warn("Skipping .env file creation (already exists). Use --write-new-dotenv to overwrite.");
    }

    clean_and_create_folders(&simsapa_dir, &assets_dir, &release_dir, &release_databases_dir, &dist_dir)?;

    // Create the dictionaries DB up front, before anything opens it. It is
    // needed whichever steps are skipped: the DPD/DPPN imports write into it,
    // and `init_app_data()` queries it as soon as it runs. Re-running the
    // migrations on an existing file is a no-op.
    init_dictionaries_db(&assets_dir.join("dictionaries.sqlite3"))?;

    if !skip_appdata {
        logger::info("=== Create appdata.sqlite3 ===");

        // Create appdata.sqlite3 in the app-assets directory
        let appdata_db_path = assets_dir.join("appdata.sqlite3");
        let mut appdata_bootstrap = AppdataBootstrap::new(appdata_db_path.clone());

        // Create the appdata database, populated later.
        appdata_bootstrap.run()?;

        logger::info("=== Importing suttas from various sources ===");

        // Get database connection for sutta imports
        let mut conn = create_database_connection(&appdata_db_path)?;

        // Import suttas from SuttaCentral
        {
            // Required, checked by the preflight; this guards a folder removed
            // mid-run. `build_sc_spine()` below would otherwise also skip.
            if !matches!(sc_data_dir.try_exists(), Ok(true)) {
                anyhow::bail!("SuttaCentral data directory not found: {}", sc_data_dir.display());
            }
            logger::info("Importing suttas from SuttaCentral");
            for lang in ["en", "pli"] {
                let mut importer = SuttaCentralImporter::new(sc_data_dir.clone(), lang, limit);
                importer.import(&mut conn)?;
            }
            appdata::record_sc_data_version(&mut conn, &sc_data_dir)?;
        }

        // Import suttas from tipitaka.org (CST).
        //
        // The report is carried to the navigation-tree build below, which fills
        // in the toc-leaf assignment half of it and logs the whole thing --
        // only the spine knows which leaves ended up opening a record.
        let mut cst_report = {
            let mut importer = TipitakaXmlImporter::new(
                cst_fragments_db_path.clone(),
                source_paths::cst_source_dir(&cst_xml_dir),
                source_paths::cst_toc_dir(&cst_xml_dir),
            );
            importer.import(&mut conn)?
        };

        // Import from Dhammatalks.org
        {
            // Required: Ṭhānissaro's English translations. The preflight has
            // already checked it; this guards a folder removed mid-run.
            let dhammatalks_path = bootstrap_assets_dir.join(source_paths::DHAMMATALKS_SUTTAS_DIR);
            if !matches!(dhammatalks_path.try_exists(), Ok(true)) {
                anyhow::bail!("Dhammatalks.org resource path not found: {}", dhammatalks_path.display());
            }
            logger::info("Importing suttas from dhammatalks.org");
            let mut importer = DhammatalksSuttaImporter::new(dhammatalks_path, limit);
            importer.import(&mut conn)?;
        }

        // Segmented translations from suttas-core. They replace HTML-only
        // records written above (SuttaCentral, dhammatalks.org), so this runs
        // after those imports, and before the navigation-tree builds, which
        // resolve each leaf against the final uids. See docs/suttas-core-import.md.
        {
            let suttas_core_path = bootstrap_assets_dir.join(source_paths::SUTTAS_CORE_DB);
            logger::info("Importing segmented translations from suttas-core");
            let mut importer = SuttasCoreImporter::new(suttas_core_path, limit);
            importer.import(&mut conn)?;
        }

        // Daw Mya Tin's Dhammapada verses and stories from tipitaka.net, from
        // the dhammapada-tipitaka-net-export database. Imported as commentary,
        // `dhp<range>.att/en/daw`, with the grouping copied from the
        // `dhp….att/en/opentipitaka` records of the CST import above.
        {
            let exported_db_path = bootstrap_assets_dir.join(source_paths::DHAMMAPADA_TIPITAKA_NET_DB);
            if exported_db_path.exists() {
                logger::info("Importing suttas from dhammapada-tipitaka-net (exported DB)");
                let mut importer = DhammapadaTipitakaImporter::new(exported_db_path);
                importer.import(&mut conn)?;
            } else {
                logger::warn(&format!("Dhammapada Tipitaka.net exported database not found: {:?}", exported_db_path));
                logger::warn("Run: simsapa_bootstrap_cli dhammapada-tipitaka-net-export <legacy_db> <output_db>");
            }
        }

        // Nyanadipa's Sutta Nipāta, Munindo's Dhammapada, and the Dhammapada
        // translations SuttaCentral has only as HTML (Ānandajoti,
        // Buddharakkhita, Feldmeier), from their segment files. Required, as
        // every translation source is; their templates are the `…/pli/ms`
        // records of the SuttaCentral import, and the last three replace the
        // text of its HTML records. See docs/munindo-nyanadipa-segmentation.md.
        {
            logger::info("Importing suttas from nyanadipa-translations/bilara");
            let mut importer = NyanadipaImporter::new(bootstrap_assets_dir.join(source_paths::NYANADIPA_DIR));
            importer.import(&mut conn)?;

            logger::info("Importing suttas from dhammapada-munindo/bilara");
            let mut importer = DhammapadaMunindoImporter::new(bootstrap_assets_dir.join(source_paths::DHAMMAPADA_MUNINDO_DIR));
            importer.import(&mut conn)?;

            logger::info("Importing suttas from dhammapada-suttacentral/bilara");
            let mut importer = DhammapadaSuttaCentralImporter::new(bootstrap_assets_dir.join(source_paths::DHAMMAPADA_SUTTACENTRAL_DIR));
            importer.import(&mut conn)?;
        }

        // Ānandajoti's Dhammapada commentary, one page per vagga, from the
        // dhammapada-commentary-extract output. Its rows copy their grouping
        // from the `dhp….att/en/opentipitaka` records of the CST import above.
        // See docs/dhammapada-commentary-anandajoti.md.
        {
            logger::info("Importing suttas from dhammapada-commentary-anandajoti");
            let mut importer = DhammapadaCommentaryAnandajotiImporter::new(
                bootstrap_assets_dir.join(source_paths::dhammapada_commentary_anandajoti_dir()),
                bootstrap_assets_dir.join(source_paths::dhammapada_commentary_epub_file()),
            );
            importer.import(&mut conn)?;
        }

        // Ānandajoti's Jātaka translation, one page per Jātaka, from the
        // jataka-commentary-extract output. Its rows copy their grouping from
        // the `ja<N>.att/en/opentipitaka` records of the CST import above and
        // need the `ja<N>.att/pli/cst` record. See
        // docs/jataka-commentary-anandajoti.md.
        {
            logger::info("Importing suttas from jataka-commentary-anandajoti");
            let mut importer = JatakaCommentaryAnandajotiImporter::new(
                bootstrap_assets_dir.join(source_paths::jataka_commentary_anandajoti_dir()),
                bootstrap_assets_dir.join(source_paths::jataka_commentary_epub_file()),
            );
            importer.import(&mut conn)?;
        }

        // The navigation tree is built after every sutta import, so each
        // leaf's `sutta_uid` is resolved against rows that exist and one that
        // is missing can be reported rather than guessed.
        logger::info("=== Build navigation tree (SuttaCentral spine) ===");
        // The SC spine build also rewrites the generated blurbs file in the
        // repository's own `assets/` folder, which the app embeds.
        let repo_assets_dir = navigation_tree::blurb_export::default_assets_dir()?;
        navigation_tree::build_sc_spine(&mut conn, &sc_data_dir, Some(&repo_assets_dir))?;

        logger::info("=== Build navigation tree (CST spine) ===");
        {
            navigation_tree::build_cst_spine(
                &mut conn,
                &source_paths::cst_site_dir(&cst_xml_dir),
                &source_paths::cst_source_dir(&cst_xml_dir),
                &cst_fragments_db_path,
                Some(&mut cst_report),
            )?;
        }
        cst_report.log_summary();

        logger::info("=== Bootstrap Library Imports ===");

        // Import library documents from library-imports.toml
        {
            let library_imports_toml_path = bootstrap_assets_dir.join(source_paths::LIBRARY_IMPORTS_TOML);
            let library_imports_books_folder = bootstrap_assets_dir.join(source_paths::LIBRARY_IMPORTS_BOOKS_DIR);

            // Get database connection for library imports (using main appdata database)
            let mut conn = create_database_connection(&appdata_db_path)?;

            let mut importer = LibraryImportsImporter::new(
                library_imports_toml_path,
                library_imports_books_folder,
            );

            // Import library documents - errors are logged but don't stop the bootstrap
            match importer.import(&mut conn) {
                Ok(_) => logger::info("Library imports completed successfully"),
                Err(e) => logger::error(&format!("Library imports failed: {}", e)),
            }

            drop(conn);
        }

        // Import chanting practice data from TOML definition
        logger::info("=== Bootstrap Chanting Practice ===");
        {
            let chanting_practice_dir = bootstrap_assets_dir.join(source_paths::CHANTING_PRACTICE_DIR);
            let recordings_dest_dir = assets_dir.join("chanting-recordings");

            let mut conn = create_database_connection(&appdata_db_path)?;

            let mut importer = ChantingPracticeImporter::new(
                chanting_practice_dir,
                recordings_dest_dir,
                false,
            );

            match importer.import(&mut conn) {
                Ok(_) => logger::info("Chanting practice import completed successfully"),
                Err(e) => logger::error(&format!("Chanting practice import failed: {}", e)),
            }

            drop(conn);
        }

        // Drop connection to close database before further operations
        drop(conn);

        // Note: appdata.tar.bz2 is created later, after DPD bootstrap, FTS5
        // indexes, and the AppSettings cache warm — so the shipped archive
        // contains the warmed `app_settings` row.

    } else {
        logger::info("Skipping Appdata initialization and bootstrap");
    }

    // Digital Pāli Dictionary
    if !skip_dpd {
        // The destination file must exist before `init_app_data()` opens it:
        // the connection pools keep the file they opened, and the migration
        // runs in place. It is also switched out of WAL mode there, the only
        // point where nothing has it open: the pools keep it open through the
        // VACUUM, ANALYZE and tar below, and a WAL-mode file changes under tar
        // when the pool reaper closes them (see `dpd::prepare_dpd_output()`).
        dpd::prepare_dpd_output(&bootstrap_assets_dir, &assets_dir)?;
        init_app_data();
        dpd::dpd_bootstrap(&bootstrap_assets_dir, &assets_dir, limit)?;

        // Import Dictionary of Pāli Proper Names
        dppn::dppn_bootstrap(&bootstrap_assets_dir, &assets_dir)
            .map_err(|e| anyhow::anyhow!("DPPN bootstrap failed: {}", e))?;

        // Import Whitney's Sanskrit Roots StarDict zip as an English dictionary.
        // let whitney_zip_path = bootstrap_assets_dir.join("stardict-imports/whitney-gd.zip");
        // import_stardict_zip_bootstrap(&whitney_zip_path, "whitney", "en")?;

        logger::info("=== Prepare dictionaries.sqlite3 (and its archive) ===");
        let dict_db_path = assets_dir.join("dictionaries.sqlite3");
        // ANALYZE must run before the archive so shipped DBs arrive with
        // `sqlite_stat1` / `sqlite_stat4` populated. Without it the bundled
        // SQLite picks a catastrophic plan for Headword Match — see
        // tasks/prd-fixing-headword-match-slow-query.md.
        check_fts_tables(&dict_db_path, &DICTIONARIES_FTS_TABLES)?;
        if !skip_archives {
            vacuum_db(&dict_db_path)?;
        }
        analyze_db(&dict_db_path)?;
        if !skip_archives {
            create_database_archive(&dict_db_path, &release_databases_dir)?;
        }

        logger::info("=== Prepare dpd.sqlite3 (and its archive) ===");
        let dpd_db_path = assets_dir.join("dpd.sqlite3");
        check_fts_tables(&dpd_db_path, &DPD_FTS_TABLES)?;
        if !skip_archives {
            vacuum_db(&dpd_db_path)?;
        }
        analyze_db(&dpd_db_path)?;
        if !skip_archives {
            create_database_archive(&dpd_db_path, &release_databases_dir)?;
        }
    } else {
        logger::info("Skipping DPD initialization and bootstrap");
    }

    // === Build fulltext indexes for base languages for index.tar.bz2 ===
    logger::info("=== Build fulltext indexes for base languages ===");
    {
        // Ensure app data is initialized (may already be from DPD step)
        init_app_data();
        let app_data = get_app_data();
        let globals = get_app_globals();
        let paths = &globals.paths;

        // Build sutta indexes for base languages (en, pli, san)
        for lang in ["en", "pli", "san"] {
            logger::info(&format!("Building sutta index for base language: {}", lang));
            match indexer::build_sutta_index(&app_data.dbm.appdata, &paths.suttas_index_dir, lang) {
                Ok(_) => {}
                Err(e) => logger::warn(&format!("Failed to build sutta index for {}: {}", lang, e)),
            }
        }

        // Build dict_word indexes for all available languages
        match indexer::get_dict_word_languages(&app_data.dbm.dictionaries) {
            Ok(dict_langs) => {
                for lang in &dict_langs {
                    logger::info(&format!("Building dict_word index for language: {}", lang));
                    match indexer::build_dict_index(&app_data.dbm.dictionaries, &paths.dict_words_index_dir, lang) {
                        Ok(_) => {}
                        Err(e) => logger::warn(&format!("Failed to build dict index for {}: {}", lang, e)),
                    }
                }
            }
            Err(e) => logger::warn(&format!("Failed to get dict_word languages: {}", e)),
        }

        // Register a single parent `dictionaries` row for the bold-
        // definitions category. The Tantivy `source_uid` values for these
        // entries are per-row `ref_code`s (Nikāya-dependent), so the
        // reconcile pass identifies the valid set by querying DPD's
        // `bold_definitions.ref_code` rather than `dictionaries.label`.
        match app_data.dbm.dictionaries.ensure_bold_definitions_parent_dictionary() {
            Ok(true) => logger::info("Registered bold-definitions parent dictionary"),
            Ok(false) => {}
            Err(e) => logger::warn(&format!(
                "Failed to register bold-definitions parent dictionary: {:#}", e
            )),
        }

        // Append DPD bold-definitions into the unified Pāli dict index.
        // Must run after the "pli" dict index is built since that step
        // clears the index; bold rows share the dict schema and are
        // distinguished by `is_bold_definition = true`.
        match indexer::append_bold_definitions_to_dict_index(&app_data.dbm.dpd, &paths.dict_words_index_dir, "pli") {
            Ok(_) => {}
            Err(e) => logger::warn(&format!("Failed to append bold definitions to dict index: {}", e)),
        }

        // Mark user-imported dictionaries that were just covered by the
        // `build_dict_index` pass as indexed, so the startup reconcile pass
        // does not redundantly re-index them. Targeted by label so only the
        // dictionaries we know are in the freshly-built Tantivy index get
        // marked; anything else stays NULL and reconcile still picks it up.
        let now = chrono::Utc::now().naive_utc();
        for label in ["dppn"] {
            match app_data.dbm.dictionaries.set_indexed_at_by_label(label, now) {
                Ok(_) => logger::info(&format!("Marked '{}' as indexed_at = now", label)),
                Err(e) => logger::warn(&format!("Failed to set indexed_at for '{}': {:#}", label, e)),
            }
        }

        // Build library indexes for all available languages
        match indexer::get_library_languages(&app_data.dbm.appdata) {
            Ok(library_langs) => {
                for lang in &library_langs {
                    logger::info(&format!("Building library index for language: {}", lang));
                    match indexer::build_library_index(&app_data.dbm.appdata, &paths.library_index_dir, lang) {
                        Ok(_) => {}
                        Err(e) => logger::warn(&format!("Failed to build library index for {}: {}", lang, e)),
                    }
                }
            }
            Err(e) => logger::warn(&format!("Failed to get library languages: {}", e)),
        }

        // Write VERSION file before archiving
        indexer::write_version_file(&paths.index_dir)?;

        // Extra safety: wait for the OS to finalize filesystem metadata writes (mmap flushes)
        // after the backend has already synced the directory and released the writer lock.
        thread::sleep(time::Duration::from_millis(500));

        // Create index.tar.bz2 from the index/ directory
        if !skip_archives {
            logger::info("=== Create index.tar.bz2 ===");
            create_index_archive(&assets_dir, &release_databases_dir)?;
        }
    }

    // Warm the AppSettings caches into appdata.sqlite3 BEFORE archiving so the
    // shipped DB launches with zero SELECT DISTINCT work on the GUI thread.
    // At this point en/pli suttas, libraries, chanting, DPD, DPPN and FTS5
    // indexes are all in place — the five cache fields can be fully populated.
    // Additional per-language sutta DBs are imported into separate
    // `suttas_lang_*.sqlite3` files (not the main appdata), so they don't
    // affect these caches.
    if !skip_appdata {
        // Seed the Gloss tab's curated set-phrase selections before archiving.
        // Bootstrap-only: a new database version ships new built-in data, there
        // is no app-init re-seeding (see docs/gloss-ai-word-selection.md).
        // The rules are resolved against the DPD headwords, so a failure stops
        // the bootstrap rather than ship a release without them.
        logger::info("=== Seed gloss phrase selections ===");
        {
            let app_data = simsapa_backend::get_app_data();
            let n = app_data
                .dpd_lemma_index()
                .and_then(|index| app_data.dbm.appdata.seed_gloss_phrase_selections(&index))
                .context("Failed to seed gloss phrase selections")?;
            logger::info(&format!("Seeded {} gloss phrase selection rows", n));
        }

        // Import the confirmed gloss data bank (exported session JSONs in
        // gloss-data-cache/) as built-in word-selection cache rows, so the
        // shipped appdata.tar.bz2 carries them. Same code path as the
        // `import-gloss-data` CLI subcommand; it scans the top level plus the
        // human-checked/ and agent-checked/ subfolders (candidates/ and
        // agent-answers/ are never scanned).
        logger::info("=== Import gloss data bank (gloss-data-cache/) ===");
        {
            let gloss_data_cache_dir = bootstrap_assets_dir.join(source_paths::GLOSS_DATA_CACHE_DIR);
            let dir_has_json = |dir: &std::path::Path| -> bool {
                std::fs::read_dir(dir)
                    .map(|entries| {
                        entries.flatten().any(|e| {
                            let p = e.path();
                            p.is_file() && p.extension().map(|x| x.eq_ignore_ascii_case("json")).unwrap_or(false)
                        })
                    })
                    .unwrap_or(false)
            };
            // Session files may live at the top level or only in the checked
            // subfolders — the gate must match the import's scan.
            let has_session_files = dir_has_json(&gloss_data_cache_dir)
                || source_paths::GLOSS_CHECKED_SUBDIRS
                    .iter()
                    .any(|sub| dir_has_json(&gloss_data_cache_dir.join(sub)));
            if has_session_files {
                let appdata_db_path = assets_dir.join("appdata.sqlite3");
                match crate::import_gloss_data::import_gloss_data(&appdata_db_path, &[gloss_data_cache_dir]) {
                    Ok(()) => {}
                    Err(e) => logger::warn(&format!("Gloss data bank import failed: {}", e)),
                }
            } else {
                logger::info("No gloss session JSON files in gloss-data-cache/, skipping.");
            }
        }

        logger::info("=== Warm AppSettings caches ===");
        simsapa_backend::app_data::warm_caches_into_appdata();

        logger::info("=== Prepare appdata.sqlite3 (and its archive) ===");
        let appdata_db_path = assets_dir.join("appdata.sqlite3");
        check_fts_tables(&appdata_db_path, &APPDATA_FTS_TABLES)?;
        if !skip_archives {
            vacuum_db(&appdata_db_path)?;
        }
        analyze_db(&appdata_db_path)?;
        if !skip_archives {
            create_appdata_archive(&assets_dir, &release_databases_dir)?;
        }
    }

    // The Thai Tipiṭaka aligned database is read before the languages: the
    // `th` import leaves out the SuttaCentral Royal texts the bundle carries.
    let aligned_db_path = bootstrap_assets_dir.join(source_paths::thai_tipitaka_aligned_db());
    let thai_aligned = if steps.thai_tipitaka {
        let mut conn = thai_tipitaka::open_aligned_db(&aligned_db_path)?;
        Some(thai_tipitaka::read_aligned(&mut conn)?)
    } else {
        None
    };
    let bundled_royal_nikayas = thai_aligned.as_ref().map(thai_tipitaka::royal_nikayas).unwrap_or_default();

    logger::info("=== Bootstrap Languages from SuttaCentral ===");

    // Import suttas for each language from SuttaCentral ArangoDB. sc-data and
    // ArangoDB are required here, checked by the preflight; a failure of either
    // mid-run stops the bootstrap rather than shipping without the languages.
    // A single language that fails to import is logged and the rest continue.
    if run_sc_languages {
        if matches!(sc_data_dir.try_exists(), Ok(true)) {
            // Connect to ArangoDB to get the languages list
            match suttacentral::connect_to_arangodb() {
                Ok(db) => {
                    match suttacentral::get_sorted_languages_list(&db) {
                        Ok(languages) => {
                            // Filter languages if only_languages was specified
                            let filtered_languages: Vec<String> = if let Some(ref only_langs) = only_languages_vec {
                                languages.into_iter()
                                    .filter(|lang| only_langs.contains(&lang.to_lowercase()))
                                    .collect()
                            } else {
                                languages
                            };

                            let total_languages = filtered_languages.len();
                            logger::info(&format!("Found {} languages to import from SuttaCentral", total_languages));

                            for (idx, lang) in filtered_languages.iter().enumerate() {
                                let lang_num = idx + 1;
                                logger::info(&format!("=== Importing language: {} ({}/{}) ===", lang, lang_num, total_languages));

                                let lang_db_path = assets_dir.join(format!("suttas_lang_{}.sqlite3", lang));

                                // Create the language-specific database with appdata schema
                                let mut lang_conn = create_database_connection(&lang_db_path)?;
                                run_migrations(&mut lang_conn)?;

                                // Import suttas for this language
                                let mut importer = SuttaCentralImporter::new(sc_data_dir.clone(), lang, limit)
                                    .with_bundled_royal_nikayas(bundled_royal_nikayas.clone());
                                match importer.import(&mut lang_conn) {
                                    Ok(_) => {
                                        // Check if any suttas were actually imported
                                        use diesel::prelude::*;

                                        #[derive(QueryableByName)]
                                        struct CountResult {
                                            #[diesel(sql_type = diesel::sql_types::BigInt)]
                                            count: i64,
                                        }

                                        let count_query = "SELECT COUNT(*) as count FROM suttas";
                                        let count_result: Result<CountResult, _> = diesel::sql_query(count_query)
                                            .get_result(&mut lang_conn);

                                        let sutta_count = count_result.map(|r| r.count).unwrap_or(0);

                                        drop(lang_conn);

                                        if sutta_count == 0 {
                                            logger::warn(&format!("Language {} has 0 suttas, skipping archive creation and removing database", lang));
                                            // Remove the database file
                                            if lang_db_path.exists()
                                                && let Err(e) = fs::remove_file(&lang_db_path) {
                                                    logger::error(&format!("Failed to remove empty database for {}: {}", lang, e));
                                                }
                                        } else {
                                            logger::info(&format!("Language {} has {} suttas", lang, sutta_count));

                                            // Build sutta index for this language
                                            let globals = get_app_globals();
                                            let lang_db_url = lang_db_path.to_str()
                                                .ok_or_else(|| anyhow::anyhow!("Invalid lang db path"))
                                                .and_then(DatabaseHandle::new);

                                            match lang_db_url {
                                                Ok(lang_db_handle) => {
                                                    match indexer::build_sutta_index(&lang_db_handle, &globals.paths.suttas_index_dir, lang) {
                                                        Ok(_) => logger::info(&format!("Built sutta index for language: {}", lang)),
                                                        Err(e) => logger::error(&format!("Failed to build sutta index for {}: {}", lang, e)),
                                                    }
                                                }
                                                Err(e) => logger::error(&format!("Failed to open lang db for indexing {}: {}", lang, e)),
                                            }

                                            // Create archive with database and index directory
                                            let lang_index_dir = globals.paths.suttas_index_dir.join(lang);
                                            if skip_archives {
                                                // The leftover index must go either way: see cleanup_language_index_dir().
                                                cleanup_language_index_dir(&lang_index_dir, lang);
                                            } else {
                                                match create_language_archive(&lang_db_path, std::slice::from_ref(&lang_index_dir), &assets_dir, &release_databases_dir) {
                                                    Ok(_) => {
                                                        logger::info(&format!("Successfully created archive for language: {}", lang));
                                                        cleanup_language_index_dir(&lang_index_dir, lang);
                                                    }
                                                    Err(e) => {
                                                        logger::error(&format!("Failed to create archive for language {}: {}", lang, e));
                                                    }
                                                }
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        logger::error(&format!("Failed to import language {}: {}", lang, e));
                                        drop(lang_conn);
                                        // Continue with next language
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            anyhow::bail!("Failed to get languages list from ArangoDB: {:#}", e);
                        }
                    }
                }
                Err(e) => {
                    anyhow::bail!("Failed to connect to ArangoDB: {:#}", e);
                }
            }
        } else {
            anyhow::bail!("SuttaCentral data directory not found: {}", sc_data_dir.display());
        }
    } else {
        logger::info("Skipping SuttaCentral languages bootstrap");
    }

    logger::info("=== Bootstrap Hungarian from Buddha Ujja ===");

    // Import Hungarian translations from Buddha Ujja
    if !skip_languages {
        let lang = "hu";

        // Selected by the only_languages filter, the same decision the
        // preflight checked the Buddha Ujja source for.
        if steps.hungarian {
            let bu_db_path = bootstrap_assets_dir.join(source_paths::BUDDHA_UJJA_DB);
            if bu_db_path.exists() {
                logger::info("Importing Hungarian suttas from Buddha Ujja");

                let lang_db_path = assets_dir.join(format!("suttas_lang_{}.sqlite3", lang));

                // Create the language-specific database with appdata schema
                let mut lang_conn = create_database_connection(&lang_db_path)?;
                run_migrations(&mut lang_conn)?;

                // Import Hungarian suttas directly into the language database
                let mut importer = BuddhaUjjaImporter::new(bu_db_path);
                importer.import(&mut lang_conn)?;
                drop(lang_conn);

                // Build sutta index for Hungarian
                let globals = get_app_globals();
                let lang_db_url = lang_db_path.to_str()
                    .ok_or_else(|| anyhow::anyhow!("Invalid lang db path"));

                match lang_db_url.and_then(DatabaseHandle::new) {
                    Ok(lang_db_handle) => {
                        match indexer::build_sutta_index(&lang_db_handle, &globals.paths.suttas_index_dir, lang) {
                            Ok(_) => logger::info(&format!("Built sutta index for language: {}", lang)),
                            Err(e) => logger::error(&format!("Failed to build sutta index for {}: {}", lang, e)),
                        }
                    }
                    Err(e) => logger::error(&format!("Failed to open lang db for indexing {}: {}", lang, e)),
                }

                // Create archive with database and index directory
                let lang_index_dir = globals.paths.suttas_index_dir.join(lang);
                if !skip_archives {
                    create_language_archive(&lang_db_path, std::slice::from_ref(&lang_index_dir), &assets_dir, &release_databases_dir)?;
                }
                cleanup_language_index_dir(&lang_index_dir, lang);
            } else {
                logger::warn(&format!("Buddha Ujja database not found: {:?}", bu_db_path));
                logger::warn("Skipping Hungarian sutta import");
            }
        } else {
            logger::info("Skipping Hungarian (not in --only-languages list)");
        }
    } else {
        logger::info("Skipping Hungarian from Buddha Ujja bootstrap");
    }

    logger::info("=== Bootstrap the Thai Tipiṭaka bundle ===");

    if let Some(ref aligned) = thai_aligned {
        let db = suttacentral::connect_to_arangodb()
            .context("Failed to connect to ArangoDB for the Pāli titles")?;
        let pali_titles = suttacentral::get_titles(&db, "pli")?;
        // The CST aṭṭhakathā units the Mahamakut commentary is merged into.
        let att_units = tipitaka_xml::att_units(&cst_fragments_db_path)?;
        // The same folder as `AppGlobalPaths::suttas_index_dir`, which is
        // `<app-assets>/index/suttas`.
        let suttas_index_dir = assets_dir.join("index").join("suttas");
        thai_tipitaka::bootstrap_bundle(
            aligned,
            &pali_titles,
            &att_units,
            &thai_tipitaka::BundleStepPaths {
                aligned_db: &aligned_db_path,
                assets_dir: &assets_dir,
                release_databases_dir: &release_databases_dir,
                suttas_index_dir: &suttas_index_dir,
            },
            skip_archives,
        )?;

        // The release must not carry the Royal texts twice.
        let lang_th_db = assets_dir.join("suttas_lang_th.sqlite3");
        if matches!(lang_th_db.try_exists(), Ok(true)) {
            thai_tipitaka::check_lang_th_without_bundled_royal(&lang_th_db, &bundled_royal_nikayas)?;
        } else {
            logger::warn(&format!(
                "This release has the Thai Tipiṭaka bundle but no suttas_lang_th: release it only with a \
                 suttas_lang_th built together with this bundle, which leaves out the SuttaCentral Royal \
                 texts of {:?}",
                bundled_royal_nikayas
            ));
        }
    } else {
        logger::info("Skipping the Thai Tipiṭaka bundle");
    }

    // Per-language sutta DBs above were imported into separate
    // `suttas_lang_*.sqlite3` files, so they did not modify the main
    // appdata.sqlite3's `app_settings` caches. Refresh the local dist copy
    // anyway so the working dir's appdata reflects everything that was
    // imported. The shipped `appdata.tar.bz2` was archived earlier and is
    // NOT re-created here.
    if !skip_appdata {
        logger::info("=== Refresh AppSettings caches in dist appdata ===");
        simsapa_backend::app_data::warm_caches_into_appdata();
    }

    logger::info("=== Release Info ===");

    write_release_info(&assets_dir, &release_dir, &release_databases_dir)?;

    if !skip_languages && only_languages_vec.is_none() {
        logger::info("=== Copy languages.json to assets/ ===");

        // Copy languages.json from release_dir to the Simsapa project's assets/ folder
        let languages_json_src = release_dir.join("languages.json");

        // Use CARGO_MANIFEST_DIR to get the bootstrap_cli/ directory, then go up one level to project root
        let cargo_manifest_dir = env::var("CARGO_MANIFEST_DIR")
            .context("CARGO_MANIFEST_DIR environment variable not set")?;
        let project_assets_dir = PathBuf::from(cargo_manifest_dir)
            .parent()
            .context("Failed to get project root directory from CARGO_MANIFEST_DIR")?
            .join("assets");
        let languages_json_dst = project_assets_dir.join("languages.json");

        fs::copy(&languages_json_src, &languages_json_dst)
            .with_context(|| format!("Failed to copy languages.json from {:?} to {:?}",
                languages_json_src, languages_json_dst))?;

        logger::info(&format!("Copied languages.json to {:?}", languages_json_dst));
    }

    logger::info("=== Bootstrap completed ===");
    if skip_archives {
        logger::warn("--skip-archives: no .tar.bz2 archives were created and no database was vacuumed; this run is not a release");
    }

    let end_time = Local::now();
    let duration = end_time - start_time;

    let msg = format!(
r#"
======
Bootstrap started: {}
Bootstrap ended:   {}
Duration:          {}
"#,
        start_time.format("%Y-%m-%d %H:%M:%S"),
        end_time.format("%Y-%m-%d %H:%M:%S"),
        format_duration(duration)
    );

    logger::info(&msg);

    logger::info("=== Copy log.txt ===");

    let log_src = simsapa_dir.join("log.txt");
    let log_dst = release_dir.join("log.txt");
    fs::copy(&log_src, &log_dst)
        .with_context(|| format!("Failed to copy log.txt from {:?} to {:?}", log_src, log_dst))?;

    Ok(())
}

pub fn clean_and_create_folders(
    simsapa_dir: &Path,
    assets_dir: &Path,
    release_dir: &Path,
    release_databases_dir: &Path,
    dist_dir: &Path
) -> Result<()> {
    logger::info("=== clean_and_create_folders() ===");

    // Clean and create directories
    for dir in [
        dist_dir, // remove and re-create dist/ first
        assets_dir, // app-assets is in dist/ during bootstrap
        release_dir,
    ] {
        if dir.exists() {
            fs::remove_dir_all(dir)
                .with_context(|| format!("Failed to remove directory: {}", dir.display()))?;
        }
        fs::create_dir_all(dir)
            .with_context(|| format!("Failed to create directory: {}", dir.display()))?;
    }

    fs::create_dir_all(release_databases_dir)
        .with_context(|| format!("Failed to create directory: {}", release_databases_dir.display()))?;

    // create_app_dirs(); // Not needed yet, we only need simsapa_dir and assets_dir at the moment.

    // Remove unzipped_stardict directory if it exists
    let unzipped_stardict_dir = simsapa_dir.join("unzipped_stardict");
    if unzipped_stardict_dir.exists() {
        fs::remove_dir_all(&unzipped_stardict_dir)
            .with_context(|| format!("Failed to remove unzipped_stardict directory: {}", unzipped_stardict_dir.display()))?;
    }

    // Remove .tar.bz2 files in simsapa_dir
    if simsapa_dir.exists() {
        let entries = fs::read_dir(simsapa_dir)
            .with_context(|| format!("Failed to read simsapa directory: {}", simsapa_dir.display()))?;

        for entry in entries {
            let entry = entry?;
            let path = entry.path();
            if path.is_file()
                && let Some(extension) = path.extension()
                    && extension == "bz2" && path.to_string_lossy().ends_with(".tar.bz2") {
                        fs::remove_file(&path)
                            .with_context(|| format!("Failed to remove file: {}", path.display()))?;
                        logger::info(&format!("Removed: {}", path.display()));
                    }
        }
    }

    // Clear log.txt
    let log_path = simsapa_dir.join("log.txt");
    fs::write(&log_path, "")
        .with_context(|| format!("Failed to clear log file: {}", log_path.display()))?;

    logger::info("Bootstrap cleanup and folder creation completed");
    Ok(())
}

/// Refuse to archive a database file that is not complete on its own.
///
/// `tar` reads only the main file. In WAL mode, committed pages can still be
/// in the `-wal` file, and while any connection (an `AppData` pool) has the
/// file open, a checkpoint can write them into the main file in the middle of
/// the read: `tar: dpd.sqlite3: file changed as we read it`, or, worse, an
/// archive that tar accepted and that lacks the last commits. Each database
/// must reach the archive step in rollback-journal mode; the switch out of WAL
/// is made before anything opens the file (`dpd::prepare_dpd_output()`), since
/// it needs an exclusive lock. A leftover `-journal` means a write is still
/// open or was interrupted.
pub(crate) fn ensure_archivable_db(db_path: &Path) -> Result<()> {
    let mode = journal_mode(db_path)?;
    if mode == "wal" {
        anyhow::bail!(
            "{} is in journal_mode = WAL and cannot be archived while it is open: switch it to \
             journal_mode = DELETE before init_app_data() opens it (see dpd::prepare_dpd_output())",
            db_path.display()
        );
    }
    let hot_journal = PathBuf::from(format!("{}-journal", db_path.display()));
    if let Ok(true) = hot_journal.try_exists() {
        anyhow::bail!("{} exists: a write to the database is open or was interrupted", hot_journal.display());
    }
    Ok(())
}

/// Create tar.bz2 archive from a database file and move to release directory
///
/// Takes a database path (e.g., "path/to/appdata.sqlite3") and creates a compressed
/// tar.bz2 archive (e.g., "appdata.tar.bz2") in the same directory, then moves it
/// to the release directory.
pub fn create_database_archive(db_path: &Path, release_databases_dir: &Path) -> Result<()> {
    let db_name = db_path.file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow::anyhow!("Invalid database filename"))?;

    // Create tar name by replacing .sqlite3 with .tar.bz2
    let tar_name = db_name.replace(".sqlite3", ".tar.bz2");

    let db_dir = db_path.parent()
        .ok_or_else(|| anyhow::anyhow!("Invalid database path"))?;

    ensure_archivable_db(db_path)?;

    logger::info(&format!("Creating {} archive", tar_name));

    let tar_result = std::process::Command::new("tar")
        .arg("cjf")
        .arg(&tar_name)
        .arg(db_name)
        .current_dir(db_dir)
        .status()
        .context("Failed to execute tar command")?;

    if !tar_result.success() {
        anyhow::bail!("tar command failed for {}", tar_name);
    }

    // Move tar archive to release directory
    let tar_src = db_dir.join(&tar_name);
    let tar_dst = release_databases_dir.join(&tar_name);
    fs::rename(&tar_src, &tar_dst)
        .with_context(|| format!("Failed to move {} to release directory", tar_name))?;

    logger::info(&format!("Created and moved {} to {:?}", tar_name, release_databases_dir));

    Ok(())
}

/// Create appdata.tar.bz2 containing the appdata database and any asset directories
/// (e.g., chanting-recordings/) that need to be distributed alongside it.
pub fn create_appdata_archive(assets_dir: &Path, release_databases_dir: &Path) -> Result<()> {
    let tar_name = "appdata.tar.bz2";
    ensure_archivable_db(&assets_dir.join("appdata.sqlite3"))?;

    logger::info(&format!("Creating {} archive", tar_name));

    let mut tar_args = vec!["cjf", tar_name, "appdata.sqlite3"];

    // Include chanting-recordings/ directory if it exists
    let chanting_dir = assets_dir.join("chanting-recordings");
    match chanting_dir.try_exists() {
        Ok(true) => {
            tar_args.push("chanting-recordings");
            logger::info("Including chanting-recordings/ in appdata archive");
        }
        _ => {
            logger::info("No chanting-recordings/ directory found, skipping");
        }
    }

    let tar_result = std::process::Command::new("tar")
        .args(&tar_args)
        .current_dir(assets_dir)
        .status()
        .context("Failed to execute tar command")?;

    if !tar_result.success() {
        anyhow::bail!("tar command failed for {}", tar_name);
    }

    // Move tar archive to release directory
    let tar_src = assets_dir.join(tar_name);
    let tar_dst = release_databases_dir.join(tar_name);
    fs::rename(&tar_src, &tar_dst)
        .with_context(|| format!("Failed to move {} to release directory", tar_name))?;

    logger::info(&format!("Created and moved {} to {:?}", tar_name, release_databases_dir));

    Ok(())
}

/// Create index.tar.bz2 from the index/ directory under assets_dir.
pub fn create_index_archive(assets_dir: &Path, release_databases_dir: &Path) -> Result<()> {
    let index_dir = assets_dir.join("index");
    match index_dir.try_exists() {
        Ok(true) => {}
        _ => {
            logger::warn("No index/ directory found, skipping index.tar.bz2 creation");
            return Ok(());
        }
    }

    logger::info("Creating index.tar.bz2 archive");

    let tar_result = std::process::Command::new("tar")
        .arg("cjf")
        .arg("index.tar.bz2")
        .arg("index")
        .current_dir(assets_dir)
        .status()
        .context("Failed to execute tar command for index archive")?;

    if !tar_result.success() {
        anyhow::bail!("tar command failed for index.tar.bz2");
    }

    let tar_src = assets_dir.join("index.tar.bz2");
    let tar_dst = release_databases_dir.join("index.tar.bz2");
    fs::rename(&tar_src, &tar_dst)
        .with_context(|| "Failed to move index.tar.bz2 to release directory".to_string())?;

    logger::info(&format!("Created and moved index.tar.bz2 to {:?}", release_databases_dir));

    Ok(())
}

/// Create a per-language archive containing the .sqlite3 file and its sutta
/// index directories.
///
/// The archive is named after the database (e.g., `suttas_lang_hu.tar.bz2`) and contains:
/// - `suttas_lang_hu.sqlite3`
/// - each of `index_dirs` that exists, relative to `assets_dir`: `index/suttas/hu/`,
///   or for a bundle `index/suttas/th.thai_tipitaka/` and `index/suttas/pli.thai_tipitaka/`
pub fn create_language_archive(
    db_path: &Path,
    index_dirs: &[PathBuf],
    assets_dir: &Path,
    release_databases_dir: &Path,
) -> Result<()> {
    let db_name = db_path.file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| anyhow::anyhow!("Invalid database filename"))?;

    let tar_name = db_name.replace(".sqlite3", ".tar.bz2");

    ensure_archivable_db(db_path)?;

    logger::info(&format!("Creating {} archive", tar_name));

    let mut cmd = std::process::Command::new("tar");
    cmd.arg("cjf")
        .arg(&tar_name)
        .arg(db_name);

    // Include each index directory that exists (relative to assets_dir)
    for index_dir in index_dirs {
        if let Ok(true) = index_dir.try_exists() {
            match index_dir.strip_prefix(assets_dir) {
                Ok(rel_path) => {
                    cmd.arg(rel_path.to_str().unwrap_or(""));
                }
                Err(_) => anyhow::bail!(
                    "{} is not under {}: it cannot go into {}",
                    index_dir.display(), assets_dir.display(), tar_name
                ),
            }
        }
    }

    let tar_result = cmd
        .current_dir(assets_dir)
        .status()
        .context("Failed to execute tar command for language archive")?;

    if !tar_result.success() {
        anyhow::bail!("tar command failed for {}", tar_name);
    }

    let tar_src = assets_dir.join(&tar_name);
    let tar_dst = release_databases_dir.join(&tar_name);
    fs::rename(&tar_src, &tar_dst)
        .with_context(|| format!("Failed to move {} to release directory", tar_name))?;

    logger::info(&format!("Created and moved {} to {:?}", tar_name, release_databases_dir));

    Ok(())
}

/// Remove a per-language fulltext index folder after the language's deliverable
/// tarball has been created.
///
/// The index data already travels inside `suttas_lang_<lang>.tar.bz2`, and the
/// shipped `index.tar.bz2` / `appdata.tar.bz2` were archived earlier with only
/// the base languages, so the folder left in `index/suttas/<lang>/` serves no
/// deliverable. Leaving it behind is actively harmful when running the app
/// against the bootstrapped dist dir: the fulltext searcher opens every
/// subdirectory of `index/suttas/`, so search returns results for suttas that
/// are not in the dist `appdata.sqlite3`, and opening them silently falls back
/// to the `/pli/ms` text.
///
/// Only call this for a language that was imported into a separate
/// `suttas_lang_*.sqlite3` file — never for the base languages (en, pli, san),
/// whose suttas live in appdata and whose index dirs must stay.
pub fn cleanup_language_index_dir(lang_index_dir: &Path, lang: &str) {
    match lang_index_dir.try_exists() {
        Ok(true) => {
            match fs::remove_dir_all(lang_index_dir) {
                Ok(_) => logger::info(&format!(
                    "Removed leftover fulltext index dir for {}: {}",
                    lang, lang_index_dir.display()
                )),
                Err(e) => logger::error(&format!(
                    "Failed to remove fulltext index dir for {}: {}",
                    lang, e
                )),
            }
        }
        Ok(false) => {}
        Err(e) => logger::error(&format!(
            "Failed to check fulltext index dir for {}: {}",
            lang, e
        )),
    }
}

/// Language information with sutta count, one entry of `languages.json`.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct LanguageInfo {
    pub code: String,
    pub name: String,
    pub sutta_count: usize,
    /// The sutta bundle the language brings, when it has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bundle: Option<BundleInfo>,
}

/// The `bundle` object of a `languages.json` entry: what the download and
/// language lists show beside the language.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
struct BundleInfo {
    pub code: String,
    pub title: String,
    pub archive_bytes: u64,
    pub installed_bytes: u64,
    /// The free space the install needs at its peak (`BundleSidecar::peak_bytes()`).
    #[serde(default)]
    pub peak_bytes: u64,
    /// Records per source (`siam`, `royal`, `mcu`, `mbu`), every source of
    /// the bundle listed.
    pub counts: indexmap::IndexMap<String, i64>,
    /// The collections the bundle holds in any edition, in canon order.
    pub collections: Vec<String>,
}

/// The display title of a bundle in `languages.json`.
fn bundle_title(code: &str) -> &'static str {
    match code {
        "thai_tipitaka" => "Thai Tipiṭaka",
        _ => "",
    }
}

/// The bundles built in this run (`suttas_bundle_*.sqlite3` in `assets_dir`),
/// as `languages.json` describes them, sorted by code.
fn bundle_infos(assets_dir: &Path, release_databases_dir: &Path) -> Result<Vec<(String, BundleInfo)>> {
    let mut out = Vec::new();
    for entry in fs::read_dir(assets_dir)? {
        let path = entry?.path();
        let Some(file_name) = path.file_name().and_then(|n| n.to_str()) else { continue };
        let Some(code) = thai_tipitaka::bundle_code_from_db_file_name(file_name) else { continue };
        let bundle = simsapa_backend::sutta_bundles::bundle_by_code(code)
            .ok_or_else(|| anyhow::anyhow!("{} is not a bundle in SUTTA_BUNDLES", file_name))?;

        let sidecar = thai_tipitaka::read_sidecar(&path)?;
        let found = thai_tipitaka::source_counts(&path)?;
        let counts = bundle.sources.iter()
            .map(|&(_, source)| (source.to_string(), found.get(source).copied().unwrap_or(0)))
            .collect();
        let archive = release_databases_dir.join(file_name.replace(".sqlite3", ".tar.bz2"));
        let archive_bytes = match archive.try_exists() {
            Ok(true) => fs::metadata(&archive)?.len(),
            _ => 0,
        };
        out.push((bundle.language.to_string(), BundleInfo {
            code: code.to_string(),
            title: bundle_title(code).to_string(),
            archive_bytes,
            installed_bytes: sidecar.installed_bytes(),
            peak_bytes: sidecar.peak_bytes(),
            counts,
            collections: sidecar.collections,
        }));
    }
    out.sort_by(|a, b| a.1.code.cmp(&b.1.code));
    Ok(out)
}

/// Adds the bundles to their languages' entries. A bundle built without its
/// language (`--only-bundles`) gets the language's entry from the app's
/// compiled `languages.json`, so the file is still whole when copied by hand.
fn attach_bundles(language_infos: &mut Vec<LanguageInfo>, bundles: Vec<(String, BundleInfo)>, compiled_languages_json: &str) {
    for (lang, info) in bundles {
        if let Some(entry) = language_infos.iter_mut().find(|l| l.code == lang) {
            entry.bundle = Some(info);
            continue;
        }
        let compiled: Vec<LanguageInfo> = serde_json::from_str(compiled_languages_json).unwrap_or_default();
        let (name, sutta_count) = compiled.iter().find(|l| l.code == lang)
            .map(|l| (l.name.clone(), l.sutta_count))
            .unwrap_or_else(|| (lang.clone(), 0));
        logger::warn(&format!(
            "languages.json: the {} bundle was built without {}; its entry takes the sutta_count {} from assets/languages.json",
            info.code, lang, sutta_count
        ));
        language_infos.push(LanguageInfo { code: lang, name, sutta_count, bundle: Some(info) });
    }
    language_infos.sort_by(|a, b| a.code.cmp(&b.code));
}

/// Write release info TOML file and languages.json
///
/// Collects language database information and writes:
/// 1. release_info.toml with version, date, and available languages
/// 2. languages.json with language code, name, and sutta count
pub fn write_release_info(assets_dir: &Path, release_dir: &Path, release_databases_dir: &Path) -> Result<()> {
    use simsapa_backend::lookup::LANG_CODE_TO_NAME;

    // Helper struct for raw SQL count query
    #[derive(Debug, QueryableByName)]
    struct CountResult {
        #[diesel(sql_type = diesel::sql_types::BigInt)]
        count: i64,
    }

    // Find all suttas_lang_*.sqlite3 files in assets_dir
    let entries = fs::read_dir(assets_dir)
        .with_context(|| format!("Failed to read assets directory: {}", assets_dir.display()))?;

    let mut suttas_lang_list: Vec<String> = Vec::new();
    let mut language_infos: Vec<LanguageInfo> = Vec::new();

    for entry in entries {
        let entry = entry?;
        let path = entry.path();

        if path.is_file()
            && let Some(file_name) = path.file_name().and_then(|n| n.to_str())
                && file_name.starts_with("suttas_lang_") && file_name.ends_with(".sqlite3") {
                    // Extract language code from filename
                    // 'suttas_lang_hu.sqlite3' -> 'hu'
                    let lang_code = file_name
                        .strip_prefix("suttas_lang_")
                        .and_then(|s| s.strip_suffix(".sqlite3"))
                        .unwrap_or("");

                    if !lang_code.is_empty() {
                        suttas_lang_list.push(format!("\"{}\"", lang_code));

                        // Get sutta count from the database
                        let mut conn = SqliteConnection::establish(path.to_str().unwrap())
                            .with_context(|| format!("Failed to connect to database: {:?}", path))?;

                        let count_query = "SELECT COUNT(*) as count FROM suttas";
                        let count_result: CountResult = diesel::sql_query(count_query)
                            .get_result(&mut conn)
                            .with_context(|| format!("Failed to query sutta count for {}", lang_code))?;

                        let lang_name = LANG_CODE_TO_NAME.get(lang_code as &str)
                            .copied()
                            .unwrap_or(lang_code);

                        language_infos.push(LanguageInfo {
                            code: lang_code.to_string(),
                            name: lang_name.to_string(),
                            sutta_count: count_result.count as usize,
                            bundle: None,
                        });
                    }
                }
    }

    // Sort the language list for consistent output
    suttas_lang_list.sort();
    language_infos.sort_by(|a, b| a.code.cmp(&b.code));

    let suttas_lang = suttas_lang_list.join(", ");

    let bundles = bundle_infos(assets_dir, release_databases_dir)?;
    let suttas_bundles = bundles.iter().map(|(_, b)| format!("\"{}\"", b.code)).collect::<Vec<_>>().join(", ");
    attach_bundles(&mut language_infos, bundles, simsapa_backend::app_settings::LANGUAGES_JSON);

    // Format datetime in ISO 8601 format
    let now = Local::now();
    let date = now.format("%Y-%m-%dT%H:%M:%S").to_string();

    let release_info = format!(
r#"
[[assets.releases]]
date = "{}"
version_tag = "v{}"
github_repo = "simsapa/simsapa-assets"
suttas_lang = [{}]
suttas_bundles = [{}]
title = "Updates"
description = ""
"#,
        date,
        DB_VERSION,
        suttas_lang,
        suttas_bundles
    );

    logger::info(&release_info);

    let release_info_path = release_dir.join("release_info.toml");
    fs::write(&release_info_path, release_info)
        .with_context(|| format!("Failed to write release_info.toml to {}", release_info_path.display()))?;

    logger::info(&format!("Wrote release info to {:?}", release_info_path));

    // Write languages.json
    let languages_json = serde_json::to_string_pretty(&language_infos)
        .context("Failed to serialize language infos to JSON")?;

    let languages_json_path = release_dir.join("languages.json");
    fs::write(&languages_json_path, languages_json)
        .with_context(|| format!("Failed to write languages.json to {}", languages_json_path.display()))?;

    logger::info(&format!("Wrote languages.json to {:?}", languages_json_path));

    Ok(())
}

fn format_duration(duration: chrono::Duration) -> String {
    let total_seconds = duration.num_seconds();
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;

    format!("{}:{:02}:{:02}", hours, minutes, seconds)
}

#[allow(dead_code)]
fn import_stardict_zip_bootstrap(zip_path: &Path, label: &str, lang: &str) -> Result<()> {
    logger::info(&format!(
        "=== Import StarDict zip: {} (label: {}, lang: {}) ===",
        zip_path.display(), label, lang
    ));

    match zip_path.try_exists() {
        Ok(true) => {}
        Ok(false) => return Err(anyhow::anyhow!("Zip file not found: {}", zip_path.display())),
        Err(e) => return Err(anyhow::anyhow!("Cannot access zip {}: {}", zip_path.display(), e)),
    }

    let cancel = std::sync::atomic::AtomicBool::new(false);
    import_user_zip(zip_path, label, lang, &|p| {
        match p {
            StardictImportProgress::Extracting { .. } => logger::info("  extracting..."),
            StardictImportProgress::Parsing => logger::info("  parsing..."),
            StardictImportProgress::InsertingWords { done, total } => {
                if total > 0 && (done == 0 || done == total || done % 1000 == 0) {
                    logger::info(&format!("  inserting words: {}/{}", done, total));
                }
            }
            StardictImportProgress::Identified { title, total } => {
                logger::info(&format!("  importing {}, {} total entries...", title, total))
            }
            StardictImportProgress::Done => logger::info("  done."),
            StardictImportProgress::Failed { msg } => logger::error(&format!("  failed: {}", msg)),
            StardictImportProgress::Aborted { inserted } => {
                logger::info(&format!("  aborted (kept {} entries).", inserted))
            }
        }
    }, &cancel)
    .map_err(|e| anyhow::anyhow!("Failed to import StarDict zip {}: {}", zip_path.display(), e))?;

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn thai_bundle() -> (String, BundleInfo) {
        ("th".to_string(), BundleInfo {
            code: "thai_tipitaka".to_string(),
            title: bundle_title("thai_tipitaka").to_string(),
            archive_bytes: 10,
            installed_bytes: 20,
            peak_bytes: 30,
            counts: [("siam", 1), ("royal", 2), ("mcu", 3), ("mbu", 4)].iter().map(|(s, n)| (s.to_string(), *n)).collect(),
            collections: vec!["dn".to_string(), "mn".to_string()],
        })
    }

    fn info(code: &str, count: usize) -> LanguageInfo {
        LanguageInfo { code: code.to_string(), name: code.to_string(), sutta_count: count, bundle: None }
    }

    #[test]
    fn test_languages_json_bundle_object() {
        let mut infos = vec![info("de", 5), info("th", 7)];
        attach_bundles(&mut infos, vec![thai_bundle()], "[]");
        let json = serde_json::to_string(&infos).unwrap();
        assert_eq!(
            json,
            r#"[{"code":"de","name":"de","sutta_count":5},{"code":"th","name":"th","sutta_count":7,"bundle":{"code":"thai_tipitaka","title":"Thai Tipiṭaka","archive_bytes":10,"installed_bytes":20,"peak_bytes":30,"counts":{"siam":1,"royal":2,"mcu":3,"mbu":4},"collections":["dn","mn"]}}]"#
        );
        // The old entry shape still parses.
        let parsed: Vec<LanguageInfo> = serde_json::from_str(r#"[{"code":"th","name":"ไทย","sutta_count":3}]"#).unwrap();
        assert!(parsed[0].bundle.is_none());
    }

    #[test]
    fn test_bundle_without_its_language_takes_the_compiled_entry() {
        let mut infos = vec![info("de", 5)];
        attach_bundles(&mut infos, vec![thai_bundle()], r#"[{"code":"th","name":"ไทย","sutta_count":3239}]"#);
        let th = infos.iter().find(|l| l.code == "th").unwrap();
        assert_eq!((th.name.as_str(), th.sutta_count), ("ไทย", 3239));
        assert!(th.bundle.is_some());
        assert_eq!(infos.iter().map(|l| l.code.as_str()).collect::<Vec<_>>(), ["de", "th"]);
    }
}
