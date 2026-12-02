# Thai Tipiṭaka bundle

An optional download that comes with the Thai language (`th`). It holds the
Siam Rath Pāli edition in Thai script, three Thai translations and the
Mahamakut translation of the commentaries, placed under the uids the app
already uses. The PRD is
`tasks/2026-11-24-174219-prd---thai-tipitaka-bundle.md` (or `tasks/archive/`).

| Edition | uid | `language` | `source_uid` |
|---|---|---|---|
| Siam Rath Pāli (สยามรัฐ) | `<sc_uid>/pli/siam` | `pli` | `siam` |
| Royal translation (ฉบับหลวง) | `<sc_uid>/th/royal` | `th` | `royal` |
| MCU translation (มจร.) | `<sc_uid>/th/mcu` | `th` | `mcu` |
| Mahamakut translation (มมร.) | `<sc_uid>/th/mbu` | `th` | `mbu` |
| Mahamakut commentary (อรรถกถา) | `<cst_att_unit>/th/mbu` (`mn1.att/th/mbu`) | `th` | `mbu` |

`<sc_uid>` is the SuttaCentral uid (`mn1`, `dn22`). `siam` is the edition's
label in uids; `sya` is only SuttaCentral's name for its page references.

**What the bundle holds today (phase 1):** DN and MN, in all four editions,
with the Mahamakut commentary (923 records: siam 186, royal 186, mcu 179,
mbu 372 — 186 canon and 186 commentary). MCU lacks MN 94–100: its volume 13
ends at paragraph 625 in the source dump. **Phase 2** adds SN, AN, KN, the
Vinaya and the Abhidhamma, collection by collection, in the alignment tool
(its own task list); a collection joins the bundle when the tool accepts it,
with a re-bootstrap and no app change. The download windows name the
collections from the `bundle` object of `languages.json` ("DN, MN").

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
- **Private-use glyphs are mapped, as an encoding normalization.**
  Mahamakut writes `ฐ` as U+F700 (the tail-less `ฐ` of the old Windows Thai
  fonts) 6 811 times; no other dump has a private-use character. The tool
  maps every Thai glyph variant of U+F700–U+F71A to the character it draws,
  so the reader shows the letter, and the report lists each mapped character
  with its count per edition and volume. The defect is reported upstream to
  kit119/D-tipitaka. The search analyzers fold the same table (§8), for the
  books and dictionaries users import.
- **The romanizer and the glyph table have one copy each**,
  `backend/src/thai_pali.rs` (`thai_pali_to_roman()`) and
  `backend/src/thai_pua.rs` (`THAI_PUA_FOLDS`), which the tool includes by
  `#[path]`. Keep both std-only. The romanizer writes the niggahīta as `ṁ`,
  the app-wide form (§6.1).

### 1.1 The alignment report and acceptance

The tool places each sutta of each edition by one of four methods, in this
order: an override, its SuttaCentral `sya` page, its title and order between
placed neighbours, or a range record. Each edition × collection is
**accepted** when its coverage (placed suttas over the SuttaCentral suttas of
the collection) reaches the threshold, **0.95** for every collection so far;
the bootstrap reads accepted collections only. The report's first table
gives the counts per method; the rest lists the `sya` disagreements with
SuttaCentral, the suttas left out, title mismatches, the commentary sections
and the source issues the parser found, all kept verbatim.

DN and MN (report of 2026-11-30): every edition is accepted with **no
override** (`alignment-overrides.toml` is empty). Siam Rath, Royal and
Mahamakut place all 186 suttas (DN: 32 by `sya`, 2 by title and order; MN:
101 and 51); MCU MN has coverage 0.954, the seven suttas its dump lacks left
out. 53 suttas have a `sya` reference one or two pages after their heading
(MN 13–50, MN 140–152, DN 22–23), and are placed by title and order.

### 1.2 Adding a collection

The bundle holds DN and MN. The other collections (SN, AN, KN, Vinaya,
Abhidhamma, in that order) are aligned in the tool and planned in its own
`tasks/`. A new collection is **new rows in the aligned database and a
re-bootstrap**, with no change to the app or the bootstrap step: the step
reads every `accepted` collection, and the download size and the
"Collections:" line come from the measured `languages.json`.

To check a new collection before a release:

1. **Report.** Read the tool's report with the maintainer: coverage per
   method, the suttas left out, the `sya` disagreements, title mismatches,
   and for Mahamakut the commentary openings and closings per volume.
   Overrides go in `alignment-overrides.toml`; re-run `align`.
2. **Acceptance.** Each edition × collection is `accepted` at the threshold
   (0.95 so far, §1.1), or the maintainer sets another. The DN and MN rows of
   the aligned database stay as they were (only `meta.tool_version` changes).
3. **Bootstrap.** `--only-bundles thai_tipitaka --only-languages th`, so the
   bundle and `suttas_lang_th` are built from the same acceptance table. Take
   `languages.json` from a full run, never from this partial one (§2).
4. **The item-10 guard.** Where Royal is accepted for the collection,
   `royal_nikayas()` drops SuttaCentral's Royal texts of that collection
   (`…/th/siam_rath`) from `suttas_lang_th`, and
   `check_lang_th_without_bundled_royal()` stops the bundle step if a
   `suttas_lang_th` built earlier still holds them. Check also that the
   bundle has every Royal text the `th` archive lost, so none is missing.
5. **Tests.** The tool's real-data tests, and the bootstrap's
   `test_real_data_thai_tipitaka_records` / `test_real_data_bundle_step` and
   the app's `test_thai_tipitaka_real_commentary` (Simsapa task 12.5).

## 2. The bootstrap step

`bootstrap_cli/src/bootstrap/thai_tipitaka.rs` reads the aligned database
(accepted collections only, `meta.schema_version` checked) and writes
`suttas_bundle_thai_tipitaka.sqlite3`: the appdata schema, the bundle's
`suttas` rows only, and no FTS5 table (the app's insert trigger builds the
trigram index on import).

- **Archive:** `suttas_bundle_thai_tipitaka.tar.bz2` holds the database and
  the bundle's two index folders, `index/suttas/th.thai_tipitaka/` (Royal, MCU,
  Mahamakut) and `index/suttas/pli.thai_tipitaka/` (Siam Rath).
  `build_bundle_indexes()` builds them from the bundle database with the app's
  own `build_sutta_index_target()`, so a download needs no Rebuild Search
  Index. Their sizes go into the sidecar's `index_bytes`, and the folders are
  removed from dist after archiving, as a language's are
  (`cleanup_language_index_dir()`). DN and MN with the commentary: archive
  37 MB, database 113 MB, indexes 32.6 MB (`th`) and 6.2 MB (`pli`).

- **Selected by** `th` in a normal run, by `--only-languages th` (which builds
  `suttas_lang_th` too) and by `--only-bundles thai_tipitaka`. The aligned
  database and the CST fragments DB (for the aṭṭhakathā units) are
  `required` preflight sources under it.
- **Records:** `title` and `title_ascii` are the Thai heading, `title_pali`
  comes from the Pāli titles, `nikaya` takes the SuttaCentral form (`mn`), the
  range columns are filled, `content_json` is NULL. `content_plain` stays in
  Thai script, also for Siam Rath. Each record carries its edition's
  attribution in `source_info` / `copyright`.
