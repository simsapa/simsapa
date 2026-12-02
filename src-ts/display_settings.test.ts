/**
 * Tests for the display-settings panel scope semantics and CSS-var
 * application (src-ts/display_settings.ts).
 */

import * as ds from "./display_settings";

function save_settings_calls(fetch_mock: jest.Mock): any[][] {
  return fetch_mock.mock.calls.filter((call) =>
    String(call[0]).includes("save_sutta_display_settings"));
}

describe("display_settings scope semantics", () => {
  let fetch_mock: jest.Mock;

  beforeEach(() => {
    jest.useFakeTimers();
    ds.reset_module_state_for_tests();
    fetch_mock = jest.fn().mockResolvedValue({ ok: true, text: async () => "" });
    (globalThis as any).fetch = fetch_mock;
    (globalThis as any).API_URL = "http://localhost:4848";
    (globalThis as any).SUTTA_DISPLAY = {
      layout: "linebyline",
      columns: [
        { uid: "mn1/en/sujato", label: "sujato", author: "sujato", is_pali: false },
        { uid: "mn1/pli/ms", label: "Pāli", author: "pali", is_pali: true },
      ],
      show_references: false,
      defaults: null,
    };
    document.documentElement.removeAttribute("style");
  });

  afterEach(() => {
    jest.useRealTimers();
  });

  test("default scope is save_default and changes POST the settings (debounced)", () => {
    expect(ds.get_scope()).toBe("save_default");
    ds.on_setting_changed();
    // The POST is debounced — nothing is sent immediately.
    expect(save_settings_calls(fetch_mock).length).toBe(0);
    jest.advanceTimersByTime(300);
    expect(save_settings_calls(fetch_mock).length).toBe(1);
    const body = JSON.parse(save_settings_calls(fetch_mock)[0][1].body);
    expect(body.pali_font.size_percent).toBe(80);
    expect(body.translation_font.family_kind).toBe("serif");
  });

  test("a burst of changes coalesces to one POST", () => {
    for (let i = 0; i < 25; i++) {
      ds.get_settings().translation_font.size_percent = 100 + i;
      ds.on_setting_changed();
      jest.advanceTimersByTime(50); // input ticks arrive faster than the debounce
    }
    expect(save_settings_calls(fetch_mock).length).toBe(0);
    jest.advanceTimersByTime(300);
    const calls = save_settings_calls(fetch_mock);
    expect(calls.length).toBe(1);
    // The final state is what gets persisted.
    const body = JSON.parse(calls[0][1].body);
    expect(body.translation_font.size_percent).toBe(124);
  });

  test("changes in local scope do not POST", () => {
    ds.on_scope_changed("this_view");
    ds.on_setting_changed();
    ds.on_setting_changed();
    jest.advanceTimersByTime(1000);
    expect(save_settings_calls(fetch_mock).length).toBe(0);
  });

  test("switching local -> default immediately POSTs the current state", () => {
    ds.on_scope_changed("this_view");
    ds.get_settings().translation_font.size_percent = 120;
    ds.on_setting_changed();
    jest.advanceTimersByTime(1000);
    expect(save_settings_calls(fetch_mock).length).toBe(0);

    ds.on_scope_changed("save_default");
    // No timer advance: the scope-switch POST is immediate (FR 19).
    const calls = save_settings_calls(fetch_mock);
    expect(calls.length).toBe(1);
    const body = JSON.parse(calls[0][1].body);
    expect(body.translation_font.size_percent).toBe(120);
  });

  test("a scope switch mid-burst POSTs immediately and cancels the pending timer", () => {
    ds.on_setting_changed(); // default scope: schedules a debounced POST
    ds.on_scope_changed("this_view");
    // The pending change was made under the default scope — flushed now.
    expect(save_settings_calls(fetch_mock).length).toBe(1);
    jest.advanceTimersByTime(1000);
    // The cancelled timer must not fire a second POST.
    expect(save_settings_calls(fetch_mock).length).toBe(1);
  });

  test("switching default -> local with nothing pending does not POST", () => {
    ds.on_scope_changed("this_view");
    jest.advanceTimersByTime(1000);
    expect(save_settings_calls(fetch_mock).length).toBe(0);
  });

  test("flush_pending_post posts a pending change once, with keepalive", () => {
    ds.on_setting_changed();
    expect(save_settings_calls(fetch_mock).length).toBe(0);
    ds.flush_pending_post(true);
    const calls = save_settings_calls(fetch_mock);
    expect(calls.length).toBe(1);
    expect(calls[0][1].keepalive).toBe(true);
    jest.advanceTimersByTime(1000);
    expect(save_settings_calls(fetch_mock).length).toBe(1);
    // No-op when nothing is pending.
    ds.flush_pending_post(true);
    expect(save_settings_calls(fetch_mock).length).toBe(1);
  });

  test("set_layout triggers the re-render handler and POSTs in default scope", () => {
    const handler = jest.fn();
    ds.set_rerender_handler(handler);
    ds.set_layout("sidebyside");
    expect(handler).toHaveBeenCalledWith("sidebyside", "off", false, false);
    jest.advanceTimersByTime(300);
    expect(save_settings_calls(fetch_mock).length).toBe(1);
    expect(ds.get_settings().layout).toBe("sidebyside");
  });

  test("set_layout in local scope re-renders but does not POST", () => {
    const handler = jest.fn();
    ds.set_rerender_handler(handler);
    ds.on_scope_changed("this_view");
    ds.set_layout("sidebyside");
    expect(handler).toHaveBeenCalledWith("sidebyside", "off", false, false);
    jest.advanceTimersByTime(1000);
    expect(save_settings_calls(fetch_mock).length).toBe(0);
  });

  test("set_layout with the unchanged layout is a no-op", () => {
    const handler = jest.fn();
    ds.set_rerender_handler(handler);
    ds.set_layout("linebyline");
    expect(handler).not.toHaveBeenCalled();
    expect(save_settings_calls(fetch_mock).length).toBe(0);
  });

  test("set_repeat_pali re-renders with the current layout and POSTs", () => {
    const handler = jest.fn();
    ds.set_rerender_handler(handler);
    ds.set_repeat_pali("atend");
    expect(handler).toHaveBeenCalledWith("linebyline", "atend", false, false);
    jest.advanceTimersByTime(300);
    expect(save_settings_calls(fetch_mock).length).toBe(1);
    expect(ds.get_settings().repeat_pali).toBe("atend");

    // Unchanged value is a no-op.
    handler.mockClear();
    ds.set_repeat_pali("atend");
    expect(handler).not.toHaveBeenCalled();
  });

  test("reset_all restores built-in defaults and POSTs immediately in default scope", () => {
    ds.get_settings().pali_font.size_percent = 150;
    ds.on_setting_changed(); // pending debounced POST
    ds.reset_all();
    expect(ds.get_settings().pali_font.size_percent).toBe(80);
    // Immediate POST; the pending timer is cancelled, not fired later.
    expect(save_settings_calls(fetch_mock).length).toBe(1);
    jest.advanceTimersByTime(1000);
    expect(save_settings_calls(fetch_mock).length).toBe(1);
  });

  test("set_show_references re-renders with the current layout and POSTs", () => {
    const handler = jest.fn();
    ds.set_rerender_handler(handler);
    ds.set_show_references(true);
    expect(handler).toHaveBeenCalledWith("linebyline", "off", true, false);
    jest.advanceTimersByTime(300);
    const body = JSON.parse(save_settings_calls(fetch_mock)[0][1].body);
    expect(body.show_references).toBe(true);
    expect(ds.get_settings().show_references).toBe(true);

    // Unchanged value is a no-op.
    handler.mockClear();
    ds.set_show_references(true);
    expect(handler).not.toHaveBeenCalled();
  });

  test("set_show_references in local scope re-renders but does not POST", () => {
    const handler = jest.fn();
    ds.set_rerender_handler(handler);
    ds.on_scope_changed("this_view");
    ds.set_show_references(true);
    expect(handler).toHaveBeenCalledWith("linebyline", "off", true, false);
    jest.advanceTimersByTime(1000);
    expect(save_settings_calls(fetch_mock).length).toBe(0);
  });

  test("reset_all re-renders when only show_references changed", () => {
    const handler = jest.fn();
    ds.set_rerender_handler(handler);
    ds.set_show_references(true);
    handler.mockClear();
    ds.reset_all();
    expect(ds.get_settings().show_references).toBe(false);
    expect(handler).toHaveBeenCalledWith("linebyline", "off", false, false);
  });
});

