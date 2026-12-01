//! Character folding for the Thai analyzers (`th_seg2_*`, `pli_thai2_*`).
//!
//! Folds the character variants that a Thai text may hold and a user does not
//! type (or the reverse) into one form before segmentation, in the index and
//! the query alike. The folded text is only ever used to make tokens: every
//! token is mapped back to the original text through `FoldedText::to_original`,
//! so stored text, snippets and highlights are unchanged.
//!
//! The folds, applied in this order:
//! 1. a private-use glyph variant (`THAI_PUA_FOLDS`) → its standard character;
//! 2. `ํา` (U+0E4D U+0E32) → `ำ` (U+0E33), only with `fold_sara_am`;
//! 3. Thai digits `๐`–`๙` → `0`–`9`;
//! 4. a tone mark written before an upper or lower vowel → the vowel first;
//! 5. a combining mark repeated directly → once;
//! 6. phinthu (U+0E3A) removed, only with `strip_phinthu`.
//!
//! The table and the rules are part of the analyzers that use them: a change
//! needs a new analyzer version (docs/thai-tipitaka-bundle.md §8).

/// The Thai private-use glyph variants (U+F700–U+F71A, the layout of the
/// legacy Windows Thai fonts such as Tahoma) and the standard character each
/// one draws. Every entry is a positional variant of exactly one character: a
/// consonant without its lower tail, or a mark shifted left or lowered.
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

const NIKHAHIT: char = '\u{0E4D}';
const SARA_AA: char = '\u{0E32}';
const SARA_AM: char = '\u{0E33}';
const PHINTHU: char = '\u{0E3A}';

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FoldOptions {
    /// Remove every phinthu (the `content` analyzers).
    pub strip_phinthu: bool,
    /// Fold `ํา` into `ำ` (the Thai analyzers; it does not occur as a pair in
    /// Thai-script Pāli).
    pub fold_sara_am: bool,
}

/// A folded text and the map back to the text it was folded from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoldedText {
    pub text: String,
    /// `to_original[i]` is the byte offset in the original text of folded byte
    /// `i`, plus one final entry for the end. A range `[a, b)` of the folded
    /// text maps to `[to_original[a], to_original[b])`, which is always on
    /// char boundaries of the original when `a` and `b` are on char
    /// boundaries of the folded text.
    pub to_original: Vec<usize>,
}

impl FoldedText {
    fn identity(text: &str) -> Self {
        FoldedText { text: text.to_string(), to_original: (0..=text.len()).collect() }
    }

    /// The byte range of the original text that the folded range `[a, b)`
    /// was made from.
    pub fn original_range(&self, a: usize, b: usize) -> (usize, usize) {
        (self.to_original[a], self.to_original[b])
    }
}

fn pua_fold(c: char) -> Option<char> {
    THAI_PUA_FOLDS.iter().find(|(from, _)| *from == c).map(|(_, to)| *to)
}

fn is_tone_mark(c: char) -> bool {
    matches!(c, '\u{0E48}'..='\u{0E4B}')
}

fn is_upper_or_lower_vowel(c: char) -> bool {
    matches!(c, '\u{0E31}' | '\u{0E34}'..='\u{0E37}' | '\u{0E47}' | '\u{0E38}' | '\u{0E39}')
}

/// Thai combining marks: vowel signs above and below, tone marks and the
/// other marks that draw on a consonant.
pub(crate) fn is_thai_combining_mark(c: char) -> bool {
    matches!(c, '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}'..='\u{0E4E}')
}

fn thai_digit_value(c: char) -> Option<char> {
    match c {
        '\u{0E50}'..='\u{0E59}' => char::from_digit(c as u32 - 0x0E50, 10),
        _ => None,
    }
}

/// One fold rule: given the chars from the current position, how many chars
/// it consumes and what it writes, or `None` to copy the current char.
type Rule<'r> = &'r dyn Fn(&[char]) -> Option<(usize, String)>;