- **Markup:** each Siam Rath paragraph number (and MCU's `{n}`, which is the
  Siam Rath number) gets an anchor `id="siam-<n>"` in Arabic digits; the
  visible number keeps its Thai digits. MCU's own `[n]` is shown without an
  anchor, and MCU's `{n}` has the class `paranum siam-ref`. Footnotes become per-record endnotes with the standard footnote
  markup.
- **The Mahamakut commentary** comes from the tool as sections
  (`commentary_sections`), each with the mūla suttas it comments on, read
  where the Mahamakut canon of the collection is accepted.
  `build_commentary_records()` merges them, in reading order, into one record
  per CST aṭṭhakathā unit: the unit of a section's first sutta, from the
  `att` rows of `cst_commentaries` (`tipitaka_xml::att_units()`, read from the
  fragments DB so that `--only-bundles` needs no CST import). A book or vagga
  introduction (`สุมังคลวิลาสินี`, `ราชวรรควรรณนา`) is a section of its own
  for the vagga's first sutta, so it opens that unit's record, as CST places
  it; the record's `<h1>` is then the introduction's first line, and its
  `title` the commentary's heading. A section whose suttas span several units
  goes in the first sutta's unit; a sutta with no unit leaves its section out.
  Both are logged. In DN and MN every sutta has its own unit (`mn1.att`), so
  there is one commentary record per sutta. `title_pali` is the mūla's
  `/pli/ms` title, as for the other commentary translations.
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
- **Disk space: the install needs about twice what it keeps.** Each archive is
  downloaded, extracted, deleted, then imported; the extracted database is
  deleted after its import and the index folders are moved. So at the peak
  the extracted database and indexes sit beside the grown appdata.
  `BundleSidecar::peak_bytes()` is `installed_bytes` plus the database, written
  as `peak_bytes` in the `bundle` object, and the mobile large-download
  warning names it. Measured on a copy of the dist appdata (1.2 GB, desktop
  NVMe) by the ignored `backend/tests/test_bundle_import_cost.rs`:

  | Import                                  | Time  | appdata growth | Peak journal | Peak extra disk |
  |-----------------------------------------|-------|----------------|--------------|-----------------|
  | `suttas_lang_th` (35 MB)                | 1.1 s | 38 MB          | 18 MB        | 56 MB           |
  | `suttas_bundle_thai_tipitaka` (108 MB)  | 1.9 s | 106 MB         | 4.7 MB       | 111 MB          |

  The "peak extra disk" is measured in the appdata folder only; the extracted
  database (108 MB) and indexes (37 MB) add to it in the extract folder, for a
  bundle peak of about 255 MB against about 143 MB installed (`languages.json`:
  `peak_bytes` 270.5 MB, `installed_bytes` 157.8 MB, decimal). The one
  transaction's rollback journal stays small, because the rows are appended
  to the file and appended pages are not journaled. (All figures in MiB; the
  windows show decimal MB.)

## 4. Index folders

- A bundle's records belong in their own folders, `index/suttas/th.thai_tipitaka/`
  and `index/suttas/pli.thai_tipitaka/`; `parse_index_folder_name()` accepts
  `<lang>` and `<lang>.<bundle>` and refuses anything else (`..`, `/`).
- **Each record is indexed in exactly one folder** (`index_folder_for_record()`).
  `build_sutta_index(lang)` therefore leaves the bundle's records out of
  `index/suttas/<lang>/`. Indexed there, the `pli/siam` records would stay in
  `pli/` after Thai is removed, and Fulltext search would keep finding them.
- **One step per folder.** `get_sutta_index_targets()` reads the folders from
  the records with `index_folder_for_record()`; Rebuild Search Index and
  `simsapa index build` build `th/` and `th.thai_tipitaka/`, and `pli/` and,
  when `pli/siam` records exist, `pli.thai_tipitaka/`. `has_other_edition` is
  set only in the `pli` folder.
- **The searcher opens every folder** and keys it by folder name; a language
  filter selects every folder of its language (`folder_language()`), and
  each folder's queries are parsed with that index's own analyzers.
- **A folder built with other analyzers is replaced, not opened:** Tantivy
  opens an existing index only with the schema it was created with, so
  `build_sutta_index_target()` empties a `th/` that still names `th_stem` and
  builds it again.
- **The bundle archive carries its folders** (§2), and the import moves them
  into `index/suttas/` after removing an older copy
  (`clear_replaced_sutta_index_dirs()`), so a download is searchable at the
  next start.

## 5. Removal

Removing `th` (or ticking "Remove Thai Tipiṭaka", the same action) runs
`delete_sutta_language_rows()`: every `th` row, and the bundle's rows of other
languages (`pli` / `siam`). `/pli/ms` and `/pli/cst` are never touched. The
index folders `th`, `th.thai_tipitaka` and `pli.thai_tipitaka` go into
`remove_lang_index_dirs.txt` and are removed at the next start.

**The space is returned at the next start.** The deleted rows stay in
`appdata.sqlite3` as free pages, so a removal that deleted rows also writes
`vacuum_appdata.txt`, and `check_vacuum_appdata()` compacts the database
at the next start, just before `init_app_data()`, with no connection open
(`backend/src/appdata_vacuum.rs`). `gui.cpp` runs it on a thread behind
`AppdataVacuumWindow.qml`, "Freeing disk space…"; the CLI prints a line on
stderr.

- **`VACUUM INTO` a copy, then a rename, never a plain `VACUUM`.** The bundled
  SQLite is built with `SQLITE_TEMP_STORE=3` on Android (libsqlite3-sys), so a
  plain `VACUUM` would build its copy of the whole 1.2 GB database in memory.
  `VACUUM INTO appdata.sqlite3.vacuum-tmp` writes the copy to a file beside
  the database; it is synced and renamed over it only when complete.
- **It needs the database size plus 64 MB free on that volume** (`statvfs`).
  With less, or on any failure, the database is left as it was, the marker is
  kept and the next start tries again. An unreadable free-space figure does
  not stop it: a full disk fails the copy, not the database.
- **Cost:** removing Thai with its bundle (3 976 rows) freed 134 MB
  (1192 → 1059 MB), and the compaction took 1.5 s on a desktop NVMe, with the
  copy (1059 MB) as the peak extra disk. It is bracketed by `STARTUP-TRACE` lines; **the time on a
  phone is not measured yet.**
- **Not at the end of the removal job.** The app's connection pool has the
  database open there: on Linux and Android this session would go on writing
  to the replaced file (a settings save on quit would be lost), and on Windows
  the rename fails.

## 6. Reading

- **Commentary ranking:** `related_text_lookup()` ranks a candidate of the same
  language and the same bundle (`same_bundle_family()`) right after the
  record's own source, then a bundle source of another language
  (`same_bundle()`), and `pli/siam` is out of the "any Pāli" step. So the
  **a** button opens `mn1.att/th/mbu` from `mn1/th/royal`, `mcu`, `mbu` and
  from `mn1/pli/siam`, and from `mn1.att/th/mbu` the **m** button opens a
  Thai sutta before the Siam Rath Pāli.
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
  Sarabun shapes the Pāli marks on every consonant (HarfBuzz, `hb-shape`):
  `ํ` over ป ฝ ฟ takes the left-shifted `uni0E4D.narrow` and ฬ its short form,
  `ฺ` under ฎ ฏ takes `uni0E3A.small` with the short consonant, and ญ ฐ drop
  their lower part, and a `/pli/siam` page renders them correctly in the app.
