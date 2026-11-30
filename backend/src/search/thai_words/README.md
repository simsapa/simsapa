# Thai word lists of the Thai sutta analyzers

The `th_seg1_*` analyzers (`backend/src/search/thai_segmenter.rs`) segment
Thai with `nlpo3`'s newmm and these two word lists, embedded in the binary.

- `words_th.txt`: PyThaiNLP's word list, unchanged. **Never edit it.**
  - Source: <https://github.com/PyThaiNLP/pythainlp/blob/269d0f9e940b71e1f4cfb8913cdef622d3bd378c/pythainlp/corpus/words_th.txt>
    (branch `dev`; the file was last changed in commit `1d330e6f12d827205810bf25853545df33b24f2e`).
  - sha256 `12bf4d04e8d59a8b235eb9e7ac59b18e5f4d56320f25e75e9c9f8f565543b481`, 62 109 lines.
  - Licence: CC0-1.0 (PyThaiNLP `pythainlp/corpus/corpus_license.md`,
    "Dictionaries and Word Lists").
- `simsapa_words_th.txt`: the names and Pāli terms the app adds. Lines
  starting with `#` are comments.

## A changed list is a new analyzer

The index was segmented when it was built, and a query is segmented when it
is run, with the lists in the app. If a list changes under the same analyzer
name, an index built earlier splits some words differently from the query, and
hits are silently missed.

So a change to either file, or to the `nlpo3` version, needs a new analyzer
set (`th_seg2_*`), registered beside `th_seg1_*`, which stays as it is so that
indexes built earlier keep matching. `test_thai_word_lists_are_pinned` holds
the sha256 of both files under `th_seg1` and fails when either changes.