describe("show_references initial state", () => {
  let fetch_mock: jest.Mock;

  function build_panel_dom(): void {
    document.body.innerHTML = `
      <button id="displaySettingsButton"></button>
      <div id="displaySettingsPanel">
        <div class="ds-segmented" data-setting="show-references">
          <button type="button" class="ds-seg-btn" data-value="off">Off</button>
          <button type="button" class="ds-seg-btn" data-value="on">On</button>
        </div>
      </div>`;
  }

  function active_reference_value(): string | undefined {
    const active = document.querySelector<HTMLButtonElement>(
      ".ds-segmented[data-setting='show-references'] .ds-seg-btn.active");
    return active?.dataset.value;
  }

  beforeEach(() => {
    jest.useFakeTimers();
    ds.reset_module_state_for_tests();
    fetch_mock = jest.fn().mockResolvedValue({ ok: true, text: async () => "" });
    (globalThis as any).fetch = fetch_mock;
    (globalThis as any).API_URL = "http://localhost:4848";
    build_panel_dom();
  });

  afterEach(() => {
    jest.useRealTimers();
    document.body.innerHTML = "";
  });

  test("the control seeds from the effective value, not the stored default, and does not POST", () => {
    // The anchor-navigated page: references forced on for this render while
    // the persisted default stays off.
    (globalThis as any).SUTTA_DISPLAY = {
      layout: "linebyline",
      columns: [],
      show_references: true,
      defaults: { layout: "linebyline", show_references: false },
    };
    ds.init_display_settings();
    expect(ds.get_settings().show_references).toBe(true);
    expect(active_reference_value()).toBe("on");
    // Seeding is not a user interaction: nothing is persisted.
    jest.advanceTimersByTime(1000);
    expect(save_settings_calls(fetch_mock).length).toBe(0);
  });

  test("the forced value is not persisted by an unrelated setting change", () => {
    // The trap requirement 46 is about: the panel posts its whole settings
    // object, so a seeded anchor-forced `true` would otherwise be written to
    // the stored default the first time the reader touches Width or a font.
    (globalThis as any).SUTTA_DISPLAY = {
      layout: "linebyline",
      columns: [],
      show_references: true,
      defaults: { layout: "linebyline", show_references: false },
    };
    ds.init_display_settings();

    ds.get_settings().width_percent = 125;
    ds.on_setting_changed();
    jest.advanceTimersByTime(300);

    const body = JSON.parse(save_settings_calls(fetch_mock)[0][1].body);
    expect(body.width_percent).toBe(125);
    expect(body.show_references).toBe(false);
    // The page itself still renders with them on.
    expect(ds.get_settings().show_references).toBe(true);
  });

  test("once the reader operates the control, that choice is what persists", () => {
    (globalThis as any).SUTTA_DISPLAY = {
      layout: "linebyline",
      columns: [],
      show_references: true,
      defaults: { layout: "linebyline", show_references: false },
    };
    ds.init_display_settings();

    ds.set_show_references(false);
    jest.advanceTimersByTime(300);
    let body = JSON.parse(save_settings_calls(fetch_mock)[0][1].body);
    expect(body.show_references).toBe(false);

    ds.set_show_references(true);
    jest.advanceTimersByTime(300);
    body = JSON.parse(save_settings_calls(fetch_mock)[1][1].body);
    expect(body.show_references).toBe(true);
  });

  test("an explicit stored false is honoured, not treated as absent", () => {
    (globalThis as any).SUTTA_DISPLAY = {
      layout: "linebyline",
      columns: [],
      show_references: false,
      defaults: { layout: "linebyline", show_references: false },
    };
    ds.init_display_settings();
    expect(ds.get_settings().show_references).toBe(false);
    expect(active_reference_value()).toBe("off");
  });

  test("a stored true default with no anchor keeps the control on", () => {
    (globalThis as any).SUTTA_DISPLAY = {
      layout: "linebyline",
      columns: [],
      show_references: true,
      defaults: { layout: "linebyline", show_references: true },
    };
    ds.init_display_settings();
    expect(ds.get_settings().show_references).toBe(true);
    expect(active_reference_value()).toBe("on");
  });
});

