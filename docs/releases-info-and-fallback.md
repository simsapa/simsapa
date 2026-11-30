# Releases info lookup and the embedded fallback JSON

The app needs **releases info** — a JSON document listing the latest application
and asset (database) releases, with the `github_repo` and `version_tag` used to
build the GitHub asset download URLs. Without it, first-run setup and the
language-download flow cannot construct the URLs to fetch the appdata /
dictionaries / DPD / index / per-language archives.

This releases info is served by a small web app on **pythonanywhere**:

```
https://simsapa.eu.pythonanywhere.com/releases
```

Because that server can be unreachable (no network during first-run setup, the
server is down, etc.), the app ships an **embedded fallback snapshot** of the
same JSON so it can still resolve the asset URLs. This document describes the
lookup, the fallback, and how the user is informed when things actually fail.

**Not covered here: the Available dictionaries list.** The Dictionaries window
resolves a release tag of the third-party `digitalpalidictionary/other-dictionaries`
repository straight from the GitHub API, with its own pinned series and fallback
tag. That repository is not in this feed and nothing below applies to it; the
two share only `to_version()` / `compare_versions()`. See
[dictionary-import-pipeline.md](./dictionary-import-pipeline.md) §12.

## The two sources of releases info

| Source | Where | When used |
| --- | --- | --- |
| **Live server** | `POST https://simsapa.eu.pythonanywhere.com/releases` with system-info params | Always tried first |
| **Embedded fallback** | `assets/releases-fallback.json`, compiled into the binary via `include_str!` | Only when the live fetch fails |

### Live fetch — `fetch_releases_info()`

`backend/src/update_checker.rs` → `fetch_releases_info(screen_size, save_stats_behaviour)`
is **strict**: it does a single `POST` to `RELEASES_API_URL` (with system-info
params for optional analytics) and returns `Err` on any network, HTTP-status, or
parse failure. It does **not** fall back internally — keeping it pure means the
caller can distinguish "server reachable" from "had to fall back".

