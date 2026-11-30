# Thai Tipiṭaka bundle

An optional download that comes with the Thai language (`th`). It holds the
Siam Rath Pāli edition in Thai script and three Thai translations, placed under
the uids the app already uses. The PRD is
`tasks/2026-11-24-174219-prd---thai-tipitaka-bundle.md` (or `tasks/archive/`).

| Edition | uid | `language` | `source_uid` |
|---|---|---|---|
| Siam Rath Pāli (สยามรัฐ) | `<sc_uid>/pli/siam` | `pli` | `siam` |
| Royal translation (ฉบับหลวง) | `<sc_uid>/th/royal` | `th` | `royal` |
| MCU translation (มจร.) | `<sc_uid>/th/mcu` | `th` | `mcu` |
| Mahamakut translation (มมร.) | `<sc_uid>/th/mbu` | `th` | `mbu` |

`<sc_uid>` is the SuttaCentral uid (`mn1`, `dn22`). `siam` is the edition's
label in uids; `sya` is only SuttaCentral's name for its page references.

**What the bundle holds today:** DN and MN, in all four editions (737 records:
siam 186, royal 186, mcu 179, mbu 186; MCU MN stops at MN 93 in the source
dump). The other collections are added by the alignment tool and a
re-bootstrap, with no app change.

**Not built yet:** the Mahamakut commentary (`<cst_att_text_code>/th/mbu`),
the bundle's own fulltext index folders and the Thai word segmenter, romanized
DPD lookups from a Siam Rath selection, the "Siam Rath Mūla in Search"
checkbox, and the `VACUUM` after removal. Until the index folders exist, the
bundle's records are found by Contains search (the FTS5 trigram index, built on
import), not by Fulltext search.

## 1. Data flow

```
D-tipitaka dumps ──► thai-tipitaka-parser ──► thai-tipitaka-aligned.sqlite3 ──► bootstrap ──► suttas_bundle_thai_tipitaka.tar.bz2
                     (align to sc uids)        + alignment report                (render HTML)
```

- **Sources:** kit119/D-tipitaka release 1.2 (`pali_siam`, `thai_royal`,
  `thai_mcu`, `thai_mbu`, from the E-Tipitaka 2.1.0 CD), cloned unchanged to
  `bootstrap-assets-resources/thai-tipitaka/D-tipitaka/`. Its `README.md`
  there records the pinned commit and the sha256 of each dump.
- **The alignment tool** is `thai-tipitaka-parser`, its own git repo in
  `bootstrap-assets-resources/thai-tipitaka/`. It parses the dumps, places each
  edition's suttas under SuttaCentral uids, and writes the aligned database,
  the report (`thai-tipitaka-alignment-report.md` / `.tsv`) and the acceptance
  of each edition × collection. Its own docs hold the alignment rules
  (`docs/alignment.md`), the aligned-database contract with the bootstrap
  (`docs/aligned-db.md`) and the source layout (`docs/source-layout.md`).
  Hand placements go in `thai-tipitaka/alignment-overrides.toml`.
- **`sya<vol>.<n>` is a Siam Rath page, not a paragraph number.** The tool
  places a sutta at a heading on its `sya` page.
- **Source defects are reported, never repaired**, in the report: typos and
  missing paragraphs in D-tipitaka, and wrong `sya` references in
  SuttaCentral. Layout normalization (joining pages and line-broken words,
  collapsing justification spaces) is not a repair.
- **The romanizer has one copy**, `backend/src/thai_pali.rs`
  (`thai_pali_to_roman()`), which the tool includes by `#[path]`. Keep it
  std-only.

## 2. The bootstrap step

`bootstrap_cli/src/bootstrap/thai_tipitaka.rs` reads the aligned database
(accepted collections only, `meta.schema_version` checked) and writes
`suttas_bundle_thai_tipitaka.sqlite3`: the appdata schema, the bundle's
`suttas` rows only, and no FTS5 table (the app's insert trigger builds the
trigram index on import).

- **Selected by** `th` in a normal run, by `--only-languages th` (which builds
  `suttas_lang_th` too) and by `--only-bundles thai_tipitaka`. The aligned
  database is a `required` preflight source under it.
- **Records:** `title` and `title_ascii` are the Thai heading, `title_pali`
  comes from the Pāli titles, `nikaya` takes the SuttaCentral form (`mn`), the
  range columns are filled, `content_json` is NULL. `content_plain` stays in
  Thai script, also for Siam Rath. Each record carries its edition's
  attribution in `source_info` / `copyright`.
- **Markup:** each Siam Rath paragraph number (and MCU's `{n}`, which is the
  Siam Rath number) gets an anchor `id="siam-<n>"` in Arabic digits; the
  visible number keeps its Thai digits. MCU's own `[n]` is shown without an
  anchor. Footnotes become per-record endnotes with the standard footnote
  markup.
- **SuttaCentral's Royal texts are left out of `suttas_lang_th`, collection by
  collection:** a `th/siam_rath` text is dropped only when the bundle built in
  the same run carries Royal for its nikāya (`royal_nikayas()`,
  `drop_bundled_siam_rath()`). Today `suttas_lang_th` keeps the Royal SN, AN
  and one Snp text as `…/th/siam_rath`, plus Dhīranandī and Jayasāro.