- **Styling:** in `.suttacentral.thai-tipitaka` the paragraph numbers are
  bold, MCU's Siam Rath number (`.paranum.siam-ref`) is normal weight and
  lighter, and the closing line (`p.end-line`, "จบ … สูตร ที่ n") is centred.
- **Repeat Pāli:** `arrange_repeat_pali()` takes a `siam` record as the Pāli
  column like any Pāli record, so a Thai text without segments repeats the
  Siam Rath Pāli it opened beside. It is not excluded there.

### 6.1 DPD lookups from Thai-script Pāli

The DPD has only Roman headwords, so a word from a Siam Rath record is
romanized before it is looked up. Whether to romanize depends on **where the
text came from**, and only the page knows that: the receiving QML
(`lookup_from_outside()`) gets the text alone. The rule:

- **The page sends the uid of the record the text is in; the backend
  romanizes.** `source_uid_of_node()` (`src-ts/pali_word.ts`) reads the
  column's `data-uid` in the multi-column views (segmented cells and block
  columns alike), else the page's `SUTTA_UID`. The GUI routes romanize when
  `is_thai_script_pali_uid()` holds, with `selection_text_for_lookup()`
  (`backend/src/thai_pali_lookup.rs`). The page never romanizes: there is one
  romanizer, `thai_pali_to_roman()`.
- **A Thai translation (`/th/…`) is never romanized**, nor a text with no
  known record (Dictionary pages send no uid).
- **Romanization comes before `normalize_dpd_query_text()`**: the text reaches
  WordSummary, the Gloss tab and the Dictionary tab already in Roman script.
  `thai_pali_query_to_roman()` also turns the Thai punctuation that
  `thai_pali_to_roman()` keeps into Roman (`ฯ` → `.`, so `ปฯ` is `pa.`).
- **The niggahīta is `ṁ`**, the app-wide form (`consistent_niggahita()`): the
  DPD headwords, the stored Roman texts and the indexes use it.
  `thai_pali_to_roman()` writes it directly for `ํ`, `ึ` (`iṁ`) and `ำ`
  (`aṁ`), so `ปจฺจสฺโสสุํ` is looked up and shown as `paccassosuṁ`. It cannot
  call `consistent_niggahita()`, because the tool includes `thai_pali.rs` by
  `#[path]` and the file stays std-only (§1). The reference converters it was
  cross-checked with (Aksharamukha, `vidyut-lipi`) write the IAST `ṃ`; the
  tool's `normalize_title()` folds `ṃ` and `ṁ` to `m` before every title
  comparison, so the alignment does not depend on the form.

The paths a reader selection takes, and what each does:

| Path | Page → route | Romanized |
|---|---|---|
| Double-click (desktop), tap and long-press selection (mobile) | `summary_selection()` (`assets/js/suttas.js`) → `GET /summary_query/<window_id>/<text>?uid=<uid>` → `set_summary_query()` → WordSummary | yes |
| Menu "Lookup Selection" | `runAction()` → `POST /sutta_menu_action` `{action, text, uid}` → `set_summary_query()` | yes |
| Menu "Gloss Selection" and the Gloss button (the gloss, Word in Sentence included) | the same, action `gloss-selection` → `gloss_selected_text()` | yes |
| Gloss tab word → WordSummary (`requestWordSummary`) | already Roman, from the gloss | — |
| Copy, Translate, Analyse, Summarize | `sutta_menu_action`, other actions | no: the text as selected |

On mobile, a menu action after the selection was cleared uses the cached
text and the uid cached with it (`last_mobile_selection_uid`).

**Thai typed in the Dictionary search area.** Any Thai-script query is read as
Thai-script Pāli for the **DPD stream only**: `SearchQueryTask::dpd_query_text`
and the result page's break-down selector both take
`normalize_dpd_search_query_split()`, so their grouped lookups stay one memo
entry. The bold-definition and Fulltext streams, and the other search modes,
search the query as typed, because a user may have imported a Thai dictionary.
There is no fallback between the two. A Thai word that happens to romanize to
a DPD headword shows that headword in the DPD stream; that is accepted.

Tests: `backend/tests/test_thai_pali_lookups.rs` (`ปุถุชฺชโน` from
`mn1/pli/siam` finds `puthujjana`; `/th/` is unchanged; the Dictionary DPD
stream romanizes while Contains keeps the Thai), the `thai_pali_lookup` unit tests,
and `source_uid_of_node` in `src-ts/pali_word.test.ts`.

### 6.2 The romanizer

There is one romanizer, `thai_pali_to_roman()` in `backend/src/thai_pali.rs`.
The alignment tool includes the same file (§1), the lookups use it (§6.1) and
the reader's *Romanize* option uses it (§6.3). It converts Siam Rath
orthography character by character; it does not use a dictionary and does
not correct the text.

**The rules**, with the output of each:

| Rule | Thai | Roman |
|---|---|---|
| A consonant carries an inherent `a` | `ภควา` | `bhagavā` |
| `ฺ` (phinthu) is the virama: the consonant has no vowel | `ภิกฺขุ` | `bhikkhu` |
| Conjuncts are consonants joined by `ฺ` | `พฺรหฺมุโน`, `สฺวากฺขาโต` | `brahmuno`, `svākkhāto` |
| `า ิ ี ุ ู` follow their consonant | `อุทาน` | `udāna` |
| `ํ` (nikkhahit) is `ṁ` | `เอวํ`, `ภิกฺขุํ`, `สํยุตฺต` | `evaṁ`, `bhikkhuṁ`, `saṁyutta` |
| `ึ` is `iṁ`, `ำ` is `aṁ` | `กึ`, `ตำ` | `kiṁ`, `taṁ` |
| `เ โ ไ` are written before the onset, a conjunct included, and read after it | `เมตฺตา`, `เทฺว`, `ไตฺร`, `โอโลเกติ` | `mettā`, `dve`, `trai`, `oloketi` |
| `อ` carries an initial vowel, at a word start or inside a compound | `อิติ`, `สอุทฺเทสํ` | `iti`, `sauddesaṁ` |
| Thai digits become Arabic | `[๑๐]` | `[10]` |
| `ะ ั ็` and the tone marks `่ ้ ๊ ๋ ์` are silent | `เจวั` | `ceva` |
| Any other character is kept as it is: spaces, punctuation, Roman letters, unmapped Thai letters | `abc, ภควา.` | `abc, bhagavā.` |

The consonants map as in the Pāli alphabet (`ก ข ค ฆ ง` = `k kh g gh ṅ`, …,
`ฬ` = `ḷ`). `ฎ` is deliberately not mapped: it never occurs as a consonant in
`pali_siam`, only as a stray character (below).

**The niggahīta is `ṁ`**, the app-wide form (§6.1). IAST converters, and
tipitaka-md, write `ṃ`.

**Thai punctuation** is left to the two callers, which treat it differently:

- for a lookup, `thai_pali_query_to_roman()` turns `ฯ` `๚` `๛` into `.`,
  `ๆ` `๏` into a space, and trims (`ปฯ` → `pa.`);
- for reading, `thai_pali_text_to_roman()` does the same but also drops the
  space the Siam Rath text puts before `ฯ` (`อาราเม ฯ` → `ārāme.`), and does
  not trim. The peyyāla `ฯเปฯ` becomes `.pe.`.

