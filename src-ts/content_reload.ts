// Live content-block re-render: fetches `GET /sutta_content_block` and swaps
// the children of #ssp_content, then re-runs the node-bound initialization
// (the re-init contract in
// docs/sutta-display-settings-and-multi-column-view.md). The page chrome
// (menus, find bar, settings panel, column bar) lives outside #ssp_content
// and survives the swap; document-level delegated handlers in the inlined
// suttas.js survive too.

import * as h from "./helpers";
import { footnote_bottom_bar } from "./footnote_bottom_bar";
import { normalise_footnote_markers } from "./footnote_modal";
import * as ds from "./display_settings";

export function build_content_block_url(
  uid: string,
  layout: string,
  columns: string[],
  show_references: boolean,
  repeat_pali: string = "off",
  romanize_thai_pali: boolean = false,
): string {
  const API_URL = (globalThis as any).API_URL || "http://localhost:4848";
  // Uids contain "/" — encode each, keep "|" as the separator.
  const cols = columns.map(encodeURIComponent).join("|");
  return `${API_URL}/sutta_content_block?uid=${encodeURIComponent(uid)}`
    + `&layout=${encodeURIComponent(layout)}`
    + `&columns=${cols}`
    + `&show_references=${show_references}`
    + `&repeat_pali=${encodeURIComponent(repeat_pali)}`
    + `&romanize_thai_pali=${romanize_thai_pali}`;
}

/**
 * Re-run whatever is bound to content nodes on page load, after an
 * #ssp_content innerHTML swap:
 * - link handlers (webpack bundle);
 * - the footnote markers (numbers into data-n) and the footnote bottom
 *   bar's IntersectionObserver;
 * - find-bar highlight state (the old highlight spans were replaced);
 * - the inlined suttas.js per-node bindings (variant marks), via
 *   its window.ssp_rebind_content_handlers() entry point;
 * - the display-settings CSS custom properties (per-column color vars follow
 *   the current column list).
 */
export function reinit_sutta_content(): void {
  const ssp = document.SSP;

  if (ssp && typeof ssp.attach_link_handlers === "function") {
    ssp.attach_link_handlers();
  }

  try {
    // The swapped content's footnote numbers move into data-n before the
    // bar observes it.
    const content = document.getElementById("ssp_content");
    if (content) {
      normalise_footnote_markers(content);
    }
    if (ssp && ssp.show_bottom_footnotes) {
      footnote_bottom_bar.refresh();
    }
  } catch (error) {
    h.log_error(`reinit: footnote bar refresh failed: ${error}`);
  }

  try {
    // The swapped DOM dropped any find highlights; the manager's recover
    // closure references detached nodes. hide() clears its state.
    if (ssp && ssp.find && typeof ssp.find.hide === "function") {
      ssp.find.hide();
    }
  } catch (error) {
    h.log_error(`reinit: find bar reset failed: ${error}`);
  }

  const rebind = (globalThis as any).ssp_rebind_content_handlers;
  if (typeof rebind === "function") {
    try {
      rebind();
    } catch (error) {
      h.log_error(`reinit: ssp_rebind_content_handlers failed: ${error}`);
    }
  }

  ds.refresh_columns();

  // The column bar listens for this (an event rather than an import, to
  // avoid a module cycle: column_bar.ts imports this module for the fetch).
  document.dispatchEvent(new CustomEvent("ssp-content-swapped"));
}

/**
 * Fetch the content block for the current sutta with the given render
 * parameters and swap it into #ssp_content, preserving the scroll position.
 * On a non-200 response the current content is kept and the error logged.
 * Returns true when the swap happened.
 */