/// Applies one rule over `input`. `trigger` is true for every char a match
/// can start with: a text without one is returned at once, and a text where
/// the rule never fires is not copied. The output of a replaced group maps to
/// the group's first original byte; a copied char keeps its byte-by-byte map.
fn apply(input: FoldedText, trigger: fn(char) -> bool, rule: Rule) -> FoldedText {
    if !input.text.chars().any(trigger) {
        return input;
    }
    let chars: Vec<(usize, char)> = input.text.char_indices().collect();
    let plain: Vec<char> = chars.iter().map(|&(_, c)| c).collect();

    let mut out: Option<FoldedText> = None;
    let mut i = 0;
    while i < chars.len() {
        if let Some((consumed, replacement)) = rule(&plain[i..]) {
            let o = out.get_or_insert_with(|| {
                let at = chars[i].0;
                FoldedText { text: input.text[..at].to_string(), to_original: input.to_original[..at].to_vec() }
            });
            let origin = input.to_original[chars[i].0];
            o.text.push_str(&replacement);
            o.to_original.extend(std::iter::repeat_n(origin, replacement.len()));
            i += consumed;
        } else {
            if let Some(o) = out.as_mut() {
                let (at, c) = chars[i];
                o.text.push(c);
                o.to_original.extend_from_slice(&input.to_original[at..at + c.len_utf8()]);
            }
            i += 1;
        }
    }

    match out {
        Some(mut o) => {
            o.to_original.push(*input.to_original.last().unwrap_or(&0));
            o
        }
        None => input,
    }
}

/// Folds `text` for the Thai analyzers; see the module comment for the folds.
pub fn thai_fold(text: &str, opts: FoldOptions) -> FoldedText {
    let mut f = FoldedText::identity(text);

    f = apply(f, |c| ('\u{F700}'..='\u{F71A}').contains(&c), &|cs| pua_fold(cs[0]).map(|c| (1, c.to_string())));

    if opts.fold_sara_am {
        f = apply(f, |c| c == NIKHAHIT, &|cs| (cs[0] == NIKHAHIT && cs.get(1) == Some(&SARA_AA)).then(|| (2, SARA_AM.to_string())));
    }

    f = apply(f, |c| thai_digit_value(c).is_some(), &|cs| thai_digit_value(cs[0]).map(|d| (1, d.to_string())));

    f = apply(f, is_tone_mark, &|cs| match cs {
        [tone, vowel, ..] if is_tone_mark(*tone) && is_upper_or_lower_vowel(*vowel) => {
            Some((2, [*vowel, *tone].iter().collect()))
        }
        _ => None,
    });

    f = apply(f, is_thai_combining_mark, &|cs| {
        let c = cs[0];
        if !is_thai_combining_mark(c) {
            return None;
        }
        let run = cs.iter().take_while(|&&x| x == c).count();
        (run > 1).then(|| (run, c.to_string()))
    });

    if opts.strip_phinthu {
        f = apply(f, |c| c == PHINTHU, &|cs| (cs[0] == PHINTHU).then(|| (1, String::new())));
    }

    f
}

#[cfg(test)]
mod tests {
    use super::*;
    use sha2::Digest;

    /// The table is part of the `th_seg2_*` / `pli_thai2_*` analyzers. A
    /// changed table needs new analyzer names, never an edit here
    /// (docs/thai-tipitaka-bundle.md §8).
    #[test]
    fn test_thai_pua_fold_table_is_pinned() {
        let text: String = THAI_PUA_FOLDS.iter().map(|(a, b)| format!("{:04X}>{:04X}\n", *a as u32, *b as u32)).collect();
        let hash: String = sha2::Sha256::digest(text.as_bytes()).iter().map(|b| format!("{:02x}", b)).collect();
        assert_eq!(hash, "75194227f4dd2173921bc79cbd9db1a070c1865dbd05a32c0fa42f51d30e847d", "THAI_PUA_FOLDS changed: add new analyzer names for a new table");
    }

