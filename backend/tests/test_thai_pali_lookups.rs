// DPD lookups from Pāli in Thai script (the Siam Rath edition): a selection
// from a `/pli/siam` record is romanized, a Thai translation's is not, and the
// Dictionary search romanizes a Thai-script query for its DPD stream only.
// See docs/thai-tipitaka-bundle.md §6.

use serial_test::serial;
use simsapa_backend::get_app_data;
use simsapa_backend::lookup_cancel::LookupCancel;
use simsapa_backend::query_task::SearchQueryTask;
use simsapa_backend::thai_pali::has_thai_script;
use simsapa_backend::thai_pali_lookup::selection_text_for_lookup;
use simsapa_backend::types::{SearchArea, SearchMode, SearchParams};

mod helpers;
use helpers as h;

const THAI_PUTHUJJANO: &str = "ปุถุชฺชโน";

fn dict_params(mode: SearchMode) -> SearchParams {
    SearchParams {
        mode,
        page_len: Some(20),
        lang: None,
        lang_include: true,
        source: None,
        source_include: true,
        enable_regex: false,
        fuzzy_distance: 0,
        include_cst_mula: true,
        include_cst_commentary: true,
        nikaya_prefix: None,
        uid_prefix: None,
        uid_suffix: None,
        include_ms_mula: true,
        include_siam_mula: true,
        pali_edition: Default::default(),
        include_comm_bold_definitions: false,
        dict_source_uids: None,
        show_all_snippets: false,
        snippet_exclude: None,
        deconstruction_selected_index: None,
        deconstruction_locked: false,
    }
}

fn has_puthujjana(titles: &[String]) -> bool {
    titles.iter().any(|title| title.starts_with("puthujjana"))
}

/// The word as a tap on a Siam Rath page sends it reaches WordSummary
/// romanized, and its grouped DPD lookup finds `puthujjana`.
#[test]
#[serial]
fn a_siam_rath_selection_is_looked_up_in_the_dpd() {
    h::app_data_setup();
    let app_data = get_app_data();

    let query = selection_text_for_lookup(THAI_PUTHUJJANO, Some("mn1/pli/siam"));
    assert_eq!(query, "puthujjano");
    assert_eq!(selection_text_for_lookup("ปจฺจสฺโสสุํ", Some("mn1/pli/siam")), "paccassosuṁ");

    let grouped = app_data
        .dbm
        .dpd
        .dpd_lookup_grouped_cancellable(&query, false, true, false, None, None, &LookupCancel::none())
        .expect("grouped DPD lookup");
    let titles: Vec<String> = grouped.results.iter().map(|r| r.title.clone()).collect();
    assert!(has_puthujjana(&titles), "no puthujjana in {:?}", titles);
}

/// A selection in a Thai translation is passed on as selected.
#[test]
fn a_thai_translation_selection_is_not_romanized() {
    assert_eq!(selection_text_for_lookup(THAI_PUTHUJJANO, Some("mn1/th/royal")), THAI_PUTHUJJANO);
    assert_eq!(selection_text_for_lookup("ปุถุชน", Some("mn1/th/mcu")), "ปุถุชน");
}

/// On the Dictionary search page the DPD stream takes the romanized query and
/// finds `puthujjana`, while the other streams keep the Thai text as typed.
#[test]
#[serial]
fn the_dictionary_dpd_stream_romanizes_a_thai_query() {
    h::app_data_setup();
    let app_data = get_app_data();

    let mut task = SearchQueryTask::new(
        &app_data.dbm,
        THAI_PUTHUJJANO.to_string(),
        dict_params(SearchMode::DpdLookup),
        SearchArea::Dictionary,
    );
    assert!(!has_thai_script(&task.dpd_query_text), "{}", task.dpd_query_text);
    assert!(has_thai_script(&task.query_text), "{}", task.query_text);

    let results = task.results_page(0).expect("DPD Lookup");
    let titles: Vec<String> = results.iter().map(|r| r.title.clone()).collect();
    assert!(has_puthujjana(&titles), "no puthujjana in {:?}", titles);

    // Contains Match searches the dictionaries with the query as typed.
    let contains = SearchQueryTask::new(
        &app_data.dbm,
        THAI_PUTHUJJANO.to_string(),
        dict_params(SearchMode::ContainsMatch),
        SearchArea::Dictionary,
    );
    assert!(has_thai_script(&contains.query_text), "{}", contains.query_text);
}
