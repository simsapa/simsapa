#include <cstdio>
#include <sstream>
#include <thread>

#include <QUrl>
#include <QDir>
#include <QMenu>
#include <QIcon>
#include <QAction>
#include <QObject>
#include <QString>
#include <QSysInfo>
#include <QSystemTrayIcon>
#include <QApplication>
#include <QMainWindow>
#include <QEventLoop>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>

// #include <QtWebView/QtWebView>
// #include <QtWebEngineQuick/qtwebenginequickglobal.h>

#include "errors.h"
#include "utils.h"
#include "window_manager.h"
#include "storage_recovery_window.h"
#include "dpd_upgrade_window.h"
#include "global_hotkey_manager.h"
#include "system_palette.h"
#include "screen.h"

#include <QClipboard>
#include <QKeySequence>
#include <QMessageBox>
#include <QRegularExpression>
#include <QTimer>

#ifdef Q_OS_ANDROID
#include <QJniEnvironment>
#include <QJniObject>
#include <QCoreApplication>
#endif

extern "C" void start_webserver();
extern "C" void shutdown_webserver();
extern "C" bool appdata_db_exists();
extern "C" void ensure_no_empty_db_files(bool sweep);
extern "C" int storage_path_state_c();
extern "C" char* recorded_storage_path_c();
extern "C" bool storage_scan_log_requested_c();
extern "C" bool peek_auto_start_download_c();
extern "C" bool peek_auto_start_dpd_upgrade_c();
extern "C" void log_storage_scan_c(const char* enumeration_json);
extern "C" void check_delete_files_for_upgrade();
extern "C" void check_remove_lang_index_dirs();
extern "C" void check_vacuum_appdata();
extern "C" bool vacuum_appdata_pending_c();
extern "C" void check_remove_app_assets();
extern "C" void remove_download_temp_folder();
extern "C" void init_app_globals();
extern "C" void init_app_data();
#ifdef Q_OS_ANDROID
extern "C" void init_android_context(void* java_vm, void* context);
#endif
extern "C" void import_user_data_after_upgrade();
extern "C" void check_and_configure_for_first_start();
extern "C" bool reconcile_dict_indexes_needed_c();
extern "C" void reconcile_dict_indexes_blocking_c();
extern "C" void create_or_update_linux_desktop_icon_file_ffi();

extern "C" char* get_desktop_file_path_ffi();
extern "C" void free_rust_string(char* s);
extern "C" void dotenv_c();
extern "C" bool find_port_set_env_c();

extern "C" void log_info_c(const char* msg);
extern "C" void log_error_c(const char* msg);
extern "C" void log_info_with_options_c(const char* msg, bool start_new);

extern "C" bool global_hotkeys_enabled_c();
extern "C" char* get_global_hotkey_dictionary_lookup_c();

// Mobile rendering troubleshooting toggles. Read from settings before the
// QApplication is constructed (see bridges/assets/qml/AppSettingsWindow.qml →
// "Rendering" section). Each maps to a Qt env var that must be set before
// QApplication, so changes only take effect after an app restart.
extern "C" bool render_loop_basic_c();

// Theme link colours, applied to the application palette before the QML engine
// loads. See the comment on `theme_link_colors_c()` in backend/src/lib.rs and
// on `set_app_palette_link_colors()` in cpp/system_palette.h.
extern "C" char* theme_link_colors_c();

// Route Qt's own diagnostics into the app logger, so that a qWarning() raised
// inside Qt — the QML engine's warnings especially — lands in log.txt, the file
// a user can hand back via About → log files → "Copy Contents". Without this
// they reach only stderr / logcat, which an ordinary user cannot retrieve; that
// gap is why the native half of an import failure has been undiagnosable.
//
// This complements, rather than replaces, converting the app's *own*
// qWarning() calls to log_error_c() (cpp/utils.cpp): the handler is for
// messages we do not author. See docs/file-selection-test.md.
static QtMessageHandler g_previous_message_handler = nullptr;

static void simsapa_message_handler(QtMsgType type,
                                    const QMessageLogContext& context,
                                    const QString& msg) {
    // QtDebugMsg is deliberately dropped. Qt's debug stream is high-volume and
    // would bury the app's own messages in the very file users are asked to
    // paste.
    if (type != QtDebugMsg) {
        // Compose with QString/QByteArray only, and never call back into Qt
        // logging from here: a handler that warns while handling a warning
        // recurses until the stack is gone.
        QString prefix("Qt");
        if (context.category && *context.category
            && qstrcmp(context.category, "default") != 0) {
            prefix += QString(".%1").arg(QLatin1String(context.category));
        }

        switch (type) {
            case QtInfoMsg:
                log_info_c(QString("%1: %2").arg(prefix, msg).toUtf8().constData());
                break;
            case QtWarningMsg:
                log_error_c(QString("%1: %2").arg(prefix, msg).toUtf8().constData());
                break;
            case QtCriticalMsg:
                log_error_c(QString("%1: CRITICAL: %2").arg(prefix, msg).toUtf8().constData());
                break;
            case QtFatalMsg:
                log_error_c(QString("%1: FATAL: %2").arg(prefix, msg).toUtf8().constData());
                break;
            default:
                break;
        }
    }

    // Chaining (task 1.5d): pass the message on, so this change is purely
    // additive and `adb logcat` / Qt Creator's Application Output keep showing
    // what they showed before.
    //
    // qInstallMessageHandler() returns nullptr when the *default* handler was
    // in place, and Qt exposes no way to call that default directly — so in
    // that (usual) case the fallback is an explicit stderr write, which keeps
    // the desktop console output. On Android the platform default writes to
    // logcat under the "Qt" tag and cannot be reached; there, Qt's stream moves
    // into the Rust logger, which itself writes to logcat under the `simsapa`
    // tag *and* to log.txt. Nothing is lost from the documented
    // `adb logcat -s simsapa Qt QtCore QtQml` tag set, and log.txt gains it.
    if (g_previous_message_handler) {
        g_previous_message_handler(type, context, msg);
        return;
    }

#ifndef Q_OS_ANDROID
    fprintf(stderr, "%s\n", msg.toLocal8Bit().constData());
    fflush(stderr);
#endif
}

