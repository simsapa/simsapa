use indexmap::IndexMap;
use serde::{Serialize, Deserialize};

use crate::logger::error;

static PROVIDERS_JSON: &str = include_str!("../../assets/providers.json");
pub static LANGUAGES_JSON: &str = include_str!("../../assets/languages.json");
pub static SUTTA_REFERENCE_CONVERTER_JSON: &str = include_str!("../../assets/sutta-reference-converter.json");
pub static CIPS_GENERAL_INDEX_JSON: &str = include_str!("../../assets/general-index.json");
/// The per-node texts of the Sutta Navigation window, each a flat TOML table of
/// `"<node_uid>" = "<text>"`. Read through
/// `navigation_texts::navigation_texts()`, which parses them on first use.
/// See docs/sutta-navigation-tree.md.
pub static NAVIGATION_BLURB_SUTTACENTRAL_TOML: &str = include_str!("../../assets/navigation-blurb-suttacentral.toml");
pub static NAVIGATION_BLURB_OVERRIDES_TOML: &str = include_str!("../../assets/navigation-blurb-overrides.toml");
pub static NAVIGATION_CONTEXT_NOTES_TOML: &str = include_str!("../../assets/navigation-context-notes.toml");
/// UTC `YYYY-MM-DDTHH:MM:SSZ` when the CIPS CSV behind the embedded index above
/// was last changed (its commit date in the CIPS repository, not the date the
/// index was generated — re-running the generator over unchanged data must not
/// make the shipped index look newer). Written by the CLI's `parse-cips-index`
/// command alongside the JSON. Compared
/// with a downloaded index's `updated_at` so a later release shipping a newer
/// index is not shadowed forever by an index a user downloaded once (PRD
/// FR-11b). Use `cips_general_index_date()`, which trims the trailing newline.
static CIPS_GENERAL_INDEX_DATE_RAW: &str = include_str!("../../assets/general-index-date.txt");
static KEYBINDINGS_JSON: &str = include_str!("../../assets/keybindings.json");

/// The embedded CIPS index's generation time, UTC `YYYY-MM-DDTHH:MM:SSZ`.
///
/// Comparing it with the stored row's `updated_at` is a plain string comparison:
/// both are fixed-width UTC ISO 8601 to the second, so lexicographic order is
/// chronological order. **`updated_at` must therefore be written in exactly this
/// format** — a bare date, a local time, or an offset other than `Z` breaks the
/// comparison silently.
pub fn cips_general_index_date() -> &'static str {
    CIPS_GENERAL_INDEX_DATE_RAW.trim()
}

/// Where a model entry came from. `Fetched` entries are owned by the model-list
/// updater (it adds and removes them); `User` entries were added by hand in the
/// models dialog and are never removed by the updater, only flagged `stale`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum ModelOrigin {
    #[default]
    Fetched,
    User,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelEntry {
    pub model_name: String,
    pub enabled: bool,
    #[serde(default)]
    pub origin: ModelOrigin,
    /// A `User` model which the updater no longer finds upstream. Shown with a
    /// "not found upstream" marker; never auto-removed.
    #[serde(default)]
    pub stale: bool,
    /// Whether this is a reasoning/thinking model, when the source publishes
    /// it (models.dev `reasoning`, OpenRouter `supported_parameters`).
    /// `None` = unknown (SambaNova's bare id list, hand-added models).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reasoning: Option<bool>,
}

/// One entry of a global model-usage list ("Fallback sequence" or "Parallel
/// prompts"). The provider is stored as its canonical string form
/// (`ProviderName::as_str()`), the model as the provider's model id.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelUsageEntry {
    pub provider: String,
    pub model_name: String,
    pub enabled: bool,
}

/// How an AI feature dispatches its requests. `SequentialRetry` walks the
/// "Fallback sequence" list and produces one result; `Parallel` fans out to
/// every enabled "Parallel prompts" model (each branch stays on its own
/// model). See docs/ai-model-management-and-fallback.md.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AiRequestMode {
    #[default]
    #[serde(rename = "sequential_retry")]
    SequentialRetry,
    #[serde(rename = "parallel")]
    Parallel,
}

