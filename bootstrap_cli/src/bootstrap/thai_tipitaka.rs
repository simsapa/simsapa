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
//! endnotes. See docs/thai-tipitaka-bundle.md.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;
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
use simsapa_backend::logger;
use simsapa_backend::thai_pali::thai_digits;

use crate::bootstrap::helpers::{uid_to_nikaya, uid_to_ref, SuttaData};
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

#[derive(Debug, Clone)]
pub struct AlignedData {
    /// Accepted placements, by edition (in [`EDITIONS`] order), collection (in
    /// [`COLLECTION_ORDER`]) and the tool's `sort_index`.
    pub placements: Vec<Placement>,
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
    #[diesel(sql_type = Integer)]
    placement_id: i32,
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
struct NoteRow {
    #[diesel(sql_type = Integer)]
    placement_id: i32,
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

    let mut blocks: HashMap<i32, Vec<Block>> = HashMap::new();
    let block_rows: Vec<BlockRow> = sql_query(
        "SELECT placement_id, kind, paragraph_number, paragraph_number_end, own_number, text \
         FROM blocks WHERE placement_id IS NOT NULL ORDER BY placement_id, seq",
    )
    .load(conn)?;
    for b in block_rows {
        blocks.entry(b.placement_id).or_default().push(Block {
            kind: b.kind,
            paragraph_number: b.paragraph_number,
            paragraph_number_end: b.paragraph_number_end,
            own_number: b.own_number,
            text: b.text,
        });
    }

    let mut notes: HashMap<i32, Vec<Note>> = HashMap::new();
    let note_rows: Vec<NoteRow> = sql_query(
        "SELECT placement_id, key, marker, text FROM footnotes WHERE placement_id IS NOT NULL ORDER BY placement_id, seq",
    )
    .load(conn)?;
    for n in note_rows {
        notes.entry(n.placement_id).or_default().push(Note { key: n.key, marker: n.marker, text: n.text });
    }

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
    Ok(AlignedData { placements, left_out })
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
/// MCU prints it in `{ }` after its own number `[n]`, which has no anchor.
/// When one paragraph carries several numbers, each gets its own anchor.
fn paragraph_numbers_html(edition: &str, block: &Block) -> String {
    let Some(first) = block.paragraph_number else {
        return String::new();
    };
    let last = block.paragraph_number_end.filter(|&e| e > first).unwrap_or(first);
    let (open, close) = if edition == "mcu" { ('{', '}') } else { ('[', ']') };
    let mut out = String::new();
    if edition == "mcu"
        && let Some(own) = block.own_number
    {
        out.push_str(&format!("<span class='paranum'>[{}]</span> ", thai_digits(own as u32)));
    }
    for n in first..=last {
        out.push_str(&format!(
            "<span class='paranum' id='siam-{}'>{}{}{}</span>",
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
        r"(?s)<section class='ssp-footnotes'>.*?</section>|<span class='footnote-reference'>.*?</span>|<span class='paranum'[^>]*>.*?</span>",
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
    /// Royal (failed), SN 1.1 in Royal (not attempted).
    const FIXTURE_SQL: &str = "
INSERT INTO meta VALUES ('schema_version', '1');
INSERT INTO acceptance (edition, collection, status, reason) VALUES
    ('siam', 'mn', 'accepted', ''), ('mcu', 'mn', 'accepted', ''),
    ('royal', 'dn', 'failed', 'coverage 0.50 below 0.95'), ('royal', 'sn', 'not_attempted', '');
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
        assert_eq!(left_out, [("royal", "failed"), ("royal", "not_attempted")]);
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
        // numbers {๑}{๒}, each with its anchor.
        let mcu = &record(&records, "mn1/th/mcu").content_html;
        assert!(
            mcu.contains("<p><span class='paranum'>[๓]</span> <span class='paranum' id='siam-1'>{๑}</span><span class='paranum' id='siam-2'>{๒}</span> ข้าพเจ้า"),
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

    /// The real aligned database and the dist appdata's `/pli/ms` titles:
    /// every accepted placement renders. With `THAI_TIPITAKA_INSPECT_DIR` set,
    /// writes the bundle records into `<dir>/thai-tipitaka-records.sqlite3`
    /// and the MN 1 pages as HTML files, to read by hand.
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

        let records = build_records(&aligned, &titles);
        assert_eq!(aligned.collections(), ["dn", "mn"]);
        assert_eq!(records.len(), 186 * 3 + 179);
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
            for uid in ["mn1/pli/siam", "mn1/th/royal", "mn1/th/mcu", "mn1/th/mbu"] {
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
}