// The four states of the recorded storage path, mirroring `StorageState` in
// backend/src/lib.rs. The integers are the FFI contract of
// `storage_path_state_c()`. See docs/relocated-storage-recovery.md.
enum class StoragePathState : int {
    Absent = 0,
    Unreachable = 1,
    ReachableEmpty = 2,
    Ok = 3,
};

static const char* storage_path_state_name(StoragePathState state) {
    switch (state) {
        case StoragePathState::Absent: return "absent";
        case StoragePathState::Unreachable: return "unreachable";
        case StoragePathState::ReachableEmpty: return "reachable_empty";
        case StoragePathState::Ok: return "ok";
    }
    return "unknown";
}

struct AppGlobals {
    static WindowManager* manager;
    static GlobalHotkeyManager* global_hotkey_manager;
};

WindowManager* AppGlobals::manager = nullptr;
GlobalHotkeyManager* AppGlobals::global_hotkey_manager = nullptr;

void callback_run_lookup_query(QString query_text) {
  emit AppGlobals::manager->signal_run_lookup_query(query_text);
}

void callback_run_summary_query(QString window_id, QString query_text) {
  emit AppGlobals::manager->signal_run_summary_query(window_id, query_text);
}

void callback_run_sutta_menu_action(QString window_id, QString action, QString query_text) {
  emit AppGlobals::manager->signal_run_sutta_menu_action(window_id, action, query_text);
}

void callback_run_dppn_dictionary_query(QString window_id, QString query) {
  emit AppGlobals::manager->signal_run_dppn_dictionary_query(window_id, query);
}

void callback_run_combined_dictionary_query(QString window_id, QString query) {
  emit AppGlobals::manager->signal_run_combined_dictionary_query(window_id, query);
}

void callback_open_sutta_search_window(QString show_result_data_json) {
  emit AppGlobals::manager->signal_open_sutta_search_window(show_result_data_json);
}

void callback_open_sutta_tab(QString window_id, QString show_result_data_json) {
  emit AppGlobals::manager->signal_open_sutta_tab(window_id, show_result_data_json);
}

void callback_open_sutta_languages_window() {
  AppGlobals::manager->create_sutta_languages_window();
}

void callback_open_dictionaries_window() {
  AppGlobals::manager->create_dictionaries_window();
}

void callback_open_search_index_rebuild_window() {
  AppGlobals::manager->create_search_index_rebuild_window();
}

void callback_open_library_window() {
  AppGlobals::manager->create_library_window();
}

void callback_open_reference_search_window() {
  AppGlobals::manager->create_reference_search_window();
}

void callback_open_topic_index_window() {
  AppGlobals::manager->create_topic_index_window();
}

void callback_open_sutta_navigation_window() {
  AppGlobals::manager->create_sutta_navigation_window();
}

// Called from an API worker thread: the signal takes it to the GUI thread.
void callback_open_sutta_navigation_at(QString node_uid) {
  emit AppGlobals::manager->signal_open_sutta_navigation_at(node_uid);
}

void callback_open_chanting_practice_window(QString window_id) {
  AppGlobals::manager->create_chanting_practice_window(window_id);
}

void callback_open_chanting_review_window(QString window_id, QString section_uid, bool auto_start_recording) {
  AppGlobals::manager->create_chanting_review_window(window_id, section_uid, auto_start_recording);
}

QString callback_open_sutta_windows_json(QString current_window_id) {
  return AppGlobals::manager->open_sutta_windows_json(current_window_id);
}

int callback_count_open_sutta_search_windows() {
  return AppGlobals::manager->count_open_sutta_search_windows();
}

void callback_activate_sutta_search_window(QString window_id, QString tab_id_key) {
  AppGlobals::manager->activate_sutta_search_window(window_id, tab_id_key);
}

void callback_close_sutta_search_window(QString window_id) {
  AppGlobals::manager->close_sutta_search_window(window_id);
}

void callback_set_sutta_search_window_title(QString window_id, QString title) {
  AppGlobals::manager->set_sutta_search_window_title(window_id, title);
}

void callback_activate_most_recently_used_window(QString exclude_window_id) {
  AppGlobals::manager->activate_most_recently_used_window(exclude_window_id);
}

void callback_window_closed(QString window_type) {
  AppGlobals::manager->on_window_closed(window_type);
}