export async function fetch_content_block(
  layout: string,
  columns: string[],
  show_references: boolean,
  repeat_pali: string = "off",
  romanize_thai_pali: boolean = !!(globalThis as any).SUTTA_DISPLAY?.romanize_thai_pali,
): Promise<boolean> {
  const uid = (globalThis as any).SUTTA_UID;
  const content = document.getElementById("ssp_content");
  if (!uid || !content) {
    h.log_error("fetch_content_block: no SUTTA_UID or #ssp_content on this page");
    return false;
  }

  const url = build_content_block_url(uid, layout, columns, show_references, repeat_pali, romanize_thai_pali);

  // The message stays until the new content has been painted, or the fetch
  // failed (then the current content is kept).
  if (starts_romanizing(layout, columns, romanize_thai_pali)) {
    show_progress_notice(ROMANIZING_MESSAGE);
  }

  let response: Response;
  try {
    response = await fetch(url);
  } catch (error) {
    const msg = error instanceof Error ? error.message : String(error);
    h.log_error(`fetch_content_block failed: ${msg}`);
    hide_progress_notice_after_paint();
    return false;
  }
  if (!response.ok) {
    h.log_error(`fetch_content_block: HTTP ${response.status} for ${url}`);
    hide_progress_notice_after_paint();
    return false;
  }

  let html: string;
  try {
    html = await response.text();
  } catch (error) {
    const msg = error instanceof Error ? error.message : String(error);
    h.log_error(`fetch_content_block: reading the response failed: ${msg}`);
    hide_progress_notice_after_paint();
    return false;
  }
  const scroll_y = window.scrollY;
  content.innerHTML = html;

  // Keep the injected page state in sync so later fetches (and the settings
  // panel) reproduce the current render parameters. The column list is
  // adopted from the server's X-SSP-Columns header — the authoritative
  // resolved state (Lines-mode non-segmented drop, Repeat-Pāli arrangement)
  // — before reinit runs, so the per-column color vars and the bar's
  // re-render see it. In Solo the server resolution keeps the full column
  // set (only the renderer shows one text), so adoption is safe there too.
  const sd = (globalThis as any).SUTTA_DISPLAY;
  if (sd) {
    const previous_layout = sd.layout;
    sd.layout = layout;
    sd.show_references = show_references;
    sd.repeat_pali = repeat_pali;
    sd.romanize_thai_pali = romanize_thai_pali;
    const adopted = parse_columns_header(response.headers.get("X-SSP-Columns"));
    if (adopted) {
      notice_dropped_columns(columns, adopted, sd.columns);
      sd.columns = adopted;
      if (layout === "linebyline" && previous_layout !== layout
          && sd.opened_segmented === false && adopted.length >= 2) {
        show_transient_notice(LINES_AS_BLOCKS_NOTICE);
      }
    } else {
      h.log_error("fetch_content_block: no usable X-SSP-Columns header; keeping the client column state");
    }
  }

  reinit_sutta_content();
  // Restore the page scroll position across the swap. Harmless in the
  // block-fallback (sbs-blocks) view: there the page can't scroll (body is
  // overflow: hidden and each column scrolls independently), so scroll_y is 0
  // and this is a no-op — the per-column scroll resets to the top as intended.
  window.scrollTo(0, scroll_y);
  // After the swap: the message goes once the new content has been painted.
  hide_progress_notice_after_paint();
  return true;
}

/** Decode the X-SSP-Columns header (percent-encoded JSON array of
 * `{uid, label, author, is_pali}`); null when absent or unparsable. */
export function parse_columns_header(header: string | null): ds.SuttaDisplayColumn[] | null {
  if (!header) {
    return null;
  }
  try {
    const parsed = JSON.parse(decodeURIComponent(header));
    return Array.isArray(parsed) ? parsed : null;
  } catch (_error) {
    return null;
  }
}

/** Shown on a switch to Lines when the opened text has no segments: the
 * server keeps the columns and renders them as blocks. */
export const LINES_AS_BLOCKS_NOTICE = "This text has no segmented version — shown in columns, not line by line";

/**
 * PRD FR 8: a Lines-mode request whose columns include a text that cannot be
 * aligned with the opened text (no segments, or another text family) drops
 * that column server-side. When the adopted (resolved) list is missing a
 * requested uid, show a one-line transient notice naming the dropped text
 * (label looked up in the pre-swap column state, falling back to the uid; a
 * Pāli text names its edition, since several can be offered).
 */
function notice_dropped_columns(
  requested_uids: string[],
  adopted: ds.SuttaDisplayColumn[],
  previous_columns: ds.SuttaDisplayColumn[] | undefined,
): void {
  const adopted_uids = new Set(adopted.map((col) => col.uid));
  const dropped = Array.from(new Set(requested_uids.filter((uid) => !adopted_uids.has(uid))));
  if (dropped.length === 0) {
    return;
  }
  const label_of = (uid: string): string => {
    const prev = (previous_columns || []).find((col) => col.uid === uid);
    if (prev && prev.is_pali) {
      return `Pāli (${uid.split("/")[2] || ""})`;
    }
    return prev ? prev.label : uid;
  };
  const names = dropped.map(label_of).join(", ");
  show_transient_notice(`${names} cannot be shown line by line with this text — shown only in the Columns layout`);
}

const NOTICE_TIMEOUT_MS = 6000;

// Shown while a Siam Rath Pāli text is romanized and laid out. The same text
// as `ROMANIZING_MESSAGE` in backend/src/html_content.rs: keep the two equal.
// See docs/thai-tipitaka-bundle.md §6.3.
export const ROMANIZING_MESSAGE = "Converting Thai script Pāli to Roman script...";

