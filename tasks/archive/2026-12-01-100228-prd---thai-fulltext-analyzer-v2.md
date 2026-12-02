# PRD: Thai fulltext analyzer v2 (`th_seg2_*`, `pli_thai2_*`)

## 1. Introduction / Overview

Fulltext search over Thai is decided almost entirely by the analyzers that
turn text into index tokens. The current ones (`th_seg1_*` for Thai,
`pli_thai1_*` for Siam Rath Pāli in Thai script; see
`docs/thai-tipitaka-bundle.md` §8) segment Thai well, but a review of the
indexed data (2026-12-01) found five places where a Thai user's search misses
text it should find:

1. **Words inside compounds are not found.** newmm keeps dictionary compounds
   whole, so `สติ` does not find `มีสติ` or `สัมมาสติ`, and `ทุกข์` does not
   find `เป็นทุกข์`.
2. **Character variants in the source text do not match what users type.**
   The Mahamakut text writes `ฐ` as a private-use glyph (U+F700), some texts
   write `ำ` as `ํา`, the texts use Thai digits where users type Arabic ones.
3. **Thai dictionaries and library books still use the legacy `th_stem`**,
   which drops almost every Thai phrase (§8 of the doc).
4. **Siam Rath Pāli has no stemmer, and a query without phinthu finds
   nothing**, so `ปฏิจฺจสมุปฺปาท` finds 0 documents in Fulltext against 4 in
   Contains.
5. **Pāli quoted inside Thai text is cut into fragments** by the Thai word
   segmenter (`ธมฺมจกฺกปวตฺตนสุตฺต` → `ธม·ฺมจกฺกปวตฺตน·สุต·ฺต`).

**Goal:** a new analyzer version that fixes all five for Thai-script queries,
ships as one index change, and keeps every rule of §8.3 (an analyzer name never
changes behaviour; query and index use the same analyzer).

## 2. Goals

1. Recall for words inside compounds: on the review's query list (§8 below),
   the occurrences found by Fulltext rise from "whole token only" to include
   compound parts, while documents where the query word is a whole word still
   rank above documents where it is only part of a compound.
2. Zero misses caused by the character variants listed in FR-2 (each one
   tested by a pair "variant in text, standard form in query" and the
   reverse).
3. Fulltext over a Thai dictionary or Thai library book finds a Thai phrase
   query (today it finds almost nothing).
4. Siam Rath: an inflected form is found from another form of the same stem,
   and a query typed without phinthu finds the text written with it.
5. Every Thai-script search finds the expected words whether or not the user
   types the phinthu: in Siam Rath, in the Pāli quotes of the Mahamakut
   commentary, and in the Thai texts.
6. The measurement method of §8.1 still reports **0 "aligned, different
   tokens"** for the new analyzers (no context-dependent splits).

## 3. User Stories

- As a Thai reader, I search `สติ` and also get the passages about `มีสติ`
  and `สัมมาสติ`, with the passages where `สติ` stands alone listed first.
- As a Thai reader, I search `ปฐมฌาน` or `ทิฏฐิ` and the Mahamakut commentary
  is in the results, although its source writes `ฐ` with a private-use glyph.
- As a Thai reader, I type `กำหนดรู้` and also find the texts that store it
  as `กําหนดรู้`.
- As a Thai reader, I type `อริยสัจ 4` and find `อริยสัจ ๔`.
- As a user who imported a Thai EPUB or Thai StarDict dictionary, Fulltext
  search finds words and phrases in it.
- As a Thai monk reading Pāli in Thai script, I search `ปฏิจฺจสมุปฺปาท` and
  find `ปฏิจฺจสมุปฺปาโท` and `ปฏิจฺจสมุปฺปาทํ` in Siam Rath, and the
  Mahamakut commentary's Pāli quotes of it.
- As a Thai user, I type Pāli in Thai script without the phinthu, because it
  is awkward to type (`ปฏิจจสมุปปาท`, `ภิกขุ`), and I get the same results as
  with it.

## 4. Functional Requirements

### FR-1 Compound parts (Thai, `th_seg2_*`)

1.1. The `content` analyzer (`th_seg2_stem`) must split each newmm token into
     smaller dictionary words when the token is fully covered by them
     (`มีสติ` → `มี`·`สติ`, `ปรินิพพาน` → `ปริ`·`นิพพาน`), and emit the
     smaller words as consecutive tokens instead of the compound. A token not
     fully covered (`ตาม`, `เมตตา`, `อนัตตา`) stays whole.
