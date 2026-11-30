//! The Thai Tipiṭaka bundle step: the records of the Siam Rath Pāli and the
//! Royal, MCU and Mahamakut translations, rendered from the alignment tool's
//! database (`thai-tipitaka/thai-tipitaka-aligned.sqlite3`, written by
//! `thai-tipitaka-parser`).
//!
//! The aligned database holds structured text: placements (one per edition and
//! SuttaCentral uid), their blocks and footnotes, and the acceptance of each
//! edition and collection. Its contract is the tool's `docs/aligned-db.md`.
//! Only accepted collections are read. This module owns the app's markup:
//! headings, paragraph anchors (`id="siam-<n>"`), and footnotes as per-record
//! endnotes.
//!
//! The Mahamakut commentary comes as sections, each with the mūla suttas it
//! comments on. They are merged here into one record per CST aṭṭhakathā unit
//! (`mn1.att/th/mbu`, `an1.1-10.att/th/mbu`), the unit found through the
//! `att` rows of `cst_commentaries` ([`build_commentary_records`]). See
//! docs/thai-tipitaka-bundle.md.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use std::sync::LazyLock;

use anyhow::{bail, Context, Result};
use diesel::prelude::*;
use diesel::sql_query;
use diesel::sql_types::{Integer, Nullable, Text};
use regex::Regex;

use simsapa_backend::db::appdata_models::NewSutta;
use simsapa_backend::db::appdata_schema::suttas;
use simsapa_backend::footnotes::{footnote_id_prefix, marker_html};
use simsapa_backend::helpers::sutta_html_to_plain_text;
use simsapa_backend::db::fts_scripts::{analyze_db, vacuum_db};
use simsapa_backend::logger;
use simsapa_backend::thai_pali::thai_digits;

use crate::bootstrap::helpers::{uid_to_nikaya, uid_to_ref, SuttaData};
use crate::bootstrap::suttacentral::SC_ROYAL_THAI_SOURCE;
use crate::bootstrap::suttas_core::sqlite_readonly_uri;

/// The aligned database's `meta.schema_version` this module reads. A new
/// version from the tool means a matching change here.
pub const ALIGNED_SCHEMA_VERSION: &str = "1";

/// The collections in canon order, as the aligned database names them.
pub const COLLECTION_ORDER: [&str; 7] = ["vinaya", "dn", "mn", "sn", "an", "kn", "abhidhamma"];

/// The D-tipitaka origin, named in every record's `source_info`.
const ORIGIN: &str = "Digital text: E-Tipitaka 2.1.0, via D-tipitaka (https://github.com/kit119/D-tipitaka).";

/// One edition of the bundle: its source label in uids, the language of its
/// records, and its attribution.
pub struct Edition {
    pub code: &'static str,
    pub language: &'static str,
    /// The `lang` attribute of the record's `<article>`.
    pub html_lang: &'static str,
    pub source_info: &'static str,
    pub copyright: Option<&'static str>,
}

/// In the order the records are written. The source labels are the ones in
/// `simsapa_backend::sutta_bundles::SUTTA_BUNDLES`.
pub const EDITIONS: [Edition; 4] = [
    Edition {
        code: "siam",
        language: "pli",
        html_lang: "pi",
        source_info: "Siam Rath edition of the Pāli Tipiṭaka (พระไตรปิฎกภาษาบาลี ฉบับสยามรัฐ), B.E. 2468–2471, in Thai script.",
        copyright: None,
    },
    Edition {
        code: "royal",
        language: "th",
        html_lang: "th",
        source_info: "Royal Thai translation of the Tipiṭaka (พระไตรปิฎกภาษาไทย ฉบับหลวง), B.E. 2525.",
        copyright: Some("Department of Religious Affairs (กรมการศาสนา)"),
    },
    Edition {
        code: "mcu",
        language: "th",
        html_lang: "th",
        source_info: "Thai translation of the Tipiṭaka, Mahachulalongkornrajavidyalaya University edition (พระไตรปิฎกภาษาไทย ฉบับมหาจุฬาลงกรณราชวิทยาลัย).",
        copyright: Some("Mahachulalongkornrajavidyalaya University (มหาวิทยาลัยมหาจุฬาลงกรณราชวิทยาลัย)"),
    },
    Edition {
        code: "mbu",
        language: "th",
        html_lang: "th",
        source_info: "Thai translation of the Tipiṭaka with commentaries, Mahamakut Buddhist University edition (พระไตรปิฎกและอรรถกถาแปล ฉบับมหามกุฏราชวิทยาลัย).",
        copyright: Some("Mahamakut Buddhist University (มหามกุฏราชวิทยาลัย)"),
    },
];

pub fn edition(code: &str) -> Option<&'static Edition> {
    EDITIONS.iter().find(|e| e.code == code)
}

// === Reading the aligned database ===

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: String,
    pub paragraph_number: Option<i32>,
    pub paragraph_number_end: Option<i32>,
    pub own_number: Option<i32>,
    pub text: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Note {
    pub key: String,
    pub marker: String,
    pub text: String,
}

#[derive(Debug, Clone)]
pub struct Placement {
    pub id: i32,
    pub edition: String,
    pub collection: String,
    pub sc_uid: String,
    pub method: String,
    pub sort_index: i32,
    /// The edition's own heading for the sutta. Can be empty (the tool's
    /// `heading_not_at_boundary`).
    pub title: String,
    pub blocks: Vec<Block>,
    pub notes: Vec<Note>,
}

/// An edition and collection that is not read: `failed` or `not_attempted`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LeftOut {
    pub edition: String,
    pub collection: String,
    pub status: String,
    pub reason: String,
}

/// One Mahamakut commentary section: the commentary on its suttas, or a book or
/// vagga introduction (placed before the commentary on the vagga's first sutta).
#[derive(Debug, Clone)]
pub struct CommentarySection {
    pub collection: String,
    pub sort_index: i32,
    /// The opening heading, without its number and footnote references.
    pub heading: String,
    pub is_introduction: bool,
    /// The mūla suttas it comments on, in order.
    pub sc_uids: Vec<String>,
    pub blocks: Vec<Block>,
    pub notes: Vec<Note>,
}

#[derive(Debug, Clone)]
pub struct AlignedData {
    /// Accepted placements, by edition (in [`EDITIONS`] order), collection (in
    /// [`COLLECTION_ORDER`]) and the tool's `sort_index`.
    pub placements: Vec<Placement>,
    /// The commentary sections of the collections whose Mahamakut canon is
    /// accepted, by collection and the tool's `sort_index` (reading order).
    pub commentary_sections: Vec<CommentarySection>,
    pub left_out: Vec<LeftOut>,
}

impl AlignedData {
    /// The accepted collections, in canon order.
    pub fn collections(&self) -> Vec<String> {
        let present: HashSet<&str> = self.placements.iter().map(|p| p.collection.as_str()).collect();
        COLLECTION_ORDER.iter().filter(|c| present.contains(*c)).map(|c| c.to_string()).collect()
    }
}

#[derive(QueryableByName)]
struct MetaRow {
    #[diesel(sql_type = Text)]
    value: String,
}

#[derive(QueryableByName)]
struct AcceptanceRow {
    #[diesel(sql_type = Text)]
    edition: String,
    #[diesel(sql_type = Text)]
    collection: String,
    #[diesel(sql_type = Text)]
    status: String,
    #[diesel(sql_type = Text)]
    reason: String,
}

#[derive(QueryableByName)]
struct PlacementRow {
    #[diesel(sql_type = Integer)]
    id: i32,
    #[diesel(sql_type = Text)]
    edition: String,
    #[diesel(sql_type = Text)]
    collection: String,
    #[diesel(sql_type = Text)]
    sc_uid: String,
    #[diesel(sql_type = Text)]
    method: String,
    #[diesel(sql_type = Integer)]
    sort_index: i32,
    #[diesel(sql_type = Text)]
    title: String,
}

#[derive(QueryableByName)]
struct BlockRow {
    /// The `placement_id` or `section_id`, as the query names it.
    #[diesel(sql_type = Integer)]
    owner_id: i32,
    #[diesel(sql_type = Text)]
    kind: String,
    #[diesel(sql_type = Nullable<Integer>)]
    paragraph_number: Option<i32>,
    #[diesel(sql_type = Nullable<Integer>)]
    paragraph_number_end: Option<i32>,
    #[diesel(sql_type = Nullable<Integer>)]
    own_number: Option<i32>,
    #[diesel(sql_type = Text)]
    text: String,
}

#[derive(QueryableByName)]
struct SectionRow {
    #[diesel(sql_type = Integer)]
    id: i32,
    #[diesel(sql_type = Text)]
    collection: String,
    #[diesel(sql_type = Integer)]
    sort_index: i32,
    #[diesel(sql_type = Text)]
    heading: String,
    #[diesel(sql_type = Integer)]
    is_introduction: i32,
}

#[derive(QueryableByName)]
struct SectionUidRow {
    #[diesel(sql_type = Integer)]
    section_id: i32,
    #[diesel(sql_type = Text)]
    sc_uid: String,
}

#[derive(QueryableByName)]
struct NoteRow {
    #[diesel(sql_type = Integer)]
    owner_id: i32,
    #[diesel(sql_type = Text)]
    key: String,
    #[diesel(sql_type = Text)]
    marker: String,
    #[diesel(sql_type = Text)]
    text: String,
}

/// Opens the aligned database read-only.
pub fn open_aligned_db(path: &Path) -> Result<SqliteConnection> {
    if !matches!(path.try_exists(), Ok(true)) {
        bail!(
            "The Thai Tipiṭaka aligned database is missing: {} (run `thai-tipitaka-parser align`)",
            path.display()
        );
    }
    let uri = sqlite_readonly_uri(path)?;
    SqliteConnection::establish(&uri).with_context(|| format!("Cannot open {}", path.display()))
}

