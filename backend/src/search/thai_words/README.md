# Thai word lists of the Thai analyzers

The Thai analyzers (`backend/src/search/thai_segmenter.rs`) segment Thai with
`nlpo3`'s newmm and the word lists here, embedded in the binary. `th_seg1_*`
and `th_seg2_*` use the same two dictionary lists; `th_seg2_*` also splits
each word into its compound parts with the two split lists.

- `words_th.txt`: PyThaiNLP's word list, unchanged. **Never edit it.**
  - Source: <https://github.com/PyThaiNLP/pythainlp/blob/269d0f9e940b71e1f4cfb8913cdef622d3bd378c/pythainlp/corpus/words_th.txt>
    (branch `dev`; the file was last changed in commit `1d330e6f12d827205810bf25853545df33b24f2e`).
  - sha256 `12bf4d04e8d59a8b235eb9e7ac59b18e5f4d56320f25e75e9c9f8f565543b481`, 62 109 lines.
  - Licence: CC0-1.0 (PyThaiNLP `pythainlp/corpus/corpus_license.md`,
    "Dictionaries and Word Lists").
- `simsapa_words_th.txt`: the names and Pāli terms the app adds. Lines
  starting with `#` are comments.
- `th_seg2_never_part.txt` (`th_seg2` only): dictionary words that are never
  a part of a split, a bound prefix or syllable (`ประ`, so `ประการ` stays whole
  and a query `การ` does not find it; `เกีย`, so `รติ` does not find
  `เกียรติ`).
- `th_seg2_short_parts.txt` (`th_seg2` only): words under 3 chars that may
  still be a part (`มี`, so `มีสติ` → `มี·สติ`). A word is listed only when
  allowing it splits no unrelated word: the fewest-parts tiling re-tiles other
  words too (`มา` would give `อุป·มา`, `ตา` `อัต·ตา`).

The split rule (`th_seg2_split_rule()`, `split_compound_recursive()`): a
newmm word is split into the fewest dictionary words of at least 3 chars
(code points, marks included), with the two lists above, and each part is
split again until no part splits. The measurements behind the rule and the
lists are in docs/thai-tipitaka-bundle.md §8.

## A changed list is a new analyzer

The index was segmented when it was built, and a query is segmented when it
is run, with the lists in the app. If a list changes under the same analyzer
name, an index built earlier splits some words differently from the query, and
hits are silently missed.

So a change to any of these files, to the private-use fold table
(`THAI_PUA_FOLDS` in `backend/src/thai_pua.rs`), or to the `nlpo3` version, needs a new
analyzer set (`th_seg3_*`), registered beside the earlier ones, which stay as
they are so that indexes built earlier keep matching.
`test_thai_word_lists_are_pinned` holds the sha256 of every list and fails
when one changes; `test_thai_pua_fold_table_is_pinned` does the same for the
fold table.