impl AiRequestMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            AiRequestMode::SequentialRetry => "sequential_retry",
            AiRequestMode::Parallel => "parallel",
        }
    }

    /// Parse the canonical string form; unknown values fall back to the default.
    pub fn from_str_or_default(s: &str) -> Self {
        match s {
            "parallel" => AiRequestMode::Parallel,
            _ => AiRequestMode::SequentialRetry,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Provider {
    pub name: ProviderName,
    pub description: String,
    pub enabled: bool,
    /// e.g. OPENROUTER_API_KEY, DEEPSEEK_API_KEY, etc. which may be present as env variables.
    pub api_key_env_var_name: String,
    pub api_key_value: Option<String>,
    pub models: Vec<ModelEntry>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ProviderName {
    Gemini,
    OpenRouter,
    Anthropic,
    OpenAI,
    DeepSeek,
    #[serde(rename = "xAI")]
    XAI,
    Mistral,
    HuggingFace,
    Perplexity,
    NvidiaNim,
    SambaNova,
}

impl ProviderName {
    /// The canonical string form of a provider name: the serde spelling, which is
    /// what `providers.json` carries and what QML passes back to the bridge.
    ///
    /// Note this is *not* the `Debug` form for every variant (`XAI` debugs as
    /// `"XAI"` but is canonically `"xAI"`), so never produce a provider name with
    /// `format!("{:?}", …)`.
    pub fn as_str(&self) -> &'static str {
        match self {
            ProviderName::Gemini => "Gemini",
            ProviderName::OpenRouter => "OpenRouter",
            ProviderName::Anthropic => "Anthropic",
            ProviderName::OpenAI => "OpenAI",
            ProviderName::DeepSeek => "DeepSeek",
            ProviderName::XAI => "xAI",
            ProviderName::Mistral => "Mistral",
            ProviderName::HuggingFace => "HuggingFace",
            ProviderName::Perplexity => "Perplexity",
            ProviderName::NvidiaNim => "NvidiaNim",
            ProviderName::SambaNova => "SambaNova",
        }
    }

    pub const ALL: [ProviderName; 11] = [
        ProviderName::Gemini,
        ProviderName::OpenRouter,
        ProviderName::Anthropic,
        ProviderName::OpenAI,
        ProviderName::DeepSeek,
        ProviderName::XAI,
        ProviderName::Mistral,
        ProviderName::HuggingFace,
        ProviderName::Perplexity,
        ProviderName::NvidiaNim,
        ProviderName::SambaNova,
    ];

    /// Parse a canonical (or legacy `Debug`-form) provider name. Legacy settings
    /// may carry `"XAI"`, produced by the old `format!("{:?}")` call sites.
    pub fn from_canonical_or_legacy(s: &str) -> Option<ProviderName> {
        ProviderName::ALL
            .iter()
            .find(|p| p.as_str() == s || format!("{:?}", p) == s)
            .copied()
    }
}

impl std::fmt::Display for ProviderName {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

// `remote = "Self"` makes the derives generate inherent `serialize` /
// `deserialize` functions instead of the trait impls, so the hand-written impls
// below can wrap them. Deserializing must not be bypassable: `AppSettings` is
// read back in three places (`db/appdata.rs`, `db/mod.rs`, `app_data.rs`), and a
// migration hook at any one call site would silently skip the others.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[serde(remote = "Self")]
pub struct AppSettings {
    pub sutta_font_size: usize,
    pub sutta_max_width: usize,
    pub show_bookmarks: bool,
    pub show_all_variant_readings: bool,
    pub show_glosses: bool,
    pub theme_name: ThemeName,
    pub api_keys: IndexMap<String, String>,
    pub system_prompts: IndexMap<String, String>,
    pub providers: Vec<Provider>,
    pub ai_models_auto_retry: bool,
    pub anki_template_front: String,
    pub anki_template_back: String,
    pub anki_template_cloze_front: String,
    pub anki_template_cloze_back: String,
    pub anki_export_format: AnkiExportFormat,
    pub anki_include_cloze: bool,
    pub search_as_you_type: bool,
    pub open_find_in_sutta_results: bool,
    pub show_bottom_footnotes: bool,
    /// Whether the Sutta Navigation window shows SuttaCentral blurbs on its
    /// level rows. Tree rows never show one, whatever this says.
    /// See docs/sutta-navigation-tree.md
    pub show_navigation_blurbs: bool,
    /// Whether the reading window draws a round grip with arrows on the
    /// draggable panel separators, so users notice they can be dragged.
    pub show_split_drag_handles: bool,
    pub first_time_start: bool,
    /// Extra space (dp) added below the system-provided safe area at the top of
    /// mobile windows. Qt's ApplicationWindow already pads the window by the real
    /// safe-area inset; this is only what the user wants *in addition*.
    /// 0 = rely on the system inset alone.
    /// See docs/android-edge-to-edge-and-safe-areas.md
    pub mobile_extra_top_margin: u32,
    /// Capture of the removed `mobile_top_bar_margin` setting, read from older
    /// stored settings only. `Deserialize` carries the value over into
    /// `mobile_extra_top_margin` and clears this, and it is never written back.
    #[serde(rename = "mobile_top_bar_margin", skip_serializing)]
    pub(crate) legacy_mobile_top_bar_margin: Option<MobileTopBarMargin>,
    /// Whether to check for app and database updates on startup and offer them.
    /// The manual "Check for Updates..." always checks.
    pub notify_about_simsapa_updates: bool,
    /// Whether to check for a newer DPD release on startup and offer it.
    /// Off by default; the manual "Check for Updates..." always checks.
    pub notify_about_dpd_updates: bool,
    /// Update notifications the user chose not to see again, one per kind, as
    /// `"<kind>:<version>"` (kind `app`, `db` or `dpd`). Only the automatic
    /// startup check skips them; the manual "Check for Updates..." shows every
    /// available update. A newer release of the same kind is shown again.
    pub dismissed_update_notifications: Vec<String>,
    /// Whether to opt out of sending device info and usage stats when checking
    /// for updates. When true, the releases API request omits the system info
    /// fields entirely and sends no_stats = true.
    pub dont_send_stats: bool,
    /// Release channel for updates (e.g., "main" or "development")
    /// None means use default "main"
    pub release_channel: Option<String>,
    /// Custom keyboard shortcuts for application actions
    pub app_keybindings: AppKeybindings,
    /// OS-level global hotkeys (separate from `app_keybindings`; carries an
    /// extra `enabled` flag and is delivered by `GlobalHotkeyManager`).
    #[serde(default)]
    pub global_hotkeys: crate::global_hotkeys::GlobalHotkeysConfig,
    /// Include commentary (Aṭṭhakathā .att, Ṭīkā .tik) in translation tab
    pub include_cst_commentary_in_translations: bool,
    /// Include CST Mūla Pāli texts in search results
    pub include_cst_mula_in_search_results: bool,
    /// Whether `include_cst_mula_in_search_results` has been moved to its
    /// current default (true). Absent in settings stored before that, where a
    /// `false` was the old default and not a choice; `Deserialize` then sets
    /// both to true, once.
    #[serde(default)]
    pub cst_mula_in_search_default_applied: bool,
    /// Which edition's record search shows of a text that is in both Pāli
    /// editions. Applies only when both the MS and the CST mūla are included.
    /// See docs/text-processing-for-contains-match-and-fulltext-match-search.md
    pub pali_edition_preference: PaliEditionPreference,
    /// Include commentary records in sutta search results
    pub include_cst_commentary_in_search_results: bool,
    /// Include CST Pāli version in translation tab
    pub include_cst_mula_in_translations: bool,
    /// Include Mahāsaṅgīti (MS) Mūla Pāli texts in search results
    pub include_ms_mula_in_search_results: bool,
    /// Include the Siam Rath Pāli texts (`/pli/siam`, Thai Tipiṭaka bundle) in
    /// search results. See docs/thai-tipitaka-bundle.md.
    #[serde(default = "default_true")]
    pub include_siam_mula_in_search_results: bool,
    /// Include DPD bold-definition (commentary) entries in Dictionary search results.
    /// (Originally backed the "Commentary Definitions in Search" checkbox in the
    /// advanced options; relocated to the Dictionaries panel in the StarDict
    /// import feature. Key preserved so user preferences carry over.)
    #[serde(default = "default_true")]
    pub include_comm_bold_definitions_in_search_results: bool,
    /// DPD enabled in the Dictionaries panel of the dictionary search.
    #[serde(default = "default_true")]
    pub dict_search_dpd_enabled: bool,
    /// Per-dictionary enabled state, keyed by dictionary label (other than DPD and Bold Commentary Definitions).
    #[serde(default)]
    pub dict_search_dict_enabled: IndexMap<String, bool>,
    /// Last-used search mode per search area, keyed by area name
    /// (`"Suttas"`, `"Dictionary"`, `"Library"`). Values are the labels as
    /// they appear in the QML dropdown. Missing entries fall back to the
    /// per-area default at read time.
    #[serde(default)]
    pub search_last_mode: IndexMap<String, String>,
    /// Last-used language filter key per search area, keyed by area name
    /// (`"Suttas"`, `"Dictionary"`, `"Library"`). Values are the language codes
    /// as they appear in the QML dropdown (e.g. `"pli"`, `"en"`). The sentinel
    /// `"Language"` and any missing entry both mean "no language filter".
    #[serde(default)]
    pub search_last_language: IndexMap<String, String>,
    /// Cached set of distinct `dict_words.dict_label` values for non-user-imported
    /// dictionaries. Populated at startup (and refreshed after user-dict
    /// import / delete / rename) so the dictionary search bar doesn't run a
    /// `SELECT DISTINCT` against `dict_words` on every query.
    #[serde(default)]
    pub cached_shipped_source_uids: Vec<String>,
    /// Cached set of distinct DPD `bold_definitions.ref_code` values used as
    /// commentary-definition source uids. Populated at startup (refreshed on
    /// user-dict mutations for symmetry — the underlying DPD table is static
    /// during a session).
    #[serde(default)]
    pub cached_commentary_definitions_source_uids: Vec<String>,
    /// Cached distinct `suttas.language` values. Populated at bootstrap and
    /// refreshed after sutta-language download / removal.
    #[serde(default)]
    pub cached_sutta_languages: Vec<String>,
    /// Cached distinct `dict_words.language` values. Populated at bootstrap and
    /// refreshed after user-dict import / delete / rename.
    #[serde(default)]
    pub cached_dict_languages: Vec<String>,
    /// Cached distinct library languages (merge of `book_spine_items.language`
    /// and `books.language`). Populated at bootstrap; no runtime book-import
    /// path exists today.
    #[serde(default)]
    pub cached_library_languages: Vec<String>,
    /// Whether to restore the last session (open tabs) on startup
    #[serde(default = "default_true")]
    pub restore_last_session: bool,

    // --- Mobile rendering troubleshooting toggles ---
    // These work around GPU framebuffer / scene-graph corruption seen on some
    // flaky Android GPU drivers. All default to off; the user enables them in
    // the Settings → Rendering tab (mobile only). The env-var backed one
    // (`render_loop_basic`) is read in `gui.cpp` before the QApplication is
    // constructed, so it requires an app restart to take effect.
    /// Collapse the per-result-card gradient background to a flat color
    /// (sets `use_flat_bg` on `ListBackground` in `FulltextResults.qml`).
    #[serde(default)]
    pub render_use_flat_results_background: bool,
    /// Disable `clip: true` on the results `ListView` (stencil/scissor clip is
    /// mishandled by some drivers).
    #[serde(default)]
    pub render_disable_results_clip: bool,
    /// Force the single-threaded `basic` Qt Quick render loop
    /// (`QSG_RENDER_LOOP=basic`).
    #[serde(default)]
    pub render_loop_basic: bool,

    // --- Snippet display settings ---

    /// Chars before the matched term in single-snippet mode
    #[serde(default = "default_snippet_chars_before")]
    pub snippet_chars_before: usize,
    /// Chars after the matched term in single-snippet mode
    #[serde(default = "default_snippet_chars_after")]
    pub snippet_chars_after: usize,
    /// Chars before the matched term in all-snippets mode
    #[serde(default = "default_snippet_all_chars_before")]
    pub snippet_all_chars_before: usize,
    /// Chars after the matched term in all-snippets mode
    #[serde(default = "default_snippet_all_chars_after")]
    pub snippet_all_chars_after: usize,
    /// Whether to use default item height (line height x 4) in search results
    #[serde(default = "default_true")]
    pub item_height_use_default: bool,
    /// Fixed item height in pixels (used when item_height_use_default is false)
    #[serde(default)]
    pub item_height_fixed: usize,
    /// Persisted defaults for the sutta display (layout, typography, per-author
    /// colors). Concrete column uid lists are per-view state and are NOT part
    /// of these defaults — the default column set is resolved at render time
    /// (opened sutta + Pāli counterpart). See
    /// tasks/2026-07-01-192905-prd---side-by-side-translation-view.md.
    #[serde(default)]
    pub sutta_display: SuttaDisplayDefaults,

    // --- Gloss tab: AI word selection ---
    /// Whether AI word selection is enabled in the Gloss tab (a model is selected).
    #[serde(default)]
    pub gloss_word_selection_enabled: bool,
    /// Provider name of the selected word-selection model (empty = none).
    #[serde(default)]
    pub gloss_word_selection_provider: String,
    /// Model name used for word selection (empty = none).
    #[serde(default)]
    pub gloss_word_selection_model: String,

    // --- Global model-usage lists (ModelsDialog global options) ---
    /// Models tried one after another by the sequential fallback engine. The
    /// vector order is the fallback order. See
    /// docs/ai-model-management-and-fallback.md.
    #[serde(default)]
    pub ai_fallback_sequence: Vec<ModelUsageEntry>,
    /// Models dispatched simultaneously in parallel-prompt mode. Unordered.
    #[serde(default)]
    pub ai_parallel_prompts: Vec<ModelUsageEntry>,
    /// On a retryable error, fall back to the next enabled model in
    /// `ai_fallback_sequence` (sequential engine). When off, only the first
    /// enabled sequence model is used.
    #[serde(default = "default_true")]
    pub ai_auto_fallback: bool,
    /// Gloss tab: how AI translation requests are dispatched.
    #[serde(default)]
    pub gloss_ai_translate_mode: AiRequestMode,
    /// Prompts tab: how the next assistant response is requested.
    #[serde(default)]
    pub prompts_request_mode: AiRequestMode,
    /// Gloss tab: the gloss layout, Word in Sentence or Headwords.
    #[serde(default = "default_gloss_format")]
    pub gloss_format: crate::types::GlossFormat,
    /// Gloss tab: translate each paragraph as soon as its gloss is complete.
    #[serde(default)]
    pub gloss_auto_translate: bool,
    /// Gloss tab: the user has closed the one-time explanation of the gloss
    /// formats, shown before the first gloss run.
    #[serde(default)]
    pub gloss_format_info_shown: bool,
    /// Gloss tab: the document formats checked in the Export dialog
    /// (`html`, `markdown`, `orgmode`, `docx`, `anki`, `json`).
    #[serde(default = "default_gloss_export_formats")]
    pub gloss_export_formats: Vec<String>,
    /// Gloss tab: the gloss format chosen in the Export dialog, kept apart
    /// from `gloss_format` so the gloss can be read in one format and
    /// exported in the other.
    #[serde(default = "default_gloss_format")]
    pub gloss_export_gloss_format: crate::types::GlossFormat,
    /// Word in Sentence: the lines per word (1 or 2) of the Gloss tab's rows
    /// and of the export tables. One setting for both, so the tab's "Lines
    /// per word" and the Export window's choice start from the same value.
    #[serde(default = "default_gloss_lines_per_word")]
    pub gloss_lines_per_word: u8,
    /// Word in Sentence: the AI word selection also asks for a contextual
    /// meaning for every word with a dictionary sense, not only for the
    /// ambiguous ones (docs/gloss-ai-word-selection.md). On by default:
    /// about 15 % more tokens, with no change in the senses chosen.
    #[serde(default = "default_true")]
    pub gloss_contextual_all: bool,
}

/// Two lines per word: the meanings on the first, grammar and derivation on
/// the second.
pub fn default_gloss_lines_per_word() -> u8 {
    2
}

/// `lines` as a valid lines-per-word value: 1 stays 1, anything else is 2.
pub fn clamp_gloss_lines_per_word(lines: i64) -> u8 {
    if lines == 1 { 1 } else { 2 }
}

fn default_gloss_export_formats() -> Vec<String> {
    vec!["docx".to_string()]
}

fn default_gloss_format() -> crate::types::GlossFormat {
    crate::types::GlossFormat::WordInSentence
}

/// Sutta view layout mode. UI labels are "Solo" / "Columns" / "Lines"; the
/// enum keeps the descriptive line-by-line / side-by-side naming. Both
/// spellings are accepted when parsing (`linebyline`/`lines`,
/// `sidebyside`/`columns`). Solo renders only the opened translation via the
/// standard whole-document path (no Pāli / other translation columns).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum SuttaLayout {
    #[serde(rename = "solo")]
    Solo,
    #[default]
    #[serde(rename = "linebyline", alias = "lines", alias = "line-by-line")]
    LineByLine,
    #[serde(rename = "sidebyside", alias = "columns", alias = "side-by-side")]
    SideBySide,
}

impl SuttaLayout {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "solo" => Some(SuttaLayout::Solo),
            "linebyline" | "lines" | "line-by-line" => Some(SuttaLayout::LineByLine),
            "sidebyside" | "columns" | "side-by-side" => Some(SuttaLayout::SideBySide),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            SuttaLayout::Solo => "solo",
            SuttaLayout::LineByLine => "linebyline",
            SuttaLayout::SideBySide => "sidebyside",
        }
    }
}