- **`--only-bundles` alone** does not rebuild `suttas_lang_th`.
  `check_lang_th_without_bundled_royal()` stops the run when the dist
  `suttas_lang_th` still holds `siam_rath` texts of a collection the bundle
  now carries (the Royal translation would ship twice). The dist folder is
  emptied on every run, so after `--only-bundles` alone there is nothing to
  check, and the step warns that the bundle must ship with a `suttas_lang_th`
  built in the same run.
- **Release info:** `write_release_info()` writes a `bundle` object into the
  `th` entry of `languages.json` (`archive_bytes`, `installed_bytes`, counts
  per source, `collections`), from the sidecar
  `suttas_bundle_thai_tipitaka.sizes.json`. `release_info.toml` gets
  `suttas_bundles = ["thai_tipitaka"]`. The report is copied next to the
  archive.
- **A partial run's `languages.json` lists only the languages built in that
  run.** It is copied into `assets/` only on a full run; after a partial run,
  patch the `th` entry into `assets/languages.json` by hand, never copy the
  whole file. The app reads the compiled copy, so rebuild the app afterwards.

## 3. Download and import

The language and the bundle are one selection: `th` downloads
`suttas_lang_th.tar.bz2` and `suttas_bundle_thai_tipitaka.tar.bz2`, in both
download windows and in `simsapa setup`. The Thai Tipiṭaka checkbox is a view
of the language selection, never a second source of URLs. The rule is in
`LanguageBundleHelper.qml`; the windows and the checkbox are described in
[language-download-implementation.md](./language-download-implementation.md),
"Language bundles".

- **The registry** is `SUTTA_BUNDLES` in `backend/src/sutta_bundles.rs`, the
  only place the bundle's language, sources and index folders are written.
  Removal, the index folder of a record and the related-text ranking read it.
- **Import:** `import_suttas_lang_to_appdata()` takes `suttas_bundle_*.sqlite3`
  as it takes `suttas_lang_*.sqlite3`. `import_suttas_from_db()` copies the
  rows in SQLite (`ATTACH`, `DELETE` by uid, `INSERT … SELECT`, one
  transaction), so the text is never all in memory, then one `ANALYZE` runs.
  A database that fails to import makes the call return an error; the GUI then
  does not move that archive's files into `app-assets/`.
- **Upgrade:** `download_languages_to_export()` writes `th` to
  `download_languages.txt` when any bundle record is installed, so a database
  upgrade fetches both archives again.

## 4. Index folders

- A bundle's records belong in their own folders, `index/suttas/th.thai_tipitaka/`
  and `index/suttas/pli.thai_tipitaka/`; `parse_index_folder_name()` accepts
  `<lang>` and `<lang>.<bundle>` and refuses anything else (`..`, `/`).
- **Each record is indexed in exactly one folder** (`index_folder_for_record()`).
  `build_sutta_index(lang)` therefore leaves the bundle's records out of
  `index/suttas/<lang>/`. Indexed there, the `pli/siam` records would stay in
  `pli/` after Thai is removed, and Fulltext search would keep finding them.
- Until the bundle folders are built, the archive holds the database only.

## 5. Removal

Removing `th` (or ticking "Remove Thai Tipiṭaka", the same action) runs
`delete_sutta_language_rows()`: every `th` row, and the bundle's rows of other
languages (`pli` / `siam`). `/pli/ms` and `/pli/cst` are never touched. The
index folders `th`, `th.thai_tipitaka` and `pli.thai_tipitaka` go into
`remove_lang_index_dirs.txt` and are removed at the next start. The deleted
rows stay in `appdata.sqlite3` as free pages until a `VACUUM`.

## 6. Reading

- **Commentary ranking:** `related_text_lookup()` ranks a candidate of the same
  language and the same bundle (`same_bundle_family()`) right after the
  record's own source, and `pli/siam` is out of the "any Pāli" step. From
  `mn1/pli/siam` the Pāli commentary still opens.
- **Default column:** a `siam` text opens beside `<base>/th/royal` when it
  exists (`default_english_for_pali()`), and a Thai translation without
  segments (`royal`, `mcu`, `mbu`, SuttaCentral's `siam_rath`) opens beside
  `<base>/pli/siam` when it exists, else `<base>/pli/ms`
  (`get_pali_for_translated()`). The segmented Dhīranandī and Jayasāro texts
  keep `/pli/ms`, which they align with line by line.
- **Column alignment:** the bundle's records are one family across both
  languages (`text_family()`); they have no `content_json`, so the block
  layout is used, in Lines as well as in Columns (an opened text without
  segments keeps its columns in Lines).
- **Sort order:** `siam` sorts after the `ms` and `cst` records of its kind.
- **Font:** `.suttacentral.thai-tipitaka` takes Sarabun, so the Thai-script
  `/pli/siam` pages get the Thai font although their body class is `lang-pli`.

## 7. Search

- **A `siam` record is never a Pāli edition twin.** `pali_edition_twins` and
  `has_other_edition` cover `ms` and `cst` only. The twin filter hides every
  twin of the hidden edition whether or not the query found its partner; that
  is safe for MS and CST (the same Roman text), but no query matches both
  scripts, so a Siam Rath twin would make Thai-script queries return nothing.
- The commentary search options go by the uid's text kind (`.att` / `.tik`),
  whatever the source, so they will cover the Thai commentary too.
- The language filter's `pli` covers the `pli/siam` records, `th` the Thai
  translations.
