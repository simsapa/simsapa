//! Measurement harness for the Thai analyzer v2 spikes (docs/thai-tipitaka-bundle.md §8).
//!
//! **S-1 (Thai, `th_seg2_*`):** every `th` record is folded (private-use
//! glyphs, `ํา`, Thai digits, mark order, phinthu removed), segmented with
//! newmm and its words split with each candidate split rule. For a query list
//! it classifies every occurrence of a query in the text as in §8.1 (aligned
//! with the same tokens, aligned with different tokens, inside a longer
//! token, crossing a boundary), splits the aligned ones into whole-word
//! matches, compound-part matches and wrong hits (`thai_analyzer_bench_wrong_hits.tsv`),
//! and counts the documents found against substring containment. It then
//! builds real Tantivy indexes per candidate (the `th` and `th.thai_tipitaka`
//! folders, and Royal alone) for the build time, the index size, the query
//! latency and the order of the top 10 results (whole-word matches first?).
//!
//! **S-2 (Siam Rath, `pli_thai2_*`):** the index-term candidates A–E of
//! `siam_rath_terms.rs` and the v1 analyzer, over the Siam Rath records:
//! documents found against containment for a Pāli query list with and
//! without phinthu, the different words each candidate merges (a seeded
//! sample for hand review), and Roman-script queries.
//!
//! Reads the database read-only (`mode=ro`). Writes Markdown and TSV files and
//! temporary indexes into `<out-dir>` (use a scratch folder, not the repo):
//!
//!     cd backend && cargo run --release --example thai_analyzer_bench -- \
//!         <appdata.sqlite3> <out-dir> [--s1] [--s2] [--no-index] [--threads <n>]
//!
//! **Mahamakut routing (`--mbu`):** the Pāli quotes of the Mahamakut
//! commentary. A whitespace chunk that holds Thai-script Pāli gives Siam Rath
//! terms (candidate E) besides its Thai-path tokens; a chunk that joins Pāli
//! to Thai words without a space has its Pāli run cut out at the newmm word
//! boundaries. Measures the documents found for the Pāli query list by the
//! Thai tokens alone and by the Thai tokens OR the Pāli terms (a separate
//! field, since Tantivy requires every token of a query word, stacked ones
//! included), with and without phinthu, and lists the runs cut out.
//!
//! With none of `--s1`, `--s2`, `--mbu`, all run. `--no-index` skips the
//! Tantivy indexes (S-1 costs and ranking).

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use diesel::prelude::*;
use diesel::sql_query;
use diesel::sql_types::{Nullable, Text};

use tantivy::collector::{Count, TopDocs};
use tantivy::query::{BooleanQuery, BoostQuery, Occur, Query, QueryParser};
use tantivy::schema::{IndexRecordOption, Schema, TextFieldIndexing, TextOptions, Value, STORED, STRING};
use tantivy::tokenizer::{LowerCaser, RemoveLongFilter, TextAnalyzer, Token, TokenStream, Tokenizer};
use tantivy::{doc, Index, TantivyDocument};

use simsapa_backend::logger;
use simsapa_backend::search::siam_rath_terms::{
    pali_thai_token_a, pali_thai_token_b, pali_thai_token_c, pali_thai_token_d, pali_thai_token_e,
};
use simsapa_backend::search::thai_fold::{thai_fold, FoldOptions};
use simsapa_backend::search::thai_segmenter::{is_thai_script_pali_word, seg1_word_ranges, split_compound, SplitRule};
use simsapa_backend::search::tokenizer::register_tokenizers;
use simsapa_backend::thai_pali::thai_pali_to_roman;

macro_rules! out {
    ($($arg:tt)*) => { logger::write_stdout(format_args!("{}\n", format_args!($($arg)*))) };
}

type AnyResult<T> = Result<T, Box<dyn std::error::Error>>;

const CONTENT_FOLD: FoldOptions = FoldOptions { strip_phinthu: true, fold_sara_am: true };
const EXACT_FOLD: FoldOptions = FoldOptions { strip_phinthu: false, fold_sara_am: true };
const TOKEN_BYTE_LIMIT: usize = 150;
const PHINTHU: char = '\u{0E3A}';

// ===== Query lists =====

/// docs/thai-tipitaka-bundle.md §8.1, then the compound parts of the review
/// and the character-variant words.
const S1_QUERIES: &[&str] = &[
    // Common terms
    "ภิกษุ", "พระผู้มีพระภาค", "ธรรม", "นิพพาน", "ทุกข์", "สมาธิ", "ปัญญา", "ศีล", "ตถาคต", "พราหมณ์", "เทวดา",
    "อุเบกขา", "เมตตา",
    // Doctrinal compounds and Pāli loanwords
    "ปฏิจจสมุปบาท", "อริยสัจ", "สติปัฏฐาน", "อานาปานสติ", "อวิชชา", "ตัณหา", "วิญญาณ", "เวทนา", "สังขาร", "นิวรณ์",
    "จตุตถฌาน", "ปฐมฌาน", "อนัตตา", "อนาคามี", "สกทาคามี", "โสดาบัน", "พระอรหันต์", "สัมมาสัมพุทธะ",
    // Names and places
    "สารีบุตร", "อานนท์", "โมคคัลลานะ", "พระนครสาวัตถี", "เชตวัน", "อนาถบิณฑิก", "ราชคฤห์", "เวสาลี", "ปเสนทิโกศล",
    "นิครนถ์นาฏบุตร", "อุกกัฏฐา",
    // Short words, and words that sit inside other words
    "ตา", "มา", "ใจ", "รูป", "กาม", "มาร", "สัญญา", "ความสุข", "ไม่เที่ยง", "ข้าพเจ้าได้สดับมาอย่างนี้",
    // Compound parts of the review not listed above
    "สติ", "ฌาน", "จิต",
    // Character variants (private-use ฐ, ํา)
    "ปฐม", "ทิฏฐิ", "ฐาน", "กำหนดรู้",
];

/// The compound-part queries whose top 10 is checked for whole-word matches first.
const RANK_QUERIES: &[&str] = &["สติ", "ทุกข์", "ธรรม", "นิพพาน", "ฌาน", "สมาธิ", "ศีล", "กาม", "รูป", "จิต", "ตา"];

/// Pāli in Siam Rath spelling (with phinthu), for S-2 and for the Pāli quotes
/// of the Mahamakut commentary (FR-6.4).
const PALI_QUERIES: &[&str] = &[
    "ภิกฺขุ", "ภิกฺขเว", "ภิกฺขูนํ", "ภควา", "ธมฺม", "ธมฺมสฺส", "นิพฺพาน", "ทุกฺข", "สมาธิ", "ปญฺญา", "สีล", "ตถาคต",
    "พฺราหฺมณ", "เทวตา", "อุเปกฺขา", "เมตฺตา", "ปฏิจฺจสมุปฺปาท", "อริยสจฺจ", "สติปฏฺฐาน", "อานาปานสติ", "อวิชฺชา",
    "ตณฺหา", "วิญฺญาณ", "เวทนา", "สงฺขาร", "นีวรณ", "จตุตฺถชฺฌาน", "ปฐมชฺฌาน", "อนตฺตา", "อนาคามี", "สกทาคามี",
    "โสตาปนฺน", "อรหนฺต", "สมฺมาสมฺพุทฺธ", "สารีปุตฺต", "สารีปุตฺตสฺส", "อานนฺท", "โมคฺคลฺลาน", "สาวตฺถิ", "เชตวนํ",
    "อนาถปิณฺฑิก", "ราชคห", "เวสาลี", "จกฺขุ", "รูป", "กาม", "มาร", "สญฺญา", "สุข", "อนิจฺจ", "สติ", "ทิฏฺฐิ",
];

/// Roman-script queries that must give no Siam Rath term (FR-5.3).
const ROMAN_QUERIES: &[&str] = &["paticcasamuppada", "paṭiccasamuppāda", "bhikkhave", "dhamma", "Sāriputta", "ภิกฺขเว dhamma"];

const TT_SOURCES: &[&str] = &["royal", "mcu", "mbu"];
const S1_SOURCES: &[&str] = &["royal", "mcu", "mbu", "siam_rath"];

// ===== Arguments =====

struct Args {
    db: PathBuf,
    out_dir: PathBuf,
    s1: bool,
    s2: bool,
    mbu: bool,
    index: bool,
    threads: usize,
}

fn parse_args() -> AnyResult<Args> {
    let usage = "Usage: thai_analyzer_bench <appdata.sqlite3> <out-dir> [--s1] [--s2] [--mbu] [--no-index] [--threads <n>]";
    let mut pos = Vec::new();
    let (mut s1, mut s2, mut mbu, mut index, mut threads) = (false, false, false, true, 4usize);
    let mut it = std::env::args().skip(1);
    while let Some(a) = it.next() {
        match a.as_str() {
            "--s1" => s1 = true,
            "--s2" => s2 = true,
            "--mbu" => mbu = true,
            "--no-index" => index = false,
            "--threads" => threads = it.next().ok_or(usage)?.parse()?,
            "-h" | "--help" => return Err(usage.into()),
            _ => pos.push(a),
        }
    }
    if pos.len() != 2 {
        return Err(usage.into());
    }
    if !s1 && !s2 && !mbu {
        s1 = true;
        s2 = true;
        mbu = true;
    }
    Ok(Args { db: PathBuf::from(&pos[0]), out_dir: PathBuf::from(&pos[1]), s1, s2, mbu, index, threads: threads.max(1) })
}

// ===== Database =====

#[derive(QueryableByName)]
struct Row {
    #[diesel(sql_type = Text)]
    uid: String,
    #[diesel(sql_type = Text)]
    source_uid: String,
    #[diesel(sql_type = Nullable<Text>)]
    content_plain: Option<String>,
}

fn open_read_only(path: &Path) -> AnyResult<SqliteConnection> {
    let abs = std::path::absolute(path)?;
    let uri = format!("file:{}?mode=ro", abs.to_string_lossy().replace('%', "%25").replace('?', "%3F").replace('#', "%23"));
    Ok(SqliteConnection::establish(&uri)?)
}