void callback_show_chapter_in_sutta_window(QString window_id, QString result_data_json) {
  AppGlobals::manager->show_chapter_in_sutta_window(window_id, result_data_json);
}

void callback_show_toc_tab(QString window_id, QString spine_item_uid) {
  AppGlobals::manager->show_toc_tab(window_id, spine_item_uid);
}

void callback_show_sutta_from_reference_search(QString window_id, QString result_data_json) {
  AppGlobals::manager->show_sutta_from_reference_search(window_id, result_data_json);
}

void callback_toggle_reading_mode(QString window_id, bool is_active) {
  emit AppGlobals::manager->signal_toggle_reading_mode(window_id, is_active);
}

void callback_open_in_lookup_window(QString result_data_json) {
  emit AppGlobals::manager->signal_open_in_lookup_window(result_data_json);
}

/// Sanitize the captured selection: strip control chars, collapse whitespace,
/// trim, and cap at 200 characters per PRD §4.5.
static QString sanitize_lookup_query(const QString& raw) {
  QString s = raw;
  s.replace(QRegularExpression("[\\r\\n\\t]+"), " ");
  s.replace(QRegularExpression("\\s+"), " ");
  s = s.trimmed();
  if (s.length() > 200) {
    s.truncate(200);
  }
  return s;
}

/// Run the dictionary lookup activation pipeline. To support all bindings
/// (not just Cmd/Ctrl+C-based ones), we first ask the platform to capture
/// the foreground app's current selection into the clipboard, then wait a
/// short delay for that synthetic copy to be processed before reading
/// QClipboard. 150 ms is conservative; browsers in particular need >80 ms.
static void run_global_hotkey_lookup(int handle) {
  Q_UNUSED(handle);
  if (AppGlobals::global_hotkey_manager) {
    AppGlobals::global_hotkey_manager->captureSelectionToClipboard();
  }
  QTimer::singleShot(150, qApp, [](){
    QClipboard* clipboard = QGuiApplication::clipboard();
    if (!clipboard) {
      log_error_c("global_hotkey: QGuiApplication::clipboard() returned null");
      return;
    }
    QString raw = clipboard->text(QClipboard::Clipboard);
    QString query = sanitize_lookup_query(raw);
    log_info_c(QString("global_hotkey: clipboard read (after 150ms) rawLen=%1 "
                       "sanitizedLen=%2 rawPreview='%3' sanitizedPreview='%4'")
               .arg(raw.length()).arg(query.length())
               .arg(raw.left(40).replace('\n', "\\n"))
               .arg(query.left(40).replace('\n', "\\n"))
               .toUtf8().constData());
    if (query.isEmpty()) {
      log_info_c("global_hotkey: clipboard empty after sanitize, aborting");
      return;
    }
    log_info_c(QString("global_hotkey: running dictionary lookup for %1 chars")
               .arg(query.length()).toUtf8().constData());
    if (AppGlobals::manager) {
      // run_lookup_query in WindowManager creates/reuses the lookup window,
      // shows + raises it, and triggers the QML-side run_lookup_query()
      // which sets search area = Dictionary and runs the search.
      emit AppGlobals::manager->signal_run_lookup_query(query);
    }
  });
}

void callback_global_hotkey_activated(int handle) {
  log_info_c(QString("global_hotkey_activated: handle=%1").arg(handle).toUtf8().constData());
  run_global_hotkey_lookup(handle);
}

// One-time error dialog suppression flag (PRD §8.5/§8.6). Cleared whenever
// the user changes the configured sequence so a fresh conflict surfaces a
// fresh dialog.
static bool s_global_hotkey_error_shown = false;

/// Show a platform-appropriate one-time error dialog when registerHotkey()
/// fails. Recorded in `s_global_hotkey_error_shown` for the lifetime of the
/// session (or until the user changes the sequence).
static void show_global_hotkey_registration_error(const QString& sequence) {
  if (s_global_hotkey_error_shown) return;
  s_global_hotkey_error_shown = true;

  QString detail;
#if defined(Q_OS_LINUX)
  detail = "On Linux, make sure your X server has the RECORD extension enabled "
           "and that no other application is grabbing the same key combination.";
#elif defined(Q_OS_WIN)
  detail = "On Windows, the key combination may already be reserved by another "
           "application. Try a different sequence.";
#elif defined(Q_OS_MACOS)
  detail = "On macOS, ensure that Simsapa has Accessibility permission, and that "
           "the key combination isn't already used by another application.";
#else
  detail = "Global hotkeys are not supported on this platform.";
#endif

  QMessageBox::critical(nullptr,
    QStringLiteral("Global hotkey registration failed"),
    QStringLiteral("Could not register the global hotkey \"%1\".\n\n%2")
      .arg(sequence, detail));
}