1.2. The split of a token must depend only on the token, never on its
     neighbours, so the query and the text always split a word the same way.
1.3. The `content_exact` analyzer (`th_seg2_normalize`) must keep newmm's
     whole words (no compound splitting), so the existing ×2 boost on
     `content_exact` ranks whole-word matches above compound-part matches.
1.4. The splitting rule (chosen by spike S-1, settled 2026-12-01):
     **`min3-rec` with two lists.** A newmm word is split into the fewest
     dictionary words of at least 3 chars (code points, marks included),
     and each part is split again the same way until no part splits. The
     recursion makes the split context-independent (FR-1.2): every rule
     without it had "aligned, different" tokens (fewest parts 11 207,
     min. 3 chars 8), because a word typed alone was split while the same
     word inside a compound was not split again (`ธรรม` alone → `ธร·รม`,
     inside `ธรรมวินัย` → `ธรรม·วินัย`).
     - **Never a part:** `ประ`, `เกีย`, `อันต`, `เณร` (a bound prefix or
       syllable: `ประการ` stays whole, so `การ` does not find it; `รติ`
       does not find `เกียรติ`).
     - **Allowed short parts:** `มี`, `ผล`, `บท`, `ภพ` (`มีสติ` →
       `มี·สติ`, `อรหัตผล`, `สิกขาบท`, `กามภพ`). A short part is listed
       only when allowing it splits nothing else: the fewest-parts tiling
       re-tiles other words too (`มา` would give `อุป·มา`, `ทำ` `ทำ·ลาย`,
       `ตา` `อัต·ตา`).
     Measured (Royal, MCU, Mahamakut, SuttaCentral `siam_rath`; 59
     queries): 7 450 distinct words split; 0 aligned, different; 0 wrong
     hits of the hand list; docs found 34 201 (v1 31 761, Contains 39 709);
     `สติ` 835 / 899 docs (v1 517), `ทุกข์`, `นิพพาน`, `สมาธิ` = Contains;
     top 10 of all 11 compound-part queries led by whole words. Not taken:
     splitting to the fewest dictionary words of any length, which cuts
     10 560 words, mostly simple words into syllable entries of
     `words_th.txt` (`เหตุ` → `เห·ตุ`, `อานนท์` → `อา·นนท์`); a 4-char
     minimum, which leaves `สติ`, `นิพพาน` at v1 recall. The rule and its
     numbers go into `docs/thai-tipitaka-bundle.md` §8.
1.5. The title analyzer (`th_seg2_fold`) uses the same rule as `content`.

### FR-2 Character variant folding (Thai and Siam Rath)

2.1. Before segmentation, the new analyzers must fold, in both the index and
     the query (the same analyzer does both):
     - U+F700 (private-use `ฐ` without its tail) → `ฐ` (U+0E10), and the
       other Thai private-use glyph variants in U+F700–U+F71A that map to a
       single standard Thai character (the list is fixed in code and
       versioned with the analyzer);
     - `ํา` (U+0E4D U+0E32) → `ำ` (U+0E33) in Thai text (in `th_seg2_*` only:
       in Thai-script Pāli it does not occur as a pair);
     - Thai digits `๐`–`๙` → `0`–`9`;
     - a tone mark (U+0E48–U+0E4B) written before an upper vowel
       (U+0E31, U+0E34–U+0E37, U+0E47) or a lower vowel (U+0E38, U+0E39) →
       the vowel first, then the tone mark;
     - the same combining mark written twice in a row → once;
     - phinthu (U+0E3A) removed, in the `content` analyzers only
       (`th_seg2_stem`, and `pli_thai2_stem` as FR-5.5 does); the
       `content_exact` analyzers keep it (FR-5.4, FR-6.2).
2.2. Folding must never change the stored text, the displayed text, or
     `content_plain`. Snippet and highlight offsets must point into the
     original text, so a fold that changes length (`ํา` → `ำ`, Thai digit →
     ASCII digit) must keep a map from folded to original byte offsets.
2.3. Unit tests for each fold: the variant in the text found by the standard
     form in the query, and the reverse.

### FR-3 The private-use `ฐ` in the source (thai-tipitaka-parser)