/// Where the Pāli text appears in the multi-column sutta view (follows the
/// study.jhana.info "Repeat Pāli" control). The Pāli's default position is
/// the first column; this controls whether/where it repeats:
/// Off = first column only; Alternate = before each translation;
/// AtEnd = first column and once more as the last column.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum RepeatPali {
    #[default]
    #[serde(rename = "off")]
    Off,
    #[serde(rename = "alternate")]
    Alternate,
    #[serde(rename = "atend", alias = "at-end", alias = "at_end")]
    AtEnd,
}

impl RepeatPali {
    pub fn from_str(s: &str) -> Option<Self> {
        match s.to_lowercase().as_str() {
            "off" => Some(RepeatPali::Off),
            "alternate" => Some(RepeatPali::Alternate),
            "atend" | "at-end" | "at_end" => Some(RepeatPali::AtEnd),
            _ => None,
        }
    }

    pub fn as_str(&self) -> &'static str {
        match self {
            RepeatPali::Off => "off",
            RepeatPali::Alternate => "alternate",
            RepeatPali::AtEnd => "atend",
        }
    }
}

/// Font family kind for a sutta text column group.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum SuttaFontFamilyKind {
    #[default]
    Serif,
    Sans,
}

/// Typography settings for one group of sutta view cells (the Pāli cells or
/// the translation cells). Sizes are stored as integer percentages so
/// `AppSettings` stays `Eq` (100 = 1em / normal line height baseline 1.5).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SuttaFontGroup {
    pub family_kind: SuttaFontFamilyKind,
    /// Font size as a percentage of the base sutta font size (100 = 1em).
    pub size_percent: usize,
    /// Line height as a percentage (150 = 1.5).
    pub line_height_percent: usize,
    pub bold: bool,
    pub italic: bool,
}

impl Default for SuttaFontGroup {
    fn default() -> Self {
        SuttaFontGroup {
            family_kind: SuttaFontFamilyKind::Serif,
            size_percent: 100,
            line_height_percent: 150,
            bold: false,
            italic: false,
        }
    }
}

/// Persisted sutta display defaults, nested in `AppSettings` as
/// `sutta_display`. Color maps are keyed by author uid (e.g. "sujato"); "pali"
/// is used for the Pāli column.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SuttaDisplayDefaults {
    pub layout: SuttaLayout,
    /// Pāli column placement/repetition in the multi-column layouts.
    pub repeat_pali: RepeatPali,
    /// Reading-measure width as a percentage of the base `sutta_max_width`
    /// (100 = unchanged). Applied as the `--width-scale` CSS var to both the
    /// line-by-line body measure and the side-by-side per-column cap.
    pub width_percent: usize,
    /// Whether the SuttaCentral-style per-segment reference numbers
    /// (`1.1.1`, `1.1.2`, …) are rendered beside each paragraph. An anchor
    /// navigation forces them on for that render regardless of this default;
    /// see `docs/sutta-display-settings-and-multi-column-view.md`.
    pub show_references: bool,
    /// Whether a Siam Rath Pāli record (`/pli/siam`, Thai script) is shown
    /// romanized. The stored text stays in Thai script; the renderer
    /// romanizes it (`thai_pali_html_to_roman()`). See
    /// docs/thai-tipitaka-bundle.md §6.3.
    pub romanize_thai_pali: bool,
    pub pali_font: SuttaFontGroup,
    pub translation_font: SuttaFontGroup,
    /// Per-author text ("ink") colors, e.g. "sujato" -> "#663399".
    pub author_ink_colors: IndexMap<String, String>,
    /// Per-author column background colors.
    pub author_bg_colors: IndexMap<String, String>,
}

impl Default for SuttaDisplayDefaults {
    fn default() -> Self {
        SuttaDisplayDefaults {
            layout: SuttaLayout::default(),
            repeat_pali: RepeatPali::default(),
            width_percent: 100,
            show_references: false,
            romanize_thai_pali: false,
            // Matches the stylesheet's un-overridden look: Pāli cells render
            // in "Source Sans 3 SSP" at 0.8em (see _suttacentral.sass),
            // translations in the serif body font at 1em. The CSS custom
            // properties applied from these values must not change the
            // appearance of a fresh install.
            pali_font: SuttaFontGroup {
                family_kind: SuttaFontFamilyKind::Sans,
                size_percent: 80,
                line_height_percent: 150,
                ..SuttaFontGroup::default()
            },
            translation_font: SuttaFontGroup::default(),
            author_ink_colors: IndexMap::new(),
            author_bg_colors: IndexMap::new(),
        }
    }
}