fn load_rows(conn: &mut SqliteConnection, where_sql: &str) -> AnyResult<Vec<Row>> {
    let sql = format!("SELECT uid, source_uid, content_plain FROM suttas WHERE {} ORDER BY uid", where_sql);
    Ok(sql_query(sql).load::<Row>(conn)?)
}

// ===== Characters =====

fn is_thai_combining_mark(c: char) -> bool {
    matches!(c, '\u{0E31}' | '\u{0E34}'..='\u{0E3A}' | '\u{0E47}'..='\u{0E4E}')
}

fn is_word_char(c: char) -> bool {
    c.is_alphanumeric() || is_thai_combining_mark(c) || ('\u{F700}'..='\u{F71A}').contains(&c)
}

/// A Thai character that Pāli in Thai script never uses (the romanizer's
/// alphabet is the complement): its presence in a Pāli chunk means Thai
/// words are joined to it.
fn is_thai_only_char(c: char) -> bool {
    if !('\u{0E01}'..='\u{0E4E}').contains(&c) {
        return false;
    }
    const PALI: &str = "กขคฆงจฉชฌญฏฐฑฒณตถทธนปผพภมยรลวสหฬอาิีุูเโไฺํึ";
    !PALI.contains(c) && !matches!(c, '\u{0E2F}' | '\u{0E46}')
}

fn whitespace_chunks(s: &str) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut start = None;
    for (i, c) in s.char_indices() {
        if c.is_whitespace() {
            if let Some(a) = start.take() {
                out.push((a, i));
            }
        } else if start.is_none() {
            start = Some(i);
        }
    }
    if let Some(a) = start {
        out.push((a, s.len()));
    }
    out
}

/// The chunk without leading and trailing punctuation, or `None` when nothing is left.
fn trim_to_word(s: &str, (a, b): (usize, usize)) -> Option<(usize, usize)> {
    let sub = &s[a..b];
    let first = sub.char_indices().find(|(_, c)| is_word_char(*c))?.0;
    let last = sub.char_indices().rev().find(|(_, c)| is_word_char(*c)).map(|(i, c)| i + c.len_utf8())?;
    Some((a + first, a + last))
}

/// Maximal runs of word characters: the Siam Rath tokens.
fn word_runs(s: &str) -> Vec<&str> {
    s.split(|c: char| !is_word_char(c)).filter(|t| !t.is_empty()).collect()
}

// ===== Candidates (S-1) =====

#[derive(Clone, Copy, Debug)]
enum Split {
    Whole,
    Fewest(SplitRule),
    Recursive(SplitRule),
}

#[derive(Clone, Debug)]
struct Candidate {
    name: &'static str,
    /// v1: the raw text and `th_seg1`; no fold, no split.
    v1: bool,
    split: Split,
}

fn split_recursive(word: &str, rule: SplitRule, base: usize, out: &mut Vec<(usize, usize)>) {
    let parts = split_compound(word, rule);
    if parts.len() == 1 {
        out.push((base, base + word.len()));
    } else {
        for (a, b) in parts {
            split_recursive(&word[a..b], rule, base + a, out);
        }
    }
}

fn split_word(word: &str, split: Split) -> Vec<(usize, usize)> {
    match split {
        Split::Whole => vec![(0, word.len())],
        Split::Fewest(rule) => split_compound(word, rule),
        Split::Recursive(rule) => {
            let mut out = Vec::new();
            split_recursive(word, rule, 0, &mut out);
            out
        }
    }
}

/// Draft of the `min3-rec` lists (for the maintainer's review): dictionary
/// words that are never a part, and words under 3 chars that may be one.
const DRAFT_NEVER_PART: &[&str] = &["ประ", "เกีย", "อันต", "เณร"];
const DRAFT_SHORT_PARTS: &[&str] = &["มี", "ผล", "บท", "ภพ"];

fn candidates(never_split: &'static [&'static str]) -> Vec<Candidate> {
    let rule = |min: usize, never: &'static [&'static str]| SplitRule { min_part_chars: min, never_split: never, ..SplitRule::PLAIN };
    vec![
        Candidate { name: "v1", v1: true, split: Split::Whole },
        Candidate { name: "v2-whole", v1: false, split: Split::Whole },
        Candidate { name: "plain", v1: false, split: Split::Fewest(rule(1, &[])) },
        Candidate { name: "plain-rec", v1: false, split: Split::Recursive(rule(1, &[])) },
        Candidate { name: "min2", v1: false, split: Split::Fewest(rule(2, &[])) },
        Candidate { name: "min3", v1: false, split: Split::Fewest(rule(3, &[])) },
        Candidate { name: "never", v1: false, split: Split::Fewest(rule(1, never_split)) },
        Candidate { name: "never-rec", v1: false, split: Split::Recursive(rule(1, never_split)) },
        Candidate { name: "min3-rec", v1: false, split: Split::Recursive(rule(3, &[])) },
        Candidate { name: "min4-rec", v1: false, split: Split::Recursive(rule(4, &[])) },
        Candidate {
            name: "min3-rec-lists",
            v1: false,
            split: Split::Recursive(SplitRule {
                min_part_chars: 3,
                never_split: &[],
                never_part: DRAFT_NEVER_PART,
                short_parts: DRAFT_SHORT_PARTS,
            }),
        },
    ]
}

// ===== Thai documents =====

struct ThaiDoc {
    uid: String,
    source: String,
    raw: String,
    /// `raw` folded with `CONTENT_FOLD`.
    folded: String,
    /// newmm words of `raw` (v1), and of `folded` (v2).
    v1_words: Vec<(usize, usize)>,
    v2_words: Vec<(usize, usize)>,
}

impl ThaiDoc {
    fn text(&self, cand: &Candidate) -> &str {
        if cand.v1 { &self.raw } else { &self.folded }
    }
    fn words(&self, cand: &Candidate) -> &[(usize, usize)] {
        if cand.v1 { &self.v1_words } else { &self.v2_words }
    }
}

#[derive(Clone, Copy)]
struct Tok {
    from: u32,
    to: u32,
    parent: u32,
}

/// The `content` tokens of one text: newmm words, each split by the
/// candidate, parts over the byte limit dropped (as `RemoveLongFilter` after
/// the split).
fn content_tokens(
    text: &str,
    words: &[(usize, usize)],
    split: Split,
    memo: &mut HashMap<String, Vec<(usize, usize)>>,
) -> Vec<Tok> {
    let mut out = Vec::with_capacity(words.len() + words.len() / 4);
    for (pi, &(a, b)) in words.iter().enumerate() {
        let word = &text[a..b];
        let parts = match memo.get(word) {
            Some(p) => p,
            None => memo.entry(word.to_string()).or_insert_with(|| split_word(word, split)),
        };
        for &(pa, pb) in parts.iter() {
            if pb - pa <= TOKEN_BYTE_LIMIT {
                out.push(Tok { from: (a + pa) as u32, to: (a + pb) as u32, parent: pi as u32 });
            }
        }
    }
    out
}

fn query_tokens(query: &str, cand: &Candidate) -> (String, Vec<String>) {
    let text = if cand.v1 { query.to_string() } else { thai_fold(query, CONTENT_FOLD).text };
    let words = seg1_word_ranges(&text);
    let mut memo = HashMap::new();
    let toks = content_tokens(&text, &words, cand.split, &mut memo);
    let strs = toks.iter().map(|t| text[t.from as usize..t.to as usize].to_string()).collect();
    (text, strs)
}

/// One candidate's tokens of every document, as ids, with postings.
struct Corpus {
    vocab: HashMap<String, u32>,
    toks: Vec<Vec<Tok>>,
    ids: Vec<Vec<u32>>,
    postings: HashMap<u32, Vec<(u32, u32)>>,
    token_count: usize,
}

impl Corpus {
    fn build(docs: &[ThaiDoc], cand: &Candidate) -> Corpus {
        let mut memo = HashMap::new();
        let mut vocab: HashMap<String, u32> = HashMap::new();
        let mut toks_all = Vec::with_capacity(docs.len());
        let mut ids_all = Vec::with_capacity(docs.len());
        let mut postings: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        let mut token_count = 0;
        for (d, doc) in docs.iter().enumerate() {
            let text = doc.text(cand);
            let toks = content_tokens(text, doc.words(cand), cand.split, &mut memo);
            let mut ids = Vec::with_capacity(toks.len());
            for (p, t) in toks.iter().enumerate() {
                let s = &text[t.from as usize..t.to as usize];
                let next = vocab.len() as u32;
                let id = match vocab.get(s) {
                    Some(&id) => id,
                    None => {
                        vocab.insert(s.to_string(), next);
                        next
                    }
                };
                ids.push(id);
                postings.entry(id).or_default().push((d as u32, p as u32));
            }
            token_count += toks.len();
            toks_all.push(toks);
            ids_all.push(ids);
        }
        Corpus { vocab, toks: toks_all, ids: ids_all, postings, token_count }
    }

    /// The documents where the query's tokens are a consecutive run (what a
    /// Tantivy phrase query finds).
    fn docs_with_run(&self, q: &[String]) -> HashSet<u32> {
        let mut out = HashSet::new();
        let Some(qids) = q.iter().map(|s| self.vocab.get(s).copied()).collect::<Option<Vec<u32>>>() else {
            return out;
        };
        let Some(first) = qids.first() else { return out };
        for &(d, p) in self.postings.get(first).map(|v| v.as_slice()).unwrap_or(&[]) {
            let ids = &self.ids[d as usize];
            let p = p as usize;
            if p + qids.len() <= ids.len() && ids[p..p + qids.len()] == qids[..] {
                out.insert(d);
            }
        }
        out
    }
}

#[derive(Default, Clone, Copy)]
struct OccCounts {
    whole: usize,
    part: usize,
    wrong: usize,
    aligned_diff: usize,
    inside: usize,
    crossing: usize,
}

impl OccCounts {
    fn add(&mut self, o: &OccCounts) {
        self.whole += o.whole;
        self.part += o.part;
        self.wrong += o.wrong;
        self.aligned_diff += o.aligned_diff;
        self.inside += o.inside;
        self.crossing += o.crossing;
    }
}

