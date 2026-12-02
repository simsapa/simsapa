# PRD: Thai Tipiṭaka bundle (Siam Rath Pāli, Royal, MCU and Mahamakut translations with commentaries)

## 1. Introduction / Overview

Thai readers have no complete Thai Tipiṭaka in Simsapa. Today the SuttaCentral
Thai download (`suttas_lang_th`) holds 3,234 texts labelled `siam_rath`, which
are in fact the **Royal (ฉบับหลวง) Thai translation** of DN, MN, SN and AN only
(plus one Snp text). It also holds 5 texts by Dhīranando and Jayasāro. There is
no Vinaya, no Abhidhamma, almost no Khuddaka Nikāya, no Thai-script Pāli, and
no Thai commentary.

This feature adds an **optional download, the Thai Tipiṭaka bundle**. It holds
five texts:

| Text | Language | What it is |
|---|---|---|
| Siam Rath Pāli (สยามรัฐ) | Pāli in Thai script | the 45-volume Thai edition of the Pāli canon |
| Royal translation (ฉบับหลวง) | Thai | 45 volumes |
| MCU translation (ฉบับมหาจุฬาฯ, มจร.) | Thai | 45 volumes |
| Mahamakut translation (ฉบับมหามกุฏฯ, มมร.) | Thai | the canon |
| Mahamakut commentary translation (อรรถกถา) | Thai | interleaved with the canon in the 91-volume set |

The bootstrap builds the bundle into its own SQLite database and archive. It is
a separate archive from `suttas_lang_th`, because it also holds the Thai-script
Pāli edition. When it is downloaded, its records are imported into
`appdata.sqlite3`, the same way the per-language translation archives are.

**For the user, the bundle and the Thai language are one selection.** Picking
Thai (`th`) in a language list selects both the SuttaCentral Thai archive and
the Thai Tipiṭaka. Removing `th` removes both. Both the first-run download
window and the Sutta Languages window also show a separate **Thai Tipiṭaka**
checkbox, to promote it. Ticking the checkbox is the same action as selecting
`th`, and the two controls stay in sync. A user gets the same result whichever
one they use.

Thai users expect to read Thai and to search by typing Thai, with Thai search
snippets. This needs a Thai word tokenizer for the fulltext index. Without
one, Thai fulltext search does not work today, not even for the SuttaCentral
Thai texts (§7.6).

**Goal:** a Thai reader can download one optional bundle and then:

- read the whole canon in Thai-script Pāli and in three Thai translations;
- open the Thai commentary from a sutta;
- search in Thai;
- look up any Siam Rath Pāli word in DPD.

Every record is placed under the uids the app already uses.

**Two phases.** Parsing D-tipitaka and aligning it to SuttaCentral uids is easy
for some collections and hard for others (§4.3a, measured on the real dumps).
So the feature ships in two phases:

- **Phase 1: DN and MN** (Thai volumes 9–14), in all five texts, Mahamakut
  commentary included. Every part of the feature after alignment is built and
  tested on them: records, anchors, footnotes, the bundle database and archive,
  the Thai tokenizer, import, upgrade, removal, the m | a | t buttons, search
  options and romanized lookups. The bundle ships with DN and MN only.
- **Phase 2: the other collections** (SN, AN, KN, Vinaya, Abhidhamma). Their
  alignment is a sub-project of its own, in the **alignment tool** (§4.3a),
  and gets its own task list. Each collection joins the bundle once it passes
  the acceptance checks (item 17). Phase 2 changes no app code, only the tool,
  its overrides and a re-bootstrap.

From the start, alignment lives in the tool, not in the bootstrap. Phase 1 is
the tool's first and easy pass, so the DN/MN rules are not written twice.

## 2. Goals

0. **Alignment tool.** A separate tool parses the D-tipitaka dumps, aligns them to SuttaCentral uids, and writes an aligned database, the alignment report and the acceptance status of each collection (§4.3a). Phase 1 covers DN and MN.
1. **Bootstrap.** From the aligned database, produce `suttas_bundle_thai_tipitaka.tar.bz2`, which holds:
   - the bundle database;
   - its prebuilt fulltext indexes;
   - Siam Rath Pāli, Royal, MCU and Mahamakut records under existing SuttaCentral uids (`mn1/th/royal`, `pli-tv-bu-vb-pj1/th/mcu`, `mn1/pli/siam`);
   - Mahamakut commentary records under the CST commentary uids (`mn1.att/th/mbu`, `an1.1-10.att/th/mbu`).
2. **Alignment report.** Measure the alignment of every edition to the uids and write it to a report.
   - Include a collection of an edition only where the alignment passes the acceptance checks (§4.3).
   - Report every disagreement between SuttaCentral's `sya` references and the Thai text, and never repair it.
3. **Thai is one selection.** Selecting `th`, by typing it or by clicking it in the language list, and ticking the Thai Tipiṭaka checkbox are the same action, with the same result:
   - it applies in `DownloadAppdataWindow.qml`, in the Sutta Languages window, and in `simsapa setup`, which must change together with the download window;
   - it downloads `suttas_lang_th` and the bundle, and imports both into appdata;
   - it is kept across a database upgrade, the way languages are kept.
4. **Removal.** In the Sutta Languages window, removing `th`, or ticking "Remove Thai Tipiṭaka", removes both archives' records and index folders. It touches no other Pāli records.
5. **Thai fulltext search.** Thai search finds Thai words and shows Thai snippets with highlights, for the bundle and for the SuttaCentral `th` texts.
6. **Pāli lookups from Thai script.** Selecting a word in a Siam Rath Pāli text romanizes it before a DPD lookup, gloss or word-summary lookup, so the Pāli tools work on Thai-script Pāli.
7. **Commentary buttons.** The reader's m | a | t buttons and the translations list open the Thai commentary from a Thai sutta record. The uid scheme makes it a candidate. One added tier in the source preference (item 11) makes it the one chosen.
8. **Search options.** Siam Rath is a third Pāli edition beside `ms` and `cst` in the advanced search options, with a "Siam Rath Mūla in Search" checkbox. The "Text in both editions" dropdown stays MS / CST / Both (item 46 explains why).

## 3. User Stories

- As a Thai reader, at first-run download I tick **Thai Tipiṭaka**. `th`
  appears in the language selection by itself. When the download finishes I
  can read MN 1 in the Royal, MCU and Mahamakut translations and in Siam Rath
  Pāli.
- As a Thai reader who doesn't notice the checkbox, I type `th` in the
  language box. The Thai Tipiṭaka checkbox ticks itself, and I get the same
  download.
- As a Thai reader of `mn1/th/royal`, I press **a** and the Mahamakut Thai
  commentary on MN 1 opens.
- As a Thai reader, I type `ปฏิจจสมุปบาท` in sutta search. I get Thai results
  with the word highlighted in the snippets.
- As a Thai reader of `mn1/pli/siam`, I select `ปุถุชฺชโน`. The word summary
  shows DPD's `puthujjana`.
- As a Thai reader, I untick "Siam Rath Mūla in Search" to see only the Thai
  translations among my Thai-script results. Ticked, a Thai-script Pāli query
  finds the Siam Rath texts whatever "Text in both editions" is set to.
- As a reader who installed Thai earlier, I remove `th` in the Sutta Languages
  window, or tick "Remove Thai Tipiṭaka". All Thai texts and the Siam Rath
  Pāli go. The MS and CST Pāli texts stay.
- As a user who skipped Thai at first run, I add it later from the Sutta
  Languages window, by the checkbox or by selecting `th`.
- As a Thai reader on 1.3 with `th` installed, I upgrade to the new database
  release. The download window comes up with `th` and Thai Tipiṭaka ticked.
  When it finishes I have the Royal, MCU, Mahamakut and Siam Rath texts, and no
  `…/th/siam_rath` record for a collection the bundle covers. (In phase 1 the
  bundle covers DN and MN. The SuttaCentral Royal SN and AN stay until phase 2
  covers them.)
- As the maintainer, I read the alignment report after a bootstrap. I see per
  collection and per edition how many suttas were placed, how, and what was
  left out. I see a list of SuttaCentral `sya` references that disagree with
  the Thai text, to send upstream.

## 4. Functional Requirements

### 4.1 Source data

