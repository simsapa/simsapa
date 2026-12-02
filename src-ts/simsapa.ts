import * as h from "./helpers";
import { findManager } from "./find";
import "./confirm_modal";
import { normalise_footnote_markers } from "./footnote_modal";
import { invalid_link_modal } from "./invalid_link_modal";
import { footnote_bottom_bar } from "./footnote_bottom_bar";
import * as display_settings from "./display_settings";
import * as content_reload from "./content_reload";
import * as column_bar from "./column_bar";
import * as sbs_blocks from "./sbs_blocks";
import * as viewport_nudge from "./viewport_nudge";
import * as anchor_jump from "./anchor_jump";
import * as pali_word from "./pali_word";

/**
 * Attach link handlers to all links within a specific element
 * This allows us to handle sutta links, external links, etc. consistently
 */
export function attach_link_handlers_to_element(element: HTMLElement): void {
    const links = element.querySelectorAll('a');
    links.forEach(link => {
        // Check if this link is a sutta link and add the class
        const suttaResult = h.extract_sutta_uid_from_link(link as HTMLAnchorElement);
        if (suttaResult) {
            link.classList.add('sutta-link');
        }
        link.addEventListener('click', h.handle_link_click);
    });
}

function attach_link_handlers(): void {
    // h.log_info('[simsapa] Attaching link handlers');

    // Check if this is a sutta page (has ssp_content div)
    const sspContent = document.getElementById('ssp_content');

    if (sspContent) {
        // Sutta page - only add handlers to links within ssp_content
        attach_link_handlers_to_element(sspContent);
    } else {
        // Not a sutta page - add handlers to all links
        const bodyElement = document.body;
        if (bodyElement) {
            attach_link_handlers_to_element(bodyElement);
        }
    }
}

// Scroll management functions
const scrollManager = {
    // Animation state
    _animationId: null as number | null,

    // Easing function for smooth animation (ease-out cubic)
    _easeOutCubic: function(t: number): number {
        return 1 - Math.pow(1 - t, 3);
    },

    // Core smooth scroll animation function
    _smoothScrollBy: function(distance: number, duration: number = 200): void {
        // Cancel any ongoing animation
        if (this._animationId !== null) {
            cancelAnimationFrame(this._animationId);
        }

        const startY = window.scrollY;
        const startTime = performance.now();

        const animateScroll = (currentTime: number) => {
            const elapsed = currentTime - startTime;
            const progress = Math.min(elapsed / duration, 1);
            const easedProgress = this._easeOutCubic(progress);

            window.scrollTo(0, startY + distance * easedProgress);

            if (progress < 1) {
                this._animationId = requestAnimationFrame(animateScroll);
            } else {
                this._animationId = null;
            }
        };

        this._animationId = requestAnimationFrame(animateScroll);
    },

    _smoothScrollTo: function(targetY: number, duration: number = 300): void {
        const distance = targetY - window.scrollY;
        this._smoothScrollBy(distance, duration);
    },

    // Scroll by a small amount (for j/k/Up/Down keys)
    scrollSmallUp: function(): void {
        this._smoothScrollBy(-80, 150);
    },
    scrollSmallDown: function(): void {
        this._smoothScrollBy(80, 150);
    },
    // Scroll by half a page (for Ctrl+U/Ctrl+D)
    scrollHalfPageUp: function(): void {
        const halfPage = window.innerHeight / 2;
        this._smoothScrollBy(-halfPage, 250);
    },
    scrollHalfPageDown: function(): void {
        const halfPage = window.innerHeight / 2;
        this._smoothScrollBy(halfPage, 250);
    },
    // Scroll by a full page (for Space/Shift+Space/Page Up/Page Down)
    scrollPageUp: function(): void {
        const page = window.innerHeight - 50; // Leave some overlap
        this._smoothScrollBy(-page, 300);
    },
    scrollPageDown: function(): void {
        const page = window.innerHeight - 50; // Leave some overlap
        this._smoothScrollBy(page, 300);
    },
    // Scroll to beginning/end (for Home/End)
    scrollToTop: function(): void {
        this._smoothScrollTo(0, 400);
    },
    scrollToBottom: function(): void {
        const maxScroll = document.documentElement.scrollHeight - window.innerHeight;
        this._smoothScrollTo(maxScroll, 400);
    },
};