    const CONTENT: FoldOptions = FoldOptions { strip_phinthu: true, fold_sara_am: true };
    const EXACT: FoldOptions = FoldOptions { strip_phinthu: false, fold_sara_am: true };
    const PALI_EXACT: FoldOptions = FoldOptions { strip_phinthu: false, fold_sara_am: false };

    fn fold(text: &str, opts: FoldOptions) -> String {
        thai_fold(text, opts).text
    }

    /// Every fold as a pair: the variant folds to the standard form, and the
    /// standard form is left as it is.
    fn assert_pair(variant: &str, standard: &str, opts: FoldOptions) {
        assert_eq!(fold(variant, opts), standard, "variant {:?}", variant);
        assert_eq!(fold(standard, opts), standard, "standard {:?}", standard);
    }

    #[test]
    fn test_thai_fold_private_use_glyphs() {
        assert_pair("ป\u{F700}ม", "ปฐม", EXACT);
        assert_pair("ทิฏ\u{F700}ิ", "ทิฏฐิ", PALI_EXACT);
        assert_pair("\u{F70F}าณ", "ญาณ", EXACT);
        for &(from, to) in THAI_PUA_FOLDS {
            assert_eq!(fold(&format!("ก{}", from), PALI_EXACT), format!("ก{}", to));
        }
    }

    #[test]
    fn test_thai_pua_table_is_one_to_one_on_its_range() {
        let froms: Vec<u32> = THAI_PUA_FOLDS.iter().map(|&(f, _)| f as u32).collect();
        assert_eq!(froms, (0xF700..=0xF71A).collect::<Vec<u32>>());
        for &(_, to) in THAI_PUA_FOLDS {
            assert!(('\u{0E01}'..='\u{0E5B}').contains(&to), "{:?}", to);
        }
    }

    #[test]
    fn test_thai_fold_sara_am() {
        assert_pair("กําหนด", "กำหนด", EXACT);
        assert_pair("น้ํา", "น้ำ", EXACT);
        // Not in the Thai-script Pāli analyzers.
        assert_eq!(fold("กําหนด", PALI_EXACT), "กําหนด");
        // A niggahita not followed by า is left alone.
        assert_eq!(fold("เอวํ", EXACT), "เอวํ");
    }

    #[test]
    fn test_thai_fold_digits() {
        assert_pair("อริยสัจ ๔", "อริยสัจ 4", EXACT);
        assert_eq!(fold("๐๑๒๓๔๕๖๗๘๙", PALI_EXACT), "0123456789");
    }

    #[test]
    fn test_thai_fold_tone_mark_before_vowel() {
        // ที่ typed tone-first: ท + ่ + ี.
        assert_pair("ท\u{0E48}\u{0E35}", "ที่", EXACT);
        // Before a lower vowel: ปู่ typed as ป + ่ + ู.
        assert_pair("ป\u{0E48}\u{0E39}", "ปู่", EXACT);
        // Before mai han-akat: กั้น typed as ก + ้ + ั + น.
        assert_pair("ก\u{0E49}\u{0E31}น", "กั้น", EXACT);
    }

    #[test]
    fn test_thai_fold_doubled_mark() {
        assert_pair("ก\u{0E34}\u{0E34}น", "กิน", EXACT);
        assert_pair("ก\u{0E48}\u{0E48}\u{0E48}อ", "ก่อ", EXACT);
        // Two different marks stay.
        assert_eq!(fold("ที่", EXACT), "ที่");
    }

    #[test]
    fn test_thai_fold_phinthu_only_when_asked() {
        assert_eq!(fold("ปฏิจฺจ", CONTENT), "ปฏิจจ");
        assert_eq!(fold("ปฏิจจ", CONTENT), "ปฏิจจ");
        assert_eq!(fold("ปฏิจฺจ", EXACT), "ปฏิจฺจ");
        // A doubled phinthu is one phinthu when kept.
        assert_eq!(fold("จฺฺจ", EXACT), "จฺจ");
    }