1. Use [kit119/D-tipitaka](https://github.com/kit119/D-tipitaka) release 1.2 (`1.2/*.sql.bz2`). Its four tables come from the E-Tipitaka 2.1.0 CD:
   - `pali_siam`: 45 volumes, 21,915 pages;
   - `thai_royal`: 45 volumes, 19,697 pages;
   - `thai_mcu`: 45 volumes, 25,155 pages, with `header` / `footer` / `display` columns;
   - `thai_mbu`: 91 volumes, 62,380 pages; `volumn_orig` maps each to its 45-volume number (the column name's misspelling is in the source and is kept verbatim).
2. Keep the four `.sql.bz2` files unchanged in a clone of the upstream repo at `bootstrap-assets-resources/thai-tipitaka/D-tipitaka/` (read from `1.2/`), with a `README.md` in `thai-tipitaka/` that records:
   - the upstream URL and the pinned commit SHA;
   - the sha256 of each file.

   The alignment tool (§4.3a), not the bootstrap, loads them.
   - **Loading is simple.** The files are SQLite dumps (`CREATE TABLE`, `INSERT INTO "pali_siam" VALUES(…)` in one transaction), not MySQL ones, so no statement rewriting is needed.
   - `bzcat <file> | sqlite3 <db>` loads all four in seconds. The result is about 555 MB. In Rust, decompress with `bzip2` and run it with `execute_batch`.
   - Table schemas (from `1.2/dtipitaka10.sql`): `pali_siam (volume, page, items, content)`, `thai_royal (volume, page, items, content)`, `thai_mcu (volume, page, items, header, footer, display, content)`, `thai_mbu (volume, volumn_orig, page, items, content)`. `items` lists the paragraph numbers on the page.
3. **Sources of the bootstrap.** The bootstrap step reads the tool's aligned database, `bootstrap-assets-resources/thai-tipitaka/thai-tipitaka-aligned.sqlite3`, and not the dumps.
   - Write the folder and file once, as `THAI_TIPITAKA_DIR` / `THAI_TIPITAKA_ALIGNED_DB` in `bootstrap_cli/src/bootstrap/source_paths.rs`.
   - Add the aligned database to `bootstrap_sources()` in `preflight.rs` as **required whenever `th` is selected**. Run `cargo test test_full_bootstrap_sources -- --ignored`.
   - The dumps, `README.md` and `alignment-overrides.toml` are the tool's inputs. They stay in the same folder.
   - **Why required and not optional.** Item 10 leaves SuttaCentral's Royal texts out of `suttas_lang_th`, and the app always fetches the bundle with `th`. A run that skipped the bundle would ship a `th` that lost the Royal translation, and an app that asks for a bundle archive the release does not have.
   - For the same reason, item 10's exclusion applies only when the bundle is built in the same run.
4. **Report source defects, never repair them** (standing rule). Typos, missing paragraphs and wrong numbers in D-tipitaka, and wrong `sya` references in SuttaCentral, are kept and listed in the report (§4.3).
   - Layout normalization is not a repair and is required: joining pages, joining a word broken across lines (`ของ-\nพระอริยะ` → `ของพระอริยะ`), collapsing runs of justification spaces to one space, and converting Thai numerals in anchors.
   - Keep single spaces: in Thai they separate phrases.
5. **Licence and attribution.** These translations are already widely distributed (84000.org, E-Tipitaka). Every record carries attribution in `source_info` / `copyright`:
   - Royal: Department of Religious Affairs (กรมการศาสนา), B.E. 2525;
   - MCU: Mahachulalongkornrajavidyalaya University;
   - Mahamakut: Mahamakut Buddhist University;
   - Siam Rath: the B.E. 2468–2471 edition;
   - plus the D-tipitaka / E-Tipitaka origin.

### 4.2 Uids and record shape

6. Sutta records:

   | Edition | uid | `language` | `source_uid` |
   |---|---|---|---|
   | Siam Rath Pāli | `<sc_uid>/pli/siam` | `pli` | `siam` |
   | Royal | `<sc_uid>/th/royal` | `th` | `royal` |
   | MCU | `<sc_uid>/th/mcu` | `th` | `mcu` |
   | Mahamakut canon | `<sc_uid>/th/mbu` | `th` | `mbu` |
   | Mahamakut commentary | `<cst_att_text_code>/th/mbu` | `th` | `mbu` |

   - `<sc_uid>` is the SuttaCentral uid of the mūla text (`mn1`, `sn12.1`, `an1.1-10`, `pli-tv-bu-vb-pj1`, `ds1.1`).
   - **`siam` is the edition's source label in uids**, beside `ms` and `cst`. `sya` stays the name of SuttaCentral's reference code for the edition (`sya12.1`), used only in alignment (§4.3) and in the report.
   - Fill `sutta_ref`, `nikaya`, `title` (the Thai heading), `title_ascii`, `title_pali` (from the matching `/pli/ms` record), `content_html` and `content_plain`.
   - **`nikaya` takes the SuttaCentral form** (`mn`, `sn`, `pli-tv-bu-vb`), as the `/pli/ms` records do, not the CST form (`majjhima`). Search's nikāya filter matches it with `LIKE 'prefix%'`.
   - **`title_ascii`** is the Thai title unchanged; ASCII folding has nothing to fold in it.
   - **Fill `sutta_range_group` / `sutta_range_start` / `sutta_range_end` in the bootstrap** (`sutta_range_from_ref()`), so the import never computes them row by row (item 25).
   - Leave `content_json` NULL. A segmented version is later work (§5).
7. **`content_plain` of Siam Rath records stays in Thai script**, so Thai-script search and Thai snippets work (§4.6). Romanization is done when a word is looked up (§4.7), not stored.
8. **Paragraph anchors.** Each Siam Rath paragraph number `[n]` becomes an anchor in `content_html` (`id="siam-<n>"`, Arabic digits). Use the same anchor-jump conventions as the existing texts ([sutta-display-settings-and-multi-column-view.md](../docs/sutta-display-settings-and-multi-column-view.md) §8). The visible number keeps its Thai numerals.
   - **MCU:** `{n}` is the Siam Rath number and gets the anchor. `[n]` is MCU's own number and is shown, without an anchor.
9. **Footnotes.**
   - Siam Rath variant-reading footnotes (at the end of each page) and MCU footnotes (`footer` column) become per-record endnotes. Each reference marker links to its note. The existing footnote rendering applies ([sutta-display-settings-and-multi-column-view.md](../docs/sutta-display-settings-and-multi-column-view.md) §10).
   - MCU's `header` and `display` columns are page chrome and are dropped.
10. **Leave SuttaCentral's Royal texts out, collection by collection.** In `SuttaCentralImporter::import_for_language()` (`bootstrap_cli/src/bootstrap/suttacentral.rs`), when importing `th`, skip a `siam_rath` text **only when the bundle includes Royal for its collection** (accepted in the aligned database, item 17).
    - In phase 1, SuttaCentral's Royal DN and MN are dropped. Its Royal SN and AN (and the one Snp text) stay in `suttas_lang_th` as `…/th/siam_rath` until the bundle has accepted Royal SN and AN.
    - Once every collection SuttaCentral has is accepted, `suttas_lang_th` keeps only Dhīranando and Jayasāro, and the bundle's Royal records are the only Royal copy.
    - Nothing is lost, because `th` always brings the bundle with it (§4.5), and no Royal text is in both archives.
    - The rule reads the same acceptance table as the bootstrap step, so the two cannot disagree.
    - Only `suttas_lang_th.tar.bz2` is changed. The other `suttas_lang_*` archives are built as before.
    - **Saved references are not renamed.** A bookmark or other saved reference to a `…/th/siam_rath` uid does not resolve after the upgrade. This is accepted (the app is new, with few or no Thai users yet), so no rename mapping is made.
11. **Mahamakut commentary uids** follow the CST aṭṭhakathā units, so the existing related-text rules find them:
    - **Find the unit.** For a mūla sutta, the unit is the `text_code` of its `att` row in `cst_commentaries` (`mn1` → `mn1.att`, `an1.5` → `an1.1-10.att`, `dhp23` → `dhp21-32.att`, `iti12` → `iti11-13.att`).
    - **Name the record.** The record is `<text_code>/th/mbu`. `related_text_lookup()` takes it as a candidate, "a translation of the commentary from another source" ([sutta-navigation-tree.md](../docs/sutta-navigation-tree.md), "The m | a | t buttons").
    - **The source preference needs one change.** `source_rank` in `related_text_lookup()` (`backend/src/helpers.rs`) ranks a candidate as:

      | Rank | Candidate |
      |---|---|
      | 0 | the same language **and** source as the opened record |
      | 1 | `pli/cst` |
      | 2 | `pli/ms` |
      | 3 | any `pli/` |
      | 4 | anything else |

      So from `mn1/th/royal`, `mn1.att/th/mbu` ranks 4, behind `mn1.att/pli/cst`, and the **a** button opens the Pāli commentary.

      Add a tier between 0 and 1: the candidate has the **same language** as the opened record, and both sources belong to the **same bundle** (`th/royal`, `th/mcu`, `th/mbu` are one family). It reads the same table as removal (item 29).
      - **A second tier, the same bundle in another language**, follows it. From `mn1/pli/siam` the **a** button opens `mn1.att/th/mbu`, the commentary that corresponds to the Thai page (decided 2026-11-30, after the phase-1 commentary import; an earlier draft kept `mn1.att/pli/cst` here). The language condition of the first tier still makes the **m** button from `mn1.att/th/mbu` prefer a Thai sutta to `mn1/pli/siam`.
      - Nothing outside a bundle changes: `mn1/en/sujato` keeps opening `mn1.att/pli/cst`, and `th/dhiranando` is not in the Thai family.
      - The uid scheme alone already makes the Thai commentary a candidate. `related_sutta_uids_like_pattern()` matches by range group, and the commentary-table branch adds every candidate whose base is a `cst_commentaries` unit. Only the rank changes.
    - **Cut the sections.** Split the Mahamakut text at its commentary headings, and assign each section to its suttas by order and by the sutta number or title in the heading.
      - Opening headings seen in the data: `อรรถกถา<title>สูตร`, `อรรถกถาสูตรที่ ๓`, `๒. อรรถกถา<title>ชาดก`, `อรรถกถา<title>สูตรเป็นต้น (๕-๑๐)` for a range, `อรรถกถา<title>สังยุต` for a saṃyutta.
      - **The closing line has at least three forms:** `จบอรรถกถา<title>` (MN, often followed by `ในอรรถกถามัชฌิมนิกาย ชื่อปปัญจสูทนี`), `จบ อรรถกถา<title>` / `จบ อรรถกถาแห่ง<title>` (a space, common in SN), and `อรรถกถา<title> จบ` (Kathāvatthu). A canon sutta closes with `จบ <title>สูตรที่ ๒` / `จบสูตรที่ ๒`.
      - **Openings and closings do not pair in every volume.** Counted per `volumn_orig` (opening/closing): 12 → 51/52, 17 → 154/160, but 32 → 21/270, 34 → 53/2, 1 → 4/0. A volume whose counts differ uses other heading forms, which the tool has to find. Each volume's counts go in the report.
    - **Merge into units.** Concatenate, in order, the sections that fall in one CST unit into one record.
    - **Book and vagga introductions** (`อรรถกถาสังยุตตนิกาย นิทานวรรค`, `อรรถกถารูปาทิวรรคที่ ๑`) go at the start of the unit of the vagga's first sutta, as CST places them.
    - **A section that covers suttas of several CST units** goes in the unit of its first sutta. The report lists it.
    - **Abhidhamma** (phase 2). CST has no imported `.att` records for the Abhidhamma, and therefore no `att` rows. Use the uid scheme of §8 Q1, settled during implementation, and record the choice in the feature doc.
    - **The Vinaya and the Abhidhamma have commentary too** (phase 2). An earlier draft said the Vinaya volumes had none. That count looked only for `จบอรรถกถา` without a space.
      - The Vinaya volumes (`volumn_orig` 1–8, Mahamakut 1–10) hold the Samantapāsādikā translation: it names the Kurundī and the Mahāpaccarī. Its headings are not the sutta forms above (volume 1: 4 openings, 0 closings). Its heading forms are still to be found (phase 2).
      - Vibhaṅga (35), Kathāvatthu (37), and Yamaka and Paṭṭhāna (38–45) also have commentary headings, few in the last group.
      - CST has a Vinaya aṭṭhakathā (`cst_commentaries`) for Vinaya uids. The tool maps sections to it where it can and reports what it cannot.
      - A volume where the tool finds no commentary is recorded in the report as such, not assumed.
12. **Splitting the Mahamakut canon from its commentary.** In the 91 volumes, the canonical text and the commentary alternate. The canon goes to `<sc_uid>/th/mbu`, the commentary sections to §4.2 item 11. A paragraph that cannot be classified is reported and left out.
    - In MN the pattern is regular: `๑. มูลปริยายสูตร (๑)`, the `[n]` paragraphs, `อรรถกถามูลปริยายสูตร`, the commentary, `จบอรรถกถามูลปริยายสูตร …`, `จบสูตรที่ ๑`, the next sutta's heading.
    - **Footnotes in Mahamakut are inline lines** such as `๑. ปาฐะว่า … แต่ฉบับพม่าเป็น …`, `๑. ฉ. กินฺติ สทฺโท นตฺถิ.`, `๑. ในอรรถกถา เรียกสัพพาสวสูตร.` They have the same form as a numbered list in the commentary text (`๑. อัตตัชฌาสยะ …`, `๒. ปรัชฌาสยะ …`). Tell them apart by the footnote marker in the text above (`… สัพพาสวสังวรสูตร ๑`) and by the page position, not by form alone. A line the tool cannot place is reported.

### 4.3 Alignment to uids (the import is only as good as this)

All of §4.3 is done by the alignment tool (§4.3a). The bootstrap only reads its result.

13. **The Siam Rath paragraph numbers are the shared key.** Royal `[n]`, MCU `{n}` and Mahamakut `[n]` (within `volumn_orig`) use the Siam Rath numbering, so a sutta's paragraph range found in one edition is its range in all four. Siam Rath is aligned to SuttaCentral uids first, and the Thai editions follow it by the shared numbers.
    - **But Siam Rath does not mark sutta boundaries the same way in every collection** (measured, §4.3a). In DN and MN each sutta has a heading line (`มูลปริยายสุตฺตํ`) before its first `[n]`. In SN and AN, Siam Rath has **no sutta headings**: only vagga headings, a sutta ending with an ordinal line (`ปฐมํ ฯ`, `ทุติยํ ฯ`), and the titles only in the uddāna at the end of a vagga.
    - **Royal has numbered, titled sutta headings everywhere checked** (`๑ เทศนาสูตร`, `๒ วิภังคสูตร`), closed by `จบสูตรที่ ๑`. Where Siam Rath has no heading, the boundaries come from the Royal headings and the Siam Rath ordinal end lines together. The title check uses the Royal heading (Thai) or the uddāna entry, not a romanized Siam Rath heading.
    - Royal also has section headings inside a sutta (`กำหนดภูมินัยที่ ๑ ด้วยสามารถปุถุชน` in MN 1). A heading is a sutta heading only when it has the sutta number and a title ending in `สูตร` (or the collection's own term), or when it stands right before a `sya` paragraph.
14. **Steps, per volume:**
    1. Join the pages and parse the text into a sequence of headings, paragraphs `[n]`, end lines and footnotes.
    2. Take the SuttaCentral suttas of the volume in order. Their first `sya<vol>.<n>` reference comes from `sc-data/sc_bilara_data/reference/pli/ms/**/*_reference.json`.
    3. Place each sutta at the boundary before its `sya` paragraph: the Siam Rath heading in DN and MN, the Royal heading or the Siam Rath end line elsewhere. Check the title. For DN and MN, match the romanized Siam Rath heading to the sutta's Pāli title, with the same romanizer as §4.7.
    4. When the `sya` reference disagrees with the boundary, or is missing, place the sutta by its title and its order between its neighbours. Log the disagreement.
    5. Split suttas that share a paragraph number (SN repetition series, short AN and KN suttas) at their boundaries inside the paragraph. When the boundaries cannot be matched one to one, create one range record under the SuttaCentral range uid if there is one, else leave them out. Report it.
    6. Vinaya and Abhidhamma uids are per rule or per section over continuous paragraphs. Their splitting rules are phase-2 work and are written down in the tool's own task list.
15. **Measured before this PRD**, against `thai_royal` with the first `sya` reference of each SuttaCentral sutta:
    - Of 4,640 suttas with a `sya` reference, 4,274 hit a Royal paragraph directly.
    - MCU `{n}` hits 4,192, Mahamakut 4,157, Siam Rath 4,273.
    - 2,641 suttas have no `sya` reference of their own, because they share a paragraph.
    - **The misses are SuttaCentral numbering offsets, not missing text.** For example, SuttaCentral has `mn47` = `sya12.576`, but Siam Rath and Royal have MN 47 (วีมังสกสูตร) at `[๕๓๕]`, in a volume that ends at 566. The same happens in AN 10, DN 23, Bv and Kd.
    - **AN volume 22** (Pañcaka- and Chakkanipāta) has no `sya` references at all and depends on step 14.4.

    **Correction (task 3):** `sya<vol>.<n>` is the Siam Rath **page**, not the paragraph number (`mn2` has `sya12.12`–`sya12.20`, the pages of its paragraphs 10–19; all 4,640 first references name a page of `pali_siam`). The counts above read `<n>` as a paragraph number, so they do not measure placement, and MN 47's "offset" is a page offset (`sya12.576`, heading on page 574). The alignment places a sutta at a heading on its `sya` page; see the tool's `docs/alignment.md`.

    These numbers came from a throwaway script, which is not kept. The method is simple enough to rebuild as the regression test of §4.9: for each SuttaCentral `*_reference.json`, take the first `sya<vol>.<n>`, and check that paragraph `n` exists in the edition's volume `vol`. Royal uses `[n]`, MCU `{n}`, and Mahamakut `[n]` grouped by `volumn_orig`. Thai digits are converted.

    **Per collection** (a second throwaway check, 2026-11-25). For each SuttaCentral file, it took the first `sya` paragraph and asked whether the paragraph exists and whether a short non-paragraph line stands right before it:

    | Collection | SC files | no `sya` | Siam Rath: hit after a boundary line / hit, other line before / miss | Royal: same |
    |---|---|---|---|---|
    | DN | 34 | 0 | 30 / 3 / 1 | 28 / 5 / 1 |
    | MN | 152 | 0 | 136 / 12 / 4 | 133 / 15 / 4 |
    | SN | 1,816 | 574 | 1,177 / 65 / 0 | 1,153 / 89 / 0 |
    | AN | 1,407 | 864 | 404 / 12 / 127 | 388 / 29 / 126 |

    - In DN and MN, "other line before" is mostly a footnote line (`#๑ …`) or a page break between the heading and `[n]`. Joining pages and skipping footnotes removes most of them. The misses are the numbering offsets above (MN 47). A few overrides cover DN and MN.
    - In SN, the "boundary line" before a paragraph is usually the ordinal end line of the previous sutta, not a heading. The 574 files without `sya` are the repetition series.
    - In AN, 864 files have no `sya`, and 127 miss, mostly in volume 22.
    - SuttaCentral files with a `sya` reference: Vinaya 371 of 419, Abhidhamma 773 of 1,102, KN 1,525 of 2,351.
16. **Overrides.** Hand-made placement decisions go in `bootstrap-assets-resources/thai-tipitaka/alignment-overrides.toml`, keyed by edition, volume and uid. They are our mapping, not a repair of the sources. It follows the pattern of `navigation-blurb-overrides.toml`.
17. **Acceptance per edition and collection.** A collection of an edition (for example MCU / SN) is included only if:
    - every placed record is in uid order;
    - no paragraph is assigned twice;
    - its coverage passes the threshold in the step's config. Start at 95% of the SuttaCentral suttas of that collection; the maintainer sets the final values.

    A collection that fails is left out of the bundle with a warning, and the report says why. Per your answer to Q1, an edition goes in "if it can be well aligned".
    - The tool computes the acceptance and stores it per edition and collection in the aligned database. The bootstrap includes only the accepted ones and logs the rest.
    - A collection the tool has not attempted yet (phase 2) is stored as `not_attempted`, which is not a failure.
18. **The report** is written by the tool beside the aligned database, as `thai-tipitaka-alignment-report.md` with a TSV beside it. The bootstrap copies both to `dist/`, next to the archive, so a release carries the report of the data it shipped. It contains:
    - per edition and collection: suttas placed directly by `sya`, by title and order, by override, as ranges, and left out;
    - every `sya` disagreement (uid, SuttaCentral reference, the paragraph found), for the SuttaCentral issue tracker;
    - unclassified Mahamakut paragraphs, and commentary sections spanning several CST units;
    - per Mahamakut volume, the counts of commentary opening and closing headings, and the volumes where no commentary was found.

### 4.3a Phases and the alignment tool

18a. **Why a separate tool.** Phase 2 alignment needs many rounds of rule changes, overrides and report reading, and a full bootstrap per round is too slow for that. The `tipitaka-xml-parser` / `fragments.sqlite3` pattern fits: a tool writes an intermediate database, and the bootstrap reads it. `dhammapada-suttacentral/tools/` and `jataka-commentary-extract` are the smaller precedents.
18b. **Where it lives.** `bootstrap-assets-resources/thai-tipitaka/thai-tipitaka-parser/` (settled, §8 Q11), its own git repo. It has its own `CLAUDE.md`, `tasks/` and tests.
    - **Inputs:** the four dumps and `alignment-overrides.toml` in `bootstrap-assets-resources/thai-tipitaka/`; the SuttaCentral `sya` references and uid order from `sc-data`; the `/pli/ms` titles from the dist appdata (read only).
    - **Output:** `bootstrap-assets-resources/thai-tipitaka/thai-tipitaka-aligned.sqlite3`, plus the report (item 18).
    - The dumps are loaded into a temporary database in the tool's own temp folder, never in the dist folder.
18c. **What the aligned database holds.** It holds structured text, not app HTML, so the app's markup conventions stay in the bootstrap (§4.4):
    - `placements`: edition, collection, `sc_uid`, method (`sya`, `title_order`, `override`, `range`), volume, first and last paragraph, page span;
    - `blocks`: per placement, in order, `heading` / `paragraph` (Siam Rath number, MCU's own number) / `end_line`, with the layout-normalized text (item 4) and footnote markers;
    - `footnotes`: per placement, marker and text;
    - `commentary_sections`: Mahamakut sections, each with the `sc_uid`s it covers in order, and a flag for book and vagga introductions. **Merging into CST units is done by the bootstrap**, which has `cst_commentaries` (item 11);
    - `acceptance`: per edition and collection, `accepted` / `failed` (with reason) / `not_attempted`;
    - `meta`: the dump sha256s, the sc-data commit, the tool version.

    The table shapes are fixed in phase 1 and kept stable. Phase 2 adds rows, not columns, so the bootstrap step does not change.
18d. **The romanizer has one copy.** The tool needs `thai_pali_to_roman()` for the title check (item 14.3). It includes `simsapa/backend/src/thai_pali.rs` by `#[path]`, so that file stays dependency-free (std only), and a test in the tool guards that it compiles alone.
18e. **Phase 1 scope:** DN and MN (`volume` 9–14; Mahamakut `volumn_orig` 9–14), all four editions, the Mahamakut commentary on DN and MN. Every other collection is `not_attempted`. The acceptance threshold applies to DN and MN as to any collection.
18f. **Phase 2 scope:** SN, AN, KN, Vinaya, Abhidhamma, in an order the maintainer chooses, each in the tool's task list. It covers the boundary rules of item 13, the repetition-series ranges (step 14.5), the Vinaya and Abhidhamma splitting (step 14.6), the Mahamakut heading forms per volume (item 11), and §8 Q1.

### 4.4 Bootstrap step and archive

19. New module `bootstrap_cli/src/bootstrap/thai_tipitaka.rs`. It runs after the SuttaCentral languages step. It reads the aligned database (§4.3a) and, for the accepted collections, renders the records (items 6–9, 11: HTML, plain text, anchors, endnotes, CST-unit merging of the commentary). It writes `dist/.../suttas_bundle_thai_tipitaka.sqlite3`:
    - the database has the appdata schema, from `run_migrations`;
    - it holds only the bundle's `suttas` rows;
    - it has **no FTS5 table**, like the `suttas_lang_*` databases: the app's insert trigger builds the trigram index on import, so a `suttas_fts` table in the archive would be dead weight.

    It is selected when `--skip-languages` is not given, by `--only-languages th`, and by a new `--only-bundles thai_tipitaka`. `--only-languages th` builds both `suttas_lang_th` and the bundle, since the app always fetches them together.
    - **Guard `--only-bundles` on its own.** If the `suttas_lang_th` in dist still holds `source_uid = 'siam_rath'` rows of a collection the bundle now includes in Royal (built before item 10, or before that collection was accepted), the release would carry that part of the Royal translation twice. The step checks that database and stops with a message to rebuild `th` as well.
    - `languages.json` is copied into `assets/` on a full run only (item 22). After a partial run, the maintainer runs the full bootstrap before an app release build.
20. **Indexes.** Build the bundle's fulltext indexes into their own folders, `index/suttas/th.thai_tipitaka/` and `index/suttas/pli.thai_tipitaka/` (§4.6, item 31). Each takes only the bundle's rows of that language.
    - The Thai translations cannot share `index/suttas/th/`, because that folder ships in `suttas_lang_th.tar.bz2`, built from the SuttaCentral Thai texts only.
    - The Siam Rath Pāli cannot share `index/suttas/pli/`, which ships in the general `index.tar.bz2`.
21. **Archive.** Create `suttas_bundle_thai_tipitaka.tar.bz2`, holding the database and both index folders, the way `create_language_archive()` does. Then run `cleanup_language_index_dir()` on both folders. Call `ensure_archivable_db()`, `vacuum_db()` and `analyze_db()` as for the other shipped databases.
22. **Release info: the bundle is described in `languages.json`, which is compiled into the app.**
    - **Where the app's language list comes from.** It is not read from the release at run time. It is `assets/languages.json`, embedded by `include_str!` as `LANGUAGES_JSON` (`backend/src/app_settings.rs`), and read by `get_available_languages()` (`bridges/src/asset_manager.rs`) and by `setup.rs`. The bootstrap copies it into `assets/` on a full run only.
    - **So the bundle goes in the same file.** `write_release_info()` writes the `th` entry with a `bundle` object:
      ```json
      {"code": "th", "name": "ไทย", "sutta_count": 5,
       "bundle": {"code": "thai_tipitaka", "title": "Thai Tipiṭaka",
                  "archive_bytes": 0, "installed_bytes": 0,
                  "counts": {"siam": 0, "royal": 0, "mcu": 0, "mbu": 0},
                  "collections": ["dn", "mn"]}}
      ```
      `collections` lists the collections the bundle holds in any edition, in the canon's order.
      `sutta_count` stays the `suttas_lang_th` count. That is about 5 once item 10 has moved every Royal text out; in phase 1 it still includes the SuttaCentral Royal SN and AN. So the language lists must show the bundle's counts beside it, or Thai looks nearly empty.
    - **Sizes are measured before the folders are cleaned up.** `write_release_info()` runs after `cleanup_language_index_dir()` has deleted the index folders. So the bundle step records the folder sizes in a sidecar file beside the bundle database (`suttas_bundle_thai_tipitaka.sizes.json`), which `write_release_info()` reads.
      - `installed_bytes` is the database size, plus the index folders, plus the trigram growth estimated from the measured ratio.
    - **No runtime `bundles.json`.** The checkbox is shown when the compiled entry has a `bundle`, as a language is listed when the compiled list has it.
    - **The parsers must still accept the old entry shape:** `get_available_languages()` keeps its `code|name|count` output and reads the bundle separately; `setup.rs` likewise.
    - `release_info.toml` gets `suttas_bundles = ["thai_tipitaka"]` for the record. `update_checker.rs` parses releases with `suttas_lang` and must ignore the new key, or read it with `#[serde(default)]`; check this with the `releases-fallback.json` tests ([releases-info-and-fallback.md](../docs/releases-info-and-fallback.md)).

### 4.5 Download, import, upgrade, removal

23. **One selection, two controls.** A bundle linked to a language (`"bundle"` in the `languages.json` entry) and that language are the same selection. The rule is one shared QML helper used by both windows, not two copies:
    - **Language → checkbox.** Selecting `th` in the language selector, by typing it or by clicking it in the list, ticks the Thai Tipiṭaka checkbox. Deselecting it unticks the checkbox.
    - **Checkbox → language.** Ticking the checkbox adds `th` to the selector's input and list selection. Unticking removes `th`.
    - **What is downloaded.** The URLs are built from the language selection only. `th` adds both `…/suttas_lang_th.tar.bz2` and `…/suttas_bundle_thai_tipitaka.tar.bz2`. The checkbox state is never a second source of URLs, so the two cannot disagree.
    - **One source of truth.** The selection is the window's `selected_languages`, kept from `language_input.text` by `sync_selection_from_input()`.
      - The checkbox is a **binding**: `checked: root.selected_languages.indexOf(<bundle language>) > -1`.
      - Its `onToggled` only edits `language_input.text`, by adding or removing the code.
      - Do not write `checked` from a `languageSelectionChanged` handler. That signal also fires when code sets the text: `LanguageListSelector.onTextChanged` → `sync_selection_from_input()` → `languageSelectionChanged`. An assignment would also break the binding.
      - `onToggled` fires only on user interaction, so the binding update it causes does not call it back.
    - `validate_language_codes()` is unchanged: `th` is an ordinary code.
24. **Download window** (`DownloadAppdataWindow.qml`, Idx 1). Under "General bundle (always included)", add a CheckBox **"Thai Tipiṭaka"** (the commented-out "Include additional texts" item is the slot for it):
    - description line: "Siam Rath Pāli in Thai script, with the Royal, MCU and Mahamakut Thai translations and the Mahamakut commentaries", followed by the collections it holds, as short labels (phase 1: "DN, MN"; settled 2026-11-30, so the line stays short as collections are added). Write the list into the `bundle` object of `languages.json` (`collections`), so it changes with a database release and needs no app code;
    - it shows its download size from the `bundle` object of the compiled `languages.json` (item 22);
    - unchecked by default, unless `download_languages.txt` pre-selects `th` (item 27);
    - shown only when the compiled `languages.json` describes the bundle;
    - the mobile large-download warning (Idx 2) includes the bundle's size when `th` is selected.
25. **Import.** In `download_urls_and_extract()` (`bridges/src/asset_manager.rs`), a `suttas_bundle_*.tar.bz2` is imported like `suttas_lang_*`:
    - generalize `import_suttas_lang_to_appdata()` in `backend/src/asset_helpers.rs` to also take `suttas_bundle_*.sqlite3`;
    - then `ANALYZE` (already done after a language import; add a row to the table in [user-data-and-sqlite-analyze.md](../docs/user-data-and-sqlite-analyze.md));
    - then `refresh_language_caches()`;
    - then move the index folders into `index/suttas/`.

    The new code must not `canonicalize()` the import path (standing rule). `import_suttas_from_db()` does today; fix it there, since the bundle goes through it.

    **Rewrite the copy in `import_suttas_from_db()`.** Today it loads every row of the import database into one `Vec<Sutta>` and then deletes and inserts row by row, without a transaction. That is fine for a language of a few thousand texts. The bundle has about 30,000 records and about 400 MB of `content_html` + `content_plain`, which would all be in memory at once, more than an Android device can spare. Instead:
    1. `ATTACH` the import database, with the path from `normalize_path_for_sqlite()` bound as a plain path parameter (`ATTACH ? AS imp`), without `canonicalize()`.
       - Not a `file:` URI: Diesel opens with `SQLITE_OPEN_URI`, but a URI needs `?`, `#` and `%` in the path escaped.
       - A `content://` path is never involved, because the archive was extracted to the app's own temp folder.
    2. Run `DELETE FROM suttas WHERE uid IN (SELECT uid FROM imp.suttas)`.
    3. Run `INSERT INTO suttas (<columns, no id>) SELECT <columns> FROM imp.suttas`.
    4. `COMMIT`, then `DETACH`.

    All four steps run in one transaction. The FTS5 triggers index the rows as they are inserted. The range columns come filled from the bootstrap (item 6). Keep the fallback `sutta_range_from_ref()` only for an older `suttas_lang_*` archive whose range columns are NULL, in a second `UPDATE` pass over those rows. The language archives use the same code, so test it with one of them.
    - **Measured trigram cost:** the dist appdata has 333 MB of `content_plain` and a 39 MB `suttas_fts_data`. The trigram index adds roughly a tenth of the text. The installed size is dominated by the text itself (§7.1).
    - **Peak disk use.** For a moment the archive, the extracted database and indexes, the journal of the one transaction, and the grown appdata are all on disk.
      - Measure this peak in the first bootstrap's import test.
      - When it is well above `installed_bytes`, the mobile warning shows the peak free space needed.
    - **Clear an index folder before moving a new one in.** `move_folder_contents()` merges into an existing folder file by file. A re-download would leave the old Tantivy segment files orphaned beside the new `meta.json`. Remove the target `index/suttas/<folder>/` first, for bundles and languages alike; languages have this gap today.
    - **No searcher reinit.** A language download already ends on a **Quit** screen in both windows, and the new index folders are opened at the next start. The bundle follows the same flow. Calling `reinit_fulltext_searcher()` here would be a new behaviour; the language downloads do not call it today.
26. **`simsapa setup`** (`backend_cli/src/setup.rs`) is the second implementation of this download: change both together.
    - `--languages th` (and the interactive language question) also fetches the bundle, from the same `languages.json` link.
    - No separate bundle flag is needed. The interactive flow mentions the Thai Tipiṭaka when `th` is chosen.
    - Update [backend-cli-and-npm-package.md](../docs/backend-cli-and-npm-package.md) and the self-contained [simsapa-cli-and-localhost-api.md](../docs/simsapa-cli-and-localhost-api.md), which takes no links or source paths.
27. **Upgrade and asset removal.** No new marker file is needed, because `th` implies the bundle. (The existing `download_select_sanskrit_bundle.txt` is written but read nowhere; it is not a precedent.)
    - **No sutta text is carried across a database upgrade.** `export_user_data_to_assets()` (`backend/src/app_data.rs`) exports settings, `download_languages.txt`, user books, bookmarks, gloss and prompts history, chanting data and user dictionaries, but no `suttas` rows. Thai texts come back only by a new download from the new release.
    - The export runs in the new app: it finds the old database obsolete (`is_local_db_obsolete()`), exports, and opens the download window with `download_languages.txt` pre-filled. `simsapa setup` / `backend_cli/src/db_upgrade.rs` is the second path.
    - `export_download_languages()` writes `th` when Thai records exist. Check that `get_sutta_languages()` sees `th` when only bundle records are present (the user installed the bundle, then removed nothing).
    - The download window and `simsapa setup` pre-select `th` from that file, and with it the bundle (item 23). They fetch the new `suttas_lang_th` and the bundle. The old SuttaCentral `siam_rath` copy is not restored, because the new `suttas_lang_th` no longer holds it (item 10).
    - This holds both for a user who had `th` without a bundle (every user of a release before this one) and for a user who had both. The first gets the bundle at the upgrade download. This is intended.
28. **Sutta Languages window** (`SuttaLanguagesWindow.qml`). Above the "Download Languages" selector, add a **Thai Tipiṭaka** checkbox, with the same description and size as in the download window. It is synced with the selector by the shared helper (item 23). "Download Selected Languages" fetches both archives for `th`.
    - **Remove section.** The window also shows a **"Remove Thai Tipiṭaka"** checkbox in the *Remove Languages* section, synced with `th` in the remove selector by the same helper.
      - It has the selector's polarity: ticked means "to be removed", as a selected code there does.
      - It must not be a ticked "installed" box that removes when unticked: in a section where selecting means removing, the opposite polarity would invert the meaning of a tick.
    - Installed means any record with `source_uid IN ('siam','royal','mcu','mbu')`, read by a backend function.
    - The installed list (`get_sutta_language_labels_with_counts()`) shows `th` with its full count. The Siam Rath records are counted under `pli`, which the list does not offer for removal.
29. **Removal.** `remove_sutta_languages()` (`backend/src/db/appdata.rs`) removes a language's linked bundle with it. For `["th"]` it:
    - deletes the `suttas` rows with `language = 'th'`, as today, which covers SuttaCentral Thai and the bundle's Thai records;
    - deletes the bundle's Pāli rows (`language = 'pli' AND source_uid = 'siam'`);
    - appends `th`, `th.thai_tipitaka` and `pli.thai_tipitaka` to `remove_lang_index_dirs.txt`, so the folders are removed at the next start before the searcher opens (`check_remove_lang_index_dirs()`);
    - leaves `pali_edition_twins` alone, which has no `siam` rows (item 46).

    **The marker check rejects these names today.** `check_remove_lang_index_dirs()` (`backend/src/lib.rs`) accepts a line only if every character is ASCII alphanumeric, `-` or `_`, so that a corrupted marker cannot name a path outside `index/suttas/`. A `.` fails it. Extend the check to accept `<code>` or `<code>.<bundle>`, each part non-empty `[A-Za-z0-9_-]+`, which still rules out `..` and `/`. Add a test that `../x` and `th..x` are still refused.

    **Reclaim the space at the next start (§8 Q9, settled).** A deletion leaves the rows in `appdata.sqlite3` as free pages, about 400 MB for the bundle, so removal alone frees no disk space. Languages and bundles alike:
    - `remove_sutta_languages()` writes a marker, `vacuum_appdata.txt`, when it deleted any rows. Its path goes in `AppGlobalPaths` beside `remove_lang_index_dirs_marker`.
    - At the next start, `check_vacuum_appdata()` runs in `cpp/gui.cpp` right after `check_remove_lang_index_dirs()`: in the same storage-reachable branch and before any database connection or searcher is opened.
      - It checks the free space on the volume of `appdata.sqlite3` with `fs4::statvfs()`, as `import_staging.rs` does. `VACUUM` needs about the database size in temporary free space (SQLite builds a temporary copy).
      - With room for it, it runs `VACUUM INTO` a file beside the database, syncs it, renames it over the database, and then deletes the marker. Not a plain `VACUUM`: the bundled SQLite is built with `SQLITE_TEMP_STORE=3` on Android, so a plain `VACUUM` builds its temporary copy in memory.
      - With too little room, or when `VACUUM` fails, it logs the reason and keeps the marker, and the next start tries again. The database is never left half done: it is replaced only by a complete copy.
    - **Startup cost.** On a 1.1 GB database a `VACUUM` can take tens of seconds on a phone. (Settled: it runs just before `init_app_data()`, on a thread behind a "Freeing disk space…" startup window, `AppdataVacuumWindow.qml`.) Bracket it with `STARTUP-TRACE` logs and measure it on a device. If it is too slow, show a "Freeing disk space…" message during it, or move it to the end of the removal job, before the Quit screen.
    - Add a row to the table in [user-data-and-sqlite-analyze.md](../docs/user-data-and-sqlite-analyze.md). `VACUUM` keeps the `sqlite_stat*` tables, so no `ANALYZE` is needed after it.

    The link between language and bundle (sources and index folders) is read from one table in the backend, not repeated in QML. Removing `th` must not touch any `/pli/ms` or `/pli/cst` row; test it. The "Remove Thai Tipiṭaka" checkbox and `th` in the remove selector lead to this one removal.
30. Follow the window rules: `onActivated` for any ComboBox, and the `Dialog` width clamp and `DialogHeader`.
    - **Keep the screen awake.** `DownloadAppdataWindow.qml` already brackets its downloads with its own `"download-appdata-window"` holder, which covers the bundle; add no second holder there.
    - Where the Sutta Languages window's download and import are not covered by a holder, bracket them with `set_keep_screen_on("sutta-languages-download", …)`, in the hyphenated style of the existing names, released in the completion handler.

### 4.6 Thai fulltext search

31. **One language can have several index folders.** `FulltextSearcher::open_indexes()` (`backend/src/search/searcher.rs`) today treats a folder name as the language key.
    - Accept `<lang>.<bundle>` folder names. The language is the part before the first `.`.
    - Open every folder, and search all folders of a language when the language filter selects it.
    - `register_tokenizers()` and `build_*_schema()` take the language, not the folder name.
    - The same parsing applies everywhere that walks `index/suttas/`. That includes the indexer's per-folder loops (for example `delete_from_dict_index_by_source_uid()`), the Search Index Rebuild window, Storage Diagnostics and the fulltext status count.
    - **Each record is indexed in exactly one folder.** `build_sutta_index()` today indexes every record of a language into `index/suttas/<lang>/`, so an in-app rebuild of `th` or `pli` would put the bundle's records in the base folder as well, and every result would appear twice.
      - A record belongs to the bundle's folder when its `source_uid` is one of the bundle's sources (`siam`, `royal`, `mcu`, `mbu`), and to the language folder otherwise.
      - The rule is in one backend function, read from the same table as removal (item 29), and is used by the bootstrap and the in-app rebuild alike.
      - A rebuild of `th` rebuilds both `th/` and `th.thai_tipitaka/`. A rebuild of `pli` rebuilds `pli/` and, when it exists, `pli.thai_tipitaka/`.
      - **`build_sutta_index(appdata_db, index_dir, lang)` gets this shape.** Today it computes the folder as `index_dir.join(lang)` and selects `WHERE language = lang`. It takes the folder name and a source filter as well, or a target struct that carries them.
      - It keeps computing `has_other_edition` only for the base `pli` folder, as now (`lang == "pli"` must not become true for `pli.thai_tipitaka` by accident).
      - The bootstrap's existing calls keep their meaning.
32. **Thai tokenizer.** Register `th_stem` and `th_normalize` (and the `simple_fold` used for Thai titles) with a **Thai word segmenter** in place of `SimpleTokenizer`.
    - **Candidate:** `icu_segmenter` (ICU4X, Unicode Consortium, widely used, version 2.4).
      - `WordSegmenter::new_auto()` uses its **LSTM** model for Thai, while `new_dictionary()` uses a **dictionary** for Thai (ICU4X docs).
      - Compare both in the planned test. A dictionary needs the `compiled_data` feature only, the LSTM also the `lstm` feature.
    - **Alternatives:**
      - `nlpo3` (PyThaiNLP's newmm in Rust; needs its dictionary file);
      - `charabia`, Meilisearch's tokenizer, which has a Thai segmenter and is used in a search engine.
    - **Versioned analyzer names.** The query is segmented at search time with the code in the app, and the index was segmented in the bootstrap. A new data version can split words differently and silently lose hits. Each index parses queries with the analyzers its own schema names (`QueryParser::for_index()` and `SnippetGenerator::create()` read the field's tokenizer name from the index schema). So:
      - register the segmenter under versioned names: `th_seg1_stem`, `th_seg1_normalize`, `th_seg1_fold`;
      - `build_sutta_schema()` (`backend/src/search/schema.rs`) takes the analyzer set from a per-language mapping, not from `format!("{lang}_stem")`;
      - **never change the analyzer behind an existing name.** A new segmenter, or new segmenter data, gets new names (`th_seg2_*`). The app keeps registering `th_seg1_*`, so indexes built earlier keep matching until a database release rebuilds them;
      - pin the segmenter crate and its data feature with `=x.y.z` in `Cargo.toml`, so `cargo update` cannot move it.
    - **Keep the old names registered.** The app keeps registering the legacy `th_stem` / `th_normalize` unchanged. An index opened before the database release that rebuilds it still names them, such as the 1.3 `th` sutta index. So does a dictionary or library index a user built for `th` in the app.
    - **Only the sutta schema moves to the mapping.** `build_dict_schema()` and `build_library_schema()` keep `{lang}_*`. Moving them would change user-built indexes and is a separate decision.
    - **Every place that names an analyzer reads it from the index schema.** Today `enumerate_match_ranges()` (the snippet highlight ranges) and the searcher's debug report build `format!("{lang}_stem")`. That fails for a versioned name and for a `<lang>.<bundle>` folder key. They read the tokenizer name from the field's indexing options in `index.schema()` instead.
    - Tantivy's `QueryParser` turns a query term that segments into several tokens into a phrase query. The `content` fields are indexed `WithFreqsAndPositions` (`schema.rs`), so a phrase works without a schema change.
    - No stemming. Keep lowercasing for any Latin text in Thai records.
    - **`RemoveLongFilter` counts bytes, not characters.** Tantivy's documentation says it removes tokens "longer than a given number of bytes (in UTF-8 representation)". Thai is 3 bytes a character, so the current `limit(50)` drops every Thai token over 16 characters. The Thai analyzers use a limit sized for Thai script (about 150 bytes).
    - `icu_segmenter` 2.4.0: `WordSegmenter::new_dictionary` / `new_lstm` / `new_auto` take `WordBreakInvariantOptions` and return `WordSegmenterBorrowed<'static>`. The default features are `auto` (which enables `lstm`) and `compiled_data`.
      - Measure the binary size with `default-features = false`, plus `compiled_data` for the dictionary model, or plus `lstm` for the LSTM model.
      - The baked data covers every complex script, so the dictionary build also carries the Chinese/Japanese dictionary. A Thai-only data build with `icu4x-datagen` is the fallback if it is too large.
    - The choice is made by the planned test in item 34, not before.
33. **Siam Rath Pāli** (`pli.thai_tipitaka`) is space-separated, so `SimpleTokenizer` can split it, but it **gets its own analyzer set**, `pli_thai1_stem` / `pli_thai1_normalize`. `pli_stem` is never changed.
    - **Why it cannot keep `pli_stem`:** that analyzer's `RemoveLongFilter(50)` counts bytes (item 32), so it drops every Thai-script token over 16 characters. Long compounds would disappear from the index; `ปฏิจฺจสมุปฺปาทปจฺจยาการวิภงฺค` has 29 characters, which is 87 bytes.
    - **Pipeline:** `SimpleTokenizer` → `RemoveLongFilter` with a Thai-sized byte limit → `LowerCaser`. No Niggahita normalizer, ASCII folding or Pāli stemmer, because they do nothing on Thai script.
    - **Measured during review:** `SimpleTokenizer` splits on `!char::is_alphanumeric()`. `ฺ` (U+0E3A), `ํ` (U+0E4D) and the vowel signs are alphanumeric, so they stay in the token.
      - The Thai tone marks `่` `็` `์` are not alphanumeric, so `SimpleTokenizer` also breaks Thai translation text at them. That is one more reason the Thai translations need the segmenter.
      - It does no harm for Siam Rath Pāli, which has no tone marks.
34. **Planned test, written down here and not run during PRD authoring.** Before choosing the segmenter, index 200 Royal suttas with each candidate and run the query list in the feature doc: common terms, compounds such as `ปฏิจจสมุปบาท`, names, and words that segmentation could split wrongly. Measure:
    - hits and missed hits against Contains Match (FTS5 trigram) as the reference;
    - snippet highlight boundaries;
    - index size and build time;
    - the Android binary size added by the segmenter's data.
35. **The SuttaCentral `th` index uses the same tokenizer.** Rebuilding it happens at the next re-bootstrap. The first Thai segmenter ships with this database release (the maintainer sets the version), which rebuilds every Thai index. A later segmenter change gets new analyzer names (item 32) and does not need a database release.
36. Contains Match (FTS5 trigram on `content_plain`) already works for Thai and needs no change. Check it with a Thai query in the test list.

### 4.7 Pāli lookups from Thai-script Pāli

37. Add `thai_pali_to_roman()` (backend, pure function) for the Siam Rath orthography:
    - consonants with inherent `a`;
    - `ฺ` (pinthu) as virama;
    - `ํ` as `ṁ`, the app-wide niggahīta;
    - `ญฺ`/`ญ`, `ฏ`/`ฐ`/`ฑ`/`ฒ`/`ณ` retroflexes, and `ฬ`;
    - vowel signs including the pre-posed `เ` `โ` and `ไ`;
    - Thai digits.

    Test it on the headings of every Siam Rath volume against the matching `/pli/ms` titles (also used in §4.3 step 14.3). Reference implementations: Aksharamukha and the `paliscript` Python library.
38. **Romanize by where the text came from, decided where that is known.** `lookup_from_outside(query)` (`WordSummary.qml`) receives only the text, so the record's language is not known there.
    - The reader page knows its uid. When the selection is sent from a `/pli/siam` page, the page romanizes it before sending, or sends a flag that the receiving QML passes to the backend. Pick one in the tasks, and use it for every path a reader selection takes: word summary, DPD lookup, gloss, Word in Sentence.
    - In the backend, romanization comes **before** `normalize_dpd_query_text()`, and `normalize_dpd_query_split()` passes a query on.
39. **Thai-script Pāli typed in the Dictionary search area.**
    - The romanized query feeds the DPD stream of the three-stream Dictionary page ([search-snippet-highlight-pipeline.md](../docs/search-snippet-highlight-pipeline.md)).
    - The other dictionaries get the query as typed, because a user may have imported a Thai dictionary, which romanization would break.
    - There is no fallback between the two.
40. Text selected in a Thai translation (`/th/` pages) is never romanized.

### 4.8 Reading

41. The translations list (`/translations_for_sutta`) and the column bar offer the bundle's records with the existing labels. Example: "royal (th)", "mbu (th, comm)", "Pāli (siam)". Check `text_kind_label()` and `sort_translations()` with the new sources; `siam` sorts after `ms` and `cst`.
    - The Thai commentary is listed only when "Commentaries in Translations" is ticked (item 46b), which is off by default. The **a** button opens it either way: it goes through `related_text_lookup()`, which does not read that setting.
42. `siam` records are Pāli records in another script. Wherever code assumes a Pāli record is in Roman script, exclude `siam` explicitly through one helper (`is_thai_script_pali_uid()`). Known places:
    - `default_english_for_pali` (a `siam` text takes `<base>/th/royal` as its default column);
    - ~~Repeat-Pāli column arrangement~~ (not excluded: `siam` is the Pāli column a Thai text opens beside, §8 Q6);
    - the "any Pāli record" step of `related_text_lookup()`'s source preference;
    - gloss and word selection (romanize, §4.7).
43. `columns_can_align()` treats the bundle's records as their own family. They have no `content_json`, so the multi-column view uses the block fallback for them.

### 4.8b Search options: Siam Rath as a third Pāli edition

44. **Edition checkbox.** In the advanced search options of `SuttaSearchWindow.qml`, beside "MS Mūla in Search" and "CST Mūla in Search", add a **"Siam Rath Mūla in Search"** checkbox. It follows the same pattern as the other two:
    - a stored setting with bridge getter and setter (`get/set_include_siam_mula_in_search_results`), plus the `qmllint` stubs;
    - a filter field `include_siam_mula` beside `include_ms_mula` / `include_cst_mula`;
    - it applies in Fulltext, Contains and Title search: in SQL as `NOT (s.source_uid = 'siam')`, like the `ms` clause in `query_task.rs`, and in Tantivy through the same `source_uid` filter.

    It is shown only when Siam Rath records are installed. It defaults to checked. The localhost API and the CLI build their filters with every edition included (`api/src/helpers.rs`, `cli_support.rs`), so they pass `include_siam_mula: true` and expose no new parameter.
45. **The "Text in both editions" dropdown does not change.** These stay exactly as they are:
    - the dropdown's model (MS / CST / Both);
    - its enabled rule (both the MS and CST checkboxes are checked);
    - `PaliEditionPreference`;
    - `hidden_edition()`;
    - the localhost API and CLI `pali_edition` values (`"ms"`, `"cst"`, `"both"`).

    The dropdown is about MS and CST only. Siam Rath is controlled by its own checkbox (item 44).
46. **A `siam` record is never a twin.** `pali_edition_twins` and the `has_other_edition` index field stay limited to `ms` and `cst`. Write this rule in `docs/thai-tipitaka-bundle.md` and in a comment at `hide_twins_sql()` (`backend/src/pali_edition.rs`), because the reason is not obvious.
    - **How the twin filter works.** It hides **every** twin record of the hidden edition, whether or not the query found its partner: `NOT (uid LIKE '%/pli/<hidden>' AND uid IN (SELECT uid FROM pali_edition_twins))` in SQL, and `has_other_edition` in Tantivy. It is not a comparison of the results.
    - **Why that is safe for MS and CST.** Both are the same Roman Pāli text, so a query that matches one record almost always matches its twin.
    - **Why it would be harmful for Siam Rath.** No query matches both scripts, in Fulltext, Contains or Title search. `suttas_title_match()` matches `title` and `title_ascii`, which are Thai for `siam` records (item 6). So:
      - with preference MS, which would hide the `siam` twins, a Thai-script query, which matches only `siam` records, would return nothing;
      - with a Siam Rath preference, which would hide the `ms` / `cst` twins, a Roman query would return nothing.
    - **Nothing to deduplicate anyway.** A `siam` record and its `ms` / `cst` twin are never found by the same query.
46b. **The commentary options cover every commentary (§8 Q10, settled).** `filter_out_commentary()` matches the uid (`%.att%` / `%.tik%`), and Tantivy's `is_commentary` field is computed from the uid, whatever the source. `related_sutta_uids()` likewise filters the translations list by text kind. So both options already apply to `…att/th/mbu` and the other non-CST commentaries (`dhp<range>.att/en/anandajoti`, `ja<N>.att/en/anandajoti`). Keep that behaviour and make the labels say so:
    - "CST Commentaries in Search" becomes **"Commentaries in Search"**;
    - "CST Commentary in Translations" becomes **"Commentaries in Translations"**, and its info dialog text is updated to match.

    Only the labels and help text change. The stored settings (`include_cst_commentary_in_search_results`, `include_cst_commentary_in_translations`), the bridge functions, the filter field `include_cst_commentary` and the localhost API keep their names, so saved settings carry over.
47. **Language filter.** The search language dropdown does not change. `pli` covers the `pli` and `pli.thai_tipitaka` index folders, and `th` covers `th` and `th.thai_tipitaka` (item 31). Contains Match filters on the record's `language`, so both search modes agree.

### 4.9 Tests and documentation

48. **Tests:**
    - **in the alignment tool:** parser unit tests on fixture pages (page joining, line-break hyphen joining, `[n]`/`{n}` numbers, footnotes, the Mahamakut canon/commentary split, heading and end-line patterns); the alignment numbers of §4.3 item 15 as a regression test against the real dumps, ignored by default; a test that the DN and MN placements stay what phase 1 accepted (counts per method), so phase-2 rule changes cannot quietly move them;
    - **in the bootstrap:** rendering from a fixture aligned database (anchors, endnotes, the CST-unit merge of commentary sections, only accepted collections included);
    - `thai_pali_to_roman()`;
    - Thai tokenizer tokens and snippets;
    - `open_indexes()` with `<lang>.<bundle>` folders;
    - removing `th` removes the bundle's Thai and `siam` rows and lists the three index folders, and leaves `/pli/ms` and `/pli/cst` rows;
    - the language selection and the checkbox give the same URL list (a QML test of the shared helper), in both directions and after unticking;
    - the Siam Rath checkbox: unchecked hides `siam` records in Fulltext, Contains and Title search;
    - a Thai-script query finds `siam` records under every `pali_edition` preference (MS, CST, Both), which guards item 46;
    - two indexes whose schemas name different analyzer sets (`th_seg1_*` and a test-only second set) are each searched correctly by one searcher (item 32);
    - a Thai token and a Siam Rath token over 16 characters (more than 50 bytes) are indexed, not dropped; `ฺ` and `ํ` stay in Siam Rath tokens (items 32–33);
    - snippet highlight ranges on a `th_seg1_*` index, and an index naming the legacy `th_stem` still opens and searches (item 32);
    - `--only-bundles thai_tipitaka` stops when the dist `suttas_lang_th` still holds `siam_rath` rows of a collection the bundle includes in Royal, and passes when only other collections' rows remain (item 19);
    - the `th` import drops `siam_rath` texts exactly for the collections accepted in Royal (item 10);
    - removal writes `vacuum_appdata.txt`; `check_vacuum_appdata()` runs `VACUUM` and deletes the marker, and keeps the marker when the free-space check fails (item 29; on a temp copy of a database, never the dist one);
    - unticking "Commentaries in Search" hides `…att/th/mbu` records in Fulltext, Contains and Title search (item 46b);
    - the upgrade path (item 27): `export_download_languages()` writes `th` when only bundle rows are present and when only SuttaCentral `th` rows are present; the shared QML helper builds both URLs from a pre-filled `th`; `db_upgrade.rs` / `setup.rs` do the same from the marker file.

    Fixtures written to the dist database use `dummy-` uids and delete exactly what they insert.
49. **Docs:**
    - new `docs/thai-tipitaka-bundle.md` (sources, uids, alignment, report, overrides, tokenizer, romanization, bundle download and removal), with a line in CLAUDE.md's feature list and an entry in `docs/README.md`;
    - updates to PROJECT_MAP.md, `sutta-navigation-tree.md` (Thai commentary records) and `fulltext-index-storage-and-file-locking.md` (`<lang>.<bundle>` folders).

## 5. Non-Goals (Out of Scope)

- **Segmented (`content_json`) Thai or Siam Rath texts**, and line-by-line alignment with `/pli/ms`. This is expected later. The paragraph anchors of item 8 are its starting point.
- **MCU's own Thai commentary translation** (อรรถกถาภาษาไทย ฉบับ มจร., 55 volumes). There is no downloadable source; it is sold in print only.
- **Siam Rath Pāli commentaries** (Hugging Face `uisp/pali-commentary-thai-script-siamrath-version`, 48 volumes). The Pāli commentaries are already in the app through CST.
- **Ṭīkā in Thai.**
- **Navigation-tree entries for the bundle.** The tree keeps opening the edition it opens today.
- **Correcting** D-tipitaka or SuttaCentral data (report only).
- **Showing the existing romanized Pāli in Thai script** (a script-conversion display setting).
- **Other bundles.** The `suttas_bundle_*` mechanism is general, but this PRD ships one.

## 6. Design Considerations

- **Both windows use the same pattern.** The Thai Tipiṭaka checkbox sits above the language selector, and the two are visibly linked: ticking one updates the other at once. There is no separate "bundles" list.
- **Sutta Languages window.** Removal names everything it will delete, for example "Thai (ไทย): SuttaCentral Thai and the Thai Tipiṭaka, including Siam Rath Pāli". It asks for confirmation, as removing a language does.
- **Reader.** Thai records render with the app's Thai-capable font stack. Check that the bundled fonts cover Thai, including `ฺ` and `ํ` on consonants with tall ascenders. The Crimson Pro patch ([crimson-pro-pali-glyph-patch.md](../docs/crimson-pro-pali-glyph-patch.md)) does not cover Thai.

## 7. Technical Considerations

1. **Size.** The raw D-tipitaka text is about 174 MB (Siam Rath 26, Royal 30, MCU 39, Mahamakut 78).
   - **Archive:** expect about 80–150 MB compressed, with indexes.
   - **Installed:** appdata grows by roughly the text twice (`content_html` + `content_plain`), about 350–450 MB, plus about a tenth of `content_plain` for the FTS5 trigram index, plus the two Tantivy folders. For scale, today's dist appdata is 1.1 GB.
   - Measure both in the first bootstrap, put them in the `bundle` object of `languages.json` (`archive_bytes`, `installed_bytes`), and show both in the mobile large-download warning. On a phone the installed size matters more than the download.
2. **Precedent code:**
   - `create_language_archive()`, `cleanup_language_index_dir()` and `write_release_info()` in `bootstrap_cli/src/bootstrap/mod.rs`;
   - `import_suttas_lang_to_appdata()` / `import_suttas_from_db()` in `backend/src/asset_helpers.rs`;
   - `download_urls_and_extract()` in `bridges/src/asset_manager.rs`;
   - `remove_sutta_languages()` and the `remove_lang_index_dirs.txt` marker;
   - `cst_commentaries` and `related_text_lookup()` (`backend/src/helpers.rs`).
3. **The index folder name is the language key** in the searcher today (`open_indexes()`, `open_single_index()`). The `<lang>.<bundle>` naming (item 31) keeps one language per folder for the tokenizer, and lets a bundle ship and remove its own prebuilt index. The other option, re-indexing the language inside the app after import, is too slow on mobile.
4. **MCU numbering.** `{n}` is the Siam Rath paragraph number and `[n]` is MCU's own. Royal and Siam Rath match exactly (volume 12: 566 of 566; volume 15: 957 of 957).
5. **Mahamakut volumes.** `volumn_orig` maps the 91 volumes to the 45. The commentary of each sutta follows the sutta, closed by `จบอรรถกถา…` (for example `จบอรรถกถาโสณทัณฑสูตร ที่ ๔`).
6. **Thai fulltext search is broken today.** `SimpleTokenizer` + `RemoveLongFilter(50)` turns an unspaced Thai phrase into one long token and drops it. So the tokenizer work also fixes the existing SuttaCentral `th` search.
7. **Other datasets** that were checked are copies of D-tipitaka and add nothing:
   - Hugging Face `uisp/tripitaka-siamrath`, which is the Royal translation despite its name;
   - Hugging Face `uisp/tripitaka-mbu`;
   - `visuddhinanda/thai-tipitaka`, a JSONL export with alignment work on Vinaya volume 1 only;
   - `tipitaka-md/siam-rath`, romanized Markdown per volume.

   `visuddhinanda/thai-tipitaka` is worth reading as a cross-check of item 13.

   84000.org is behind a Cloudflare challenge and cannot be fetched by a script.
8. **Duration and memory.** Loading the four dumps takes seconds and creates about 555 MB of SQLite, in the tool, not the bootstrap. In the bootstrap, building the Tantivy indexes is the heavy job. Run both under the memory cap of the global rules.
9. **Phase 1 sizes are smaller.** DN and MN are 6 of the 45 volumes, so the phase-1 archive and installed size are a fraction of §7.1's figures. `languages.json` carries the measured values of each release (item 22), so the phase-2 growth needs no app change. Only the mobile warning text grows with it.

## 8. Open Questions

1. **Abhidhamma commentary uids** (phase 2). CST has no imported `.att` records for the Abhidhamma. Should the Mahamakut Abhidhamma commentary use `<sc_uid>.att/th/mbu` per SuttaCentral Abhidhamma uid (`ds1.1.att`), or one record per Mahamakut section? Decide from the Mahamakut section boundaries during implementation.
2. **Edition of the MCU text.** Is D-tipitaka's MCU the B.E. 2539 printing or the revised B.E. 2552 one? Record the answer in the attribution.
3. ~~Coverage thresholds.~~ Settled (2026-11-30): 0.95 for DN and MN. Every edition is accepted with no override; MCU MN, the lowest, is 0.954 (its dump lacks MN 94–100). Phase-2 collections start at 0.95 and are reviewed with their reports.
4. **Segmenter choice:** `icu_segmenter` or `nlpo3`, decided by the test in item 34, and the Android binary-size budget it may use.
5. ~~`bundles.json` and the release lookup.~~ Settled in review: the bundle is described in the compiled `languages.json` (item 22). The releases info only has to tolerate the new `suttas_bundles` key.
6. ~~Repeat-Pāli column default for a Thai reader.~~ Settled: a Thai text without segments (`royal`, `mcu`, `mbu`, SuttaCentral's `siam_rath`) opens beside `<base>/pli/siam` when it is installed, else `/pli/ms`; the segmented Thai translations keep `/pli/ms`. The Repeat-Pāli arrangement repeats whichever Pāli column is first, `siam` included, so `siam` is not excluded there.
7. **Reporting upstream.** Where do the SuttaCentral `sya` disagreements go: an issue on `suttacentral/sc-data`, or a message to the maintainers? The report format may follow that.
8. ~~Edition dropdown and `siam` twins.~~ Settled in review: Siam Rath gets its own checkbox only. The dropdown, `PaliEditionPreference`, the API's `pali_edition` values and `pali_edition_twins` are unchanged, and a `siam` record is never a twin (items 45–46).
9. ~~Reclaiming space after removal.~~ Settled in review: `VACUUM` at the next start, behind a marker and a free-space check (item 29).
10. ~~The commentary search option.~~ Settled in review: both commentary options cover every commentary, the Thai one included, and are relabelled "Commentaries in Search" / "Commentaries in Translations" (item 46b).
11. ~~The alignment tool's name and home.~~ Settled: `thai-tipitaka-parser` in `bootstrap-assets-resources/thai-tipitaka/`, with its own git repo (§4.3a item 18b).
12. **Release with DN and MN only?** The maintainer decides when the release is ready. The description line (item 24) names the collections by short labels ("DN, MN"), so it holds whichever collections a release carries.