3.1. `thai-tipitaka-parser` (`bootstrap-assets-resources/thai-tipitaka/`)
     must map U+F700 to `ฐ`, and every other Thai private-use glyph variant it
     finds, as an encoding normalization (the same category as joining
     line-broken words, not a text repair), so the reader shows the right
     letter.
3.2. The alignment report must list each mapped character with its count per
     edition and volume, kept verbatim in the report's source-issues section.
3.3. The defect is also reported upstream to kit119/D-tipitaka.
3.4. Document the mapping in `docs/thai-tipitaka-bundle.md` §1 (the source
     rules) and in the parser's own `docs/`.
3.5. The analyzer fold (FR-2) stays even after the parser maps the glyph:
     it covers user-imported books and dictionaries.

### FR-4 Thai dictionaries and library books

4.1. `build_dict_schema()` and `build_library_schema()` must take their
     analyzers from the same kind of per-language analyzer set as the sutta
     schema, so `th` gets `th_seg2_*` (other languages keep `{lang}_*`).
4.2. `th_stem` / `th_normalize` stay registered on every index (an index
     built by an older version names them).
4.3. Every place that needs a dictionary or library index's analyzer name
     reads it from the schema (`field_tokenizer_name()`), as the sutta
     indexes already do.
4.4. Only `content` and `content_exact` change. The dictionary `word` /
     `synonyms` fields and the library `title` / `book_title` / `author`
     fields stay `simple_fold`: Fulltext queries only `content` and
     `content_exact`.

### FR-5 Siam Rath Pāli (`pli_thai2_*`)

5.1. The `content` analyzer (`pli_thai2_stem`) must find other inflected
     forms of the same stem (`ปฏิจฺจสมุปฺปาท` finds `ปฏิจฺจสมุปฺปาโท`,
     `ปฏิจฺจสมุปฺปาทํ`).
5.2. It must be phinthu-insensitive: a query written without phinthu
     (`ปฏิจจสมุปปาท`) finds text written with it, and the reverse. This is a
     hard requirement: if no S-2 candidate gives both stemming and phinthu
     insensitivity, phinthu insensitivity wins, and stemming is done only as
     far as it can be without breaking it.
5.3. **A Roman-script query must not match Siam Rath.** Thai users search in
     Thai script; a Roman query that found the Thai-script copies would show
     the same sutta twice. The `content` analyzer drops every token that
     holds a Latin letter (checked on the token before romanization). Digits
     are kept, so `4` still finds `๔` (FR-2). A query with only Roman words
     then gives Tantivy no term for `content`; the parser turns that into an
     `EmptyQuery`, and as the required clause it matches nothing (checked in
     the Tantivy 0.25 and 0.27 source). `include_siam_mula` and its default stay as
     they are.
5.4. The `content_exact` analyzer (`pli_thai2_normalize`) keeps the Thai
     tokens exactly as written (with phinthu), after FR-2 folding, so exact
     forms rank first.
5.5. The mechanism (chosen by spike S-2, settled 2026-12-01): **candidate
     E.** Phinthu removed → `thai_pali_to_roman()` → lowercase, niggahita
     normalized → a skeleton fold of the romanization → ASCII folding → the
     Pāli Snowball stemmer. The skeleton fold undoes the inherent `a` that a
     missing phinthu leaves inside a cluster, as far as the letters show it:
     a short `a` between a consonant and the same consonant (or its
     aspirate) is dropped, and between a nasal and a stop of its own class;
     `ṁ` before a stop becomes that class's nasal (`saṁkhāra` = `saṅkhāra`).
     It runs before ASCII folding, so a written `ā` is never dropped and
     `n ñ ṇ ṅ` stay apart. Measured on the 52-word Pāli list (186 Siam Rath
     records): docs found 2 591 (v1 783; phinthu kept, no fold 2 625),
     Contains 2 986; the phinthu-less spelling finds the same docs for
     52 / 52; `ปฏิจฺจสมุปฺปาท` 4 / 4 (v1 0). It joins 178 pairs of words
     that the stemmer alone keeps apart (116 right, 62 wrong, all
     hand-marked): the wrong ones are words whose phinthu-less spelling is
     another word (`อุปปชฺชติ` "is reborn" / `อุปฺปชฺชติ` "arises",
     `เทวา` / `เทฺว`), accepted by FR-5.2. Not taken: phinthu kept
     (18 / 52 the same without phinthu), phinthu removed without the fold
     (the stemmer reads `-ssa` as `-sasa`: `อนาถปิณฺฑิก` 2 / 76), the fold
     after the stemmer (fails on inflected forms typed without phinthu),
     and the same fold after ASCII folding (225 joins, about 45 % wrong:
     `ปชานาติ` = `ปชาติ`).