struct DocOccurrences {
    counts: OccCounts,
    /// Containing words of the compound-part (and wrong) matches.
    containing: Vec<String>,
    /// The text's tokens in an "aligned, different" span.
    diff_examples: Vec<String>,
}

/// Every occurrence of `qtext` in the document's text, classified (§8.1).
fn classify_doc(
    doc: &ThaiDoc,
    toks: &[Tok],
    cand: &Candidate,
    query: &str,
    qtext: &str,
    qtoks: &[String],
    wrong: &HashSet<(String, String)>,
) -> DocOccurrences {
    let text = doc.text(cand);
    let words = doc.words(cand);
    let mut r = DocOccurrences { counts: OccCounts::default(), containing: Vec::new(), diff_examples: Vec::new() };
    if qtext.is_empty() {
        return r;
    }
    for (s, _) in text.match_indices(qtext) {
        let e = s + qtext.len();
        let (s32, e32) = (s as u32, e as u32);
        let i = toks.partition_point(|t| t.from < s32);
        let j = toks.partition_point(|t| t.to < e32);
        let aligned = i < toks.len() && toks[i].from == s32 && j < toks.len() && toks[j].to == e32 && i <= j;
        if aligned {
            let span: Vec<&str> = toks[i..=j].iter().map(|t| &text[t.from as usize..t.to as usize]).collect();
            if span.len() == qtoks.len() && span.iter().zip(qtoks).all(|(a, b)| *a == b.as_str()) {
                let (pi, pj) = (toks[i].parent as usize, toks[j].parent as usize);
                if words[pi].0 == s && words[pj].1 == e {
                    r.counts.whole += 1;
                } else {
                    let containing = text[words[pi].0..words[pj].1].to_string();
                    if wrong.contains(&(query.to_string(), containing.clone())) {
                        r.counts.wrong += 1;
                    } else {
                        r.counts.part += 1;
                    }
                    r.containing.push(containing);
                }
            } else {
                r.counts.aligned_diff += 1;
                r.diff_examples.push(span.join("·"));
            }
        } else {
            let k = toks.partition_point(|t| t.from <= s32);
            if k > 0 && toks[k - 1].to >= e32 {
                r.counts.inside += 1;
            } else {
                r.counts.crossing += 1;
            }
        }
    }
    r
}

/// The `content_exact` ranges of a text folded with `EXACT_FOLD`: a
/// whitespace chunk holding Thai-script Pāli is one token (trimmed of
/// punctuation), everything else is newmm words.
fn exact_ranges(folded: &str) -> Vec<(usize, usize)> {
    let pali: Vec<(usize, usize)> = whitespace_chunks(folded)
        .into_iter()
        .filter_map(|c| trim_to_word(folded, c))
        .filter(|&(a, b)| is_thai_script_pali_word(&folded[a..b]))
        .collect();
    let segs = seg1_word_ranges(folded);
    if pali.is_empty() {
        return segs;
    }
    let mut out: Vec<(usize, usize)> =
        segs.into_iter().filter(|&(a, b)| !pali.iter().any(|&(pa, pb)| a < pb && pa < b)).collect();
    out.extend(pali);
    out.sort();
    out
}

// ===== Tantivy tokenizers for the v2 candidates =====

struct VecStream {
    tokens: Vec<Token>,
    next: usize,
}

impl TokenStream for VecStream {
    fn advance(&mut self) -> bool {
        if self.next < self.tokens.len() {
            self.next += 1;
            true
        } else {
            false
        }
    }
    fn token(&self) -> &Token {
        &self.tokens[self.next - 1]
    }
    fn token_mut(&mut self) -> &mut Token {
        &mut self.tokens[self.next - 1]
    }
}

fn to_stream(folded: &simsapa_backend::search::thai_fold::FoldedText, ranges: impl Iterator<Item = (usize, usize)>) -> VecStream {
    let tokens = ranges
        .enumerate()
        .map(|(position, (a, b))| {
            let (from, to) = folded.original_range(a, b);
            Token { offset_from: from, offset_to: to, position, text: folded.text[a..b].to_string(), position_length: 1 }
        })
        .collect();
    VecStream { tokens, next: 0 }
}

#[derive(Clone)]
struct BenchContentTokenizer {
    split: Split,
}

impl Tokenizer for BenchContentTokenizer {
    type TokenStream<'a> = VecStream;
    fn token_stream<'a>(&'a mut self, text: &'a str) -> VecStream {
        let folded = thai_fold(text, CONTENT_FOLD);
        let words = seg1_word_ranges(&folded.text);
        let mut ranges = Vec::with_capacity(words.len());
        for (a, b) in words {
            for (pa, pb) in split_word(&folded.text[a..b], self.split) {
                ranges.push((a + pa, a + pb));
            }
        }
        to_stream(&folded, ranges.into_iter())
    }
}

#[derive(Clone)]
struct BenchExactTokenizer;

impl Tokenizer for BenchExactTokenizer {
    type TokenStream<'a> = VecStream;
    fn token_stream<'a>(&'a mut self, text: &'a str) -> VecStream {
        let folded = thai_fold(text, EXACT_FOLD);
        let ranges = exact_ranges(&folded.text);
        to_stream(&folded, ranges.into_iter())
    }
}

struct BenchIndex {
    index: Index,
    reader: tantivy::IndexReader,
    uid: tantivy::schema::Field,
    content: tantivy::schema::Field,
    content_exact: tantivy::schema::Field,
}

fn analyzer_names(cand: &Candidate) -> (&'static str, &'static str) {
    if cand.v1 { ("th_seg1_stem", "th_seg1_normalize") } else { ("bench_content", "bench_exact") }
}

fn build_index(dir: &Path, cand: &Candidate, docs: &[&ThaiDoc], threads: usize) -> AnyResult<(BenchIndex, Duration, u64)> {
    if dir.try_exists()? {
        std::fs::remove_dir_all(dir)?;
    }
    std::fs::create_dir_all(dir)?;
    let (stem, norm) = analyzer_names(cand);
    let field = |name: &str| {
        TextOptions::default().set_indexing_options(
            TextFieldIndexing::default().set_tokenizer(name).set_index_option(IndexRecordOption::WithFreqsAndPositions),
        )
    };
    let mut sb = Schema::builder();
    let uid = sb.add_text_field("uid", STRING | STORED);
    let content = sb.add_text_field("content", field(stem));
    let content_exact = sb.add_text_field("content_exact", field(norm));
    let index = Index::create_in_dir(dir, sb.build())?;
    register_tokenizers(&index, "th");
    if !cand.v1 {
        index.tokenizers().register(
            "bench_content",
            TextAnalyzer::builder(BenchContentTokenizer { split: cand.split })
                .filter(RemoveLongFilter::limit(TOKEN_BYTE_LIMIT))
                .filter(LowerCaser)
                .build(),
        );
        index.tokenizers().register(
            "bench_exact",
            TextAnalyzer::builder(BenchExactTokenizer)
                .filter(RemoveLongFilter::limit(TOKEN_BYTE_LIMIT))
                .filter(LowerCaser)
                .build(),
        );
    }
    let start = Instant::now();
    let mut writer = index.writer_with_num_threads::<TantivyDocument>(threads, threads * 60_000_000)?;
    for d in docs {
        writer.add_document(doc!(uid => d.uid.clone(), content => d.raw.clone(), content_exact => d.raw.clone()))?;
    }
    writer.commit()?;
    writer.wait_merging_threads()?;
    let elapsed = start.elapsed();
    let size = dir_size(dir)?;
    let reader = index.reader()?;
    Ok((BenchIndex { index, reader, uid, content, content_exact }, elapsed, size))
}

fn dir_size(dir: &Path) -> AnyResult<u64> {
    let mut total = 0;
    for e in std::fs::read_dir(dir)? {
        let e = e?;
        if e.file_type()?.is_file() {
            total += e.metadata()?.len();
        }
    }
    Ok(total)
}

/// The app's fulltext query: `content` Must, `content_exact` Should ×2.
fn search(bi: &BenchIndex, query: &str, limit: usize) -> AnyResult<(usize, Vec<(f32, String)>)> {
    let content_q = QueryParser::for_index(&bi.index, vec![bi.content]).parse_query(query)?;
    let exact_q = QueryParser::for_index(&bi.index, vec![bi.content_exact]).parse_query(query)?;
    let q = BooleanQuery::new(vec![
        (Occur::Must, content_q),
        (Occur::Should, Box::new(BoostQuery::new(exact_q, 2.0)) as Box<dyn Query>),
    ]);
    let searcher = bi.reader.searcher();
    let (top, count) = searcher.search(&q, &(TopDocs::with_limit(limit).order_by_score(), Count))?;
    let mut hits = Vec::with_capacity(top.len());
    for (score, addr) in top {
        let d: TantivyDocument = searcher.doc(addr)?;
        let uid = d.get_first(bi.uid).and_then(|v| v.as_str()).unwrap_or_default().to_string();
        hits.push((score, uid));
    }
    Ok((count, hits))
}

fn search_time(bi: &BenchIndex, query: &str) -> AnyResult<Duration> {
    let content_q = QueryParser::for_index(&bi.index, vec![bi.content]).parse_query(query)?;
    let exact_q = QueryParser::for_index(&bi.index, vec![bi.content_exact]).parse_query(query)?;
    let q = BooleanQuery::new(vec![
        (Occur::Must, content_q),
        (Occur::Should, Box::new(BoostQuery::new(exact_q, 2.0)) as Box<dyn Query>),
    ]);
    let searcher = bi.reader.searcher();
    let mut best = Duration::MAX;
    for _ in 0..5 {
        let start = Instant::now();
        let _ = searcher.search(&q, &(TopDocs::with_limit(20).order_by_score(), Count))?;
        best = best.min(start.elapsed());
    }
    Ok(best)
}

// ===== Output helpers =====

fn ms(d: Duration) -> String {
    format!("{:.2}", d.as_secs_f64() * 1000.0)
}

fn mb(bytes: u64) -> String {
    format!("{:.2}", bytes as f64 / 1_000_000.0)
}

fn write_file(dir: &Path, name: &str, content: &str) -> AnyResult<()> {
    std::fs::write(dir.join(name), content)?;
    out!("  wrote {}", dir.join(name).display());
    Ok(())
}

