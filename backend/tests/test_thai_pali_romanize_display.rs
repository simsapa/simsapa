// The reader's *Romanize* option: a Siam Rath Pāli record (`/pli/siam`) is
// romanized at render time, in every layout, and nothing else is. See
// docs/thai-tipitaka-bundle.md §6.3.

use serial_test::serial;
use simsapa_backend::app_settings::{RepeatPali, SuttaLayout};
use simsapa_backend::get_app_data;
use simsapa_backend::sutta_display::SuttaDisplayOptions;
use simsapa_backend::thai_pali::has_thai_script;

mod helpers;
use helpers as h;

const SIAM: &str = "mn2/pli/siam";
const ROYAL: &str = "mn2/th/royal";

fn options(layout: SuttaLayout, columns: &[&str], romanize_thai_pali: bool) -> SuttaDisplayOptions {
    SuttaDisplayOptions {
        layout,
        columns: columns.iter().map(|c| c.to_string()).collect(),
        repeat_pali: RepeatPali::Off,
        show_references: false,
        romanize_thai_pali,
    }
}

fn render(opened: &str, options: &SuttaDisplayOptions) -> String {
    let app_data = get_app_data();
    let sutta = app_data.dbm.appdata.get_sutta(opened).expect("fixture record");
    app_data.render_sutta_content_block(&sutta, options).expect("render")
}

/// The text of the `div.thai-pali-romanized` wrapper, up to the next block
/// column (or the end).
fn romanized_part(html: &str) -> &str {
    let start = html.find("thai-pali-romanized").expect("a romanized wrapper");
    let rest = &html[start..];
    match rest.find("class='sbs-col") {
        Some(end) => &rest[..end],
        None => rest,
    }
}

#[test]
#[serial]
fn a_siam_rath_page_read_alone_is_romanized() {
    h::app_data_setup();

    let html = render(SIAM, &options(SuttaLayout::Solo, &[SIAM], true));
    let part = romanized_part(&html);
    assert!(!has_thai_script(part), "Thai script left in the romanized text");
    assert!(part.contains("sabbāsavasaṁvarasuttaṁ"), "the title is romanized");
    assert!(part.contains("evamme sutaṁ"), "the text is romanized");
    assert!(part.contains("[10]"), "the paragraph number has Arabic digits");
    assert!(part.contains("id='siam-10'"), "the markup is unchanged");

    let html = render(SIAM, &options(SuttaLayout::Solo, &[SIAM], false));
    assert!(!html.contains("thai-pali-romanized"));
    assert!(html.contains("สพฺพาสวสํวรสุตฺตํ"), "off: the Thai script is shown");
}

#[test]
#[serial]
fn only_the_siam_rath_column_is_romanized() {
    h::app_data_setup();

    let html = render(SIAM, &options(SuttaLayout::SideBySide, &[SIAM, ROYAL], true));
    assert!(!has_thai_script(romanized_part(&html)));
    // The Thai translation keeps its script.
    assert_eq!(html.matches("thai-pali-romanized").count(), 1);
    assert!(has_thai_script(&html));

    // Opened from the Thai translation, the Siam Rath column is romanized too.
    let html = render(ROYAL, &options(SuttaLayout::LineByLine, &[SIAM, ROYAL], true));
    assert_eq!(html.matches("thai-pali-romanized").count(), 1);
    assert!(!has_thai_script(romanized_part(&html)));
}

#[test]
#[serial]
fn a_roman_pali_text_is_unchanged() {
    h::app_data_setup();

    let on = render("mn2/pli/ms", &options(SuttaLayout::Solo, &["mn2/pli/ms"], true));
    let off = render("mn2/pli/ms", &options(SuttaLayout::Solo, &["mn2/pli/ms"], false));
    assert_eq!(on, off);
}

/// The full page of a romanized Siam Rath text starts with the romanizing
/// message, shown, so that it is visible from the first paint; the page's
/// script hides it after the text has been painted.
#[test]
#[serial]
fn a_romanized_page_is_rendered_with_the_romanizing_message() {
    h::app_data_setup();
    let app_data = get_app_data();
    let page = |opened: &str, options: &SuttaDisplayOptions| {
        let sutta = app_data.dbm.appdata.get_sutta(opened).expect("fixture record");
        app_data.render_sutta_content(&sutta, None, None, options).expect("render")
    };
    let notice = "id='sspProgressNotice' class='ssp-progress-notice show'";

    let html = page(SIAM, &options(SuttaLayout::Solo, &[SIAM], true));
    assert!(html.contains(notice));
    assert!(html.contains("Converting Thai script Pāli to Roman script..."));
    let notice_at = html.find(notice).unwrap();
    // The stylesheet is inlined in the page: match the element, not the class name.
    assert!(notice_at < html.find("<div class='thai-pali-romanized'>").unwrap(), "the message comes before the text");

    // Opened from the Thai translation, with the Siam Rath column beside it.
    let html = page(ROYAL, &options(SuttaLayout::SideBySide, &[SIAM, ROYAL], true));
    assert!(html.contains(notice));

    // Not romanized: no message.
    assert!(!page(SIAM, &options(SuttaLayout::Solo, &[SIAM], false)).contains(notice));
    // Solo shows only the Thai translation: nothing is romanized.
    assert!(!page(ROYAL, &options(SuttaLayout::Solo, &[SIAM, ROYAL], true)).contains(notice));
    assert!(!page("mn2/pli/ms", &options(SuttaLayout::Solo, &["mn2/pli/ms"], true)).contains(notice));
}

/// The placeholder page's message box must not be the one the page script
/// hides after the first paint (`#sspProgressNotice`): every page loads the
/// script bundle, so it would vanish before the real page arrives.
#[test]
#[serial]
fn the_placeholder_page_keeps_its_message() {
    h::app_data_setup();
    let html = simsapa_backend::html_content::romanizing_html_page(None);
    assert!(html.contains("id='sspProgressPlaceholder'"));
    assert!(!html.contains("id='sspProgressNotice'"));
    assert!(html.contains("Converting Thai script Pāli to Roman script..."));
}

/// A search result's Thai-script find query, on a Siam Rath page shown
/// romanized, is romanized too; elsewhere it is unchanged.
#[test]
#[serial]
fn the_find_query_follows_a_romanized_siam_rath_page() {
    h::app_data_setup();
    let app_data = get_app_data();
    let saved = app_data.app_settings_cache.read().unwrap().sutta_display.romanize_thai_pali;

    app_data.app_settings_cache.write().unwrap().sutta_display.romanize_thai_pali = true;
    let on_siam = app_data.find_query_for_sutta_page(SIAM, "ปุถุชฺชโน");
    let on_royal = app_data.find_query_for_sutta_page(ROYAL, "ปุถุชน");
    let roman = app_data.find_query_for_sutta_page(SIAM, "puthujjano");

    app_data.app_settings_cache.write().unwrap().sutta_display.romanize_thai_pali = false;
    let off = app_data.find_query_for_sutta_page(SIAM, "ปุถุชฺชโน");

    // Restore the cache only (nothing was persisted).
    app_data.app_settings_cache.write().unwrap().sutta_display.romanize_thai_pali = saved;

    assert_eq!(on_siam, "puthujjano");
    assert_eq!(on_royal, "ปุถุชน", "a Thai translation's query stays Thai");
    assert_eq!(roman, "puthujjano");
    assert_eq!(off, "ปุถุชฺชโน");
}