/// Read the configured sequence from settings, register it with the C++
/// manager, and surface a one-time error dialog on failure. Safe to call
/// repeatedly (it does NOT call unregisterAll() — the caller is responsible
/// for that ordering when re-registering after a settings change).
static void register_dictionary_lookup_from_settings() {
  auto* m = AppGlobals::global_hotkey_manager;
  if (!m) return;
  if (!global_hotkeys_enabled_c()) {
    log_info_c("global_hotkeys: disabled in settings, manager idle");
    return;
  }
  if (!m->isInitialized()) {
    log_error_c("global_hotkeys: platform backend not available (Wayland?), skipping registration");
    return;
  }
  char* seq_c = get_global_hotkey_dictionary_lookup_c();
  if (!seq_c) {
    log_info_c("global_hotkeys: no dictionary_lookup binding configured");
    return;
  }
  QString seq = QString::fromUtf8(seq_c);
  free_rust_string(seq_c);

  // QKeySequence parses '+' as the modifier separator only. The user-facing
  // double-tap form "Ctrl+C+C" must be converted to Qt's chord-separator
  // form "Ctrl+C, C" first.
  const QString normalized = GlobalHotkeyManager::normalizeSequenceString(seq);
  QKeySequence ks(normalized);
  if (m->registerHotkey(ks, /*handle*/ 0)) {
    log_info_c(QString("global_hotkeys: registered dictionary_lookup as %1 (parsed as %2)")
               .arg(seq, normalized).toUtf8().constData());
  } else {
    log_error_c(QString("global_hotkeys: failed to register %1 (normalized: %2)")
                .arg(seq, normalized).toUtf8().constData());
    show_global_hotkey_registration_error(seq);
  }
}

/// Construct the GlobalHotkeyManager and, if enabled in settings, register
/// the configured `dictionary_lookup` sequence. Connects the activation
/// signal to the lookup pipeline. Safe to call once from start() after
/// QApplication has been constructed.
static void init_global_hotkey_manager(QApplication* app) {
  if (AppGlobals::global_hotkey_manager) return;

  auto* m = new GlobalHotkeyManager(app);
  AppGlobals::global_hotkey_manager = m;

  QObject::connect(m, &GlobalHotkeyManager::hotkeyActivated,
                   m, [](int handle){ callback_global_hotkey_activated(handle); },
                   Qt::QueuedConnection);

  register_dictionary_lookup_from_settings();
}

/// FFI: invoked by the Rust bridge when global-hotkey settings change so the
/// C++ manager unregisters old grabs and re-registers from current settings —
/// no app restart required (PRD §4.7 / task 8.3).
extern "C" void reregister_global_hotkeys_c() {
  auto* m = AppGlobals::global_hotkey_manager;
  if (!m) return;
  m->unregisterAll();
  register_dictionary_lookup_from_settings();
}

/// FFI: clears the "registration error already shown this session" flag so a
/// fresh attempt with a new sequence can surface a fresh dialog (task 8.6).
extern "C" void reset_global_hotkey_error_flag_c() {
  s_global_hotkey_error_shown = false;
}

/// FFI: macOS-only — live status of AXIsProcessTrusted(). Returns false on
/// non-macOS builds so the settings UI hides the Accessibility section.
extern "C" bool macos_is_accessibility_trusted_c() {
#ifdef Q_OS_MACOS
  return GlobalHotkeyManager::macIsAccessibilityTrusted();
#else
  return false;
#endif
}

/// FFI: macOS-only — opens System Settings → Privacy & Security →
/// Accessibility. No-op on non-macOS builds.
extern "C" void macos_open_accessibility_settings_c() {
#ifdef Q_OS_MACOS
  GlobalHotkeyManager::macOpenAccessibilitySettings();
#endif
}

