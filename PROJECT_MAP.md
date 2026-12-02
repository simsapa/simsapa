# Simsapa Dhamma Reader - Project Map

## Overview

Simsapa is a multi-platform Qt6 application for reading Buddhist suttas and Pali dictionaries. The architecture follows a layered approach:

```
Frontend (Qt6/QML) ← → C++ Layer ← → Rust Backend with CXX-Qt (Database + Logic)
```

## Directory Structure

```
├── AGENTS.md
├── CMakeLists.txt
├── Makefile
├── package.json
├── PROJECT_MAP.md
├── README.md
└── webpack.config.js
```

### Core Application Layers

#### `/android/` - Android Platform

**Primary Purpose:** Android-specific build configuration and resources

```
├── android
│   ├── AndroidManifest.xml
│   ├── AndroidManifest.beta.xml
│   ├── build.gradle
│   ├── qt-patches
│   ├── res
│   ├── res-beta
```

- `qt-patches/` - The qtbase patches of the patched Qt for Android kit
  (`git format-patch` files, applied in order; `debug/` holds an
  instrumentation patch that is never shipped). Built into the kit by
  `scripts/qt-patched-kit/build-kit.sh` (`make android-qt-kit`). See
  [docs/qt-android-patched-kit.md](./docs/qt-android-patched-kit.md).
- `AndroidManifest.xml` - Android app manifest. Permissions and `<uses-feature>`
  entries are declared **explicitly**: androiddeployqt's
  `%%INSERT_PERMISSIONS` / `%%INSERT_FEATURES` markers were deliberately removed
  because the Qt-module-derived injection (CAMERA, ACCESS_FINE_LOCATION,
  BLUETOOTH) made Play treat camera/GPS as *required* hardware and filtered the
  app off Chromebooks. Adding a Qt module that needs a permission now requires a
  manual edit here. See [docs/android-multi-abi-and-chromeos.md](./docs/android-multi-abi-and-chromeos.md).
- `AndroidManifest.beta.xml` - Manifest overlay merged into the **beta** package
  only, relabelling the launcher icon "Simsapa (beta)" via `tools:replace` so a
  beta install is distinguishable from the released app sitting next to it. (Do
  not write androiddeployqt's `INSERT_APP_NAME` placeholder verbatim in an XML
  comment here — the double hyphen is illegal in XML and the manifest merger
  fails with a bare parse error.) See
  [docs/android-beta-distribution-and-play-policy.md](./docs/android-beta-distribution-and-play-policy.md).
- `build.gradle` - Android build configuration (`minSdk 28` / `targetSdk 36`;
  `ndk.abiFilters` is driven by androiddeployqt's `qtTargetAbiList`, so it
  follows the multi-ABI list automatically). `packagingOptions.jniLibs.excludes`
  drops libraries androiddeployqt stages into the wrong ABI folder — load-bearing
  for multi-ABI correctness, see
  [docs/android-multi-abi-and-chromeos.md](./docs/android-multi-abi-and-chromeos.md).
  The `androidComponents { beforeVariants }` block disables the debug variant
  during release builds, keyed off `ORG_GRADLE_PROJECT_simsapaReleaseOnly`.
  `buildTypes` carries the **beta** identity (`applicationIdSuffix ".beta"`,
  label overlay): unconditionally for the debug type, and for the release type
  when `ORG_GRADLE_PROJECT_simsapaBeta` is set — a third build type is not
  possible because androiddeployqt only invokes `assembleDebug`/`assembleRelease`.
  Both properties follow the unset-not-`false` rule (`hasProperty()` is true for
  any value). See
  [docs/android-beta-distribution-and-play-policy.md](./docs/android-beta-distribution-and-play-policy.md).
- `version.txt` - The Android versionCode, a single integer. Bump before each
  Play upload with `scripts/set-version.py --android-code next`; `build-android.sh` reads it (the versionName comes from
  `bridges/Cargo.toml`), so `make android-aab` needs no version arguments.
- Work deferred to the eventual Qt upgrade — the predictive-back opt-out, the
  deprecated Java APIs in Play's report, the AGP/Gradle/JDK coupling — is
  recorded in
  [docs/android-qt-upgrade-considerations.md](./docs/android-qt-upgrade-considerations.md)
- **Which Android API level each feature actually needs** — the measured
  per-feature inventory, the Qt 6.9.3 / 6.11 floors, and the crash-triage
  playbook for "does this user's Android version have the API this feature
  relies on?" — is
  [docs/android-api-levels-and-feature-dependencies.md](./docs/android-api-levels-and-feature-dependencies.md).
  It records that `libQt6Core` imports `getentropy` (API 28) as a **non-weak**
  symbol, so the app cannot load below API 28 at all — the finding that turned
  the `minSdkVersion` raise from a distribution trade-off into a correctness fix
  and decoupled it from the Qt upgrade (raised to 28 on 2026-08-26; the scan
  confirms 28 is a *sufficient* floor for all three ABIs, not merely a higher
  one).
  `scripts/android-api-scan.sh` regenerates every measurement in it (symbol
  scan, JNI call-site inventory, manifest checks); re-run it after a Qt upgrade,
  an NDK change, a new native crate, or a new JNI call site.
- `signing.env.example` - Template for the gitignored `android/signing.env`
  holding the `QT_ANDROID_KEYSTORE_*` upload-key credentials used by
  `build-android.sh`
- `res/` - Android resources (icons, configurations)
- `res-beta/` - Launcher icon set for the **beta** variant only (the S mark with
  a B badge), merged over `res/` via `res.srcDirs += ['res-beta']` in
  `build.gradle`. Generated — do not hand-edit or hand-place the art; run
  `scripts/generate_beta_app_icons.sh`, which derives its geometry from the
  release icons so both marks sit identically on the launcher. See
  [docs/android-beta-distribution-and-play-policy.md](./docs/android-beta-distribution-and-play-policy.md).

#### `/assets/css/`, `/assets/sass/` - Styling

**Primary Purpose:** Content styling and theming for HTML views

```
├── assets
│   ├── css
│   │   ├── dictionary.css
│   │   ├── ebook_extra.css
│   │   └── suttas.css
│   ├── sass
```

- `dictionary.css`, `suttas.css` - Main content styling
- `sass/` directory contains SASS source files that compile to CSS
- `sass/_anchor_jump.scss` - landing highlight + the fallback / give-up notice for paragraph jumps (`src-ts/anchor_jump.ts`); pulled in by `suttas.sass`
- `sass/_anandajoti.sass` - `.anandajoti-dhp-comm` and `.anandajoti-jataka-comm`: the Ānandajoti commentary pages (page, sub-story and section TOCs, story metadata, verse lines and their translation, story of the past, commentator's / translator's notes, `pts-ref` page markers, notes), theme-neutral; pulled in by `suttas.sass` (see `docs/dhammapada-commentary-anandajoti.md` and `docs/jataka-commentary-anandajoti.md`)

#### `/assets/js/` - JavaScript Components

**Primary Purpose:** Client-side functionality for HTML content

```
├── assets
│   ├── js
│   │   ├── dictionary.js
│   │   ├── ebook_extra.js
│   │   ├── simsapa.min.js
│   │   └── suttas.js
```

- `simsapa.min.js` - Main JavaScript bundle (built from `/src-ts/`)
- `dictionary.js`, `suttas.js` - Content-specific JavaScript

#### `/bridges/assets/qml/` - QML User Interface Components

**Primary Purpose:** Declarative UI components for the application

```
├── assets
│   ├── qml
│   │   ├── com
│   │   │   └── profoundlabs
│   │   │       └── simsapa
│   │   ├── AboutDialog.qml
│   │   ├── AiResponseCoordinator.qml
│   │   ├── ChapterListItem.qml
│   │   ├── CMenuItem.qml
│   │   ├── ColorThemeDialog.qml
│   │   ├── DictionaryHtmlView_Desktop.qml
│   │   ├── DictionaryHtmlView_Mobile.qml
│   │   ├── DictionaryHtmlView.qml
│   │   ├── DictionaryTab.qml
│   │   ├── DeconstructorSelector.qml
│   │   ├── DeconstructorUtils.qml
│   │   ├── DialogHeader.qml
│   │   ├── DownloadAppdataWindow.qml
│   │   ├── DpdUpdateDialog.qml
│   │   ├── DpdUpgradeWindow.qml
│   │   ├── DrawerEmptyItem.qml
│   │   ├── DrawerMenu.qml
│   │   ├── FulltextResults.qml
│   │   ├── GlossClearCacheDialog.qml
│   │   ├── GlossComboBox.qml
│   │   ├── GlossExportWindow.qml
│   │   ├── GlossOptionButton.qml
│   │   ├── GlossSettingsWindow.qml
│   │   ├── GlossTab.qml
│   │   ├── GlossWordInSentenceRow.qml
│   │   ├── GlossWordSelectionDialog.qml
│   │   ├── ListBackground.qml
│   │   ├── MobileKeyboardHelper.qml
│   │   ├── MobileOverlayTracker.qml
│   │   ├── PromptsTab.qml
│   │   ├── SearchBarInput.qml
│   │   ├── StorageCandidatesList.qml
│   │   ├── StorageDialog.qml
│   │   ├── StorageDiagnosticsDialog.qml
│   │   ├── SplitHandleGrip.qml
│   │   ├── StorageRecoveryWindow.qml
│   │   ├── SuttaExportWindow.qml
│   │   ├── SuttaHtmlView_Desktop.qml
│   │   ├── SuttaHtmlView_Mobile.qml
│   │   ├── SuttaHtmlView.qml
│   │   ├── SuttaSearchWindow.qml
│   │   ├── SuttaStackLayout.qml
│   │   ├── SuttaTabButton.qml
│   │   ├── TopicIndexUpdateWindow.qml
│   │   ├── tst_GlossTab.qml
│   │   ├── tst_WordSummary.qml
│   │   ├── WebEngineRepaintNudge.qml
│   │   └── WordSummary.qml
```

- **Main Components:**
  - `SuttaSearchWindow.qml` - Sutta search and reading interface
  - `SuttaExportWindow.qml` - The reader's "Export page as..." window (declared inline in `SuttaSearchWindow.qml`, opened by the `export-page` menu action with the page's on-screen display state): formats, This text only / With the translations shown in the tab, the read-only layout line; folder pick, one overwrite confirmation, `SuttaBridge.sutta_page_export_background()` with the `sutta_page_export` keep-screen-on holder and an `export_id` guard on `suttaPageExportReady`. Tests: `tst_SuttaExportWindow.qml`. See [docs/sutta-page-export.md](./docs/sutta-page-export.md)
  - `LibraryWindow.qml` - Library management window with nested chapter list support
  - `ChapterListItem.qml` - Reusable component for rendering book chapters with expand/collapse for nested TOC items, and an `is_selected` state for the chapter open in the reader panel
  - `TocTab.qml` / `BooksList.qml` / `TocUtils.qml` - The TOC side-panel tab shows the book of the active reader tab. `TocTab.update_for_spine_item(uid, anchor)` passes the open chapter down as `BooksList.active_spine_item_uid` / `active_anchor`; the book delegate's `reveal_active_item()` matches it to a TOC entry, expands the entry's ancestors, marks it selected, and `TocTab.scroll_item_into_view()` scrolls it into view (held and retried while the TOC is not the visible sidebar tab). The matching rules are the pure helpers in `TocUtils.qml` (tree-position `item_key`s, resource-path matching, anchor-exact pass before path-only), tested in `tst_TocUtils.qml`. A book chapter page also renders an in-page TOC button (`assets/templates/toc_button.html`, right of the prev/next chapter buttons, book pages only — sutta pages share the same nav template) wired in `assets/js/suttas.js` to `GET /show_toc_tab/<window_id>/<spine_item_uid..>` → `callback_show_toc_tab` → `WindowManager::show_toc_tab()` → `SuttaSearchWindow.show_toc_tab_for_spine_item()`
  - `DictionaryTab.qml`, `GlossTab.qml`, `PromptsTab.qml` - Tab interfaces
  - `DictionaryHtmlView.qml`, `SuttaHtmlView.qml` - Content display views. `SuttaHtmlView_Mobile.qml` also carries `nudge_webview_geometry()` and the `pre_jiggle`/`post_jiggle` timer chain that drives the `VIEWPORT-NUDGE:` diagnostic — an **open investigation**, see `docs/mobile-stuck-bottom-bar-investigation.md`
  - `DrawerMenu.qml` - Navigation drawer menu
  - `SearchBarInput.qml`, - Search interface component
  - `AboutDialog.qml`, `StorageDialog.qml`, `ColorThemeDialog.qml`, `GlossWordSelectionDialog.qml` - Dialog windows. `AboutDialog` also hosts the **File Selection Test** (button, unfiltered `FileDialog`, result `MessageDialog`) and **owns that run** — the busy state, the completion `Connections` and the keep-screen-on bracket live there, because unlike the storage diagnostics it has no results window. Its bottom button area must stay a full-width `ColumnLayout`: four buttons on a row overflow a phone screen. See `docs/file-selection-test.md`
  - `StorageDiagnosticsDialog.qml` - The "Run Storage Diagnostics" results window. **One** instance, declared in `SuttaSearchWindow.qml`; both `AboutDialog` and `DatabaseValidationDialog` call `open_and_run()` on it. `Qt.ApplicationModal` (or it opens dead to clicks from Database Validation) and the sole owner of the run — the completion `Connections`, the "initiated here" guard, the busy state and the keep-screen-on bracket all live in it. See `docs/storage-diagnostics.md`
  - `StorageCandidatesList.qml` - The one grouped storage-candidate list and delegate (found / available / not usable), shared by `StorageDialog`, `StorageRecoveryWindow` and `DatabaseValidationDialog`'s lookup; `StorageRecoveryWindow.qml` - the startup recovery flow's `ApplicationWindow` (hosted by `cpp/storage_recovery_window.{h,cpp}`). See `docs/relocated-storage-recovery.md`
  - `MobileOverlayTracker.qml` - Detects whether anything is drawn over the window it is instantiated in, and exposes a single `any_open` boolean that drives `SuttaSearchWindow.qml`'s `webview_visible`. On mobile the HTML reader is a native `QtWebView` composited above the whole Qt Quick scene, so every overlay must hide it; this replaced a hand-maintained chain of dialog ids that silently missed nine overlays and could not express a `ComboBox` drop-down at all. Popups are found by reading `Overlay.overlay.children` (Qt reparents a popup's `popupItem` in on show and out at the end of the exit transition), with the shared `ToolTip` excluded **by identity** — never by arithmetic, which blinks the reader for the length of the close transition. In-tree child windows (the ten `ApplicationWindow`s declared in `SuttaSearchWindow.qml`) are found by a duck-typed walk of `contentItem.resources`/`data`; `WindowManager`-created windows have their own engine, are not covered by the webview, and are deliberately not tracked. Adding a new popup requires no edit anywhere. See `docs/mobile-webview-visibility-management.md`
  - `MobileKeyboardHelper.qml` - Raises the Android/ChromeOS soft keyboard for a `TextField`/`TextArea` (focus-in + tap + retry `Timer`); see `docs/android-soft-keyboard.md`
  - `SplitHandleGrip.qml` - The half-circle grip with a small triangle drawn on the `SuttaSearchWindow.qml` panel separators (`panel_split`, `sutta_split`), so users notice they can be dragged. Its flat side is on the line and it faces into the sidebar (right) or the lookup panel (down), never over the reading panel, whose native webview on mobile draws over every QML item. It takes no input itself: the SplitView starts a drag only on points the handle's `containmentMask` contains, so each handle's mask is a `QtObject` with `contains()` that also asks `contains_handle_point()`. Toggled by the `show_split_drag_handles` app setting (View tab), applied live in every window via `SuttaBridge.showSplitDragHandlesChanged`
  - `DialogHeader.qml` - A `header:` for a `Dialog`, visually identical to Fusion's but stating its `implicitHeight` outright. **Use it on any `Dialog` that has a `title` and content that wraps.** Fusion's default header leaves its implicitHeight to be resolved through the same layout pass that sizes the dialog, and combined with width-dependent content inside a component that is itself re-laying out, `Dialog.implicitHeight` oscillates and Qt logs a binding loop on every window resize. Its root is an `Item` wrapping a `Label` because `implicitHeight` is **read-only on `Label`** — assigning it there is a load error, not an override. Used by both short-query dialogs in `SearchBarInput.qml` and by `WordSummary.qml`'s. See the rule in [docs/qml-dialog-sizing.md](./docs/qml-dialog-sizing.md), and `scripts/tst_dialog_loop_harness.qml.keep` for the rig that reproduces the loop (copy into `bridges/assets/qml/` to run, delete after — its header comment carries the mandatory `Fusion` + `offscreen` env vars, without which the loop cannot appear)
  - `TopicIndexWindow.qml` - The CIPS topic index browser, and the owner of the **Update** / **Reset** flow: the two confirm dialogs, the inline `TopicIndexInfoDialog` (whose source line names which index is in use) and the inline `TopicIndexUpdateWindow`. It re-reads `topic_index_source_info()` and polls `is_topic_index_update_running()` from `onVisibleChanged` (not only `Component.onCompleted` — after the single-instance change the window is reused across opens), and refreshes the letter list / active search on `topicIndexDataChanged`
  - `AppdataVacuumWindow.qml` - "Freeing disk space…", shown by `cpp/gui.cpp` from a local engine while `check_vacuum_appdata()` compacts appdata on a thread after a sutta language removal; no bridge, refuses to close. See [docs/thai-tipitaka-bundle.md](./docs/thai-tipitaka-bundle.md) §5
  - `TopicIndexUpdateWindow.qml` - The CIPS update progress and results window. Declared as an inline `visible: false` sibling in `TopicIndexWindow.qml` — which keeps it in-tree for `MobileOverlayTracker` and inside the same engine, so it shares that window's `SuttaBridge` instance — with the *layout* of `DictionaryIndexProgressWindow.qml` and the `open_and_run()` start of `StorageDiagnosticsDialog.qml`. It must **not** start the run from `Component.onCompleted` (an inline child's `onCompleted` runs during the engine load, which would fetch on every Topic Index open); it owns the run, the `run_initiated_here` guard and the keep-screen-on bracket, refuses a mid-run close so Cancel is the only way out, and stays open on the summary until dismissed. See [docs/cips-index-updates.md](./docs/cips-index-updates.md)
  - `SearchIndexRebuildWindow.qml` - The Rebuild Search Index progress window, opened by Settings and Database Validation (`SuttaBridge.open_search_index_rebuild_window()`). Single-instance, destroyed on close, `Qt.ApplicationModal`. A `StackLayout` of frames (0 progress `Step N/M: <label>`, 1 cancelling, 2 summary, 3 cancelled, 4 error); Cancel asks first (`cancel_confirm_dialog`); `onClosing` refuses the close in frames 0/1. Starts the rebuild in `start_rebuild_if_idle()`; holds the `search-index-rebuild` keep-screen-on. Follows a rebuild with no outcome signal by polling `is_rebuilding_search_index()` (`end_without_outcome()`). See [docs/fulltext-index-storage-and-file-locking.md](./docs/fulltext-index-storage-and-file-locking.md) §10
  - `SuttaNavigationWindow.qml` - Browse the corpus as a hierarchy: a drill-down over the `navigation_nodes` tree (filter bar, Summaries toggle, breadcrumb bar, level list) that opens a text in a new Sutta Search tab. **Kept across a close, never destroyed** — its `onClosing` accepts the close and notifies nothing, so breadcrumbs, expansion, filter text and scroll position survive with no save/restore code ([docs/window-lifecycle-and-reuse.md](./docs/window-lifecycle-and-reuse.md) §5d). The level list's model is a `ListModel` edited in place and per-row state is keyed by `node_uid` in the window, not in the recycled delegates; see [docs/sutta-navigation-tree.md](./docs/sutta-navigation-tree.md) §2g
  - `NavigationNodeRow.qml` - One row of that window in its three modes (level row, indented tree row, filter hit): sutta ref + Pāli title, English title, uid, summary and context note with their own more/less buttons, the "Parallel: <uid>" badge and "in `<file>`" note (both exempt from the Summaries toggle), child count, translation count, enter-level and Open buttons
  - `NavigationBreadcrumbBar.qml` - The path from the top level to the current one; middle segments collapse into a `…` **menu** on a narrow window so the elided levels stay reachable
  - `DeconstructorSelector.qml`, `DeconstructorUtils.qml` - Shared compound break-down UI (break-down ComboBox + lock, and pure filter helpers) reused by GlossTab, WordSummary and FulltextResults; see `docs/gloss-ai-word-selection.md` §9

- `bridges/assets/qml/tst_*.qml` - QML component tests
- `bridges/assets/qml/com/profoundlabs/simsapa/` - type definition dummies for qmllint

#### `/assets/` - Static Resources

```
├── assets
│   ├── icons
│   ├── fonts
│   ├── templates
│   │   ├── column_bar.html
│   │   ├── display_settings.html
│   │   ├── icons.html
│   │   ├── menu.html
│   │   └── page.html
│   ├── common-words.json
│   ├── general-index.json
│   ├── general-index-date.txt
│   ├── gloss-phrase-selections.json
│   ├── navigation-blurb-suttacentral.toml
│   ├── navigation-blurb-overrides.toml
│   ├── navigation-context-notes.toml
│   └── icons.qrc
```