    #[test]
    fn test_thai_fold_runs_after_a_pua_fold() {
        // A shifted-left mai ek, typed before sara i: fold, then reorder.
        assert_eq!(fold("ก\u{F713}\u{0E34}", EXACT), "ก\u{0E34}\u{0E48}");
        // A low phinthu is removed too.
        assert_eq!(fold("จ\u{F71A}จ", CONTENT), "จจ");
    }

    /// Every char-boundary range of the folded text maps to a char-boundary
    /// range of the original, and the map never goes backwards.
    fn assert_map_is_sound(original: &str, f: &FoldedText) {
        assert_eq!(f.to_original.len(), f.text.len() + 1);
        assert_eq!(*f.to_original.last().unwrap(), original.len());
        assert!(f.to_original.windows(2).all(|w| w[0] <= w[1]), "{:?}", f.to_original);
        for (i, _) in f.text.char_indices() {
            assert!(original.is_char_boundary(f.to_original[i]));
        }
    }

    /// The original text under each folded whitespace-separated word.
    fn original_words<'a>(original: &'a str, f: &FoldedText) -> Vec<&'a str> {
        let mut out = Vec::new();
        let mut start = None;
        for (i, c) in f.text.char_indices().chain(std::iter::once((f.text.len(), ' '))) {
            match (c.is_whitespace(), start) {
                (false, None) => start = Some(i),
                (true, Some(s)) => {
                    let (a, b) = f.original_range(s, i);
                    out.push(&original[a..b]);
                    start = None;
                }
                _ => {}
            }
        }
        out
    }

    #[test]
    fn test_thai_fold_offsets_map_back_to_the_variant_spelling() {
        let original = "กําหนด ๑๒ ป\u{F700}ม";
        let f = thai_fold(original, CONTENT);
        assert_eq!(f.text, "กำหนด 12 ปฐม");
        assert_map_is_sound(original, &f);
        assert_eq!(original_words(original, &f), vec!["กําหนด", "๑๒", "ป\u{F700}ม"]);
    }

    #[test]
    fn test_thai_fold_offsets_at_the_start_and_end() {
        let original = "๔ ปฏิจฺจ ฐ\u{F700}";
        let f = thai_fold(original, CONTENT);
        assert_eq!(f.text, "4 ปฏิจจ ฐฐ");
        assert_map_is_sound(original, &f);
        assert_eq!(original_words(original, &f), vec!["๔", "ปฏิจฺจ", "ฐ\u{F700}"]);

        // A fold that is the whole text.
        let f = thai_fold("ํา", EXACT);
        assert_eq!(f.text, "ำ");
        assert_eq!(f.original_range(0, f.text.len()), (0, "ํา".len()));

        // A removed char at the end: the last word's range still ends at the
        // end of the original.
        let original = "จฺ";
        let f = thai_fold(original, CONTENT);
        assert_eq!(f.text, "จ");
        assert_eq!(f.original_range(0, 3), (0, original.len()));
    }

    #[test]
    fn test_thai_fold_reordered_pair_maps_to_the_pair() {
        let original = "ท\u{0E48}\u{0E35} อยู่";
        let f = thai_fold(original, EXACT);
        assert_map_is_sound(original, &f);
        assert_eq!(original_words(original, &f), vec!["ท\u{0E48}\u{0E35}", "อยู่"]);
    }

    #[test]
    fn test_thai_fold_leaves_plain_text_unchanged_with_an_identity_map() {
        for text in ["", "ข้าพเจ้าได้สดับมาอย่างนี้", "evaṁ me sutaṁ", "ภิกษุ ฯ ภิกษุ ๆ"] {
            let f = thai_fold(text, CONTENT);
            assert_eq!(f.text, text);
            assert_eq!(f.to_original, (0..=text.len()).collect::<Vec<_>>());
        }
    }
}