#### Differences from tipitaka-md

tipitaka-md's `siam-rath` repository is an independent IAST conversion of the
same `pali_siam` dump, made with Aksharamukha. Compared word by word over MN
(volumes 12–14), the outputs differ only in these cases (volume and page of
the Siam Rath edition):

| Case | Thai | Simsapa | tipitaka-md | Which is right |
|---|---|---|---|---|
| `อ` inside a compound | `สอุทฺเทสํ` (12, 39) | `sauddesaṁ` | `sa ddesaṁ` | Simsapa: Aksharamukha drops the vowel |
| | `สอุปาทานญฺเญว` (12, 290) | `saupādānaññeva` | `sa pādānaññeva` | Simsapa |
| | `ทีฆอิติ` (13, 70) | `dīghaiti` | `dīgha ti` | Simsapa |
| | `ทกฺขกมฺมารปุตฺตอุกฺกามุเข` (14, 221) | `dakkhakammāraputtaukkāmukhe` | `dakkhakammāraputta kkāmukhe` | Simsapa |
| Niggahīta | `สุตํ` | `sutaṁ` | `sutaṃ` | a choice of form, both correct |
| `ฯ` in reading | `อาราเม ฯ` | `ārāme.` | `ārāme .` | a choice of layout |
| Line starts | | as in the source | capitalized (`Subhagavane`) | tipitaka-md capitalizes every printed line |
| A stray consonant (below) | `นามรูปํฎ` (12, 135), `โลกํฟ` (13, 20) | `nāmarūpaṁฎ`, `lokaṁฟ` | `nāmarūpaṃṭa`, `lokaṃfa` | neither: a source error |
| `อฺ` (below) | `อฺหํ` (14, 155) | `haṁ` | `ahaṃ` | neither: a source error |
| A Latin letter in a Thai word (below) | `จi` (12, 249), `สงฺกิเลสายu` (13, 111) | `cai`, `saṅkilesāyau` | `ci`, `saṅkilesāyu` | neither: a source error |

A second vowel sign on the onset of `เ` (below) was a difference until the
romanizer wrote it out as tipitaka-md does; the two now agree on it.

#### Known source errors it does not resolve

The source has errors that the romanizer passes through, by the rule that
source defects are reported, never repaired (§1). They show in the romanized
text, and some make a lookup fail. Examples are by volume and page, across
the whole `pali_siam` dump:

- **A stray Thai letter at a word end**, a typing error at a line end. The
  letter is not a Pāli consonant, so it is kept in Thai script:
  `อจฺจยํฟ` (2, 200) → `accayaṁฟ`, `ตสฺสด` (1, 350) → `tassaด`,
  `ภควนฺตํซ` (15, 280) → `bhagavantaṁซ`, `ภิกฺขุฅ` (18, 325) → `bhikkhuฅ`,
  `ปฏิกริสฺสามิฎ` (4, 324) → `paṭikarissāmiฎ`, likewise `บ ฝ ศ ษ ฮ ฤ แ ใ ื`.
  `ฤ` also occurs inside a word: `มฤทงฺโคติ` (4, 29) → `maฤdaṅgoti`.
- **A stray `ไ` at a word end** is read as the vowel `ai`, because `ไ` is a
  Pāli vowel: `กลฺยาณภตฺติโกไ` (1, 372) → `kalyāṇabhattikoai`.
- **A stray `ำ`** is read as `aṁ`: `โขำ` (23, 277) → `khoaṁ`, and after a
  vowel it replaces it: `โพชฺฌงฺคาำ` (31, 474) → `bojjhaṅgaṁ`.
- **A stray Thai mark** — a tone mark, `์`, `็`, `ั`, `ะ` — is silent, so the
  word comes out right: `ลาภิมฺหีติ้` (1, 178) → `lābhimhīti`,
  `นิกฺกฑฺฒติ์` (2, 254) → `nikkaḍḍhati`, `อญฺญตโระ` (25, 110) → `aññataro`.
- **A stray `๎` `ๆ` `๏` `๚` `๛`** at a word end. In reading `ๆ` `๏` become a
  space and `๚` `๛` a full stop; `๎` is kept: `กุสลํ๎` (9, 290) →
  `kusalaṁ๎`.
- **A Latin letter inside or after a Thai word** is kept, and a consonant
  before it keeps its inherent `a`: `จi` (12, 249) → `cai`,
  `กุกฺกุจฺจํq` (1, 110) → `kukkuccaṁq`, `ภิกฺขูh` (2, 163) → `bhikkhūh`.
- **A second vowel sign on the onset of `เ`** is written out after the `e`, so
  that the error shows instead of a letter vanishing: `มารสฺเสุํ` (14, 74) →
  `mārasseuṁ`, `ปุพฺเพึ` (12, 329) → `pubbeiṁ`, `ปตฺเถุํ` (12, 419) →
  `pattheuṁ`, `รชนีเยเหิ` (13, 274) → `rajanīyehei`.
- **`อ` with a phinthu**, a vowel carrier with no vowel, comes out as nothing:
  `อฺหํ` (14, 155) → `haṁ` (for `ahaṁ`), `อฺปริ` (27, 271) → `pari`,
  `อฺลฺลปนํ` (30, 318) → `llapanaṁ`.
- **Thai prose in the Pāli text**: the editors' note `นี้ไม่มีข้อมูล` ("there
  is no data here", 20, 126 and 22, 310) is romanized as if it were Pāli:
  `nīmaimīkhaamūla`.

A fix for any of these belongs in the source or in a reviewed correction
list, not in the romanizer.

Tests: the `thai_pali` unit tests (the rules, the `อ` carrier, the vowel sign
after `เ`, the stray marks) and the `thai_pali_lookup` unit tests (the
punctuation, `thai_pali_html_to_roman()`).

### 6.3 Romanized reading

A reader can show the Siam Rath Pāli in Roman letters. **The stored record
stays in Thai script; the renderer romanizes it** each time it is shown, so
there is no second copy, no re-bootstrap and no index change.

- **The setting.** The display settings panel's Pāli card has *Romanize*
  (`Off` / `On`, default off), the persisted
  `SuttaDisplayDefaults.romanize_thai_pali`. It follows the panel's scope
  (*Save as default* / *This view only*). It is always enabled: it is a stored
  default.
- **The menu action.** The hamburger menu's Tab group has *Romanize
  Thai-script Pāli*, a **one-off action**: it re-renders this page view
  romanized (`ssp-romanize-once`, `romanize_once()` in `display_settings.ts`)
  and does not change the *Romanize* setting or its panel control, and saves
  nothing. The view stays romanized through layout and column changes until
  the reader leaves the page; choosing *Romanize* `Off` or `On` in the panel,
  or Reset all, takes over from it. The item is **disabled and grayed out
  unless the page shows a `/pli/siam` text that is not romanized yet**: the
  opened text in Solo, else the columns (`page_shows_thai_script_pali()`), so
  it is enabled on a Royal page with the Siam Rath column beside it.