fn load_wrong_hits() -> AnyResult<HashSet<(String, String)>> {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/examples/thai_analyzer_bench_wrong_hits.tsv");
    let text = std::fs::read_to_string(path)?;
    Ok(text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .filter_map(|l| l.split_once('\t'))
        .map(|(q, w)| (q.trim().to_string(), w.trim().to_string()))
        .collect())
}

// ===== S-1 =====

#[derive(Default)]
struct QueryRow {
    counts: OccCounts,
    docs_found: usize,
    docs_wrong_only: usize,
    docs_contains: usize,
    docs_missed: usize,
}

fn run_s1(conn: &mut SqliteConnection, args: &Args) -> AnyResult<()> {
    out!("S-1: loading the th records");
    let wrong = load_wrong_hits()?;
    let never: Vec<&'static str> = {
        let mut v: Vec<String> = wrong.iter().map(|(_, w)| w.clone()).collect();
        v.sort();
        v.dedup();
        v.into_iter().map(|s| &*Box::leak(s.into_boxed_str())).collect()
    };
    let never: &'static [&'static str] = Box::leak(never.into_boxed_slice());

    let start = Instant::now();
    let docs: Vec<ThaiDoc> = load_rows(conn, "language = 'th'")?
        .into_iter()
        .map(|r| {
            let raw = r.content_plain.unwrap_or_default();
            let folded = thai_fold(&raw, CONTENT_FOLD).text;
            let v1_words = seg1_word_ranges(&raw);
            let v2_words = seg1_word_ranges(&folded);
            ThaiDoc { uid: r.uid, source: r.source_uid, raw, folded, v1_words, v2_words }
        })
        .collect();
    out!("  {} records, segmented in {:.1} s", docs.len(), start.elapsed().as_secs_f64());
    let doc_by_uid: HashMap<&str, usize> = docs.iter().enumerate().map(|(i, d)| (d.uid.as_str(), i)).collect();

    // Containment reference: the query folded as the v2 content analyzer
    // folds, in the folded text.
    let contains_docs = |q: &str, sources: &[&str]| -> HashSet<u32> {
        let fq = thai_fold(q, CONTENT_FOLD).text;
        docs.iter()
            .enumerate()
            .filter(|(_, d)| sources.contains(&d.source.as_str()) && d.folded.contains(&fq))
            .map(|(i, _)| i as u32)
            .collect()
    };

    let cands = candidates(never);
    let mut md = String::new();
    let mut tsv = String::from(
        "candidate\tsource\tquery\twhole\tpart\twrong\taligned_diff\tinside\tcrossing\tdocs_found\tdocs_wrong_only\tdocs_contains\tdocs_missed\n",
    );
    let mut containing_tsv = String::from("candidate\tquery\tcontaining_word\tcount\twrong_hit\n");
    let mut diff_tsv = String::from("candidate\tsource\tquery\ttext_tokens\tcount\n");
    let mut pali_tsv = String::from("candidate\tquery\tdocs_with_phinthu\tdocs_without_phinthu\tsame\tdocs_contains\tdocs_missed\n");
    let mut rank_tsv = String::from("candidate\tquery\ttotal\ttop10\tinversions\n");
    let mut latency_tsv = String::from("candidate\tquery\tms\n");

    // candidate → (source → summed row), and per-query rows for compound parts.
    let mut summary: Vec<(String, BTreeMap<String, QueryRow>, usize, usize)> = Vec::new();
    let mut compound_rows: BTreeMap<(String, String), QueryRow> = BTreeMap::new();
    let mut pali_summary: Vec<(String, usize, usize, usize)> = Vec::new();
    let mut cost_rows: Vec<(String, Duration, u64, Duration, u64)> = Vec::new();
    let mut rank_rows: Vec<(String, usize, usize)> = Vec::new();
    let mut v1_latency: HashMap<String, Duration> = HashMap::new();
    let mut slowest: Vec<(String, Vec<(String, Duration)>)> = Vec::new();

    let mbu_exact: Vec<(u32, String)> = docs
        .iter()
        .enumerate()
        .filter(|(_, d)| d.source == "mbu")
        .map(|(i, d)| (i as u32, thai_fold(&d.raw, EXACT_FOLD).text))
        .collect();

    for cand in &cands {
        let t0 = Instant::now();
        let corpus = Corpus::build(&docs, cand);
        out!("S-1 {}: {} tokens, {} distinct, built in {:.1} s", cand.name, corpus.token_count, corpus.vocab.len(), t0.elapsed().as_secs_f64());

        let mut per_source: BTreeMap<String, QueryRow> = BTreeMap::new();
        let mut containing: BTreeMap<(String, String), usize> = BTreeMap::new();
        let mut diffs: BTreeMap<(String, String, String), usize> = BTreeMap::new();

        for &query in S1_QUERIES {
            let (qtext, qtoks) = query_tokens(query, cand);
            let found_all = corpus.docs_with_run(&qtoks);
            for &source in S1_SOURCES {
                let contains = contains_docs(query, &[source]);
                let mut row = QueryRow { docs_contains: contains.len(), ..Default::default() };
                for (d, doc) in docs.iter().enumerate() {
                    if doc.source != source {
                        continue;
                    }
                    let occ = classify_doc(doc, &corpus.toks[d], cand, query, &qtext, &qtoks, &wrong);
                    row.counts.add(&occ.counts);
                    let found = found_all.contains(&(d as u32));
                    if found {
                        row.docs_found += 1;
                        if occ.counts.wrong > 0 && occ.counts.whole == 0 && occ.counts.part == 0 {
                            row.docs_wrong_only += 1;
                        }
                    } else if contains.contains(&(d as u32)) {
                        row.docs_missed += 1;
                    }
                    for c in occ.containing {
                        *containing.entry((query.to_string(), c)).or_default() += 1;
                    }
                    for e in occ.diff_examples {
                        *diffs.entry((source.to_string(), query.to_string(), e)).or_default() += 1;
                    }
                }
                let _ = writeln!(
                    tsv,
                    "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                    cand.name, source, query, row.counts.whole, row.counts.part, row.counts.wrong, row.counts.aligned_diff,
                    row.counts.inside, row.counts.crossing, row.docs_found, row.docs_wrong_only, row.docs_contains, row.docs_missed
                );
                let s = per_source.entry(source.to_string()).or_default();
                s.counts.add(&row.counts);
                s.docs_found += row.docs_found;
                s.docs_wrong_only += row.docs_wrong_only;
                s.docs_contains += row.docs_contains;
                s.docs_missed += row.docs_missed;
                if RANK_QUERIES.contains(&query) {
                    let c = compound_rows.entry((cand.name.to_string(), query.to_string())).or_default();
                    c.counts.add(&row.counts);
                    c.docs_found += row.docs_found;
                    c.docs_wrong_only += row.docs_wrong_only;
                    c.docs_contains += row.docs_contains;
                    c.docs_missed += row.docs_missed;
                }
            }
        }
        for ((q, w), n) in &containing {
            let _ = writeln!(containing_tsv, "{}\t{}\t{}\t{}\t{}", cand.name, q, w, n, wrong.contains(&(q.clone(), w.clone())));
        }
        for ((s, q, e), n) in &diffs {
            let _ = writeln!(diff_tsv, "{}\t{}\t{}\t{}\t{}", cand.name, s, q, e, n);
        }

        // FR-6.4: Pāli in the Mahamakut commentary, with and without phinthu.
        let mut same_all = 0;
        let mut missed_all = 0;
        for &q in PALI_QUERIES {
            let without: String = q.chars().filter(|&c| c != PHINTHU).collect();
            let mbu = |set: HashSet<u32>| -> HashSet<u32> { set.into_iter().filter(|&d| docs[d as usize].source == "mbu").collect() };
            let with_docs = mbu(corpus.docs_with_run(&query_tokens(q, cand).1));
            let without_docs = mbu(corpus.docs_with_run(&query_tokens(&without, cand).1));
            let fq = thai_fold(q, EXACT_FOLD).text;
            let contains: HashSet<u32> = mbu_exact.iter().filter(|(_, t)| t.contains(&fq)).map(|(d, _)| *d).collect();
            let missed = contains.difference(&with_docs).count();
            let same = with_docs == without_docs;
            same_all += same as usize;
            missed_all += missed;
            let _ = writeln!(
                pali_tsv,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}",
                cand.name, q, with_docs.len(), without_docs.len(), same, contains.len(), missed
            );
        }
        pali_summary.push((cand.name.to_string(), same_all, PALI_QUERIES.len(), missed_all));

        // Tantivy indexes: costs, latency, ranking.
        if args.index {
            let idx_root = args.out_dir.join("indexes").join(cand.name);
            let royal: Vec<&ThaiDoc> = docs.iter().filter(|d| d.source == "royal").collect();
            let mut best_build = Duration::MAX;
            let mut royal_size = 0;
            for _ in 0..3 {
                let (_, t, size) = build_index(&idx_root.join("royal"), cand, &royal, args.threads)?;
                best_build = best_build.min(t);
                royal_size = size;
            }
            let th_docs: Vec<&ThaiDoc> = docs.iter().filter(|d| !TT_SOURCES.contains(&d.source.as_str())).collect();
            let tt_docs: Vec<&ThaiDoc> = docs.iter().filter(|d| TT_SOURCES.contains(&d.source.as_str())).collect();
            let (th_idx, th_t, th_size) = build_index(&idx_root.join("th"), cand, &th_docs, args.threads)?;
            let (tt_idx, tt_t, tt_size) = build_index(&idx_root.join("th.thai_tipitaka"), cand, &tt_docs, args.threads)?;
            cost_rows.push((cand.name.to_string(), best_build, royal_size, th_t + tt_t, th_size + tt_size));

            let mut times = Vec::new();
            for &q in S1_QUERIES {
                let t = search_time(&th_idx, q)? + search_time(&tt_idx, q)?;
                let _ = writeln!(latency_tsv, "{}\t{}\t{}", cand.name, q, ms(t));
                if cand.v1 {
                    v1_latency.insert(q.to_string(), t);
                }
                times.push((q.to_string(), t));
            }
            times.sort_by(|a, b| b.1.cmp(&a.1));
            times.truncate(10);
            slowest.push((cand.name.to_string(), times));

            let mut inversions_all = 0;
            let mut led_by_whole = 0;
            for &q in RANK_QUERIES {
                let (n1, mut hits) = search(&th_idx, q, 10)?;
                let (n2, hits2) = search(&tt_idx, q, 10)?;
                hits.extend(hits2);
                hits.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap_or(std::cmp::Ordering::Equal));
                hits.truncate(10);
                let (qtext, qtoks) = query_tokens(q, cand);
                let labels: String = hits
                    .iter()
                    .map(|(_, uid)| {
                        let Some(&d) = doc_by_uid.get(uid.as_str()) else { return '?' };
                        let occ = classify_doc(&docs[d], &corpus.toks[d], cand, q, &qtext, &qtoks, &wrong);
                        if occ.counts.whole > 0 {
                            'W'
                        } else if occ.counts.part > 0 {
                            'P'
                        } else if occ.counts.wrong > 0 {
                            'X'
                        } else {
                            'S'
                        }
                    })
                    .collect();
                let chars: Vec<char> = labels.chars().collect();
                let inversions = (0..chars.len())
                    .flat_map(|i| (i + 1..chars.len()).map(move |j| (i, j)))
                    .filter(|&(i, j)| chars[i] != 'W' && chars[j] == 'W')
                    .count();
                inversions_all += inversions;
                led_by_whole += (inversions == 0) as usize;
                let _ = writeln!(rank_tsv, "{}\t{}\t{}\t{}\t{}", cand.name, q, n1 + n2, labels, inversions);
            }
            rank_rows.push((cand.name.to_string(), led_by_whole, inversions_all));
            drop(th_idx);
            drop(tt_idx);
            std::fs::remove_dir_all(&idx_root)?;
        }

        summary.push((cand.name.to_string(), per_source, corpus.token_count, corpus.vocab.len()));
    }

    // The words that the recursive split cuts, by frequency, with how often
    // each part is a whole word of its own (a rare part marks a fragment).
    let mut word_freq: HashMap<&str, usize> = HashMap::new();
    for d in &docs {
        for &(a, b) in &d.v2_words {
            *word_freq.entry(&d.folded[a..b]).or_default() += 1;
        }
    }
    let mut split_summary = String::from("| Rule | Distinct words split | Occurrences split |\n|---|---|---|\n");
    let lists = SplitRule { min_part_chars: 3, never_split: &[], never_part: DRAFT_NEVER_PART, short_parts: DRAFT_SHORT_PARTS };
    for (name, rule) in [
        ("plain-rec", SplitRule::PLAIN),
        ("min3-rec", SplitRule { min_part_chars: 3, ..SplitRule::PLAIN }),
        ("min4-rec", SplitRule { min_part_chars: 4, ..SplitRule::PLAIN }),
        ("min3-rec-lists", lists),
    ] {
        let mut rows: Vec<(usize, &str, String)> = word_freq
            .iter()
            .map(|(&w, &n)| (n, w, split_word(w, Split::Recursive(rule))))
            .filter(|(_, _, p)| p.len() > 1)
            .map(|(n, w, p)| (n, w, p.iter().map(|&(a, b)| &w[a..b]).collect::<Vec<_>>().join("·")))
            .collect();
        rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
        let occ: usize = rows.iter().map(|r| r.0).sum();
        let _ = writeln!(split_summary, "| {} | {} | {} |", name, rows.len(), occ);
        let mut t = String::from("freq\tword\tparts\tpart_freqs\n");
        for (n, w, p) in &rows {
            let fs: Vec<String> = p.split('·').map(|x| word_freq.get(x).copied().unwrap_or(0).to_string()).collect();
            let _ = writeln!(t, "{}\t{}\t{}\t{}", n, w, p, fs.join("·"));
        }
        write_file(&args.out_dir, &format!("s1_split_words_{}.tsv", name), &t)?;
    }
    // Candidates for the short-parts list: frequent free words under 3 chars,
    // with every word whose min3-rec split changes when one is allowed.
    {
        let min3 = SplitRule { min_part_chars: 3, ..SplitRule::PLAIN };
        let mut cands: Vec<(&str, usize)> = word_freq
            .iter()
            .filter(|(w, n)| w.chars().count() < 3 && **n >= 200 && w.chars().any(|c| ('\u{0E01}'..='\u{0E2E}').contains(&c)))
            .map(|(w, n)| (*w, *n))
            .collect();
        cands.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
        let mut t = String::from("short_word\tfree_freq\twords_changed\toccurrences_changed\texamples\n");
        for (x, xf) in cands {
            let allowed: &'static [&'static str] = Box::leak(vec![&*Box::leak(x.to_string().into_boxed_str())].into_boxed_slice());
            let with = SplitRule { short_parts: allowed, ..min3 };
            let mut changed: Vec<(usize, &str, String)> = Vec::new();
            for (&w, &n) in &word_freq {
                if w == x || !w.contains(x) {
                    continue;
                }
                let a = split_word(w, Split::Recursive(min3));
                let b = split_word(w, Split::Recursive(with));
                if a != b {
                    changed.push((n, w, b.iter().map(|&(p, q)| &w[p..q]).collect::<Vec<_>>().join("·")));
                }
            }
            changed.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
            let occ: usize = changed.iter().map(|c| c.0).sum();
            let ex: Vec<String> = changed.iter().take(40).map(|(n, _, p)| format!("{} {}", p, n)).collect();
            let _ = writeln!(t, "{}\t{}\t{}\t{}\t{}", x, xf, changed.len(), occ, ex.join(", "));
        }
        write_file(&args.out_dir, "s1_short_part_candidates.tsv", &t)?;
    }
    let mut freq_rows: Vec<(&&str, &usize)> = word_freq.iter().collect();
    freq_rows.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    let mut freq_tsv = String::from("freq\tword\n");
    for (w, n) in freq_rows {
        let _ = writeln!(freq_tsv, "{}\t{}", n, w);
    }
    write_file(&args.out_dir, "s1_word_freq.tsv", &freq_tsv)?;
    let mut split_rows: Vec<(usize, &str, Vec<(usize, usize)>)> = word_freq
        .iter()
        .map(|(&w, &n)| (n, w, split_word(w, Split::Recursive(SplitRule::PLAIN))))
        .filter(|(_, _, parts)| parts.len() > 1)
        .collect();
    split_rows.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(b.1)));
    let mut split_tsv = String::from("freq\tword\tparts\tpart_freqs\tmin_part_freq\n");
    for (n, w, parts) in &split_rows {
        let freqs: Vec<usize> = parts.iter().map(|&(a, b)| word_freq.get(&w[a..b]).copied().unwrap_or(0)).collect();
        let strs: Vec<&str> = parts.iter().map(|&(a, b)| &w[a..b]).collect();
        let fs: Vec<String> = freqs.iter().map(|f| f.to_string()).collect();
        let _ = writeln!(split_tsv, "{}\t{}\t{}\t{}\t{}", n, w, strs.join("·"), fs.join("·"), freqs.iter().min().unwrap_or(&0));
    }
    write_file(&args.out_dir, "s1_split_words.tsv", &split_tsv)?;

    // Exact tokens over the byte limit, and chunks that join Pāli to Thai words.
    let mut long_exact: BTreeMap<String, usize> = BTreeMap::new();
    let mut joined: BTreeMap<String, BTreeMap<String, usize>> = BTreeMap::new();
    let mut phinthu_thai: BTreeMap<(String, String), usize> = BTreeMap::new();
    for d in &docs {
        let folded = thai_fold(&d.raw, EXACT_FOLD).text;
        for (a, b) in exact_ranges(&folded) {
            if b - a > TOKEN_BYTE_LIMIT {
                *long_exact.entry(folded[a..b].to_string()).or_default() += 1;
            }
        }
        for c in whitespace_chunks(&folded) {
            let Some((a, b)) = trim_to_word(&folded, c) else { continue };
            let w = &folded[a..b];
            if is_thai_script_pali_word(w) && w.chars().any(is_thai_only_char) {
                *joined.entry(d.source.clone()).or_default().entry(w.to_string()).or_default() += 1;
            }
            if d.source != "mbu" && w.contains(PHINTHU) {
                *phinthu_thai.entry((d.source.clone(), w.to_string())).or_default() += 1;
            }
        }
    }

    // ----- Markdown -----
    let _ = writeln!(md, "# S-1: Thai compound splitting (`th_seg2_*`)\n");
    let _ = writeln!(
        md,
        "Records: {} `th` (Royal, MCU, Mahamakut, SuttaCentral `siam_rath` measured; all records indexed). \
         Queries: {} (§8.1 list, compound parts, character variants). Wrong-hit list: {} pairs. \
         Never-split list (`never*`): {}.\n",
        docs.len(),
        S1_QUERIES.len(),
        wrong.len(),
        never.join(", ")
    );
    let _ = writeln!(md, "Candidates: `v1` = `th_seg1` (no fold, no split); `v2-whole` = fold + newmm, no split; \
        `plain` = fewest dictionary words; `-rec` = each part split again until no part splits; \
        `minN` = parts of at least N chars; `never` = plain with the never-split list.\n");
    let _ = writeln!(md, "Contains = the folded query in the folded text (phinthu removed, variants folded), so a v1 row \
        is compared with what v2 should find. `whole` / `part` / `wrong` are the aligned-same occurrences: a whole \
        newmm word, a compound part, a compound part listed as a wrong hit. Docs found = a consecutive token run \
        (a phrase query), which also finds parts separated by a space.\n");

    let _ = writeln!(md, "## All four sources, summed over the queries\n");
    let _ = writeln!(md, "| Candidate | Tokens | Distinct | Whole | Part | Wrong | **Aligned, diff** | Inside | Crossing | Docs found | Wrong only | Contains | Missed |");
    let _ = writeln!(md, "|---|---|---|---|---|---|---|---|---|---|---|---|---|");
    for (name, per_source, ntok, nvocab) in &summary {
        let mut t = QueryRow::default();
        for r in per_source.values() {
            t.counts.add(&r.counts);
            t.docs_found += r.docs_found;
            t.docs_wrong_only += r.docs_wrong_only;
            t.docs_contains += r.docs_contains;
            t.docs_missed += r.docs_missed;
        }
        let _ = writeln!(
            md,
            "| {} | {} | {} | {} | {} | {} | **{}** | {} | {} | {} | {} | {} | {} |",
            name, ntok, nvocab, t.counts.whole, t.counts.part, t.counts.wrong, t.counts.aligned_diff, t.counts.inside,
            t.counts.crossing, t.docs_found, t.docs_wrong_only, t.docs_contains, t.docs_missed
        );
    }
    let _ = writeln!(md, "\n## Per source\n");
    let _ = writeln!(md, "| Candidate | Source | Whole | Part | Wrong | Aligned, diff | Inside | Crossing | Docs found | Contains | Missed |");
    let _ = writeln!(md, "|---|---|---|---|---|---|---|---|---|---|---|");
    for (name, per_source, _, _) in &summary {
        for (s, r) in per_source {
            let _ = writeln!(
                md,
                "| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |",
                name, s, r.counts.whole, r.counts.part, r.counts.wrong, r.counts.aligned_diff, r.counts.inside,
                r.counts.crossing, r.docs_found, r.docs_contains, r.docs_missed
            );
        }
    }
    let _ = writeln!(md, "\n## Compound-part queries (four sources)\n");
    let _ = writeln!(md, "Docs found (wrong-only) / Contains, then missed.\n");
    let names: Vec<&str> = cands.iter().map(|c| c.name).collect();
    let _ = writeln!(md, "| Query | {} |", names.join(" | "));
    let _ = writeln!(md, "|---|{}", "---|".repeat(names.len()));
    for &q in RANK_QUERIES {
        let cells: Vec<String> = names
            .iter()
            .map(|n| {
                let r = &compound_rows[&(n.to_string(), q.to_string())];
                format!("{} ({}) / {}, {}", r.docs_found, r.docs_wrong_only, r.docs_contains, r.docs_missed)
            })
            .collect();
        let _ = writeln!(md, "| {} | {} |", q, cells.join(" | "));
    }

    let _ = writeln!(md, "\n## Pāli in the Mahamakut commentary, with and without phinthu (FR-6.4)\n");
    let _ = writeln!(md, "| Candidate | Queries with the same docs | Docs missed against Contains (with phinthu) |");
    let _ = writeln!(md, "|---|---|---|");
    for (n, same, total, missed) in &pali_summary {
        let _ = writeln!(md, "| {} | {} / {} | {} |", n, same, total, missed);
    }

    if args.index {
        let _ = writeln!(md, "\n## Costs (Tantivy, {} writer threads)\n", args.threads);
        let _ = writeln!(md, "Schema: `uid` stored, `content` and `content_exact` with positions, no stored text.\n");
        let _ = writeln!(md, "| Candidate | Royal build ms (best of 3) | Royal size MB | All th build ms | All th size MB |");
        let _ = writeln!(md, "|---|---|---|---|---|");
        for (n, rb, rs, tb, ts) in &cost_rows {
            let _ = writeln!(md, "| {} | {} | {} | {} | {} |", n, ms(*rb), mb(*rs), ms(*tb), mb(*ts));
        }
        let _ = writeln!(md, "\n## Latency: the 10 slowest queries (`th` + `th.thai_tipitaka`, TopDocs 20 + Count, best of 5, ms; v1 in brackets)\n");
        for (n, times) in &slowest {
            let cells: Vec<String> = times
                .iter()
                .map(|(q, t)| format!("{} {} ({})", q, ms(*t), v1_latency.get(q).map(|d| ms(*d)).unwrap_or_default()))
                .collect();
            let _ = writeln!(md, "- **{}**: {}", n, cells.join(", "));
        }
        let _ = writeln!(md, "\n## Top 10 of the compound-part queries\n");
        let _ = writeln!(md, "W = a whole-word match, P = compound part only, X = wrong hit only, S = parts separated by a space. \
            Inversions = pairs where a non-W result ranks above a W result. Per query in `s1_rank.tsv`.\n");
        let _ = writeln!(md, "| Candidate | Queries led by whole words | Inversions |");
        let _ = writeln!(md, "|---|---|---|");
        for (n, led, inv) in &rank_rows {
            let _ = writeln!(md, "| {} | {} / {} | {} |", n, led, RANK_QUERIES.len(), inv);
        }
    }

    let _ = writeln!(md, "\n## Words split (all `th` records, whole newmm words)\n\n{}", split_summary);
    let _ = writeln!(md, "\n## `content_exact` tokens over {} bytes (dropped)\n", TOKEN_BYTE_LIMIT);
    let n_long: usize = long_exact.values().sum();
    let _ = writeln!(md, "{} occurrences, {} distinct.", n_long, long_exact.len());
    for (w, n) in long_exact.iter().take(10) {
        let _ = writeln!(md, "- `{}` ({} chars) × {}", w, w.chars().count(), n);
    }
    let _ = writeln!(md, "\n## Whitespace chunks joining a Pāli word to Thai words (FR-6.3)\n");
    for (s, words) in &joined {
        let total: usize = words.values().sum();
        let mut top: Vec<(&String, &usize)> = words.iter().collect();
        top.sort_by(|a, b| b.1.cmp(a.1));
        let ex: Vec<String> = top.iter().take(8).map(|(w, n)| format!("`{}` {}", w, n)).collect();
        let _ = writeln!(md, "- {}: {} occurrences, {} distinct; {}", s, total, words.len(), ex.join(", "));
    }
    let _ = writeln!(md, "\n## Thai words with a phinthu (not Mahamakut): the phinthu-less form they merge with\n");
    for ((s, w), n) in &phinthu_thai {
        let stripped: String = w.chars().filter(|&c| c != PHINTHU).collect();
        let _ = writeln!(md, "- {}: `{}` → `{}` × {}", s, w, stripped, n);
    }

    write_file(&args.out_dir, "s1.md", &md)?;
    write_file(&args.out_dir, "s1_queries.tsv", &tsv)?;
    write_file(&args.out_dir, "s1_containing_words.tsv", &containing_tsv)?;
    write_file(&args.out_dir, "s1_aligned_diff.tsv", &diff_tsv)?;
    write_file(&args.out_dir, "s1_pali_mbu.tsv", &pali_tsv)?;
    if args.index {
        write_file(&args.out_dir, "s1_rank.tsv", &rank_tsv)?;
        write_file(&args.out_dir, "s1_latency.tsv", &latency_tsv)?;
    }
    Ok(())
}