5.6. Thai orthography of Pāli words (`ปฏิจจสมุปบาท`, `ธรรม` for `ธมฺม`) is
     not matched to Pāli orthography (Non-Goals).

### FR-6 Pāli inside Thai text, with or without phinthu

Users often leave out the phinthu (ฺ, U+0E3A) when they type Pāli in Thai
script. A search must find the expected words either way.

6.1. **`content` (`th_seg2_stem`, the required field) is phinthu-insensitive.**
     It removes every phinthu before segmentation, in the text and in the
     query alike (it is part of the FR-2 fold). `ปฏิจฺจสมุปฺปาท` and
     `ปฏิจจสมุปปาท` then become the same string, are split the same way, and
     find the same passages. This holds for the Pāli quotes in the Mahamakut
     commentary and for the occasional Pāli word in the other Thai texts.
6.2. **`content_exact` (`th_seg2_normalize`, boosted) keeps the phinthu.** A
     whitespace-separated word that holds a phinthu, or a niggahita (U+0E4D)
     not followed by `า`, does not go through newmm: it is one whole token,
     with FR-2 folding but phinthu kept. A query typed with phinthu therefore
     ranks the exact spelling first; a query without phinthu still finds it
     through `content`.
6.3. The Thai words around a Pāli word are segmented as before. A
     whitespace-separated chunk that joins a Pāli word to Thai words without a
     space (`คำว่าภิกฺขเว`) is one whole token in `content_exact`, so its Thai
     words are found only through `content` (settled 2026-12-01: Mahamakut
     has 1 725 such chunks; cutting the Pāli run out at newmm boundaries was
     measured and is not needed, since `content` has no Pāli term for it).
     A chunk over 150 bytes is dropped from `content_exact` (37, all of this
     kind); its words stay in `content`.
6.4. Spike S-1 also measures, for the Pāli quotes in Mahamakut, that a
     phinthu-less query finds the same documents as the query with phinthu,
     and lists any Thai word that removing the phinthu merges with another
     (Thai texts use it rarely: Royal 16, MCU 6 occurrences).
6.5. Stemming of the Pāli quotes inside Thai text is not required. `content`
     treats them as Thai after the phinthu is removed, so an inflected form
     (`ปฏิจฺจสมุปฺปาโท`) is found by its own spelling, not by its stem.
     Settled 2026-12-01, after two alternatives were measured. A Siam Rath
     term stacked on the Thai tokens in `content` cannot work: Tantivy's
     query parser requires every token of a query word, stacked ones
     included (`generate_literals_for_str()`), so the query would find no
     other inflection and no text written without phinthu. The terms in a
     field of their own, OR-ed with `content`, would find more (Mahamakut,
     52 Pāli queries: docs found 2 731 → 2 994, missed against Contains
     467 → 404) at the cost of a schema, searcher, highlighting and debug
     report change; not taken.

### FR-7 Versioning and rollout

7.1. All changes ship as one analyzer version: `th_seg2_stem`,
     `th_seg2_normalize`, `th_seg2_fold`, `pli_thai2_stem`,
     `pli_thai2_normalize` (unless Open Question 1 decides otherwise).
     `analyzer_set_for_target()` returns them for `th`, `th.thai_tipitaka`
     and `pli.thai_tipitaka`.
7.2. The `th_seg1_*`, `pli_thai1_*`, `th_stem` and `th_normalize` names stay
     registered on every index.
7.3. The decompounding data (the two lists of FR-1.4) is pinned the same
     way as the word lists (`test_thai_word_lists_are_pinned`).
7.4. Bump `INDEX_VERSION` in `backend/src/search/indexer.rs` in the same
     commit as the schema change (rule in
     `docs/fulltext-index-storage-and-file-locking.md`): the app then offers a
     rebuild, which re-indexes user-imported Thai books and dictionaries. The
     sutta indexes come with the new database download. No other migration.
7.5. Re-bootstrap the Thai bundle and `suttas_lang_th` (index folders
     `th`, `th.thai_tipitaka`, `pli.thai_tipitaka`) with the new parser
     output (FR-3) and analyzers.

### FR-8 Debug report

