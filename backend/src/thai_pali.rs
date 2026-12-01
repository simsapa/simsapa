//! Pāli in Thai script (the Siam Rath edition) and its romanization.
//!
//! `thai_pali_to_roman()` is the one romanizer: the alignment tool uses it to
//! match Siam Rath headings to SuttaCentral titles, and the app uses it before
//! a DPD lookup of a word selected on a `/pli/siam` page and to show a
//! `/pli/siam` page romanized (both through `thai_pali_lookup.rs`, which adds
//! the Thai punctuation). The stored text stays in Thai script. See
//! docs/thai-tipitaka-bundle.md §6.2: the rules with examples, the
//! differences from tipitaka-md's Aksharamukha conversion, and the source
//! errors this leaves as they are.
//!
//! **This file must stay std-only.** The alignment tool
//! (`bootstrap-assets-resources/thai-tipitaka/thai-tipitaka-parser`) includes
//! it with `#[path]`, so a `use crate::…` or a dependency here breaks that
//! build. The tool has a test that compiles and runs it.
//!
//! The orthography (cross-checked with Aksharamukha's Thai Pāli scheme):
//!
//! - a consonant carries an inherent `a`;
//! - `ฺ` (phinthu) is the virama: the consonant has no vowel;
//! - `ํ` (nikkhahit) is `ṁ`, `ึ` is `iṁ` and `ำ` is `aṁ`: the app-wide
//!   niggahīta (`consistent_niggahita()`), the form of the DPD headwords, the
//!   stored Roman texts and the indexes. It is written directly because this
//!   file cannot call that helper (std-only, see above). The reference
//!   converters it was cross-checked with (Aksharamukha, and `vidyut-lipi` in
//!   the tool's real-data test) write the IAST `ṃ`; the tool's
//!   `normalize_title()` folds `ṃ` and `ṁ` to `m`, so the comparison does not
//!   depend on the form;
//! - the Thai marks `์` `ั` `ะ` and the tone marks are silent. The Siam Rath
//!   text does not use them in Pāli spelling (it writes `ฺ` and `ํ`, never
//!   `์` or `สังฆ`); in `pali_siam` they occur only as stray characters at
//!   line ends, source defects that the alignment report lists;
//! - `ฎ` is not mapped: it never occurs as a consonant in `pali_siam` (only
//!   as such a stray line-end character), so it is kept as it is;
//! - `อ` is the carrier of an initial vowel (`อิ` = `i`, `เอ` = `e`);
//! - `เ` `โ` `ไ` are written before the syllable's onset, a conjunct onset
//!   included (`เทฺว` = `dve`), and are read after it.

/// The Roman letters of a Thai consonant in Pāli, `อ` being the empty vowel
/// carrier. `None` for a character that is not a Pāli consonant.
fn consonant(c: char) -> Option<&'static str> {
    Some(match c {
        'ก' => "k",
        'ข' => "kh",
        'ค' => "g",
        'ฆ' => "gh",
        'ง' => "ṅ",
        'จ' => "c",
        'ฉ' => "ch",
        'ช' => "j",
        'ฌ' => "jh",
        'ญ' => "ñ",
        'ฏ' => "ṭ",
        'ฐ' => "ṭh",
        'ฑ' => "ḍ",
        'ฒ' => "ḍh",
        'ณ' => "ṇ",
        'ต' => "t",
        'ถ' => "th",
        'ท' => "d",
        'ธ' => "dh",
        'น' => "n",
        'ป' => "p",
        'ผ' => "ph",
        'พ' => "b",
        'ภ' => "bh",
        'ม' => "m",
        'ย' => "y",
        'ร' => "r",
        'ล' => "l",
        'ว' => "v",
        'ส' => "s",
        'ห' => "h",
        'ฬ' => "ḷ",
        'อ' => "",
        _ => return None,
    })
}

/// A vowel sign written after its consonant (above, below or after it).
fn dependent_vowel(c: char) -> Option<&'static str> {
    Some(match c {
        'า' => "ā",
        'ิ' => "i",
        'ี' => "ī",
        'ุ' => "u",
        'ู' => "ū",
        _ => return None,
    })
}

/// A vowel sign written before its syllable's onset.
fn preposed_vowel(c: char) -> Option<&'static str> {
    Some(match c {
        'เ' => "e",
        'โ' => "o",
        'ไ' => "ai",
        _ => return None,
    })
}