// ===== Mahamakut routing =====

/// `text` without phinthu, and for each of its bytes (plus the end) the byte
/// offset in `text`.
fn strip_phinthu_with_map(text: &str) -> (String, Vec<usize>) {
    let mut out = String::with_capacity(text.len());
    let mut map = Vec::with_capacity(text.len() + 1);
    for (i, c) in text.char_indices() {
        if c == PHINTHU {
            continue;
        }
        for k in 0..c.len_utf8() {
            map.push(i + k);
        }
        out.push(c);
    }
    map.push(text.len());
    (out, map)
}

/// The Pāli runs of one whitespace chunk (byte ranges in the phinthu-kept
/// text), given the newmm words inside it (ranges in the same text). A chunk
/// with no Thai-only letter is one run; otherwise a run is a maximal sequence
/// of words that use only the Pāli alphabet and hold at least one Pāli mark.
/// Also returns the number of words with a Pāli mark that hold Thai-only
/// letters (newmm glued Thai and Pāli; left to the Thai path).
fn pali_runs(text: &str, chunk: (usize, usize), words: &[(usize, usize)]) -> (Vec<(usize, usize)>, usize) {
    let w = &text[chunk.0..chunk.1];
    if !w.chars().any(is_thai_only_char) {
        return (vec![chunk], 0);
    }
    let mut runs = Vec::new();
    let mut impure_seeds = 0;
    let mut cur: Option<(usize, usize, bool)> = None;
    for &(a, b) in words {
        let t = &text[a..b];
        let seed = is_thai_script_pali_word(t);
        let pure = !t.chars().any(is_thai_only_char);
        if seed && !pure {
            impure_seeds += 1;
        }
        if pure {
            cur = Some(match cur {
                Some((s, _, has)) => (s, b, has || seed),
                None => (a, b, seed),
            });
        } else if let Some((s, e, has)) = cur.take() {
            if has {
                runs.push((s, e));
            }
        }
    }
    if let Some((s, e, true)) = cur {
        runs.push((s, e));
    }
    (runs, impure_seeds)
}