8.1. The query-syntax debug report (`debug_query`) must show, for Thai, the
     folded text and the tokens of both fields, so a user or developer can see
     why a word matched as a compound part.

## 5. Non-Goals (Out of Scope)

- Roman-script queries finding Thai-script texts (Siam Rath or Pāli quotes in
  Thai texts).
- Matching Thai orthography of Pāli loanwords to Pāli orthography
  (`ปฏิจจสมุปบาท` ↔ `ปฏิจฺจสมุปฺปาท`, `ธรรม` ↔ `ธมฺม`).
- Stemming the Pāli quotes inside Thai texts (FR-6.5).
- A Thai stemmer or a Thai stop-word list.
- Changes to Contains search (FTS5 trigram) or Title search.
- Repairs of other D-tipitaka defects (stray letters and so on, §6.2 of the
  doc). FR-3 maps glyph encodings only.
- Changes to the "Siam Rath Mūla in Search" option or its default.

## 6. Design Considerations

No UI change. Results change in order (whole-word matches first) and in
count. The debug report (FR-8) is the only visible addition.

## 7. Technical Considerations

### Prerequisite: Tantivy 0.25 → 0.27

The work starts by upgrading `tantivy` from 0.25.0 to 0.27.0 (the latest
release; MSRV 1.88, the toolchain here is 1.96), as its own change with no
analyzer change, so a regression can be told apart from the Thai work. What
the 0.26 and 0.27 changelogs mean for this app, checked against the crate
source:

- **Index format unchanged**: `INDEX_FORMAT_VERSION` is 7 in 0.25 and 0.27
  (oldest supported 4), so an index built by 0.25 opens in 0.27. The upgrade
  alone needs no re-index and no `INDEX_VERSION` bump.
- **Breaking changes that touch the app:** the `Directory` trait and
  `TopDocs`. 0.27's `WritePtr` is
  `BufWriter<Box<dyn TerminatingWrite + Send + Sync>>` and writers need only
  `terminate()`. `LenientLockMmapDirectory`
  (`backend/src/search/lenient_directory.rs`) delegates `open_write()` to the
  inner `MmapDirectory` and the trait's method set is unchanged; it compiled
  as is, and its tests pass. `TopDocs::with_limit(n)` is no longer a
  `Collector` by itself: it needs `.order_by_score()` (same order, descending
  score, ties by doc id; found by the compiler, six call sites). The app uses none of the other breaking
  items (`set_fast`, `BooleanWeight::new`, aggregations, `SegmentComponent`);
  its one `FieldType` match (`field_tokenizer_name()`) has a `_` arm, so the
  new `TieBreaker` / `Custom` variants need nothing.
- **Lock sites unchanged:** the wrapper exists for Tantivy's two lock sites
  (`docs/fulltext-index-storage-and-file-locking.md` §2). In 0.27 they are
  the same, with the same error mapping: `META_LOCK` in `reader/mod.rs:204`
  (blocking, errno kept) and `INDEX_WRITER_LOCK` in `index/index.rs:685`
  (`try_lock_exclusive().map_err(|_| LockBusy)`, errno discarded, now in
  `directory/mmap_directory/mod.rs`). Only the file paths and line numbers in
  the doc change.
- **Query parser:**
  - 0.26 added regex queries to the grammar, off by default. A word written
    `/…/` (slash first and last, then a space or the end) is now parsed as a
    regex and fails with "Regex queries are not allowed", where 0.25 searched
    it as text. `mn1/pli/ms` and other words with inner slashes are unchanged.
    The pattern may hold spaces, so `a / b / c` is a regex too. The parse
    error made the search return 0 hits with no message. Decided (2026-12-01):
    `normalize_fulltext_query()` removes a `/` at a word's edge and keeps one
    inside a word, so these queries find what they found with 0.25.
  - 0.26 removes repeated words from a query (`a a a` = `a`), which changes
    the scores of queries that repeat a word.
  - 0.27 fixes panics, an endless loop and exponential parse times on
    malformed or deeply nested input, which a typed query can be.
- **Search speed:** 0.26–0.27 add top-K pruning (block-max) for conjunctive
  queries, faster intersections, and phrase scorers built lazily inside an
  intersection (`Weight::scorer_danger`). The last helps the phrase queries
  of split compounds (FR-1). The pruning does not apply when the search also
  counts every hit, and `search_single_index()` always does (`TopDocs` with
  `Count`, on every page, for the reported total), so the fulltext search
  gets no top-K pruning; S-1 measures its latency that way.