/// Reads the accepted placements with their blocks and notes.
pub fn read_aligned(conn: &mut SqliteConnection) -> Result<AlignedData> {
    let version: Vec<MetaRow> = sql_query("SELECT value FROM meta WHERE key = 'schema_version'")
        .load(conn)
        .context("Cannot read the aligned database's meta table")?;
    match version.first() {
        Some(v) if v.value == ALIGNED_SCHEMA_VERSION => {}
        Some(v) => bail!(
            "The aligned database has schema version {}, this bootstrap reads version {}",
            v.value,
            ALIGNED_SCHEMA_VERSION
        ),
        None => bail!("The aligned database has no schema_version in its meta table"),
    }

    let acceptance: Vec<AcceptanceRow> =
        sql_query("SELECT edition, collection, status, reason FROM acceptance ORDER BY edition, collection")
            .load(conn)?;
    let accepted: HashSet<(String, String)> = acceptance
        .iter()
        .filter(|a| a.status == "accepted")
        .map(|a| (a.edition.clone(), a.collection.clone()))
        .collect();
    let left_out: Vec<LeftOut> = acceptance
        .into_iter()
        .filter(|a| a.status != "accepted")
        .map(|a| LeftOut { edition: a.edition, collection: a.collection, status: a.status, reason: a.reason })
        .collect();

    let rows: Vec<PlacementRow> =
        sql_query("SELECT id, edition, collection, sc_uid, method, sort_index, title FROM placements").load(conn)?;

    let (mut blocks, mut notes) = read_owner_text(conn, "placement_id")?;

    let rank = |edition: &str, collection: &str| {
        (
            EDITIONS.iter().position(|e| e.code == edition).unwrap_or(usize::MAX),
            COLLECTION_ORDER.iter().position(|c| *c == collection).unwrap_or(usize::MAX),
        )
    };
    let mut placements: Vec<Placement> = rows
        .into_iter()
        .filter(|r| accepted.contains(&(r.edition.clone(), r.collection.clone())))
        .map(|r| Placement {
            blocks: blocks.remove(&r.id).unwrap_or_default(),
            notes: notes.remove(&r.id).unwrap_or_default(),
            id: r.id,
            edition: r.edition,
            collection: r.collection,
            sc_uid: r.sc_uid,
            method: r.method,
            sort_index: r.sort_index,
            title: r.title,
        })
        .collect();
    placements.sort_by_key(|p| (rank(&p.edition, &p.collection), p.sort_index));

    for p in &placements {
        if edition(&p.edition).is_none() {
            bail!("The aligned database has an unknown edition: {}", p.edition);
        }
    }

    // The commentary goes with the Mahamakut canon: read where it is accepted.
    let section_rows: Vec<SectionRow> =
        sql_query("SELECT id, collection, sort_index, heading, is_introduction FROM commentary_sections").load(conn)?;
    let mut section_uids: HashMap<i32, Vec<String>> = HashMap::new();
    let uid_rows: Vec<SectionUidRow> =
        sql_query("SELECT section_id, sc_uid FROM commentary_section_uids ORDER BY section_id, seq").load(conn)?;
    for r in uid_rows {
        section_uids.entry(r.section_id).or_default().push(r.sc_uid);
    }
    let (mut section_blocks, mut section_notes) = read_owner_text(conn, "section_id")?;
    let mut commentary_sections: Vec<CommentarySection> = section_rows
        .into_iter()
        .filter(|r| accepted.contains(&("mbu".to_string(), r.collection.clone())))
        .map(|r| CommentarySection {
            blocks: section_blocks.remove(&r.id).unwrap_or_default(),
            notes: section_notes.remove(&r.id).unwrap_or_default(),
            sc_uids: section_uids.remove(&r.id).unwrap_or_default(),
            collection: r.collection,
            sort_index: r.sort_index,
            heading: r.heading,
            is_introduction: r.is_introduction != 0,
        })
        .collect();
    commentary_sections.sort_by_key(|s| (rank("mbu", &s.collection).1, s.sort_index));
    if let Some(s) = commentary_sections.iter().find(|s| s.sc_uids.is_empty()) {
        bail!("The aligned database has a commentary section with no sutta: {}", s.heading);
    }

    Ok(AlignedData { placements, commentary_sections, left_out })
}

/// The blocks and footnotes of every placement or every commentary section
/// (`owner` is `placement_id` or `section_id`), by owner id, in order.
#[allow(clippy::type_complexity)]
fn read_owner_text(
    conn: &mut SqliteConnection,
    owner: &str,
) -> Result<(HashMap<i32, Vec<Block>>, HashMap<i32, Vec<Note>>)> {
    let mut blocks: HashMap<i32, Vec<Block>> = HashMap::new();
    let block_rows: Vec<BlockRow> = sql_query(format!(
        "SELECT {owner} AS owner_id, kind, paragraph_number, paragraph_number_end, own_number, text \
         FROM blocks WHERE {owner} IS NOT NULL ORDER BY {owner}, seq"
    ))
    .load(conn)?;
    for b in block_rows {
        blocks.entry(b.owner_id).or_default().push(Block {
            kind: b.kind,
            paragraph_number: b.paragraph_number,
            paragraph_number_end: b.paragraph_number_end,
            own_number: b.own_number,
            text: b.text,
        });
    }

    let mut notes: HashMap<i32, Vec<Note>> = HashMap::new();
    let note_rows: Vec<NoteRow> = sql_query(format!(
        "SELECT {owner} AS owner_id, key, marker, text FROM footnotes WHERE {owner} IS NOT NULL ORDER BY {owner}, seq"
    ))
    .load(conn)?;
    for n in note_rows {
        notes.entry(n.owner_id).or_default().push(Note { key: n.key, marker: n.marker, text: n.text });
    }
    Ok((blocks, notes))
}

// === Rendering ===

fn escape(text: &str) -> String {
    html_escape::encode_text(text).into_owned()
}

static RE_FN_REF: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\{\{fn:([^}]+)\}\}").unwrap());

/// Numbers the notes of one record in reading order and writes their markers.
struct NoteWriter<'a> {
    notes: &'a [Note],
    id_prefix: String,
    /// Note key → its number in this record.
    numbers: HashMap<&'a str, u32>,
    /// The notes in number order.
    order: Vec<&'a Note>,
    context: String,
}

impl<'a> NoteWriter<'a> {
    fn new(notes: &'a [Note], uid: &str) -> Self {
        NoteWriter {
            notes,
            id_prefix: footnote_id_prefix(uid),
            numbers: HashMap::new(),
            order: Vec::new(),
            context: uid.to_string(),
        }
    }

    /// The block text, escaped, with each `{{fn:<key>}}` replaced by its
    /// marker. A second reference to a note gets a marker without an `id`, so
    /// ids stay unique and the definition's link leads to the first.
    fn text_html(&mut self, text: &str) -> String {
        let mut out = String::with_capacity(text.len() + 64);
        let mut last = 0;
        for caps in RE_FN_REF.captures_iter(text) {
            let m = caps.get(0).unwrap();
            out.push_str(&escape(&text[last..m.start()]));
            last = m.end();
            let key = caps.get(1).unwrap().as_str();
            let Some(note) = self.notes.iter().find(|n| n.key == key) else {
                logger::warn(&format!("{}: footnote reference {} has no note; left out", self.context, key));
                continue;
            };
            match self.numbers.get(note.key.as_str()) {
                Some(&n) => out.push_str(&format!(
                    "<span class='footnote-reference'><a href='#fn-{}-{}'>{}</a></span>",
                    self.id_prefix, n, n
                )),
                None => {
                    let n = self.order.len() as u32 + 1;
                    self.numbers.insert(note.key.as_str(), n);
                    self.order.push(note);
                    out.push_str(&marker_html(n, &self.id_prefix));
                }
            }
        }
        out.push_str(&escape(&text[last..]));
        out
    }

    /// The endnotes: the referenced notes in reading order, then the notes no
    /// text refers to, in the tool's order.
    fn definitions_html(mut self) -> String {
        for note in self.notes {
            if !self.numbers.contains_key(note.key.as_str()) {
                let n = self.order.len() as u32 + 1;
                self.numbers.insert(note.key.as_str(), n);
                self.order.push(note);
            }
        }
        let notes: Vec<simsapa_backend::footnotes::Footnote> = self
            .order
            .iter()
            .enumerate()
            .map(|(i, note)| simsapa_backend::footnotes::Footnote {
                number: i as u32 + 1,
                word_index: None,
                editor: false,
                html: escape(&note.text),
            })
            .collect();
        simsapa_backend::footnotes::definitions_html(&notes, &self.id_prefix, None)
    }
}

/// The paragraph numbers in front of a `paragraph` block. The Siam Rath
/// number gets the anchor `siam-<n>` and is shown in Thai digits, in `[ ]`;
/// MCU prints it in `{ }` after its own number `[n]`, which has no anchor,
/// and gives it the class `siam-ref`, so the page can set it apart from the
/// edition's own number. When one paragraph carries several numbers, each
/// gets its own anchor.
fn paragraph_numbers_html(edition: &str, block: &Block) -> String {
    let Some(first) = block.paragraph_number else {
        return String::new();
    };
    let last = block.paragraph_number_end.filter(|&e| e > first).unwrap_or(first);
    let (open, close, class) = if edition == "mcu" {
        ('{', '}', "paranum siam-ref")
    } else {
        ('[', ']', "paranum")
    };
    let mut out = String::new();
    if edition == "mcu"
        && let Some(own) = block.own_number
    {
        out.push_str(&format!("<span class='paranum'>[{}]</span> ", thai_digits(own as u32)));
    }
    for n in first..=last {
        out.push_str(&format!(
            "<span class='{}' id='siam-{}'>{}{}{}</span>",
            class,
            n,
            open,
            thai_digits(n as u32),
            close
        ));
    }
    out.push(' ');
    out
}

/// The index of the block that prints the sutta's title: the first heading or
/// text block before the first numbered paragraph whose text is the
/// placement's title.
fn title_block_index(placement: &Placement) -> Option<usize> {
    if placement.title.is_empty() {
        return None;
    }
    placement
        .blocks
        .iter()
        .take_while(|b| b.kind != "paragraph")
        .position(|b| (b.kind == "heading" || b.kind == "text") && b.text == placement.title)
}