- `icons/` - Application icons in various formats (SVG, PNG)
- `fonts/` - Custom fonts (Abhaya Libre, Crimson Pro, Source Sans)
- `templates/` - HTML templates for content rendering
- `gloss-default-senses.json` - Curated built-in default senses (form rules and homonym rules) applied after the default-sense ranking when nothing else decides; embedded in `backend` (`include_str!`), see docs/gloss-ai-word-selection.md §1
- `gloss-phrase-selections.json` - Curated set-phrase → word → uid data (`include_str!`), seeded into `gloss_phrase_selections` at bootstrap
- `navigation-blurb-suttacentral.toml` - SuttaCentral's English blurbs for the Sutta Navigation window, one entry per tree node that has one, keyed by `node_uid`. **Generated** by every SC spine build (`bootstrap_cli/src/bootstrap/navigation_tree/blurb_export.rs`) and never edited by hand; embedded in the app (`include_str!` as `NAVIGATION_BLURB_SUTTACENTRAL_TOML`). See [docs/sutta-navigation-tree.md §2f](./docs/sutta-navigation-tree.md)
- `navigation-blurb-overrides.toml` - The project's corrections to the file above (replace / add / suppress with `""`), hand-edited and never written by the CLI; embedded as `NAVIGATION_BLURB_OVERRIDES_TOML` and applied when a row's summary is resolved
- `navigation-context-notes.toml` - The project's own per-node notes for the Sutta Navigation window (one `["<node_uid>"]` table per node: `note`, and the optional `from` / `to` / `circa` origin dates that place the node on the Timeline page; hand-edited), embedded as `NAVIGATION_CONTEXT_NOTES_TOML` and shown below the summary. All three files are keyed by `node_uid`; an edit takes effect on an **app rebuild**, and the tree build reports a key that names no node. See [docs/sutta-navigation-tree.md §2f](./docs/sutta-navigation-tree.md)
- `general-index.json` - The CIPS topic index shipped with the build (`include_str!` as `CIPS_GENERAL_INDEX_JSON`), generated by `make parse-cips`; a bare array of `TopicIndexLetter`, **minified**
- `general-index-date.txt` - The date of the CIPS **source CSV** the shipped JSON was generated from (UTC `YYYY-MM-DDTHH:MM:SSZ`, written by the same CLI run, read as `app_settings::cips_general_index_date()`). A separate file rather than a field in the JSON, which is a bare array both the embedded and the stored copy deserialize the same way. It is what a downloaded index's `updated_at` is compared against — a stored row is used only when strictly newer

#### `/backend/` - Rust Backend Core

**Primary Purpose:** Database operations, business logic, content processing

```
├── backend
│   ├── src
│   │   ├── db
│   │   │   ├── appdata_models.rs
│   │   │   ├── appdata.rs
│   │   │   ├── appdata_schema.rs
│   │   │   ├── dictionaries_models.rs
│   │   │   ├── dictionaries.rs
│   │   │   ├── dictionaries_schema.rs
│   │   │   ├── dpd_models.rs
│   │   │   ├── dpd.rs
│   │   │   ├── dpd_schema.rs
│   │   │   ├── fts_scripts.rs
│   │   │   └── mod.rs
│   │   ├── app_data.rs
│   │   ├── app_settings.rs
│   │   ├── cips_parse.rs
│   │   ├── cips_update.rs
│   │   ├── topic_index.rs
│   │   ├── dir_list.rs
│   │   ├── cst_files.rs
│   │   ├── docx_export.rs
│   │   ├── dpd_form_grammar.rs
│   │   ├── export_types.rs
│   │   ├── text_export.rs
│   │   ├── sutta_export.rs
│   │   ├── sutta_export_text.rs
│   │   ├── sutta_export_docx.rs
│   │   ├── ai_engine.rs
│   │   ├── gloss_word_selection_run.rs
│   │   ├── gloss_rows.rs
│   │   ├── gloss_variants.rs
│   │   ├── gloss_word_selection_apply.rs
│   │   ├── gloss_translation.rs
│   │   ├── gloss_source.rs
│   │   ├── gloss_ai_run.rs
│   │   ├── helpers.rs
│   │   ├── gloss_dpd_uid.rs
│   │   ├── html_content.rs
│   │   ├── lib.rs
│   │   ├── logger.rs
│   │   ├── lookup.rs
│   │   ├── lookup_cancel.rs
│   │   ├── lookup_forms.rs
│   │   ├── opentipitaka.rs
│   │   ├── pali_edition.rs
│   │   ├── pali_sort.rs
│   │   ├── pali_stemmer.rs
│   │   ├── query_task.rs
│   │   ├── search
│   │   │   ├── index_feed.rs
│   │   │   ├── indexer.rs
│   │   │   ├── mod.rs
│   │   │   ├── phrase_highlight.rs
│   │   │   ├── schema.rs
│   │   │   ├── searcher.rs
│   │   │   ├── siam_rath_terms.rs
│   │   │   ├── thai_fold.rs
│   │   │   ├── thai_segmenter.rs
│   │   │   ├── thai_words/
│   │   │   ├── tokenizer.rs
│   │   │   └── types.rs
│   │   ├── stardict_parse.rs
│   │   ├── sutta_display.rs
│   │   ├── thai_pua.rs
│   │   ├── theme_colors_dark.json
│   │   ├── theme_colors_light.json
│   │   ├── theme_colors.rs
│   │   └── types.rs
│   ├── tests
│   │   ├── helpers
│   │   │   └── mod.rs
│   │   ├── test_dpd_breakdown_guesses.rs
│   │   ├── test_dpd_breakdown_guess_sample.rs
│   │   ├── test_dpd_construction_summary.rs
│   │   ├── test_dpd_deconstructor_list.rs
│   │   ├── test_dpd_lookup.rs
│   │   ├── test_dpd_lookup_cancel.rs
│   │   ├── test_gloss_text_exact.rs
│   │   ├── test_lookup_forms_exact.rs
│   │   ├── test_gloss_session_export.rs
│   │   ├── test_sutta_page_export.rs
│   │   ├── test_gloss_word_resolution.rs
│   │   ├── test_query_task.rs
│   │   ├── test_render_sutta_content.rs
│   │   └── ... (40+ integration test files)
│   ├── Cargo.toml
```

