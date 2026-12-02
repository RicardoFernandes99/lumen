# Lumen — handoff (2026-12-01)

Lightweight IPTV player for Windows (Xtream Codes) written in **Rust + Slint + libmpv**.
Main goal: subtitles that actually work, especially **Portuguese (PT-PT and PT-BR)** —
Xtream TV only sends `pt`, which OpenSubtitles/SubDL return 0 results for.

## Status: working end to end (tested)

| Area | State |
|---|---|
| Build | ✅ `.\build.ps1` (debug), `.\build.ps1 -Release`, `.\build.ps1 -Run`, `.\build.ps1 -Test` |
| Unit tests | ✅ 2/2 (title cleaning, cp1252 → UTF-8 accents) |
| Login (Xtream `player_api.php`) | ✅ tested against mock server; account saved, auto sign-in on start |
| Browse Live / Movies / Series, categories, search, seasons/episodes | ✅ tested (mock) |
| Video playback inside the window (libmpv render API, OpenGL) | ✅ picture + audio, controls drawn on top |
| Player controls | ✅ play/pause, seek bar, −10s/+30s, fullscreen (button / double-click / `F`), `Esc` back, `Space` pause, `S` subtitles, ←/→ seek |
| Subtitles: OpenSubtitles (`pt-pt`,`pt-br`) + SubDL (`PT`,`BR_PT`) | ✅ real APIs: Dexter: Resurrection S02E01 → 5 PT results (Xtream TV: 0) |
| Exact match via TMDB id (from Xtream `get_vod_info` / series info) | ✅ |
| Download → unzip (picks right SxxEyy from packs) → UTF-8 → load in mpv | ✅ tested in app (pt-PT loaded) and CLI |
| Load subtitle file from PC (.srt/.ass/.vtt/.zip), sync ±0.5s, Off | ✅ implemented, file picker not clicked through yet |
| Settings (only subtitle languages + 2 API keys) | ✅ implemented; languages have priority numbers |

## Project layout

```
src/main.rs     UI wiring, state, playback flow, subtitle flow, test modes
src/mpv.rs      hand-written libmpv FFI + OpenGL render context (draws under the Slint UI)
src/xtream.rs   Xtream Codes API client (categories, streams, series episodes, TMDB ids, stream URLs)
src/subs.rs     OpenSubtitles + SubDL search/download, zip extraction, encoding fix, title cleaning
src/images.rs   poster/logo loader: 6 workers, disk cache %LOCALAPPDATA%errotv\img, 300x450 thumbnails, lazy per visible grid row
src/config.rs   config file + LANGUAGES table (per-provider language codes)
ui/app.slint    all screens: login, browse, settings, player + subtitle panel
build.rs        compiles Slint, links libmpv, copies libmpv-2.dll next to the exe/tests
build.ps1       build script (uses rustup's toolchain, generates libmpv.dll.a if missing)
tools/mock_xtream.py   fake Xtream server for testing (user test / pass test)
tools/test-opensubs.ps1  standalone OpenSubtitles language-code tester
vendor/mpv/     libmpv-2.dll (copied from the Xtream TV install, LGPL) + libmpv.dll.a import lib
```

## Toolchain (important)

- Uses **rustup Rust 1.100.1, GNU target** (`stable-x86_64-pc-windows-gnu`) in `%USERPROFILE%\.cargo`.
  `build.ps1` puts it first on PATH. The old standalone *Rust 1.90 MSVC* in Program Files is still
  installed — don't use it (too old for Slint 1.19, and MSVC needs the Windows SDK, which isn't installed).