- **Rendering.** `render_sutta_standard_body()` romanizes a record when
  `SuttaDisplayOptions.romanize_thai_pali` is set and
  `is_thai_script_pali_uid()` holds, in every layout (Solo, a block column,
  a single column). Other records, a Thai translation included, are never
  changed. `thai_pali_html_to_roman()` romanizes the text between tags with
  `thai_pali_text_to_roman()` (§6.2) and copies the markup as it is, so the
  `siam-<n>` anchors, footnote links and classes keep working.
- **Font.** The romanized body is wrapped in `div.thai-pali-romanized`, and the
  Sarabun rule is `:not(.thai-pali-romanized) > .suttacentral.thai-tipitaka`
  (`suttas.sass`), so a romanized record takes the Pāli fonts. Keep the
  wrapper the direct parent of the record's own `div.suttacentral`.
- **Re-render.** The content-block fetch sends `romanize_thai_pali`, the
  effective value (the setting, or the one-off action); the server's
  `SUTTA_DISPLAY` carries it, and the column bar re-sends it.
- **The romanizing message.** "Converting Thai script Pāli to Roman
  script..." (`ROMANIZING_MESSAGE`, written in both `html_content.rs` and
  `content_reload.ts`: keep them equal) shows **until the romanized text has
  been laid out and painted**. The conversion itself takes a few milliseconds
  even for DN 16; the wait the reader sees is the webview laying out a long
  text, so the message must outlast it, not just the response:
  - *Opening a page* with *Romanize* on: the sutta view first loads a
    placeholder page with the message (`loadHtml()` of
    `SuttaBridge.get_romanizing_html()`), and opens the real URL once the
    placeholder has loaded, after 50 ms for it to paint, or after 1.5 s if its
    load event never comes (`pending_url` in `SuttaHtmlView_Desktop.qml` and
    `_Mobile.qml`). The placeholder's box is `#sspProgressPlaceholder`, not
    `#sspProgressNotice`: every page loads the script bundle, and
    `init_progress_notice()` would hide a `#sspProgressNotice` there right
    after its first paint, leaving a blank page. Whether to do so is decided by
    `SuttaBridge.sutta_page_will_romanize()`, from the settings alone: a
    `/pli/siam` page, or outside Solo a bundle translation, which opens beside
    its Siam Rath Pāli. The placeholder is a non-http load, which the views
    already leave out of `page_loaded`. The romanized page itself is rendered
    with the same message box shown, first in the content
    (`romanizing_notice_html()`, added in `render_sutta_content()`), so the
    message stays while the old page gives way and the new one is parsed;
    `init_progress_notice()` hides it after the window `load` event and two
    animation frames, the frame that painted the page.
  - *Re-rendering an open page*: `fetch_content_block()` shows the box
    before the fetch when the render romanizes a `/pli/siam` text that is not
    on screen romanized yet (`starts_romanizing()`): the panel's *Romanize*,
    the menu action, or with *Romanize* on a Siam Rath column added by the
    column bar or brought in by a layout change from Solo. It hides it two
    animation frames after the swap, or after a failed fetch.
  - Any other load in the view (another sutta, a word, a book chapter)
    cancels a pending URL.
- **Threads.** No romanizing or page rendering runs on the Qt UI thread: the
  sutta pages and the content block are rendered by the localhost API
  server's worker threads, and the webview fetches them asynchronously. The
  QML thread only reads the settings (`sutta_page_will_romanize()`) and
  renders the small placeholder page. Keep it so: do not move the sutta
  render into a bridge call made from QML.
- **The search result's find query.** A result opened from a Thai-script
  search sets the find bar to the Thai query, which matches nothing on a
  romanized page. `SuttaBridge.find_query_for_sutta()`
  (`find_query_for_sutta_page()`) romanizes it when the opened record is a
  `/pli/siam` text and *Romanize* is on; beside a Thai translation the query
  stays Thai, as it may be meant for the translation. A query the reader
  types in the find bar is searched as typed.
- **The `simsapa` CLI** renders a record as stored: `simsapa sutta` pins
  `romanize_thai_pali` to `false`, so the GUI setting never changes its
  output.
- **Lookups** need nothing extra: a selection from a romanized `/pli/siam`
  page is already Roman, and `thai_pali_to_roman()` passes Roman letters
  through, so §6.1 holds as it is. The search-result quote that a page opens
  at is romanized too, so the highlight finds it.

Tests: `backend/tests/test_thai_pali_romanize_display.rs` (Solo, a column
beside `th/royal`, a Roman Pāli text unchanged) and the *Romanize Thai-script
Pāli* block in `src-ts/display_settings.test.ts` (the one-off action leaves the
setting alone).

## 7. Search

- **A `siam` record is never a Pāli edition twin.** `pali_edition_twins` and
  `has_other_edition` cover `ms` and `cst` only. The twin filter hides every
  twin of the hidden edition whether or not the query found its partner; that
  is safe for MS and CST (the same Roman text), but no query matches both
  scripts, so a Siam Rath twin would make Thai-script queries return nothing.
  Siam Rath has its own include option instead: "Siam Rath Mūla in Search"
  (setting `include_siam_mula_in_search_results`, filter field
  `include_siam_mula`, default on), shown only when `has_siam_records()`. It
  applies in Fulltext, Contains and Title search: in SQL by the uid suffix
  (`NOT (uid LIKE '%/pli/siam')`, not by `source_uid`, see `hide_twins_sql()`),
  in Tantivy by `source_uid` `siam`. The "Text in both editions" dropdown and
  `pali_edition` stay about MS and CST only. The localhost API and the CLI
  include `siam` always and have no parameter for it.
- The commentary search options, "Commentaries in Search" and "Commentaries in
  Translations", go by the uid's text kind (`.att` / `.tik`), whatever the
  source, so they cover the Thai commentary (`…att/th/mbu`) and the other
  non-CST commentaries too. Their settings keys, bridge functions and the
  `include_cst_commentary` filter field keep the CST name, so saved settings
  carry over.
- The language filter's `pli` covers the `pli/siam` records, `th` the Thai
  translations.
- **A Roman-script query never matches Siam Rath in Fulltext.** Thai users
  search in Thai script, and a Roman query that found the Thai-script copies
  would show the same sutta twice. `pli_thai2_stem` drops every token that
  holds a Latin letter (§8.6). A query of Roman words only then has no term for
  `content` and matches nothing in `pli.thai_tipitaka`; in a mixed query
  (`ภิกฺขเว dhamma`) the Roman words drop out. Digits stay, so `4` finds `๔`.
  Contains search compares letters, so a Roman query never matches Thai script
  there either.

## 8. Thai word segmentation

Thai is written without spaces between words, so a Thai index needs a word
segmenter. With `SimpleTokenizer` and `RemoveLongFilter(50)` (the legacy
`th_stem`), a phrase becomes one long token, and the filter, which counts
bytes (3 per Thai character), drops it. Fulltext search then finds almost
nothing.

### 8.1 How the candidates were measured

Each candidate indexed every `th` record of one source (Royal, MCU, Mahamakut,
SuttaCentral `siam_rath`) with segmenter → word-like segments →
`RemoveLongFilter(150)` → `LowerCaser`. The query list below was run as phrase
queries, and the results were compared with substring containment, which is
what Contains search (FTS5 trigram) returns. Each occurrence of a query in the
text was sorted into one of four classes:

- **aligned, same tokens**: the occurrence is whole tokens, and they are the
  query's tokens. It is found.
- **aligned, different tokens**: the boundaries match, but the text inside is
  split differently in context than in the query alone. The hit is silently
  missed. A segmenter must have none of these.