/// A record's `content_html`.
///
/// The blocks before the title (book, vagga and volume headings) go into the
/// `<header>` list, the title is the `<h1>`, and the rest is the body. When no
/// block prints the title, every block is in the body.
pub fn render_html(placement: &Placement, uid: &str) -> String {
    let edition = edition(&placement.edition).map(|e| e.html_lang).unwrap_or("th");
    let mut notes = NoteWriter::new(&placement.notes, uid);
    let title_idx = title_block_index(placement);

    let mut html = String::new();
    html.push_str("<div class=\"suttacentral html-text thai-tipitaka\">\n");
    html.push_str(&format!("<article id='{}' lang='{}'>\n", escape(&placement.sc_uid), edition));

    let body_start = match title_idx {
        Some(i) => {
            html.push_str("<header>\n");
            if i > 0 {
                html.push_str("<ul>\n");
                for b in &placement.blocks[..i] {
                    html.push_str(&format!("<li>{}</li>\n", notes.text_html(&b.text)));
                }
                html.push_str("</ul>\n");
            }
            html.push_str(&format!(
                "<h1 class='sutta-title'>{}</h1>\n",
                notes.text_html(&placement.blocks[i].text)
            ));
            html.push_str("</header>\n");
            i + 1
        }
        None => 0,
    };

    for b in &placement.blocks[body_start..] {
        match b.kind.as_str() {
            "heading" => html.push_str(&format!("<h2>{}</h2>\n", notes.text_html(&b.text))),
            "paragraph" => html.push_str(&format!(
                "<p>{}{}</p>\n",
                paragraph_numbers_html(&placement.edition, b),
                notes.text_html(&b.text)
            )),
            "end_line" => html.push_str(&format!("<p class='end-line'>{}</p>\n", notes.text_html(&b.text))),
            "verse" => {
                // One verse line per `\n`, its pādas separated by `\t`: each
                // pāda is shown on its own line.
                html.push_str("<blockquote class='gatha'>");
                for line in b.text.split('\n') {
                    for pada in line.split('\t').map(str::trim).filter(|p| !p.is_empty()) {
                        html.push_str(&format!("<span class='verse-line'>{}</span>", notes.text_html(pada)));
                    }
                }
                html.push_str("</blockquote>\n");
            }
            _ => html.push_str(&format!("<p>{}</p>\n", notes.text_html(&b.text))),
        }
    }

    html.push_str(&notes.definitions_html());
    html.push_str("\n</article>\n</div>\n");
    html
}

/// The parts of a record that stay out of `content_plain`: the endnotes, the
/// note markers (their numbers would run into the words around them) and the
/// paragraph numbers. Matched in the markup [`render_html`] writes, which
/// nests none of them.
static RE_NOT_PLAIN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?s)<section class='ssp-footnotes'>.*?</section>|<span class='footnote-reference'>.*?</span>|<span class='paranum[^']*'[^>]*>.*?</span>",
    )
    .unwrap()
});

/// A record's `content_plain`: the text processing of every other record
/// (`sutta_html_to_plain_text()`). The header list (book and vagga headings)
/// is left out there, the title kept. Thai script is kept as it is.
pub fn render_plain(content_html: &str) -> String {
    sutta_html_to_plain_text(&RE_NOT_PLAIN.replace_all(content_html, " "))
}

// === Records ===

/// One bundle record, ready to insert.
#[derive(Debug, Clone)]
pub struct BundleRecord {
    pub uid: String,
    pub sutta_ref: String,
    pub nikaya: String,
    pub language: &'static str,
    pub source_uid: &'static str,
    pub title: Option<String>,
    pub title_pali: Option<String>,
    pub content_html: String,
    pub content_plain: String,
    pub sutta_range_group: Option<String>,
    pub sutta_range_start: Option<i32>,
    pub sutta_range_end: Option<i32>,
    pub source_info: String,
    pub copyright: Option<&'static str>,
}

impl BundleRecord {
    pub fn to_new_sutta(&self) -> NewSutta<'_> {
        NewSutta {
            uid: &self.uid,
            sutta_ref: &self.sutta_ref,
            nikaya: &self.nikaya,
            language: self.language,
            group_path: None,
            group_index: None,
            order_index: None,
            sutta_range_group: self.sutta_range_group.as_deref(),
            sutta_range_start: self.sutta_range_start,
            sutta_range_end: self.sutta_range_end,
            title: self.title.as_deref(),
            // The Thai title unchanged: ASCII folding has nothing to fold in it.
            title_ascii: self.title.as_deref(),
            title_pali: self.title_pali.as_deref(),
            title_trans: None,
            description: None,
            content_plain: Some(&self.content_plain),
            content_html: Some(&self.content_html),
            content_json: None,
            content_json_tmpl: None,
            source_uid: Some(self.source_uid),
            source_info: Some(&self.source_info),
            source_language: if self.language == "pli" { None } else { Some("pli") },
            message: None,
            copyright: self.copyright,
            license: None,
        }
    }
}

/// The `/pli/ms` titles, keyed by SuttaCentral uid (`mn1`), from the appdata
/// being built.
pub fn load_pali_titles(conn: &mut SqliteConnection) -> Result<HashMap<String, String>> {
    let rows: Vec<(String, Option<String>)> = suttas::table
        .filter(suttas::uid.like("%/pli/ms"))
        .select((suttas::uid, suttas::title))
        .load(conn)?;
    Ok(rows
        .into_iter()
        .filter_map(|(uid, title)| {
            let title = title.filter(|t| !t.is_empty())?;
            Some((uid.strip_suffix("/pli/ms")?.to_string(), title))
        })
        .collect())
}

/// The record title: the edition's own heading, or, where the edition prints
/// none at the boundary, another Thai edition's heading for the same sutta.
fn record_title(placement: &Placement, thai_titles: &BTreeMap<(&str, &str), &str>) -> Option<String> {
    if !placement.title.is_empty() {
        return Some(placement.title.clone());
    }
    if placement.edition == "siam" {
        return None;
    }
    ["royal", "mcu", "mbu"]
        .iter()
        .filter_map(|e| thai_titles.get(&(*e, placement.sc_uid.as_str())))
        .find(|t| !t.is_empty())
        .map(|t| t.to_string())
}

/// The bundle's records, one per accepted placement, in the order of
/// [`AlignedData::placements`].
pub fn build_records(aligned: &AlignedData, pali_titles: &HashMap<String, String>) -> Vec<BundleRecord> {
    let thai_titles: BTreeMap<(&str, &str), &str> = aligned
        .placements
        .iter()
        .filter(|p| p.edition != "siam")
        .map(|p| ((p.edition.as_str(), p.sc_uid.as_str()), p.title.as_str()))
        .collect();

    aligned
        .placements
        .iter()
        .map(|p| {
            let ed = edition(&p.edition).expect("editions are checked in read_aligned()");
            let uid = format!("{}/{}/{}", p.sc_uid, ed.language, ed.code);
            let content_html = render_html(p, &uid);
            let content_plain = render_plain(&content_html);
            let (sutta_range_group, sutta_range_start, sutta_range_end) = SuttaData::parse_range_from_uid(&p.sc_uid);
            BundleRecord {
                sutta_ref: uid_to_ref(&p.sc_uid),
                nikaya: uid_to_nikaya(&p.sc_uid),
                language: ed.language,
                source_uid: ed.code,
                title: record_title(p, &thai_titles),
                title_pali: pali_titles.get(&p.sc_uid).cloned(),
                content_html,
                content_plain,
                sutta_range_group,
                sutta_range_start,
                sutta_range_end,
                source_info: format!("{} {}", ed.source_info, ORIGIN),
                copyright: ed.copyright,
                uid,
            }
        })
        .collect()
}

/// What [`build_commentary_records`] could not place as asked, for the log.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CommentaryMergeReport {
    /// Sections whose first sutta has no CST aṭṭhakathā unit: left out.
    pub without_unit: Vec<(String, String)>,
    /// Sections whose suttas fall in several units: placed in the first
    /// sutta's unit. (heading, units)
    pub several_units: Vec<(String, Vec<String>)>,
}

/// The mūla text code a commentary unit comments on: `mn1.att` → `mn1`.
fn unit_base(unit: &str) -> &str {
    unit.strip_suffix(".att").unwrap_or(unit)
}

/// The Mahamakut commentary records, one per CST aṭṭhakathā unit
/// (`<text_code>/th/mbu`): the sections of each unit concatenated in reading
/// order, each into the unit of its first sutta. A book or vagga introduction
/// therefore opens the record of the vagga's first sutta, before the
/// commentary on it, as CST places them. `units` maps a mūla text code to its
/// unit (`mn1` → `mn1.att`, from the `att` rows of `cst_commentaries`).
pub fn build_commentary_records(
    aligned: &AlignedData,
    units: &HashMap<String, String>,
    pali_titles: &HashMap<String, String>,
) -> (Vec<BundleRecord>, CommentaryMergeReport) {
    let mut report = CommentaryMergeReport::default();
    let mut groups: Vec<(String, Vec<&CommentarySection>)> = Vec::new();
    for s in &aligned.commentary_sections {
        let Some(unit) = units.get(&s.sc_uids[0]) else {
            report.without_unit.push((s.sc_uids[0].clone(), s.heading.clone()));
            continue;
        };
        let mut all: Vec<String> = s.sc_uids.iter().filter_map(|u| units.get(u).cloned()).collect();
        all.dedup();
        if all.len() > 1 {
            report.several_units.push((s.heading.clone(), all));
        }
        match groups.iter_mut().find(|(u, _)| u == unit) {
            Some((_, list)) => list.push(s),
            None => groups.push((unit.clone(), vec![s])),
        }
    }

    let ed = edition("mbu").expect("mbu is an edition");
    let records = groups
        .into_iter()
        .map(|(unit, sections)| {
            let uid = format!("{}/{}/{}", unit, ed.language, ed.code);
            let first = sections.iter().find(|s| !s.is_introduction).copied().unwrap_or(sections[0]);
            let blocks: Vec<Block> = sections.iter().flat_map(|s| s.blocks.iter().cloned()).collect();
            // The first block is the record's `<h1>`: the opening heading, or
            // the introduction's first line when one opens the record.
            let placement = Placement {
                id: 0,
                edition: ed.code.to_string(),
                collection: first.collection.clone(),
                sc_uid: unit.clone(),
                method: String::new(),
                sort_index: first.sort_index,
                title: blocks.first().map(|b| b.text.clone()).unwrap_or_default(),
                notes: sections.iter().flat_map(|s| s.notes.iter().cloned()).collect(),
                blocks,
            };
            let content_html = render_html(&placement, &uid);
            let content_plain = render_plain(&content_html);
            let base = unit_base(&unit);
            let (sutta_range_group, sutta_range_start, sutta_range_end) = SuttaData::parse_range_from_uid(base);
            BundleRecord {
                sutta_ref: uid_to_ref(base),
                nikaya: uid_to_nikaya(base),
                language: ed.language,
                source_uid: ed.code,
                title: Some(first.heading.clone()),
                // As the other commentary translations: the mūla's title.
                title_pali: pali_titles.get(&first.sc_uids[0]).cloned(),
                content_html,
                content_plain,
                sutta_range_group,
                sutta_range_start,
                sutta_range_end,
                source_info: format!("{} {}", ed.source_info, ORIGIN),
                copyright: ed.copyright,
                uid,
            }
        })
        .collect();
    (records, report)
}