document.SSP = {
    show_transient_message: h.show_transient_message,
    find: findManager,
    attach_link_handlers: attach_link_handlers,
    show_bottom_footnotes: true, // Default to true, will be updated from QML
    scroll: scrollManager,
    // Plain-text message dialog in the page, used by suttas.js.
    show_message: (title: string, message: string): void => invalid_link_modal.show_message(title, message),
};

/**
 * Refresh the footnote bottom bar based on current settings
 * Called from QML when the show_bottom_footnotes setting changes
 */
function footnote_bottom_bar_refresh(): void {
    if (!document.SSP.show_bottom_footnotes) {
        // Setting is disabled, destroy the footnote bar
        footnote_bottom_bar.destroy();
    } else {
        // Setting is enabled, refresh the footnote bar
        footnote_bottom_bar.refresh();
    }
}

// Expose to window for QML access
(window as any).footnote_bottom_bar_refresh = footnote_bottom_bar_refresh;

// The word lookup in assets/js/suttas.js and dictionary.js (tap, double-click)
// takes its word boundaries from here, so a quoted iti sandhi such as
// `lābhanānattan”ti` is looked up whole. Those scripts run before this bundle
// loads, but only call these from event handlers.
(window as any).ssp_word_at_offset = pali_word.word_at_offset;
(window as any).ssp_expand_selection_to_word = pali_word.expand_selection_to_word;
// The record a selection or a tapped word is in, sent with lookups so the
// backend romanizes a Siam Rath (`/pli/siam`) selection.
(window as any).ssp_source_uid_of_node = pali_word.source_uid_of_node;
(window as any).ssp_selection_source_uid = pali_word.selection_source_uid;
// The "Export page as..." menu action in suttas.js sends the page's display
// state as it is on screen.
(window as any).ssp_export_page_payload = display_settings.export_page_payload;

document.addEventListener('DOMContentLoaded', () => {
    // h.log_info('[simsapa] DOMContentLoaded event fired');
    attach_link_handlers();

    // Install window.word_summary_closed(): QML calls it when the WordSummary
    // panel closes and the mobile WebView grows back to full height, which is
    // when the bottom-anchored fixed chrome can be left pinned to the old,
    // shorter viewport. Registered on every page — the bars it repairs are only
    // present on sutta pages, where it is a no-op if nothing is wrong.
    viewport_nudge.init_viewport_nudge();

    // Install window.ssp_jump_to_segment(): the QML webview wrappers call it
    // after the page loads to scroll to a cited paragraph. Registered on every
    // page; it simply misses on one with no matching segment id.
    anchor_jump.init_anchor_jump();

    // Footnote numbers move into data-n before the bar observes the links
    // (the bar and the pop-up read the number from there).
    normalise_footnote_markers(document);

    // Initialize footnote bottom bar for sutta pages if enabled
    const sspContent = document.getElementById('ssp_content');
    if (sspContent && document.SSP.show_bottom_footnotes) {
        footnote_bottom_bar.init();
    }

    // A romanized Siam Rath page is rendered with the romanizing message
    // shown; it goes once the whole page has been laid out and painted.
    content_reload.init_progress_notice();

    // Display-settings cogwheel panel: only present on sutta pages
    // (init is a no-op when the chrome is absent). Layout / Repeat Pāli /
    // Show references / Romanize changes re-render the content block through
    // the localhost API.
    if (document.getElementById('displaySettingsButton')) {
        display_settings.set_rerender_handler((layout, repeat_pali, show_references, romanize_thai_pali) => {
            content_reload.refetch_with_params(layout, repeat_pali, show_references, romanize_thai_pali);
        });
        display_settings.init_display_settings();
    }

    // The hamburger menu's "Export page as...": enabled only on a page that
    // shows a sutta-table text. Runs on every page, chrome or not, so the
    // item is disabled on dictionary, book and Timeline pages.
    display_settings.sync_export_menu_item();

    // Bottom column bar: only present on sutta pages (init is a no-op when
    // the chrome is absent). Column changes re-render the content block.
    if (document.getElementById('columnBar')) {
        column_bar.init_column_bar();
    }

    // Block-fallback multi-column view: size the fixed-height scroll panes to
    // fill the viewport. Runs after init_column_bar() so the initial
    // #columnBar.show state (which the pane height reserves space for) is set
    // before the first measurement.
    if (document.getElementById('ssp_content')) {
        sbs_blocks.init_sbs_blocks();
    }
});
