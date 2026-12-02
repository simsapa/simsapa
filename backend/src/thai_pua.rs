//! The Thai private-use glyph variants and the standard character each one
//! draws.
//!
//! Old Thai fonts (the legacy Windows layout, such as Tahoma) put shifted or
//! tail-less forms of some Thai characters at U+F700–U+F71A, and text typed
//! with them keeps those code points. Two users read this one table:
//!
//! - the Thai analyzers' fold (`search::thai_fold`), so that a search finds
//!   the text whichever form it holds; the table is part of the `th_seg2_*`
//!   / `pli_thai2_*` analyzers and is pinned there
//!   (`test_thai_pua_fold_table_is_pinned`): a change needs new analyzer
//!   names (docs/thai-tipitaka-bundle.md §8);
//! - the alignment tool, which maps the glyphs in the D-tipitaka dumps as an
//!   encoding normalization, so the reader shows the right letter
//!   (docs/thai-tipitaka-bundle.md §1).
//!
//! **This file must stay std-only.** The alignment tool
//! (`bootstrap-assets-resources/thai-tipitaka/thai-tipitaka-parser`) includes
//! it with `#[path]`, as it does `thai_pali.rs`.

/// Every entry is a positional variant of exactly one character: a consonant
/// without its lower tail, or a mark shifted left or lowered.
pub const THAI_PUA_FOLDS: &[(char, char)] = &[
    ('\u{F700}', '\u{0E10}'), // ฐ without its tail
    ('\u{F701}', '\u{0E34}'), // sara i, left
    ('\u{F702}', '\u{0E35}'), // sara ii, left
    ('\u{F703}', '\u{0E36}'), // sara ue, left
    ('\u{F704}', '\u{0E37}'), // sara uee, left
    ('\u{F705}', '\u{0E48}'), // mai ek, low left
    ('\u{F706}', '\u{0E49}'), // mai tho, low left
    ('\u{F707}', '\u{0E4A}'), // mai tri, low left
    ('\u{F708}', '\u{0E4B}'), // mai chattawa, low left
    ('\u{F709}', '\u{0E4C}'), // thanthakhat, low left
    ('\u{F70A}', '\u{0E48}'), // mai ek, low
    ('\u{F70B}', '\u{0E49}'), // mai tho, low
    ('\u{F70C}', '\u{0E4A}'), // mai tri, low
    ('\u{F70D}', '\u{0E4B}'), // mai chattawa, low
    ('\u{F70E}', '\u{0E4C}'), // thanthakhat, low
    ('\u{F70F}', '\u{0E0D}'), // ญ without its tail
    ('\u{F710}', '\u{0E31}'), // mai han-akat, left
    ('\u{F711}', '\u{0E4D}'), // nikhahit, left
    ('\u{F712}', '\u{0E47}'), // mai taikhu, left
    ('\u{F713}', '\u{0E48}'), // mai ek, left
    ('\u{F714}', '\u{0E49}'), // mai tho, left
    ('\u{F715}', '\u{0E4A}'), // mai tri, left
    ('\u{F716}', '\u{0E4B}'), // mai chattawa, left
    ('\u{F717}', '\u{0E4C}'), // thanthakhat, left
    ('\u{F718}', '\u{0E38}'), // sara u, low
    ('\u{F719}', '\u{0E39}'), // sara uu, low
    ('\u{F71A}', '\u{0E3A}'), // phinthu, low
];

/// The standard character a private-use glyph variant draws, or `None` for
/// any other character.
pub fn thai_pua_standard(c: char) -> Option<char> {
    if !('\u{F700}'..='\u{F71A}').contains(&c) {
        return None;
    }
    THAI_PUA_FOLDS.iter().find(|(from, _)| *from == c).map(|(_, to)| *to)
}