/// Logs the commentary sections that were left out or merged across units.
pub fn log_commentary_report(report: &CommentaryMergeReport) {
    for (sc_uid, heading) in &report.without_unit {
        logger::warn(&format!(
            "Thai Tipiṭaka: no CST aṭṭhakathā unit for {} in cst_commentaries; the commentary section `{}` is left out",
            sc_uid, heading
        ));
    }
    for (heading, units) in &report.several_units {
        logger::warn(&format!(
            "Thai Tipiṭaka: the commentary section `{}` covers the units {:?}; placed in the first",
            heading, units
        ));
    }
}

/// Inserts the records in one transaction.
pub fn insert_records(conn: &mut SqliteConnection, records: &[BundleRecord]) -> Result<usize> {
    conn.transaction(|conn| {
        for r in records {
            diesel::insert_into(suttas::table)
                .values(&r.to_new_sutta())
                .execute(conn)
                .with_context(|| format!("Cannot insert {}", r.uid))?;
        }
        Ok(records.len())
    })
}

// === The bundle database, archive and release sidecar ===

/// The bundle's code in `simsapa_backend::sutta_bundles::SUTTA_BUNDLES`.
pub const BUNDLE_CODE: &str = "thai_tipitaka";

/// `suttas_bundle_<code>.sqlite3`, the database in the bundle's archive.
pub fn bundle_db_file_name(code: &str) -> String {
    format!("suttas_bundle_{}.sqlite3", code)
}

/// The bundle code of a `suttas_bundle_<code>.sqlite3` file name.
pub fn bundle_code_from_db_file_name(file_name: &str) -> Option<&str> {
    file_name.strip_prefix("suttas_bundle_")?.strip_suffix(".sqlite3").filter(|c| !c.is_empty())
}

/// The app's FTS5 trigram index grows by about this fraction of the
/// `content_plain` bytes when the bundle's rows are imported (measured on the
/// language databases). Part of the `installed_bytes` estimate.
pub const TRIGRAM_GROWTH_RATIO: f64 = 0.12;

/// What `write_release_info()` needs to know of a bundle that the bundle
/// database alone does not tell, written beside it by the bundle step. The
/// index folders are deleted after archiving, before `write_release_info()`
/// runs, so their sizes are measured here.
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BundleSidecar {
    /// The bundle database, after `VACUUM` (unless `--skip-archives`).
    pub db_bytes: u64,
    /// The fulltext index folders in the archive, by folder name. Empty until
    /// the bundle ships its indexes.
    pub index_bytes: BTreeMap<String, u64>,
    pub content_plain_bytes: u64,
    /// The collections the bundle holds in any edition, in canon order.
    pub collections: Vec<String>,
}

impl BundleSidecar {
    /// The space the bundle takes once imported: the database, the index
    /// folders and the trigram index growth.
    pub fn installed_bytes(&self) -> u64 {
        self.db_bytes
            + self.index_bytes.values().sum::<u64>()
            + (self.content_plain_bytes as f64 * TRIGRAM_GROWTH_RATIO).round() as u64
    }

    /// The free space the install needs at its peak: the extracted database
    /// stays beside appdata until its rows are imported, so the installed size
    /// plus the database. The archive is deleted before the import, and the
    /// import's rollback journal stays under 5 MB (measured, see
    /// `docs/thai-tipitaka-bundle.md` §3).
    pub fn peak_bytes(&self) -> u64 {
        self.installed_bytes() + self.db_bytes
    }
}

/// `suttas_bundle_<code>.sizes.json`, beside the bundle database.
pub fn sidecar_path(bundle_db_path: &Path) -> PathBuf {
    let name = bundle_db_path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    bundle_db_path.with_file_name(name.replace(".sqlite3", ".sizes.json"))
}

pub fn write_sidecar(bundle_db_path: &Path, sidecar: &BundleSidecar) -> Result<()> {
    let path = sidecar_path(bundle_db_path);
    fs::write(&path, serde_json::to_string_pretty(sidecar)?)
        .with_context(|| format!("Cannot write {}", path.display()))
}