It is a thin layer over two lower-level functions, for callers that need
another URL, timeout or parameters: `fetch_releases_info_from(url, timeout, …)`
(the same system-info collection) and `post_releases_request(url, timeout,
params)` (the `POST` alone, with the caller's `ReleasesRequestParams`). The CLI
and the update check use the latter with
`ReleasesRequestParams::without_stats(channel)`.

#### The `no_stats` opt-out and `ReleasesRequestParams`

`ReleasesRequestParams` (same file) always sends `channel` and `no_stats`. Every
other field (`app_version`, `system`, `machine`, `cpu_max`, `cpu_cores`,
`mem_total`, `screen`) is an `Option<String>` with
`#[serde(skip_serializing_if = "Option::is_none")]`, so an opted-out request
carries **only** `{"channel": …, "no_stats": true}`.

`collect_system_info()` decides `no_stats` in two steps:

1. the `SaveStatsBehaviour` argument — `Enabled` → false, `Disabled` → true,
   `Determine` → `!AppGlobals.save_stats` (from the `SAVE_STATS` / `NO_STATS`
   env variables);
2. **OR**ed with the user setting `AppSettings::dont_send_stats` — an opt-out, so
   it overrides the behaviour argument in the "don't send" direction only.

When `no_stats` is true the system info is **not collected at all** (the function
returns early with `None` fields) — CPU/memory/screen are never read. The setting
is exposed in **Settings → General → Updates** as the "Don't send stats"
checkbox (default off), plumbed through
`SuttaBridge::get_dont_send_stats()` / `set_dont_send_stats()` →
`AppData::get_dont_send_stats()` / `set_dont_send_stats()`. `collect_system_info()`
reads it through `try_get_app_data()`, so it degrades to `false` (the default) when
app data is not initialized yet — mirroring `get_release_channel()`.

### Embedded fallback — `FALLBACK_RELEASES_INFO_JSON` / `get_fallback_releases_info()`

Also in `backend/src/update_checker.rs`:

```rust
static FALLBACK_RELEASES_INFO_JSON: &str = include_str!("../../assets/releases-fallback.json");

pub fn get_fallback_releases_info() -> Option<ReleasesInfo>;
```

`get_fallback_releases_info()` parses the embedded snapshot into `ReleasesInfo`.
It returns `None` only if the bundled JSON itself cannot be parsed — which would
be a build-time data error, not a runtime condition.

A release entry may carry `suttas_bundles` (`["thai_tipitaka"]`, written by
the bootstrap beside `suttas_lang`). The parser ignores the key
(`test_release_entry_with_suttas_bundles`): what a bundle holds comes from the
compiled `languages.json`, never from the releases info.

The fallback mirrors the `PROVIDERS_JSON` pattern in
`backend/src/app_settings.rs` (a bundled JSON asset included at build time).

## Expected runtime behaviour

The orchestration lives in `bridges/src/sutta_bridge.rs` →
`SuttaBridge::check_for_updates()` (run on a background thread). The releases
info, once obtained, is stored in the process-global via
`simsapa_backend::set_releases_info()` and later read by
`get_compatible_asset_version_tag()` / `get_compatible_asset_github_repo()` to
build the download URLs.

Decision flow inside `check_for_updates()` when fetching releases info:

1. **Live fetch succeeds** → `set_releases_info(live)`, proceed normally
   (app-update / db-update detection, then asset URLs are available).
2. **Live fetch fails, fallback usable** → log a `warn`
   (`"Failed to fetch releases info (…), using embedded fallback"`),
   `set_releases_info(fallback)`, and **proceed silently**. The user is **not**
   shown an update-check error, because the asset URLs are still resolvable from
   the snapshot.
3. **Live fetch fails, fallback unusable** (`get_fallback_releases_info()` →
   `None`, i.e. the bundled JSON won't parse) → emit `update_check_error`
   ("Failed to fetch updates") and `releases_check_completed`. This is the only
   path that reports a releases-info failure to the user, and in practice means a
   broken build.

At the obsolete-database return and in both fetch arms, `check_for_updates()`
also stores the result for the `updates` field of the API server's `/health`
(see "Update detection never uses the fallback" below).

### Why a pythonanywhere outage is not surfaced as an error

A mere server outage is **not** a user-facing error: the embedded fallback
covers it, setup/downloads continue, and a scary "Failed to fetch updates"
dialog would be misleading. The genuine, user-relevant failure is **not being
able to download the asset**, which is handled and shown separately (below).

### Asset URL resolution also falls back independently — `compatible_assets_release()`

`get_compatible_asset_version_tag()` / `get_compatible_asset_github_repo()` do
**not** rely on `check_for_updates()` having run. They go through the shared
helper `update_checker::compatible_assets_release()` (Qt-free, in
`backend/src/update_checker.rs`), which prefers `try_get_releases_info()` (the live global) and **falls back to
`get_fallback_releases_info()`** — both when the global is empty **and when the
live info yields no compatible assets release**:

```rust
pub fn compatible_assets_release() -> Option<ReleaseEntry> {
    let app_version = to_version(&get_app_version()).ok()?;

    if let Some(releases_info) = crate::try_get_releases_info()
        && let Some(release) =
            get_latest_app_compatible_assets_release(&releases_info, &app_version)
    {
        return Some(release.clone());
    }

    let fallback_info = get_fallback_releases_info()?;
    // … log + return the fallback's compatible release, if any
    get_latest_app_compatible_assets_release(&fallback_info, &app_version).cloned()
}
```

**The "live fetch succeeded but has nothing compatible" case is load-bearing,
not theoretical.** The fetch is scoped to a release **channel**
(`get_release_channel()`, default `main`), so a build published on `main` while
its matching assets release is still only announced on `development` gets a
perfectly successful `POST /releases` response whose `assets.releases` contains
no entry compatible with the running app version. A testing user has no
`RELEASE_CHANNEL` env var to switch channels, but the shipped
`assets/releases-fallback.json` snapshot *does* carry the newer entry — so the
lookup must retry against the fallback rather than treat the empty live result
as final. Falling back only on a fetch *error* produced a spurious "Unable to
retrieve download information." on first run in exactly that situation.

This matters for **`SuttaLanguagesWindow.qml`** (downloading additional sutta
languages): that window does **not** call `check_for_updates()` — its
`start_download()` just reads `get_compatible_asset_*`. Without this fallback,
the global could be empty (the startup check in `SuttaSearchWindow.qml` only runs
when `get_notify_about_simsapa_updates()` is true, and runs on a background
thread that may not have finished), and the user would hit
"Unable to retrieve download information." even though the embedded snapshot is
available. With the fallback, language downloads resolve the asset URL offline,
and only the actual asset download (via `AssetManager`) reports a network error
if it then fails.

## How the user is informed

There are three distinct failure points; only the meaningful ones reach the user.

- **Releases-info fetch (pythonanywhere) fails** → silently handled by the
  fallback (step 2 above). Logged as a `warn`, no dialog.
- **Asset download fails** (the fallback gave a URL, but downloading the GitHub
  asset fails — e.g. network error) → surfaced by `AssetManager`
  (`bridges/src/asset_manager.rs`). The download has a 5-try exponential-backoff
  retry loop; on exhaustion it shows
  `"Network error: Failed to download … Please check your internet connection
  and try again later."` via `download_show_msg` and runs `cleanup_on_failure`.
  `DownloadAppdataWindow.run_download()` also opens its `error_dialog`
  ("Unable to retrieve download information…") if the asset `github_repo` /
  `version_tag` are empty. **This is the case the user actually sees and acts
  on.**
- **Embedded fallback unparseable** (broken build) → `update_check_error`
  → "Failed to fetch updates". In the main window this is only logged
  (`SuttaSearchWindow.qml` `onUpdateCheckError`) and falls through to startup
  validation.

So, end to end:

1. pythonanywhere JSON fails → silently use the embedded fallback → asset URLs
   are available.
2. asset URL download fails → `AssetManager` shows the network error / retry to
   the user.
3. embedded fallback JSON itself unparseable → "Failed to fetch updates".

## Refreshing the fallback snapshot — CLI command

`assets/releases-fallback.json` is a **manually refreshed snapshot**. It is
**not** updated during the bootstrap procedure, because the server-side releases
data is updated *after* a bootstrap/build. Refresh it with the dedicated CLI
command after updating the server data:

```sh
# defaults: --channel main, output → the source-tree assets/ folder
cargo run --manifest-path bootstrap_cli/Cargo.toml -- update-releases-fallback
# equivalently, from inside bootstrap_cli/:
cargo run -- update-releases-fallback
```

Implementation: `bootstrap_cli/src/update_releases_fallback.rs`, wired into
`bootstrap_cli/src/main.rs` as the `UpdateReleasesFallback { channel, output }` command
(in the skip-`init_app_data` list, like `UpdateProviderModels`). It does a
`GET {RELEASES_API_URL}?channel=<channel>&no_stats=true`, validates the response
parses as `ReleasesInfo` before overwriting the file (so a bad response can't
break the build), and writes the raw JSON.

The `--output` default is `DEFAULT_RELEASES_FALLBACK_PATH`, resolved at compile
time via `concat!(env!("CARGO_MANIFEST_DIR"), "/../assets/releases-fallback.json")`
— so it always targets the workspace `assets/` folder regardless of the current
working directory (running from `bootstrap_cli/` works). Errors from this command are
printed with the full anyhow context chain (`{:#}`) so path/IO causes are
visible.

`no_stats=true` is used so the server does **not** log the request — this is a
maintenance fetch, not a real user check.

> The JSON is bundled at build time via `include_str!`, so after refreshing the
> file you must **rebuild** the app for the new fallback to take effect.

## Update detection never uses the fallback

The snapshot is frozen at build time, so it may only ever stand in for the
live info when the goal is to **download** something. Used to **detect** an
update, it would report "up to date", or an old release as the newest, as if
the server had said so. Every consumer that reports whether a newer database
exists therefore treats a failed live fetch as *unknown*:

| Consumer | Live fetch | On failure |
| --- | --- | --- |
| GUI `check_for_updates()` | `fetch_releases_info()` | uses the snapshot for its own flow (above), but stores database `unknown` for `/health`'s `updates` |
| `simsapa check-updates`, `simsapa health`, `simsapa serve`'s background check (`backend/src/update_status.rs`) | `post_releases_request()`, no stats, 10 s / 3 s | database `unknown` with the error; `set_releases_info()` is never called |
| `simsapa db-upgrade` (`backend_cli/src/db_upgrade.rs`) | `post_releases_request()`, no stats, 30 s; `set_releases_info()` on success, as `setup` does | `compatible_assets_release()`, the snapshot, but **only if it names a release newer than the installed databases**, and it says it is using the bundled list; otherwise exit 1 with the reason |
| `simsapa setup` | live, then the snapshot silently | as the GUI's first-run download |

For `db-upgrade` the snapshot can only start an upgrade, never end one with
"up to date": a snapshot release that is not newer says nothing about what the
server has.

A live answer that lists **no** asset release compatible with the app's
major.minor (e.g. a prerelease announced only on another channel) is also
`unknown`, not "up to date": `has_db_update()` returns `None` for both, so
`get_latest_app_compatible_assets_release()` is checked first. See
[backend-cli-and-npm-package.md](./backend-cli-and-npm-package.md), "Update
checks".

## Release channel — `get_release_channel()`

The channel sent to the server (and used for the fallback CLI default) comes from
`get_release_channel()` in `backend/src/update_checker.rs`, in precedence order:

1. `RELEASE_CHANNEL` environment variable
2. `release_channel` in `AppSettings`
3. Default: `"main"`

`--channel <main|development>` on `simsapa check-updates`, `simsapa
db-upgrade` and `simsapa setup` comes ahead of all three for that run
(`UpdateCheckConfig::channel`, `DbUpgradeArgs::channel`, `SetupArgs::channel`);
every other caller passes `None`. Every command those three suggest carries
the flag on (`command_with_channel()`). **A channel named with `--channel` is
never answered from the embedded snapshot**: the snapshot is whichever
channel `update-releases-fallback` fetched, so `setup` and `db-upgrade` stop
with an error naming the channel instead of installing another channel's
release. Without the flag the snapshot fallback is as described above.

The order itself is `release_channel_from(setting)`, which a caller without
`AppData` uses with a setting it read itself: `simsapa check-updates` opens no
databases, so it reads `release_channel` from the stored settings JSON through
one plain connection (`read_appdata_settings_json()`). See
[localhost-api-implementation.md](./localhost-api-implementation.md), "The
`updates` field of `/health`".