describe("Romanize Thai-script Pāli", () => {
  let fetch_mock: jest.Mock;

  function build_dom(): void {
    document.body.innerHTML = `
      <div class="menu-item disabled" data-action="romanize-thai-pali">Romanize Thai-script Pāli</div>
      <button id="displaySettingsButton"></button>
      <div id="displaySettingsPanel">
        <div class="ds-segmented" data-setting="romanize-thai-pali">
          <button type="button" class="ds-seg-btn" data-value="off">Off</button>
          <button type="button" class="ds-seg-btn" data-value="on">On</button>
        </div>
      </div>`;
  }

  function menu_item(): HTMLElement {
    return document.querySelector<HTMLElement>(".menu-item[data-action='romanize-thai-pali']")!;
  }

  function active_romanize_value(): string | undefined {
    const active = document.querySelector<HTMLButtonElement>(
      ".ds-segmented[data-setting='romanize-thai-pali'] .ds-seg-btn.active");
    return active?.dataset.value;
  }

  function page(opened: string, layout: string, columns: string[], romanize: boolean): void {
    (globalThis as any).SUTTA_UID = opened;
    (globalThis as any).SUTTA_DISPLAY = {
      layout,
      columns: columns.map((uid) => ({ uid, label: uid, author: "a", is_pali: uid.includes("/pli/") })),
      show_references: false,
      romanize_thai_pali: romanize,
      defaults: { layout, romanize_thai_pali: romanize },
    };
  }

  beforeEach(() => {
    jest.useFakeTimers();
    ds.reset_module_state_for_tests();
    fetch_mock = jest.fn().mockResolvedValue({ ok: true, text: async () => "" });
    (globalThis as any).fetch = fetch_mock;
    (globalThis as any).API_URL = "http://localhost:4848";
    build_dom();
  });

  afterEach(() => {
    jest.useRealTimers();
    document.body.innerHTML = "";
    delete (globalThis as any).SUTTA_UID;
  });

  test("off by default", () => {
    expect(ds.built_in_defaults().romanize_thai_pali).toBe(false);
  });

  test("the menu item is enabled only when a Siam Rath Pāli text is shown", () => {
    page("mn1/pli/siam", "solo", ["mn1/pli/siam", "mn1/th/royal"], false);
    ds.init_display_settings();
    expect(menu_item().classList.contains("disabled")).toBe(false);

    // A Thai translation with the Siam Rath column beside it.
    page("mn1/th/royal", "sidebyside", ["mn1/pli/siam", "mn1/th/royal"], false);
    ds.sync_romanize_menu_item();
    expect(menu_item().classList.contains("disabled")).toBe(false);

    // Solo shows only the opened text.
    page("mn1/th/royal", "solo", ["mn1/pli/siam", "mn1/th/royal"], false);
    ds.sync_romanize_menu_item();
    expect(menu_item().classList.contains("disabled")).toBe(true);

    page("mn1/pli/ms", "linebyline", ["mn1/pli/ms", "mn1/en/sujato"], false);
    ds.sync_romanize_menu_item();
    expect(menu_item().classList.contains("disabled")).toBe(true);
    expect(menu_item().getAttribute("aria-disabled")).toBe("true");
  });

  test("the menu item is disabled on a page already romanized by the setting", () => {
    page("mn1/pli/siam", "solo", ["mn1/pli/siam"], true);
    ds.init_display_settings();
    expect(ds.get_settings().romanize_thai_pali).toBe(true);
    expect(active_romanize_value()).toBe("on");
    expect(menu_item().classList.contains("disabled")).toBe(true);
    jest.advanceTimersByTime(1000);
    expect(save_settings_calls(fetch_mock).length).toBe(0);
  });

  test("the menu action romanizes this view once, without touching the setting", () => {
    page("mn1/pli/siam", "solo", ["mn1/pli/siam"], false);
    ds.init_display_settings();
    // A second init must not add a second listener.
    ds.init_display_settings();
    const handler = jest.fn();
    ds.set_rerender_handler(handler);

    document.dispatchEvent(new CustomEvent("ssp-romanize-once"));
    expect(handler).toHaveBeenCalledTimes(1);
    expect(handler).toHaveBeenCalledWith("solo", "off", false, true);
    // The setting and its panel control are unchanged, and nothing is saved.
    expect(ds.get_settings().romanize_thai_pali).toBe(false);
    expect(active_romanize_value()).toBe("off");
    jest.advanceTimersByTime(1000);
    expect(save_settings_calls(fetch_mock).length).toBe(0);
    // Done: the item is grayed out, and a second click does nothing.
    expect(menu_item().classList.contains("disabled")).toBe(true);
    document.dispatchEvent(new CustomEvent("ssp-romanize-once"));
    expect(handler).toHaveBeenCalledTimes(1);

    // A later layout change keeps this view romanized.
    ds.set_layout("sidebyside");
    expect(handler).toHaveBeenLastCalledWith("sidebyside", "off", false, true);
  });

  test("a panel Romanize choice takes over from the one-off action", () => {
    page("mn1/pli/siam", "solo", ["mn1/pli/siam"], false);
    ds.init_display_settings();
    const handler = jest.fn();
    ds.set_rerender_handler(handler);
    ds.romanize_once();
    handler.mockClear();

    // Off while the view is romanized once: back to Thai script.
    ds.set_romanize_thai_pali(false);
    expect(handler).toHaveBeenCalledWith("solo", "off", false, false);
    expect(menu_item().classList.contains("disabled")).toBe(false);
  });

  test("the menu event does nothing on a page without a Siam Rath Pāli text", () => {
    page("mn1/pli/ms", "solo", ["mn1/pli/ms"], false);
    ds.init_display_settings();
    const handler = jest.fn();
    ds.set_rerender_handler(handler);
    document.dispatchEvent(new CustomEvent("ssp-romanize-once"));
    expect(handler).not.toHaveBeenCalled();
  });

  test("the panel control sets and persists the option", () => {
    page("mn1/pli/siam", "solo", ["mn1/pli/siam"], false);
    ds.init_display_settings();
    const handler = jest.fn();
    ds.set_rerender_handler(handler);
    document.querySelector<HTMLButtonElement>(
      ".ds-segmented[data-setting='romanize-thai-pali'] .ds-seg-btn[data-value='on']")!.click();
    expect(ds.get_settings().romanize_thai_pali).toBe(true);
    expect(handler).toHaveBeenCalledWith("solo", "off", false, true);
    jest.advanceTimersByTime(300);
    const body = JSON.parse(save_settings_calls(fetch_mock)[0][1].body);
    expect(body.romanize_thai_pali).toBe(true);
  });
});