pub fn read_sidecar(bundle_db_path: &Path) -> Result<BundleSidecar> {
    let path = sidecar_path(bundle_db_path);
    let text = fs::read_to_string(&path).with_context(|| format!("Cannot read {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("Cannot parse {}", path.display()))
}

/// The nikayas (`dn`, `mn`) of the accepted Royal placements: their
/// SuttaCentral copies are left out of `suttas_lang_th`.
pub fn royal_nikayas(aligned: &AlignedData) -> BTreeSet<String> {
    aligned
        .placements
        .iter()
        .filter(|p| p.edition == "royal")
        .map(|p| uid_to_nikaya(&p.sc_uid))
        .collect()
}

/// Writes the bundle database: the appdata schema and the bundle's rows,
/// with no FTS5 table (the app's insert trigger indexes the rows on import).
/// An existing file is replaced.
pub fn write_bundle_db(db_path: &Path, records: &[BundleRecord]) -> Result<usize> {
    if matches!(db_path.try_exists(), Ok(true)) {
        fs::remove_file(db_path).with_context(|| format!("Cannot remove {}", db_path.display()))?;
    }
    let mut conn = super::create_database_connection(db_path)?;
    super::run_migrations(&mut conn)?;
    insert_records(&mut conn, records)
}

/// The rows per `source_uid` of a bundle database.
pub fn source_counts(db_path: &Path) -> Result<BTreeMap<String, i64>> {
    let mut conn = SqliteConnection::establish(&sqlite_readonly_uri(db_path)?)
        .with_context(|| format!("Cannot open {}", db_path.display()))?;
    let rows: Vec<(Option<String>, i64)> = suttas::table
        .group_by(suttas::source_uid)
        .select((suttas::source_uid, diesel::dsl::count_star()))
        .load(&mut conn)?;
    Ok(rows.into_iter().map(|(s, n)| (s.unwrap_or_default(), n)).collect())
}

/// Stops when a `suttas_lang_th` database holds SuttaCentral Royal texts
/// (`…/th/siam_rath`) of a nikaya the bundle carries in Royal: the release
/// would have that part of the Royal translation twice. Texts of the other
/// nikayas are expected (SuttaCentral Royal texts of a collection the bundle
/// has not accepted in Royal).
pub fn check_lang_th_without_bundled_royal(lang_th_db: &Path, nikayas: &BTreeSet<String>) -> Result<()> {
    if nikayas.is_empty() {
        return Ok(());
    }
    let mut conn = SqliteConnection::establish(&sqlite_readonly_uri(lang_th_db)?)
        .with_context(|| format!("Cannot open {}", lang_th_db.display()))?;
    let nikayas: Vec<&str> = nikayas.iter().map(|n| n.as_str()).collect();
    let duplicated: Vec<String> = suttas::table
        .filter(suttas::source_uid.eq(SC_ROYAL_THAI_SOURCE))
        .filter(suttas::nikaya.eq_any(&nikayas))
        .select(suttas::uid)
        .limit(5)
        .load(&mut conn)?;
    if !duplicated.is_empty() {
        bail!(
            "{} holds SuttaCentral Royal texts of {:?} (e.g. {}), which the Thai Tipiṭaka bundle also carries:              rebuild `th` together with the bundle (`--only-languages th`)",
            lang_th_db.display(),
            nikayas,
            duplicated.join(", ")
        );
    }
    Ok(())
}

/// Copies the alignment report (`.md`, `.tsv`) from beside the aligned
/// database into `dest_dir`.
pub fn copy_report(aligned_db_path: &Path, dest_dir: &Path) -> Result<()> {
    let aligned_dir = aligned_db_path.parent().context("The aligned database path has no folder")?;
    for name in crate::bootstrap::source_paths::THAI_TIPITAKA_REPORT_SUBFILES {
        let src = aligned_dir.join(name);
        let dst = dest_dir.join(name);
        fs::copy(&src, &dst).with_context(|| format!("Cannot copy {} to {}", src.display(), dst.display()))?;
    }
    Ok(())
}

fn file_bytes(path: &Path) -> Result<u64> {
    Ok(fs::metadata(path).with_context(|| format!("Cannot stat {}", path.display()))?.len())
}

/// The bytes of the files under `dir`.
fn dir_bytes(dir: &Path) -> Result<u64> {
    let mut total = 0;
    for entry in fs::read_dir(dir).with_context(|| format!("Cannot list {}", dir.display()))? {
        let entry = entry?;
        let meta = entry.metadata()?;
        total += if meta.is_dir() { dir_bytes(&entry.path())? } else { meta.len() };
    }
    Ok(total)
}

/// Build the bundle's fulltext index folders from the bundle database, one
/// per language of its records (`th.thai_tipitaka`, `pli.thai_tipitaka`), as
/// the app builds them (`build_sutta_index_target()`). Returns each folder's
/// path and size.
pub fn build_bundle_indexes(db_path: &Path, suttas_index_dir: &Path) -> Result<Vec<(String, PathBuf, u64)>> {
    let bundle = simsapa_backend::sutta_bundles::bundle_by_code(BUNDLE_CODE)
        .with_context(|| format!("{} is not in the bundle registry", BUNDLE_CODE))?;
    let db_url = db_path.to_str().with_context(|| format!("Invalid path {}", db_path.display()))?;
    let db = simsapa_backend::db::DatabaseHandle::new(db_url)?;

    let mut out = Vec::new();
    for lang in bundle.languages() {
        let target = simsapa_backend::search::indexer::SuttaIndexTarget::bundle(bundle, lang);
        let dir = suttas_index_dir.join(&target.folder);
        // A folder left by an earlier run is not merged into.
        super::cleanup_language_index_dir(&dir, &target.folder);
        let started = Instant::now();
        simsapa_backend::search::indexer::build_sutta_index_target(&db, suttas_index_dir, &target)?;
        let bytes = dir_bytes(&dir)?;
        logger::info(&format!(
            "Thai Tipiṭaka: index {} built in {:?}, {} bytes",
            target.folder,
            started.elapsed(),
            bytes
        ));
        out.push((target.folder, dir, bytes));
    }
    Ok(out)
}

/// Where the bundle step writes and what it skips.
pub struct BundleStepPaths<'a> {
    pub aligned_db: &'a Path,
    /// `dist/simsapa/app-assets/`: the bundle database and its sidecar.
    pub assets_dir: &'a Path,
    /// The release's `databases/`: the archive and the alignment report.
    pub release_databases_dir: &'a Path,
    /// `<assets_dir>/index/suttas/`: the bundle's index folders are built here,
    /// archived, then removed.
    pub suttas_index_dir: &'a Path,
}

/// The bundle step: reads the aligned database, writes the bundle database
/// (the canon records and the commentary records, merged into the CST units of
/// `att_units`),
/// builds its fulltext index folders, writes its sidecar and its archive (the
/// database and `index/suttas/<lang>.thai_tipitaka/`), and copies the
/// alignment report next to the archive.
pub fn bootstrap_bundle(
    aligned: &AlignedData,
    pali_titles: &HashMap<String, String>,
    att_units: &HashMap<String, String>,
    paths: &BundleStepPaths,
    skip_archives: bool,
) -> Result<PathBuf> {
    let started = Instant::now();
    log_left_out(aligned);

    let mut records = build_records(aligned, pali_titles);
    let (commentary, report) = build_commentary_records(aligned, att_units, pali_titles);
    log_commentary_report(&report);
    logger::info(&format!(
        "Thai Tipiṭaka: {} commentary sections in {} records",
        aligned.commentary_sections.len(),
        commentary.len()
    ));
    records.extend(commentary);
    let missing_titles = records.iter().filter(|r| r.title_pali.is_none()).count();
    if missing_titles > 0 {
        logger::warn(&format!("Thai Tipiṭaka: {} records have no Pāli title", missing_titles));
    }

    let db_path = paths.assets_dir.join(bundle_db_file_name(BUNDLE_CODE));
    let inserted = write_bundle_db(&db_path, &records)?;
    logger::info(&format!(
        "Thai Tipiṭaka: wrote {} records to {} in {:?}",
        inserted,
        db_path.display(),
        started.elapsed()
    ));

    super::ensure_archivable_db(&db_path)?;
    if !skip_archives {
        vacuum_db(&db_path)?;
    }
    analyze_db(&db_path)?;

    let indexes = build_bundle_indexes(&db_path, paths.suttas_index_dir)?;

    let sidecar = BundleSidecar {
        db_bytes: file_bytes(&db_path)?,
        index_bytes: indexes.iter().map(|(folder, _, bytes)| (folder.clone(), *bytes)).collect(),
        content_plain_bytes: records.iter().map(|r| r.content_plain.len() as u64).sum(),
        collections: aligned.collections(),
    };
    write_sidecar(&db_path, &sidecar)?;
    logger::info(&format!(
        "Thai Tipiṭaka: database {} bytes, content_plain {} bytes, installed estimate {} bytes",
        sidecar.db_bytes,
        sidecar.content_plain_bytes,
        sidecar.installed_bytes()
    ));

    let index_dirs: Vec<PathBuf> = indexes.iter().map(|(_, dir, _)| dir.clone()).collect();
    if !skip_archives {
        super::create_language_archive(&db_path, &index_dirs, paths.assets_dir, paths.release_databases_dir)?;
    }
    // The folders travel in the archive only: left in dist, the searcher would
    // open them against an appdata that does not hold the bundle (see
    // cleanup_language_index_dir()).
    for (folder, dir, _) in &indexes {
        super::cleanup_language_index_dir(dir, folder);
    }
    copy_report(paths.aligned_db, paths.release_databases_dir)?;

    logger::info(&format!("Thai Tipiṭaka bundle step done in {:?}", started.elapsed()));
    Ok(db_path)
}

/// Logs the editions and collections that are left out: a `failed` one as a
/// warning, the `not_attempted` ones (phase 2) in one line.
pub fn log_left_out(aligned: &AlignedData) {
    let mut not_attempted = Vec::new();
    for l in &aligned.left_out {
        if l.status == "failed" {
            logger::warn(&format!(
                "Thai Tipiṭaka: {} / {} failed the alignment checks and is left out: {}",
                l.edition, l.collection, l.reason
            ));
        } else {
            not_attempted.push(format!("{}/{}", l.edition, l.collection));
        }
    }
    if !not_attempted.is_empty() {
        logger::info(&format!("Thai Tipiṭaka: not aligned yet: {}", not_attempted.join(", ")));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use diesel::connection::SimpleConnection;
    use crate::bootstrap::segment_files::test_support::scratch_appdata;
    use crate::bootstrap::source_paths;

    /// The aligned database schema, as the tool's `SCHEMA_SQL` (version 1).
    const SCHEMA_SQL: &str = "
CREATE TABLE meta (key TEXT PRIMARY KEY NOT NULL, value TEXT NOT NULL);
CREATE TABLE placements (
    id INTEGER PRIMARY KEY NOT NULL, edition TEXT NOT NULL, collection TEXT NOT NULL,
    sc_uid TEXT NOT NULL, method TEXT NOT NULL, volume INTEGER NOT NULL, sort_index INTEGER NOT NULL,
    first_paragraph INTEGER, last_paragraph INTEGER, first_page TEXT NOT NULL, last_page TEXT NOT NULL,
    title TEXT NOT NULL, UNIQUE (edition, sc_uid));
CREATE TABLE commentary_sections (
    id INTEGER PRIMARY KEY NOT NULL, collection TEXT NOT NULL, volume INTEGER NOT NULL,
    sort_index INTEGER NOT NULL, heading TEXT NOT NULL, is_introduction INTEGER NOT NULL,
    first_page TEXT NOT NULL, last_page TEXT NOT NULL);
CREATE TABLE commentary_section_uids (
    section_id INTEGER NOT NULL, seq INTEGER NOT NULL, sc_uid TEXT NOT NULL, PRIMARY KEY (section_id, seq));
CREATE TABLE blocks (
    id INTEGER PRIMARY KEY NOT NULL, placement_id INTEGER, section_id INTEGER, seq INTEGER NOT NULL,
    kind TEXT NOT NULL, paragraph_number INTEGER, paragraph_number_end INTEGER, own_number INTEGER,
    text TEXT NOT NULL, page TEXT NOT NULL);
CREATE TABLE footnotes (
    id INTEGER PRIMARY KEY NOT NULL, placement_id INTEGER, section_id INTEGER, seq INTEGER NOT NULL,
    key TEXT NOT NULL, marker TEXT NOT NULL, text TEXT NOT NULL);
CREATE TABLE acceptance (
    edition TEXT NOT NULL, collection TEXT NOT NULL, status TEXT NOT NULL, reason TEXT NOT NULL DEFAULT '',
    expected INTEGER NOT NULL DEFAULT 0, placed INTEGER NOT NULL DEFAULT 0, coverage REAL NOT NULL DEFAULT 0,
    threshold REAL NOT NULL DEFAULT 0, PRIMARY KEY (edition, collection));
";

    /// A small aligned database: MN 1 in Siam Rath and MCU (accepted), DN 1 in
    /// Royal (failed), SN 1.1 in Royal (not attempted). Mahamakut commentary
    /// sections on MN (its canon accepted) and on DN (failed, not read).
    const FIXTURE_SQL: &str = "
INSERT INTO meta VALUES ('schema_version', '1');
INSERT INTO acceptance (edition, collection, status, reason) VALUES
    ('siam', 'mn', 'accepted', ''), ('mcu', 'mn', 'accepted', ''),
    ('royal', 'dn', 'failed', 'coverage 0.50 below 0.95'), ('royal', 'sn', 'not_attempted', ''),
    ('mbu', 'mn', 'accepted', ''), ('mbu', 'dn', 'failed', 'coverage 0.50 below 0.95');
INSERT INTO commentary_sections VALUES
    (1, 'mn', 12, 1, 'อรรถกถามูลปริยายสูตร', 0, '17.16', '17.137'),
    (2, 'mn', 12, 0, 'อรรถกถามัชฌิมนิกาย ชื่อ ปปัญจสูทนี', 1, '17.16', '17.16'),
    (3, 'mn', 12, 2, 'อรรถกถาสัพพาสวสังวรสูตร', 0, '17.148', '17.201'),
    (4, 'mn', 12, 3, 'อรรถกถาธรรมทายาทสูตร', 0, '17.211', '17.259'),
    (5, 'mn', 12, 4, 'อรรถกถาภยเภรวสูตร', 0, '17.274', '17.338'),
    (6, 'mn', 12, 5, 'อรรถกถาอนังคณสูตร', 0, '17.358', '17.397'),
    (7, 'dn', 9, 0, 'อรรถกถาพรหมชาลสูตร', 0, '11.110', '11.287');
INSERT INTO commentary_section_uids VALUES
    (1, 0, 'mn1'), (2, 0, 'mn1'), (3, 0, 'mn2'), (4, 0, 'mn3'), (5, 0, 'mn3'), (5, 1, 'mn4'), (6, 0, 'mn5'),
    (7, 0, 'dn1');
INSERT INTO blocks (section_id, seq, kind, paragraph_number, paragraph_number_end, own_number, text, page) VALUES
    (2, 0, 'text', NULL, NULL, NULL, 'อรรถกถามัชฌิมนิกาย ชื่อ ปปัญจสูทนี', '17.16'),
    (2, 1, 'heading', NULL, NULL, NULL, 'บทนมัสการพระรัตนตรัย', '17.16'),
    (1, 0, 'heading', NULL, NULL, NULL, 'อรรถกถามูลปริยายสูตร', '17.16'),
    (1, 1, 'text', NULL, NULL, NULL, '(๒๖) บทว่า ปุถุชฺชโน{{fn:17.16.1}} ความว่า', '17.16'),
    (1, 2, 'end_line', NULL, NULL, NULL, 'จบอรรถกถามูลปริยายสูตร', '17.137'),
    (3, 0, 'heading', NULL, NULL, NULL, '๒. อรรถกถาสัพพาสวสังวรสูตร', '17.148'),
    (3, 1, 'text', NULL, NULL, NULL, 'สัพพาสวสังวรสูตร', '17.148'),
    (4, 0, 'heading', NULL, NULL, NULL, 'อรรถกถาธรรมทายาทสูตร', '17.211'),
    (5, 0, 'heading', NULL, NULL, NULL, 'อรรถกถาภยเภรวสูตร', '17.274'),
    (6, 0, 'heading', NULL, NULL, NULL, 'อรรถกถาอนังคณสูตร', '17.358'),
    (7, 0, 'heading', NULL, NULL, NULL, 'อรรถกถาพรหมชาลสูตร', '11.110');
INSERT INTO footnotes (section_id, seq, key, marker, text) VALUES
    (1, 0, '17.16.1', '๑', 'ฉ. ปุถุชฺชโน');
INSERT INTO placements VALUES
    (1, 'siam', 'mn', 'mn1', 'sya', 12, 0, 1, 2, '12.1', '12.2', 'มูลปริยายสุตฺตํ'),
    (2, 'mcu', 'mn', 'mn1', 'sya', 12, 0, 1, 2, '12.1', '12.2', '๑. มูลปริยายสูตร'),
    (3, 'royal', 'dn', 'dn1', 'sya', 9, 0, 1, 2, '9.1', '9.2', '๑. พรหมชาลสูตร'),
    (4, 'royal', 'sn', 'sn1.1', 'sya', 15, 0, 1, 1, '15.1', '15.1', '๑. โอฆตรณสูตร'),
    (5, 'mcu', 'mn', 'mn2', 'sya', 12, 1, 10, 10, '12.2', '12.3', '');
INSERT INTO blocks (placement_id, seq, kind, paragraph_number, paragraph_number_end, own_number, text, page) VALUES
    (1, 0, 'heading', NULL, NULL, NULL, 'มูลปณฺณาสกํ', '12.1'),
    (1, 1, 'heading', NULL, NULL, NULL, 'มูลปริยายสุตฺตํ', '12.1'),
    (1, 2, 'paragraph', 1, NULL, NULL, 'เอวมฺเม สุตํ{{fn:12.1.1}} ฯ', '12.1'),
    (1, 3, 'text', NULL, NULL, NULL, 'ปุถุชฺชนวเสน ปฐมนยภูมิปริจฺเฉโท ฯ', '12.1'),
    (1, 4, 'paragraph', 12, NULL, NULL, 'ภควา เอตทโวจ{{fn:12.1.1}} <a & b> ฯ', '12.2'),
    (1, 5, 'verse', NULL, NULL, NULL, 'วิชฺชาจรณสมฺปนฺโน\tโส เสฏฺโฐ เทวมานุเสติ ฯ', '12.2'),
    (1, 6, 'end_line', NULL, NULL, NULL, 'มูลปริยายสุตฺตํ นิฏฺฐิตํ ปฐมํ ฯ', '12.2'),
    (2, 0, 'heading', NULL, NULL, NULL, '๑. มูลปริยายสูตร', '12.1'),
    (2, 1, 'paragraph', 1, 2, 3, 'ข้าพเจ้า{{fn:12.1.1}} ได้สดับมาอย่างนี้', '12.1'),
    (3, 0, 'paragraph', 1, NULL, NULL, 'ข้าพเจ้าได้สดับมาแล้ว', '9.1'),
    (4, 0, 'paragraph', 1, NULL, NULL, 'ข้าพเจ้าได้สดับมาแล้ว', '15.1'),
    (5, 0, 'heading', NULL, NULL, NULL, 'กำหนดภูมิ', '12.2'),
    (5, 1, 'paragraph', 10, NULL, NULL, 'ภิกษุทั้งหลาย', '12.2');
INSERT INTO footnotes (placement_id, seq, key, marker, text) VALUES
    (1, 0, '12.1.1', '๑', 'ม. ยุ. เทเสสฺสามิ ฯ'),
    (1, 1, '12.2.9', '๙', 'สี. อยํ ปาโฐ นตฺถิ ฯ'),
    (2, 0, '12.1.1', '๑', 'ข้าพเจ้า หมายถึงพระอานนท์');
";

    fn fixture_aligned() -> AlignedData {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aligned.sqlite3");
        {
            let mut conn = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
            conn.batch_execute(SCHEMA_SQL).unwrap();
            conn.batch_execute(FIXTURE_SQL).unwrap();
        }
        let mut conn = open_aligned_db(&path).unwrap();
        read_aligned(&mut conn).unwrap()
    }

    fn pali_titles() -> HashMap<String, String> {
        HashMap::from([("mn1".to_string(), "Mūlapariyāyasutta".to_string())])
    }

    fn record<'a>(records: &'a [BundleRecord], uid: &str) -> &'a BundleRecord {
        records.iter().find(|r| r.uid == uid).unwrap_or_else(|| panic!("no record {}", uid))
    }

    #[test]
    fn only_accepted_collections_are_read() {
        let aligned = fixture_aligned();
        let uids: Vec<String> = build_records(&aligned, &pali_titles()).into_iter().map(|r| r.uid).collect();
        assert_eq!(uids, ["mn1/pli/siam", "mn1/th/mcu", "mn2/th/mcu"]);
        assert_eq!(aligned.collections(), ["mn"]);
        let left_out: Vec<(&str, &str)> =
            aligned.left_out.iter().map(|l| (l.edition.as_str(), l.status.as_str())).collect();
        assert_eq!(left_out, [("mbu", "failed"), ("royal", "failed"), ("royal", "not_attempted")]);
    }

    #[test]
    fn a_newer_schema_version_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aligned.sqlite3");
        let mut conn = SqliteConnection::establish(path.to_str().unwrap()).unwrap();
        conn.batch_execute(SCHEMA_SQL).unwrap();
        conn.batch_execute("INSERT INTO meta VALUES ('schema_version', '2')").unwrap();
        let err = read_aligned(&mut conn).unwrap_err().to_string();
        assert!(err.contains("schema version 2"), "{}", err);
    }

    #[test]
    fn record_columns() {
        let records = build_records(&fixture_aligned(), &pali_titles());
        let siam = record(&records, "mn1/pli/siam");
        assert_eq!((siam.language, siam.source_uid), ("pli", "siam"));
        assert_eq!((siam.sutta_ref.as_str(), siam.nikaya.as_str()), ("MN 1", "mn"));
        assert_eq!(siam.title.as_deref(), Some("มูลปริยายสุตฺตํ"));
        assert_eq!(siam.title_pali.as_deref(), Some("Mūlapariyāyasutta"));
        assert_eq!(
            (siam.sutta_range_group.as_deref(), siam.sutta_range_start, siam.sutta_range_end),
            (Some("mn"), Some(1), Some(1))
        );
        assert!(siam.source_info.contains("Siam Rath") && siam.source_info.contains("D-tipitaka"));
        let new = siam.to_new_sutta();
        assert_eq!(new.title_ascii, Some("มูลปริยายสุตฺตํ"));
        assert_eq!(new.content_json, None);
        assert_eq!(new.source_language, None);

        let mcu = record(&records, "mn1/th/mcu");
        assert_eq!((mcu.language, mcu.source_uid), ("th", "mcu"));
        assert!(mcu.copyright.unwrap().contains("Mahachulalongkornrajavidyalaya"));
        assert_eq!(mcu.to_new_sutta().source_language, Some("pli"));

        // No heading at the boundary and no other Thai edition: no title, and
        // every block is in the body.
        let mn2 = record(&records, "mn2/th/mcu");
        assert_eq!(mn2.title, None);
        assert!(!mn2.content_html.contains("<header>"));
        assert!(mn2.content_html.contains("<h2>กำหนดภูมิ</h2>"));
    }

    #[test]
    fn anchors_and_numbers() {
        let records = build_records(&fixture_aligned(), &pali_titles());
        let siam = &record(&records, "mn1/pli/siam").content_html;
        assert!(siam.contains("<article id='mn1' lang='pi'>"), "{}", siam);
        assert!(siam.contains("<header>\n<ul>\n<li>มูลปณฺณาสกํ</li>\n</ul>\n<h1 class='sutta-title'>มูลปริยายสุตฺตํ</h1>\n</header>"), "{}", siam);
        assert!(siam.contains("<p><span class='paranum' id='siam-1'>[๑]</span> เอวมฺเม"), "{}", siam);
        assert!(siam.contains("<span class='paranum' id='siam-12'>[๑๒]</span>"), "{}", siam);
        assert!(siam.contains("<p class='end-line'>"));
        assert!(siam.contains("<blockquote class='gatha'><span class='verse-line'>วิชฺชาจรณสมฺปนฺโน</span><span class='verse-line'>โส เสฏฺโฐ เทวมานุเสติ ฯ</span></blockquote>"), "{}", siam);
        // Source characters are escaped, not taken as markup.
        assert!(siam.contains("&lt;a &amp; b&gt;"), "{}", siam);

        // MCU: its own number [๓] without an anchor, then the Siam Rath
        // numbers {๑}{๒}, each with its anchor and the `siam-ref` class.
        let mcu = &record(&records, "mn1/th/mcu").content_html;
        assert!(
            mcu.contains("<p><span class='paranum'>[๓]</span> <span class='paranum siam-ref' id='siam-1'>{๑}</span><span class='paranum siam-ref' id='siam-2'>{๒}</span> ข้าพเจ้า"),
            "{}",
            mcu
        );
        assert!(!mcu.contains("id='siam-3'"));
    }

    #[test]
    fn footnotes_are_endnotes() {
        let records = build_records(&fixture_aligned(), &pali_titles());
        let siam = &record(&records, "mn1/pli/siam").content_html;
        let prefix = footnote_id_prefix("mn1/pli/siam");
        // The first reference has the id, the second only the link.
        assert_eq!(siam.matches(&marker_html(1, &prefix)).count(), 1, "{}", siam);
        assert!(siam.contains(&format!("<span class='footnote-reference'><a href='#fn-{}-1'>1</a></span>", prefix)));
        // The referenced note first, then the one no text refers to.
        assert!(siam.contains(&format!(
            "<section class='ssp-footnotes'><h2>Notes</h2><ol><li id='fn-{p}-1' value='1' class='ssp-fn-def'>ม. ยุ. เทเสสฺสามิ ฯ</li><li id='fn-{p}-2' value='2' class='ssp-fn-def'>สี. อยํ ปาโฐ นตฺถิ ฯ</li></ol></section>",
            p = prefix
        )), "{}", siam);
        // Ids are unique per record.
        let mcu = &record(&records, "mn1/th/mcu").content_html;
        assert!(mcu.contains(&format!("href='#fn-{}-1'", footnote_id_prefix("mn1/th/mcu"))));
        assert!(!records.iter().any(|r| r.content_html.contains("{{fn:")));
    }

    #[test]
    fn plain_text_keeps_thai_and_leaves_out_notes_and_numbers() {
        let records = build_records(&fixture_aligned(), &pali_titles());
        let plain = &record(&records, "mn1/pli/siam").content_plain;
        // The title is kept, the header list is not.
        assert!(plain.starts_with("มูลปริยายสุตฺตํ เอวมฺเม สุตํ ฯ"), "{}", plain);
        assert!(!plain.contains("มูลปณฺณาสกํ"), "{}", plain);
        // ฺ and ํ stay in the words; pādas are separate words.
        assert!(plain.contains("วิชฺชาจรณสมฺปนฺโน โส เสฏฺโฐ"), "{}", plain);
        for left_out in ["เทเสสฺสามิ", "๑", "๑๒", "[", "1"] {
            assert!(!plain.contains(left_out), "{:?} is in the plain text: {}", left_out, plain);
        }

        // MCU's own number and its Siam Rath numbers (`siam-ref`) too. (Its
        // title, "๑. มูลปริยายสูตร", keeps its number.)
        let mcu = &record(&records, "mn1/th/mcu").content_plain;
        for left_out in ["๒", "๓", "[", "{", "}"] {
            assert!(!mcu.contains(left_out), "{:?} is in the plain text: {}", left_out, mcu);
        }
    }

    #[test]
    fn records_insert_into_an_appdata_database() {
        let records = build_records(&fixture_aligned(), &pali_titles());
        let db_dir = tempfile::tempdir().unwrap();
        let mut conn = scratch_appdata(&db_dir);
        assert_eq!(insert_records(&mut conn, &records).unwrap(), 3);
        let uids: Vec<String> = suttas::table.select(suttas::uid).order(suttas::uid).load(&mut conn).unwrap();
        assert_eq!(uids, ["mn1/pli/siam", "mn1/th/mcu", "mn2/th/mcu"]);
    }

    /// The CST units of the fixture's suttas: MN 3 and MN 4 share one, MN 5
    /// has none.
    fn att_units() -> HashMap<String, String> {
        [("mn1", "mn1.att"), ("mn2", "mn2.att"), ("mn3", "mn3-4.att"), ("mn4", "mn3-4.att")]
            .into_iter()
            .map(|(a, b)| (a.to_string(), b.to_string()))
            .collect()
    }

    #[test]
    fn commentary_sections_are_read_where_the_mahamakut_canon_is_accepted() {
        let aligned = fixture_aligned();
        let got: Vec<(&str, bool, Vec<&str>)> = aligned
            .commentary_sections
            .iter()
            .map(|s| (s.heading.as_str(), s.is_introduction, s.sc_uids.iter().map(String::as_str).collect()))
            .collect();
        // In reading order (`sort_index`), not in id order; DN is not read.
        assert_eq!(
            got,
            [
                ("อรรถกถามัชฌิมนิกาย ชื่อ ปปัญจสูทนี", true, vec!["mn1"]),
                ("อรรถกถามูลปริยายสูตร", false, vec!["mn1"]),
                ("อรรถกถาสัพพาสวสังวรสูตร", false, vec!["mn2"]),
                ("อรรถกถาธรรมทายาทสูตร", false, vec!["mn3"]),
                ("อรรถกถาภยเภรวสูตร", false, vec!["mn3", "mn4"]),
                ("อรรถกถาอนังคณสูตร", false, vec!["mn5"]),
            ]
        );
        assert_eq!(aligned.commentary_sections[1].notes.len(), 1);
        // The canon records are unchanged by the sections.
        assert_eq!(build_records(&aligned, &pali_titles()).len(), 3);
    }

    #[test]
    fn commentary_sections_merge_into_cst_units() {
        let aligned = fixture_aligned();
        let (records, report) = build_commentary_records(&aligned, &att_units(), &pali_titles());
        let uids: Vec<&str> = records.iter().map(|r| r.uid.as_str()).collect();
        assert_eq!(uids, ["mn1.att/th/mbu", "mn2.att/th/mbu", "mn3-4.att/th/mbu"]);

        let mn1 = record(&records, "mn1.att/th/mbu");
        assert_eq!((mn1.language, mn1.source_uid), ("th", "mbu"));
        assert_eq!((mn1.sutta_ref.as_str(), mn1.nikaya.as_str()), ("MN 1", "mn"));
        assert_eq!((mn1.sutta_range_group.as_deref(), mn1.sutta_range_start, mn1.sutta_range_end), (Some("mn"), Some(1), Some(1)));
        // The title is the commentary's heading, not the introduction's.
        assert_eq!(mn1.title.as_deref(), Some("อรรถกถามูลปริยายสูตร"));
        assert_eq!(mn1.title_pali.as_deref(), Some("Mūlapariyāyasutta"));
        assert_eq!(mn1.to_new_sutta().source_language, Some("pli"));
        assert!(mn1.copyright.unwrap().contains("Mahamakut"));

        // Two sections in one unit, in order; a section whose suttas span
        // two units goes in its first sutta's unit.
        let mn3 = record(&records, "mn3-4.att/th/mbu");
        assert_eq!((mn3.sutta_ref.as_str(), mn3.sutta_range_start, mn3.sutta_range_end), ("MN 3-4", Some(3), Some(4)));
        let (a, b) = (mn3.content_html.find("ธรรมทายาท").unwrap(), mn3.content_html.find("ภยเภรว").unwrap());
        assert!(a < b, "{}", mn3.content_html);

        assert_eq!(report.without_unit, [("mn5".to_string(), "อรรถกถาอนังคณสูตร".to_string())]);
        assert!(report.several_units.is_empty(), "MN 3 and MN 4 share a unit: {:?}", report.several_units);
        let mut units = att_units();
        units.insert("mn4".to_string(), "mn4.att".to_string());
        let (_, report) = build_commentary_records(&aligned, &units, &pali_titles());
        assert_eq!(
            report.several_units,
            [("อรรถกถาภยเภรวสูตร".to_string(), vec!["mn3-4.att".to_string(), "mn4.att".to_string()])]
        );
    }

    #[test]
    fn commentary_introduction_opens_the_record() {
        let aligned = fixture_aligned();
        let (records, _) = build_commentary_records(&aligned, &att_units(), &pali_titles());
        let html = &record(&records, "mn1.att/th/mbu").content_html;
        assert!(html.contains("<article id='mn1.att' lang='th'>"), "{}", html);
        // The introduction's first line is the <h1>; the commentary's
        // opening heading follows the introduction.
        assert!(
            html.contains("<header>\n<h1 class='sutta-title'>อรรถกถามัชฌิมนิกาย ชื่อ ปปัญจสูทนี</h1>\n</header>\n<h2>บทนมัสการพระรัตนตรัย</h2>\n<h2>อรรถกถามูลปริยายสูตร</h2>"),
            "{}",
            html
        );
        // A citation of a canon paragraph stays text: no anchor.
        assert!(html.contains("<p>(๒๖) บทว่า ปุถุชฺชโน"), "{}", html);
        assert!(!html.contains("id='siam-"), "{}", html);
        assert!(html.contains("ฉ. ปุถุชฺชโน") && !html.contains("{{fn:"), "{}", html);
        assert!(html.contains("<p class='end-line'>จบอรรถกถามูลปริยายสูตร</p>"));

        // Without an introduction, the opening heading is the <h1>.
        let mn2 = &record(&records, "mn2.att/th/mbu");
        assert!(mn2.content_html.contains("<h1 class='sutta-title'>๒. อรรถกถาสัพพาสวสังวรสูตร</h1>"), "{}", mn2.content_html);
        // (The plain text processing drops the number's full stop.)
        assert!(mn2.content_plain.starts_with("๒ อรรถกถาสัพพาสวสังวรสูตร สัพพาสวสังวรสูตร"), "{}", mn2.content_plain);
    }

    #[test]
    fn bundle_db_file_names() {
        assert_eq!(bundle_db_file_name(BUNDLE_CODE), "suttas_bundle_thai_tipitaka.sqlite3");
        assert_eq!(bundle_code_from_db_file_name("suttas_bundle_thai_tipitaka.sqlite3"), Some("thai_tipitaka"));
        assert_eq!(bundle_code_from_db_file_name("suttas_lang_th.sqlite3"), None);
        assert_eq!(bundle_code_from_db_file_name("suttas_bundle_.sqlite3"), None);
        assert_eq!(
            sidecar_path(Path::new("/x/suttas_bundle_thai_tipitaka.sqlite3")),
            Path::new("/x/suttas_bundle_thai_tipitaka.sizes.json")
        );
        assert!(simsapa_backend::sutta_bundles::bundle_by_code(BUNDLE_CODE).is_some());
    }

    #[test]
    fn royal_nikayas_are_those_of_accepted_royal_placements() {
        let mut aligned = fixture_aligned();
        // The fixture's Royal DN is failed and its SN not attempted.
        assert!(royal_nikayas(&aligned).is_empty());
        let mut royal = aligned.placements[0].clone();
        royal.edition = "royal".to_string();
        royal.sc_uid = "dn2".to_string();
        aligned.placements.push(royal);
        assert_eq!(royal_nikayas(&aligned).into_iter().collect::<Vec<_>>(), ["dn"]);
    }

    #[test]
    fn bundle_db_counts_and_sidecar() {
        let aligned = fixture_aligned();
        let records = build_records(&aligned, &pali_titles());
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join(bundle_db_file_name(BUNDLE_CODE));
        assert_eq!(write_bundle_db(&db, &records).unwrap(), 3);
        // A second run replaces the file, it does not add to it.
        assert_eq!(write_bundle_db(&db, &records).unwrap(), 3);
        let counts = source_counts(&db).unwrap();
        assert_eq!(counts, BTreeMap::from([("mcu".to_string(), 2), ("siam".to_string(), 1)]));

        // No FTS5 table: the app's insert trigger indexes the rows on import.
        let mut conn = SqliteConnection::establish(db.to_str().unwrap()).unwrap();
        let fts: Vec<MetaRow> = sql_query("SELECT name AS value FROM sqlite_master WHERE name LIKE '%fts%'")
            .load(&mut conn)
            .unwrap();
        assert!(fts.is_empty(), "{:?}", fts.iter().map(|r| &r.value).collect::<Vec<_>>());

        let sidecar = BundleSidecar {
            db_bytes: 1000,
            index_bytes: BTreeMap::from([("th.thai_tipitaka".to_string(), 200)]),
            content_plain_bytes: 500,
            collections: aligned.collections(),
        };
        assert_eq!(sidecar.installed_bytes(), 1000 + 200 + 60);
        assert_eq!(sidecar.peak_bytes(), 1000 + 200 + 60 + 1000);
        write_sidecar(&db, &sidecar).unwrap();
        assert_eq!(read_sidecar(&db).unwrap(), sidecar);
    }

    #[test]
    fn lang_th_guard() {
        let dir = tempfile::tempdir().unwrap();
        let db = dir.path().join("suttas_lang_th.sqlite3");
        let mut conn = super::super::create_database_connection(&db).unwrap();
        super::super::run_migrations(&mut conn).unwrap();
        conn.batch_execute(
            "INSERT INTO suttas (uid, sutta_ref, nikaya, language, source_uid) VALUES
                ('mn1/th/siam_rath', 'MN 1', 'mn', 'th', 'siam_rath'),
                ('sn1.1/th/siam_rath', 'SN 1.1', 'sn', 'th', 'siam_rath'),
                ('dn1/th/dhiranando', 'DN 1', 'dn', 'th', 'dhiranando');",
        )
        .unwrap();
        drop(conn);

        let set = |n: &[&str]| n.iter().map(|s| s.to_string()).collect::<BTreeSet<String>>();
        // SN is not in the bundle, and DN has only another translator.
        check_lang_th_without_bundled_royal(&db, &set(&["dn"])).unwrap();
        check_lang_th_without_bundled_royal(&db, &set(&[])).unwrap();
        let err = check_lang_th_without_bundled_royal(&db, &set(&["dn", "mn"])).unwrap_err().to_string();
        assert!(err.contains("mn1/th/siam_rath") && err.contains("--only-languages th"), "{}", err);
    }

    /// The real aligned database, the dist appdata's `/pli/ms` titles and the
    /// CST fragments DB's aṭṭhakathā units: every accepted placement renders,
    /// and every DN and MN commentary section lands in its sutta's unit. With
    /// `THAI_TIPITAKA_INSPECT_DIR` set, writes the bundle records into
    /// `<dir>/thai-tipitaka-records.sqlite3` and the MN 1 and DN 1 pages as HTML
    /// files, to read by hand.
    #[test]
    #[ignore]
    fn test_real_data_thai_tipitaka_records() {
        let assets = source_paths::bootstrap_assets_dir_from_crate();
        let mut aligned_conn = open_aligned_db(&assets.join(source_paths::thai_tipitaka_aligned_db())).unwrap();
        let aligned = read_aligned(&mut aligned_conn).unwrap();
        log_left_out(&aligned);

        let appdata = assets.join("dist/simsapa/app-assets/appdata.sqlite3");
        let mut appdata_conn = SqliteConnection::establish(&sqlite_readonly_uri(&appdata).unwrap()).unwrap();
        let titles = load_pali_titles(&mut appdata_conn).unwrap();

        let mut records = build_records(&aligned, &titles);
        assert_eq!(aligned.collections(), ["dn", "mn"]);
        assert_eq!(records.len(), 186 * 3 + 179);

        let units = crate::bootstrap::tipitaka_xml::att_units(&assets.join(source_paths::CST_FRAGMENTS_DB)).unwrap();
        let (commentary, report) = build_commentary_records(&aligned, &units, &titles);
        assert_eq!(report, CommentaryMergeReport::default());
        // DN and MN: one CST unit per sutta, so one record per sutta.
        assert_eq!(commentary.len(), 186);
        for r in &commentary {
            assert!(r.uid.ends_with(".att/th/mbu"), "{}", r.uid);
            assert!(r.content_plain.chars().count() > 200, "{} is short", r.uid);
        }
        records.extend(commentary);
        let uids: HashSet<&str> = records.iter().map(|r| r.uid.as_str()).collect();
        assert_eq!(uids.len(), records.len(), "uids are unique");
        for r in &records {
            assert!(!r.content_html.contains("{{fn:"), "{}", r.uid);
            assert!(!r.content_plain.is_empty(), "{}", r.uid);
            assert!(r.title_pali.is_some(), "{} has no /pli/ms title", r.uid);
        }
        let untitled: Vec<&str> = records.iter().filter(|r| r.title.is_none()).map(|r| r.uid.as_str()).collect();
        assert!(untitled.is_empty(), "records without a title: {:?}", untitled);

        if let Ok(dir) = std::env::var("THAI_TIPITAKA_INSPECT_DIR") {
            let dir = Path::new(&dir);
            std::fs::create_dir_all(dir).unwrap();
            let db = dir.join("thai-tipitaka-records.sqlite3");
            let _ = std::fs::remove_file(&db);
            let mut conn = SqliteConnection::establish(db.to_str().unwrap()).unwrap();
            crate::bootstrap::run_migrations(&mut conn).unwrap();
            insert_records(&mut conn, &records).unwrap();
            for uid in ["mn1/pli/siam", "mn1/th/royal", "mn1/th/mcu", "mn1/th/mbu", "mn1.att/th/mbu", "dn1.att/th/mbu", "mn11.att/th/mbu"] {
                let r = record(&records, uid);
                let page = format!(
                    "<!doctype html><meta charset='utf-8'><title>{}</title>\n{}\n<hr><pre>{}</pre>",
                    uid,
                    r.content_html,
                    escape(&r.content_plain)
                );
                std::fs::write(dir.join(format!("{}.html", uid.replace('/', "_"))), page).unwrap();
            }
        }
    }

    /// The bundle step end to end on the real aligned database, into a
    /// scratch folder (`THAI_TIPITAKA_BUNDLE_DIR`, or a temporary one): the
    /// database, the sidecar, the archive and the report. The Pāli titles come
    /// from the dist appdata, so ArangoDB is not needed.
    #[test]
    #[ignore]
    fn test_real_data_bundle_step() {
        let assets = source_paths::bootstrap_assets_dir_from_crate();
        let aligned_db = assets.join(source_paths::thai_tipitaka_aligned_db());
        let aligned = read_aligned(&mut open_aligned_db(&aligned_db).unwrap()).unwrap();
        let appdata = assets.join("dist/simsapa/app-assets/appdata.sqlite3");
        let titles =
            load_pali_titles(&mut SqliteConnection::establish(&sqlite_readonly_uri(&appdata).unwrap()).unwrap()).unwrap();
        let units = crate::bootstrap::tipitaka_xml::att_units(&assets.join(source_paths::CST_FRAGMENTS_DB)).unwrap();

        let tmp = tempfile::tempdir().unwrap();
        let out = std::env::var("THAI_TIPITAKA_BUNDLE_DIR").map(PathBuf::from).unwrap_or_else(|_| tmp.path().to_path_buf());
        let (assets_dir, release_dir) = (out.join("app-assets"), out.join("databases"));
        for d in [&assets_dir, &release_dir] {
            fs::create_dir_all(d).unwrap();
        }
        let suttas_index_dir = assets_dir.join("index").join("suttas");
        let paths = BundleStepPaths {
            aligned_db: &aligned_db,
            assets_dir: &assets_dir,
            release_databases_dir: &release_dir,
            suttas_index_dir: &suttas_index_dir,
        };
        let db = bootstrap_bundle(&aligned, &titles, &units, &paths, false).unwrap();

        let counts = source_counts(&db).unwrap();
        assert_eq!(
            counts,
            BTreeMap::from([
                // The canon and the commentary records.
                ("mbu".to_string(), 186 * 2),
                ("mcu".to_string(), 179),
                ("royal".to_string(), 186),
                ("siam".to_string(), 186)
            ])
        );
        let sidecar = read_sidecar(&db).unwrap();
        assert_eq!(sidecar.collections, ["dn", "mn"]);
        assert!(sidecar.installed_bytes() > sidecar.db_bytes);
        assert_eq!(
            sidecar.index_bytes.keys().map(String::as_str).collect::<Vec<_>>(),
            ["pli.thai_tipitaka", "th.thai_tipitaka"]
        );
        assert!(sidecar.index_bytes.values().all(|&b| b > 0));
        // The folders are archived, then removed from dist.
        assert!(!matches!(suttas_index_dir.join("th.thai_tipitaka").try_exists(), Ok(true)));

        let archive = release_dir.join("suttas_bundle_thai_tipitaka.tar.bz2");
        let listing = std::process::Command::new("tar").arg("tjf").arg(&archive).output().unwrap();
        let listing = String::from_utf8_lossy(&listing.stdout);
        let entries: Vec<&str> = listing.lines().collect();
        assert!(entries.contains(&"suttas_bundle_thai_tipitaka.sqlite3"), "{listing}");
        for folder in ["index/suttas/th.thai_tipitaka/", "index/suttas/pli.thai_tipitaka/"] {
            assert!(entries.contains(&folder), "{folder} not in the archive: {listing}");
            assert!(
                entries.iter().any(|e| e.starts_with(folder) && e.ends_with("meta.json")),
                "{folder}meta.json not in the archive"
            );
        }
        for name in source_paths::THAI_TIPITAKA_REPORT_SUBFILES {
            assert!(release_dir.join(name).is_file(), "{} not copied", name);
        }
    }
}