const PHINTHU: char = 'ฺ';
const NIKKHAHIT: char = 'ํ';
const SARA_UE: char = 'ึ';
const SARA_AM: char = 'ำ';
/// `ะ` and the Thai tone and length marks carry no sound in Pāli.
fn is_silent_mark(c: char) -> bool {
    matches!(c, 'ะ' | 'ั' | '็' | '่' | '้' | '๊' | '๋' | '์')
}

/// A Thai digit's value.
pub fn thai_digit_value(c: char) -> Option<u32> {
    ('๐'..='๙').contains(&c).then(|| c as u32 - '๐' as u32)
}

/// Thai digits replaced by Arabic ones; every other character is kept.
pub fn thai_digits_to_arabic(s: &str) -> String {
    s.chars()
        .map(|c| match thai_digit_value(c) {
            Some(d) => char::from_digit(d, 10).unwrap_or(c),
            None => c,
        })
        .collect()
}

/// A number written in Thai digits: `535` → `๕๓๕`.
pub fn thai_digits(n: u32) -> String {
    n.to_string()
        .chars()
        .map(|c| match c.to_digit(10) {
            Some(d) => char::from_u32('๐' as u32 + d).unwrap_or(c),
            None => c,
        })
        .collect()
}

/// A number written in Thai or Arabic digits (`๕๓๕`, `535`), or a mix.
pub fn parse_thai_number(s: &str) -> Option<u32> {
    let s = s.trim();
    if s.is_empty() {
        return None;
    }
    let mut n: u32 = 0;
    for c in s.chars() {
        let d = thai_digit_value(c).or_else(|| c.to_digit(10))?;
        n = n.checked_mul(10)?.checked_add(d)?;
    }
    Some(n)
}

/// The marks that follow a consonant, read in any order.
#[derive(Default)]
struct Marks {
    virama: bool,
    vowel: Option<&'static str>,
    niggahita: bool,
    /// `ำ`: `aṁ`.
    am: bool,
}

/// Read the marks after a consonant at `chars[i]`; returns them and the
/// index after them.
fn read_marks(chars: &[char], mut i: usize) -> (Marks, usize) {
    let mut m = Marks::default();
    while i < chars.len() {
        let c = chars[i];
        if c == PHINTHU {
            m.virama = true;
        } else if c == NIKKHAHIT {
            m.niggahita = true;
        } else if c == SARA_UE {
            m.vowel = Some("i");
            m.niggahita = true;
        } else if c == SARA_AM {
            m.am = true;
        } else if let Some(v) = dependent_vowel(c) {
            if m.vowel.is_some() {
                break;
            }
            m.vowel = Some(v);
        } else if !is_silent_mark(c) {
            break;
        }
        i += 1;
    }
    (m, i)
}

/// Romanize Pāli written in Thai script (Siam Rath orthography). Thai digits
/// become Arabic digits; characters outside the script (spaces, punctuation,
/// Roman letters) are kept as they are.
///
/// The niggahīta comes out as `ṁ` (see the module notes). App code that
/// looks a word up calls `thai_pali_lookup::thai_pali_query_to_roman()`,
/// which also converts the Thai punctuation.
///
/// Source errors pass through unchanged (a stray letter, a Latin letter in a
/// Thai word, `อฺ`, Thai prose in the Pāli text): never add a correction
/// here. The rules, the differences from tipitaka-md and the known source
/// errors, with examples: docs/thai-tipitaka-bundle.md §6.2.
pub fn thai_pali_to_roman(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];

        if let Some(pre) = preposed_vowel(c) {
            i += 1;
            // The onset: consonants joined by phinthu, the vowel read after
            // the last of them.
            let mut emitted_onset = false;
            while i < chars.len() {
                let Some(cons) = consonant(chars[i]) else { break };
                let (marks, next) = read_marks(&chars, i + 1);
                let continues = marks.virama
                    && next < chars.len()
                    && consonant(chars[next]).is_some();
                out.push_str(cons);
                i = next;
                if continues {
                    continue;
                }
                out.push_str(pre);
                // A vowel sign after the onset of a pre-posed vowel is a
                // source defect (`เสุํ`, `เพึ`, `เหิ`). It is written out
                // after the pre-posed vowel, as the reference converters do,
                // so that the defect stays visible instead of a letter
                // vanishing.
                if let Some(v) = marks.vowel {
                    out.push_str(v);
                }
                if marks.am {
                    out.push_str("aṁ");
                } else if marks.niggahita {
                    out.push('ṁ');
                }
                emitted_onset = true;
                break;
            }
            if !emitted_onset {
                out.push_str(pre);
            }
            continue;
        }

        if let Some(cons) = consonant(c) {
            let (marks, next) = read_marks(&chars, i + 1);
            out.push_str(cons);
            if marks.am {
                out.push_str("aṁ");
            } else if !marks.virama {
                out.push_str(marks.vowel.unwrap_or("a"));
                if marks.niggahita {
                    out.push('ṁ');
                }
            }
            i = next;
            continue;
        }

        if let Some(d) = thai_digit_value(c) {
            out.push(char::from_digit(d, 10).unwrap_or(c));
        } else if let Some(v) = dependent_vowel(c) {
            out.push_str(v);
        } else if c == NIKKHAHIT {
            out.push('ṁ');
        } else if c == SARA_UE {
            out.push_str("iṁ");
        } else if c == SARA_AM {
            out.push_str("aṁ");
        } else if c == PHINTHU || is_silent_mark(c) {
            // A stray mark with no consonant before it.
        } else {
            out.push(c);
        }
        i += 1;
    }

    out
}