- **Entry Point:** `src/lib.rs:37` - `init_app_globals()`, `src/lib.rs:54` - `init_app_data()`
- **Key Modules:**
  - `src/db/` - Database models, connections, and queries (Diesel ORM + SQLite)
  - `src/app_data.rs` - Central data management and caching
  - `src/lookup.rs` - Dictionary and word lookup functionality
  - `src/cst_files.rs` - The 217 CST source file names (`romn/*.xml`) as a static list, so a Suttas-area query that is part of one (`vin02`, `e01`, `vin02m4.mul.xml`, with a letter and a digit) is detected as a uid by `query_text_to_uid_field_query` and UidMatch returns that file's records — the whole-file `<name>.xml/pli/cst` or its toc divisions `<name><n>.xml/pli/cst`, in division order. Files imported as mapped fragments (`mn11.att/pli/cst`) have no records under their file name
  - `src/query_task.rs` - Search query processing and filtering; `results_page` dispatch, FTS5 helpers with uid prefix/suffix push-down + parallel `SELECT COUNT(*)`, and the boundary-aware `split_page_across_streams`; the commentary filter `COMMENTARY_UID_LIKE_PATTERNS` (any `.att` / `.tik` uid, whatever its source) shared by `filter_out_commentary()` and `commentary_exclusion_sql()` orchestrator for regular ⊕ bold pagination
  - `src/search/` - Tantivy schema, indexer, searcher, and tokenizer for the unified dict (incl. bold-definitions), sutta, and library indexes; also `lenient_directory.rs` — the `Directory` wrapper that tolerates volumes without working `flock(2)`, wired into **every** real search and index path (see `docs/fulltext-index-storage-and-file-locking.md`)
  - `src/fulltext_status.rs` - The single place that turns per-area index-open counts + recorded failures into one verdict (`FulltextState`) and one plain-language sentence, consumed by the search UI, Database Validation and `/health` alike. **Every user-facing string this feature can emit is written here**, which is what lets one test enforce the no-jargon rule. See `docs/fulltext-index-storage-and-file-locking.md` §6. `Incomplete` (`"incomplete"`) when the indexer's `INCOMPLETE` marker is in `index_dir`. The searcher's lifecycle is in `src/lib.rs`: `init_fulltext_searcher()`, `reinit_fulltext_searcher()`, `close_fulltext_searcher()` (keeps it closed during a rebuild) and `INDEX_WRITE_LOCK` (one in-app index writer at a time); see §10 of the same doc
  - `src/appdata_vacuum.rs` - Compacts `appdata.sqlite3` at the next start after a sutta language removal (`vacuum_appdata.txt` marker, `check_vacuum_appdata()` in `lib.rs`): free-space check, `VACUUM INTO` a copy beside the database, then a rename. Not a plain `VACUUM`, which builds its copy in memory on Android. See `docs/thai-tipitaka-bundle.md` §5
  - `src/import_staging.rs` - The Qt-free half of picked-file staging: `StagingRequest` / `StagedFile` / `StagingError` (stable `code` + `step`), per-feature `staging_dir`, `ensure_free_space`, the 1 MB cancel-aware `copy_stream_to_file`, `cleanup_staged_file` (ownership by **location**, not by the caller's word) and `sweep_orphaned_staged_files`. See `docs/dictionary-import-pipeline.md`
  - `src/cli_support.rs` - Command cores shared by the command-line crates, returning values and never printing: `get_query_results()` (the `query` command's ContainsMatch page), `fulltext_search()` + `FulltextJsonOutput` (a Tantivy search on its own searcher), `IndexArea` / `index_dirs_for()` / `delete_index_dirs()` / `build_indexes()` (the `index build|rebuild` cores; `[N/M] <label>` step lines through a `report` closure, returning the `IndexBuildSummary`; `filtered_index_steps()`, `summary_lines()`, `format_elapsed()`), and `collect_appdata_stats()` → `AppdataStats` (Markdown table / JSON / `write_files()`). `query`, `fulltext-search` and `stats` are commands of the `simsapa` CLI (`backend_cli/src/commands/`); `index` is in both `backend_cli` and `bootstrap_cli/src/main.rs`
  - `src/update_status.rs` - The Qt-free update check behind `simsapa check-updates`, `simsapa health` and `/health`'s `updates`: `UpdateStatus` / `CliUpdate` / `DatabaseUpdate`, the npm `latest` dist-tag fetch, `cli_update_from()` / `database_update_from()` (pure), `check_updates()` (npm and releases server on two `std::thread`s), `installed_db_version()`, `releases_request_params()` (no stats, the `--channel` given else the app's release channel, read without `AppData` for `check-updates`), `resolve_release_channel()`, `command_with_channel()` (a suggested `db-upgrade` / `setup` command with the `--channel` given), `implicit_check_disabled()` (flag → `SIMSAPA_NO_UPDATE_CHECK` → the app's setting), `UpdateStatus::from_releases()` for the GUI. Never uses the embedded releases snapshot, never writes. See `docs/backend-cli-and-npm-package.md`, "Update checks"
  - `src/update_checker.rs` - Release-info fetch (`fetch_releases_info()`, `fetch_releases_info_from()`, `post_releases_request()`) and version comparison; `compatible_assets_release()` (the assets release the download URLs are built from: live releases info first, then the embedded `assets/releases-fallback.json`), called by `SuttaBridge::get_compatible_asset_*`. See `docs/releases-info-and-fallback.md`
  - `src/dictionary_catalog.rs` - The curated **Available dictionaries** catalogue, pure and network-optional: the ten-entry `CATALOGUE` (`CatalogueEntry` with separate `label` and `asset_stem` — they differ only for `nyana` / `nyanatiloka`), `PINNED_SERIES` / `FALLBACK_TAG` / `REPO`, the GitHub releases-list structs, `select_tag()` (highest tag in the pinned series; drafts, prereleases and other series ignored), `build_fallback_url()`, and `resolve_catalogue()` → `ResolvedCatalogue { repo, tag, tag_source, items }`, which never errors (any failure yields the fallback tag) and caches only a successful resolution. **Not** the app's own release lookup in `update_checker.rs` — only `to_version()` / `compare_versions()` are shared. See `docs/dictionary-import-pipeline.md` §12
  - `src/dictionary_catalog_download.rs` - Downloads one catalogue archive into the dictionaries staging folder (`staging_dir(DICTIONARY_FEATURE)`, so the existing `cleanup_staged_file` and startup sweep own it): `download_entry()` (free-space pre-check, connect timeout only, cancel flag, 100 ms throttled progress), `status_to_error()` (404 → `asset_not_found`, naming the asset and the tag), `reject_short()` (against the response's `Content-Length`, never the catalogue's approximate size) and `staged_dest()`. See `docs/dictionary-import-pipeline.md` §12
  - `src/storage_diagnostics.rs` - The user-initiated "Run Storage Diagnostics" report: storage-location facts, the `flock`/`mmap`/atomic-write/read-write probes, the index inventory, the two open sequences (today's and through the candidate fix) and the plain-language verdict. See `docs/storage-diagnostics.md`
  - `src/picker_url.rs` - The **Qt-free** file-picker URL classifier and the "File Selection Test" report builder: `classify()` (`Empty` / `LocalFile` / `Provider` / `BarePath`), `encoding_differs()`, the staging-facts collector (`collect_staging_facts` — C++ vs Rust temp roots, folder census, free space) and `run_file_selection_test()`. Being Qt-free is the point: it makes the ChromeOS branch selection unit-testable without a Chromebook. See `docs/file-selection-test.md`
  - `src/cips_parse.rs` - The CIPS (Comprehensive Index of Pāli Suttas) `general-index.csv` parser, **moved here from `bootstrap_cli/src/bootstrap/parse_cips_index.rs`** so the app can re-parse the index at runtime, not only at bootstrap. String entry point `parse_cips_index_str(csv, title_lookup)` → `CipsParseOutcome { letters, warnings }` (a path-taking `parse_cips_index()` wrapper remains for the CLI), plus `parse_csv_str()`, the two validators `validate_index()` / `validate_anchors()` and the types `SuttaSegments` / `ValidationResult` / `AnchorValidation`. All diagnostics are **returned**, never printed — the CLI is the only place that prints. The four data structs it builds (`TopicIndexRef` / `TopicIndexEntry` / `TopicIndexHeadword` / `TopicIndexLetter`) are declared **once**, in `topic_index.rs`. See [docs/cips-index-updates.md](./docs/cips-index-updates.md)
  - `src/topic_index.rs` - The in-memory topic index and its source resolution: a swappable `RwLock<Option<Arc<TopicIndex>>>` cache (every accessor clones the `Arc` out and **drops the guard** before doing any work), `ensure_topic_index_loaded()`, the seven accessors, `store_topic_index()` / `reset_topic_index()`, `topic_index_source_info()` and `topic_index_counts()`. The source is the `topic_index_data` row **only when it is strictly newer** than the embedded `assets/general-index.json` (compared against the `assets/general-index-date.txt` stamp via `app_settings::cips_general_index_date()`); every other case logs the reason and falls through to the embedded copy
  - `src/cips_update.rs` - The user-initiated CIPS index update: fetch (retry 5×, 2/4/8/16/32 s backoff, retry 5xx + 429 only, 50 MB ceiling enforced both on `Content-Length` and on the read), the plausibility gate, runtime `title_lookup` / `segments_lookup` over the Pāli `ms` suttas, both validators (advisory), the transactional store, the signed-delta summary, the `UPDATE_RUNNING` / `UPDATE_CANCELLED` process-globals and the greppable `log.txt` block
  - `src/navigation_tree.rs` (+ `navigation_tree/tests.rs`) - Read layer for the `navigation_nodes` table behind the Sutta Navigation window: one level at a time (`children_of`), the whole-tree filter with typed-reference recognition (`filter_nodes`, `ref_query_uids`) — its words are ANDed as in the Topic Index, and a word may be found in the folded `search_text` column or in the node's summary / context note (`term_match_nodes_conn`, matching `NavigationTexts::blurb_or_note_contains` after one narrow whole-tree read) — `node_by_uid`, `tree_is_available` (selects a whole row, so a table missing a later migration's column reads as unavailable), per-level `translation_counts` as indexed prefix ranges, and the `NavigationNodeView` / `NavigationMatchView` JSON shapes the window renders from, whose `blurb` / `context_note` fields are filled from `NavigationTexts` rather than from the row. Also the helpers the CLI writer shares so column and query cannot drift: `normalize_for_search`, `build_search_text`, `join_path`, `join_sort_path`, `FRAGMENT_UID_PREFIX`. Every read answers empty rather than erroring when the table is absent. The tests apply the real migration files. See [docs/sutta-navigation-tree.md](./docs/sutta-navigation-tree.md)
  - `src/navigation_texts.rs` - The summaries and context notes of the Sutta Navigation window, from the three TOML files embedded in `app_settings.rs`: the parsers shared with the CLI (`parse_node_texts` for the blurb files, `parse_context_notes` for the dated notes, `unwrap_note`, `context_note_date_defects`), `NavigationTexts` with the override → SuttaCentral resolution, the folded `summary_search` map the whole-tree filter reads (`blurb_or_note_contains`; every text the node has, whether or not the row draws it), and the `OnceLock` cache (`navigation_texts()`) built on the window's first query — never at startup. A file that fails to parse is logged and treated as empty. See [docs/sutta-navigation-tree.md §2f](./docs/sutta-navigation-tree.md)
  - `src/html_content.rs` - HTML template rendering for content display
  - `src/navigation_timeline.rs` - The Timeline page of the Sutta Navigation window, with no Qt and no HTTP: joins the dated context notes to the tree's titles (`timeline_entries_conn`), clusters and orders them (`build_timeline`), writes the period text (`period_text`), the page content (`render_timeline_html_with_intro`) and the intro with the "Development of Pāli and Sanskrit" chart, its "Open PDF" link and image `assets/images/development-of-pali-and-sanskrit.webp` (`render_timeline_intro_html`). Served by `GET /navigation_timeline`. See [docs/sutta-navigation-tree.md §2h](./docs/sutta-navigation-tree.md)
  - `src/pali_stemmer.rs` - Pali language stemming for better search
  - `src/stardict_parse.rs` - StarDict dictionary format parser
  - `src/theme_colors.rs` - Theme color management for dark/light modes
  - `src/app_settings.rs` - Application settings and configuration (incl. `SuttaLayout` / `SuttaDisplayDefaults`)
  - `src/sutta_display.rs` - per-request `SuttaDisplayOptions` + display GET-param parsing (multi-column sutta view), and `columns_can_align`, which keeps texts of different families out of the aligned view. See [docs/sutta-display-settings-and-multi-column-view.md §9](./docs/sutta-display-settings-and-multi-column-view.md)
  - `src/opentipitaka.rs` - The OpenTipitaka constants and footer markup (AI notice, licence), shared by the CST import and the reader, because `backend` does not link `tipitaka_xml_parser`
  - `src/pali_edition.rs` - The search filter that shows one Pāli edition (MS or CST) of a text that is in both, as the `pali_edition` preference says: `edition_to_hide()` (when the filter applies), the once-per-process check that the `pali_edition_twins` appdata table exists (skipped, so both editions show, when it does not), `hide_twins_sql()` (the one SQL condition, for Contains and Title Match), and `load_twins()` (read by the indexer for the `has_other_edition` field). The table is filled at CST import by `store_pali_edition_twins()` in `bootstrap_cli/src/bootstrap/tipitaka_xml.rs`. Uid Match is never filtered
  - `src/footnotes.rs` - Translator footnotes of segmented texts: the stored `sutta_comments` form (`<span class='ssp-fn' data-n data-w>`), `encode_footnotes()` / `parse_comment_value()` (plain SuttaCentral comment vs. footnotes), `insert_markers()` (word-index placement before trailing punctuation), `definitions_html()`, `footnote_id_prefix()`. See [docs/suttas-core-import.md](./docs/suttas-core-import.md) §5
  - `src/sutta_uid_renames.rs` - The `sutta_uid_renames` table's reader: `load_sutta_uid_renames()` (absent table → empty map) and `rename_ssp_sutta_href()`, used by the dhammatalks.org book link conversion
  - `src/ai_engine.rs` - Behind the `ai` feature (on for `bridges` and `backend_cli`, off for `api`): the Qt-free AI fallback engine — provider-request layer (`rig-core`), walk glue (`run_walk_blocking`, `run_single_model_walk`), batching/pacing constants — shared by the GUI's `PromptManager` and the word-selection run (see `docs/ai-model-management-and-fallback.md`)
  - `src/gloss_word_selection_run.rs` - Behind the `ai` feature: `run_word_selection()`, the Qt-free AI word-selection run over glossed paragraphs (batching, pacing, one fallback walk per batch, Lenient parse), reporting `WordSelectionRunEvent`s (`run_word_selection_with_models()` takes the models to ask in place of the Fallback sequence); `/word_selection_ws` turns them into its WebSocket protocol (see `docs/gloss-ai-word-selection.md`)
  - `src/helpers.rs` - Utility functions including Linux desktop launcher creation; also the Gloss word-processing pipeline (`extract_words_with_context`, `process_word_for_glossing`, which returns every token, then `apply_gloss_dedup` / `apply_headwords_dedup`, which leave repeats out by `GlossFormat`) and the AI word-selection layer on top of it (`normalize_gloss_context` / `gloss_context_hash` / `gloss_cache_word_key`, `strip_gloss_annotations`, `resolve_gloss_word_selection`, the shared word-selection request builder `build_word_selection_items` / `build_word_selection_payload`, `parse_word_selection_response` (lenient/strict modes), `build_gloss_session_export_json` / `parse_gloss_session_export`, `normalize_gloss_word_cache_entries`, `fill_selected_lemmas`)
  - `src/dpd_upgrade/` - The DPD-only upgrade pipeline shared by the GUI, `simsapa dpd upgrade` and `bootstrap_cli rebuild-dpd`: `mod.rs` (`run_dpd_upgrade()`, steps, errors, progress, `estimate_space()`, the `app-assets/dpd-upgrade-staging/` folder and its lock, `dpd_versions_mismatch()`), `releases.rs` (GitHub release discovery, the candidate rule), `archives.rs` (download, `.tar.xz` and `dpd/` zip extraction), `staged.rs` (the staged pages DB and staged `dpd.sqlite3`), `apply.rs` (gloss uid conversion, page replacement with FTS5 rebuild, the `dpd.sqlite3` rename), `reindex.rs` (`ANALYZE`, the `pli` dictionary index). See [docs/dpd-upgrades.md](./docs/dpd-upgrades.md) §6
  - `src/batch_progress.rs` - `BatchProgress` (progress report + cancel flag) and `Cancelled`, passed to the long batched DPD import steps
  - `src/gloss_sense_ranking.rs` - The default sense of a gloss token when no cache row, set phrase or AI decides: `rank_paragraph_default_senses()` sets `selected_index` with DPD's ranking (lookup-row tier, DB-example overlap, direct key, dictionary quality, grammar case, completeness, lower id) and fills `ProcessedWord::demoted_uids` (DPD's headword and particle filters, `dpd_filtered_headword()`), never reordering `results`. Runs per paragraph in `process_all_paragraphs` / `process_single_paragraph`, both formats. See [docs/dpd-analysis-procedure.md](./docs/dpd-analysis-procedure.md) §3 gaps 7–10
  - `src/gloss_default_senses.rs` - The built-in default senses from `assets/gloss-default-senses.json`: `default_senses()` and `built_in_default_index()`, used by `rank_paragraph_default_senses()` and by the component rows' `built_in_component_option()` in `gloss_rows.rs`. Context-free: `resolution` stays `None`. Tested against `dpd.sqlite3` by `tests/test_gloss_default_senses.rs`
  - `src/gloss_rows.rs` - The Word in Sentence gloss rows (`GlossRow`, `RowCandidate`, `Confidence` N / A / H, the legend constants): `GlossRowBuilder::paragraph_rows()` turns a paragraph's tokens and `ProcessedWord`s into one row per token with DPD's rules — grammar readings from the lookup row's triples (`inflected_readings()`, `dpd_pos_compatible()`, the headword-grammar default), `construction_text()`, `root_combo()`, `meaning_combo()`, component rows of compound / sandhi headwords (`expands_into_components()`, `breakdown_source()`) and of break-downs, the quoted-iti token row, DPD's component ranking. A `RowChooser` can fix choices (the conformance test replays DPD's). Rows go on `ParagraphProcessingResult::rows`, filled by `process_all_paragraphs` / `process_single_paragraph` in the Word in Sentence format only. `carry_over_session_choices()` moves session-only choices to a re-glossed paragraph (the Gloss tab's format switch). See [docs/dpd-analysis-procedure.md](./docs/dpd-analysis-procedure.md)
  - `src/gloss_variants.rs` - `extract_spelling_variants()`: a passage's `vā'ti//vāti` spelling alternatives → the first spelling glossed, the groups kept (`ParagraphProcessingResult::variants`; Word in Sentence only)
  - `src/gloss_word_selection_apply.rs` - `apply_word_selection_answers()`: applies parsed AI word-selection answers to an `AllParagraphsProcessingResult` for the callers without QML (CLI, `/gloss_text` AI runner) — a port of the Gloss tab's QML apply rules, which must change together (senses, break-downs, components, `ai-selected` cache rows when `write_cache`, session readings), then rebuilds the rows (`rebuild_rows_with_cache()`, also behind `SuttaBridge.refresh_gloss_paragraph_json`). See `docs/gloss-ai-word-selection.md` §10
  - `src/gloss_translation.rs` - The two-part AI translation: `build_translation_prompt()` (the `"Gloss Tab: AI Translation"` template with the passage and a Word / Grammar / Meaning table from rows or words), `parse_translation_response()` (`{"translation", "literal_translation"}`, else `invalid_response`) and `validate_translation_response_shape()` for the engine's validate hook. See `docs/gloss-ai-word-selection.md` §10
  - `src/gloss_dpd_uid.rs` - Stored DPD headword selections are numeric (`<id>/dpd`), with the lemma beside them in files: `DpdLemmaIndex` (a `dpd.sqlite3`'s `lemma_1` ↔ id), `normalize_dpd_selected_uid()` (lemma-form / lemma-only → numeric, label-mismatch report), `lemmas_for_uids()`. Used by Open JSON, `import-gloss-data` and the phrase seeder. See [docs/gloss-ai-word-selection.md](./docs/gloss-ai-word-selection.md) §1
  - `src/docx_export.rs` - Gloss and Prompts DOCX export: `gloss_export_data()` / `chat_export_data()` JSON → `word/document.xml` inside a fully code-generated OOXML package (content types, rels, `styles.xml`, `settings.xml`, `fontTable.xml`, and obfuscated `.odttf` embedded font parts — no binary template) (`generate_gloss_docx` / `generate_chat_docx`); AI-translation / assistant response text is rendered through `markdown_convert::markdown_to_docx_body`. `build_docx_package()` takes `PackageExtras` (a footnotes part, extra styles, the font set incl. Source Sans 3 and Sarabun) for the sutta page export; Gloss and Prompts pass none and are unchanged (pinned by a test)
  - `src/sutta_export.rs` - The sutta page export ("Export page as..."): `SuttaExportRequest` (the page's on-screen display state + the window's choices), the format-neutral `SuttaExportDocument` built by `build_sutta_export()` from the segment data (columns resolved as for a render with Repeat Pāli off; `Single` / `Aligned` Lines, Columns / `Unaligned` bodies; notes, comments and variants as footnotes; verse lines; references; light-theme-only colours), `sutta_export_file_names()` and `run_sutta_export()` (the document once, every format through a write callback, `{saved, failed}`). See [docs/sutta-page-export.md](./docs/sutta-page-export.md)
  - `src/sutta_export_text.rs` - The page export's HTML (own small `<style>`, fonts named), Markdown and Org-Mode writers (`sutta_export_text()`)
  - `src/sutta_export_docx.rs` - The page export's Word writer (`sutta_export_docx()`): per-text paragraph styles, the Columns table with a row per segment, real Word footnotes, Sarabun for Thai script, only the font styles in use embedded
  - `src/markdown_convert.rs` - Shared Markdown → export conversion: `parse_response()` (GFM mdast parse with `unwrap_fenced_tables` pre-processing), `inline_runs()` styled-run flattening, `node_plain_text()` fallback, and the two emitters `markdown_to_orgmode()` (Org-Mode) and `markdown_to_docx_body()` (OOXML fragments), used by `text_export.rs` and `docx_export.rs`
  - `src/export_types.rs` - shared serde structs for the Gloss and Prompts exports (`GlossExportData` with its Word in Sentence `GlossExportRow`s, `ChatExportData` / `AiResponse` …), read by `text_export.rs`, `docx_export.rs` and `anki_export.rs`
  - `src/gloss_source.rs` - `resolve_gloss_source()`: a sutta reference (`dhp23`, `sn1.71`, DPD's `UD<n>`) → the Pāli paragraphs to gloss, CST before MS (MS for a reference inside a CST range record such as `dhp21-32/pli/cst`, which cannot be narrowed), a verse inside a range record, headings and CST paragraph numbers left out; `parse_paragraph_spec()` (`1-2 4`), `is_sutta_reference()`. For `/gloss_text` and `simsapa gloss`
  - `src/gloss_ai_run.rs` - The AI part of a gloss run without Qt (behind the `ai` feature): `run_gloss_ai()` = word selection → `apply_word_selection_answers()` → two-part translation per paragraph, failures into `ai_errors`; `run_gloss_ai_for_api()` is the `/gloss_text` `GlossAiRunner`; `GlossAiOptions::models` (the CLI's `--model-name`) replaces the Fallback sequence through `ai_engine::walk_settings_for()`
  - `src/gloss_export_builder.rs` - `GlossExportData` and the gloss session JSON built from an `AllParagraphsProcessingResult` (for the CLI and `/gloss_text`); `build_export_paragraph()` also builds the Gloss tab's export paragraphs; the session JSON is the Rust twin of `GlossTab.session_data_json()`. Held by `backend/tests/test_gloss_export_contract.rs` and `backend/tests/data/gloss_export_contract/`
  - `src/text_export.rs` - Gloss and Prompts text exports (HTML / Markdown / Org-Mode) generated from the export JSON so the formatting is unit-tested in Rust: `gloss_export` / `gloss_export_document` / `gloss_paragraph_export` / `chat_export` / `chat_message_export`; a gloss in the Word in Sentence format is written in DPD's analysis-report layout, with the Conf. column and legend
- `backend/tests/` - Rust backend unit + integration tests (the tree above lists a sample). Gloss word selection: `test_gloss_word_resolution.rs` (resolution chain + precedence + the bootstrap built-in-import hash-parity test), `test_gloss_session_export.rs` (JSON export → strict-precedence import → re-annotation round-trip). Sutta page export: `test_sutta_page_export.rs` (the export document against the dist database in every layout, every writer's note markers resolving).

#### `/bridges/` - Rust-C++ Bridge Layer

**Primary Purpose:** CXX-Qt bindings connecting Rust backend to C++ frontend

```
├── bridges
│   ├── src
│   │   ├── api.rs
│   │   ├── asset_manager.rs
│   │   ├── lib.rs
│   │   ├── prompt_manager.rs
│   │   ├── storage_manager.rs
│   │   └── sutta_bridge.rs
│   ├── build.rs
│   └── Cargo.toml
```

- **Entry Point:** `src/lib.rs` - Bridge module declarations
- **Key Modules:**
  - `src/api.rs` - The GUI's localhost API server: `start_webserver()` calls `simsapa_api::build_rocket()` (the shared data routes, see `/api/`) and mounts on top the routes only the GUI can serve: the GUI-driving routes (window callbacks, clipboard, external URL, `/app-assets-list`), the AI routes (`GET /word_selection_ws`, `POST /set_ai_provider_key`, `GET /ai_provider_key`, see `docs/simsapa-cli-and-localhost-api.md` §16) and the static-asset routes with the `include_dir!` of `assets/` (`/assets/…`, `/favicon.ico`, `/get_pdf_viewer/…`, `/book_resources/…`, `/dict_resources/…`)
  - `src/sutta_bridge.rs` - Sutta (Buddhist text) related bridge functions (incl. the grouped DPD lookup `dpd_lookup_grouped_json_async` and `process_all_paragraphs` wrappers)
  - `src/asset_manager.rs` - Asset and resource management bridge
  - `src/dpd_upgrade_manager.rs` - Bridge of the startup DPD upgrade window: `start()` reads the `auto_start_dpd_upgrade.txt` tag, looks the release up again and runs `dpd_upgrade::marker::run_for_marker()` on a worker thread; progress / completed / failed through `queue_or_log()`, `cancel()`. Uses no `SuttaBridge`, so the in-memory `dpd_res` copy is never loaded before the swap. See [docs/dpd-upgrades.md](./docs/dpd-upgrades.md) §7.2
  - `src/storage_manager.rs` - Storage path and file management bridge. Beyond `get_app_data_storage_paths_json()` / `save_storage_path()` (which now returns a **verified** `bool`), it exposes the relocated-storage-recovery surface: `storage_path_state()` / `recorded_storage_path()` (the four-state predicate), `find_storage_candidates_json()` (the tier-1 scan), and the async tier-2 pair `probe_storage_candidate(path, request_id)` → `probeCompleted(path, request_id, result_json)` with `cancel_storage_probes()`. See `docs/relocated-storage-recovery.md`
  - `src/prompt_manager.rs` - AI prompt management bridge (Qt signal / `CancelState` wrappers around `simsapa_backend::ai_engine`)

#### `/bootstrap_cli/` - Bootstrap and maintainer Command Line Interface

**Primary Purpose:** CLI tool for backend functionality

```
├── bootstrap_cli
│   ├── src
│   │   ├── bootstrap
│   │   ├── gloss_agent_check.rs
│   │   ├── gloss_corpus_explore.rs
│   │   ├── gloss_ngrams.rs
│   │   ├── import_gloss_data.rs
│   │   ├── main.rs
│   │   ├── update_provider_models.rs
│   │   └── update_releases_fallback.rs
│   └── Cargo.toml
```

- `src/main.rs` - CLI entry point (clap subcommands) using the backend library
- `src/bootstrap/` - The `bootstrap` subcommand: builds the shipped databases (suttacentral, DPD, DPPN, chanting practice, library imports, …), seeds `gloss_phrase_selections`, and imports the `gloss-data-cache/` data bank as `built-in-*` gloss cache rows before `appdata.tar.bz2` is created (`bootstrap/mod.rs`; `--skip-archives` leaves out every `.tar.bz2` and the `VACUUM` of each database (it only shrinks the files for their archives), for a faster work-in-progress run: the dist databases still get their FTS check and `ANALYZE`, the per-language index folders are still removed, and the run ends with a warning that it is not a release; the command's options reach `bootstrap()` as `BootstrapOptions`; `--limit` sets the flag behind `skip_under_limit()`, which lets a step skip a text whose source record the limit left out (with a warning) where a full run fails, and the limited DPD migration deletes the `bold_definitions` rows past the limit; the gate checks top-level JSONs plus `human-checked/` and `agent-checked/`). Each shipped DB is created **explicitly** here — `AppdataBootstrap::run()` for `appdata.sqlite3`, `init_dictionaries_db()` for `dictionaries.sqlite3` (runs `DICTIONARIES_MIGRATIONS` right after `clean_and_create_folders()`, before anything opens the file), `prepare_dpd_output()` + in-place `import_migrate_dpd()` for `dpd.sqlite3` (the copy is at its final path before `init_app_data()` opens it: the pools keep the inode they opened, so a rename over it leaves every later read on the replaced file; it is also switched from the upstream WAL mode to `journal_mode = DELETE` there, while nothing has it open, and every archive function calls `ensure_archivable_db()`, which refuses a WAL-mode file, because a checkpoint from a pooled connection otherwise changes the file under `tar` — see [docs/dpd-upgrades.md](./docs/dpd-upgrades.md) §2); the runtime deliberately refuses to fabricate a missing dictionaries DB, so the bootstrap must. `bootstrap()` resolves `bootstrap_assets_dir` (and hence `SIMSAPA_DIR`) to an **absolute** path, because a relative `SIMSAPA_DIR` is resolved against the *executable* directory (`bootstrap_cli/target/debug/`) for portable installs. See [docs/database-migrations.md](./docs/database-migrations.md) §6 and [docs/windows-portable-install.md](./docs/windows-portable-install.md).
- `src/import_gloss_data.rs` - `import-gloss-data <appdata.sqlite3> [DIR_OR_FILES]`: scans exported gloss session JSONs (top level + `human-checked/` + `agent-checked/`; otherwise non-recursive, so `candidates/` and `agent-answers/` are skipped), skips `confidence: "review"` entries, dedupes with human-over-agent precedence, validates uids via `AppData::resolve_word_uid`, imports rows as `built-in-human-checked` / `built-in-agent-checked`, and prints coverage + phrase-candidate + phrase-vs-row-conflict reports. Also invoked from the bootstrap. Also `seed_gloss_phrases()`, the `seed-gloss-phrases <appdata.sqlite3>` command: the bootstrap's phrase seeder on a given appdata, uids resolved against the DPD of `SIMSAPA_DIR`, so `gloss_phrase_selections` mirrors `assets/gloss-phrase-selections.json`.
- `src/gloss_agent_check.rs` - `gloss-agent-check {prepare|apply|status}`: the agent-review stage of the gloss data bank — emit the word-selection payload for a candidate file, strict-validate the agent's answers file and write the `agent-checked/` session, list pipeline status. Driven by the `/gloss-agent-check` project skill (`.claude/skills/gloss-agent-check/SKILL.md`). Full design: [docs/gloss-ai-word-selection.md](./docs/gloss-ai-word-selection.md) §7.
- `src/bootstrap/source_paths.rs` - Every bootstrap input's path under `bootstrap-assets-resources/`, as constants (plus helpers like `cst_toc_dir()` for paths inside a source folder, and `bootstrap_assets_dir_from_crate()` for tests and CLI defaults). The one place these paths are written: the import steps, the CLI subcommands that re-run one step, the preflight and the real-checkout tests all build from them
- `src/bootstrap/preflight.rs` - The `bootstrap` preflight, run by `bootstrap()` **before** `.env` is written and `clean_and_create_folders()` empties `dist/`: `bootstrap_sources()` lists every input under `bootstrap-assets-resources/` that the steps selected by `--skip-appdata` / `--skip-dpd` / `--skip-languages` / `--only-languages` read, each *required* (its step stops the bootstrap without it) or *optional* (its step warns and skips), and `run_preflight()` also connects to the SuttaCentral ArangoDB (needed by the en/pli import, the SC navigation spine and the language imports). Every problem is reported in one error; missing optional sources are logged as warnings up front. A new import that reads a source must add it to `bootstrap_sources()`
- `src/bootstrap/parse_cips_index.rs` - Reduced to `parse_cips_to_json()`, the only part of the CIPS path that touches files or prints: it calls `simsapa_backend::cips_parse::parse_cips_index()`, prints the returned warnings and both validators' output, and writes the JSON plus its `<stem>-date.txt` source-date stamp. Driven by `bootstrap_cli/src/main.rs`'s `parse-cips-index` subcommand (`make parse-cips`), which builds the `title_lookup` / `segments_lookup` closures from the database
- `src/bootstrap/navigation_tree/` - Builds the `navigation_nodes` tree at bootstrap, and on an existing database through the `build-navigation-tree` command: `mod.rs` (the shared flatten-and-write pass that derives `path`, `sort_path`, `search_text` and `has_children`, per-spine replace, `validate_node_text_keys` reporting a key of the two hand-written texts files that names no node, the closing `ANALYZE`), `blurb_export.rs` (regenerates `assets/navigation-blurb-suttacentral.toml` on every SC spine build: the skip lists and the re-keying table as fixed data, deterministic output, an atomic write), `sc_spine.rs` (Sutta / Vinaya / Abhidhamma from the local `sc-data` checkout, Theravāda Pāli scope only, titles from ArangoDB's `names`, single-member grouping levels collapsed, textless Pātimokkha leaves redirected through `parallels.json`), `cst_spine.rs` (Aṭṭhakathā / Ṭīkā / Añña from the tipitaka.org toc files), `coverage_report.rs` (every figure a count). The two spines are written independently and are never reconciled. See [docs/sutta-navigation-tree.md](./docs/sutta-navigation-tree.md)
- `src/bootstrap/cst_coverage.rs` - **`VERIFIED_CST_FILES`** — the hand-maintained list of CST source files whose `tipitaka-xml-parser` output a human has verified, and the only files that may contribute sutta-fragment records; it cannot be computed from `fragments.sqlite3` — plus the per-file coverage class applied within that list and `split_rows_into_divisions()`, which cuts a file's `cst_segments` rows at the toc's divisions for `tipitaka_xml.rs`. The `import-cst` command re-runs that import on an existing database and must be followed by `build-navigation-tree` and `index rebuild --area suttas --lang pli` and `--lang en`
- `src/bootstrap/tipitaka_xml.rs` - The CST import: every record is segmented Bilara JSON from the OpenTipitaka export in `fragments.sqlite3` (`cst_texts` for mapped fragments, `cst_segments` otherwise), with one `<base>/en/opentipitaka` record per Pāli record and the notes in `sutta_variants`. Missing input is an error, with no fallback to the XML. At the end it fills `pali_edition_twins` and copies `cst_commentaries` (the rows of verified files, `store_commentary_table()`). See [docs/sutta-navigation-tree.md §3.5](./docs/sutta-navigation-tree.md)
- `src/bootstrap/suttas_core.rs` - The suttas-core import (`SuttasCoreImporter`, run after the dhammatalks.org import and before the navigation-tree builds): `SuttasCoreDb` (read-only), `build_record()` (template-ordered `content_json`, `content_plain` without notes, copyright, `source_info = "suttas-core <date>"`, footnotes in the stored form), the data-driven `decide()` / `replace_label()` for every label except `than`, and `import_thanissaro()` (delete mapped dhammatalks.org records, then insert, write `sutta_uid_renames`, rewrite links in kept records). See [docs/suttas-core-import.md](./docs/suttas-core-import.md)
- `src/bootstrap/segment_files.rs` - The Munindo, Nyanadipa and SuttaCentral-HTML Dhammapada segment files (`bilara/<sutta_id>.json`, `bilara/footnotes.json`, `dhammapada-suttacentral/bilara/<translator>/`), `SourceKind` per translator: types and readers, suttas-core-compatible `hash()` / `text_hash()` / `id_list_hash()`, `normalized_source_text()`, the six checks of the `check-segment-files <source folder>` subcommand (`check_source_folder()`), and the shared import (`build_segmented_record()`, `import_source_folder()`). See [docs/munindo-nyanadipa-segmentation.md](./docs/munindo-nyanadipa-segmentation.md)
- `src/bootstrap/dhammapada_munindo.rs`, `src/bootstrap/nyanadipa.rs` - `DhammapadaMunindoImporter` / `NyanadipaImporter`: wrappers over `import_source_folder()` for `dhammapada-munindo/bilara/` and `nyanadipa-translations/bilara/` (both required)
- `src/bootstrap/dhammapada_suttacentral.rs` - `DhammapadaSuttaCentralImporter`: Ānandajoti's, Buddharakkhita's and Feldmeier's Dhammapada from `dhammapada-suttacentral/bilara/<translator>/` (required), replacing the text of SuttaCentral's HTML records in place (`replace_suttacentral_record()` in `segment_files.rs`). The files are drafted by `bootstrap-assets-resources/dhammapada-suttacentral/tools/draft_segment_files.py` with hand placements in `tools/placements.json`
- `src/bootstrap/anandajoti_epub/` - The epub code the two Ānandajoti imports share: `epub.rs` (`EpubFiles` zip or folder reading, OPF spine, NCX, SHA-256), `source.rs` (the block stream of a content file, notes files and note parsing), `page.rs` (`split_page_marker()`, the `Writer` for inline text and notes driven by a per-book `ClassMap`, `frame()`), `report.rs` (the defect report), `import.rs` (`CopiedColumns` from the `.att/en/opentipitaka` row, `page_plain_text()`, the epub SHA-256 warning). See `docs/jataka-commentary-anandajoti.md` §8
- `src/bootstrap/dhammapada_commentary_anandajoti/` - Ānandajoti's *Dhamma Verses Commentary* as `dhp<range>.att/en/anandajoti` pages: `extract.rs` (vagga / story / sub-story structure by heading order, notes, the defect checks and report), `page.rs` (the page HTML, anchors, class mapping), `import.rs` (`DhammapadaCommentaryAnandajotiImporter`). The `dhammapada-commentary-extract` subcommand writes the pages, `manifest.json` and `extract-report.txt` to `bootstrap-assets-resources/dhammapada-commentary-anandajoti/`, which the bootstrap imports. See `docs/dhammapada-commentary-anandajoti.md`
- `src/bootstrap/jataka_commentary_anandajoti/` - Ānandajoti's *The Birth Stories (Jātakatthavaṇṇanā)* as `ja<N>.att/en/anandajoti` pages: `extract.rs` (Nipāta / Jātaka / section structure from one heading-ordered stream, verses, notes, the defect checks), `page.rs` (the page HTML, anchors, class mapping), `import.rs` (`JatakaCommentaryAnandajotiImporter`). The `jataka-commentary-extract` subcommand writes `ja<N>.html` per Jātaka, `manifest.json` and `extract-report.txt` to `bootstrap-assets-resources/jataka-commentary-anandajoti/`, which the bootstrap imports. See `docs/jataka-commentary-anandajoti.md`
- `src/bootstrap/dhammapada_tipitaka.rs` - Daw Mya Tin's tipitaka.net Dhammapada pages, imported as commentary `dhp<range>.att/en/daw` from the exported DB's legacy `dhp<range>/en/daw` uids, with `CopiedColumns` and the `…/pli/ms` vagga title
- `src/bootstrap/helpers.rs` - Shared importer helpers, including the Dhammapada verse groups: `dhp_verse_group_ranges()` / `apply_dhp_verse_ranges()` (used by the SuttaCentral, suttas-core and Munindo imports), `dhp_chapter_number()`, `range_title_key()`
- `src/bootstrap/thai_tipitaka.rs` - The Thai Tipiṭaka bundle step: reads `thai-tipitaka-aligned.sqlite3` (from the separate `thai-tipitaka-parser` tool; accepted collections only), renders the Siam Rath, Royal, MCU and Mahamakut records (`render_html()`, `siam-<n>` anchors, endnotes), merges the Mahamakut commentary sections into one record per CST aṭṭhakathā unit (`build_commentary_records()`, `mn1.att/th/mbu`, units from `tipitaka_xml::att_units()`), writes `suttas_bundle_thai_tipitaka.sqlite3`, its index folders, sidecar and archive. See `docs/thai-tipitaka-bundle.md`.
- `src/bootstrap/thanissaro_uid_map.rs` - Pure old-to-new uid map for Ṭhānissaro (override → raw match → range containment → single-poem chapter → split page), loading `assets/thanissaro-uid-overrides.toml`
- `src/bootstrap/thanissaro_intro.rs` - Cuts Ṭhānissaro's introduction out of a dhammatalks.org record by suttas-core's own rule (stored in `suttas.description`)
- `src/bootstrap/footnote_sutta_links.rs` - `link_sutta_refs()` (case-sensitive references in note HTML → `ssp://suttas/…` links) and `SuttaRefResolver`
- `src/survey_suttas_core.rs` - The `survey-suttas-core` subcommand: a read-only JSON report of the differences between the dhammatalks.org / SuttaCentral records and suttas-core, run against an appdata built without the suttas-core step
- `src/gloss_corpus_explore.rs` - `gloss-corpus-explore`: read-only nikāya-scoped frequency + n-gram scan of the sutta corpus → candidate gloss session JSONs (paragraphs verbatim from `content_json`, `words_data` pre-computed, `source_uid` attribute) + a frequency/coverage report, for curation in the Gloss UI via Open JSON
- `src/gloss_ngrams.rs` - Shared n-gram helpers for the above (`ngrams_containing`, `PhraseCandidateCollector`, `NgramCounter`)
- `src/update_provider_models.rs`, `src/update_releases_fallback.rs` - Refresh the embedded `assets/providers.json` / `assets/releases-fallback.json` snapshots

#### `/api/` - Shared localhost API routes (`simsapa_api`)

**Primary Purpose:** the Qt-free data routes of the localhost HTTP API, served by both the GUI (`bridges/src/api.rs`) and `simsapa serve`. No `rig-core`, `rocket_ws` or `include_dir`; builds without Qt. See [docs/backend-cli-and-npm-package.md](./docs/backend-cli-and-npm-package.md) and [docs/simsapa-cli-and-localhost-api.md](./docs/simsapa-cli-and-localhost-api.md).

- `src/lib.rs` - The route inventory (doc comment: every route of the GUI's server, shared / GUI / AI / asset), `ApiConfig` (bind address, port, `mount_shutdown`; `ApiConfig::loopback()` for the GUI), `shared_routes()`, `build_rocket()` (mounts the shared routes, 2 MiB `string` limit, CORS, manages `Arc<DbManager>`), `APP_GLOBALS_API`
- `src/helpers.rs` - Shared helpers and response types: `parse_search_mode` / `parse_search_area`, `build_search_params`, `run_search` (lazy mode-gated searcher init), `run_suttas_search`, the UID-fallback chains, `HealthInfo` / `health_info()`
- `src/update_cache.rs` - The `updates` field of `/health`: the process's last update-check result (`set_update_status`, `init_update_status`, `current_update_status`; `/health` only reads it) and `spawn_background_update_check()`, `simsapa serve`'s one check per start on a `std::thread`. The GUI's server is fed from `SuttaBridge::check_for_updates()` and makes no request. See [docs/localhost-api-implementation.md](./docs/localhost-api-implementation.md)
- `src/routes/` - `dpd_res.rs` (`GET /dpd_res/<path..>`: the DPD page files from the `dpd_res` table of `dpd.sqlite3`, served from the process-wide `DPD_RES_CACHE`), `search.rs` (search routes, completion lists, `/reference_search`), `words.rs` (`/words/<uid>`, `/word.json`, `/word_html`), `suttas.rs` (`/sutta_html`, `/sutta.json`, `/sutta_bilara.json`, `/sutta_content_block`, `/translations_for_sutta`, `/save_sutta_display_settings`, book pages, `/navigation_timeline`), `gloss.rs` (`/gloss_text`, `/lookup_forms`), `misc.rs` (`/`, `/logger`, `/health`, `/shutdown`)

#### `/backend_cli/` - The `simsapa` CLI (`simsapa_backend_cli`)

**Primary Purpose:** the public, Qt-free command-line program published to npm as `@simsapa/cli`. Backend with `default-features = false` (no `audio`). See [docs/backend-cli-and-npm-package.md](./docs/backend-cli-and-npm-package.md).

- `src/main.rs` - clap commands, the read-only vs writing preamble choice, the musl `mimalloc` allocator
- `src/startup.rs` - `--simsapa-dir`, logging, `run_headless_preamble()` (mirrors `cpp/gui.cpp`'s startup; `Full` / `ReadOnly` modes), the exit-2 "not set up" check
- `src/in_use.rs` - In-use detection (`api-port.txt` + `GET /health`, pure `decide()`) and the `cli-write.lock` write lock
- `src/setup.rs` - `simsapa setup`: the second implementation of the GUI's first-run download (`DownloadAppdataWindow.qml` + `bridges/src/asset_manager.rs`); change both together. `lookup_release()`: the live releases answer, else the embedded snapshot, never the snapshot with `--channel`. Also the GUI's upgrade of an incompatible database in one run (`detect_incompatible_databases()`, then the functions shared with `db_upgrade.rs`: `open_installed_databases()`, `installed_languages_for_download()`, `replace_databases()` — export to `import-me/`, `write_upgrade_marker_files()`, delete — `install_release()`, `finish_install()`, `confirm()`); `startup::check_db_compatible()` makes the other commands warn (read-only, `serve`) or refuse (`import`, `index`)
- `src/db_upgrade.rs` - `simsapa db-upgrade`: installs a newer **compatible** database release, the CLI copy of the GUI's "Database Update Available → Yes" (`prepare_for_database_upgrade()`, `UpdateNotificationDialog.qml`; change both together). Pure `decide_db_upgrade()`; live releases lookup (`--channel`, else `RELEASE_CHANNEL`, else the setting), the bundled list only for a newer release and never with `--channel`; then `setup.rs`'s shared export → delete → download → import
- `src/commands/` - One module per command: `dpd` (`simsapa dpd check` / `dpd upgrade`, over `backend::dpd_upgrade`), `search`, `query` (+ `fulltext-search`), `word`, `sutta`, `gloss` (+ `lookup`), `import`, `index`, `serve` (one background update check per start), `stats`, `paths`, `app_assets` (`simsapa app-assets`: sizes of the app-assets folder; `--remove` deletes it after confirmation, under the write lock, no preamble), `health` (inline update check, `updates_line()`), `check_updates` (`simsapa check-updates`: no preamble, no lock, exit 1 via `CliError::reported` when a part is `unknown`; `--channel` and the `ReleaseChannelArg` that `db-upgrade` shares), `install_skill` (`simsapa install-skill`: writes the embedded `backend_cli/skills/{simsapa,gloss-pali-passage}/SKILL.md` to the Claude Code / OpenCode / Pi skill folders, global or local, plus OpenCode slash-command files (`commands/<name>.md`); no preamble; see `docs/backend-cli-and-npm-package.md`), `docs` (prints or saves the `include_str!`'d `docs/simsapa-cli-and-localhost-api.md`; its test rejects repo references in that doc)
- `src/output.rs` - `out!` / `outln!`, `print_json`, and the test that rejects `print!`-family macros in `backend_cli/`, `api/` and `backend/`
- `src/exit.rs` - Exit codes and `finish()` (`--json` errors as `{"error": …}`; nothing for `CliError::reported`, whose command printed its own result); `src/cancel.rs` - the Ctrl-C cancel flag
- `tests/` - Integration tests: `route_parity.rs` (each `--json` output byte-equal to its route's body), `read_only_commands.rs`, `write_commands.rs`, `serve.rs` (incl. `/health` `updates` while the check hangs), `setup.rs` (download/extract/cleanup against a local listener), `check_updates.rs` (`check-updates` and `health`'s update line against a local listener), `db_upgrade.rs` (refusal and no-op paths in temporary folders), `cli_skeleton.rs`. Helpers that spawn `health` / `serve` set `SIMSAPA_NO_UPDATE_CHECK=1`

#### `/npm/` - The `@simsapa/cli` npm packages

- `cli/` - `@simsapa/cli`: `bin/simsapa.js` (dependency-free launcher: platform → package, `spawnSync`, exit status / signal forwarding), `bin/simsapa.test.js` (jest), `README.md` (the npmjs.com page)
- `cli-linux-x64/`, `cli-linux-arm64/`, `cli-darwin-arm64/`, `cli-win32-x64/` - One `package.json` each (`os` / `cpu`); the binary is copied into `bin/` at pack time by `scripts/npm-pack.sh` (`make npm-packages`)

#### `/cpp/` - C++ Layer

**Primary Purpose:** Qt6 application framework and window management

```
├── cpp
│   ├── download_appdata_window.cpp
│   ├── download_appdata_window.h
│   ├── errors.cpp
│   ├── errors.h
│   ├── gui.cpp
│   ├── gui.h
│   ├── main.cpp
│   ├── search_index_rebuild_window.cpp
│   ├── search_index_rebuild_window.h
│   ├── sutta_search_window.cpp
│   ├── sutta_search_window.h
│   ├── system_palette.cpp
│   ├── system_palette.h
│   ├── utils.cpp
│   ├── utils.h
│   ├── window_manager.cpp
│   └── window_manager.h
```

- **Entry Point:** `main.cpp:6` - `start()` function called from `main()`
- **Key Components:**
  - `gui.cpp/.h` - Main GUI initialization and callbacks; owns the global-hotkey lifecycle (`init_global_hotkey_manager`, `reregister_global_hotkeys_c`, aboutToQuit cleanup)
  - `window_manager.cpp/.h` - Multiple window management system. **Three lifecycle families, needing different code (the third is the one kept window, `SuttaNavigationWindow`, §5d) — read [docs/window-lifecycle-and-reuse.md](./docs/window-lifecycle-and-reuse.md) §0 before adding a window, and §7 as the checklist.** (1) **Pooled**, `SuttaSearchWindow` only: closing merely *hides* it and it stays in its list so the next open can revive it instead of loading another `QQmlApplicationEngine`, so `window_is_open()` (the root's `visible` property), not list membership, distinguishes open from pooled; `create_sutta_search_window()` revives the newest pooled window (`clear_all_tabs()`, keep the `window_id`, move to the end of the list, `show_and_activate_window()`); the `window_id`-less dispatch fallbacks must use `last_open_sutta_search_window()` / `first_open_sutta_search_window()`, never bare `last()`/`first()`, or they re-show a window the user closed, and session save (`gui.cpp` `aboutToQuit`) filters on `visible` for the same reason. (2) **Single-instance, destroyed on close** — the eight secondary windows (Topic Index, Library, Reference Search, Sutta Languages, Dictionaries, Search Index Rebuild, Chanting Practice, Chanting Review): `create_*_window()` uses the shared `reuse_or_evict<T>()` template whose predicate is **`m_root != nullptr`** (never `visible`), evicting a null-`m_root` wrapper from a failed engine load rather than skipping it, re-applying constructor parameters via `apply_window_properties(…)`, and showing through `show_and_activate_window()`. The close route is QML `onClosing` → `SuttaBridge.notify_window_closed(type)` → `ffi::callback_window_closed` → `WindowManager::on_window_closed()` → **`deleteLater()`, never a direct `delete`**. `~WindowManager()` is deliberately empty (unreachable dead code)
  - `sutta_search_window.cpp/.h` - Sutta search interface
  - `sutta_navigation_window.cpp/.h` - Wrapper for `SuttaNavigationWindow.qml`. Held in `WindowManager::sutta_navigation_windows` and reused through `create_sutta_navigation_window()`; it has no branch in `on_window_closed()` because it is never destroyed
  - `download_appdata_window.cpp/.h` - Data download interface. Takes a `QVariantMap` of **initial** properties applied with `setInitialProperties()` before `load()`, because `skip_auto_start_download` must be in place before `Component.onCompleted` consumes the `auto_start_download.txt` marker
  - `dpd_upgrade_window.cpp/.h` - Host for `DpdUpgradeWindow.qml`, opened by `gui.cpp` in place of the main app when `peek_auto_start_dpd_upgrade_c()` finds the marker (modelled on `download_appdata_window.*`; `WindowManager::create_dpd_upgrade_window()`). See [docs/dpd-upgrades.md](./docs/dpd-upgrades.md) §7.2
  - `search_index_rebuild_window.cpp/.h` - Wrapper for `SearchIndexRebuildWindow.qml` (guarded `m_root`), created by `WindowManager::create_search_index_rebuild_window()`, whose reuse path calls the QML `start_rebuild_if_idle()`; type string `search_index_rebuild` in `on_window_closed()`. Opened through `callback_open_search_index_rebuild_window()` in `gui.cpp`
  - `storage_recovery_window.cpp/.h` - Host for `StorageRecoveryWindow.qml`, the startup recovery flow shown when the recorded storage path is unreachable or empty (created through `WindowManager::create_storage_recovery_window()`). See [docs/relocated-storage-recovery.md](./docs/relocated-storage-recovery.md)
  - `system_palette.cpp/.h` - System theme integration
  - `utils.cpp/.h` - Storage paths, APK/qrc asset copying, `content://` URI copying, and the Android JNI accessors: `get_status_bar_height()` (informational only — Qt supplies layout insets), plus `get_android_package_name()` / `get_installer_package_name()`, which back `SuttaBridge.is_installed_from_play_store()` and `get_play_store_url()`. Those decide whether the in-app update notice may show an off-Play download link — a Play-installed copy is sent to its Play listing instead. See [docs/android-beta-distribution-and-play-policy.md](./docs/android-beta-distribution-and-play-policy.md).
  - `errors.cpp/.h` - Custom exception handling
  - `global_hotkey_manager.cpp/.h`, `global_hotkey_x11.cpp` - Cross-platform OS-level global hotkey manager (`Ctrl+C+C` double-tap state machine, `hotkeyActivated(int)` signal). Linux X11 backend uses `XRecord` on a worker QThread. Windows/macOS backends are stubs pending tasks 5/6. Settings: `backend/src/global_hotkeys.rs`; QML bridge: `bridges/src/global_hotkey_manager.rs`; UI: `bridges/assets/qml/GlobalHotkeysSection.qml` and `GlobalHotkeysWaylandNote.qml`. End-user docs: `docs/global-hotkeys.md`.

#### `/src-ts/` - TypeScript Source

**Primary Purpose:** TypeScript source that builds to `assets/js/simsapa.min.js` and `assets/js/timeline.min.js`

```
├── src-ts
│   ├── anchor_jump.ts (+ .test.ts)
│   ├── column_bar.ts (+ .test.ts)
│   ├── confirm_modal.ts (+ .test.ts)
│   ├── content_reload.ts (+ .test.ts)
│   ├── display_settings.ts (+ .test.ts)
│   ├── find.ts (+ .test.ts)
│   ├── footnote_bottom_bar.ts
│   ├── footnote_modal.ts
│   ├── helpers.ts
│   ├── index.d.ts
│   ├── invalid_link_modal.ts
│   ├── pali_word.ts (+ .test.ts)
│   ├── sbs_blocks.ts (+ .test.ts)
│   ├── simsapa.ts
│   ├── test-setup.ts
│   ├── timeline.ts
│   ├── timeline_layout.ts (+ .test.ts)
│   ├── tsconfig.json
│   └── viewport_nudge.ts (+ .test.ts)  # open investigation, see docs/mobile-stuck-bottom-bar-investigation.md
```

- **Entry Points:** `simsapa.ts`, loaded by every page, and `timeline.ts`, loaded by the Timeline page only
- **Build Process:** `npx webpack` → `assets/js/simsapa.min.js` and `assets/js/timeline.min.js`
- **Tests:** `npx jest` (ts-jest + jsdom, `*.test.ts`)
- `helpers.ts` - TypeScript utility functions
- `find.ts` - in-page find bar (punctuation-tolerant matching)
- `pali_word.ts` - word boundaries for the dictionary lookup on a tap or double-click (`window.ssp_word_at_offset`, `window.ssp_expand_selection_to_word`, used by `assets/js/suttas.js` and `dictionary.js`): a word continues across quote marks into an iti-sandhi `ti` / `nti` (`lābhanānattan”ti`), which the browser's own word selection splits; and `source_uid_of_node()` / `selection_source_uid()` (`window.ssp_source_uid_of_node`), the record a selection is in (column `data-uid`, else `SUTTA_UID`), sent with `/summary_query` and `/sutta_menu_action` so the backend romanizes a Siam Rath (`/pli/siam`) selection
- `anchor_jump.ts` - paragraph jumps from a segment id (`dn33:1.11.0`, Topic Index links): the candidate walk with its deliberate stopping rule, the landing highlight, and the fallback / give-up in-page notice (see [docs/sutta-display-settings-and-multi-column-view.md](./docs/sutta-display-settings-and-multi-column-view.md) §8)
- `display_settings.ts` / `content_reload.ts` / `column_bar.ts` / `sbs_blocks.ts` - in-page sutta display settings panel, content-block re-render + re-init contract, bottom column bar, and block-fallback scrollable-column pane sizing (see [docs/sutta-display-settings-and-multi-column-view.md](./docs/sutta-display-settings-and-multi-column-view.md))
- `timeline.ts` / `timeline_layout.ts` - the Timeline page: `timeline.ts` spaces the cluster blocks and draws the axis with d3; `timeline_layout.ts` is the layout arithmetic, which never imports d3 so that jest can load it (see [docs/sutta-navigation-tree.md §2h](./docs/sutta-navigation-tree.md))
- `tsconfig.json` - TypeScript configuration

#### Root Configuration Files

```
├── AGENTS.md
├── CMakeLists.txt
├── Makefile
├── package.json
├── PROJECT_MAP.md
├── README.md
└── webpack.config.js
```

- `CMakeLists.txt` - Main CMake build configuration
- `Makefile` - Build shortcuts and common commands
- `package.json` & `webpack.config.js` - TypeScript/JavaScript build setup
- `build-appimage.sh` - Linux AppImage build script
- `build-macos.sh` - macOS .app bundle and DMG build script (`LSMinimumSystemVersion` is read from `CMAKE_OSX_DEPLOYMENT_TARGET` in `CMakeLists.txt`). `code_sign()` ad-hoc signs the bundle after `macdeployqt` (or with `APPLE_SIGNING_IDENTITY`) and fails the build if `codesign --verify --deep --strict` fails; `verify_dmg_app()` verifies the app copy inside the finished DMG. See [docs/macos-unsigned-distribution.md](./docs/macos-unsigned-distribution.md)
- `build-windows.ps1` - Windows installer build script (PowerShell)
- `build-android.sh` - Signed multi-ABI Android AAB/APK build script
  (`make android-aab` / `android-apk`). Pre-flights the Qt-for-Android kits and
  Rust targets per ABI, configures with the primary ABI's `qt-cmake` +
  `-DQT_ANDROID_ABIS`, signs via `QT_ANDROID_SIGN_AAB` and the
  `QT_ANDROID_KEYSTORE_*` env vars sourced from `android/signing.env`, then
  verifies the ABIs present in the artifact. See
  [docs/android-multi-abi-and-chromeos.md](./docs/android-multi-abi-and-chromeos.md).
  Uses the patched Qt kit `../qt-<QT_ANDROID>-thai-fix` by default
  (`QT_ANDROID_ROOT`; a stock kit only with `SIMSAPA_ALLOW_STOCK_QT=1`), stops
  on a build dir configured with another kit, and runs the patched-Qt verify
  gate on the package. See [docs/qt-android-patched-kit.md](./docs/qt-android-patched-kit.md).
- `scripts/qt-patched-kit/` - Builds and checks the patched Qt for Android kit:
  `env.sh` (shared settings), `prepare-src.sh` (pristine qtbase + `git am`
  of `android/qt-patches/` in `../qt-work/qtbase-src`), `build-kit.sh`
  (per-ABI qtbase build of the jar and the platform plugin, kit copy, swap,
  manifest; `make android-qt-kit`), `relocate-kit.sh`, `verify-package.sh`
  (the verify gate: dex classes, marker, per-ABI plugin checksums, fix call
  sites).
- `simsapa-installer.iss` - Inno Setup installer configuration for Windows
- `WINDOWS_QUICK_START.md` - Quick reference for Windows builds
- `WINDOWS_BUILD_GUIDE.md` - Complete Windows build documentation

## Essential Function Locations

### Application Lifecycle
- **App Initialization:** `cpp/main.cpp:6` → `cpp/gui.cpp` → `backend/src/lib.rs:52`
- **Global State:** `backend/src/lib.rs:59` - `get_app_globals()`
- **App Data:** `backend/src/lib.rs:78` - `get_app_data()`
- **Releases Info:** `backend/src/lib.rs:125` - `set_releases_info()`, `try_get_releases_info()` - Cached API response from update checks

### Database Operations
- **Database Models:** `backend/src/db/schema.rs` (Diesel models)
- **Connection Management:** `backend/src/db/` modules
- **Query Processing:** `backend/src/query_task.rs`
- **Schema migrations:** one mechanism for both migrated DBs — Diesel `run_pending_migrations()`, via `run_appdata_migrations()` / `run_dictionaries_migrations()` in `backend/src/db/mod.rs`, called from `DbManager::new()`. One baseline folder each, holding the whole schema of the current DB version: `backend/migrations/appdata/2026-07-23-000000_initial_schema/` and `backend/migrations/dictionaries/2026-07-23-000000_initial_schema/` (`dpd.sqlite3` has no migration folder). A later dated folder is applied in place by existing installs on the first launch after the app update; folding such folders back into the baseline, which **keeps its folder name** so an installed database runs nothing before the download replaces it, is done only with a DB version bump that changes the major or minor version. `suttas`, `book_spine_items` and `dict_words` columns are ordered small first, then the searched plain text, then the optional and large columns, the HTML last, and every `table!` and `Queryable` struct follows its table's database order because `Queryable` maps by position. Tests that need the appdata tables use `crate::db::appdata_schema_test_db()`. **An availability check must select a row rather than `COUNT(*)`** — a count succeeds on an older table missing a column the queries name, and since a migration failure is non-fatal the feature would then report itself as ready and fail every real query (`navigation_tree::tree_is_available_conn`). A migration failure is **non-fatal** — logged, recorded, startup continues. Full design: [docs/database-migrations.md](./docs/database-migrations.md).
- **Startup DB report:** `StartupDbReport` process-global in `backend/src/db/mod.rs` (`record_db_presence` / `record_migration_outcome` / `get_startup_db_report` / `get_startup_db_report_json`), written by `ensure_no_empty_db_files()` (`backend/src/lib.rs`) and `DbManager::new()`. Read by the three `*_first_query()` validation functions in `bridges/src/sutta_bridge.rs`, which fold "file was missing" / "schema migration failed" into the per-database `database_validation_result` payload, and exposed to QML as `SuttaBridge.get_startup_db_report()` for the migration rows in `DatabaseValidationDialog.qml`.
- **Gloss/Prompts history:** table `gloss_prompts_history` (schema in `appdata_schema.rs`, model `GlossPromptsHistory`/`NewGlossPromptsHistory` + `HistoryItemType` in `appdata_models.rs`). CRUD helpers in `appdata.rs` (`get_history_for_type` / `save_new_history` / `update_history` → affected-row count for INSERT-fallback / `delete_history_item` / `clear_history`), tested by `history_tests`. Indexed on `(item_type, updated_at)`; **no per-save `ANALYZE`** (see [docs/user-data-and-sqlite-analyze.md](./docs/user-data-and-sqlite-analyze.md)).
- **Gloss word selection:** tables `gloss_word_context_cache` (`word`, `context_hash`, `context_snippet`, `selected_uid`, `origin` ∈ `ai-selected` / `user-selected` / `built-in-human-checked` / `built-in-agent-checked`, `built_in` tier flag; UNIQUE `(word, context_hash, built_in)` — the shipped and local tiers coexist, a local row shadows the shipped one) and `gloss_phrase_selections` (`phrase`, `word`, `selected_uid`; UNIQUE `(phrase, word)`) — created by the 1.0.0 baseline migration (`backend/migrations/appdata/2026-07-23-000000_initial_schema`, which squashed the pre-1.0.0 chain) (nullable `deconstruction` column: on a compound's own row it stores the chosen break-down string with an empty `selected_uid`; component-sense rows are ordinary rows keyed on the compound's context hash — see gloss doc §9), schema in `appdata_schema.rs`, models `GlossWordContextCache` / `NewGlossWordContextCache` / `GlossPhraseSelection` in `appdata_models.rs`. CRUD in `appdata.rs`: `get_gloss_word_cache` (winning row across tiers) / `get_gloss_word_cache_tier` / `upsert_gloss_word_cache` (rank-guarded within a tier) / `delete_gloss_word_cache` / `count_gloss_word_cache` / `clear_gloss_word_cache` (local `-selected` rows only) / `get_local_gloss_word_cache_rows` / `get_gloss_phrase_selections` / `seed_gloss_phrase_selections` / `import_gloss_word_cache_row`. `built-in-*` rows are shipped by the bootstrap from the `gloss-data-cache/` data bank. **No per-save `ANALYZE`.** Full design: [docs/gloss-ai-word-selection.md](./docs/gloss-ai-word-selection.md).
- **Topic index (CIPS) storage:** single-row table `topic_index_data` (`index_json`, `source_url`, `source_etag`, `csv_line_count`, `headword_count`, `ref_count`, `updated_at`), created by the appdata baseline migration; schema in `appdata_schema.rs`, models `TopicIndexData` / `NewTopicIndexData` in `appdata_models.rs`. The table starts **empty**, meaning "use the index embedded in this build"; a row is written only by a user-confirmed Update, inside `do_write` + `conn.transaction`, with the JSON **minified** (`serde_json::to_string`, never `to_string_pretty`). Read and reset live in `backend/src/topic_index.rs`; a missing table, an absent row, a corrupt row or a row older than the shipped index all log and fall through to the embedded copy. Full design: [docs/cips-index-updates.md](./docs/cips-index-updates.md).
- **Navigation tree storage:** table `navigation_nodes` in `appdata.sqlite3`, one row per node of both spines (`tree_source` `sc` / `cst`), queried one level at a time by `parent_uid` + `sort_index`. Created by the appdata baseline migration. It holds the tree only: the summaries and context notes are embedded in the app (`backend/src/navigation_texts.rs`). **Bootstrap data only** — nothing populates it at runtime, so an existing install has the empty table until it downloads a database that carries the tree, and the window reports the index as not available. `search_text`, `path` and `sort_path` are materialized by the CLI, so changing how one is derived means rebuilding the tree. See [docs/sutta-navigation-tree.md](./docs/sutta-navigation-tree.md)

### Search & Lookup
- **Word Lookup:** `backend/src/lookup.rs`
- **Pali Stemming:** `backend/src/pali_stemmer.rs`
- **Dictionary Parsing:** `backend/src/stardict_parse.rs`
- **Query Pipeline:** `backend/src/query_task.rs` — `SearchQueryTask` and the unified `results_page(page_num)` dispatch over `(SearchMode, SearchArea)`. Each per-mode handler returns `(Vec<SearchResult>, total: usize)`; `db_query_hits_count` is written exactly once per call from the storage-layer total. Multi-phase modes (DPD Lookup, Headword Match, Contains+Dictionary) use `split_page_across_streams` for boundary-aware regular ⊕ bold pagination — true SQL `LIMIT/OFFSET` per stream, no Rust-side cover-fetch. `SearchMode::Combined + SearchArea::Dictionary` is rejected here (`Err`) — Combined is bridge-orchestrated; `Combined + (Suttas|Library)` falls through to `FulltextMatch`.
- **Dictionary Inclusion-Set Filtering:** `SearchParams.dict_source_uids: Option<Vec<String>>` carries the per-dict checkbox / lock selection assembled by `bridges/assets/qml/SuttaSearchWindow.qml::compute_dict_search_filter()`. ContainsMatch and HeadwordMatch push `dict_label IN (set)` down via JOIN to `dict_words` (rides `dict_words_dict_label_idx`); Fulltext pushes it into Tantivy via `add_dict_filters`; the dispatcher's `apply_dict_source_uids_filter` is a safety net that drops only `table_name == "dict_words"` rows (DPD-native `dpd_headwords` / `dpd_roots` rows pass through unchanged — the bridge's `dpd_enabled` gate is what protects Combined from leaks). DPD Lookup is structurally DPD-only and ignores user-dict membership by design.
- **Dictionary FTS5 tables:** `scripts/dictionaries-fts5-indexes.sql` creates two narrow **external-content** trigram tables over `dict_words` (no stored copy of the text): `dict_words_fts(word, definition_plain)` for Contains Match and `dict_words_word_fts(word)` for Headword Match (with `detail='none'` an index records no column, so a one-column search of a two-column table gets the candidates of both and reads each from `dict_words`; a one-column search needs its own table). Only searched columns are declared; `language`, `dict_label` and uid filters read the joined `dict_words` row. The source `dict_words.id` is the FTS5 **`rowid`** (joins `f.rowid = d.id`, page queries `ORDER BY f.rowid`), every row is indexed, and the triggers use the `'delete'` command with the old values (update trigger `AFTER UPDATE OF` the indexed columns). The same shape applies to `suttas_fts` (`appdata-fts5-indexes.sql`) and `bold_definitions_fts` / `bold_definitions_bold_fts` (`dpd-bold-definitions-fts5-indexes.sql`); `book_spine_items_fts` and `dpd_headwords_fts` keep a stored copy. The five FTS scripts are embedded and run through Diesel `batch_execute` by `db::fts_scripts::run_fts5_script()` (`FtsScript`; never `sql_query`, which runs only the first statement); no `sqlite3` program is needed. The scripts do not `VACUUM`: the bootstrap runs `vacuum_db()` then `analyze_db()` once per shipped database before its archive. The bootstrap runs `integrity-check` on each (`db::fts5_integrity_check_all()`, `check_fts_tables()` in `bootstrap_cli/src/bootstrap/mod.rs`). Source tables declare small columns first and `content_html` / `definition_html` last. Contains Match and Headword Match collect ids first (`dict_words_contains_match_ids()`, `lemma_1_dpd_headword_match_ids()`) and build results for the page only (`dict_word_results_for_ids()`); `dict_words_word_idx` serves the per-headword lookups. Benchmark: `backend/examples/fts_bench.rs` (`make fts-bench-arm64`). Schema bumps require a re-bootstrap — there is no Diesel migration. See [docs/dict-words-fts5-implementation.md](./docs/dict-words-fts5-implementation.md).
- **Combined Mode (bridge-orchestrated):** `bridges/src/sutta_bridge.rs` defines `CombinedCache` + `static COMBINED_CACHE: Mutex<Option<CombinedCache>>` (isolated from `RESULTS_PAGE_CACHE`; cache key carries a `|combined` suffix to prevent cross-warming). `fetch_combined_page` runs DPD Lookup + Fulltext Match as two parallel `thread::spawn` sub-queries on page 0 (cold start), tops up side-aware on later pages, and serves the merged virtual stream `[DPD … , Fulltext …]` by slicing both buffers. The lock is never held across an SQLite or Tantivy call. `run_sub_query` is the unit run inside the parallel threads.
- **Tantivy Schema & Indexer:** `backend/src/search/schema.rs` (sutta / dict / library schemas), `backend/src/search/indexer.rs` (writers; `append_bold_definitions_to_dict_index` appends bold-definition rows into the unified Pāli `dict_words_index_dir`; `get_sutta_index_targets()` / `SuttaIndexTarget` (one sutta step per index folder, `build_sutta_index_target()`), `plan_index_steps()` + `build_steps_with_progress()` / `build_all_indexes_with_progress()` run the build step by step with `on_step` / `on_docs` callbacks, a cancel flag and an `IndexBuildSummary`, and keep the `INCOMPLETE` marker (`is_index_incomplete()`) in `index_dir` until `VERSION` is written; `build_all_indexes()` is a wrapper. `backend/src/search/index_feed.rs` (`run_tracked_step()`, `TrackedDoc`) runs each step's row loop and commit on a helper thread, counts a document done when tantivy drops it, and on cancel makes the queued documents empty so the step stops at once. See [docs/fulltext-index-storage-and-file-locking.md](./docs/fulltext-index-storage-and-file-locking.md) §10). Schemas store uid as a `raw` field plus a `uid_rev` raw field (lowercased uid reversed character-by-character) so a uid-suffix filter pushes down as `RegexQuery::from_pattern("{reversed}.*", uid_rev)`. Library uses `spine_item_uid` / `spine_item_uid_rev`. The dict schema also carries `is_bold_definition: bool` and `nikaya_group_path` for bold rows; there is no separate `bold_definitions_index_dir` and no `IndexType::BoldDefinitions`.
- **DPPN Cross-Reference Lookup:** `POST /dppn_lookup` in `bridges/src/api.rs` accepts `{ window_id, query }` (URL-decoded by the TS client in `src-ts/helpers.ts`) and invokes the `callback_run_dppn_dictionary_query` FFI callback. C++ side (`cpp/gui.cpp`, `cpp/window_manager.cpp`) routes via `WindowManager::run_dppn_dictionary_query` to the matching `SuttaSearchWindow` by `window_id` (no fallback window creation). The QML slot `SuttaSearchWindow.qml::run_dppn_dictionary_query` drives the visible search UI: reveals sidebar, switches search area to Dictionary, sets mode to Fulltext Match, solo-locks the DPPN dictionary via `dictionaries_panel.toggle_lock("dppn")`, populates the search input, and runs `handle_query` — so the user can edit the query or unlock the filter from the visible UI.
- **DPD EPD Word-List Lookup:** `POST /word_lookup` in `bridges/src/api.rs` accepts `{ window_id, query }` and invokes the `callback_run_combined_dictionary_query` FFI callback (C++ routes it via `WindowManager::run_combined_dictionary_query` to the matching `SuttaSearchWindow` by `window_id`, mirroring the DPPN path). The QML slot `SuttaSearchWindow.qml::run_combined_dictionary_query` reveals the sidebar, switches area to Dictionary, sets mode to **Combined**, clears any solo-lock on `dictionaries_panel` (so all relevant dictionaries contribute, unlike the DPPN solo-lock), populates the input, and runs `handle_query`. Bootstrap-time transform `backend/src/helpers.rs::dpd_convert_epd_word_links` rewrites every bare `<b class=epd>WORD</b>` item in DPD `dict_words.definition_html` to `<a class="epd word_link" href="ssp://word_lookup/{encoded}">WORD</a>` (percent-encoded UTF-8, diacritics preserved; idempotent — skips already-linked items). Applied by the batched `backend/src/db/dpd.rs::convert_dpd_epd_word_links` DB pass (recomputes `definition_plain` via `compact_rich_text` so no `<a>` leaks into plain text), wired into `bootstrap_cli/src/bootstrap/dpd.rs` before the dictionaries FTS5 indexes. Styling: `a.word_link` / `a.word_link:hover` in `assets/css/dictionary.css` (injected into every dictionary page; DPD's own CSS is served unmodified from the `dpd_res` table). TS classification in `src-ts/helpers.ts` (`run_word_lookup`). ~77,850 dpd rows rewritten.
- **Tantivy Searcher:** `backend/src/search/searcher.rs` — `FulltextSearcher` opens per-language `dict_indexes` / `library_indexes` and per-folder `sutta_indexes` (`<lang>` and `<lang>.<bundle>`; a language filter selects every folder of its language through `folder_language()`). Analyzer names are read from each index's schema (`field_tokenizer_name()`), never built from the language.
- **Thai-script Pāli lookups:** `backend/src/thai_pali.rs` (`thai_pali_to_roman()`, std-only, writes the app-wide `ṁ`) and `backend/src/thai_pali_lookup.rs` (`thai_pali_query_to_roman()`, the Thai punctuation, `selection_text_for_lookup()` used by the `summary_query` / `sutta_menu_action` routes in `bridges/src/api.rs`, `dpd_search_query_to_roman()`); `normalize_dpd_search_query_split()` in `helpers.rs` for the Dictionary DPD stream (`SearchQueryTask::dpd_query_text` and the break-down selector in `sutta_bridge.rs::results_page()`). Tests: `backend/tests/test_thai_pali_lookups.rs`. See [docs/thai-tipitaka-bundle.md](./docs/thai-tipitaka-bundle.md) §6.1.
- **Romanized Siam Rath reading:** the *Romanize* display setting (`SuttaDisplayDefaults.romanize_thai_pali`, the `romanize_thai_pali` content-block parameter) and the hamburger menu's one-off *Romanize Thai-script Pāli* action, which romanizes the page view without changing the setting (`assets/templates/menu.html`, `ssp-romanize-once` in `assets/js/suttas.js`, `romanize_once()` and the item's enabling in `src-ts/display_settings.ts`). `render_sutta_standard_body()` in `app_data.rs` romanizes a `/pli/siam` record with `thai_pali_html_to_roman()` (`thai_pali_lookup.rs`) inside `div.thai-pali-romanized`. The "Converting Thai script Pāli to Roman script..." message stays until the romanized page has been painted: the placeholder page (`SuttaBridge.sutta_page_will_romanize()` / `get_romanizing_html()`, `pending_url` in `SuttaHtmlView_Desktop.qml` / `_Mobile.qml`), the box at the top of the romanized page (`romanizing_notice_html()` in `html_content.rs`), and the in-page box (`show_progress_notice()` / `hide_progress_notice_after_paint()` in `src-ts/content_reload.ts`). Tests: `backend/tests/test_thai_pali_romanize_display.rs`. How the romanizer works, its differences from tipitaka-md and the source errors it leaves: [docs/thai-tipitaka-bundle.md](./docs/thai-tipitaka-bundle.md) §6.2; the reading option §6.3.
- **Thai analyzers:** `backend/src/search/thai_segmenter.rs` (`nlpo3` newmm with the embedded word lists in `backend/src/search/thai_words/`, pinned by `test_thai_word_lists_are_pinned`), `thai_fold.rs` (`thai_fold()`: the character fold before Thai segmentation, private-use glyphs (the table `THAI_PUA_FOLDS` is `backend/src/thai_pua.rs`, std-only, shared with `thai-tipitaka-parser` by `#[path]`, which maps the same glyphs in the dumps), `ํา`, Thai digits, mark order, phinthu, with a map back to the original byte offsets), the `th_seg2` compound split (`split_compound_recursive()`, `th_seg2_split_rule()` with the pinned lists `th_seg2_never_part.txt` / `th_seg2_short_parts.txt`) and the `th_seg2` tokenizers (`ThaiSeg2ContentTokenizer`, `ThaiSeg2ExactTokenizer`: a Thai-script Pāli chunk whole), `siam_rath_terms.rs` (the `pli_thai2_*` tokenizers: `pali_thai_term()` romanizes with `thai_pali_to_roman()`, phinthu removed, `skeleton_fold_diacritics()`, stemmed like `pli_stem`, Roman tokens dropped) and `tokenizer.rs` (`analyzer_set_for_target()`: `th_seg2_*` for Thai folders, `pli_thai2_*` for `pli.thai_tipitaka`, `{lang}_*` otherwise; `register_tokenizers()` registers every set, v1 and legacy included, on every index). A changed word list, split list, fold table or segmenter needs new analyzer names. Tests: `backend/tests/test_thai_fulltext.rs` (in-memory and temp-dir indexes), `backend/tests/test_thai_fulltext_real_data.rs` (ignored; the release archives in a temp `SIMSAPA_DIR`, `THAI_RELEASE_DIR`); the measurement harness `backend/examples/thai_analyzer_bench.rs` (with `thai_analyzer_bench_wrong_hits.tsv`). See [docs/thai-tipitaka-bundle.md](./docs/thai-tipitaka-bundle.md) §8. `search_single_index` builds a single `BooleanQuery` (content + content_exact + filters), runs `TopDocs` paired with `Count`; `search_indexes` slices the merged page, then loads only its records, with one `SnippetGenerator` and one set of highlight patterns per folder on the page (`folder_highlight`). `add_uid_filters` is the one push-down helper used by sutta/dict/library; bold rows are gated via `Occur::MustNot { is_bold_definition = true }` when `include_comm_bold_definitions = false`. Per-doc dispatch in the dict arm peeks at `is_bold_definition` and routes bold rows to `bold_definition_doc_to_result`.
- **Snippet & highlight pipeline / "Show All Snippets":** `backend/src/highlight.rs` (`merge_ranges`/`wrap_ranges`/`literal_ranges`, producer-owned non-nested `<span class='match'>`), `query_task.rs` (`results_page` exclusion pass, Contains multi-snippet, `highlight_row` fallback) and `searcher.rs` (`render_snippet`, `expand_doc_occurrences` Fulltext per-occurrence expansion) with `backend/src/search/phrase_highlight.rs` (`query_patterns`/`pattern_ranges`: a Fulltext highlight is one occurrence of a whole query word or quoted phrase, never a lone part of it). UI/header-dedup/find-jump in `bridges/assets/qml/FulltextResults.qml` + `SuttaSearchWindow.qml`; punctuation-tolerant find in `src-ts/find.ts`. Full design: [docs/search-snippet-highlight-pipeline.md](./docs/search-snippet-highlight-pipeline.md).
- **Translation tabs / related records:** `get_translations_data_json_for_sutta_uid()` in `backend/src/db/appdata.rs` lists the other editions, translations and CST commentaries beside an opened sutta. Which records qualify is `related_sutta_uids()` in `backend/src/helpers.rs` — the same reference, or an overlapping span of the same group (`an5.91` ↔ `an5.91-100.tik`), in both directions; see [docs/sutta-navigation-tree.md](./docs/sutta-navigation-tree.md) §2a. Tests: `backend/tests/test_related_sutta_uids.rs`.
- **Pāli sandhi break-down & quote marks:** iti-sandhi split `normalize_iti_sandhi` (inside `normalize_plain_text`, shared by stored text and every query) and the DPD rejoin `rejoin_iti_sandhi` / `normalize_dpd_query_split` / `normalize_dpd_query_text` in `backend/src/helpers.rs` (`SearchQueryTask::dpd_query_text` in `query_task.rs`); the `… + iti` check and the `<base> + iti` resolution (`dpd_has_iti_breakdown`, `dpd_lookup_grouped_iti_split`) in `backend/src/db/dpd.rs`; gloss extraction in `helpers.rs` (`preprocess_text_for_word_extraction`, `join_mid_word_apostrophes`, `extract_words_with_context`, `match_with_inner_apostrophes`, `gloss_lookup_words`); tap / double-click word boundaries in `src-ts/pali_word.ts` (used by `assets/js/suttas.js` and `dictionary.js`); the find bar's iti-sandhi boundary marking in `src-ts/find.ts` (`markItiSandhi`). Full design: [docs/pali-sandhi-and-quote-marks.md](./docs/pali-sandhi-and-quote-marks.md).
- **Plain-text indexing & header/footer removal (bootstrap):** `backend/src/helpers.rs` converts sutta HTML → `suttas.content_plain` via `sutta_html_to_plain_text()` (removes `<header>…</header>` **but keeps the inner `<h1>` title incl. leading number**, and `<footer …noindex>…</footer>`; multi-line `(?s)` safe; shared by all sutta bootstrap sources incl. Bilara JSON + CST). DPD `dict_words.definition_plain` footer boilerplate is stripped by `dpd_strip_footer()` (four in-place structures: `<p class=dpd-footer>` feedback, id-prefixed `family_*`/`frequency_`/`feedback_` loading divs, bare `Inflections not found…` note, and bare `Did you spot a mistake in the {conjugation|declension} table…` note) composed with `dpd_strip_sutta_ref_paragraphs()`; applied by the `strip_dpd_footers_from_plain()` DB pass in `backend/src/db/dpd.rs`, wired into `bootstrap_cli/src/bootstrap/dpd.rs` before the dictionaries FTS5 indexes. `regex = "1.0"` has no lookaround — block-tag boundaries are matched by enumerating allowed inner inline tags. Full design: [docs/text-processing-for-contains-match-and-fulltext-match-search.md](./docs/text-processing-for-contains-match-and-fulltext-match-search.md).
- **SuttaCentral data version:** `record_sc_data_version()` in `bootstrap_cli/src/bootstrap/appdata.rs` writes the `sc-data` checkout's short commit and author date (`git log -1`) to `app_settings` (`sc_data_commit`, `sc_data_date`) after the SuttaCentral import; `AppdataDbHandle::sc_data_version()` / `ScDataVersion` in `backend/src/db/appdata.rs` read it for `/health` (`sc_data_version`), `simsapa health` and the About window (`SuttaBridge.sc_data_version()` / `dpd_version()`).
- **Localhost API search endpoints:** `api/src/routes/search.rs` (`simsapa_api`; served by the GUI and by `simsapa serve`) — `POST /search` (general; area-specific default mode; HTTP 400 on unknown mode/area), `POST /suttas_fulltext_search` (FulltextMatch), `POST /suttas_contains_search` (ContainsMatch), `POST /dict_combined_search` (DpdLookup + deconstructor), and `POST /reference_search` (the Reference Search window's lookup over the bundled reference table, `pts_reference_search::search()`: PTS volume/page, DPR reference, Pāli title or SuttaCentral reference → every reference style of the match; §17 of the doc). Shared helpers `parse_search_mode`/`parse_search_area`, `build_search_params`, `run_search`, `run_suttas_search` in `api/src/helpers.rs`. Named routes keep the sutta-reference → `UidMatch` auto-detect; `run_search` does lazy mode-gated `init_fulltext_searcher()` for FulltextMatch/Combined. The **gloss pipeline** routes `POST /gloss_text` (synchronous multi-paragraph glossing via `helpers::process_all_paragraphs`, text or a sutta `reference`, Word in Sentence `rows` by default, Markdown / HTML / Org documents, and `"ai": true` through a managed `GlossAiRunner`) (`api/src/routes/gloss.rs`) and the GUI-only `GET /word_selection_ws` WebSocket (AI Word Selection over glossed paragraphs, streaming status/error/result; engine from `backend/src/ai_engine.rs` via `gloss_word_selection_run.rs`; route in `bridges/src/api.rs`) — see §16 of the doc. `POST /set_ai_provider_key` (set a provider's key + enable it + prioritize it in the fallback sequence, so the WS engine — which uses the app's saved settings — has a working model; never echoes the key) supports them. `GET /sutta.json?uid=` serves a sutta's SuttaCentral (Bilara) JSON, the `suttas.content_json` column verbatim (never via `serde_json::Value`, which would sort the segment ids), from the Qt-free `backend/src/sutta_json.rs` (`get_sutta_content_json()`, `resolve_sutta_strict()`: verse ref → exact → bare code as `/pli/ms` → range with the same `/lang/author`, never a fallback to the Pāli); `GET /sutta_bilara.json?uid=` adds the HTML template, variant readings (a translation's come from its `/pli/ms` root), comments and glosses (`get_sutta_bilara_json()`, same file, every segment object embedded verbatim as a `RawValue`, §13.5 of the doc); `convert_verse_ref_to_sutta_uid()` is in `backend/src/helpers.rs` (§13.4 of the doc). A self-contained demo client is `scripts/gloss_demo.html` (gloss → vocab list + AI word selection). Full design: [docs/simsapa-cli-and-localhost-api.md](./docs/simsapa-cli-and-localhost-api.md) (client-facing, bundled in the CLI) and [docs/localhost-api-implementation.md](./docs/localhost-api-implementation.md) (where the code lives).
- **Exact DPD form lookup:** `DpdDbHandle::lookup_forms_exact()` in `backend/src/db/dpd.rs` — one `FormLookupResult` per input form, in input order: `normalize_dpd_query_text()`, then an **equality** read of `lookup.lookup_key` (`lookup_row_exact()`, through the request-scoped `LookupRowCache` on one pooled connection), every headword (one batched `headwords_by_ids()` fetch) and every split of the row, nothing ranked or chosen. Iti sandhi: the joined row when `row_has_iti_breakdown()` (factored out of `dpd_has_iti_breakdown()`), otherwise the exact `<base> + iti` rule `iti_rule_form()` (`source: "iti_rule"`), a short exact copy of `dpd_lookup_grouped_iti_split()` held to it by a drift test. `dpd_release_version()` reads `db_info.dpd_release_version` once per process. Result types (`FormLookupResult`, `FormHeadword`, `FormDeconstruction`, `FormComponent`, the snake_case enums) and the exact-gloss types (`ExactGlossResult`, `ExactGlossParagraph`, `ExactGlossToken`) in `backend/src/types.rs`; `helpers::process_all_paragraphs_exact()` (one lookup per `extract_words_with_context()` token, on `original_word`); request validation `validate_lookup_forms_request()` / `MAX_LOOKUP_FORMS` / `validate_gloss_exact_options()` in `backend/src/lookup_forms.rs` (Qt-free so `cargo test` reaches it). Routes in `api/src/routes/gloss.rs`: `POST /lookup_forms`, `/gloss_text` `options.exact` (untagged `GlossTextResponse` enum, never `serde_json::Value`, so the default output keeps its key order), `HealthInfo.dpd_version`, and the Rocket `string` limit raised to 2 MiB. Tests: `backend/tests/test_lookup_forms_exact.rs`, `test_gloss_text_exact.rs`. Full design: [docs/simsapa-cli-and-localhost-api.md](./docs/simsapa-cli-and-localhost-api.md) §18.3, §19.1–§19.2.
- **DPD form grammar & `construction_summary`:** `backend/src/dpd_form_grammar.rs` (pure, DB-free: `pos_class()`, `assign_form_grammar()` — lemma + class, plus the gender check for `noun` triples — and `extract_dpd_construction_summary()` / `SummaryExtract`); `Lookup::grammar_unpack()` in `backend/src/db/dpd_models.rs`; the `GrammarTriple` alias and `FormHeadword::from_headword()` (fills `root_base` / `root_sign` / `form_grammar`) in `types.rs`. In `backend/src/db/dpd.rs`: `LookupRowCache::grammar()` (each component's `form_grammar_raw`); the bootstrap step `populate_dpd_construction_summaries()` + `ConstructionSummaryReport` (called from `import_migrate_dpd()` before `create_dpd_indexes()`, and alone by the `populate-dpd-construction-summary <dpd.sqlite3>` subcommand in `bootstrap_cli/src/main.rs`); the tolerant runtime read `construction_summaries_by_ids()` (cached `OnceLock<bool>` presence check) over the uncached `has_construction_summary_column()` / `read_construction_summaries()`. `/word.json` adds the field through `AppData::word_json_with_extras()` in `app_data.rs` (never inside `resolve_word_uid()`). The column is **not** in `dpd_schema.rs` / `DpdHeadword`. Tests: `backend/tests/test_dpd_construction_summary.rs`, `test_lookup_forms_exact.rs`, `test_resolve_word_uid.rs`. Full design: [docs/dpd-construction-summary.md](./docs/dpd-construction-summary.md) and [docs/simsapa-cli-and-localhost-api.md](./docs/simsapa-cli-and-localhost-api.md) §19.1.
- **DPD passage analysis procedure (reference):** DPD's own analysis tool (`dpd-db/exporter/analysis/`) compared step by step with the gloss pipeline, with the gap list and its decisions, in [docs/dpd-analysis-procedure.md](./docs/dpd-analysis-procedure.md). Its reports are the reference for the Word in Sentence format: `backend/tests/data/dpd_analysis/` (five DPD regression fixtures and five example reports, copied unchanged; provenance and the six tokens where DPD's `distilled.json` and `study.md` disagree in `SOURCE.md`), read by the library module `backend/src/dpd_report.rs` (`parse_report()` → `DpdReport` / `ReportRow` with depth, `parse_distilled()` → `DistilledToken` / `Reading`, `report_tree()` and the token alignment `align()`; public so that tools outside the tests can build test sets from the reports), tested by `backend/tests/test_dpd_report_parser.rs`. `backend/tests/test_dpd_analysis_conformance.rs` glosses every report's passage in the Word in Sentence format, replays DPD's choices with a `RowChooser`, and compares the rows; mismatches outside the doc's §3 categories fail. Pipeline tests of the rows: `backend/tests/test_gloss_word_in_sentence.rs`; the narrow reads `headword_row_fields_by_ids()` / `root_fields_by_keys()` are in `backend/src/db/dpd.rs`.
- **Grouped DPD lookup (compound break-downs):** `backend/src/db/dpd.rs::dpd_lookup_grouped()` returns `GroupedDpdLookup { query, results, deconstructions, direct_uids }` (structs in `backend/src/types.rs`) — break-down-aware, many-to-many uid membership, fetches component results even when direct results exist. Consumed by the Gloss tab (`ProcessedWord` compound fields), `WordSummary.qml` (client-side lock filter — it is not paginated), the Dictionary DPD-Lookup result page, and `POST /gloss_text`. Shared QML: `DeconstructorSelector.qml` (emit-only: it never writes its own `current_index` / `locked`) / `DeconstructorUtils.qml`. Full design: [docs/gloss-ai-word-selection.md](./docs/gloss-ai-word-selection.md) §9.
- **Dictionary result page ordering & break-down lock:** the Dictionary page is three streams (regular DPD → bold definitions → Fulltext Match on Combined), spliced by `query_task.rs::split_page_across_streams`. On `Dictionary + DpdLookup` (`use_grouped_dpd_ordering()`), `dpd_lookup_full()` takes the **grouped** ordered list via `dpd.rs::dpd_lookup_grouped_memo()` (single-cell memo shared with the selector call in `sutta_bridge.rs::results_page`) and applies the lock filter in Rust — `types.rs::GroupedDpdLookup::ordered_filtered_results()`, `direct_uids ∪ selected break-down components` — **before** pagination, so locked pages are dense and the counter exact. Selection/lock ride in `SearchParams.deconstruction_selected_index` / `deconstruction_locked` (injected in `SuttaSearchWindow.qml::results_page()`); `FulltextResults.qml` only renders and re-requests page 0 on change. Streams 2/3 query the compound as typed and are never lock-filtered. Tests: `backend/tests/test_deconstructor_result_pagination.rs`. Full design: [docs/search-snippet-highlight-pipeline.md](./docs/search-snippet-highlight-pipeline.md) §9.
- **DPD break-down guesses & `DPD-LOOKUP-TIMING:`:** when `lookup` has no row for a word, `dpd_deconstructor_query()` (`backend/src/db/dpd.rs`) guesses with `deconstructor_prefix_guess()`: candidate keys from the primary-key index (`DECONSTRUCTOR_GUESS_KEYS_SQL`, a covering range query, shortest key first, capped at `DECONSTRUCTOR_GUESS_KEY_CAP` = 500), then rows checked one by one until one has a break-down. No `LIKE` (full table scan), no `deconstructor` filter in the key query, no partial index (STAT4 plans per bound value). Every grouped lookup writes one `DPD-LOOKUP-TIMING:` line (per-phase ms, per-attempt ms with rows checked, ` cancelled` when superseded); the plain `dpd_lookup_grouped()` (Gloss tab) only when ≥ 100 ms. Tests: `backend/tests/test_dpd_breakdown_guesses.rs` (incl. the `#[ignore]`d cap-headroom test to run after a DPD data update); `test_dpd_breakdown_guess_sample.rs` is the `#[ignore]`d usefulness sample. Full design: [docs/search-snippet-highlight-pipeline.md](./docs/search-snippet-highlight-pipeline.md) §9e.
- **Final `n` read as `ṁ` before the guesses:** `niggahita_spelling()` + `lookup_row_has_word()` in `backend/src/db/dpd.rs`. `dpd_lookup_grouped()` (after Phase 4, timing ` via=niggahita`) and `dpd_lookup()` (before the stem match) retry a vowel + `n` word with no exact match as its `ṁ` spelling (`vuttan` → `vuttaṁ`, not `vuttanaya`); `dpd_deconstructor_query()` reads the `ṁ` row before its "starts with" guess. Tests: `backend/tests/test_dpd_niggahita_spelling.rs`. Full design: [docs/search-snippet-highlight-pipeline.md](./docs/search-snippet-highlight-pipeline.md) §9f.
- **Lookup supersession & cancellation:** `backend/src/lookup_cancel.rs` (`LookupCancel` generation token, `LookupCancelled`, `is_lookup_cancelled()`); `dpd_lookup_grouped_cancellable()` / `dpd_lookup_grouped_memo_cancellable()` in `dpd.rs` beside the unchanged non-cancelling wrappers; `SearchQueryTask::lookup_cancel`. WordSummary: `lookup_from_outside()` in `WordSummary.qml` (called by `SuttaSearchWindow.qml::set_summary_query()`), the bridge's `word_summary_lookup_generation`, `current_query_id` as the only acceptance gate, the `No results for "<word>".` line; test `tst_WordSummary.qml`. Dictionary tab: `results_query_generation` in `sutta_bridge.rs::results_page()`, bumped only when the query changes. Tests: `backend/tests/test_dpd_lookup_cancel.rs`. Full design: [docs/word-summary-lookups.md](./docs/word-summary-lookups.md) and [docs/search-snippet-highlight-pipeline.md](./docs/search-snippet-highlight-pipeline.md) §9c.

### Content Rendering  
- **HTML Generation:** `backend/src/html_content.rs`
- **m | a | t buttons (mūla / aṭṭhakathā / ṭīkā):** `related_text_lookup()` + `text_kind_of_uid()` in `backend/src/helpers.rs`, which first follows the `cst_commentaries` appdata table (per mūla text: `has` with the covering record's uid, or `none`; read by `AppdataDbHandle::commentary_statuses()`, copied at CST import by `store_commentary_table()` in `bootstrap_cli/src/bootstrap/tipitaka_xml.rs` with the verified-list filter `keep_commentary_row()`), then which commentaries CST has per collection in `CST_COLLECTIONS` / `cst_collection_has_text()` (`backend/src/cst_files.rs`), `AppdataDbHandle::related_texts_lookup()` / `find_related_sutta_json()` in `backend/src/db/appdata.rs`, rendered by `related_texts_nav_html()` in `html_content.rs` (template `assets/templates/related_texts_nav.html`, styles `assets/sass/_related_texts_nav.scss`), clicks in `RelatedTextsNavController` (`assets/js/suttas.js`) run the page menu's Commentary actions → `open_related_sutta()` in `SuttaSearchWindow.qml`. Tests: `backend/tests/test_related_sutta_uids.rs`. Design: [docs/sutta-navigation-tree.md](./docs/sutta-navigation-tree.md) "The m | a | t buttons and the Commentary menu".
- **Template Processing:** Uses `tinytemplate` crate for HTML templates
- **Content Display:** QML views in `bridges/assets/qml/`
- **Sutta display settings & multi-column view:** `SuttaLayout` (Lines / Columns / Solo) + `SuttaDisplayDefaults` in `backend/src/app_settings.rs`; per-request `SuttaDisplayOptions` + GET-param parsing in `backend/src/sutta_display.rs` (resolved once at the call boundary by `AppData::resolve_sutta_display_options`, incl. the default column set, Repeat-Pāli arrangement and the Lines-mode drop of columns that cannot be aligned). Renderers in `backend/src/helpers.rs`: `bilara_multi_column_html` (segmented N-column colcell markup, CSS-on-cells) and `multi_column_html_blocks` (`sbs-blocks` fallback with `pali`/`translated` classes); a verse segment's `\n` line breaks and leading-tab indent levels become `span.ssp-line.ssp-indent-N` through `render_verse_lines()`, called once in `bilara_text_to_segments()` for every layout ([docs/munindo-nyanadipa-segmentation.md](./docs/munindo-nyanadipa-segmentation.md) §6). Page chrome (cogwheel panel + column bar templates `assets/templates/display_settings.html` / `column_bar.html`) injected via `sutta_html_page_with_nav(…, sutta_display_chrome)` in `html_content.rs`, sutta pages only. Routes in `api/src/routes/suttas.rs`: `GET /sutta_content_block` (200 carries the server-resolved column list in the `X-SSP-Columns` header — produced by `display_columns_json` / `render_sutta_content_block_with_columns` in `app_data.rs`; the client adopts it), `GET /translations_for_sutta`, `POST /save_sutta_display_settings` (client debounced ~300 ms, flush on scope switch / reset / `pagehide`), plus `layout`/`columns`/`repeat_pali` params on both full-page sutta routes (unknown column uid → 404 with message: `try_render_sutta_html_by_uid_with_overrides` + shared `render_error_status`; QML bridge path unchanged). Front-end: `src-ts/display_settings.ts` (panel, scope semantics, CSS vars), `content_reload.ts` (content-block swap + `reinit_sutta_content()` re-init contract + `ssp-content-swapped` event), `column_bar.ts` (upward-opening custom dropdowns); styles `assets/sass/_display_settings.scss` + multi-column rules in `_suttacentral.sass`. **Show references** (per-segment SuttaCentral-style reference numbers) is a persisted `SuttaDisplayDefaults` field with a three-level precedence — explicit request param > an `anchor` on the request > the persisted default — carried as `SuttaDisplayOverrides.show_references: Option<bool>`. **Paragraph jumps** from a Topic Index segment id go through the result-data `anchor` key into `src-ts/anchor_jump.ts` (`window.ssp_jump_to_segment`), called by both `SuttaHtmlView_{Desktop,Mobile}.qml`. Full design: [docs/sutta-display-settings-and-multi-column-view.md](./docs/sutta-display-settings-and-multi-column-view.md) (§8 for the anchor jump).
- **User-imported StarDict entry rendering:** `backend/src/app_data.rs::render_dict_word_html` injects `DICTIONARY_CSS`/JS (plus the dictionary's `res/` CSS/JS) at `</head>`, the theme class at `<html>` and the word heading at `<body>`. StarDict `h` entries come as full documents (whitney-gd) or bare fragments (nyanatiloka-gd, peu-gd, reader.dict), so the stored HTML first goes through `html_content::ensure_html_document`, which adds whichever of those tags are missing (an entry with no tags at all is plain text and goes through `html_content::plain_text_to_html`: blank-line blocks → `<p>`, single line breaks → `<br>`, existing entities kept) — without it a fragment renders unstyled (white background) with no double-click lookup. Applied at render time, so already-imported dictionaries need no re-import.
- **DPPN Entries:** `backend/src/html_content.rs::render_dppn_entry` mirrors `render_bold_definition` — wraps the (already `<div class="dppn">`-prefixed) `definition_html` with the standard page chrome (`sutta_html_page` + `DICTIONARY_CSS` + `WINDOW_ID` JS). Dispatched from `backend/src/app_data.rs::render_word_uid_to_html` when `dict_label == "dppn"`, ahead of the generic full-document rewrite path. Bootstrap-time transform in `bootstrap_cli/src/bootstrap/dppn.rs::transform_dppn_definition_html` rewrites every `<span class="t14">TEXT</span>` to `<a class="dppn-ref" href="ssp://dppn_lookup/{ENCODED}">…</a>` with percent-encoded UTF-8 (preserves diacritics). Styling lives under `.dppn` scope in `assets/css/dictionary.css` (no leakage into other dict entries).

### UI Components
- **Main Windows:** `cpp/window_manager.cpp`, QML window components — three lifecycle families (pooled `SuttaSearchWindow`: closed = hidden, revive on open, `visible`-filtered dispatch and session save; the eight secondary windows: single-instance, destroyed on close, `m_root`-predicated reuse, deferred destruction while an operation they started is still running; and the one kept window, `SuttaNavigationWindow`: single-instance, close accepted but never notified, state preserved for the app run): [docs/window-lifecycle-and-reuse.md](./docs/window-lifecycle-and-reuse.md)
- **Search Interface:** `cpp/sutta_search_window.cpp`, `bridges/assets/qml/SuttaSearchWindow.qml`
  - **Tab List Dialog:** `bridges/assets/qml/TabListDialog.qml` — lists all open tabs grouped as Pinned / Results / Trans alongside nav history. Supports in-group tab reordering via Up/Down (▲/▼) buttons and the `tab_list_move_tab_up` / `tab_list_move_tab_down` keybinding actions (defined in `assets/keybindings.json`, default `Shift+Up` / `Shift+Down`). The shortcuts also reorder the active tab when the dialog is closed (handled by top-level `Shortcut` items in `SuttaSearchWindow.qml`, gated on `!tab_list_dialog.visible`). Reorder is implemented exclusively via `ListModel.move()` on the source `ListModel`s (`tabs_pinned_model`, `tabs_results_model`, `tabs_translations_model`); webviews in `sutta_html_view_layout` (keyed by `web_item_key`) are never touched. A `suppress_tab_checked_changed` guard on `root` neutralises the spurious `TabBar.currentIndex` activation that would otherwise fire while delegates re-layout; the previously-active tab's `id_key` is snapshotted in `pre_reorder_active_id_key` and re-focused via `focus_on_tab_with_id_key()` after the move.
  - **Window List Dialog (mobile only):** `bridges/assets/qml/WindowListDialog.qml` + `bridges/assets/qml/WindowRenameDialog.qml` — the mobile window switcher. On mobile the Windows menu's *Sutta Search* action (labelled "Sutta Windows") opens this list of the open Sutta Search windows instead of creating one; each row expands to its tabs (Pinned → Results → Trans), can be renamed (persisted in the session) or closed, and the footer offers **New Window**. Query/command surface on `SuttaBridge`: `get_open_sutta_windows_json()`, `count_open_sutta_search_windows()`, `activate_sutta_search_window()`, `close_sutta_search_window()`, `set_sutta_search_window_title()`, `activate_most_recently_used_window()`, backed by new `callback_*` functions in `cpp/gui.cpp` and by `WindowManager`'s MRU stamp (deliberately separate from `sutta_search_windows` order, which drives the row order and "Window N" labels). Closing the **last** visible window clears it and minimises (Android, `cpp/app_minimize.cpp`) or quits (iOS) rather than hiding it. Design and the rules that are easy to break: [docs/window-lifecycle-and-reuse.md §9](./docs/window-lifecycle-and-reuse.md).
- **App minimise (Android):** `cpp/app_minimize.h` / `cpp/app_minimize.cpp` — `minimize_app()`, `Activity.moveTaskToBack(true)` on the Android main thread (same JNI pattern as `cpp/screen.cpp`), a logged no-op elsewhere. Exposed as `SuttaBridge.minimize_app()`. See [docs/android-edge-to-edge-and-safe-areas.md §5a](./docs/android-edge-to-edge-and-safe-areas.md).
- **Download Interface:** `cpp/download_appdata_window.cpp`, `bridges/assets/qml/DownloadAppdataWindow.qml`
  - **Language Selection:** User can enter comma-separated language codes (e.g., "hu, pt, it") or "*" for all
  - **Language Validation:** Validates entered codes against available languages from LANG_CODE_TO_NAME
  - **Language bundles:** `LanguageBundleHelper.qml` (the language ↔ bundle rule: checkbox state, input text, URLs) and `LanguageBundleCheckBox.qml` (the "Thai Tipiṭaka" checkbox above the language selector), used by this window and `SuttaLanguagesWindow.qml`; data from `AssetManager.get_language_bundles()` / `get_installed_bundles()` and `backend/src/sutta_bundles.rs` `language_bundles_from_json()`. See [docs/language-download-implementation.md](./docs/language-download-implementation.md) "Language bundles".
  - **Language Downloads:** Downloads suttas_lang_{lang}.tar.bz2 files and imports into appdata.sqlite3
  - **Auto-initialization:** Reads download_languages.txt from app_assets_dir if present
- **Topic Index (CIPS):** `cpp/topic_index_window.cpp`, `bridges/assets/qml/TopicIndexWindow.qml` + the inline `TopicIndexInfoDialog.qml` and `TopicIndexUpdateWindow.qml`. Backend in `backend/src/topic_index.rs` (cache + source resolution), `backend/src/cips_parse.rs` (parser) and `backend/src/cips_update.rs` (fetch / validate / store); bridge surface on `SuttaBridge`: `update_topic_index()`, `reset_topic_index()`, `topic_index_source_info()`, `is_topic_index_update_running()`, `cancel_topic_index_update()` and the signals `topicIndexUpdateProgress` / `topicIndexUpdateCompleted` / `topicIndexDataChanged`. `topicIndexDataChanged` is a **new** signal, never a reuse of `topicIndexLoaded`, which drives the window's first-load state machine; and because `SuttaBridge` is a **per-engine** singleton, none of these signals crosses windows — the single-instance window lifecycle is what makes the refresh sufficient. Full design: [docs/cips-index-updates.md](./docs/cips-index-updates.md).
- **Sutta Navigation:** `cpp/sutta_navigation_window.cpp`, `bridges/assets/qml/SuttaNavigationWindow.qml` + `NavigationNodeRow.qml` + `NavigationBreadcrumbBar.qml`. Opened from the Windows menu's `action_sutta_navigation` in `SuttaSearchWindow.qml` (which `DrawerMenu.qml` also walks, so it is the mobile entry point too) → `SuttaBridge.open_sutta_navigation_window()` → `WindowManager::create_sutta_navigation_window()`. Reads through the `nav_tree_*` functions in `bridges/src/sutta_bridge.rs` (`nav_tree_is_available`, `nav_tree_children_json`, `nav_tree_filter_json`, `nav_tree_node_json`, `nav_tree_translation_counts_json`) over `backend/src/navigation_tree.rs`; the persisted Summaries toggle is `AppSettings.show_navigation_blurbs`. Tree built by `bootstrap_cli/src/bootstrap/navigation_tree/`. Docs: [docs/sutta-navigation-tree.md](./docs/sutta-navigation-tree.md), [docs/window-lifecycle-and-reuse.md](./docs/window-lifecycle-and-reuse.md) §5d
- **Gloss Tab:** `bridges/assets/qml/GlossTab.qml` - Pali text analysis with vocabulary and AI translations
  - **Gloss options:** one row under the main input (Update All Glosses, Export..., the `GlossOptionButton` icon buttons WiS/HW, 1L/2L, NoDup, ScW, AiW, Tr showing the options' state, a cogwheel for `bridges/assets/qml/GlossSettingsWindow.qml` with every option explained and a second Clear Word-Selection Cache button, `GlossClearCacheDialog.qml` shared with the word selection dialog); Open JSON is in the session toolbar after New Session; changes go through the tab's `set_<option>()` functions. See [docs/gloss-ai-word-selection.md](./docs/gloss-ai-word-selection.md) §3a.
  - **Gloss format / Word in Sentence rows:** the "Gloss format:" option (Word in Sentence, default, or Headwords; `AppSettings.gloss_format`, kept per session), a `bridges/assets/qml/GlossWordInSentenceRow.qml` per row (word, shield, the italic Contextual beside the Definition sense ComboBox, the Grammar ComboBox, `[Construction]`, Root; one `GridLayout` placed on two lines or one by the "Lines per word:" option, `AppSettings.gloss_lines_per_word`, shared with the Export window; components indented), rows rebuilt after every words change through `SuttaBridge.refresh_gloss_paragraph_json()`, the format switch carrying the session over without an AI request, and **Auto-translate** (`AppSettings.gloss_auto_translate`, holder `"gloss-auto-translate"`). "AI Translate" sends the two-part translation (`PromptManager.gloss_translation_request` / `sequential_gloss_translation_request`). See [docs/gloss-ai-word-selection.md](./docs/gloss-ai-word-selection.md) §10.
  - **AI Word Selection:** per-paragraph "Update Selections" buttons + status UI (waiting / busy with cancel / success / error), the three-state shield confidence indicator on each ambiguous word row (outline / half = AI-checked / full = human-checked, click-to-confirm cycle), and the `bridges/assets/qml/GlossWordSelectionDialog.qml` settings dialog (on/off checkbox + bulk cache clear + the shield legend — the model picker was removed; requests use the global Fallback sequence). Requests go out via `PromptManager.sequential_word_selection_request`; selections resolve against the gloss cache/phrase tables first. Full design: [docs/gloss-ai-word-selection.md](./docs/gloss-ai-word-selection.md) and [docs/ai-model-management-and-fallback.md](./docs/ai-model-management-and-fallback.md).
  - **Exports:** Export... opens `bridges/assets/qml/GlossExportWindow.qml` (checkboxes for HTML / Markdown / Org-Mode / **Word (.docx)** / Anki CSV / **JSON**, radios for the gloss format, saved as their own app settings apart from the tab's format; all checked formats go to one folder; another format than the tab's is glossed for the export without changing the tab). `gloss_export_data()` (QML) assembles the JSON, each paragraph built by the CLI's Rust builder (`SuttaBridge.gloss_export_paragraph_json` → `gloss_export_builder::build_export_paragraph`); the HTML/Markdown/Org-Mode formatting is done in Rust (`backend/src/text_export.rs`, via `SuttaBridge.gloss_export` / `gloss_paragraph_export`) and DOCX in `backend/src/docx_export.rs` — so the formats are unit-tested against fixed JSON. JSON export is the whole session + its cache rows, re-openable with the "Open JSON" button (the round-trip format used to curate the built-in data bank).
  - **AI Translation Interface:** `bridges/assets/qml/AssistantResponses.qml` - Tabbed interface for multiple AI model responses. Diffs the incoming entries array against an internal `ListModel` (per-row `setProperty` patches; full reset only on a length / request_id-sequence change) so response updates never rebuild the delegates, and emits `tabSelectionChanged` only from a real tab-button click. **Height note:** the selected response renders as RichText and the `StackLayout` height is driven by a `content_height` property the inner item pushes up via `Layout.onPreferredHeightChanged` (not a one-shot `itemAt()` binding, which isn't reactive to late RichText `contentHeight` and truncated restored sessions).
  - **AI Request Coordinator:** `bridges/assets/qml/AiResponseCoordinator.qml` - Shared non-visual component (one instance per tab in `GlossTab.qml` / `PromptsTab.qml`) owning AI request entry construction, `request_id` generation and stale-response fencing, retry-by-index, and per-request cancellation. See [docs/ai-model-management-and-fallback.md](./docs/ai-model-management-and-fallback.md).
  - **Response Tab Buttons:** `bridges/assets/qml/ResponseTabButton.qml` - Individual tabs with status indicators
- **Prompts Tab:** `bridges/assets/qml/PromptsTab.qml` - AI conversation interface
  - **Exports:** Export As → HTML / Markdown / Org-Mode / **Word (.docx)** (per-message "Copy As..." too). `chat_export_data()` (QML) collects the JSON from the messages model; formatting is done in Rust — text in `backend/src/text_export.rs` (via `SuttaBridge.chat_export` / `chat_message_export`), DOCX in `backend/src/docx_export.rs` (`SuttaBridge.export_chat_docx`) — sharing the exact-tested formatters with the Gloss tab.
- **Session history (both tabs):** Gloss/Prompts sessions are persisted and re-openable. Shared session-lifecycle state machine + history list UI live in `GlossTab.qml` / `PromptsTab.qml`, the shared delegate `bridges/assets/qml/HistoryListItem.qml` + helper `bridges/assets/qml/HistoryUtils.qml`, the bridge functions in `bridges/src/sutta_bridge.rs` (`get_history_json_background` / `save_history_session_background` / `save_history_session_blocking` / `delete_history_item` / `clear_history` + `historyListReady`/`historySaved`/`historyChanged` signals), and the `gloss_prompts_history` table CRUD in `backend/src/db/appdata.rs`. App-close flush is wired in `SuttaSearchWindow.qml` `onClosing` + tab `Component.onDestruction`. Full design + gotchas: [docs/gloss-prompts-history.md](./docs/gloss-prompts-history.md).

### Platform Integration
- **Mobile Detection:** `backend/src/lib.rs:427` - `is_mobile()`
- **Bridge threading helper:** `bridges/src/lib.rs` — `queue_or_log(&qt_thread, "file::fn", closure)`. **All new bridge code must use it instead of `qt_thread.queue(...)` with `.unwrap()` or `let _ =`.** Bridge objects are per-engine, and the secondary windows are destroyed on close, so `ThreadingQueueError::ObjectDestroyed` is a live path: `.unwrap()` panics the worker thread and `let _ =` loses the completion signal with nothing in `log.txt`. All 123 existing call sites across `sutta_bridge.rs`, `asset_manager.rs`, `dictionary_manager.rs`, `audio_manager.rs`, `prompt_manager.rs` and `storage_manager.rs` were converted. Log **and continue** — an early return would skip cleanup that still has to run. See [docs/window-lifecycle-and-reuse.md](./docs/window-lifecycle-and-reuse.md) §5c
- **Storage Management:** `bridges/src/storage_manager.rs`
- **Relocated storage recovery (mobile):** `backend/src/lib.rs` - `StorageState` / `storage_path_state()` (the read-only four-state predicate, run before `init_app_globals()`), `get_simsapa_internal_app_root_path()` (non-creating root), `scan_storage_candidates()` + `same_path()` + `LOW_SPACE_THRESHOLD_MB` (tier-1 classification policy), `ensure_no_empty_db_files(sweep: bool)`; `backend/src/storage_probe.rs` - `probe_storage_location()` (tier-2 write/SQLite probe, dialog-only); `backend/src/db/mod.rs` - `record_storage_path_state()` and the top-level `storage_path` field in `get_startup_db_report_json()`; `cpp/utils.cpp` - `get_app_data_storage_paths()` + `append_unmatched_storage_volumes()` (Android volume enumeration); `cpp/gui.cpp::start()` - the ordering and the startup branch. See [docs/relocated-storage-recovery.md](./docs/relocated-storage-recovery.md)
- **Run Storage Diagnostics (user-initiated report):** `backend/src/storage_diagnostics.rs` - `run_storage_diagnostics()` (the entry point; **exactly one caller**, the bridge invokable — no CLI, no HTTP route) and the six sections it assembles: `collect_storage_location()` (A), `select_probe_dir()` + `run_primitive_probes()` (B — `flock` / **`mmap` go-no-go** / atomic-write / read-write, each with elapsed time and a `Drop`-guard cleanup of its `simsapa-*` probe file), `collect_index_inventory()` (C — **its lock-file reading must be taken before section D runs**, since D's reader creates `.tantivy-meta.lock`), `run_current_opens()` (D), `run_wrapper_opens()` (E — the same open through the candidate fix, plus `num_docs` and both `QUERY_TERMS` against every index), `collect_searcher_state()` (F), and the pure `derive_verdict()` / `render_report()`. Supported by `backend/src/lib.rs` - `record_searcher_open_failure()` / `clear_searcher_open_failures()` / `searcher_open_failures()`, and `backend/src/search/searcher.rs` - `begin_open_session()` (called by **both** constructors) + `index_counts()`. UI: `bridges/src/sutta_bridge.rs::run_storage_diagnostics()` → `storageDiagnosticsCompleted(success, summary)`, `bridges/assets/qml/StorageDiagnosticsDialog.qml` (one instance in `SuttaSearchWindow.qml`, `Qt.ApplicationModal`, owns the run), opened from `AboutDialog.qml` and `DatabaseValidationDialog.qml`. See [docs/storage-diagnostics.md](./docs/storage-diagnostics.md)
- **Lenient Tantivy `Directory` (shipped; the fulltext fix):** `backend/src/search/lenient_directory.rs` - `LenientLockMmapDirectory` (delegates every `Directory` method to `MmapDirectory` except `acquire_lock`, which falls back to a process-internal `Condvar` lock when the volume cannot do advisory locking), `probe_flock_support()` / `flock_support_for_dir()` (per-directory cached `FlockSupport`) + `flock_probe_count_for_dir()`, `normalize_lock_key()` (one shared key for both the cache and the fallback table; `canonicalize()` with a lexical-absolutise fallback, never a skipped entry), and `LockPathTaken` + `lock_paths()` (**every distinct route**, not just the last). Wired into `searcher.rs::open_single_index` (with `Index::open` + `ReloadPolicy::Manual`) and the three `indexer.rs` write sites. Honest reporting lives in `backend/src/fulltext_status.rs`; the benchmark is `backend/tests/test_lenient_directory_benchmark.rs`. See [docs/fulltext-index-storage-and-file-locking.md](./docs/fulltext-index-storage-and-file-locking.md)
- **Asset Management:** `bridges/src/asset_manager.rs`
  - **Download & Extract:** `download_urls_and_extract()` - Downloads tar.bz2 files and extracts to app-assets
  - **Language Support:** `get_available_languages()` - Returns list of downloadable language codes from LANG_CODE_TO_NAME
  - **Language Initialization:** `get_init_languages()` - Reads download_languages.txt for pre-configured languages
  - **Language Import:** `import_suttas_lang_to_appdata()` - Imports suttas from language databases into appdata
- **Linux Desktop Launcher:** `backend/src/helpers.rs:910` - Automatic .desktop file creation for AppImage integration
  - **AppImage Detection:** `backend/src/helpers.rs:887` - `is_running_from_appimage()`
  - **Desktop File Creation:** `backend/src/helpers.rs:943` - `create_or_update_linux_desktop_icon_file()`
  - **Qt Integration:** `cpp/gui.cpp:93` - Calls desktop file creation during startup
  - **Desktop Filename Setting:** `cpp/gui.cpp:111` - Sets Qt desktop filename for proper integration

### Audio (Chanting Practice)
- **Pure-Rust audio stack** (replaced Qt Multimedia / FFmpeg for 16 KB Android
  compliance — see [docs/pure-rust-audio-backend.md](./docs/pure-rust-audio-backend.md)):
  - **Recorder:** `backend/src/audio/recorder.rs` — cpal capture → canonical PCM → FLAC (`flacenc`).
  - **Player:** `backend/src/audio/player.rs` — symphonia decode (FLAC + MP3) → cpal output; `PlaybackCore` holds the cpal-independent cursor/seek/range/loop logic (unit-tested).
  - **Format:** `backend/src/audio/format.rs` — canonical mono/16-bit/48 kHz constants + downmix/resample helpers.
  - **Bridge:** `bridges/src/audio_manager.rs` — instantiable `AudioManager` QObject (one per `RecordingPlaybackItem`); record/play/seek/range invokables, position/state via a background poll thread marshalled with `crate::queue_or_log()`.
  - **QML:** `bridges/assets/qml/RecordingPlaybackItem.qml` — recording/playback UI (no `QtMultimedia`).
  - **Waveform:** `backend/src/waveform.rs` — `get_waveform_peaks()` / `get_audio_duration_ms()` (symphonia; FLAC + MP3).
  - **Android JNI init:** `backend/src/lib.rs` `init_android_context()` (called from `cpp/gui.cpp`) registers Qt's JavaVM + Activity with `ndk_context` so cpal's AAudio backend works.
  - **Mic permission:** native via `cpp/android_helpers.*` + `AssetManager` (not Qt Multimedia).
  - **Platform link libraries:** the Rust staticlib carries no `#[link]` directives, so `CMakeLists.txt` names each platform's audio libraries (ALSA, AAudio, `CoreAudio` + `AudioToolbox`). macOS minimum is 14.2 (`CMAKE_OSX_DEPLOYMENT_TARGET`, forwarded to cargo and read by `build-macos.sh`). Table: [docs/pure-rust-audio-backend.md](./docs/pure-rust-audio-backend.md).

### File Saving (user "Save As…")
- **Binary content:** `save_bytes_to_folder(folder_url, filename, bytes)` is the shared writer under both the text `save_file` and the binary exports (`export_gloss_docx` / `export_chat_docx`); it runs the same desktop/SAF scheme dispatch. Its `SaveFolder` is a `Send` form of the picked folder, so a worker thread can write too (the sutta page export, `sutta_page_export_background()`).
- **Scheme dispatch:** `bridges/src/sutta_bridge.rs` `save_file` / `check_file_exists_in_folder` branch on `folder_url.scheme()` — Android `content://` (Storage Access Framework tree URI) → the JNI writer, otherwise `qurl_to_local_path` + `save_to_file_checked` (`backend/src/lib.rs`, `std::fs`). `save_file` returns the real write outcome (was previously always `true`).
- **Android SAF reader/writer:** `backend/src/android_saf.rs` (`#[cfg(target_os = "android")]`) — write: `write_to_tree_uri` / `child_exists` / shared `find_child_doc_uri` / `mime_from_filename`; read: `probe_document_uri` / `document_metadata` / `copy_document_to_path` (chunked `ContentResolver.openInputStream`) and the shared `parse_uri`. Via `ContentResolver`/`DocumentsContract` JNI (jni 0.21), reusing the `ndk_context` set up by `init_android_context`. Create-or-truncate overwrite parity; pass the fully-encoded `folder_url.to_encoded()`. **No desktop compile and no test in this repo ever sees this file** — cross-check with `cargo check --lib --target aarch64-linux-android` after any edit. Docs: [docs/android-file-saving-saf.md](./docs/android-file-saving-saf.md), [docs/dictionary-import-pipeline.md](./docs/dictionary-import-pipeline.md).
- **Android SAF reader:** the same file's `probe_document_uri(uri, cap_bytes)` — `ContentResolver.openInputStream` (**never** `QFile(content_uri)`, which only handles `content://`), `OpenableColumns` display name + size, a **capped** discard-read with separate open/read timings. `attach()` was split into `attach_resolver` + `attach_tree` for it, because a plain document URI has no tree document id. The `to_encoded()` rule is identical to the write side. Currently wired **only** into the File Selection Test diagnostic; it is the import fix in its final location, awaiting the phase-2 migration of the four picker call sites. Docs: [docs/file-selection-test.md](./docs/file-selection-test.md).
- **File Selection Test (user-initiated diagnostic):** `backend/src/picker_url.rs` (classifier + report builder + `set_raw_pick_listener` hook), `backend/src/android_saf.rs::probe_document_uri`, `cpp/android_raw_pick.{h,cpp}` (the app's own `ACTION_OPEN_DOCUMENT`, request code `51305`, the **only** file including private Qt API), `bridges/src/sutta_bridge.rs` (`run_file_selection_test(url: &QUrl)`, `start_file_selection_test_raw_pick()`, `on_raw_pick_finished()`, `fileSelectionTestCompleted`), `bridges/assets/qml/AboutDialog.qml` (button + unfiltered `FileDialog` + result `MessageDialog`; this dialog owns the run, unlike the storage diagnostics). **One press opens one picker, chosen by platform** — desktop gets Qt's `FileDialog`, Android its own intent, because Qt's helper destroys the raw URI before app code runs. Output is a `FILE-SELECTION-TEST:` block in `log.txt`; there is no results window. **The same report builder now serves the real dictionary import** (`PickReport::DictionaryImport` → a `DICTIONARY-IMPORT-PICK:` prefix, no 4 MB read), and the raw picker is the import's **fallback** when Qt's `FileDialog` returns an empty URL — so the private-Qt include is no longer confined to the diagnostic, by a decision recorded in the PRD's §11 Q0a. Docs: [docs/file-selection-test.md](./docs/file-selection-test.md), [docs/dictionary-import-pipeline.md](./docs/dictionary-import-pipeline.md).

### AI Integration
- **Prompt Manager:** `bridges/src/prompt_manager.rs` - AI API communication and request handling (`prompt_request` / `prompt_response`, plus `word_selection_request` / `word_selection_response` for the Gloss tab; fixed 180 s HTTP timeout). The per-model fns route through the single-model walk (bounded same-model retry, never switches models); the sequential fns (`sequential_prompt_request`, `sequential_word_selection_request`, `sequential_prompt_request_with_messages`, `cancel_sequential_requests`, `sequentialProgress`) drive the fallback engine. The Qt-free engine core (provider-request layer, `run_walk_blocking` / `run_single_model_walk`, batching/pacing constants) is in `backend/src/ai_engine.rs` (the backend's `ai` feature); PromptManager keeps only its `CancelState` + Qt-signal wrappers, and the `/word_selection_ws` API route drives the same engine over an `Arc<AtomicBool>` cancel.
- **Model management & fallback:** `backend/src/provider_models_update.rs` (shared, keyless model-list update from models.dev + OpenRouter/SambaNova native endpoints; used by the CLI `update-provider-models` and the in-app "Update Model Lists" button `SuttaBridge::update_model_lists` + `modelListsUpdated`), `backend/src/ai_error.rs` (`AiErrorKind` / `AiRequestError`, the `{"ai_error": …}` envelope; QML side `bridges/assets/qml/AiErrorUtils.qml`), `backend/src/ai_fallback.rs` (the pure `run_fallback_walk`: fallback order, provider/model skips, 5 retry rounds at 10/20/30/40/50 s, cancellation). `backend/src/anthropic_messages.rs` (the Anthropic Messages request body and `stop_reason`-aware reply interpretation; Anthropic requests are sent with plain `reqwest`, not rig-core). `backend/src/openai_responses.rs` (the same for OpenAI's Responses API: no `temperature` for reasoning models, assistant turns as input messages). `backend/src/chat_completions.rs` (the same for the OpenRouter and DeepSeek Chat Completions: errors returned with HTTP 200, `null` content, replies cut short by `finish_reason`, empty replies). Global usage lists (`ai_fallback_sequence` / `ai_parallel_prompts` in `AppSettings`, sync + `reconcile_model_usage_lists` in `app_data.rs`) are edited in `bridges/assets/qml/ModelUsageLists.qml` inside `ModelsDialog.qml`. Per-feature mode settings: `gloss_ai_translate_mode` / `prompts_request_mode` (`AiRequestMode`). Full design: [docs/ai-model-management-and-fallback.md](./docs/ai-model-management-and-fallback.md).
- **Translation Requests:** Sequential (one request walking the Fallback sequence) or Parallel (one request per enabled Parallel-prompts model) per the tab's mode combobox; retry/fallback logic lives in Rust, not QML.
- **Markdown Processing:** Built-in markdown to HTML conversion for AI responses
- **Export Integration:** AI translations / responses included in HTML, Markdown, Org-Mode, DOCX, and JSON exports. The Gloss and Prompts text/DOCX formatting is Rust-side (`backend/src/text_export.rs`, `backend/src/docx_export.rs`, shared types in `backend/src/export_types.rs`), driven by the `gloss_export_data()` / `chat_export_data()` JSON collected in QML.
- **Gloss AI word selection:** picks the dictionary sense of an ambiguous word. Resolution chain (`user` cache row → `built-in` row → set phrase → `ai` row → AI request → unresolved) in `backend/src/helpers.rs` (`resolve_gloss_word_selection`, `GlossResolutionData`, `gloss_option_uid_matches` — accepts both uid lanes: the numeric `12463/dpd` option uid and the lemma-based `ārāma-4/dpd` curated form). Cache key = `(gloss_cache_word_key(word), gloss_context_hash(normalize_gloss_context(example_sentence)))`. Request assembly / batching / status UI / saved-toggle in `bridges/assets/qml/GlossTab.qml`; settings dialog `bridges/assets/qml/GlossWordSelectionDialog.qml` (on/off only — the model comes from the Fallback sequence); response parsing `parse_word_selection_response` (a truncated reply is caught earlier by `validate_word_selection_response_shape` and re-tried by the engine). Bridge fns in `bridges/src/sutta_bridge.rs`: `get_gloss_word_selection_settings_json` / `set_gloss_word_selection_settings_json`, `save_gloss_word_cache`, `delete_gloss_word_cache`, `gloss_word_cache_count`, `clear_gloss_word_cache`, `annotate_gloss_words_json`, `parse_word_selection_response`, `get_default_system_prompt`, `export_gloss_docx`, `export_gloss_session_json`, `import_gloss_word_cache`, `open_gloss_session_export`. Full design + gotchas: [docs/gloss-ai-word-selection.md](./docs/gloss-ai-word-selection.md).

### Configuration & Settings
- **App Settings:** `backend/src/app_settings.rs` — also `gloss_word_selection_enabled` / `_provider` / `_model` (the Gloss AI word-selection model, empty/disabled by default) and the `system_prompts` map, whose built-in defaults (incl. the two Gloss word-selection prompts) are merged into existing user settings on load — a missing default key is inserted without overwriting edits, and `get_default_system_prompt` backs the "Reset to Default" button in `SystemPromptsDialog.qml`. Includes `search_last_mode: IndexMap<String, String>` keyed by area name (`"Suttas"` / `"Dictionary"` / `"Library"`); per-area defaults applied at read time (`"Combined"` for Dictionary, `"Fulltext Match"` for Suttas/Library) via `AppData::get_last_search_mode(area)` / `set_last_search_mode(area, mode)`. Surfaced to QML as `SuttaBridge.get_last_search_mode` / `set_last_search_mode` (area-generic).
- **Theme Colors:** `backend/src/theme_colors.rs`
- **Directory Paths:** `backend/src/lib.rs:131` - `AppGlobalPaths`
- **Portable-mode path resolution:** `backend/src/lib.rs` - `init_dotenv()` also
  loads `config.txt` from the running executable's own directory (via
  `exe_dir()`), in addition to the CWD `.env`/`config.txt` and the
  `get_create_simsapa_dir()` `config.txt`; `dotenvy` non-override semantics keep
  an explicit `SIMSAPA_DIR` env var authoritative. When `SIMSAPA_DIR` is a
  **relative** value (the portable installer writes `SIMSAPA_DIR=../SimsapaData`),
  `resolve_simsapa_dir()` joins it onto `exe_dir()` and collapses `..` with
  `normalize_lexically()` (never `std::fs::canonicalize()`, which yields `\\?\`
  paths on Windows); absolute values are used as-is. This makes a portable USB
  install survive drive-letter changes. The Windows installer
  (`simsapa-installer.iss`) offers Standard vs Portable modes; see
  [docs/windows-portable-install.md](./docs/windows-portable-install.md).

### Database Upgrade Flow
The app uses a single `appdata.sqlite3` for both seeded content and user-generated data. User-generated rows are tagged with `is_user_added = true` (runtime default); bootstrap-seeded rows are inserted with `is_user_added = false`. Export/import filters on that column.

When the user triggers a database upgrade:

1. **Prepare for Upgrade:** `bridges/src/sutta_bridge.rs` - `prepare_for_database_upgrade()`
   - Exports user data via `export_user_data_to_assets()` in `backend/src/app_data.rs`
   - Creates marker files: `delete_files_for_upgrade.txt`, `auto_start_download.txt`, `download_languages.txt`

2. **Export User Data:** `backend/src/app_data.rs` - `export_user_data_to_assets()`
   - Creates `import-me/` folder in app_assets_dir
   - Exports `app_settings.json` - user's application settings
   - Exports `download_languages.txt` - selected language codes for re-download
   - Exports per-table SQLite files filtered by `is_user_added = true`: `appdata-books.sqlite3`, `appdata-bookmarks.sqlite3`, `appdata-chanting.sqlite3`
   - Exports user-imported dictionaries to `user_dictionaries.sqlite3` (`export_user_dictionaries()`): `dictionaries`, `dict_words` and `dict_resources` (the `res/` CSS/JS/images), restored with re-keyed ids

3. **User Restarts App**

4. **Startup Detection:** `cpp/gui.cpp` - `check_delete_files_for_upgrade()`
   - `backend/src/lib.rs` - Checks for marker file, deletes old databases

5. **Download New Databases:** `bridges/assets/qml/DownloadAppdataWindow.qml`
   - Auto-starts download if `auto_start_download.txt` marker exists
   - Pre-fills language selection from `download_languages.txt`

6. **User Restarts After Download**

7. **Import User Data:** `cpp/gui.cpp` - `import_user_data_after_upgrade()`
   - Called after `init_app_data()` on startup
   - `backend/src/app_data.rs` - `import_user_data_from_assets()`
     - Imports app settings from `import-me/app_settings.json`
     - Imports user books, bookmarks, and chanting data from the per-table files
     - Rebuilds the library index of each restored book's language (`indexer::index_restored_books()`): the upgrade's new `index/` holds only the bundled books and a current `VERSION`, so nothing else would add them. Skipped when `index/` is absent (the app then builds every index)
     - Cleans up the `import-me/` folder, keeping `user_dictionaries.sqlite3`
   - The user-imported dictionaries snapshot is restored afterwards by the startup
     reconcile (`dict_index_reconcile::reconcile_dict_indexes` →
     `AppData::import_user_dictionaries`), behind `DictionaryIndexProgressWindow`,
     because restoring 100k+ words would otherwise look like the app not starting

The CLI runs the same procedure in one run, without a restart: `simsapa setup` for an incompatible database, `simsapa db-upgrade` for a newer compatible release (`backend_cli/src/setup.rs`, `backend_cli/src/db_upgrade.rs`). See [docs/backend-cli-and-npm-package.md](./docs/backend-cli-and-npm-package.md).

### Sutta Language Removal and Index Cleanup
Removing sutta languages in the Sutta Languages window (`bridges/assets/qml/SuttaLanguagesWindow.qml` → `bridges/src/asset_manager.rs` `remove_sutta_languages()` → `backend/src/db/appdata.rs` `remove_sutta_languages()`) deletes the language's `suttas` rows (children via CASCADE) and appends each removed code to the `remove_lang_index_dirs.txt` marker file (`append_remove_lang_index_marker()` in `backend/src/lib.rs`). The orphaned per-language fulltext index folder (`index/suttas/<lang>/`) cannot be deleted in-session — the open fulltext searcher still holds the Tantivy files (Windows file locks). On the next startup, `cpp/gui.cpp` calls `check_remove_lang_index_dirs()` (`backend/src/lib.rs`) before any searcher is opened; it removes the listed folders and then the marker (keeping the marker for retry if a removal fails). Without this cleanup, `FulltextSearcher::open_indexes()` re-opens every subdirectory of `index/suttas/` and returns ghost results for suttas no longer in the database. When rows were deleted it also writes `vacuum_appdata.txt`, and `check_vacuum_appdata()` compacts the database at the next start, before `init_app_data()`, behind `AppdataVacuumWindow.qml` (`backend/src/appdata_vacuum.rs`).

### Remove App Database and Assets
Settings → General → Database → "Remove App Database and Assets..." (`bridges/assets/qml/AppSettingsWindow.qml`) asks for confirmation, with an "Export my data first" checkbox (checked by default). On Yes, `AssetManager.schedule_remove_app_assets(keep_user_data_export)` (`bridges/src/asset_manager.rs`) first writes the `remove_app_assets.txt` marker in `simsapa_dir`, outside the folder it removes (`write_remove_app_assets_marker()` in `backend/src/lib.rs`). The content `keep-user-data-export` asks to keep the export. The marker is written **before** the export, because every start imports any `import-me/` folder: an export left without a scheduled removal (the app quit or killed mid-export) would be imported into the current databases. With the checkbox, `export_user_data_for_removal()` then runs `AppData::export_user_data_to_assets()`, the same export as a database upgrade, on a background thread and emits `userDataExportFinished`; the settings window refuses to close while it runs. If the export fails, the user chooses Remove Anyway (keep the partial export) or Cancel. Cancel calls `cancel_remove_app_assets()`, which removes the marker and then `discard_user_data_export()`. A `user_dictionaries.sqlite3` that was there before the export is a pending import and is kept. The flow ends by quitting the app. The folder cannot be removed in-session: the database connections and the fulltext searcher hold its files open (Windows file locks). On the next start `check_remove_app_assets()` removes `app-assets/` before `ensure_no_empty_db_files()` records the database presence. In keep mode it removes every entry except `import-me/`, `download_languages.txt` and `download_select_sanskrit_bundle.txt`. Like the other destructive sweeps, it runs only when the storage path is reachable, and it keeps the marker to retry if the removal fails. The app then shows the first-run download window, with the exported languages preselected, and the following start imports `import-me/` as after an upgrade. The `simsapa` CLI full preamble (`backend_cli/src/startup.rs`) runs the same sweep and counts the marker as pending startup work. Tests: `backend/tests/test_remove_app_assets.rs`.

### One-Shot Legacy Userdata Bridge (removed at 1.0.0)
Historically the app maintained a separate `userdata.sqlite3`, and a one-shot bridge in `export_user_data_to_assets()` / `import_user_data_from_assets()` migrated it into `appdata.sqlite3` for alpha testers upgrading from that era. **The whole chain was removed at 1.0.0** (`export_from_legacy_userdata`, `has_legacy_userdata`, `legacy_userdata_path`, the defensive tail pass, `cleanup_stale_legacy_userdata()` and its `cpp/gui.cpp` call). It was the one genuine blocker to a Diesel-only migration mechanism: it operated on a database with tables but no `__diesel_schema_migrations` ledger, which is exactly the input `run_pending_migrations()` hard-fails on — and 1.0.0 is a clean-reinstall release, so no user is expected to still hold a legacy `userdata.sqlite3`. See [docs/database-migrations.md](./docs/database-migrations.md) §3.

### User Dictionary Management (StarDict/GoldenDict import / delete / rename)

**The import pipeline (pick → stage → probe → choose → import) has its own doc: [docs/dictionary-import-pipeline.md](./docs/dictionary-import-pipeline.md).** It covers the async staging in `backend/src/import_staging.rs` (the `readAll()`-on-the-UI-thread defect is **fixed**; do not reintroduce it), the Android raw-picker fallback and its `DICTIONARY-IMPORT-PICK:` log block, the extraction-free `.ifo` probe, **bundle archives** (one zip = N dictionaries, the member decided once by the probe), the typed `ScanReport { candidates, rejections }`, and who owns each temporary file. §12 covers the **Available** section — the curated download-and-import list, which resolves an upstream release tag, downloads into the same staging folder and joins the existing batch at the import stage without ever calling `scan_source`.

Users import, rename, and delete their own StarDict/GoldenDict dictionaries from `bridges/assets/qml/DictionariesWindow.qml` (launched via `cpp/dictionaries_window.cpp`). The bridge is `bridges/src/dictionary_manager.rs` (`DictionaryManager`, registered as a QmlModule; qmllint stub `bridges/assets/qml/com/profoundlabs/simsapa/DictionaryManager.qml`); mutating ops route through `backend/src/dictionary_manager_core.rs`, which holds the global `DICT_MGR_LOCK`. PRD: [tasks/prd-dictionaries-window-progress-frames.md](tasks/prd-dictionaries-window-progress-frames.md).

- **Progress-frame UI:** `DictionariesWindow.qml` is a `StackLayout { id: views_stack }` of full-window `Frame`s — Idx 0 list, Idx 1 delete progress, Idx 2 import progress, Idx 3 rename progress, Idx 4 shared completion/summary (`Quit` → `Qt.quit()`), Idx 5 shared error (`OK` → list), Idx 6 download progress (the Available run). **The indices are literals at every call site, so a new frame is appended, never inserted.** `onClosing` ignores the window close while `views_stack.currentIndex` is 1/2/3/6 (a write or a download is in progress). Modeled on `DownloadAppdataWindow.qml`.
- **Worker threads + signals:** `stage_picked_file` / `stage_picked_uri`, `scan_source`, `import_zip`, `delete_dictionary`, and `rename_label` each spawn a worker thread and report via `qt_thread.queue` signals. Staging: `stagingProgress(done_bytes: f64, total_bytes: f64)` (throttled to 100 ms; **`f64` because a byte count need not fit an `i32`**), `stagingFinished(path)`, `stagingFailed(message)` — a cancel travels the *failed* channel and is told apart by a flag QML set itself, never by matching the message. Scan: `scanFinished(report_json)` (a `ScanReport` object, **not** a bare array), `scanFailed(message)`. Import: `importProgress(stage, done, total)`, `importFinished(dictionary_id, label, inserted_count, elapsed_ms)`, `importFailed(message)`, `importCancelled(message, inserted_count)`. Delete: `deleteFinished(dictionary_id, label, removed_count, elapsed_ms)`, `deleteFailed(message)`. Rename: `renameFinished(dictionary_id, old_label, new_label, elapsed_ms)`, `renameFailed(message)`. Each invokable quick-fails synchronously (bogus id / busy) with an error string; success returns `"ok"`.
- **Available dictionaries (download and import):** the list frame's **Available** section renders `available_filtered()` — the resolved catalogue minus every label already imported — through `bridges/assets/qml/AvailableDictionaryRow.qml` (checkbox, name, label, entry count, size; plain typed properties, the delegate maps `modelData` onto them). `refresh_available_dictionaries()` resolves the catalogue on a worker and emits `availableDictionariesReady(items_json)` (`{ repo, tag, tag_source, items }`); `download_available(labels: QStringList)` runs one worker over the labels in catalogue order, emitting `availableDownloadProgress(label, done_bytes: f64, total_bytes: f64)` / `availableDownloadFinished(label, path)` / `availableDownloadFailed(label, message)` per label with **no terminal signal** (QML counts outcomes against the run length); `abort_available_download()` sets the third cancel flag, `download_cancel`. The QML state machine is `start_download_run` → `advance_download` → `finish_download_phase` (the one ending; hands `pending_import_items` to `start_batch()`) / `cancel_download_run`. Read the selection through `checked_offered()`, never `checked_labels`. Keep-screen-on holder: `dictionary-download-batch`.
- **Import abort:** `abort_import()` flips an `Arc<AtomicBool>` (`import_cancel`) checked between insert chunks in `backend/src/stardict_parse.rs::import_stardict_as_new`. `chunk_size = 1000` doubles as the progress-tick cadence and the abort checkpoint; each chunk commits in its own transaction so aborted partial rows survive (and the parent `dictionaries` row is kept) for the next startup reconcile. Abort returns `ImportOutcome { cancelled: true, inserted, .. }` and routes to the summary frame; it does NOT call `delete_dictionary_by_label`.
- **Delete:** single `DELETE FROM dictionaries WHERE id = ?` relying on the `dict_words.dictionary_id` FK `ON DELETE CASCADE` (migration `…/2025-05-03-143320_create-tables/up.sql:42`). `count_words_for_dictionary` is read before the delete to report `removed_count`. Indeterminate progress bar, no abort. A pending upgrade snapshot (`import-me/user_dictionaries.sqlite3`) is pruned of the label, its words and its resources too (`app_data::remove_label_from_user_dictionaries_snapshot`, file removed once empty), otherwise the startup restore would re-create the dictionary.
- **Replace = delete-then-import:** `import_user_zip` rejects a label collision, so `DictionaryImportDialog.onReplace_requested` deletes first (Idx 1) then chains into the import via the async `onDeleteFinished` (`replace_pending` flag + stashed zip/label/lang), rather than calling import directly.
- **Rename:** `DictionaryEditDialog` emits `rename_requested(dictionary_id, old_label, new_label)` (no direct bridge call); the window switches to Idx 3 and calls `rename_label`. `rename_user_dictionary` sets `indexed_at = NULL` so the next reconcile re-indexes. The rename SQL is `db::dictionaries::rename_dictionary_label_in(conn, old, new)`, applied to the live DB and to a pending upgrade snapshot (`app_data::rename_label_in_user_dictionaries_snapshot`).
- **Startup reconcile:** `start_reconcile()` drives `bridges/assets/qml/DictionaryIndexProgressWindow.qml` (shown by `cpp/gui.cpp` before `SuttaSearchWindow`) via `reconcileProgress(stage, done, total)` / `reconcileFinished()`. A pending `import-me/user_dictionaries.sqlite3` snapshot makes `reconcile_needed()` true and is restored first; a snapshot dictionary whose label already exists in the live DB is skipped together with its words, so the snapshot is always consumed (`RestoringDictionaries` → `"Restoring imported dictionaries: <done>/<total> words"`). `reconcile_progress_to_signal` formats `IndexingDictionary` as `"Indexing: <i>/<n> <label>, <done>/<total> words"`. Indexing ticks every 1000 words (`backend/src/search/indexer.rs:715`); orphaned Tantivy entries from deleted dictionaries are cleaned by the `DroppingOrphans` pass. Reconcile is not cancellable.

## Build Commands Quick Reference

### Development Build
- **Full Build:** `make build -B` — always through the `Makefile`. Every build
  target is wrapped in `scripts/qmltypes-guard.sh`, which re-runs the build once
  when the bridge API changed, because `qmlcachegen` bakes `QMetaObject` method
  indexes taken from a `plugin.qmltypes` that `qmltyperegistrar` rewrites later
  in the same build. Without it, adding or removing a `#[qinvokable]` /
  `#[qsignal]` ships a binary that segfaults on startup in
  `QMetaObject::methodOffset()`. A bare `cmake --build` bypasses the guard. See
  [docs/qmltypes-aot-staleness.md](./docs/qmltypes-aot-staleness.md).
- **Run Application:** `make run`
- **TypeScript Build:** `npx webpack`
- **Sass Build:** `make sass`
- **Backend Tests:** `cd backend && cargo test`
- **API / CLI Tests:** `cd api && cargo test`, `cd backend_cli && cargo test` (all Rust crates: `make rust-test`)
- **QML Tests:** `make qml-test`
- **CLI:** `make cli` (debug), `make cli-release` (host), `make cli-linux-x64` / `cli-linux-arm64` (musl via cargo-zigbuild) / `cli-darwin-arm64` / `cli-win32-x64` → `dist/cli/<platform>/`; `make npm-packages` packs `dist/npm/*.tgz` (never publishes)

### Distribution Packages

#### Versions
- **Show / set:** `scripts/set-version.py` (show every place, exit 1 on a
  disagreement), `--app`, `--db`, `--android-code`, `--dpd-fallback`,
  `--dry-run`. It writes each place in its own form (`v` prefix or not). The
  places are its `PLACES` table; see [docs/versions.md](./docs/versions.md).

#### Linux AppImage
- **Build AppImage:** `make appimage -B`
- **Clean rebuild:** `make appimage-rebuild`
- **Clean only:** `make appimage-clean`

#### macOS Bundle & DMG
- **Build DMG:** `make macos -B`
- **App bundle only:** `make macos-app` (skips DMG creation)
- **Clean rebuild:** `make macos-rebuild`
- **Clean only:** `make macos-clean`

#### Windows Installer
- **Build Installer:** `powershell -ExecutionPolicy Bypass -File build-windows.ps1` or `make windows`
- **Clean rebuild:** `make windows-rebuild`
- **Clean only:** `make windows-clean`
- **Quick Start:** See [WINDOWS_QUICK_START.md](WINDOWS_QUICK_START.md)
- **Full Guide:** See [WINDOWS_BUILD_GUIDE.md](WINDOWS_BUILD_GUIDE.md)
- **Requirements:**
  - Qt 6.9.3 installed at `C:\Qt\6.9.3\msvc2022_64`
  - CMake and Ninja (from Qt installation or system PATH)
  - Rust toolchain: `x86_64-pc-windows-msvc`
  - Inno Setup 6 for installer creation
- **Output:**
  - `dist\simsapadhammareader.exe` (with Qt dependencies)
  - `Simsapa-Setup-{version}.exe` (installer)
- **Note:** Use `-ExecutionPolicy Bypass` to run PowerShell scripts if you get "scripts disabled" error

## Data Flow
1. **User Input** → QML Components → C++ Event Handlers
2. **C++ Bridge** → CXX-Qt Bindings → Rust Backend Functions  
3. **Rust Backend** → Database Queries → Content Processing
4. **Response Path** → Rust Results → C++ Bridge → QML Display

## Key External Dependencies
- **Qt6** - GUI framework and QML runtime
- **Diesel** - Rust ORM for SQLite database operations
- **CXX-Qt** - Rust-C++ interoperability layer
- **StarDict** - Dictionary format support
- **TinyTemplate** - HTML template engine