describe("color rows and swatch palette", () => {
  let fetch_mock: jest.Mock;

  beforeEach(() => {
    jest.useFakeTimers();
    ds.reset_module_state_for_tests();
    fetch_mock = jest.fn().mockResolvedValue({ ok: true, text: async () => "" });
    (globalThis as any).fetch = fetch_mock;
    (globalThis as any).SUTTA_DISPLAY = {
      layout: "linebyline",
      columns: [
        { uid: "mn1/en/sujato", label: "sujato", author: "sujato", is_pali: false },
        { uid: "mn1/pli/ms", label: "Pāli", author: "pali", is_pali: true },
      ],
      show_references: false,
      defaults: null,
    };
    document.body.innerHTML = "<div id='dsColorRows'></div>";
    document.documentElement.removeAttribute("style");
  });

  afterEach(() => {
    jest.useRealTimers();
  });

  test("renders one row per author with ink/bg dots", () => {
    ds.render_color_rows();
    const rows = document.querySelectorAll(".ds-color-row");
    expect(rows.length).toBe(2);
    expect(rows[0].querySelector(".ds-ink-color")).not.toBeNull();
    expect(rows[0].querySelector(".ds-bg-color")).not.toBeNull();
    expect(rows[0].textContent).toContain("sujato");
  });

  test("clicking a dot opens the palette; a swatch applies and persists", () => {
    ds.render_color_rows();
    const ink_dot = document.querySelector<HTMLButtonElement>(".ds-color-row[data-author='sujato'] .ds-ink-color")!;
    ink_dot.click();

    const palette = document.querySelector<HTMLElement>(".ds-palette")!;
    expect(palette).not.toBeNull();
    expect(palette.dataset.kind).toBe("ink");

    const swatch = palette.querySelectorAll<HTMLButtonElement>(".ds-swatch:not(.ds-swatch-none)")[0];
    swatch.click();

    const color = ds.get_settings().author_ink_colors["sujato"];
    expect(color).toBeTruthy();
    // sujato is column 0; the CSS var follows immediately.
    expect(document.documentElement.style.getPropertyValue("--col-0-ink")).toBe(color);
    // Palette closes after picking; default scope POSTs the settings
    // (debounced).
    expect(document.querySelector(".ds-palette")).toBeNull();
    jest.advanceTimersByTime(300);
    const saves = fetch_mock.mock.calls.filter((c) => String(c[0]).includes("save_sutta_display_settings"));
    expect(saves.length).toBe(1);
  });

  test("the palette includes the custom picker; a hex value applies and persists", () => {
    ds.render_color_rows();
    const bg_dot = document.querySelector<HTMLButtonElement>(".ds-color-row[data-author='sujato'] .ds-bg-color")!;
    bg_dot.click();

    const palette = document.querySelector<HTMLElement>(".ds-palette")!;
    const custom = palette.querySelector<HTMLElement>(".ds-custom")!;
    expect(custom).not.toBeNull();
    expect(custom.querySelector(".ds-sv-area")).not.toBeNull();
    expect(custom.querySelector(".ds-hue")).not.toBeNull();

    const hex_input = custom.querySelector<HTMLInputElement>("input.ds-hex")!;
    hex_input.value = "#123456";
    hex_input.dispatchEvent(new Event("change"));

    expect(ds.get_settings().author_bg_colors["sujato"]).toBe("#123456");
    expect(document.documentElement.style.getPropertyValue("--col-0-bg")).toBe("#123456");
    jest.advanceTimersByTime(300);
    const saves = fetch_mock.mock.calls.filter((c) => String(c[0]).includes("save_sutta_display_settings"));
    expect(saves.length).toBe(1);
    // The picker does not close the palette (it is part of it).
    expect(document.querySelector(".ds-palette")).not.toBeNull();
  });

  test("an invalid hex value reverts the field and stores nothing", () => {
    ds.render_color_rows();
    const bg_dot = document.querySelector<HTMLButtonElement>(".ds-color-row[data-author='sujato'] .ds-bg-color")!;
    bg_dot.click();

    const hex_input = document.querySelector<HTMLInputElement>(".ds-palette input.ds-hex")!;
    hex_input.value = "not-a-color";
    hex_input.dispatchEvent(new Event("change"));

    expect(ds.get_settings().author_bg_colors["sujato"]).toBeUndefined();
    expect(hex_input.value).toMatch(/^#[0-9a-f]{6}$/);
  });

  test("the none-swatch clears the stored color", () => {
    ds.get_settings().author_ink_colors["sujato"] = "#1565c0";
    ds.render_color_rows();
    const ink_dot = document.querySelector<HTMLButtonElement>(".ds-color-row[data-author='sujato'] .ds-ink-color")!;
    ink_dot.click();

    document.querySelector<HTMLButtonElement>(".ds-palette .ds-swatch-none")!.click();
    expect(ds.get_settings().author_ink_colors["sujato"]).toBeUndefined();
    expect(document.documentElement.style.getPropertyValue("--col-0-ink")).toBe("");
  });
});

describe("apply_css_vars", () => {
  beforeEach(() => {
    ds.reset_module_state_for_tests();
    (globalThis as any).fetch = jest.fn().mockResolvedValue({ ok: true });
    (globalThis as any).SUTTA_DISPLAY = {
      layout: "sidebyside",
      columns: [
        { uid: "mn1/pli/ms", label: "Pāli", author: "pali", is_pali: true },
        { uid: "mn1/en/sujato", label: "sujato", author: "sujato", is_pali: false },
      ],
      show_references: false,
      defaults: null,
    };
    document.documentElement.removeAttribute("style");
  });

  test("sets font group vars from the settings", () => {
    ds.apply_css_vars();
    const style = document.documentElement.style;
    expect(style.getPropertyValue("--pali-font-size")).toBe("0.8em");
    expect(style.getPropertyValue("--pali-line-height")).toBe("1.5");
    expect(style.getPropertyValue("--tr-font-size")).toBe("1em");
    expect(style.getPropertyValue("--tr-font-family")).toContain("Crimson Pro");
    expect(style.getPropertyValue("--pali-font-family")).toContain("Source Sans");
  });

  test("weight/style vars are only set while Bold/Italic is toggled on", () => {
    ds.apply_css_vars();
    const style = document.documentElement.style;
    // Unset by default: the CSS fallback `inherit` must keep template
    // headings bold.
    expect(style.getPropertyValue("--pali-font-weight")).toBe("");
    expect(style.getPropertyValue("--tr-font-style")).toBe("");

    const s = ds.get_settings();
    s.pali_font.bold = true;
    s.translation_font.italic = true;
    ds.apply_css_vars();
    expect(style.getPropertyValue("--pali-font-weight")).toBe("bold");
    expect(style.getPropertyValue("--tr-font-style")).toBe("italic");

    s.pali_font.bold = false;
    s.translation_font.italic = false;
    ds.apply_css_vars();
    expect(style.getPropertyValue("--pali-font-weight")).toBe("");
    expect(style.getPropertyValue("--tr-font-style")).toBe("");
  });

  test("maps author colors to per-column-index vars", () => {
    const s = ds.get_settings();
    s.author_ink_colors["sujato"] = "#663399";
    s.author_bg_colors["pali"] = "#f0f0f0";
    ds.apply_css_vars();
    const style = document.documentElement.style;
    // pali is column 0, sujato is column 1 in this column list
    expect(style.getPropertyValue("--col-0-bg")).toBe("#f0f0f0");
    expect(style.getPropertyValue("--col-1-ink")).toBe("#663399");
    expect(style.getPropertyValue("--col-0-ink")).toBe("");
    expect(style.getPropertyValue("--col-1-bg")).toBe("");
  });

  test("width_percent sets the --width-scale var", () => {
    ds.apply_css_vars();
    const style = document.documentElement.style;
    expect(style.getPropertyValue("--width-scale")).toBe("1");

    ds.get_settings().width_percent = 125;
    ds.apply_css_vars();
    expect(style.getPropertyValue("--width-scale")).toBe("1.25");
  });

  test("arrange_display_columns mirrors the server arrangement", () => {
    const pali = { uid: "mn1/pli/ms", label: "Pāli", author: "pali", is_pali: true };
    const tr = { uid: "mn1/en/sujato", label: "sujato", author: "sujato", is_pali: false };

    // Off: Pāli first, once — regardless of the incoming order.
    expect(ds.arrange_display_columns([tr, pali], "off").map((c) => c.uid))
      .toEqual(["mn1/pli/ms", "mn1/en/sujato"]);
    // Alternate: Pāli before each translation.
    expect(ds.arrange_display_columns([tr, pali], "alternate").map((c) => c.uid))
      .toEqual(["mn1/pli/ms", "mn1/en/sujato"]);
    // At end: Pāli first and once more as the last column.
    expect(ds.arrange_display_columns([tr, pali], "atend").map((c) => c.uid))
      .toEqual(["mn1/pli/ms", "mn1/en/sujato", "mn1/pli/ms"]);
    // Idempotent: re-arranging an atend list under off collapses it.
    expect(ds.arrange_display_columns([pali, tr, pali], "off").map((c) => c.uid))
      .toEqual(["mn1/pli/ms", "mn1/en/sujato"]);
    // A second Pāli edition is placed as a translation, not collapsed.
    const siam = { uid: "mn1/pli/siam", label: "Pāli", author: "pali", is_pali: true };
    expect(ds.arrange_display_columns([pali, tr, siam], "off").map((c) => c.uid))
      .toEqual(["mn1/pli/ms", "mn1/en/sujato", "mn1/pli/siam"]);
    expect(ds.arrange_display_columns([pali, siam, pali, tr], "off").map((c) => c.uid))
      .toEqual(["mn1/pli/ms", "mn1/pli/siam", "mn1/en/sujato"]);
    // No Pāli column / no translations.
    expect(ds.arrange_display_columns([tr], "atend").map((c) => c.uid))
      .toEqual(["mn1/en/sujato"]);
    expect(ds.arrange_display_columns([pali], "atend").map((c) => c.uid))
      .toEqual(["mn1/pli/ms"]);
  });

  test("side-by-side paints continuous column stripes via --cols-bg-image", () => {
    const s = ds.get_settings();
    s.layout = "sidebyside";
    s.author_bg_colors["pali"] = "#fff8e1";
    ds.apply_css_vars();
    const style = document.documentElement.style;
    const image = style.getPropertyValue("--cols-bg-image");
    expect(image).toContain("linear-gradient(to right");
    // pali is column 0: its stripe carries the color; sujato's is transparent.
    expect(image).toContain("#fff8e1 calc(((100% - 1 * 1em) / 2) * 0 + 0 * 1em)");
    expect(image).toContain("transparent");

    // No stripes in line-by-line mode (per-cell backgrounds apply there).
    s.layout = "linebyline";
    ds.apply_css_vars();
    expect(style.getPropertyValue("--cols-bg-image")).toBe("");

    // No stripes when no column has a background color.
    s.layout = "sidebyside";
    delete s.author_bg_colors["pali"];
    ds.apply_css_vars();
    expect(style.getPropertyValue("--cols-bg-image")).toBe("");
  });

  test("clears stale column vars when the column order changes", () => {
    const s = ds.get_settings();
    s.author_ink_colors["sujato"] = "#663399";
    ds.apply_css_vars();
    expect(document.documentElement.style.getPropertyValue("--col-1-ink")).toBe("#663399");

    // Swap the columns: sujato is now column 0.
    (globalThis as any).SUTTA_DISPLAY.columns = [
      { uid: "mn1/en/sujato", label: "sujato", author: "sujato", is_pali: false },
      { uid: "mn1/pli/ms", label: "Pāli", author: "pali", is_pali: true },
    ];
    ds.apply_css_vars();
    expect(document.documentElement.style.getPropertyValue("--col-0-ink")).toBe("#663399");
    expect(document.documentElement.style.getPropertyValue("--col-1-ink")).toBe("");
  });
});

describe("Export page as...", () => {
  function menu_item(): HTMLElement {
    return document.querySelector<HTMLElement>(".menu-item[data-action='export-page']")!;
  }

  beforeEach(() => {
    ds.reset_module_state_for_tests();
    // Earlier tests leave the page globals set.
    delete (globalThis as any).SUTTA_UID;
    delete (globalThis as any).SUTTA_DISPLAY;
    (globalThis as any).fetch = jest.fn().mockResolvedValue({ ok: true, text: async () => "" });
    (globalThis as any).API_URL = "http://localhost:4848";
    document.body.innerHTML = `
      <div class="menu-item disabled" data-action="export-page" aria-disabled="true">Export page as...</div>
      <button id="displaySettingsButton"></button>
      <div id="displaySettingsPanel"></div>`;
  });

  afterEach(() => {
    document.body.innerHTML = "";
    delete (globalThis as any).SUTTA_UID;
    delete (globalThis as any).SUTTA_DISPLAY;
  });

  test("the menu item is enabled only on a page that shows a sutta-table text", () => {
    ds.sync_export_menu_item();
    expect(menu_item().classList.contains("disabled")).toBe(true);
    expect(menu_item().getAttribute("aria-disabled")).toBe("true");
    expect(menu_item().getAttribute("title")).toMatch(/Only a sutta/);
    expect(ds.export_page_payload()).toBeNull();

    (globalThis as any).SUTTA_UID = "mn10/pli/ms";
    (globalThis as any).SUTTA_DISPLAY = { layout: "solo", columns: [], defaults: {} };
    ds.sync_export_menu_item();
    expect(menu_item().classList.contains("disabled")).toBe(false);
    expect(menu_item().getAttribute("aria-disabled")).toBe("false");
    expect(menu_item().getAttribute("title")).not.toMatch(/Only a sutta/);
  });

  test("the payload is the page's state on screen, not the saved defaults", () => {
    (globalThis as any).SUTTA_UID = "mn10/en/sujato";
    (globalThis as any).SUTTA_DISPLAY = {
      layout: "linebyline",
      repeat_pali: "off",
      columns: [
        { uid: "mn10/pli/ms", label: "Pāli", author: "pali", is_pali: true },
        { uid: "mn10/en/sujato", label: "Sujato", author: "sujato", is_pali: false },
      ],
      show_references: false,
      romanize_thai_pali: false,
      defaults: { layout: "linebyline", show_references: false },
    };
    ds.init_display_settings();

    // Changed on the page and never saved: a re-render updates SUTTA_DISPLAY
    // (content_reload.ts), the fonts and colours apply as CSS variables.
    const sd = (globalThis as any).SUTTA_DISPLAY;
    sd.layout = "sidebyside";
    sd.show_references = true;
    sd.columns = sd.columns.slice().reverse();
    ds.on_scope_changed("this_view");
    const settings = ds.get_settings();
    settings.translation_font.size_percent = 112.6;
    settings.pali_font.bold = true;
    settings.author_ink_colors["sujato"] = "#123456";

    const payload = ds.export_page_payload()!;
    expect(payload.opened_uid).toBe("mn10/en/sujato");
    expect(payload.layout).toBe("sidebyside");
    expect(payload.shown_uids).toEqual(["mn10/en/sujato", "mn10/pli/ms"]);
    expect(payload.show_references).toBe(true);
    expect(payload.romanize_thai_pali).toBe(false);
    expect(payload.translation_font.size_percent).toBe(113);
    expect(payload.pali_font.bold).toBe(true);
    expect(payload.pali_font.family_kind).toBe("sans");
    expect(payload.author_ink_colors).toEqual({ sujato: "#123456" });

    // The field names are those of SuttaExportRequest.
    expect(Object.keys(JSON.parse(JSON.stringify(payload))).sort()).toEqual([
      "author_bg_colors", "author_ink_colors", "layout", "opened_uid", "pali_font",
      "romanize_thai_pali", "shown_uids", "show_references", "translation_font",
    ].sort());
  });

  test("in Solo the shown text is the opened text", () => {
    (globalThis as any).SUTTA_UID = "mn10/pli/ms";
    (globalThis as any).SUTTA_DISPLAY = {
      layout: "solo",
      columns: [
        { uid: "mn10/pli/ms", label: "Pāli", author: "pali", is_pali: true },
        { uid: "mn10/en/sujato", label: "Sujato", author: "sujato", is_pali: false },
      ],
      show_references: false,
      romanize_thai_pali: false,
      defaults: {},
    };
    ds.init_display_settings();
    expect(ds.export_page_payload()!.shown_uids).toEqual(["mn10/pli/ms"]);
  });
});