- Build from **PowerShell**, not Git Bash (Git Bash's `link` command breaks linking).
- `vendor/mpv/libmpv.dll.a` is generated with MSYS2 `gendef` + `dlltool` (C:\msys64\ucrt64\bin).
- First build takes a few minutes; incremental builds ~5–10 s.

## Config & data

- Settings: `%APPDATA%\lumen\config.json` (account, API keys, subtitle languages in priority order).
  ⚠️ It currently contains the **mock test account (127.0.0.1:8899)** → in the app go to
  **Settings → Sign out**, then sign in with the real provider.
- Downloaded subtitles: `%LOCALAPPDATA%\lumen\subs\`.
- The OpenSubtitles and SubDL keys were pasted in chat during development → consider generating new ones
  and saving them in Settings.

## Test / debug helpers

```powershell
# play any file/URL directly, skipping login
.\target\debug\lumen.exe --play "C:\path\video.mp4" "Some Title (2018)" [tmdb_id]

# subtitle search from the command line (uses config keys, or env FERRO_OS_KEY / FERRO_SUBDL_KEY)
$env:FERRO_TMDB="259909"; $env:FERRO_FETCH="1"
.\target\debug\lumen.exe --sub-test "Dexter: Resurrection" 2 1

# fake provider for UI testing (then sign in with http://127.0.0.1:8899, test / test)
python tools\mock_xtream.py C:\path\video.mp4 8899
```

Env vars: `FERRO_MPV_LOG=<file>` (verbose mpv log), `FERRO_HWDEC=<mode>` (default `no`),
`FERRO_LANGS=pt-PT,pt-BR,en` (CLI test only).

## Known issues / decisions

1. **Hardware decoding is OFF by default.** Root cause found 2026-12-02: it was NOT the libmpv build.
   **NV12 frames render corrupted through our GLES render context** — even from the software decoder
   (`FERRO_MPV_OPTS="vf=format=nv12"` reproduces it). Any `FERRO_HWDEC` mode now automatically gets
   `vf=format=yuv420p`, which renders clean with `*-copy` modes. Native modes (`nvdec`, `d3d11va`)
   are still broken. Software stays default: 1080p H.264 = ~6% CPU vs ~19% for hwdec-copy + conversion.
   Proper fix would be finding why NV12 (two-plane, RG texture) uploads break in GLES.
2. **Video starts only after the GL context exists.** mpv fails to open its video output if
   `loadfile` runs before the first render ("No render context set"); handled with `PENDING_URL`
   in `main.rs` — keep this in mind if playback code is refactored.
3. GL state from the UI renderer is reset before each mpv frame (`GlReset` in `mpv.rs`).
4. Clicking the video **toggles** controls; controls auto-hide after 4 s; mouse movement shows them.
5. Some symbols are missing from the default font — use text labels on buttons (✕ was replaced by "Close").
6. Title-only OpenSubtitles searches are filtered by the result's film title (to drop "Air Strike"
   style false matches). Searches by TMDB id are exact and preferred.

## TODO (suggested order)

1. ~~Official libmpv build~~ ✅ done 2026-12-02 (shinchiro 20261111; old DLL kept in `vendor/mpv-old/`).
   build.rs now recopies the DLL when it changes. Debug env `FERRO_MPV_OPTS="k=v;k2=v2"` added.
2. ~~Small UI fixes~~ ✅ done 2026-12-02 (Close label, controls on mouse move, click-to-hide fixed).
3. Test with the **real IPTV account**: big category lists (thousands of items), live `.ts` streams,
   series with odd episode JSON.
4. ~~Posters~~ ✅ 2026-12-02: new UI (sidebar + poster grid, channel-logo tiles, episode rows, orange accent).
   Titles shown without provider tags (`xtream::display_name`), ratings rounded. Favourites, resume and Home ✅ (see below).
   Mock server now serves 40+ filler titles with generated artwork.
5. Optional: OpenSubtitles username/password (higher download quota), audio track picker.
6. Packaging: `.\build.ps1 -Release` → `target\release\lumen.exe` + `libmpv-2.dll` (release build
   hides the console window). **The user wants Lumen as a proper installed app** (installer, Start menu entry) — plan for it.
7. `git init` + first commit (nothing is committed yet).

## Future platforms (user wants these after Windows)

- **Android (phone + maybe Android TV):** Slint supports Android; libmpv has Android builds (mpv-android).
  xtream.rs / subs.rs / config.rs port as-is. Needs touch/remote input + APK packaging.
- **Samsung TV (Tizen):** third-party apps are web apps (.wgt) → no Slint/libmpv. Needs a web UI + Samsung AVPlay
  for video/subtitles. Rust core could be reused via WebAssembly; check CORS for subtitle APIs (may need a proxy).
  Sideload via TV developer mode for personal use.
- ⇒ Keep platform-independent logic (Xtream, subtitles, config) free of UI/mpv code; consider moving it
  into a `lumen-core` crate.

## Home, history, favourites (2026-12-02)

- `src/library.rs` → `%APPDATA%errotv\library.json`: history (one entry per movie, one per series = last episode),
  favourites. Position saved every 5 s while playing (disk every 30 s and on stop).
- Resume: mpv `start` property is set before `loadfile` when ≥60 s watched and not finished (≥93% or <2 min left).
- Home screen (default after sign-in): "Continue watching" (movies unfinished; series → resume or "Up next" = next
  episode, fetched via `get_series_info`), "Favourites" (star on posters/channel tiles). ✕ on a continue card hides it.
- Player: drawn icons (back/play/pause), custom SeekBar (drag to scrub), "Next episode" button + end-of-episode card.
- Embedded subtitle tracks only auto-select in the user's languages (`slang` from config, `subs-fallback=no`) —
  a stream with a default Arabic track was showing it.
- Episode names cleaned (`xtream::episode_title`), "OSN+ -" style tags stripped.
- UI test helper used during development: PowerShell SendInput clicks + window screenshots (not in repo).

## Redesign (2026-12-02, later)

- Neutral palette (white/grey on dark) at the user's request: no orange, no coloured tiles.
- Top navigation (Home / Live TV / Movies / Series / My list), ambient backdrop on Home.
- Home (`src/home.rs`): full catalogue fetched once per session (movies + series + live in parallel),
  featured banner (recent + well rated, `get_vod_info` for backdrop/plot), Top 10 rows, recently added,
  biggest categories as tiles. `images::BIG` prefix = 1280x720 backdrops.
- Detail pages for movies and series (`get_series_info` → `SeriesData`): Play / Resume / Continue / Up next,
  Start over, My list, seasons + episode rows.
- Player: floating control bar (volume, -10/+30, next episode, tracks, fullscreen), tracks panel with the
  stream's audio + subtitle tracks (mpv track-list), subtitle delay. Built-in subtitle in the user's
  languages is selected automatically; online search only runs automatically when there is none
  (then a "found online" hint appears). Subtitles are lifted (sub-margin-y) while the bar is visible.
- Note: the provider account allows one stream at a time — don't play in Xtream TV and Lumen at once.

## Release + installer (2026-12-02)

- `.\build.ps1 -Release` → `target\release\lumen.exe` (+ `libmpv-2.dll`). build.ps1 puts `C:\msys64\ucrt64\bin`
  on PATH (gcc for the `ring` crate, windres for the icon resource).
- Icon: `assets/lumen.ico` (generated by `tools/make_icon.py`), embedded via `assets/lumen.rc` in build.rs.
- Installer: Inno Setup 6 (installed per user via winget, `%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe`):
  `ISCC installer\lumen.iss` → `installer\Output\Lumen-Setup-0.1.0.exe` (~42 MB).
  Per-user install to `%LOCALAPPDATA%\Programs\Lumen`, Start menu + optional desktop shortcut, uninstaller.
  Settings/history/caches (`%APPDATA%\lumen`, `%LOCALAPPDATA%\lumen`) are kept on uninstall.
- Bump the version in Cargo.toml, assets/lumen.rc and installer/lumen.iss together.

## Idea for the phone / TV versions: QR sign-in

- PC → phone: Settings "Sign in on another device" shows a QR (hidden until clicked: it contains the password)
  with server, username, password, OpenSubtitles + SubDL keys and subtitle languages (e.g. JSON in a `lumen://login?...` URI).
  The Android app scans it and signs in.
- Phone → TV: the TV app shows a QR with a one-time pairing URL on the local network (`http://<tv-ip>:<port>/pair?code=...`);
  the phone scans it and POSTs the account to the TV. Nothing goes through the internet.
- Generalised (user, 2026-12-02): every device can do both directions —
  **"Share account"** (signed-in device shows a QR) and **"Sign in with QR"** (login screen scans one, or shows
  a pairing QR if the device has no camera, e.g. TV/PC). Same payload everywhere: server, user, password,
  subtitle keys, subtitle languages. PC can also scan via webcam or by pasting the `lumen://` link.

## Publishing a new version (auto-update)

Repo: https://github.com/RicardoFernandes99/lumen (public). Commits use the GitHub noreply email (set in this repo's git config).
1. Bump the version in `Cargo.toml`, `assets/lumen.rc` (4 places) and `installer/lumen.iss`.
2. `.\build.ps1 -Release`, then `ISCC installer\lumen.iss` → `installer\Output\Lumen-Setup-X.Y.Z.exe`.
3. Commit, `git tag vX.Y.Z`, `git push origin main vX.Y.Z`.
4. `gh release create vX.Y.Z installer\Output\Lumen-Setup-X.Y.Z.exe --title "Lumen X.Y.Z" --notes "..."`.
Installed copies see "Update X.Y.Z" next to the logo on their next start (src/update.rs checks releases/latest,
needs an asset named `Lumen-Setup*.exe`); one click downloads it, installs silently and restarts Lumen.
Tested 0.1.0 → 0.1.1 on 2026-12-02.