- **inside a longer token**: the query is part of a longer word (`ตา` in
  `ตถาคต`). A word index does not find it, and usually should not. Contains
  search finds it.
- **crossing a boundary**: a token boundary falls inside the occurrence. This
  is a wrong split, and the hit is missed.

Query list (Royal hits by Contains in brackets):

- Common terms: ภิกษุ (174), พระผู้มีพระภาค (184), ธรรม (182), นิพพาน (70),
  ทุกข์ (142), สมาธิ (88), ปัญญา (130), ศีล (72), ตถาคต (91), พราหมณ์ (113),
  เทวดา (92), อุเบกขา (81), เมตตา (34).
- Doctrinal compounds and Pāli loanwords: ปฏิจจสมุปบาท (5), อริยสัจ (8),
  สติปัฏฐาน (20), อานาปานสติ (2), อวิชชา (51), ตัณหา (48), วิญญาณ (73),
  เวทนา (72), สังขาร (53), นิวรณ์ (33), จตุตถฌาน (61), ปฐมฌาน (63), อนัตตา (5),
  อนาคามี (8), สกทาคามี (12), โสดาบัน (15), พระอรหันต์ (60), สัมมาสัมพุทธะ (3).
- Names and places: สารีบุตร (27), อานนท์ (38), โมคคัลลานะ (12),
  พระนครสาวัตถี (83), เชตวัน (75), อนาถบิณฑิก (67), ราชคฤห์ (36), เวสาลี (12),
  ปเสนทิโกศล (14), นิครนถ์นาฏบุตร (10), อุกกัฏฐา (2).
- Short words, and words that sit inside other words: ตา, มา, ใจ, รูป, กาม,
  มาร, สัญญา, ความสุข, ไม่เที่ยง, ข้าพเจ้าได้สดับมาอย่างนี้.

### 8.2 Results

Royal, 186 records, 11.4 MB of `content_plain`. Occurrences summed over the
52 queries:

| Segmenter | Aligned, same | Aligned, different | Inside | Crossing | Docs found / Contains |
|---|---|---|---|---|---|
| legacy `SimpleTokenizer` + limit 50 | 1 426 | 0 | 40 690 | 23 922 | 751 / 3 700 |
| `icu_segmenter` 2.4.0, dictionary | 44 777 | 0 | 19 168 | 2 093 | 3 310 / 3 700 |
| `icu_segmenter` 2.4.0, LSTM | 29 882 | **2 042** | 31 084 | 3 030 | 2 673 / 3 700 |
| `charabia` 0.10.0, Thai | 39 795 | 0 | 24 856 | 1 387 | 3 291 / 3 700 |
| `nlpo3` 1.4.0, newmm | 40 266 | 0 | 25 335 | **437** | 3 303 / 3 700 |

MCU, Mahamakut and SuttaCentral `siam_rath` give the same ranking (`nlpo3`
crossings: 467, 409 and 516; ICU dictionary: 2 056, 2 126 and 2 854).

- **The LSTM is context-dependent:** the same word splits one way inside a
  sentence and another way alone, so queries miss hits they should find
  (`เมตตา`: 0 of 34 documents, `พระนครสาวัตถี` 3 of 83).
- **The ICU dictionary splits Pāli names into fragments that do not match in
  context:** `อนาถบิณฑิก` is found in 0 of 67 documents. Its finer splits
  (`พระ·ผู้·มี·พระ·ภาค`) also make the snippet highlight end at the wrong place.
- **`charabia` uses the same PyThaiNLP word list as `nlpo3`** with a greedy
  longest match, and an unknown character becomes a token of its own
  (`ปฏิ·จ·จ·สม·ุ·ป·บาท`). It has three times as many crossings as `nlpo3`.
- **`nlpo3` (newmm)** has the fewest wrong splits, no context mismatches, and
  every snippet highlight equal to the query. Its dictionary is PyThaiNLP's
  `words_th.txt` (62 055 words, 1.5 MB), which the app has to ship.
- Index size and build time are about the same for all of them (4.3–4.5 MB,
  0.2–0.3 s; the LSTM takes 2.5–6 s).
- **What no word index finds:** a word inside a longer dictionary word, such
  as `ธรรม` in 422 of the 1 981 SuttaCentral `siam_rath` documents that
  contain it. Contains search covers that case.
- newmm keeps dictionary compounds whole (`มีสติ`, `ปรินิพพาน`), so a word
  index of newmm words alone does not find a word inside them. The `content`
  analyzer of `th_seg2` splits them (§8.5); the results are in §8.8.

Size of the segmenter in a stripped, LTO `aarch64-linux-android` `.so` (raw /
gzip -9), against an empty library of 0.27 / 0.14 MB and a library linking
`regex`, `rayon` and `lazy_static`, which the app already has, of 1.72 /
0.68 MB:

| Segmenter | Raw MB | gzip MB |
|---|---|---|
| ICU dictionary (`compiled_data`; the data also holds the CJK dictionaries) | 3.37 | 2.36 |
| ICU LSTM (`compiled_data`, `lstm`) | 0.65 | 0.46 |
| `charabia`, `thai` feature only (word list as an FST) | 1.68 | 0.72 |
| `nlpo3`, no dictionary | 2.41 | 0.88 |
| `nlpo3` with `words_th.txt` embedded | 3.93 | 1.18 |

### 8.3 The analyzers

`analyzer_set_for_target(language, folder)` (`backend/src/search/tokenizer.rs`)
gives the sutta schema its analyzers, and `analyzer_set_for_dict_or_library()`
gives the dictionary and library schemas theirs:

| Index | `content` / `content_exact` | `title` |
|---|---|---|
| suttas `th`, `th.thai_tipitaka` | `th_seg2_stem` / `th_seg2_normalize` | `th_seg2_fold` |
| suttas `pli.thai_tipitaka` | `pli_thai2_stem` / `pli_thai2_normalize` | `simple_fold` |
| dictionaries and library books, `th` | `th_seg2_stem` / `th_seg2_normalize` | `simple_fold` (all other text fields) |
| any other `<lang>` | `<lang>_stem` / `<lang>_normalize` | `simple_fold` |

Fulltext search requires `content` and boosts `content_exact` ×2, so a match
of the whole word as written ranks above a match of a compound part or of
another spelling.

- `th_seg2_stem` (`ThaiSeg2ContentTokenizer`): the fold with phinthu removed
  (§8.4), `nlpo3` newmm (`thai_segmenter.rs`) with PyThaiNLP's `words_th.txt`
  and the app's `simsapa_words_th.txt` (`backend/src/search/thai_words/`),
  the segments that hold a letter or digit (not `ฯ`, `ๆ`), each word split
  into its compound parts (§8.5), `RemoveLongFilter(150)` (after the split),
  `LowerCaser`. No stemmer.
- `th_seg2_normalize` (`ThaiSeg2ExactTokenizer`): the fold with phinthu kept,
  newmm words, no splitting; a whitespace chunk of Thai-script Pāli is one
  token (§8.7). `RemoveLongFilter(150)`, `LowerCaser`.
- `th_seg2_fold`: the `th_seg2_stem` tokens with `AsciiFoldingFilter` and no
  length limit.