/**
 * Show the progress message box (`#sspProgressNotice`), which stays until
 * `hide_progress_notice_after_paint()`. A romanized page is rendered with it
 * already shown.
 */
export function show_progress_notice(message: string): void {
  let notice = document.getElementById("sspProgressNotice");
  if (!notice) {
    notice = document.createElement("div");
    notice.id = "sspProgressNotice";
    notice.className = "ssp-progress-notice";
    notice.setAttribute("role", "status");
    document.body.appendChild(notice);
  }
  notice.textContent = message;
  notice.classList.add("show");
}

/**
 * Hide the progress message box once the page has been laid out and painted:
 * the callback of the second animation frame runs after the frame that
 * painted the current DOM. Laying out a long Siam Rath text is most of the
 * wait, so hiding it any earlier would leave the reader with a blank page.
 */
export function hide_progress_notice_after_paint(): void {
  requestAnimationFrame(() => {
    requestAnimationFrame(() => {
      const notice = document.getElementById("sspProgressNotice");
      if (notice) {
        notice.classList.remove("show");
      }
    });
  });
}

/** On page load: hide a server-rendered progress message after the first full paint. */
export function init_progress_notice(): void {
  if (!document.getElementById("sspProgressNotice")) {
    return;
  }
  if (document.readyState === "complete") {
    hide_progress_notice_after_paint();
  } else {
    window.addEventListener("load", () => hide_progress_notice_after_paint(), { once: true });
  }
}

/** The uids a render with this layout and column list shows. */
function shown_uids(layout: string, columns: string[]): string[] {
  const opened = (globalThis as any).SUTTA_UID;
  return layout === "solo" || columns.length === 0
    ? [typeof opened === "string" ? opened : ""]
    : columns;
}

/**
 * Whether a re-render with these parameters romanizes a Siam Rath Pāli text
 * that is not on screen romanized now, so that the wait deserves the message:
 * Romanize turned on, or, with it on, a Siam Rath column added or brought in
 * by a layout change.
 */
export function starts_romanizing(layout: string, columns: string[], romanize_thai_pali: boolean): boolean {
  if (!romanize_thai_pali) {
    return false;
  }
  const sd = (globalThis as any).SUTTA_DISPLAY || {};
  const current_columns: string[] = Array.isArray(sd.columns) ? sd.columns.map((c: any) => c.uid) : [];
  const romanized_now = sd.romanize_thai_pali
    ? shown_uids(sd.layout || "", current_columns).filter((uid) => uid.endsWith("/pli/siam"))
    : [];
  return shown_uids(layout, columns)
    .some((uid) => uid.endsWith("/pli/siam") && !romanized_now.includes(uid));
}

/** Show (or replace) the one-line transient notice above the bottom chrome. */
export function show_transient_notice(message: string): void {
  let notice = document.getElementById("sspDropNotice");
  if (!notice) {
    notice = document.createElement("div");
    notice.id = "sspDropNotice";
    notice.className = "ssp-drop-notice";
    document.body.appendChild(notice);
  }
  notice.textContent = message;
  notice.classList.add("show");
  const el = notice;
  const prev_timer = (el as any)._ssp_notice_timer;
  if (prev_timer) {
    clearTimeout(prev_timer);
  }
  (el as any)._ssp_notice_timer = setTimeout(() => {
    el.classList.remove("show");
  }, NOTICE_TIMEOUT_MS);
}

/**
 * Re-render the content block with the current page state, changing only the
 * render parameters (layout, Repeat Pāli, Show references). Used by the
 * display-settings panel's Layout / Repeat Pāli / Show references controls.
 * The current column list may carry a previous arrangement's repeated Pāli
 * entries — the server collapses them back to one anchor before applying the
 * requested arrangement.
 *
 * `show_references` and `romanize_thai_pali` are parameters, not read back
 * from `SUTTA_DISPLAY`: a toggle would otherwise re-send the value the page
 * was rendered with and the user's choice would never take effect.
 */
export function refetch_with_params(
  layout: string,
  repeat_pali: string = "off",
  show_references?: boolean,
  romanize_thai_pali?: boolean,
): Promise<boolean> {
  const sd = (globalThis as any).SUTTA_DISPLAY || {};
  const columns: string[] = Array.isArray(sd.columns)
    ? sd.columns.map((c: any) => c.uid)
    : [];
  const effective_references = typeof show_references === "boolean"
    ? show_references
    : !!sd.show_references;
  const effective_romanize = typeof romanize_thai_pali === "boolean"
    ? romanize_thai_pali
    : !!sd.romanize_thai_pali;
  return fetch_content_block(layout, columns, effective_references, repeat_pali, effective_romanize);
}