/// The built-in default system prompts, keyed as shown in the System Prompts
/// window. Used for `AppSettings::default()`, for merging newly added default
/// keys into existing users' settings on load
/// (`merge_default_system_prompts()`), and for serving individual defaults to
/// the "Reset to Default" button (`SuttaBridge::get_default_system_prompt`).
pub fn default_system_prompts() -> IndexMap<String, String> {
    let mut prompts = IndexMap::new();
    prompts.insert("Gloss Tab: System Prompt".to_string(),
        r#"
You are a helpful assistant for studying the suttas of the Theravāda Pāli Tipitaka and the Pāli language.
Respond with concise answers and respond only with the information requested in the task.
Respond with GFM-Markdown formatted text.
"#.trim().to_string());

    prompts.insert(crate::gloss_translation::TRANSLATION_TEMPLATE_KEY.to_string(),
        r#"
You are a Pāli translator. Using the word senses in the table below, translate the Pāli passage into English. The "Meaning" column gives each word's sense in this passage: a rendering fitted to the sentence where one was chosen, otherwise the dictionary's definition. Do not introduce senses that are not listed; a word without a meaning in the table you may translate as you see fit. Component rows (starting with "- ") give the parts of the compound or sandhi word above them.

Pāli passage:

<<PALI_PASSAGE>>

Chosen word senses:

<<WORD_TABLE>>

Return two translations: "translation", in natural, readable English; and "literal_translation", close to word-by-word, following the Pāli word order and grammar where English allows.

Respond with a JSON object with exactly these two keys, and nothing else (no prose, no markdown code fences):

{"translation": "<natural English>", "literal_translation": "<word-by-word English>"}
"#.trim().to_string());

    prompts.insert("Gloss Tab: Word Selection System Prompt".to_string(),
        r#"
You are an expert in Pāli grammar and vocabulary, assisting with the word-by-word glossing of Theravāda Pāli texts. For each listed word, choose the dictionary entry whose meaning fits the word as used in its context. Some items instead ask which compound break-down (sandhi/compound deconstruction) fits the context, or which sense a component word of a compound has; answer them with the same option format. Respond with JSON only — no explanations, no markdown code fences.
"#.trim().to_string());

    prompts.insert("Gloss Tab: Word Selection Request".to_string(),
        r#"
Each item below is a Pāli word in its context, with candidate options. For each item, select the option that fits the context, and return its "word" value copied verbatim (including sense numbers and diacritics). When two options of an item have the same "word", they also carry a "uid": then return the chosen option's "uid" as well.

The "paragraphs" list gives the full text of each paragraph the items come from, as {"p": <n>, "text": "…"}, with "source" naming the text it is from when that is known (e.g. "dn23/pli/ms"). An item whose id starts with "p<n>w" belongs to paragraph <n>: read the whole paragraph as the context of its items. The item's "context" marks the word's own occurrence with <b>…</b>, which tells repeated words apart.

There are three kinds of items, distinguished by their "id" suffix:

- Sense items (id "p<n>w<n>"): the options are candidate dictionary entries for the word; select the entry whose meaning fits the context.
- Break-down items (id ending in "d"): the word is a compound or sandhi form, and each option's "word" is a possible break-down into component words (e.g. "sādhu + iti"). Select the break-down that fits the context.
- Component items (id ending in "c<n>"): the item's "word" is the compound, and "component_word" names one of its component words; the options are candidate dictionary entries for that component. The item's "deconstructions" array lists the compound's possible break-downs as strings; when the item also has a "breakdowns" array, the component occurs only in those break-downs. Select the entry whose meaning fits the component as used within the compound in context, and keep your component selections consistent with the break-down you selected for that compound (when a break-down item for it is present).

A sense or component item with a single option has no entry to choose: it asks only for the reading and the contextual meaning described below. Return that option's "word" with them.

Some options carry a "grammar_options" list: the grammatical readings of the word for that dictionary entry (e.g. "nt acc sg of ta", "nt nom sg of ta"). When the option you select has one, also return "grammar_index": the 0-based index of the reading that fits the word as used in the context; and "contextual_meanings": one short contextual meaning for each reading, in the order of "grammar_options" (e.g. ["of the nobleman", "for the nobleman"] for "masc gen sg" and "masc dat sg"). Readings that come out the same in English may repeat the same meaning.

An option with "dpd_example": true is the entry whose example in the Digital Pāḷi Dictionary is this very passage: the dictionary's editor chose that sense for this text. Prefer it unless the context clearly rules it out.

Every selection of a sense or component item must also have "contextual_meaning": a short English rendering of the word as used in this sentence (e.g. "arisen", "of the nobleman", "I would dwell"), drawn from the selected entry's dictionary meaning and following the case, number and person of the reading that fits. It is shown to the reader next to the dictionary definition, not in place of it. Give only the core meaning in a few words; do not append grammatical case notes in parentheses.

Common disambiguation rules:

- In the stock phrase "kāyassa bhedā paraṁ maraṇā", "kāyassa" is genitive, "bhedā" and "maraṇā" are ablative singular, and "paraṁ" is the indeclinable "after", never nominative plurals.
- A final vowel lengthened before a quotative "'ti" is sandhi: at the end of a quotation, prefer the break-down that restores the short vowel (e.g. "upapajjanti + iti"), unless the context clearly needs the long-vowel reading.
- In "yena <person or place> tena upasaṅkami", "yena" and "tena" are the adverbs "where … there", not instrumental pronouns.
- Inside direct speech, a word set off by commas that addresses the listener (e.g. "bho", or a teacher's name) is usually vocative.
- A counted span of time, such as "paṇṇavīsativassāni" or "vassāni" ("for twenty-five years"), is accusative of duration, not nominative.
- When the dative and the genitive reading of the same form are offered, prefer the genitive for possession or relation ("of X"); choose the dative only for a recipient, purpose or benefit ("for X", "to X").

<<WORD_SELECTION_JSON>>

Respond with JSON in exactly this format, one selection per item:

{"selections": [{"id": "<item id>", "word": "<chosen option's word>", "grammar_index": <index, when the option has grammar_options>, "contextual_meaning": "<meaning in context>", "contextual_meanings": ["<meaning for each reading, when the option has grammar_options>"]}]}

A selection entry may also carry two optional fields: "confidence" — either "confident" (the default) or "review" when the context is insufficient to decide; and "note" — a one-line reason for "review" entries.
"#.trim().to_string());

    prompts.insert("Prompts Tab: System Prompt".to_string(),
        r#"
You are a helpful assistant for studying the suttas of the Theravāda Pāli Tipitaka and the Pāli language.
Respond with concise answers and respond only with the information requested in the task.
Respond with GFM-Markdown formatted text.
"#.trim().to_string());

    prompts
}

/// Earlier default texts of system prompts. A user's prompt still equal to
/// one of these was never edited, so `merge_default_system_prompts()`
/// replaces it with the current default; an edited prompt is kept.
fn superseded_default_system_prompts() -> Vec<(&'static str, &'static str)> {
    vec![
        ("Gloss Tab: AI Translation", r#"
You are a Pāli translator. Using the word senses in the table below, translate the Pāli passage into English. The "Definition" column is the dictionary's range of senses for each word. Do not introduce senses that are not listed in the Definition; a word without a Definition in the table you may translate as you see fit. When the table has a "Contextual" column, it is the suggested rendering of the word in this sentence: prefer it for the literal translation. The natural translation may choose other wording from within the Definition, and where a Contextual value does not fit its Definition, follow the Definition instead. Component rows (starting with "- ") give the parts of the compound or sandhi word above them.

Pāli passage:

<<PALI_PASSAGE>>

Chosen word senses:

<<WORD_TABLE>>

Return two translations: "translation", in natural, readable English; and "literal_translation", close to word-by-word, following the Pāli word order and grammar where English allows.

Respond with a JSON object with exactly these two keys, and nothing else (no prose, no markdown code fences):

{"translation": "<natural English>", "literal_translation": "<word-by-word English>"}
"#),
        ("Gloss Tab: Word Selection Request", r#"
Each item below is a Pāli word in its context, with candidate options. For each item, select the option that fits the context, and return its "word" value copied verbatim (including sense numbers and diacritics) and its "uid".

The "paragraphs" list gives the full text of each paragraph the items come from, as {"p": <n>, "text": "…"}, with "source" naming the text it is from when that is known (e.g. "dn23/pli/ms"). An item whose id starts with "p<n>w" belongs to paragraph <n>: read the whole paragraph as the context of its items. The item's "context" marks the word's own occurrence with <b>…</b>, which tells repeated words apart.

There are three kinds of items, distinguished by their "id" suffix:

- Sense items (id "p<n>w<n>"): the options are candidate dictionary entries for the word; select the entry whose meaning fits the context.
- Break-down items (id ending in "d"): the word is a compound or sandhi form, and each option's "word" is a possible break-down into component words (e.g. "sādhu + iti"; the option "uid" is a pseudo-uid like "d:0"). Select the break-down that fits the context.
- Component items (id ending in "c<n>"): the item's "word" is the compound, and "component_word" names one of its component words; the options are candidate dictionary entries for that component. The item's "deconstructions" array lists the compound's possible break-downs as strings; when the item also has a "breakdowns" array, the component occurs only in those break-downs. Select the entry whose meaning fits the component as used within the compound in context, and keep your component selections consistent with the break-down you selected for that compound (when a break-down item for it is present).

A sense or component item with a single option has no entry to choose: it asks only for the reading and the contextual meaning described below. Return that option's "word" with them.

Some options carry a "grammar_options" list: the grammatical readings of the word for that dictionary entry (e.g. "nt acc sg of ta", "nt nom sg of ta"). When the option you select has one, also return "grammar_index": the 0-based index of the reading that fits the word as used in the context; and "contextual_meanings": one short contextual meaning for each reading, in the order of "grammar_options" (e.g. ["of the nobleman", "for the nobleman"] for "masc gen sg" and "masc dat sg"). Readings that come out the same in English may repeat the same meaning.

An option with "dpd_example": true is the entry whose example in the Digital Pāḷi Dictionary is this very passage: the dictionary's editor chose that sense for this text. Prefer it unless the context clearly rules it out.

Every selection of a sense or component item must also have "contextual_meaning": a short English rendering of the word as used in this sentence (e.g. "arisen", "of the nobleman", "I would dwell"), drawn from the selected entry's dictionary meaning and following the case, number and person of the reading that fits. It is shown to the reader next to the dictionary definition, not in place of it. Give only the core meaning in a few words; do not append grammatical case notes in parentheses.

Common disambiguation rules:

- In the stock phrase "kāyassa bhedā paraṁ maraṇā", "kāyassa" is genitive, "bhedā" and "maraṇā" are ablative singular, and "paraṁ" is the indeclinable "after", never nominative plurals.
- A final vowel lengthened before a quotative "'ti" is sandhi: at the end of a quotation, prefer the break-down that restores the short vowel (e.g. "upapajjanti + iti"), unless the context clearly needs the long-vowel reading.
- In "yena <person or place> tena upasaṅkami", "yena" and "tena" are the adverbs "where … there", not instrumental pronouns.
- Inside direct speech, a word set off by commas that addresses the listener (e.g. "bho", or a teacher's name) is usually vocative.
- A counted span of time, such as "paṇṇavīsativassāni" or "vassāni" ("for twenty-five years"), is accusative of duration, not nominative.
- When the dative and the genitive reading of the same form are offered, prefer the genitive for possession or relation ("of X"); choose the dative only for a recipient, purpose or benefit ("for X", "to X").

<<WORD_SELECTION_JSON>>

Respond with JSON in exactly this format, one selection per item:

{"selections": [{"id": "<item id>", "word": "<chosen option's word>", "uid": "<chosen option's uid>", "grammar_index": <index, when the option has grammar_options>, "contextual_meaning": "<meaning in context>", "contextual_meanings": ["<meaning for each reading, when the option has grammar_options>"]}]}

A selection entry may also carry two optional fields: "confidence" — either "confident" (the default) or "review" when the context is insufficient to decide; and "note" — a one-line reason for "review" entries.
"#),
        ("Gloss Tab: Word Selection Request", r#"
Each item below is a Pāli word in its context, with candidate options. For each item, select the option that fits the context, and return its "word" value copied verbatim (including sense numbers and diacritics).

There are three kinds of items, distinguished by their "id" suffix:

- Sense items (id "p<n>w<n>"): the options are candidate dictionary entries for the word; select the entry whose meaning fits the context.
- Break-down items (id ending in "d"): the word is a compound or sandhi form, and each option's "word" is a possible break-down into component words (e.g. "sādhu + iti"; the option "uid" is a pseudo-uid like "d:0"). Select the break-down that fits the context.
- Component items (id ending in "c<n>"): the item's "word" is the compound, and "component_word" names one of its component words; the options are candidate dictionary entries for that component. The item's "deconstructions" array lists the compound's possible break-downs as strings; when the item also has a "breakdowns" array, the component occurs only in those break-downs. Select the entry whose meaning fits the component as used within the compound in context, and keep your component selections consistent with the break-down you selected for that compound (when a break-down item for it is present).

A sense or component item with a single option has no entry to choose: it asks only for the reading and the contextual meaning described below. Return that option's "word" with them.

Some options carry a "grammar_options" list: the grammatical readings of the word for that dictionary entry (e.g. "nt acc sg of ta", "nt nom sg of ta"). When the option you select has one, also return "grammar_index": the 0-based index of the reading that fits the word as used in the context; and "contextual_meanings": one short contextual meaning for each reading, in the order of "grammar_options" (e.g. ["of the nobleman", "for the nobleman"] for "masc gen sg" and "masc dat sg"). Readings that come out the same in English may repeat the same meaning.

Every selection of a sense or component item must also have "contextual_meaning": a short English rendering of the word as used in this sentence (e.g. "arisen", "of the nobleman", "I would dwell"), drawn from the selected entry's dictionary meaning and following the case, number and person of the reading that fits. It is shown to the reader next to the dictionary definition, not in place of it. Give only the core meaning in a few words; do not append grammatical case notes in parentheses.

<<WORD_SELECTION_JSON>>

Respond with JSON in exactly this format, one selection per item:

{"selections": [{"id": "<item id>", "word": "<chosen option's word>", "grammar_index": <index, when the option has grammar_options>, "contextual_meaning": "<meaning in context>", "contextual_meanings": ["<meaning for each reading, when the option has grammar_options>"]}]}

A selection entry may also carry two optional fields: "confidence" — either "confident" (the default) or "review" when the context is insufficient to decide; and "note" — a one-line reason for "review" entries.
"#),
        ("Gloss Tab: AI Translation", r#"
You are a Pāli translator. Using the word senses in the table below, translate the Pāli passage into English. Do not introduce senses that are not listed; a word without a sense in the table you may translate as you see fit. Component rows (starting with "- ") give the parts of the compound or sandhi word above them.

Pāli passage:

<<PALI_PASSAGE>>

Chosen word senses:

<<WORD_TABLE>>

Return two translations: "translation", in natural, readable English; and "literal_translation", close to word-by-word, following the Pāli word order and grammar where English allows.

Respond with a JSON object with exactly these two keys, and nothing else (no prose, no markdown code fences):

{"translation": "<natural English>", "literal_translation": "<word-by-word English>"}
"#),
        ("Gloss Tab: Word Selection Request", r#"
Each item below is a Pāli word in its context, with candidate options. For each item, select the option that fits the context, and return its "word" value copied verbatim (including sense numbers and diacritics).

There are three kinds of items, distinguished by their "id" suffix:

- Sense items (id "p<n>w<n>"): the options are candidate dictionary entries for the word; select the entry whose meaning fits the context.
- Break-down items (id ending in "d"): the word is a compound or sandhi form, and each option's "word" is a possible break-down into component words (e.g. "sādhu + iti"; the option "uid" is a pseudo-uid like "d:0"). Select the break-down that fits the context.
- Component items (id ending in "c<n>"): the item's "word" is the compound, and "component_word" names one of its component words; the options are candidate dictionary entries for that component. The item's "deconstructions" array lists the compound's possible break-downs as strings; when the item also has a "breakdowns" array, the component occurs only in those break-downs. Select the entry whose meaning fits the component as used within the compound in context, and keep your component selections consistent with the break-down you selected for that compound (when a break-down item for it is present).

Some options carry a "grammar_options" list: the grammatical readings of the word for that dictionary entry (e.g. "nt acc sg of ta", "nt nom sg of ta"). When the option you select has one, also return "grammar_index": the 0-based index of the reading that fits the word as used in the context. An item with a single option asks only for this reading.

For every selection, also return "contextual_meaning": the selected entry's dictionary meaning adjusted to fit the grammar and the context (e.g. "dwells" -> "I would dwell"), in a few words. Give only the core meaning; do not append grammatical case notes in parentheses.

<<WORD_SELECTION_JSON>>

Respond with JSON in exactly this format, one selection per item:

{"selections": [{"id": "<item id>", "word": "<chosen option's word>", "grammar_index": <index, when the option has grammar_options>, "contextual_meaning": "<meaning in context>"}]}

A selection entry may also carry two optional fields: "confidence" — either "confident" (the default) or "review" when the context is insufficient to decide; and "note" — a one-line reason for "review" entries.
"#),
        ("Gloss Tab: Word Selection Request", r#"
Each item below is a Pāli word in its context, with candidate options. For each item, select the option that fits the context, and return its "word" value copied verbatim (including sense numbers and diacritics).

There are three kinds of items, distinguished by their "id" suffix:

- Sense items (id "p<n>w<n>"): the options are candidate dictionary entries for the word; select the entry whose meaning fits the context.
- Break-down items (id ending in "d"): the word is a compound or sandhi form, and each option's "word" is a possible break-down into component words (e.g. "sādhu + iti"; the option "uid" is a pseudo-uid like "d:0"). Select the break-down that fits the context.
- Component items (id ending in "c<n>"): the item's "word" is the compound, and "component_word" names one of its component words; the options are candidate dictionary entries for that component. The item's "deconstructions" array lists the compound's possible break-downs as strings; when the item also has a "breakdowns" array, the component occurs only in those break-downs. Select the entry whose meaning fits the component as used within the compound in context, and keep your component selections consistent with the break-down you selected for that compound (when a break-down item for it is present).

<<WORD_SELECTION_JSON>>

Respond with JSON in exactly this format, one selection per item:

{"selections": [{"id": "<item id>", "word": "<chosen option's word>"}]}

A selection entry may also carry two optional fields: "confidence" — either "confident" (the default) or "review" when the context is insufficient to decide; and "note" — a one-line reason for "review" entries.
"#),
    ]
}

fn default_true() -> bool {
    true
}

#[allow(dead_code)]
fn default_false() -> bool {
    false
}

fn default_snippet_chars_before() -> usize {
    30
}

fn default_snippet_chars_after() -> usize {
    350
}

fn default_snippet_all_chars_before() -> usize {
    30
}

// Use 200 for shorter results text in all-snippets mode
fn default_snippet_all_chars_after() -> usize {
    200
}

impl Serialize for AppSettings {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // The inherent fn generated by the derive, not this trait method.
        AppSettings::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for AppSettings {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // The inherent fn generated by the derive, not this trait method.
        let mut settings = AppSettings::deserialize(deserializer)?;
        settings.migrate_mobile_top_bar_margin();
        settings.migrate_cst_mula_in_search_default();
        Ok(settings)
    }
}

impl AppSettings {
    /// Whether the user chose not to see the notification of this `kind`
    /// (`app`, `db`, `dpd`) and `version` again.
    pub fn is_update_notification_dismissed(&self, kind: &str, version: &str) -> bool {
        let key = format!("{}:{}", kind, version);
        self.dismissed_update_notifications.iter().any(|k| *k == key)
    }

    /// Record that the notification of this `kind` and `version` is not to be
    /// shown again. It replaces an earlier entry of the same kind: a newer
    /// release supersedes it, so the list holds at most one entry per kind.
    pub fn dismiss_update_notification(&mut self, kind: &str, version: &str) {
        let prefix = format!("{}:", kind);
        self.dismissed_update_notifications.retain(|k| !k.starts_with(&prefix));
        self.dismissed_update_notifications.push(format!("{}{}", prefix, version));
    }

    /// Carry the removed `mobile_top_bar_margin` setting over to
    /// `mobile_extra_top_margin`: `SystemValue` -> 0 (Qt supplies the inset),
    /// `CustomValue(v)` -> v (the user keeps the spacing they chose).
    ///
    /// The container-level `#[serde(default)]` makes an absent key and an
    /// explicit `0` indistinguishable, so the carry-over is applied whenever the
    /// new value is `0` — which is the same result either way, since
    /// `SystemValue` migrates to `0`.
    fn migrate_mobile_top_bar_margin(&mut self) {
        if let Some(legacy) = self.legacy_mobile_top_bar_margin.take() {
            if self.mobile_extra_top_margin == 0 {
                self.mobile_extra_top_margin = match legacy {
                    MobileTopBarMargin::SystemValue => 0,
                    MobileTopBarMargin::CustomValue(value) => value,
                };
            }
        }
    }
}

impl AppSettings {
    /// Move `include_cst_mula_in_search_results` to its current default of
    /// true, once. Before that the default was false, so a stored `false`
    /// without the marker is the old default and not a choice. A choice made
    /// afterwards is stored with the marker, and is kept.
    fn migrate_cst_mula_in_search_default(&mut self) {
        if !self.cst_mula_in_search_default_applied {
            self.include_cst_mula_in_search_results = true;
            self.cst_mula_in_search_default_applied = true;
        }
    }
}

/// Which edition search shows of a text that is in both Pāli editions,
/// Mahāsaṅgīti (`/pli/ms`) and CST (`/pli/cst`). A text in only one edition is
/// shown whatever this says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum PaliEditionPreference {
    #[default]
    Ms,
    Cst,
    Both,
}

impl PaliEditionPreference {
    /// The string form: `ms`, `cst` or `both`.
    pub fn as_str(&self) -> &'static str {
        match self {
            PaliEditionPreference::Ms => "ms",
            PaliEditionPreference::Cst => "cst",
            PaliEditionPreference::Both => "both",
        }
    }

    /// The `source_uid` of the edition whose records in both editions search
    /// hides: `cst` for `Ms`, `ms` for `Cst`. `None` for `Both`, and when
    /// either mūla edition is excluded as a whole, since the exclusion already
    /// decides which edition is shown.
    pub fn hidden_edition(&self, include_ms_mula: bool, include_cst_mula: bool) -> Option<&'static str> {
        if !include_ms_mula || !include_cst_mula {
            return None;
        }
        match self {
            PaliEditionPreference::Ms => Some("cst"),
            PaliEditionPreference::Cst => Some("ms"),
            PaliEditionPreference::Both => None,
        }
    }

    /// Parse the string form. `None` for anything but `ms`, `cst` or `both`.
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "ms" => Some(PaliEditionPreference::Ms),
            "cst" => Some(PaliEditionPreference::Cst),
            "both" => Some(PaliEditionPreference::Both),
            _ => None,
        }
    }
}

impl Default for AppSettings {
    fn default() -> Self {
        AppSettings {
            sutta_font_size: 22,
            sutta_max_width: 75,
            show_bookmarks: true,
            show_all_variant_readings: false,
            show_glosses: false,
            theme_name: ThemeName::Light,
            api_keys: IndexMap::new(),
            system_prompts: default_system_prompts(),
            providers: {
                match serde_json::from_str::<Vec<Provider>>(PROVIDERS_JSON) {
                    Ok(providers) => providers,
                    Err(e) => {
                        error(&format!("Failed to parse providers JSON: {}", e));
                        vec![]
                    }
                }
            },
            ai_models_auto_retry: false,

            anki_template_front: r#"<style>
.word \{
color: #CF6303;
font-size: 1.2em;
}
.snippet \{ color: #504949; }
</style>
<div>
<p class="word">{word_stem}</p>
<p class="snippet">{context_snippet}</p>
</div>"#.to_string(),

            anki_template_back: r#"<style>
.gram \{ color: #BA9903; font-weight: bold; }
.constr \{ color: #890339; font-weight: bold; }
.constr-desc \{ color: #6E505E; }
table \{ text-align: left; }
table tr \{ text-align: left; }
table tr td \{ text-align: left; padding: 0.1em 0.5em; }
</style>
<div>
<p>{vocab.summary}</p>
<table style="padding-top: 0.5em;">
<tr>
    <td class="gram">Meaning:</td>
    <td>{dpd.meaning_1}</td>
</tr>
<tr>
    <td class="gram">Grammar:</td>
    <td>{dpd.grammar}</td>
</tr>
<tr>
    <td class="gram">Pos:</td>
    <td>{dpd.pos}</td>
</tr>
<tr>
    <td class="constr">Root:</td>
    <td class="constr-desc">
        {{ if dpd.root_key }}
            {root.root_clean}･{root.root_group} {root.root_sign} ({root.root_meaning})
        {{ endif }}
    </td>
</tr>
<tr>
    <td class="constr">Construction:</td>
    <td class="constr-desc">{dpd.construction}</td>
</tr>
</table>
</div>"#.to_string(),

            anki_template_cloze_front: "<div>{context_snippet}</div>".to_string(),
            anki_template_cloze_back: "<div>{vocab.summary}</div>".to_string(),
            anki_export_format: AnkiExportFormat::Templated,
            anki_include_cloze: true,
            search_as_you_type: true,
            open_find_in_sutta_results: true,
            show_bottom_footnotes: true,
            show_navigation_blurbs: true,
            show_split_drag_handles: true,
            first_time_start: true,
            mobile_extra_top_margin: 0,
            legacy_mobile_top_bar_margin: None,
            notify_about_simsapa_updates: true,
            notify_about_dpd_updates: false,
            dismissed_update_notifications: Vec::new(),
            dont_send_stats: false,
            release_channel: None,
            app_keybindings: AppKeybindings::default(),
            global_hotkeys: crate::global_hotkeys::GlobalHotkeysConfig::default(),
            include_cst_commentary_in_translations: false,
            include_cst_mula_in_search_results: true,
            cst_mula_in_search_default_applied: true,
            pali_edition_preference: PaliEditionPreference::Ms,
            include_cst_commentary_in_search_results: true,
            include_cst_mula_in_translations: false,
            include_ms_mula_in_search_results: true,
            include_siam_mula_in_search_results: true,
            include_comm_bold_definitions_in_search_results: true,
            dict_search_dpd_enabled: true,
            dict_search_dict_enabled: IndexMap::new(),
            search_last_mode: IndexMap::new(),
            search_last_language: IndexMap::new(),
            cached_shipped_source_uids: Vec::new(),
            cached_commentary_definitions_source_uids: Vec::new(),
            cached_sutta_languages: Vec::new(),
            cached_dict_languages: Vec::new(),
            cached_library_languages: Vec::new(),
            restore_last_session: true,
            render_use_flat_results_background: false,
            render_disable_results_clip: false,
            render_loop_basic: false,
            snippet_chars_before: default_snippet_chars_before(),
            snippet_chars_after: default_snippet_chars_after(),
            snippet_all_chars_before: default_snippet_all_chars_before(),
            snippet_all_chars_after: default_snippet_all_chars_after(),
            item_height_use_default: true,
            item_height_fixed: 100,
            sutta_display: SuttaDisplayDefaults::default(),
            gloss_word_selection_enabled: false,
            gloss_word_selection_provider: String::new(),
            gloss_word_selection_model: String::new(),
            ai_fallback_sequence: Vec::new(),
            ai_parallel_prompts: Vec::new(),
            ai_auto_fallback: true,
            gloss_ai_translate_mode: AiRequestMode::default(),
            prompts_request_mode: AiRequestMode::default(),
            gloss_format: default_gloss_format(),
            gloss_auto_translate: false,
            gloss_format_info_shown: false,
            gloss_export_formats: default_gloss_export_formats(),
            gloss_export_gloss_format: default_gloss_format(),
            gloss_lines_per_word: default_gloss_lines_per_word(),
            gloss_contextual_all: true,
        }
    }
}

impl AppSettings {
    /// Insert any missing built-in default `system_prompts` keys, so existing
    /// users' settings gain newly added prompts without overwriting their
    /// edits to existing keys. Returns true if any key was added.
    /// Insert the default prompts missing from the settings, and upgrade the
    /// prompts still equal to an earlier default (never edited) to the
    /// current one. Returns whether anything changed.
    pub fn merge_default_system_prompts(&mut self) -> bool {
        let mut changed = false;
        let defaults = default_system_prompts();
        for (prompt_key, old_text) in superseded_default_system_prompts() {
            if let Some(current) = self.system_prompts.get_mut(prompt_key)
                && current.trim() == old_text.trim()
                && let Some(new_text) = defaults.get(prompt_key)
            {
                *current = new_text.clone();
                changed = true;
            }
        }
        for (prompt_key, prompt_text) in defaults {
            if !self.system_prompts.contains_key(&prompt_key) {
                self.system_prompts.insert(prompt_key, prompt_text);
                changed = true;
            }
        }
        changed
    }

    pub fn theme_name_as_string(&self) -> String {
        match self.theme_name {
            ThemeName::Light => "light".to_string(),
            ThemeName::Dark => "dark".to_string(),
        }
    }

    pub fn set_theme_name_from_str(&mut self, theme_name: &str) {
        let theme_name = match theme_name.to_lowercase().as_str() {
            "light" => ThemeName::Light,
            "dark" => ThemeName::Dark,
            _ => {
                error(&format!("Can't recognize theme name: {}, using the default ThemeName::Light", theme_name));
                ThemeName::Light
            }
        };
        self.theme_name = theme_name;
    }

}

/// Anki CSV export format type
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum AnkiExportFormat {
    Simple,
    Templated,
    DataCsv,
}

/// Removed setting, kept only to read the value out of older stored settings.
/// Replaced by `AppSettings::mobile_extra_top_margin`; see the `Deserialize`
/// impl for `AppSettings` and docs/android-edge-to-edge-and-safe-areas.md
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[derive(Default)]
pub(crate) enum MobileTopBarMargin {
    #[default]
    SystemValue,
    CustomValue(u32),
}


#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeName {
    #[serde(rename = "light")]
    Light,
    #[serde(rename = "dark")]
    Dark,
}

/// Definition of a keybinding action loaded from JSON (used for defaults and UI display)
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeybindingDefinition {
    /// Unique identifier for the action (e.g., "focus_search")
    pub id: String,
    /// Human-readable name for display (e.g., "Focus Search Input")
    pub name: String,
    /// Description of what the action does (for UI help text)
    pub description: String,
    /// Default keyboard shortcuts for this action
    pub shortcuts: Vec<String>,
}

/// Returns the keybinding definitions loaded from the embedded JSON
fn get_keybinding_definitions() -> Vec<KeybindingDefinition> {
    match serde_json::from_str::<Vec<KeybindingDefinition>>(KEYBINDINGS_JSON) {
        Ok(definitions) => definitions,
        Err(e) => {
            error(&format!("Failed to parse keybindings JSON: {}", e));
            vec![]
        }
    }
}

/// Stores custom keyboard shortcuts for application actions.
/// Maps action IDs to lists of key sequences (e.g., "settings" -> ["Ctrl+,"])
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppKeybindings {
    /// Mapping of action ID to list of keyboard shortcuts
    pub bindings: IndexMap<String, Vec<String>>,
}

impl Default for AppKeybindings {
    fn default() -> Self {
        let definitions = get_keybinding_definitions();
        let mut bindings = IndexMap::new();

        for def in definitions {
            bindings.insert(def.id, def.shortcuts);
        }

        AppKeybindings { bindings }
    }
}

impl AppKeybindings {
    /// Returns a mapping of action IDs to human-readable names for UI display.
    pub fn get_action_names() -> IndexMap<String, String> {
        let definitions = get_keybinding_definitions();
        let mut names = IndexMap::new();

        for def in definitions {
            names.insert(def.id, def.name);
        }

        names
    }

    /// Returns a mapping of action IDs to descriptions for UI display.
    pub fn get_action_descriptions() -> IndexMap<String, String> {
        let definitions = get_keybinding_definitions();
        let mut descriptions = IndexMap::new();

        for def in definitions {
            descriptions.insert(def.id, def.description);
        }

        descriptions
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// DPD update notifications are off by default, also for settings saved
    /// before the setting existed.
    #[test]
    fn notify_about_dpd_updates_defaults_off() {
        assert!(!AppSettings::default().notify_about_dpd_updates);

        let mut json: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&serde_json::to_string(&AppSettings::default()).unwrap()).unwrap();
        assert!(json.remove("notify_about_dpd_updates").is_some());
        let settings: AppSettings = serde_json::from_value(serde_json::Value::Object(json)).unwrap();
        assert!(!settings.notify_about_dpd_updates);
        assert!(settings.notify_about_simsapa_updates);
    }

    /// A dismissed notification matches only its own kind and version, a
    /// second dismissal of the same kind replaces the first, and settings saved
    /// before the field existed load with none dismissed.
    #[test]
    fn dismissed_update_notifications() {
        let mut settings = AppSettings::default();
        assert!(!settings.is_update_notification_dismissed("app", "1.4.0"));

        settings.dismiss_update_notification("app", "1.4.0");
        settings.dismiss_update_notification("dpd", "2026.11.01");
        assert!(settings.is_update_notification_dismissed("app", "1.4.0"));
        assert!(!settings.is_update_notification_dismissed("app", "1.4.1"));
        assert!(!settings.is_update_notification_dismissed("db", "1.4.0"));

        settings.dismiss_update_notification("app", "1.4.1");
        assert!(!settings.is_update_notification_dismissed("app", "1.4.0"));
        assert!(settings.is_update_notification_dismissed("app", "1.4.1"));
        assert!(settings.is_update_notification_dismissed("dpd", "2026.11.01"));
        assert_eq!(settings.dismissed_update_notifications.len(), 2);

        let mut json: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&serde_json::to_string(&AppSettings::default()).unwrap()).unwrap();
        assert!(json.remove("dismissed_update_notifications").is_some());
        let settings: AppSettings = serde_json::from_value(serde_json::Value::Object(json)).unwrap();
        assert!(settings.dismissed_update_notifications.is_empty());
    }

    /// The Gloss Export dialog's formats default to DOCX, also for settings
    /// saved before the setting existed, and an empty choice is kept.
    #[test]
    fn gloss_export_formats_default_and_round_trip() {
        assert_eq!(AppSettings::default().gloss_export_formats, vec!["docx".to_string()]);

        let mut json: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&serde_json::to_string(&AppSettings::default()).unwrap()).unwrap();
        assert!(json.remove("gloss_export_formats").is_some());
        let settings: AppSettings = serde_json::from_value(serde_json::Value::Object(json)).unwrap();
        assert_eq!(settings.gloss_export_formats, vec!["docx".to_string()]);

        let mut settings = AppSettings::default();
        settings.gloss_export_formats = vec!["html".to_string(), "anki".to_string()];
        let loaded: AppSettings = serde_json::from_str(&serde_json::to_string(&settings).unwrap()).unwrap();
        assert_eq!(loaded.gloss_export_formats, vec!["html".to_string(), "anki".to_string()]);
    }

    /// The Export dialog's gloss format is its own setting: it defaults to
    /// Word in Sentence, also for settings saved before it existed, and does
    /// not follow the Gloss tab's format.
    #[test]
    fn gloss_export_gloss_format_is_separate() {
        let mut json: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&serde_json::to_string(&AppSettings::default()).unwrap()).unwrap();
        assert!(json.remove("gloss_export_gloss_format").is_some());
        json.insert("gloss_format".to_string(), serde_json::json!("headwords"));
        let settings: AppSettings = serde_json::from_value(serde_json::Value::Object(json)).unwrap();
        assert_eq!(settings.gloss_format, crate::types::GlossFormat::Headwords);
        assert_eq!(settings.gloss_export_gloss_format, crate::types::GlossFormat::WordInSentence);
    }

    /// Settings saved before the lines-per-word choice existed read as two
    /// lines.
    #[test]
    fn gloss_lines_per_word_defaults_to_two() {
        let mut json: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&serde_json::to_string(&AppSettings::default()).unwrap()).unwrap();
        assert_eq!(json.remove("gloss_lines_per_word"), Some(serde_json::json!(2)));
        let settings: AppSettings = serde_json::from_value(serde_json::Value::Object(json)).unwrap();
        assert_eq!(settings.gloss_lines_per_word, 2);
        assert_eq!(clamp_gloss_lines_per_word(1), 1);
        assert_eq!(clamp_gloss_lines_per_word(0), 2);
        assert_eq!(clamp_gloss_lines_per_word(3), 2);
    }

    /// "Contextual meaning for every word" is on by default, also for
    /// settings saved before it existed; a stored choice is kept.
    #[test]
    fn gloss_contextual_all_defaults_to_on() {
        let mut json: serde_json::Map<String, serde_json::Value> =
            serde_json::from_str(&serde_json::to_string(&AppSettings::default()).unwrap()).unwrap();
        assert_eq!(json.remove("gloss_contextual_all"), Some(serde_json::json!(true)));
        let settings: AppSettings = serde_json::from_value(serde_json::Value::Object(json.clone())).unwrap();
        assert!(settings.gloss_contextual_all);
        json.insert("gloss_contextual_all".to_string(), serde_json::json!(false));
        let settings: AppSettings = serde_json::from_value(serde_json::Value::Object(json)).unwrap();
        assert!(!settings.gloss_contextual_all);
    }

    /// Settings saved before the two-part translation template existed gain
    /// it on load; an unedited earlier word-selection request is upgraded, an
    /// edited one is kept.
    #[test]
    fn merge_default_system_prompts_adds_and_upgrades() {
        let translation_key = crate::gloss_translation::TRANSLATION_TEMPLATE_KEY;
        let request_key = "Gloss Tab: Word Selection Request";
        let old_requests: Vec<&str> = superseded_default_system_prompts()
            .into_iter()
            .filter(|(k, _)| *k == request_key)
            .map(|(_, text)| text)
            .collect();
        // The one that asked for every uid, the ones before the paragraph
        // texts, with contextual meanings for every reading, with grammar
        // readings, and the first.
        assert_eq!(old_requests.len(), 4);
        let defaults = default_system_prompts();
        assert!(old_requests.iter().all(|old| old.trim() != defaults[request_key]));

        let mut settings = AppSettings::default();
        for old_request in old_requests {
            settings.system_prompts.shift_remove(translation_key);
            settings.system_prompts.insert(request_key.to_string(), old_request.trim().to_string());
            assert!(settings.merge_default_system_prompts());
            assert_eq!(settings.system_prompts[translation_key], defaults[translation_key]);
            assert!(settings.system_prompts[translation_key].contains("<<WORD_TABLE>>"));
            assert_eq!(settings.system_prompts[request_key], defaults[request_key]);
            assert!(settings.system_prompts[request_key].contains("\"contextual_meanings\""));
            assert!(settings.system_prompts[request_key].contains("\"paragraphs\"") && settings.system_prompts[request_key].contains("\"dpd_example\""));
        }

        settings.system_prompts.insert(request_key.to_string(), "my own request".to_string());
        assert!(!settings.merge_default_system_prompts());
        assert_eq!(settings.system_prompts[request_key], "my own request");

        // The earlier translation templates.
        let old_translations: Vec<&str> = superseded_default_system_prompts()
            .into_iter()
            .filter(|(k, _)| *k == translation_key)
            .map(|(_, text)| text)
            .collect();
        // The one with the Contextual and Definition columns, and the one
        // before it.
        assert_eq!(old_translations.len(), 2);
        for old in old_translations {
            assert_ne!(old.trim(), defaults[translation_key]);
            settings.system_prompts.insert(translation_key.to_string(), old.trim().to_string());
            assert!(settings.merge_default_system_prompts());
            assert_eq!(settings.system_prompts[translation_key], defaults[translation_key]);
            assert!(settings.system_prompts[translation_key].contains("\"Meaning\" column"));
            assert!(settings.system_prompts[translation_key].contains("<<PALI_PASSAGE>>"));
        }

        settings.system_prompts.insert(translation_key.to_string(), "my own translation".to_string());
        assert!(!settings.merge_default_system_prompts());
        assert_eq!(settings.system_prompts[translation_key], "my own translation");
    }

    /// The canonical string must be the serde spelling for every variant, so that
    /// a provider name persisted in the model-usage lists (or passed from QML)
    /// parses back to the same variant. `xAI` is the one where the `Debug` form
    /// differs, and that mismatch used to silently break provider lookups.
    #[test]
    fn provider_name_canonical_string_round_trip() {
        for provider in ProviderName::ALL {
            let canonical = provider.as_str();
            let serialized = serde_json::to_string(&provider).unwrap();
            assert_eq!(serialized, format!("\"{}\"", canonical));

            let parsed: ProviderName = serde_json::from_str(&serialized).unwrap();
            assert_eq!(parsed, provider);

            assert_eq!(ProviderName::from_canonical_or_legacy(canonical), Some(provider));
        }

        assert_eq!(ProviderName::XAI.as_str(), "xAI");
        // Legacy Debug-form values persisted by the old `format!("{:?}")` call sites.
        assert_eq!(ProviderName::from_canonical_or_legacy("XAI"), Some(ProviderName::XAI));
        assert_eq!(ProviderName::from_canonical_or_legacy("Nonsense"), None);
    }

    /// The `POST /save_sutta_display_settings` route deserializes the client's
    /// whole settings object straight into `SuttaDisplayDefaults`, so the new
    /// `show_references` field needs no route or payload change — but a stored
    /// settings row written before the field existed must still load. The
    /// struct-level `#[serde(default)]` is what makes both true.
    #[test]
    fn sutta_display_defaults_show_references_round_trip() {
        let stored_before_the_field = r#"{"layout": "lines", "width_percent": 90}"#;
        let d: SuttaDisplayDefaults = serde_json::from_str(stored_before_the_field).unwrap();
        assert_eq!(d.width_percent, 90);
        assert!(!d.show_references, "an old settings row must default to off");

        let mut d = SuttaDisplayDefaults::default();
        d.show_references = true;
        let json = serde_json::to_string(&d).unwrap();
        assert!(json.contains("\"show_references\":true"), "{}", json);

        let back: SuttaDisplayDefaults = serde_json::from_str(&json).unwrap();
        assert_eq!(back, d);
    }

    #[test]
    fn sutta_display_defaults_romanize_thai_pali_round_trip() {
        let stored_before_the_field = r#"{"layout": "lines", "show_references": true}"#;
        let d: SuttaDisplayDefaults = serde_json::from_str(stored_before_the_field).unwrap();
        assert!(!d.romanize_thai_pali, "an old settings row must default to off");

        let mut d = SuttaDisplayDefaults::default();
        d.romanize_thai_pali = true;
        let json = serde_json::to_string(&d).unwrap();
        assert!(json.contains("\"romanize_thai_pali\":true"), "{}", json);
        let back: SuttaDisplayDefaults = serde_json::from_str(&json).unwrap();
        assert_eq!(back, d);
    }

    /// FR-A7 migration: stored settings and the old bundled JSON carry
    /// `removable`, which serde ignores; origin/stale take their defaults.
    #[test]
    fn model_entry_deserializes_legacy_removable_schema() {
        let legacy = r#"{"model_name": "gemini-flash-latest", "enabled": true, "removable": false}"#;
        let entry: ModelEntry = serde_json::from_str(legacy).unwrap();
        assert_eq!(entry.model_name, "gemini-flash-latest");
        assert!(entry.enabled);
        assert_eq!(entry.origin, ModelOrigin::Fetched);
        assert!(!entry.stale);

        let json = serde_json::to_string(&entry).unwrap();
        assert!(json.contains("\"origin\":\"fetched\""), "{}", json);
        assert!(!json.contains("removable"), "{}", json);
    }

    /// The removed `mobile_top_bar_margin` setting is carried over to
    /// `mobile_extra_top_margin` inside `Deserialize`, so every reader of stored
    /// settings gets it. See docs/android-edge-to-edge-and-safe-areas.md
    #[test]
    fn legacy_system_value_margin_becomes_zero() {
        let settings: AppSettings =
            serde_json::from_str(r#"{"mobile_top_bar_margin": "SystemValue"}"#).unwrap();
        assert_eq!(settings.mobile_extra_top_margin, 0);
    }

    #[test]
    fn legacy_custom_value_margin_is_carried_over() {
        let settings: AppSettings =
            serde_json::from_str(r#"{"mobile_top_bar_margin": {"CustomValue": 24}}"#).unwrap();
        assert_eq!(settings.mobile_extra_top_margin, 24);
    }

    #[test]
    fn new_margin_key_is_left_alone() {
        let settings: AppSettings =
            serde_json::from_str(r#"{"mobile_extra_top_margin": 8}"#).unwrap();
        assert_eq!(settings.mobile_extra_top_margin, 8);
    }

    #[test]
    fn settings_without_either_margin_key_default_to_zero() {
        let settings: AppSettings = serde_json::from_str(r#"{"sutta_font_size": 20}"#).unwrap();
        assert_eq!(settings.mobile_extra_top_margin, 0);
        assert_eq!(settings.sutta_font_size, 20);
    }

    /// The legacy key must not be written back out, or it would be re-read and
    /// re-migrated on every save.
    #[test]
    fn migrated_settings_do_not_re_serialize_the_legacy_key() {
        let settings: AppSettings =
            serde_json::from_str(r#"{"mobile_top_bar_margin": {"CustomValue": 24}}"#).unwrap();
        let json = serde_json::to_string(&settings).unwrap();
        assert!(!json.contains("mobile_top_bar_margin"), "{}", json);
        assert!(json.contains("\"mobile_extra_top_margin\":24"), "{}", json);

        let round_tripped: AppSettings = serde_json::from_str(&json).unwrap();
        assert_eq!(round_tripped.mobile_extra_top_margin, 24);
        assert_eq!(round_tripped, settings);
    }

    /// A blob written by a new build but still carrying the old key (e.g. an
    /// exported `app_settings.json` merged by hand): the new value wins.
    #[test]
    fn new_margin_key_wins_over_the_legacy_one() {
        let settings: AppSettings = serde_json::from_str(
            r#"{"mobile_extra_top_margin": 10, "mobile_top_bar_margin": {"CustomValue": 24}}"#,
        )
        .unwrap();
        assert_eq!(settings.mobile_extra_top_margin, 10);
        assert_eq!(settings.legacy_mobile_top_bar_margin, None);

        let json = serde_json::to_string(&settings).unwrap();
        assert!(!json.contains("mobile_top_bar_margin"), "{}", json);
    }

    /// `include_cst_mula_in_search_results` moved from false to true by
    /// default. Settings stored before that carry the old default.
    #[test]
    fn a_stored_cst_mula_false_without_the_marker_becomes_true() {
        let settings: AppSettings =
            serde_json::from_str(r#"{"include_cst_mula_in_search_results": false}"#).unwrap();
        assert!(settings.include_cst_mula_in_search_results);
        assert!(settings.cst_mula_in_search_default_applied);
    }

    #[test]
    fn a_stored_cst_mula_false_with_the_marker_is_kept() {
        let settings: AppSettings = serde_json::from_str(
            r#"{"include_cst_mula_in_search_results": false, "cst_mula_in_search_default_applied": true}"#,
        )
        .unwrap();
        assert!(!settings.include_cst_mula_in_search_results);
    }

    /// An `app_settings.json` exported by an older build, imported through the
    /// same `serde_json::from_str::<AppSettings>` as the database read.
    #[test]
    fn an_exported_app_settings_json_from_an_older_build_is_migrated_once() {
        let mut old = serde_json::to_value(AppSettings::default()).unwrap();
        let map = old.as_object_mut().unwrap();
        map.remove("cst_mula_in_search_default_applied");
        map.remove("pali_edition_preference");
        map.insert("include_cst_mula_in_search_results".into(), false.into());
        let exported = serde_json::to_string_pretty(&old).unwrap();

        let mut imported: AppSettings = serde_json::from_str(&exported).unwrap();
        assert!(imported.include_cst_mula_in_search_results);
        assert_eq!(imported.pali_edition_preference, PaliEditionPreference::Ms);

        // The user turns it off afterwards, and that survives a round trip.
        imported.include_cst_mula_in_search_results = false;
        let saved = serde_json::to_string(&imported).unwrap();
        let reread: AppSettings = serde_json::from_str(&saved).unwrap();
        assert!(!reread.include_cst_mula_in_search_results);
    }

    #[test]
    fn the_defaults_include_cst_mula_and_prefer_ms() {
        let settings = AppSettings::default();
        assert!(settings.include_cst_mula_in_search_results);
        assert!(settings.cst_mula_in_search_default_applied);
        assert_eq!(settings.pali_edition_preference, PaliEditionPreference::Ms);
    }

    #[test]
    fn the_pali_edition_preference_is_stored_lowercase() {
        for (preference, text) in [
            (PaliEditionPreference::Ms, "ms"),
            (PaliEditionPreference::Cst, "cst"),
            (PaliEditionPreference::Both, "both"),
        ] {
            assert_eq!(serde_json::to_string(&preference).unwrap(), format!("\"{}\"", text));
            assert_eq!(preference.as_str(), text);
            assert_eq!(PaliEditionPreference::parse(text), Some(preference));
        }
        assert_eq!(PaliEditionPreference::parse("MS"), None);
        let settings: AppSettings =
            serde_json::from_str(r#"{"pali_edition_preference": "cst"}"#).unwrap();
        assert_eq!(settings.pali_edition_preference, PaliEditionPreference::Cst);
    }
}