/// Whether the text has any character of the Thai block (U+0E00–U+0E7F).
pub fn has_thai_script(text: &str) -> bool {
    text.chars().any(|c| ('\u{0E00}'..='\u{0E7F}').contains(&c))
}

/// Whether a uid is a Siam Rath Pāli record (`mn1/pli/siam`): Pāli in Thai
/// script. Code that assumes a Pāli record is in Roman script excludes these.
pub fn is_thai_script_pali_uid(uid: &str) -> bool {
    uid.ends_with("/pli/siam")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_thai_pali_to_roman_words() {
        let cases = [
            ("ปุถุชฺชโน", "puthujjano"),
            ("ปฏิจฺจสมุปฺปาโท", "paṭiccasamuppādo"),
            ("สํยุตฺต", "saṁyutta"),
            ("พฺรหฺมชาล", "brahmajāla"),
            ("เมตฺตา", "mettā"),
            ("ไตฺร", "trai"),
            ("เทฺว", "dve"),
            ("เอวํ", "evaṁ"),
            ("เม", "me"),
            ("สุตํ", "sutaṁ"),
            ("เอกํ", "ekaṁ"),
            ("สมยํ", "samayaṁ"),
            ("ภควา", "bhagavā"),
            ("สาวตฺถิยํ", "sāvatthiyaṁ"),
            ("วิหรติ", "viharati"),
            ("เชตวเน", "jetavane"),
            ("อนาถปิณฺฑิกสฺส", "anāthapiṇḍikassa"),
            ("อาราเม", "ārāme"),
            ("ภิกฺขู", "bhikkhū"),
            ("อามนฺเตสิ", "āmantesi"),
            ("ภิกฺขโวติ", "bhikkhavoti"),
            ("ภทนฺเตติ", "bhadanteti"),
            ("มูลปริยายสุตฺตํ", "mūlapariyāyasuttaṁ"),
            ("สพฺพธมฺมมูลปริยายํ", "sabbadhammamūlapariyāyaṁ"),
            ("ญาณ", "ñāṇa"),
            ("ปญฺญา", "paññā"),
            ("วิรุฬฺห", "viruḷha"),
            ("อิติ", "iti"),
            ("อุทาน", "udāna"),
            ("เอตฺถ", "ettha"),
            ("โอโลเกติ", "oloketi"),
            ("เสยฺยถีทํ", "seyyathīdaṁ"),
            ("เปกฺขติ", "pekkhati"),
            ("สงฺฆ", "saṅgha"),
            ("ทิฏฺฐิ", "diṭṭhi"),
            ("วุฑฺฒิ", "vuḍḍhi"),
            ("สิกฺขาปท", "sikkhāpada"),
            ("ปฏิจฺจสมุปฺปาทปจฺจยาการวิภงฺค", "paṭiccasamuppādapaccayākāravibhaṅga"),
            ("กึ", "kiṁ"),
            ("ตสฺมึ", "tasmiṁ"),
        ];
        for (thai, roman) in cases {
            assert_eq!(thai_pali_to_roman(thai), roman, "{thai}");
        }
    }

    #[test]
    fn test_thai_pali_to_roman_phrases_digits_and_other_text() {
        assert_eq!(thai_pali_to_roman("๑๒๓"), "123");
        assert_eq!(thai_pali_to_roman("[๕๓๕]"), "[535]");
        assert_eq!(
            thai_pali_to_roman("เอวํ เม สุตํฯ"),
            "evaṁ me sutaṁฯ"
        );
        assert_eq!(thai_pali_to_roman("abc, ภควา."), "abc, bhagavā.");
        assert_eq!(thai_pali_to_roman(""), "");
        // A stray pre-posed vowel or mark does not panic or vanish wholly.
        assert_eq!(thai_pali_to_roman("เ"), "e");
        assert_eq!(thai_pali_to_roman("ฺ"), "");
    }

    #[test]
    fn test_thai_spelling_marks_and_stray_characters() {
        // Thanthakhat and mai han-akat are silent; Siam Rath has them only
        // as stray line-end characters.
        assert_eq!(thai_pali_to_roman("นิกฺกฑฺฒติ์"), "nikkaḍḍhati");
        assert_eq!(thai_pali_to_roman("เจวั"), "ceva");
        assert_eq!(thai_pali_to_roman("ลาภิมฺหีติ้"), "lābhimhīti");
        // Do chada is not a Pāli consonant in this edition: kept unchanged.
        assert_eq!(thai_pali_to_roman("โสฎ"), "soฎ");
    }

    #[test]
    fn test_vowel_sign_after_a_preposed_vowel_is_kept() {
        // Source defects in Siam Rath MN (vol. 12 p. 329, 419; vol. 13
        // p. 274; vol. 14 p. 74): a second vowel sign on the onset of `เ`.
        // It is written out, as Aksharamukha does, not dropped.
        assert_eq!(thai_pali_to_roman("มารสฺเสุํ"), "mārasseuṁ");
        assert_eq!(thai_pali_to_roman("ปุพฺเพึ"), "pubbeiṁ");
        assert_eq!(thai_pali_to_roman("ปตฺเถุํ"), "pattheuṁ");
        assert_eq!(thai_pali_to_roman("รชนีเยเหิ"), "rajanīyehei");
    }

    #[test]
    fn test_initial_vowel_carrier_inside_a_word() {
        // `อ` inside a compound is the carrier of the next member's initial
        // vowel (Aksharamukha drops the vowel here: `sa ddesaṁ`).
        assert_eq!(thai_pali_to_roman("สอุทฺเทสํ"), "sauddesaṁ");
        assert_eq!(thai_pali_to_roman("สอุปาทานา"), "saupādānā");
        assert_eq!(thai_pali_to_roman("ทีฆอิติ"), "dīghaiti");
    }

    #[test]
    fn test_thai_numbers() {
        assert_eq!(thai_digits_to_arabic("หน้า ๑๒ [๕๓๕]"), "หน้า 12 [535]");
        assert_eq!(parse_thai_number("๕๓๕"), Some(535));
        assert_eq!(parse_thai_number(" 42 "), Some(42));
        assert_eq!(parse_thai_number("๑2"), Some(12));
        assert_eq!(parse_thai_number(""), None);
        assert_eq!(parse_thai_number("๕ก"), None);
        assert_eq!(thai_digits(535), "๕๓๕");
        assert_eq!(thai_digits(0), "๐");
        assert_eq!(parse_thai_number(&thai_digits(1024)), Some(1024));
    }

    #[test]
    fn test_has_thai_script() {
        assert!(has_thai_script("ภควา"));
        assert!(has_thai_script("mn1 ๑"));
        assert!(!has_thai_script("bhagavā"));
    }

    #[test]
    fn test_is_thai_script_pali_uid() {
        assert!(is_thai_script_pali_uid("mn1/pli/siam"));
        assert!(is_thai_script_pali_uid("pli-tv-bu-vb-pj1/pli/siam"));
        assert!(!is_thai_script_pali_uid("mn1/pli/ms"));
        assert!(!is_thai_script_pali_uid("mn1/th/royal"));
        assert!(!is_thai_script_pali_uid("mn1/pli/siamese"));
    }
}