- `pli_thai2_stem` / `pli_thai2_normalize` (Siam Rath): §8.6.
- The newmm dictionary is built on first use, not when an index opens; the
  word set for splitting is built from the same lists (no second trie).
- Every token's offsets point into the original text, through the fold's
  offset map, so snippets and highlights are right after a fold that changes
  the length (`ํา` → `ำ`, `๑๒` → `12`).
- **The debug report** (Query syntax debug, `debug_query()`) shows, for a
  folder with these analyzers, the query after each field's fold ("Folded
  text") and the tokens of `content` and `content_exact`, so a match on a
  compound part can be seen (`มีสติ`: content `มี, สติ`, content_exact
  `มีสติ`).

Rules:

- **Never change the analyzer behind a name.** A query is tokenized with what
  the app registers under the names in the index's schema, so a changed word
  list, split list, fold table or `nlpo3` version under the same name makes the
  app tokenize some words differently from the index, and hits are silently
  missed. A change gets new names (`th_seg3_*`, `pli_thai3_*`) with its own
  copy of the lists. `test_thai_word_lists_are_pinned` and
  `test_thai_pua_fold_table_is_pinned` fail when a list or the table changes.
- **Every name stays registered on every index**: `th_seg1_*` and
  `pli_thai1_*` (local indexes built before v2), and the legacy `th_stem` /
  `th_normalize` (the 1.3 release's `th` indexes, and older dictionary and
  library indexes).
- **A full build over a folder built with another schema empties it first**
  (`open_or_replace_index()`), and the startup reconciliation rebuilds a
  dictionary folder whose schema differs; see
  [fulltext-index-storage-and-file-locking.md](./fulltext-index-storage-and-file-locking.md).
- **Every place that needs an analyzer name reads it from the index's schema**
  (`field_tokenizer_name()`): the snippet ranges, Show All Snippets and the
  debug report. A name built from the language would not exist for a
  versioned set.
- The word lists add 1.6 MB to the binary; they are compiled into `backend`,
  not put in `assets/`, which the GUI embeds whole.

### 8.4 The character fold

`thai_fold()` (`backend/src/search/thai_fold.rs`) runs before segmentation,
on the text and on the query alike (the same analyzer does both). It never
changes the stored text, the displayed text or `content_plain`. In order:

| Fold | Example | Analyzers |
|---|---|---|
| a Thai private-use glyph (U+F700–U+F71A, `THAI_PUA_FOLDS` in `backend/src/thai_pua.rs`) → the character it draws | `ป\u{F700}ม` → `ปฐม` | all v2 |
| `ํา` (U+0E4D U+0E32) → `ำ` | `กําหนด` → `กำหนด` | `th_seg2_*` (Thai-script Pāli never has the pair) |
| Thai digits → ASCII digits | `อริยสัจ ๔` → `อริยสัจ 4` | all v2 |
| a tone mark (U+0E48–U+0E4B) before an upper vowel (U+0E31, U+0E34–U+0E37, U+0E47) or a lower vowel (U+0E38, U+0E39) → vowel first | | all v2 |
| a combining mark written twice in a row → once | `ิิ` → `ิ` | all v2 |
| phinthu (U+0E3A) removed | `ปฏิจฺจ` → `ปฏิจจ` | `th_seg2_stem`, `th_seg2_fold`, `pli_thai2_stem` |

**`content_plain` and every query are folded for `ำ` before the analyzers
see them.** `fold_thai_sara_am()` (in `normalize_plain_text()`,
`backend/src/helpers.rs`) writes `ํา` as `ำ`, and `ํ` + tone mark + `า` as
tone mark + `ำ` (`นํ้า` → `น้ำ`, `ตํ่า` → `ต่ำ`: the order of a typist who
enters `ำ` as two keys). Both spellings draw the same letters, so this is an
encoding normalization of the search text; `content_html` and `content_json`
keep the source's spelling. Because it runs on the text and on the Contains
and Fulltext queries alike, Contains search finds `กําหนด` from `กำหนด` too,
and the analyzers need no new names for it. A change to it changes
`content_plain` and ships with a re-bootstrap. The analyzer's own `ํา` fold
stays for text that does not go through `normalize_plain_text()`, such as titles. Sources:
SuttaCentral's Jayasāro (207, 12 of them with a tone mark between), Dhīranandī
(14) and Mahamakut (30).

`FoldedText` keeps, for each byte of the folded text, its offset in the
original. A fold step whose characters do not occur in the text passes it
through without rebuilding it. `thai_pua.rs` is
std-only and shared with `thai-tipitaka-parser` by `#[path]`, which maps the
same glyphs in the source (§1). The analyzer fold stays: it covers imported
books and dictionaries.

### 8.5 Compound parts

newmm keeps dictionary compounds whole, so `สติ` would not find `มีสติ` or
`สัมมาสติ`. `th_seg2_stem` splits each newmm word with the rule `min3-rec`
(`th_seg2_split_rule()`, `split_compound_recursive()`):

- A word is split into the **fewest dictionary words of at least 3 chars**
  (code points, marks included), ties broken by the longest first part; a
  word not fully covered by them stays whole (`ตาม`, `เมตตา`, `อนัตตา`).
- **Each part is split again** the same way, until no part splits. Without
  this the split is context-dependent: a word typed alone is split, but the
  same word as a part of a compound is not split again (`ธรรม` alone →
  `ธร·รม`, inside `ธรรมวินัย` → `ธรรม·วินัย`), and the query misses the
  compound. The split depends only on the word, never on its neighbours.
- **Never a part** (`th_seg2_never_part.txt`): `ประ`, `เกีย`, `อันต`, `เณร`,
  bound prefixes and syllables (`ประการ` stays whole, so `การ` does not find
  it; `รติ` does not find `เกียรติ`).
- **Allowed short parts** (`th_seg2_short_parts.txt`): `มี`, `ผล`, `บท`, `ภพ`
  (`มีสติ` → `มี·สติ`, `อรหัตผล`, `สิกขาบท`, `กามภพ`). A short word is listed
  only when allowing it splits no unrelated word: the fewest-parts tiling
  re-tiles other words too (`มา` would give `อุป·มา`, `ทำ` `ทำ·ลาย`, `ตา`
  `อัต·ตา`).
- The parts replace the word as consecutive positions (nothing is stacked),
  so phrase queries work unchanged, and a query word that is a compound splits
  the same way: `มีสติ` finds `มีสติ` and `มี สติ`.
- `content_exact` keeps newmm's whole words, so with its ×2 boost a document
  where the word stands alone ranks above one where it is only a part.

Not taken: the fewest dictionary words of any length splits about 10 500
distinct words, mostly simple words cut into the syllable entries of
`words_th.txt` (`เหตุ` → `เห·ตุ`, `อานนท์` → `อา·นนท์`), so short queries
find unrelated words; a 4-char minimum leaves `สติ`, `นิพพาน`, `ฌาน`, `กาม`
unfound inside their compounds.

### 8.6 Siam Rath Pāli: `pli_thai2_*`

Siam Rath is space separated, so it needs no segmenter, but it needs a stemmer
and phinthu-insensitivity: users often leave the phinthu out when they type
Pāli in Thai script. `pli_thai2_stem` (`PaliThai2ContentTokenizer`,
`pali_thai_term()` in `backend/src/search/siam_rath_terms.rs`) turns each run
of letters, digits, Thai marks and private-use glyphs (whitespace and
punctuation such as `(` split) into one term:

1. A run that holds a Latin letter, checked before romanization, is dropped
   (§7: a Roman query never matches Siam Rath); a run of Thai punctuation
   only (`ฯ`) too. A dropped run leaves a hole in the positions, in the text
   and the query alike.
2. The fold (§8.4), phinthu removed, no `ํา` fold.
3. `thai_pali_to_roman()`, lowercase, `NiggahitaNormalizer`.
4. `skeleton_fold_diacritics()`: undoes the inherent `a` that a missing
   phinthu leaves inside a cluster, as far as the letters show it. A short
   `a` between a consonant and the same consonant (or its aspirate) is
   dropped, and between a nasal and a stop of its own class; `ṁ` before a
   stop becomes that class's nasal (`saṁkhāra` = `saṅkhāra`). Without it the
   stemmer reads `-ssa` as `-sasa`. It runs before ASCII folding, so a
   written `ā` is never dropped and `n ñ ṇ ṅ` stay apart.
5. ASCII folding and the Pāli Snowball stemmer, as in `pli_stem`.

`ปฏิจฺจสมุปฺปาท` and `ปฏิจจสมุปปาท` then find `ปฏิจฺจสมุปฺปาโท` and
`ปฏิจฺจสมุปฺปาทํ`. The price: a word whose spelling without phinthu is another
word is joined with it (`อุปปชฺชติ` "is reborn" / `อุปฺปชฺชติ` "arises",
`เทวา` / `เทฺว`); phinthu-insensitivity is the requirement, so this is
accepted. Pāli compounds are not split (`ปฐมชฺฌาน` does not find
`ปฐมชฺฌานสมาปตฺติยา`), as in Roman Pāli. Thai spelling of a Pāli word
(`ปฏิจจสมุปบาท`, `ธรรม`) does not find the Pāli spelling.

`pli_thai2_normalize` (`PaliThai2ExactTokenizer`) gives each run folded with
its phinthu, so the exact spelling ranks first. The steps and their order are
part of the analyzer.

### 8.7 Pāli inside Thai text, with or without phinthu

The Mahamakut commentary quotes Pāli in Thai script, and other Thai texts
have a few Pāli words.

- **`content` (`th_seg2_stem`) treats them as Thai**: the fold removes every
  phinthu, then they are segmented and split like the rest. `ปฏิจฺจสมุปฺปาท`
  and `ปฏิจจสมุปปาท` become the same string and find the same passages. An
  inflected form is found by its own spelling, not by its stem.
- **`content_exact` (`th_seg2_normalize`) keeps the phinthu.** A whitespace
  chunk, trimmed of punctuation, that holds a phinthu or a niggahita not
  followed by `า` (`is_thai_script_pali_word()`, tested before phinthu
  removal) is one whole token, not segmented. A query typed with phinthu then
  ranks the exact spelling first. The query parser gives the analyzer the
  same whitespace-separated words, so the text and the query are cut alike.
- A chunk that joins Pāli to Thai without a space (`บทว่าธมฺโม`; Mahamakut
  has about 1 700) is one `content_exact` token, so its words are found
  through `content` only. A chunk over 150 bytes is dropped from
  `content_exact` (`RemoveLongFilter`); its words stay in `content`.
- Stemming the quotes is not done. Siam Rath terms stacked on the Thai tokens
  cannot work: Tantivy's query parser requires every token of a query word at
  its position, stacked ones included (`generate_literals_for_str()`), so a
  query would find no other inflection and no text without phinthu. A
  separate Pāli field OR-ed with `content` would find more (Mahamakut, 52
  Pāli queries: 2 731 → 2 994 documents) at the cost of a schema, searcher,
  highlighting and debug report change.

### 8.8 Results

Measured with `backend/examples/thai_analyzer_bench.rs` on the dist database
(3 790 `th` records; the method of §8.1, with Contains taken on the folded
text and the 59 queries of §8.1 plus the compound parts and the variant
words), and with the ignored real-data test
`backend/tests/test_thai_fulltext_real_data.rs` on the release archives, which
holds these numbers as floors.

Thai (`th_seg2`), Royal + MCU + Mahamakut + SuttaCentral `siam_rath`:

| | `th_seg1` | `th_seg2` |
|---|---|---|
| Aligned, different tokens | 0 | 0 |
| Documents found / Contains, all queries | 31 773 / 39 709 | 34 201 / 39 709 |
| Distinct words split | – | 7 450 |
| Wrong hits of the hand list (`ธรรม` in `ธรรมดา`, `ตา` in `อัตตา` / `ตาม`, …) | 0 | 0 |
| Compound-part queries led by whole-word matches in the top 10 | 11 / 11 | 11 / 11 |
| Royal index, size / build | 3.74 MB / 0.61 s | 3.77 MB / 0.92 s |
| All `th` folders, size | 19.7 MB | 20.3 MB |
| Slowest query (`พระผู้มีพระภาค`, TopDocs 20 + Count) | 2.6 ms | 3.4 ms |

Compound parts, documents found / Contains:

| Query | `th_seg1` | `th_seg2` | Contains |
|---|---|---|---|
| สติ | 517 | 835 | 899 |
| ทุกข์ | 968 | 1 274 | 1 274 |
| ธรรม | 2 251 | 2 527 | 2 700 |
| นิพพาน | 436 | 588 | 588 |
| ฌาน | 487 | 507 | 510 |
| สมาธิ | 637 | 788 | 788 |
| ศีล | 671 | 693 | 701 |
| กาม | 664 | 798 | 845 |
| รูป | 1 418 | 1 459 | 1 476 |
| จิต | 1 158 | 1 171 | 1 244 |
| ตา | 522 | 521 | 1 866 |

What Fulltext still does not find is a word inside a longer word that the
rule does not cut into it: a part under 3 chars next to it, a word not in the
lists, or a word that only looks like it (`ตา` in `ตาม`, `ตาย`, `อัตตา`,
which it should not find). Contains search covers that case.

Mahamakut, after the source glyph mapping (§1): no record holds a
private-use glyph; `ปฐมฌาน` finds 98 of the 98 documents Contains finds,
`ทิฏฐิ` 151 (Contains 149, all of them found). `ฐาน` finds 138 of Contains'
229; the others hold it only inside another word (`ฐานะ`, `สติปัฏฐาน`,
`อธิษฐาน`, `หลักฐาน`, `สัณฐาน`).

Pāli with and without phinthu, 52 Pāli queries:

| | Same documents without phinthu | Documents found / Contains |
|---|---|---|
| Siam Rath, `pli_thai1` | 34 / 52 | 783 / 2 986 |
| Siam Rath, `pli_thai2` | 52 / 52 | 2 591 / 2 986 |
| Mahamakut quotes, `th_seg1` | 25 / 52 | missed 673 |
| Mahamakut quotes, `th_seg2` | 52 / 52 | missed 452 |

`ปฏิจฺจสมุปฺปาท` finds 4 of the 4 Siam Rath documents Contains finds (all in
inflected forms), with or without phinthu. Roman queries (`paticcasamuppada`,
`dhamma`, `Sāriputta`) give no Siam Rath term and no document; `4` and `๔`
give the same term. A Siam Rath query can find more documents than Contains
(`ภิกฺขเว` 159 / 90): the stem matches every inflection, Contains only the
spelling.