fn pali_terms(run: &str) -> Vec<String> {
    word_runs(run).into_iter().filter_map(pali_thai_token_e).collect()
}

fn run_mbu(conn: &mut SqliteConnection, args: &Args) -> AnyResult<()> {
    out!("Mahamakut routing: loading the mbu records");
    let rows = load_rows(conn, "language = 'th' AND source_uid = 'mbu'")?;
    let cand = Candidate { name: "min3-rec", v1: false, split: Split::Recursive(SplitRule { min_part_chars: 3, ..SplitRule::PLAIN }) };

    let mut docs: Vec<ThaiDoc> = Vec::with_capacity(rows.len());
    let mut exact_texts: Vec<String> = Vec::with_capacity(rows.len());
    let mut doc_terms: Vec<HashSet<String>> = Vec::with_capacity(rows.len());
    let (mut pali_chunks, mut joined_chunks, mut runs_cut, mut joined_no_run, mut impure_total) = (0usize, 0usize, 0usize, 0usize, 0usize);
    let mut samples: BTreeMap<String, (usize, String)> = BTreeMap::new();

    for r in rows {
        let raw = r.content_plain.unwrap_or_default();
        let exact = thai_fold(&raw, EXACT_FOLD).text;
        let (stripped, map) = strip_phinthu_with_map(&exact);
        let words = seg1_word_ranges(&stripped);
        // newmm words in the phinthu-kept text.
        let words_e: Vec<(usize, usize)> = words.iter().map(|&(a, b)| (map[a], map[b])).collect();
        let mut terms = HashSet::new();
        for c in whitespace_chunks(&exact) {
            let Some(chunk) = trim_to_word(&exact, c) else { continue };
            if !is_thai_script_pali_word(&exact[chunk.0..chunk.1]) {
                continue;
            }
            pali_chunks += 1;
            let lo = words_e.partition_point(|w| w.0 < chunk.0);
            let hi = words_e.partition_point(|w| w.1 <= chunk.1);
            let inside = &words_e[lo..hi.max(lo)];
            let (runs, impure) = pali_runs(&exact, chunk, inside);
            impure_total += impure;
            let joined = runs.len() != 1 || runs[0] != chunk;
            if joined {
                joined_chunks += 1;
                runs_cut += runs.len();
                if runs.is_empty() {
                    joined_no_run += 1;
                }
                let key = exact[chunk.0..chunk.1].to_string();
                let shown: Vec<&str> = runs.iter().map(|&(a, b)| &exact[a..b]).collect();
                let segs: Vec<&str> = inside.iter().map(|&(a, b)| &exact[a..b]).collect();
                let e = samples.entry(key).or_insert((0, format!("{} ⟶ [{}]", segs.join("·"), shown.join(", "))));
                e.0 += 1;
            }
            for (a, b) in runs {
                terms.extend(pali_terms(&exact[a..b]));
            }
        }
        doc_terms.push(terms);
        docs.push(ThaiDoc { uid: r.uid, source: r.source_uid, raw, folded: stripped, v1_words: Vec::new(), v2_words: words });
        exact_texts.push(exact);
    }
    out!("  {} records, {} Pāli chunks, {} joined", docs.len(), pali_chunks, joined_chunks);
    let corpus = Corpus::build(&docs, &cand);

    let mut md = String::from("# Mahamakut: Pāli quotes, Thai tokens and Siam Rath terms\n\n");
    let _ = writeln!(md, "{} `mbu` records. Thai path = fold, phinthu removed, newmm, `min3-rec` (no lists). \
        Pāli terms = candidate E of each Pāli run, in a field of their own. A query word with phinthu is Pāli: it gives its \
        E term too; a query word without phinthu gives Thai tokens only. Found = a consecutive run of Thai tokens, or \
        (Thai + Pāli) the E term. Contains = the query, phinthu kept, in the folded text.\n", docs.len());
    let _ = writeln!(md, "| Query | Thai only | Thai + Pāli | Without phinthu | Contains | Missed (Thai only) | Missed (Thai + Pāli) |");
    let _ = writeln!(md, "|---|---|---|---|---|---|---|");
    let mut tsv = String::from("query\tthai_only\tthai_or_pali\twithout_phinthu\tcontains\tmissed_thai\tmissed_union\tterm\n");
    let (mut s_thai, mut s_union, mut s_without, mut s_contains, mut s_mt, mut s_mu, mut s_same) = (0, 0, 0, 0, 0, 0, 0);
    for &q in PALI_QUERIES {
        let without: String = q.chars().filter(|&c| c != PHINTHU).collect();
        let thai = corpus.docs_with_run(&query_tokens(q, &cand).1);
        let qterms = if is_thai_script_pali_word(q) { pali_terms(q) } else { Vec::new() };
        let mut union = thai.clone();
        if !qterms.is_empty() {
            for (d, t) in doc_terms.iter().enumerate() {
                if qterms.iter().all(|x| t.contains(x)) {
                    union.insert(d as u32);
                }
            }
        }
        let without_docs = corpus.docs_with_run(&query_tokens(&without, &cand).1);
        let fq = thai_fold(q, EXACT_FOLD).text;
        let contains: HashSet<u32> =
            exact_texts.iter().enumerate().filter(|(_, t)| t.contains(&fq)).map(|(d, _)| d as u32).collect();
        let mt = contains.difference(&thai).count();
        let mu = contains.difference(&union).count();
        s_same += (without_docs == thai) as usize;
        s_thai += thai.len();
        s_union += union.len();
        s_without += without_docs.len();
        s_contains += contains.len();
        s_mt += mt;
        s_mu += mu;
        let _ = writeln!(md, "| {} | {} | {} | {} | {} | {} | {} |", q, thai.len(), union.len(), without_docs.len(), contains.len(), mt, mu);
        let _ = writeln!(tsv, "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}", q, thai.len(), union.len(), without_docs.len(), contains.len(), mt, mu, qterms.join(" "));
    }
    let _ = writeln!(md, "| **Sum** | {} | {} | {} | {} | {} | {} |", s_thai, s_union, s_without, s_contains, s_mt, s_mu);
    let _ = writeln!(md, "\nWithout phinthu = Thai only: {} / {} queries.\n", s_same, PALI_QUERIES.len());

    let _ = writeln!(md, "## Chunks that join Pāli to Thai words\n");
    let _ = writeln!(md, "Pāli chunks {}; joined {}; Pāli runs cut out {}; joined chunks with no run {}; newmm words with a Pāli mark \
        and Thai-only letters (left to the Thai path) {}.\n", pali_chunks, joined_chunks, runs_cut, joined_no_run, impure_total);
    let mut sample: Vec<(&String, &(usize, String))> = samples.iter().collect();
    sample.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then(a.0.cmp(b.0)));
    let mut runs_tsv = String::from("count\tchunk\twords_and_runs\n");
    for (k, (n, v)) in &sample {
        let _ = writeln!(runs_tsv, "{}\t{}\t{}", n, k, v);
    }
    let mut rng = SplitMix(42);
    let mut picked: Vec<usize> = (0..sample.len()).collect();
    for i in (1..picked.len()).rev() {
        let j = (rng.next() % (i as u64 + 1)) as usize;
        picked.swap(i, j);
    }
    let _ = writeln!(md, "Most frequent:\n");
    for (k, (n, v)) in sample.iter().take(15) {
        let _ = writeln!(md, "- `{}` × {}: {}", k, n, v);
    }
    let _ = writeln!(md, "\nRandom sample (seed 42):\n");
    for &i in picked.iter().take(25) {
        let (k, (n, v)) = sample[i];
        let _ = writeln!(md, "- `{}` × {}: {}", k, n, v);
    }
    write_file(&args.out_dir, "mbu.md", &md)?;
    write_file(&args.out_dir, "mbu_queries.tsv", &tsv)?;
    write_file(&args.out_dir, "mbu_joined_runs.tsv", &runs_tsv)?;
    Ok(())
}