- **Bug fixes that apply:** the intersection `seek()` fix (0.26, #2812), the
  `vint` and integer overflows on large indexes (0.26), and the I/O error on
  opening the positions file that was ignored (0.27).
- **Default features:** `stemmer` now pulls in `frostem` (replacing
  `rust-stemmers`). The app uses its own Snowball stemmers (`crate::snowball`),
  not Tantivy's; Tantivy's feature only registers its built-in `en_stem`,
  which `register_tokenizers()` replaces for every index. Turning the default
  features off and listing `mmap`, `lz4-compression` and
  `columnar-zstd-compression` would drop `frostem` from the binary; this is
  optional and measured (Android `.so` size) in the upgrade task.
- **New API:** `Snippet::fragment_range()` (0.27), the snippet's range in
  the document text. Not required by this PRD.
- `info!` logs are now `debug!` in Tantivy: fewer Tantivy lines in `log.txt`.

### Code

- `backend/src/search/thai_segmenter.rs`: the newmm tokenizer; add the
  folding pre-pass with an offset map, the Pāli-word routing (FR-6) and the
  decompounding step.
- `backend/src/search/tokenizer.rs`: register the new names; extend the
  analyzer set to dictionary and library schemas.
- `backend/src/search/schema.rs`: `build_dict_schema()`,
  `build_library_schema()`.
- `backend/src/search/searcher.rs`: `field_tokenizer_name()` for every index
  type; `debug_query`.
- `backend/src/thai_pali.rs`: `thai_pali_to_roman()` may be used by FR-5/FR-6.
  It has one copy, shared with the parser by `#[path]`, and must stay
  std-only. Never add a source correction to it.
- `thai-tipitaka-parser` (its own repo): FR-3.

### Offsets

Folding before segmentation changes byte lengths. newmm segments the folded
text; each token's `offset_from` / `offset_to` must be mapped back to the
original text, or snippets and highlights shift. Test with a text that has a
`ํา` and a Thai digit before the hit.

### How Tantivy parses the query (checked in the 0.25 and 0.27 source)

- The query parser splits the query at whitespace and gives each word to the
  field's analyzer. A word that gives several tokens becomes a
  `PhraseQuery` over their positions (`generate_literals_for_str()`); the
  fields have positions. A word typed without spaces, `ข้าพเจ้าได้สดับ`, is
  therefore a phrase, and words separated by spaces are joined with OR (the
  parser's default, unchanged).
- A word that gives no token is removed from the query (`trim_ast()`); a
  query left with nothing is an `EmptyQuery`, which matches nothing. FR-5.3
  relies on this. A Roman word that was marked required (`+word`) is removed
  too, so the rest of the query still runs.
- The Pāli-word detection of FR-6.2 uses whitespace-separated chunks. The
  query parser gives the analyzer the same whitespace-separated words, so the
  text and the query are cut the same way.

### Upgrades and old indexes

- A release upgrade with a database download deletes the whole `index/`
  folder (`check_delete_files_for_upgrade()`, `backend/src/lib.rs`), and the
  download brings a new one. The user's dictionaries are restored with
  `indexed_at = NULL` and indexed again by the startup reconciliation pass
  (`dict_index_reconcile.rs`) into the new folder, so with v2 schemas they get
  v2 analyzers. No migration code is needed for this path.
- An install that keeps its `index/` folder (a beta build, or a pre-release
  build with `th_seg1`) can still hold a `th` dictionary or library folder
  with old analyzers. Today `build_library_index()` on such a folder fails
  with a Tantivy schema error (it opens it with a different schema), so the
  import of a Thai book would fail to index. Task 7 covers it. The
  `INDEX_VERSION` bump makes the app offer a rebuild, but the user can decline.

### Performance

- Fold: one pass over each text and query, copying only when a character
  folds; negligible beside newmm.
- Splitting: a dynamic program over each token (at most 50 characters) with
  dictionary lookups. Reuse the existing word set; never build a second
  newmm trie (the lists are 1.5 MB). Measure the index build time against v1
  in S-1 (v1: 0.2–0.3 s for Royal).
- Index size: the `content` field gets more postings for short words (about
  a quarter of the tokens split into two or more). Measure the size against
  v1 (4.3–4.5 MB for Royal).
- Query time: a split query is a phrase over frequent words (`มี`·`สติ`).
  Tantivy intersects starting from the rarest term, so it should stay fast;
  S-1 measures the latency of the slowest queries on the full `th` folders.
- Token length: `RemoveLongFilter(150)` runs after splitting. A whole Pāli
  word in `content_exact` over 50 characters would be dropped; S-1 counts
  them.

### Decompounding and positions

FR-1 replaces a compound with its parts as consecutive positions (no tokens
stacked at one position), so Tantivy phrase queries keep working unchanged. A
query word that is itself a compound splits the same way, so a phrase query
for `มีสติ` matches both `มีสติ` and `มี สติ`.

### Spike S-1: choosing the split rule (run 2026-12-01; result in FR-1.4)

Index Royal, MCU, Mahamakut and SuttaCentral `siam_rath` with each candidate
of FR-1.4. Run the §8.1 query list plus the compound parts found in the
review (`สติ`, `ทุกข์`, `ธรรม`, `นิพพาน`, `ฌาน`, `สมาธิ`, `ศีล`, `กาม`,
`รูป`, `จิต`, `ตา`). For each candidate, report:
- occurrences and documents found, against Contains;
- **wrong hits**: occurrences where the query is a part of a word with another
  meaning, classified from a hand-reviewed list (`ธรรม` in `ธรรมดา`, `ตา` in
  `อัตตา` / `ตาม`);
- "aligned, different tokens" (must be 0);
- whether the top 10 results for each query start with whole-word matches.

### Spike S-2: Siam Rath stemming and phinthu (run 2026-12-01; result in FR-5.5)

Candidates for FR-5:
- **A.** Romanize the token (`thai_pali_to_roman()`) → the Pāli normalizer
  and stemmer (as `pli_stem`), and drop tokens that had no Thai script
  (FR-5.3). Stems, but is phinthu-sensitive.
- **B.** Strip phinthu, then A. Phinthu-insensitive; check whether the
  stemmer still finds endings (`-ssa` becomes `-sasa` without phinthu).
- **C.** A, then a skeleton fold of the romanized stem (drop the vowel `a`
  between two identical consonants, …), applied to both sides.
- **D.** B with the skeleton fold before the stemmer (added during the
  spike).
- **E.** D with the fold before ASCII folding (added after the review of
  D's joins; chosen).

For each, measure on Siam Rath: documents found against Contains for the
§8.1 list in Siam Rath spelling and for a phinthu-less spelling of each, and
wrong merges of different words (from a sample of 200 merged token pairs).
Check also that a Roman query returns no Siam Rath result, and that a query
mixing Thai and Roman words is handled (the Roman words drop out).

### Measured baseline (2026-12-01, dist database)

Occurrences in Royal + SuttaCentral `siam_rath`, as a whole token / inside a
longer token, with `th_seg1`:

| Query | Whole token | Inside a compound | Main compounds |
|---|---|---|---|
| สติ | 871 | 1 721 | มีสติ 785, สติปัฏฐาน 353, สัมมาสติ 72 |
| ทุกข์ | 2 874 | 2 237 | เป็นทุกข์ 1 316, ความทุกข์ 229 |
| ธรรม | 14 813 | 7 979 | ธรรมวินัย 2 163, เป็นธรรม 1 253, เป็นธรรมดา 1 315 |
| นิพพาน | 995 | 492 | ปรินิพพาน 492 |
| ฌาน | 1 646 | 293 | ปฐมฌาน 267 |
| ตา | 563 | 9 574 | ตาม 2 230, ตาย 1 713, อัตตา 874 |

Plain dictionary splitting (candidate 1 of FR-1.4) splits 24.1 % of tokens
(6 357 of 12 173 distinct). Examples: `มีสติ` → มี·สติ, `ธรรมดา` → ธรรม·ดา
(wrong hit), `อัตตา` → อัต·ตา (wrong hit), `ตาม`, `เมตตา`, `อนัตตา` stay
whole.

Character variants (occurrences / documents):

| Variant | Where |
|---|---|
| U+F700 (`ฐ`) | mbu 828 occurrences in 134 docs: ปฐม, ปฐวี, ฐาน, ทิฏฺฐิ, อฏฺฐ, ติฏฺฐติ |
| `ํา` for `ำ` | mbu 30, Jayasāro 195, Dhīranandī 14 |
| Thai digits | every source (Royal 10 443) |
| tone mark before upper vowel | royal 1, mcu 1, mbu 3 |
| doubled mark | mbu 15, mcu 1, Jayasāro 1 |
| phinthu in Thai text | mbu 16 960 (the commentary's Pāli quotes) |

### Testing

- Unit tests per fold, per routing case, per split; pinned-list test for any
  new list.
- `test_every_index_registers_the_versioned_and_legacy_names` extended with
  the new names.
- A real-data test (against the dist database, read-only) that runs the
  query list and asserts the S-1 / S-2 outcomes, so a later change that loses
  recall fails.
- A test that a Thai dictionary and a Thai library index use `th_seg2_*`.

### Docs

- `docs/thai-tipitaka-bundle.md` §7, §8 (new analyzers, measurements, the
  chosen rules), §1 (FR-3).
- `docs/fulltext-index-storage-and-file-locking.md`: the `INDEX_VERSION`
  bump.
- `docs/README.md` and `CLAUDE.md` if a rule changes; `PROJECT_MAP.md` for new
  files.

## 8. Success Metrics

- S-1's chosen rule: documents found for the compound-part queries are within
  5 % of Contains (excluding the wrong hits), with the top 10 results of each
  query led by whole-word matches. Wrong hits are listed in the doc.
- No private-use glyph is left in the Mahamakut text after FR-3, and
  `ปฐมฌาน`, `ทิฏฐิ` find every Mahamakut document Contains finds for the
  standard spelling. `ฐาน` finds every Mahamakut document where it is a word
  or a compound part the split rule cuts out (138 of the 229 Contains finds,
  measured 2026-12-01); Contains also finds it inside other words (`ฐานะ`,
  `สติปัฏฐาน`, `อธิษฐาน`, `หลักฐาน`, `สัณฐาน`), which Fulltext does not
  (reworded by the maintainer, 2026-12-01).
- Siam Rath: `ปฏิจฺจสมุปฺปาท` Fulltext ≥ Contains (today 0 / 4), and its
  phinthu-less spelling returns the same documents.
- For every query in the S-1 / S-2 lists written in Pāli spelling, the
  phinthu-less spelling returns the same documents as the spelling with
  phinthu, in Siam Rath and in Mahamakut.
- A Thai EPUB's Fulltext search finds a Thai phrase it contains.
- 0 "aligned, different tokens" for every new analyzer, on all four Thai
  sources.

## 9. Open Questions

1. **Version names.** `th_seg1_*` / `pli_thai1_*` were added on 2026-11-30
   and are in no release tag. If no beta build was distributed with them,
   the v2 behaviour could replace them under the same names and drop the v1
   code, instead of adding `th_seg2_*` and keeping v1 registered. Was a beta
   build with `th_seg1` distributed? Replacing in place is safe only if no
   index built with v1 can exist: the `INDEX_VERSION` bump offers a rebuild,
   but a user who declines it would keep a v1 index searched with v2 rules,
   and hits would be missed without any error.
   **Answer (maintainer, 2026-12-01):** no. The last published release is
   v1.3.4 (`29e664c0`), which does not contain `fe669c45`; `th_seg1` also
   came after the `v1.4.0-alpha.1` version bump (`b5870f42`). Its Thai
   indexes use `th_stem` / `th_normalize`. Only local development indexes
   (the dist folder) were built with v1.
   **Decided:** new names `th_seg2_*` / `pli_thai2_*`, v1 kept registered
   (FR-7.1 / FR-7.2 as written).
2. S-1 and S-2 results decide FR-1.4 and FR-5.5; the maintainer reviews the
   numbers before the rule is fixed.
   **Settled (maintainer, 2026-12-01):** FR-1.4 `min3-rec` with the two
   lists; FR-5.5 candidate E; FR-6.3 no cut-out; FR-6.5 unchanged.
3. Which other private-use glyph variants (U+F701–U+F71A) does the parser find
   when SN, AN, KN, the Vinaya and the Abhidhamma are aligned? The mapping
   table should cover them before those collections join the bundle.
   **Answer (2026-12-02):** none. A count over every volume of all four
   D-tipitaka 1.2 dumps found only U+F700, 6 811 times, all in `thai_mbu`
   (86 of its 91 volumes); `pali_siam`, `thai_royal` and `thai_mcu` have no
   private-use character. The parser and the analyzers map U+F700–U+F71A.