int start(int argc, char* argv[]) {
  dotenv_c();
  log_info_with_options_c("gui::start()", true);
  find_port_set_env_c();

  // Evaluate the recorded storage path (storage-path.txt) and record it into
  // the startup report, BEFORE anything resolves or creates a path.
  //
  // This is the last point at which the answer is the one the app *found*
  // rather than one it produced: init_app_globals() below calls
  // get_create_simsapa_dir(), which falls back to the internal app root when
  // the recorded path is unreachable. The predicate is read-only (try_exists()
  // + metadata() only) and is_mobile()-gated internally, so on desktop it
  // returns Absent without reading the file at all.
  //
  // The state is a deliberate PRE-SWEEP snapshot — it is not re-evaluated after
  // the sweeps below, which can themselves change the on-disk truth (a normal
  // upgrade launch sees Ok here and has its databases deleted moments later by
  // check_delete_files_for_upgrade(); that reaches the upgrade download through
  // `!appdata_db_exists()`, not through the recovery flow).
  //
  // See docs/relocated-storage-recovery.md.
  const StoragePathState storage_state = static_cast<StoragePathState>(storage_path_state_c());
  QString recorded_storage_path;
  {
    char* recorded_c = recorded_storage_path_c();
    if (recorded_c) {
      recorded_storage_path = QString::fromUtf8(recorded_c);
      free_rust_string(recorded_c);
    }
  }

  init_app_globals();

  // Install the Qt message handler now: after init_app_globals(), so the
  // logger's data directory is resolvable, and before the QApplication and the
  // QML engine, which are what produce most of Qt's own warnings. This is the
  // same slot the render-loop and palette pre-reads occupy.
  g_previous_message_handler = qInstallMessageHandler(simsapa_message_handler);

  remove_download_temp_folder();

  // The three startup sweeps below are gated on the storage-path state.
  //
  // They all resolve their paths through get_create_simsapa_dir(), which with an
  // unreachable recorded path now returns the INTERNAL FALLBACK — a location the
  // user never chose, and one that may hold the very installation the recovery
  // flow is about to offer to adopt. check_delete_files_for_upgrade() deletes
  // database files, so a stale internal delete_files_for_upgrade.txt plus an
  // unreachable recorded path would destroy it. remove_download_temp_folder()
  // above is non-destructive to installed data and always runs.
  const bool storage_unreachable = (storage_state == StoragePathState::Unreachable);

  // Remove the whole app-assets folder if the user asked for it in Settings
  // (the remove_app_assets.txt marker). Runs before ensure_no_empty_db_files()
  // so the per-database presence record sees the databases as missing, and
  // before anything opens a database or the fulltext index. Gated like the
  // other destructive sweeps below.
  if (!storage_unreachable) {
    check_remove_app_assets();
  }

  // There may be a 0-byte size db file remaining from a failed
  // install attempt.
  //
  // Only the DELETION is gated: this function is also the authoritative first
  // writer of the per-database presence record, and in the unreachable state the
  // app never reaches DbManager::new(), so skipping it wholesale would leave
  // Database Validation reporting `present_at_start: null` in exactly the
  // session that needs diagnosing.
  ensure_no_empty_db_files(!storage_unreachable);

  if (storage_unreachable) {
    log_info_c(QString("Skipping destructive startup sweeps; recorded storage path unreachable: %1")
                   .arg(recorded_storage_path)
                   .toUtf8()
                   .constData());
  } else {
    // Check if database files should be deleted for an upgrade.
    // This is triggered by the delete_files_for_upgrade.txt marker file
    // created by prepare_for_database_upgrade().
    check_delete_files_for_upgrade();

    // Remove per-language fulltext index folders orphaned by an in-app
    // language removal. This is triggered by the remove_lang_index_dirs.txt
    // marker file written by remove_sutta_languages(). Must run before any
    // fulltext searcher is opened so no Tantivy files are held open.
    check_remove_lang_index_dirs();
  }

  QString os(QSysInfo::productType());

  // The storage recovery flow is mobile-only. The predicate is already
  // is_mobile()-gated in Rust (desktop always reports "absent"), so this is
  // belt and braces — but the branch it guards is the one that decides whether
  // the app boots at all, so it states the condition rather than relying on it.
  const bool is_mobile = (os == "android" || os == "ios");

  // Initialize a QtWebView / QtWebEngineView. Otherwise the app errors:
  //
  // QtWebEngineWidgets must be imported or Qt.AA_ShareOpenGLContexts must be
  // set before a QCoreApplication instance is created

  // TODO How to avoid the linker trying to link one which doesn't exist for the platform?
  // E.g. when building for desktop, we don't include QtWebView.
  //
  // gui.cpp:(.text+0x270): undefined reference to `QtWebView::initialize()'
  // collect2: error: ld returned 1 exit status

  // if (os == "android" || os == "ios") {
  //   QtWebView::initialize();
  // } else {
  //   QtWebEngineQuick::initialize();
  // }

  // Linux: Check if the .desktop file should be created or updated. When a
  // user updates the .AppImage, the file name contains a different version
  // number.
  create_or_update_linux_desktop_icon_file_ffi();

  // Apply mobile rendering troubleshooting toggles from settings. These work
  // around GPU framebuffer / scene-graph corruption on some flaky Android GPU
  // drivers. The corresponding Qt env vars must be set before the QApplication
  // is constructed. Settings are read directly from the DB here (before
  // init_app_data()), so we only read them when the appdata DB already exists.
  //
  // Exempt from the rule that the app must not consult a fallback database
  // while the recorded storage path is unreachable: this read adopts nothing —
  // it sets one environment variable — and skipping it would degrade the very
  // recovery screens that are about to be shown.
  if (appdata_db_exists()) {
    if (render_loop_basic_c()) {
      log_info_c("Rendering: QSG_RENDER_LOOP=basic");
      qputenv("QSG_RENDER_LOOP", "basic");
    }
  }

  // QApplication has to be constructed before other windows or dialogs.
  QApplication app(argc, argv);

  // Diagnostic: with a log-storage-scan.txt marker in the internal app root,
  // dump the storage enumeration and the tier-1 scan to the log. The
  // enumeration is otherwise only reachable from the storage dialogs, so on a
  // healthy install there is no way to see what the app makes of the device's
  // volumes — and the Android getStorageVolumes() pass fails silently when a
  // JNI signature is wrong. Costs one try_exists() when the marker is absent.
  // The marker is not consumed; delete it to stop dumping.
  // See docs/relocated-storage-recovery.md.
  if (storage_scan_log_requested_c()) {
    const QByteArray enumeration = get_app_data_storage_paths_json().toUtf8();
    log_storage_scan_c(enumeration.constData());
  }

  // Apply the theme's link colours to the *application* palette immediately.
  // This must happen before the QML engine loads: rich-text <a href> anchors
  // take their colour from this palette when the HTML is parsed, and it is
  // baked into the char format from then on. Windows whose QML is parsed during
  // the engine load (SearchHelpWindow and DhammaTextSourcesDialog are inline
  // children of SuttaSearchWindow) would otherwise keep the platform default —
  // on Android a pale lavender that is unreadable on the light background —
  // even though ThemeHelper.apply() fixes the palette moments later.
  //
  // Exempt from the unreachable-storage rule for the same reason as the render
  // loop read above: it adopts nothing, it sets a palette colour, and the
  // screens it affects are the recovery screens themselves.
  if (appdata_db_exists()) {
    char* link_colors_c = theme_link_colors_c();
    if (link_colors_c) {
      const QString link_colors = QString::fromUtf8(link_colors_c);
      free_rust_string(link_colors_c);
      const QStringList parts = link_colors.split(',');
      if (parts.size() == 2) {
        set_app_palette_link_colors(parts.at(0), parts.at(1));
      }
    }
  }

#ifdef Q_OS_ANDROID
  // Register the JavaVM + Activity context with ndk_context so cpal's AAudio
  // backend can reach them over JNI. Qt for Android never initializes
  // ndk_context, so without this the first audio stream build aborts on a null
  // VM pointer. The context is wrapped in a JNI global ref (the QJniObject is
  // transient) that lives for the app's lifetime. See
  // docs/pure-rust-audio-backend.md.
  {
    JavaVM* java_vm = QJniEnvironment::javaVM();
    QJniObject activity = QNativeInterface::QAndroidApplication::context();
    QJniEnvironment env;
    jobject global_context = env->NewGlobalRef(activity.object());
    init_android_context(reinterpret_cast<void*>(java_vm),
                         reinterpret_cast<void*>(global_context));
  }
#endif

  QQuickStyle::setStyle("Fusion");
  // QQuickStyle::setStyle("Universal");
  // QQuickStyle::setStyle("Basic");
  // QQuickStyle::setStyle("Imagine");

  QCoreApplication::setApplicationName("simsapa");
  // NOTE: Don't use setOrganizationName(), because Qt adds it as a folder to the internal storage path.

  // TODO :/icons/simsapa-appicon doesn't work, perhaps wrong size?
  app.setWindowIcon(QIcon(":/qt/qml/com/profoundlabs/simsapa/assets/qml/icons/32x32/simsapa-tray.png"));

  // Set desktop file name for Linux desktop integration
  char* desktop_file_path = get_desktop_file_path_ffi();
  if (desktop_file_path != nullptr) {
    app.setDesktopFileName(QString::fromUtf8(desktop_file_path));
    free_rust_string(desktop_file_path);
  }

  app.setApplicationVersion("v1.4.0-alpha.1");

  // app_windows = AppWindows(app, app_data, hotkeys_manager, enable_tray_icon)

  // setup_system_tray();

  log_info_c("setup_system_tray(): start");
  QSystemTrayIcon tray = QSystemTrayIcon(QIcon(":/qt/qml/com/profoundlabs/simsapa/assets/qml/icons/32x32/simsapa-tray.png"), &app);
  tray.setVisible(true);

  QMenu* menu = new QMenu();

  QAction* action_Quit = new QAction(QIcon(":/qt/qml/com/profoundlabs/simsapa/assets/qml/icons/32x32/fa_times-circle.png"), "Quit", &app);
  QObject::connect(action_Quit, SIGNAL(triggered()), QApplication::instance(), SLOT(quit()));

  menu->addAction(action_Quit);

  tray.setContextMenu(menu);

  log_info_c("setup_system_tray(): end");

  // Determine if this is the first start and we need to open
  // DownloadAppdataWindow instead of the main app.

  AppGlobals::manager = &WindowManager::instance(&app);

  // The startup branch is keyed on the storage-path STATE, not on
  // appdata_db_exists(): with an unreachable recorded path, get_create_simsapa_dir()
  // falls back to the internal app root, so appdata_db_exists() can be true at a
  // location the user never chose — which is exactly the case this flow exists
  // to catch. A moved memory card must never look like a fresh install.
  //
  // The upgrade marker suppresses recovery only in the reachable-empty state. In
  // the unreachable state it must not: the upgrade download would silently land
  // in the internal fallback, write no storage-path.txt, and leave the next
  // launch unreachable all over again with the fresh copy showing up as a
  // recovery hit. The peek never consumes the marker —
  // DownloadAppdataWindow.qml's Component.onCompleted remains its single point
  // of deletion — so the intended upgrade download still auto-starts on the
  // launch after the user has resolved where their data lives.
  //
  // See docs/relocated-storage-recovery.md.
  const bool storage_needs_recovery = (storage_state == StoragePathState::Unreachable
                                       || storage_state == StoragePathState::ReachableEmpty);
  const bool skip_for_upgrade = (storage_state == StoragePathState::ReachableEmpty
                                 && peek_auto_start_download_c());

  bool recovery_window_shown = false;

  if (is_mobile && storage_needs_recovery && !skip_for_upgrade) {

    log_info_c(QString("Starting the storage recovery flow; recorded path state: %1")
                   .arg(storage_path_state_name(storage_state))
                   .toUtf8()
                   .constData());

    // The recovery window resolves the flow itself and hands off to
    // DownloadAppdataWindow (created by its C++ host) for the outcomes that need
    // a download — all within this single app.exec() lifetime.
    StorageRecoveryWindow* recovery = AppGlobals::manager->create_storage_recovery_window();

    // If the QML failed to load there is no window at all, and entering
    // app.exec() would hang on a blank screen forever: with nothing on screen no
    // window can ever close, so quitOnLastWindowClosed never fires. Fall through
    // to the ordinary first-run window instead — the recovery flow is lost for
    // this launch, but the user still reaches a working setup screen.
    recovery_window_shown = (recovery != nullptr && recovery->m_root != nullptr);
    if (!recovery_window_shown) {
      log_error_c("The storage recovery window could not be created; "
                  "falling back to the first-run download window.");
    }
  }

  if (recovery_window_shown) {

    log_info_c("app.exec()");
    int status = app.exec();

    std::ostringstream msg;
    msg << "Exiting with status " << status << ".";
    log_info_c(msg.str().c_str());

    throw NormalExit("Exiting after StorageRecoveryWindow", status);
  }

  // A DPD upgrade the user accepted runs now, in place of the main app and
  // before init_app_data(), so nothing holds dpd.sqlite3 open when it is
  // replaced. The peek does not consume the marker (the window deletes it when
  // the run ends); it deletes it only when a database download is pending or
  // there are no databases, which the download branch below then handles.
  // Never against an unreachable storage path. See docs/dpd-upgrades.md.
  const bool dpd_upgrade_pending = !storage_unreachable && peek_auto_start_dpd_upgrade_c();

  if (dpd_upgrade_pending && appdata_db_exists()) {
    DpdUpgradeWindow* dpd_window = AppGlobals::manager->create_dpd_upgrade_window();

    // A window that failed to load would leave app.exec() on a blank screen
    // with nothing to close. Fall through to the main app instead; the marker
    // stays, so the upgrade is offered again at the next start.
    if (dpd_window != nullptr && dpd_window->m_root != nullptr) {
      log_info_c("app.exec()");
      int status = app.exec();

      std::ostringstream msg;
      msg << "Exiting with status " << status << ".";
      log_info_c(msg.str().c_str());

      throw NormalExit("Exiting after DpdUpgradeWindow", status);
    }
    log_error_c("The DPD upgrade window could not be created; starting the main app.");
  }

  if (!appdata_db_exists()) {

    AppGlobals::manager->create_download_appdata_window();

    // QUrl view_qml(QStringLiteral("qrc:/qt/qml/com/profoundlabs/simsapa/assets/qml/DownloadAppdataWindow.qml"));
    // QQmlApplicationEngine engine(&app);
    // engine.load(view_qml);

    log_info_c("app.exec()");
    int status = app.exec();

    std::ostringstream msg;
    msg << "Exiting with status " << status << ".";
    log_info_c(msg.str().c_str());

    throw NormalExit("Exiting after DownloadAppdataWindow", status);
  }

  // Compact appdata.sqlite3 after a language removal deleted rows (the
  // vacuum_appdata.txt marker). Runs before init_app_data(): the database file
  // is replaced by its compacted copy, so no connection may be open. The
  // settings read above (render_loop_basic_c()) used a connection that is
  // already closed. It can take tens of seconds on a phone, so the work runs
  // on a thread while AppdataVacuumWindow shows a message, and startup goes on
  // when it ends. Never against an unreachable storage path.
  // See docs/thai-tipitaka-bundle.md §5.
  if (!storage_unreachable && vacuum_appdata_pending_c()) {
    log_info_c("Showing the appdata compaction window...");
    keep_screen_on(QStringLiteral("appdata-vacuum"), true);
    {
      QQmlApplicationEngine vacuum_engine;
      vacuum_engine.load(QUrl(QStringLiteral(
        "qrc:/qt/qml/com/profoundlabs/simsapa/assets/qml/AppdataVacuumWindow.qml")));

      if (vacuum_engine.rootObjects().isEmpty()) {
        log_error_c("The appdata compaction window failed to load; compacting without it.");
        check_vacuum_appdata();
      } else {
        QEventLoop vacuum_loop;
        std::thread vacuum_thread([&vacuum_loop]() {
          check_vacuum_appdata();
          QMetaObject::invokeMethod(&vacuum_loop, "quit", Qt::QueuedConnection);
        });
        vacuum_loop.exec();
        vacuum_thread.join();
      }
      // vacuum_engine goes out of scope here and takes the window with it.
    }
    keep_screen_on(QStringLiteral("appdata-vacuum"), false);
  }

  // Init AppData and start the API server after checking for APP_DB.
  init_app_data();

  // Import user data from the import-me folder if it exists.
  // This restores app settings and user-imported books after a database upgrade.
  import_user_data_after_upgrade();

  // Check if this is the first start and configure settings based on system memory
  check_and_configure_for_first_start();

  // The port is determined in start_webserver().
  std::thread daemon_server_thread(start_webserver);

  // Reconcile user-imported dictionary indexes before opening the main
  // window. Runs only if there is work to do (newly imported / renamed /
  // deleted user dictionaries, or orphan source_uids in the Tantivy dict
  // index from a release-upgrade DB swap). Tantivy writes happen here so
  // they never contend with a live searcher in `SuttaSearchWindow`.
  //
  // The QML window drives reconciliation through the `DictionaryManager`
  // bridge (worker thread + Qt signals) and closes itself on
  // `reconcileFinished`. We pump a local `QEventLoop` until the window's
  // QQuickWindow is destroyed, then proceed.
  if (reconcile_dict_indexes_needed_c()) {
    log_info_c("Showing dictionary index reconciliation window...");

    QQmlApplicationEngine reconcile_engine;
    reconcile_engine.load(QUrl(QStringLiteral(
      "qrc:/qt/qml/com/profoundlabs/simsapa/assets/qml/DictionaryIndexProgressWindow.qml")));

    auto roots = reconcile_engine.rootObjects();
    if (!roots.isEmpty()) {
      QObject* window_root = roots.constFirst();
      QEventLoop reconcile_loop;
      QObject::connect(window_root, &QObject::destroyed, &reconcile_loop, &QEventLoop::quit);
      QQuickWindow* qwin = qobject_cast<QQuickWindow*>(window_root);
      if (qwin) {
        QObject::connect(qwin, &QQuickWindow::visibleChanged, &reconcile_loop, [&reconcile_loop, qwin]() {
          if (!qwin->isVisible()) reconcile_loop.quit();
        });
      }
      reconcile_loop.exec();
      log_info_c("Dictionary index reconciliation complete.");
    } else {
      // Fallback — couldn't load the QML; run synchronously so the app still
      // makes progress.
      log_info_c("Reconciliation window failed to load; running synchronously.");
      reconcile_dict_indexes_blocking_c();
    }
  }

  // === Create the first app window ===

  AppGlobals::manager->create_sutta_search_window();

  // Restore last session if enabled. Posted to the event loop instead of
  // running synchronously: the window cannot paint its first frame until
  // app.exec() runs, and restored tabs create webviews (on desktop each is a
  // WebEngineView — Chromium bring-up on the GUI thread), so restore must
  // not run before app.exec(). singleShot(0) is queued AFTER the Qt.callLater
  // posted by SuttaSearchWindow's Component.onCompleted (which creates the
  // blank placeholder tab), so restore still finds the blank tab to replace.
  // See docs/startup-sequence-and-caches.md §"First paint and the pre-exec
  // stall".
  QTimer::singleShot(0, &app, []() {
    AppGlobals::manager->restore_last_session();
  });

  // Construct and (if enabled in settings) register the OS-level global
  // hotkey for dictionary lookup. Created after the first sutta window so
  // that activations have a window to deliver to. Lifetime: parented to the
  // QApplication, destroyed on app shutdown which unregisters X grabs.
  init_global_hotkey_manager(&app);

  // Release OS-level global hotkey grabs cleanly on shutdown (task 8.4).
  // Connected before the session-save handler so grabs are released even if
  // the latter throws.
  QObject::connect(&app, &QApplication::aboutToQuit, [&]() {
    if (AppGlobals::global_hotkey_manager) {
      log_info_c("aboutToQuit: unregistering global hotkeys");
      AppGlobals::global_hotkey_manager->unregisterAll();
    }
  });

  // === Session saving ===
  //
  // aboutToQuit alone is not enough. It runs for the Quit menu action and a
  // desktop window close, but NOT when Android reclaims the app: swiping the
  // task away from the overview screen, or an OOM kill, ends the process with
  // no aboutToQuit. A user who leaves the app that way -- the ordinary way to
  // leave an app on a phone -- lost the whole session.
  //
  // So there are two save points, both sharing
  // WindowManager::save_session_now():

  // Set when the going-to-background save runs, cleared whenever the app comes
  // back to the foreground. On mobile it makes that save authoritative: see the
  // aboutToQuit handler below.
  static bool saved_since_last_foreground = false;

  // 1. Quit.
  QObject::connect(&app, &QApplication::aboutToQuit, [&]() {
#if defined(Q_OS_ANDROID) || defined(Q_OS_IOS)
    // Skip when the app has already been saved on its way to the background
    // and has not been used since. Teardown runs with the windows part-way
    // destroyed, so this save sees fewer windows than the state-change save
    // did -- measured on device as an aboutToQuit that collected one window
    // where the state-change saves moments earlier collected two, and another
    // that collected none at all. Either would persist over a correct save.
    //
    // The flag is cleared on every return to the foreground, so quitting from
    // the menu after reading still saves: that path has no preceding
    // background save.
    if (saved_since_last_foreground) {
      log_info_c("aboutToQuit: already saved on backgrounding, skipping");
      return;
    }
#endif
    AppGlobals::manager->save_session_now("aboutToQuit");
  });

  // 2. Leaving the foreground. This is the one that covers the swipe-away:
  //    Android delivers onPause/onStop (-> ApplicationInactive/Suspended)
  //    before the task is removed, so the session is already stored by the
  //    time the process dies. Verified on device -- an app swiped away seconds
  //    after launch still restores. Desktop is excluded because a plain focus
  //    change raises the same signal -- every alt-tab would write the session,
  //    and desktop already has a reliable aboutToQuit.
  //
  //    No periodic autosave sits behind this: a timer can only ever store what
  //    happened up to its last tick, and this hook fires on the real event.
#if defined(Q_OS_ANDROID) || defined(Q_OS_IOS)
  QObject::connect(&app, &QApplication::applicationStateChanged,
                   [](Qt::ApplicationState state) {
    if (state == Qt::ApplicationActive) {
      saved_since_last_foreground = false;
      return;
    }
    AppGlobals::manager->save_session_now("applicationStateChanged");
    saved_since_last_foreground = true;
  });
#endif

  log_info_c("app.exec()");
  int status = app.exec();

  shutdown_webserver();
  if (daemon_server_thread.joinable()) {
    daemon_server_thread.join();
  }
  std::ostringstream msg;
  msg << "Exiting with status " << status << ".";
  log_info_c(msg.str().c_str());

  return status;
}