// ===== S-2 =====

type TermFn = fn(&str) -> Option<String>;

fn s2_candidates() -> Vec<(&'static str, TermFn)> {
    vec![
        ("A", pali_thai_token_a),
        ("B", pali_thai_token_b),
        ("C", pali_thai_token_c),
        ("D", pali_thai_token_d),
        ("E", pali_thai_token_e),
    ]
}

struct SplitMix(u64);

impl SplitMix {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// Term sequences of each document and the docs-with-run search.
struct TermCorpus {
    vocab: HashMap<String, u32>,
    ids: Vec<Vec<u32>>,
    postings: HashMap<u32, Vec<(u32, u32)>>,
}

impl TermCorpus {
    fn build(seqs: Vec<Vec<String>>) -> TermCorpus {
        let mut vocab: HashMap<String, u32> = HashMap::new();
        let mut postings: HashMap<u32, Vec<(u32, u32)>> = HashMap::new();
        let mut ids_all = Vec::with_capacity(seqs.len());
        for (d, seq) in seqs.into_iter().enumerate() {
            let mut ids = Vec::with_capacity(seq.len());
            for (p, t) in seq.into_iter().enumerate() {
                let next = vocab.len() as u32;
                let id = *vocab.entry(t).or_insert(next);
                ids.push(id);
                postings.entry(id).or_default().push((d as u32, p as u32));
            }
            ids_all.push(ids);
        }
        TermCorpus { vocab, ids: ids_all, postings }
    }

    fn docs_with_run(&self, q: &[String]) -> HashSet<u32> {
        let mut out = HashSet::new();
        let Some(qids) = q.iter().map(|s| self.vocab.get(s).copied()).collect::<Option<Vec<u32>>>() else {
            return out;
        };
        let Some(first) = qids.first() else { return out };
        for &(d, p) in self.postings.get(first).map(|v| v.as_slice()).unwrap_or(&[]) {
            let ids = &self.ids[d as usize];
            let p = p as usize;
            if p + qids.len() <= ids.len() && ids[p..p + qids.len()] == qids[..] {
                out.insert(d);
            }
        }
        out
    }
}

fn run_s2(conn: &mut SqliteConnection, args: &Args) -> AnyResult<()> {
    out!("S-2: loading the Siam Rath records");
    let rows = load_rows(conn, "language = 'pli' AND source_uid = 'siam'")?;
    let texts: Vec<String> = rows.into_iter().map(|r| r.content_plain.unwrap_or_default()).collect();
    out!("  {} records", texts.len());

    // v1: the registered pli_thai1_stem analyzer.
    let ram = Index::create_in_ram(simsapa_backend::search::schema::build_sutta_schema_for_target("pli", "pli.thai_tipitaka"));
    register_tokenizers(&ram, "pli");
    let mut v1 = ram.tokenizers().get("pli_thai1_stem").ok_or("pli_thai1_stem is not registered")?;
    let mut v1_terms = |text: &str| -> Vec<String> {
        let mut s = v1.token_stream(text);
        let mut out = Vec::new();
        while s.advance() {
            out.push(s.token().text.clone());
        }
        out
    };

    // Distinct surface tokens and their frequencies.
    let mut surface: HashMap<String, usize> = HashMap::new();
    for t in &texts {
        for w in word_runs(t) {
            *surface.entry(w.to_string()).or_default() += 1;
        }
    }
    let mut surface_list: Vec<(String, usize)> = surface.into_iter().collect();
    surface_list.sort();
    out!("  {} distinct tokens", surface_list.len());

    let mut terms_by_cand: Vec<(&'static str, HashMap<String, Option<String>>)> = Vec::new();
    for (name, f) in s2_candidates() {
        let map: HashMap<String, Option<String>> = surface_list.iter().map(|(w, _)| (w.clone(), f(w))).collect();
        terms_by_cand.push((name, map));
    }

    let mut md = String::from("# S-2: Siam Rath stemming and phinthu (`pli_thai2_*`)\n\n");
    let _ = writeln!(
        md,
        "Records: {} Siam Rath (`pli/siam`). Tokens: runs of letters, digits and Thai marks (punctuation such as `(`, `[` splits). \
         `v1` = `pli_thai1_stem`. Contains = the query with phinthu as a substring of the text. Missed = Contains docs \
         the candidate does not find. \"Same\" = the phinthu-less spelling finds exactly the same docs.\n",
        texts.len()
    );

    let mut q_tsv = String::from("candidate\tquery\tdocs_found\tdocs_found_without_phinthu\tsame\tdocs_contains\tdocs_missed\tterm\n");
    let mut summary: Vec<(String, usize, usize, usize, usize, usize)> = Vec::new();

    let contains: Vec<HashSet<u32>> = PALI_QUERIES
        .iter()
        .map(|q| texts.iter().enumerate().filter(|(_, t)| t.contains(q)).map(|(i, _)| i as u32).collect())
        .collect();

    // v1 first, then A–E.
    let mut all: Vec<(String, TermCorpus, Box<dyn Fn(&str) -> Vec<String>>)> = Vec::new();
    {
        let seqs: Vec<Vec<String>> = texts.iter().map(|t| v1_terms(t)).collect();
        let corpus = TermCorpus::build(seqs);
        let ram2 = Index::create_in_ram(simsapa_backend::search::schema::build_sutta_schema_for_target("pli", "pli.thai_tipitaka"));
        register_tokenizers(&ram2, "pli");
        let an = std::cell::RefCell::new(ram2.tokenizers().get("pli_thai1_stem").ok_or("pli_thai1_stem is not registered")?);
        let qf = move |q: &str| -> Vec<String> {
            let mut a = an.borrow_mut();
            let mut s = a.token_stream(q);
            let mut out = Vec::new();
            while s.advance() {
                out.push(s.token().text.clone());
            }
            out
        };
        all.push(("v1".to_string(), corpus, Box::new(qf)));
    }
    for (name, map) in &terms_by_cand {
        let seqs: Vec<Vec<String>> =
            texts.iter().map(|t| word_runs(t).into_iter().filter_map(|w| map.get(w).cloned().flatten()).collect()).collect();
        let f = s2_candidates().into_iter().find(|(n, _)| n == name).map(|(_, f)| f).ok_or("candidate")?;
        let qf = move |q: &str| -> Vec<String> { word_runs(q).into_iter().filter_map(f).collect() };
        all.push((name.to_string(), TermCorpus::build(seqs), Box::new(qf)));
    }

    for (name, corpus, qf) in &all {
        let (mut found_sum, mut contains_sum, mut missed_sum, mut same_n, mut zero_n) = (0, 0, 0, 0, 0);
        for (qi, &q) in PALI_QUERIES.iter().enumerate() {
            let without: String = q.chars().filter(|&c| c != PHINTHU).collect();
            let qt = qf(q);
            let found = corpus.docs_with_run(&qt);
            let found_without = corpus.docs_with_run(&qf(&without));
            let missed = contains[qi].difference(&found).count();
            let same = found == found_without;
            found_sum += found.len();
            contains_sum += contains[qi].len();
            missed_sum += missed;
            same_n += same as usize;
            zero_n += (found.is_empty() && !contains[qi].is_empty()) as usize;
            let _ = writeln!(
                q_tsv,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}",
                name, q, found.len(), found_without.len(), same, contains[qi].len(), missed, qt.join(" ")
            );
        }
        summary.push((name.clone(), found_sum, contains_sum, missed_sum, same_n, zero_n));
    }

    let _ = writeln!(md, "## Pāli query list ({} queries)\n", PALI_QUERIES.len());
    let _ = writeln!(md, "| Candidate | Docs found | Contains | Missed | Same without phinthu | Queries with 0 found (Contains > 0) |");
    let _ = writeln!(md, "|---|---|---|---|---|---|");
    for (n, f, c, m, s, z) in &summary {
        let _ = writeln!(md, "| {} | {} | {} | {} | {} / {} | {} |", n, f, c, m, s, PALI_QUERIES.len(), z);
    }
    let _ = writeln!(md, "\nPer query (docs found / phinthu-less / Contains):\n");
    let _ = writeln!(md, "| Query | {} |", all.iter().map(|(n, _, _)| n.as_str()).collect::<Vec<_>>().join(" | "));
    let _ = writeln!(md, "|---|{}", "---|".repeat(all.len()));
    for (qi, &q) in PALI_QUERIES.iter().enumerate() {
        let without: String = q.chars().filter(|&c| c != PHINTHU).collect();
        let cells: Vec<String> = all
            .iter()
            .map(|(_, corpus, qf)| {
                format!("{} / {} / {}", corpus.docs_with_run(&qf(q)).len(), corpus.docs_with_run(&qf(&without)).len(), contains[qi].len())
            })
            .collect();
        let _ = writeln!(md, "| {} | {} |", q, cells.join(" | "));
    }

    // Merges beyond A: different A-terms that B / C / D join, and A-terms they split.
    let a_map = &terms_by_cand[0].1;
    let freq: HashMap<&str, usize> = surface_list.iter().map(|(w, n)| (w.as_str(), *n)).collect();
    let _ = writeln!(md, "\n## Different words merged\n");
    let _ = writeln!(md, "A's merges are the Pāli stemmer's (as `pli_stem` on Roman text). For B, C, D: the A-terms they join \
        into one term (pairs of A-terms, each shown by its most frequent token that has the joined term), and the A-terms whose tokens they split \
        over two or more terms. A sample of 200 joined pairs per candidate (seed 42) is in `s2_merged_pairs.tsv` for hand review.\n");
    let _ = writeln!(md, "| Candidate | Terms | A-terms joined (pairs) | A-terms split |");
    let _ = writeln!(md, "|---|---|---|---|");
    let a_terms: HashSet<&String> = a_map.values().flatten().collect();
    let _ = writeln!(md, "| A | {} | – | – |", a_terms.len());
    let mut pairs_tsv = String::from("candidate\tterm\ttoken_1\troman_1\tfreq_1\ttoken_2\troman_2\tfreq_2\tverdict\n");
    for (name, map) in terms_by_cand.iter().skip(1) {
        let mut groups: HashMap<&str, HashSet<&str>> = HashMap::new();
        let mut a_to_x: HashMap<&str, HashSet<&str>> = HashMap::new();
        // (term, A-term) → the most frequent token with both: the tokens that
        // really meet in this term (an A-term's most frequent token may go to
        // another term when the candidate splits it).
        let mut ax_rep: HashMap<(&str, &str), (&str, usize)> = HashMap::new();
        for (w, n) in &surface_list {
            if let (Some(Some(a)), Some(Some(x))) = (a_map.get(w), map.get(w)) {
                groups.entry(x.as_str()).or_default().insert(a.as_str());
                a_to_x.entry(a.as_str()).or_default().insert(x.as_str());
                let e = ax_rep.entry((x.as_str(), a.as_str())).or_insert((w.as_str(), 0));
                if *n > e.1 {
                    *e = (w.as_str(), *n);
                }
            }
        }
        let terms: HashSet<&String> = map.values().flatten().collect();
        let mut pairs: Vec<(&str, &str, &str)> = Vec::new();
        let mut keys: Vec<&&str> = groups.keys().collect();
        keys.sort();
        for x in keys {
            let mut members: Vec<&str> = groups[*x].iter().copied().collect();
            if members.len() < 2 {
                continue;
            }
            members.sort();
            for i in 0..members.len() {
                for j in i + 1..members.len() {
                    pairs.push((x, members[i], members[j]));
                }
            }
        }
        let split = a_to_x.values().filter(|s| s.len() > 1).count();
        let _ = writeln!(md, "| {} | {} | {} | {} |", name, terms.len(), pairs.len(), split);

        let mut rng = SplitMix(42);
        for i in (1..pairs.len()).rev() {
            let j = (rng.next() % (i as u64 + 1)) as usize;
            pairs.swap(i, j);
        }
        for (x, a1, a2) in pairs.iter().take(200) {
            let (t1, _) = ax_rep[&(*x, *a1)];
            let (t2, _) = ax_rep[&(*x, *a2)];
            let _ = writeln!(
                pairs_tsv,
                "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t",
                name, x, t1, thai_pali_to_roman(t1), freq[t1], t2, thai_pali_to_roman(t2), freq[t2]
            );
        }
    }

    let _ = writeln!(md, "\n## Roman-script queries (FR-5.3)\n");
    let _ = writeln!(md, "| Query | {} |", all.iter().map(|(n, _, _)| n.as_str()).collect::<Vec<_>>().join(" | "));
    let _ = writeln!(md, "|---|{}", "---|".repeat(all.len()));
    for &q in ROMAN_QUERIES {
        let cells: Vec<String> = all
            .iter()
            .map(|(_, corpus, qf)| {
                let t = qf(q);
                format!("`{}` ({} docs)", t.join(" "), if t.is_empty() { 0 } else { corpus.docs_with_run(&t).len() })
            })
            .collect();
        let _ = writeln!(md, "| {} | {} |", q, cells.join(" | "));
    }
    let _ = writeln!(md, "\n## Digits\n");
    for (name, f) in s2_candidates() {
        let _ = writeln!(md, "- {}: `4` → {:?}, `๔` → {:?}", name, f("4"), f("๔"));
    }

    write_file(&args.out_dir, "s2.md", &md)?;
    write_file(&args.out_dir, "s2_queries.tsv", &q_tsv)?;
    write_file(&args.out_dir, "s2_merged_pairs.tsv", &pairs_tsv)?;
    Ok(())
}

fn main() {
    let args = match parse_args() {
        Ok(a) => a,
        Err(e) => {
            out!("{}", e);
            std::process::exit(2);
        }
    };
    let result = (|| -> AnyResult<()> {
        std::fs::create_dir_all(&args.out_dir)?;
        let mut conn = open_read_only(&args.db)?;
        if args.s1 {
            run_s1(&mut conn, &args)?;
        }
        if args.s2 {
            run_s2(&mut conn, &args)?;
        }
        if args.mbu {
            run_mbu(&mut conn, &args)?;
        }
        Ok(())
    })();
    if let Err(e) = result {
        out!("Error: {}", e);
        std::process::exit(1);
    }
}
