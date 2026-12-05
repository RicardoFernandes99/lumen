//! Lumen for Android: sign in (or scan the desktop QR), browse live TV / movies / series, play with libmpv.
//! Reuses the desktop modules as they are (provider client, config, mpv bindings); only this
//! entry point and `ui/android.slint` are Android-specific. Built as the APK's native library
//! with `.\build.ps1 -Android` (cargo-apk); on other platforms this file compiles to nothing.
#![cfg(target_os = "android")]

#[path = "config.rs"]
#[allow(dead_code)]
mod config;
#[path = "cast.rs"]
#[allow(dead_code)]
mod cast;
#[path = "library.rs"]
#[allow(dead_code)]
mod library;
#[path = "mpv.rs"]
#[allow(dead_code)]
mod mpv;
#[path = "android_camgl.rs"]
mod camgl;
#[path = "android_qr.rs"]
mod qr;
#[path = "share.rs"]
#[allow(dead_code)]
mod share;
#[path = "home.rs"]
#[allow(dead_code)]
mod home;
#[path = "images.rs"]
#[allow(dead_code)]
mod images;
#[path = "subs.rs"]
#[allow(dead_code)]
mod subs;
#[path = "xtream.rs"]
#[allow(dead_code)]
mod xtream;

use slint::{ComponentHandle, GraphicsAPI, Model, ModelRc, RenderingState, VecModel, SharedString};
use std::cell::RefCell;
use std::rc::Rc;
use xtream::{Client, Item, Kind};

slint::include_modules!();

thread_local! {
    static MPV: RefCell<Option<mpv::Mpv>> = const { RefCell::new(None) };
    /// the whole catalogue (live, movies, series + categories)
    static CATALOG: RefCell<home::Catalog> = RefCell::new(home::Catalog::default());
    /// what the cards on screen are (same order as the `cards` model) and the model itself
    static VIEW: RefCell<Vec<Item>> = const { RefCell::new(Vec::new()) };
    static CARDS: RefCell<Option<Rc<VecModel<Card>>>> = const { RefCell::new(None) };
    /// category ids of the category column ("" = all)
    static CAT_IDS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
    /// details page: the title, its seasons, and its poster / backdrop image keys
    static DETAIL: RefCell<Option<Item>> = const { RefCell::new(None) };
    static SEASONS: RefCell<Vec<(i32, Vec<Item>)>> = const { RefCell::new(Vec::new()) };
    static DETAIL_IMGS: RefCell<(String, String)> = const { RefCell::new((String::new(), String::new())) };
    /// subtitles: the search for what is playing, online results, and what each row of the sheet does
    static SUBQ: RefCell<Option<subs::Query>> = const { RefCell::new(None) };
    static ONLINE: RefCell<Option<Vec<subs::SubResult>>> = const { RefCell::new(None) };
    static SUB_IDS: RefCell<Vec<Option<i64>>> = const { RefCell::new(Vec::new()) };
    static AUD_IDS: RefCell<Vec<i64>> = const { RefCell::new(Vec::new()) };
    static SUB_VIEW: RefCell<Vec<usize>> = const { RefCell::new(Vec::new()) };
    static SUB_FILTER: RefCell<String> = const { RefCell::new(String::new()) };
    static SUB_SORT: RefCell<String> = const { RefCell::new(String::new()) };
    /// the app (window flags: keep the screen on)
    static APP: RefCell<Option<slint::android::AndroidApp>> = const { RefCell::new(None) };
    /// bumps with every play: the player's timer of an older play stops itself
    static PLAY_GEN: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// the episode playing: (season index, episode index) in SEASONS
    static CUR_EP: std::cell::Cell<Option<(usize, usize)>> = const { std::cell::Cell::new(None) };
    /// the screen to go back to when the player closes
    static PLAYER_BACK: RefCell<String> = RefCell::new("main".into());
    static CLIENT: RefCell<Option<Client>> = const { RefCell::new(None) };
    // watch history + favourites (library.json, same format as the PC app)
    static LIB: RefCell<library::Library> = RefCell::new(library::Library::default());
    // what is playing: history entry (with its series) and the item itself
    static PLAYING: RefCell<Option<library::Entry>> = const { RefCell::new(None) };
    static CUR_ITEM: RefCell<Option<Item>> = const { RefCell::new(None) };
    // home rows: what each card opens, its image key, and the model on screen
    static HOME: RefCell<Vec<HomeSec>> = const { RefCell::new(Vec::new()) };
    static SEARCH: RefCell<Vec<HomeSec>> = const { RefCell::new(Vec::new()) };
    // casting to a TV: the link, TVs found, what the TV plays (for the history), the poll timer
    static CAST: RefCell<Option<cast::Link>> = const { RefCell::new(None) };
    static CAST_TVS: RefCell<Vec<cast::Tv>> = const { RefCell::new(Vec::new()) };
    /// the TV's last report (tracks for the subtitle sheet while casting)
    static CAST_STATE: RefCell<cast::TvState> = RefCell::new(cast::TvState::default());
    static CAST_ENTRY: RefCell<Option<library::Entry>> = const { RefCell::new(None) };
    static CAST_TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    static CAST_SAVED: std::cell::Cell<i64> = const { std::cell::Cell::new(0) };
    // "Play on TV" pressed before a TV was linked: play the details item once it is
    static CAST_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // the QR scanner was opened to pair with a TV: the screen to go back to
    static SCAN_BACK: RefCell<Option<String>> = const { RefCell::new(None) };
    static FEATURED: RefCell<Vec<(Item, xtream::VodInfo)>> = const { RefCell::new(Vec::new()) };
    static F_INDEX: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    // series details: the episode "Continue" plays, and a series to start playing as soon as it loads
    static CONT_TARGET: std::cell::Cell<Option<(usize, usize)>> = const { std::cell::Cell::new(None) };
    static CONT_AUTO: RefCell<Option<String>> = const { RefCell::new(None) };
    // browse: sort ("" | newest | az | rating), service / 4K filter, category menu search text
    static SORT: RefCell<String> = const { RefCell::new(String::new()) };
    // episodes on screen (model + image keys) and "start over" for the next play
    static EPS: RefCell<Option<(Rc<VecModel<Ep>>, Vec<String>)>> = const { RefCell::new(None) };
    static NO_RESUME: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    // TV guide (XMLTV, cached on disk like the PC app) and the API guide of the channel playing
    static GUIDE: RefCell<Option<Rc<xtream::XmlTv>>> = const { RefCell::new(None) };
    static GUIDE_LOADING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LIVE_EPG: RefCell<(String, Vec<xtream::EpgItem>)> = const { RefCell::new((String::new(), Vec::new())) };
    static BADGE: RefCell<String> = const { RefCell::new(String::new()) };
    static CAT_Q: RefCell<String> = const { RefCell::new(String::new()) };
    /// the NativeActivity (jobject); ndk_context's context is the Application, which has no getIntent
    static ACTIVITY: std::cell::Cell<*mut std::ffi::c_void> = const { std::cell::Cell::new(std::ptr::null_mut()) };
    static SCANNER: RefCell<Option<qr::Scanner>> = const { RefCell::new(None) };
    /// camera preview drawing (GL objects) and the GL state helper, made in RenderingSetup
    static CAMGL: RefCell<Option<camgl::CamGl>> = const { RefCell::new(None) };
    static GLSTATE: RefCell<Option<mpv::GlReset>> = const { RefCell::new(None) };
    /// rotation of the camera picture on screen, in degrees
    static CAM_ROT: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

// libavcodec: give FFmpeg (and mpv's Android audio output) the Java VM, as mpv-android does.
#[link(name = "avcodec")]
extern "C" {
    fn av_jni_set_java_vm(vm: *mut std::ffi::c_void, log_ctx: *mut std::ffi::c_void) -> std::ffi::c_int;
}

/// Run `f` with a JNI env and the activity; any Java exception is cleared and gives None.
fn with_activity<R>(f: impl FnOnce(&mut jni::JNIEnv, &jni::objects::JObject) -> jni::errors::Result<R>) -> Option<R> {
    let vm = unsafe { jni::JavaVM::from_raw(ndk_context::android_context().vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let act = unsafe { jni::objects::JObject::from_raw(ACTIVITY.with(|a| a.get()).cast()) };
    if act.is_null() {
        return None;
    }
    let r = f(&mut env, &act);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return None;
    }
    r.ok()
}

/// The link the app was opened with (a `lumen://login?d=...` link), if any.
fn intent_link() -> Option<String> {
    with_activity(|env, act| {
        let intent = env.call_method(act, "getIntent", "()Landroid/content/Intent;", &[])?.l()?;
        if intent.is_null() {
            return Ok(None);
        }
        let data = env.call_method(&intent, "getDataString", "()Ljava/lang/String;", &[])?.l()?;
        if data.is_null() {
            return Ok(None);
        }
        Ok(Some(env.get_string(&jni::objects::JString::from(data))?.into()))
    })
    .flatten()
}

const CAMERA: &str = "android.permission.CAMERA";

fn has_camera_permission() -> bool {
    with_activity(|env, act| {
        let p = env.new_string(CAMERA)?;
        env.call_method(act, "checkSelfPermission", "(Ljava/lang/String;)I", &[(&p).into()])?.i()
    }) == Some(0)
}

fn request_camera_permission() {
    with_activity(|env, act| {
        let p = env.new_string(CAMERA)?;
        let arr = env.new_object_array(1, "java/lang/String", &p)?;
        env.call_method(act, "requestPermissions", "([Ljava/lang/String;I)V", &[(&arr).into(), 1.into()])?;
        Ok(())
    });
}

/// Screen rotation in degrees (0 / 90 / 180 / 270).
fn display_rotation() -> i32 {
    with_activity(|env, act| {
        let wm = env.call_method(act, "getWindowManager", "()Landroid/view/WindowManager;", &[])?.l()?;
        let d = env.call_method(&wm, "getDefaultDisplay", "()Landroid/view/Display;", &[])?.l()?;
        env.call_method(&d, "getRotation", "()I", &[])?.i()
    })
    .unwrap_or(1)
        * 90
}

/// Portrait while signing in, landscape (either way round) once signed in.
fn set_landscape(on: bool) {
    // ActivityInfo.SCREEN_ORIENTATION_SENSOR_LANDSCAPE = 6, SCREEN_ORIENTATION_PORTRAIT = 1
    let o = if on { 6 } else { 1 };
    with_activity(|env, act| env.call_method(act, "setRequestedOrientation", "(I)V", &[o.into()]).map(|_| ()));
}

/// Sign in from a shared `lumen://login` link (keeps its subtitle keys and languages too).
fn sign_in_link(ui: &AppWindow, link: &str) -> bool {
    let Some(p) = share::parse(link) else { return false };
    let mut c = config::Config::load();
    if !p.os_key.is_empty() {
        c.opensubtitles_key = p.os_key.clone();
    }
    if !p.subdl_key.is_empty() {
        c.subdl_key = p.subdl_key.clone();
    }
    if !p.langs.is_empty() {
        c.sub_langs = p.langs.clone();
    }
    c.save();
    if !p.favs.is_empty() || !p.fav_cats.is_empty() {
        LIB.with(|l| {
            let mut l = l.borrow_mut();
            for f in &p.favs {
                if let Some((kind, id)) = f.split_once(':') {
                    if !l.is_fav(kind, id) {
                        l.favourites.push(library::Entry { kind: kind.into(), id: id.into(), ..Default::default() });
                    }
                }
            }
            for (tab, ids) in &p.fav_cats {
                for id in ids {
                    if !l.is_fav_cat(tab, id, "") {
                        l.fav_categories.entry(tab.clone()).or_default().push(library::FavCat { id: id.clone(), name: String::new() });
                    }
                }
            }
            l.save();
        });
    }
    ui.set_server(p.server.into());
    ui.set_username(p.user.into());
    ui.set_password(p.pass.into());
    ui.invoke_sign_in();
    true
}

fn stop_scan() {
    CAMGL.with(|c| {
        if let Some(c) = c.borrow_mut().as_mut() {
            c.release_frame();
        }
    });
    SCANNER.with(|s| s.borrow_mut().take());
}

fn start_scan(ui: &AppWindow) {
    ui.set_scan_status("".into());
    ui.set_screen("scan".into());
    let redraw = ui.as_weak();
    let on_preview: qr::OnPreview = Box::new(move || {
        let _ = redraw.upgrade_in_event_loop(|ui| ui.window().request_redraw());
    });
    let weak = ui.as_weak();
    let on_code: qr::OnCode = Box::new(move |link| {
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if ui.get_screen() != "scan" {
                return;
            }
            stop_scan();
            ui.set_scan_tv(false);
            if let Some(back) = SCAN_BACK.with(|b| b.borrow_mut().take()) {
                ui.set_screen(back.into());
                match tv_from_link(&link) {
                    Some(tv) => cast_connect(&ui, tv),
                    None => {
                        ui.set_cast_sheet(true);
                        ui.set_cast_msg("That's not the code on Lumen's TV sign-in screen.".into());
                    }
                }
                return;
            }
            ui.set_screen("login".into());
            if !sign_in_link(&ui, &link) {
                ui.set_status("That QR code is not a Lumen account code".into());
            }
        });
    });
    match qr::Scanner::start(on_preview, on_code) {
        Ok((s, sensor)) => {
            let r = (sensor - display_rotation() + 360) % 360;
            CAM_ROT.with(|c| c.set(r));
            log(&format!("qr: scanning (preview rotation {r})"));
            SCANNER.with(|x| *x.borrow_mut() = Some(s));
            // diagnostics while the scanner is open
            let t = Rc::new(slint::Timer::default());
            let (t2, w) = (t.clone(), ui.as_weak());
            t.start(slint::TimerMode::Repeated, std::time::Duration::from_secs(2), move || {
                use std::sync::atomic::Ordering::Relaxed;
                if w.upgrade().map_or(true, |ui| ui.get_screen() != "scan") {
                    return t2.stop();
                }
                log(&format!("qr: {} frames decoded, {} codes seen, last: {}", qr::FRAMES.load(Relaxed), qr::GRIDS.load(Relaxed), qr::LAST.lock().unwrap()));
            });
            std::mem::forget(t);
        }
        Err(e) => {
            log(&format!("qr: {e}"));
            ui.set_scan_status(e.into());
        }
    }
}

/// Run `work` on a thread, then `done` on the UI thread.
fn bg<T: Send + 'static>(
    ui: &AppWindow,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&AppWindow, T) + Send + 'static,
) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let r = work();
        let _ = weak.upgrade_in_event_loop(move |ui| done(&ui, r));
    });
}

#[no_mangle]
fn android_main(app: slint::android::AndroidApp) {
    // logs go to logcat ("adb logcat -s lumen")
    std::panic::set_hook(Box::new(|p| log(&format!("panic: {p}"))));
    if let Some(dir) = app.internal_data_path() {
        // shared modules find their cache / data folders through these (there is no home folder on Android)
        let cache = dir.join("cache");
        let _ = std::fs::create_dir_all(&cache);
        std::env::set_var("HOME", &dir);
        std::env::set_var("XDG_CACHE_HOME", &cache);
        std::env::set_var("XDG_DATA_HOME", dir.join("data"));
        std::env::set_var("TMPDIR", &cache);
        config::set_base_dir(dir);
    }
    unsafe {
        let vm = ndk_context::android_context().vm();
        av_jni_set_java_vm(vm, std::ptr::null_mut());
    }
    ACTIVITY.with(|a| a.set(app.activity_as_ptr()));
    APP.with(|a| *a.borrow_mut() = Some(app.clone()));
    *qr::DUMP.lock().unwrap() = app.external_data_path().map(|d| d.join("qr_input.pgm"));
    slint::android::init(app).expect("slint android init");
    if let Err(e) = run() {
        log(&format!("error: {e}"));
    }
}

fn log(msg: &str) {
    use std::ffi::CString;
    extern "C" {
        fn __android_log_write(prio: i32, tag: *const std::ffi::c_char, text: *const std::ffi::c_char) -> i32;
    }
    let (tag, text) = (CString::new("lumen").unwrap(), CString::new(msg.replace('\0', " ")).unwrap());
    unsafe { __android_log_write(4, tag.as_ptr(), text.as_ptr()) };
}

struct Track {
    id: i64,
    kind: String,
    lang: String,
    title: String,
    codec: String,
    selected: bool,
    external: bool,
}

fn read_tracks() -> Vec<Track> {
    MPV.with(|m| {
        let m = m.borrow();
        let Some(m) = m.as_ref() else { return Vec::new() };
        let n: i64 = m.get_string("track-list/count").and_then(|x| x.parse().ok()).unwrap_or(0);
        (0..n)
            .filter_map(|i| {
                let g = |k: &str| m.get_string(&format!("track-list/{i}/{k}")).unwrap_or_default();
                Some(Track { id: g("id").parse().ok()?, kind: g("type"), lang: g("lang"), title: g("title"), codec: g("codec"), selected: g("selected") == "yes", external: g("external") == "yes" })
            })
            .collect()
    })
}

fn lang_label(code: &str) -> String {
    if let Some(l) = config::lang(code) {
        return l.name.to_string();
    }
    let c = code.to_lowercase();
    match c.split(['-', '_']).next().unwrap_or("") {
        "" | "und" => "Unknown".into(),
        "pt" | "por" => "Português".into(),
        "en" | "eng" => "English".into(),
        "es" | "spa" => "Español".into(),
        "fr" | "fre" | "fra" => "Français".into(),
        "de" | "ger" | "deu" => "Deutsch".into(),
        "it" | "ita" => "Italiano".into(),
        _ => code.to_string(),
    }
}

const SUB_COLORS: [&str; 4] = ["#FFFFFF", "#FFE15C", "#7DE3FF", "#9CFF8A"];

/// Subtitle style from the settings (size, colour, box, position) applied to mpv.
fn apply_style() {
    let c = config::Config::load();
    MPV.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            m.set_property("sub-scale", &format!("{:.2}", c.sub_scale.clamp(0.5, 2.5)));
            m.set_property("sub-color", if c.sub_color.is_empty() { "#FFFFFF" } else { &c.sub_color });
            m.set_property("sub-border-style", if c.sub_box { "background-box" } else { "outline-and-shadow" });
            m.set_property("sub-back-color", "#C0000000");
            m.set_property("sub-pos", &c.sub_pos.clamp(50, 100).to_string());
        }
    });
}

fn show_style(ui: &AppWindow) {
    let c = config::Config::load();
    ui.set_st_scale(c.sub_scale.clamp(0.5, 2.5));
    ui.set_st_pos(c.sub_pos.clamp(50, 100) as f32);
    ui.set_st_box(c.sub_box);
    ui.set_st_color_index(SUB_COLORS.iter().position(|x| x.eq_ignore_ascii_case(&c.sub_color)).unwrap_or(0) as i32);
}

fn set_style(ui: &AppWindow, what: &str, v: f32) {
    let mut c = config::Config::load();
    match what {
        "scale" => c.sub_scale = (v * 20.0).round() / 20.0,
        "pos" => c.sub_pos = v.round() as i32,
        "color" => c.sub_color = SUB_COLORS.get(v as usize).unwrap_or(&"#FFFFFF").to_string(),
        "box" => c.sub_box = v > 0.5,
        _ => {}
    }
    c.save();
    apply_style();
    show_style(ui);
}

/// Built-in subtitle and audio lists + delay, from mpv.
fn refresh_tracks(ui: &AppWindow) {
    if ui.get_screen() == "cast" {
        let s = CAST_STATE.with(|c| c.borrow().clone());
        let mut subs = vec![Opt { label: "Off".into(), sub: "".into(), selected: s.sub_sel < 0, header: false }];
        let mut sub_ids = vec![None];
        for t in &s.subs {
            subs.push(Opt { label: lang_label(&t.label).into(), sub: "".into(), selected: s.sub_sel == t.index, header: false });
            sub_ids.push(Some(t.index));
        }
        let audio: Vec<Opt> = s.audio.iter().map(|t| Opt { label: lang_label(&t.label).into(), sub: "".into(), selected: false, header: false }).collect();
        ui.set_sub_opts(ModelRc::from(Rc::new(VecModel::from(subs))));
        ui.set_audio_opts(ModelRc::from(Rc::new(VecModel::from(audio))));
        SUB_IDS.with(|x| *x.borrow_mut() = sub_ids);
        AUD_IDS.with(|x| *x.borrow_mut() = s.audio.iter().map(|t| t.index).collect());
        ui.set_sub_delay_text(format!("{:+.1} s", s.delay).into());
        return;
    }
    let tracks = read_tracks();
    let any_sub = tracks.iter().any(|t| t.kind == "sub" && t.selected);
    let mut subs = vec![Opt { label: "Off".into(), sub: "".into(), selected: !any_sub, header: false }];
    let mut sub_ids = vec![None];
    for t in tracks.iter().filter(|t| t.kind == "sub") {
        let label = if t.title.is_empty() { lang_label(&t.lang) } else { t.title.clone() };
        let mut extra = vec![lang_label(&t.lang), t.codec.clone()];
        if t.external {
            extra.push("downloaded".into());
        }
        let sub = extra.into_iter().filter(|x| !x.is_empty() && *x != label && x != "Unknown").collect::<Vec<_>>().join(" · ");
        subs.push(Opt { label: label.into(), sub: sub.into(), selected: t.selected, header: false });
        sub_ids.push(Some(t.id));
    }
    let mut audio = Vec::new();
    let mut aud_ids = Vec::new();
    for t in tracks.iter().filter(|t| t.kind == "audio") {
        let sub = [t.title.clone(), t.codec.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" · ");
        audio.push(Opt { label: lang_label(&t.lang).into(), sub: sub.into(), selected: t.selected, header: false });
        aud_ids.push(t.id);
    }
    ui.set_sub_opts(ModelRc::from(Rc::new(VecModel::from(subs))));
    ui.set_audio_opts(ModelRc::from(Rc::new(VecModel::from(audio))));
    SUB_IDS.with(|x| *x.borrow_mut() = sub_ids);
    AUD_IDS.with(|x| *x.borrow_mut() = aud_ids);
    let d = MPV.with(|m| m.borrow().as_ref().and_then(|m| m.get_f64("sub-delay"))).unwrap_or(0.0);
    ui.set_sub_delay_text(format!("{d:+.1} s").into());
}

fn mpv_set(k: &str, v: &str) {
    MPV.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            m.set_property(k, v);
        }
    })
}

fn refresh_langs(ui: &AppWindow) {
    let langs = config::Config::load().sub_langs;
    let rows: Vec<LangChip> = config::LANGUAGES
        .iter()
        .map(|l| LangChip { name: l.name.into(), order: langs.iter().position(|c| c == l.code).map(|p| p as i32 + 1).unwrap_or(0) })
        .collect();
    ui.set_sub_langs(ModelRc::from(Rc::new(VecModel::from(rows))));
}

fn open_tracks(ui: &AppWindow) {
    ui.set_tracks_open(true);
    ui.set_ptab("subs".into());
    refresh_tracks(ui);
    refresh_langs(ui);
    show_style(ui);
    if let Some(q) = SUBQ.with(|q| q.borrow().clone()) {
        if ui.get_sub_title().is_empty() {
            ui.set_sub_title(q.title.clone().into());
            ui.set_sub_season(if q.season > 0 { q.season.to_string().into() } else { "".into() });
            ui.set_sub_episode(if q.episode > 0 { q.episode.to_string().into() } else { "".into() });
        }
        ui.set_sub_is_ep(q.is_episode());
    }
}

fn online_open(ui: &AppWindow) {
    if ONLINE.with(|o| o.borrow().is_none()) {
        sub_search(ui, false);
    }
}

fn sub_search(ui: &AppWindow, manual: bool) {
    if ui.get_screen() == "cast" {
        // the TV searches (with the same keys and logic); this is only the remote
        if manual {
            cast_send(cast::Cmd::Subsearch {
                title: ui.get_sub_title().to_string(),
                season: ui.get_sub_season().trim().parse().unwrap_or(0),
                episode: ui.get_sub_episode().trim().parse().unwrap_or(0),
            });
        } else if CAST_STATE.with(|c| c.borrow().online.is_empty() && !c.borrow().sub_busy) {
            let q = SUBQ.with(|q| q.borrow().clone()).unwrap_or_default();
            cast_send(cast::Cmd::Subsearch { title: q.title, season: q.season, episode: q.episode });
        }
        cast_online(ui);
        return;
    }
    let cfg = config::Config::load();
    let Some(mut q) = SUBQ.with(|q| q.borrow().clone()) else {
        ui.set_sub_status("Online subtitles are for movies and episodes.".into());
        return;
    };
    if cfg.opensubtitles_key.trim().is_empty() && cfg.subdl_key.trim().is_empty() {
        ui.set_sub_status("No subtitle keys: share the account again from Lumen on the PC to bring them over.".into());
        return;
    }
    if manual {
        let (clean, year) = subs::clean_title(&ui.get_sub_title());
        if clean != q.title {
            q.tmdb = None; // a different title: search by name
            q.year = year;
        }
        q.title = clean;
        q.season = ui.get_sub_season().trim().parse().unwrap_or(0);
        q.episode = ui.get_sub_episode().trim().parse().unwrap_or(0);
    }
    q.langs = cfg.sub_langs.clone();
    SUBQ.with(|x| *x.borrow_mut() = Some(q.clone()));
    ONLINE.with(|o| *o.borrow_mut() = Some(Vec::new()));
    ui.set_sub_busy(true);
    ui.set_sub_status("Searching…".into());
    ui.set_sub_results(ModelRc::default());
    bg(ui, move || subs::search_all(&cfg.opensubtitles_key, &cfg.subdl_key, &q), |ui, (results, errors)| {
        ui.set_sub_busy(false);
        let mut per: Vec<(String, usize)> = Vec::new();
        for r in &results {
            match per.iter_mut().find(|(l, _)| *l == r.lang) {
                Some((_, n)) => *n += 1,
                None => per.push((r.lang.clone(), 1)),
            }
        }
        let mut status = if results.is_empty() {
            "No subtitles found for these languages.".to_string()
        } else {
            format!("{} found ({})", results.len(), per.iter().map(|(l, n)| format!("{l}: {n}")).collect::<Vec<_>>().join(", "))
        };
        if !errors.is_empty() {
            status.push_str(&format!("  ·  {}", errors.join("  ·  ")));
        }
        ui.set_sub_status(status.into());
        ONLINE.with(|o| *o.borrow_mut() = Some(results));
        SUB_FILTER.with(|f| f.borrow_mut().clear());
        render_results(ui);
    });
}

/// Results with the provider filter and sort, grouped by language (in the user's language order).
fn render_results(ui: &AppWindow) {
    let langs = config::Config::load().sub_langs;
    let filter = SUB_FILTER.with(|f| f.borrow().clone());
    let sort = SUB_SORT.with(|f| f.borrow().clone());
    let results = ONLINE.with(|o| o.borrow().clone()).unwrap_or_default();
    let rank = |l: &str| langs.iter().position(|c| c.eq_ignore_ascii_case(l)).unwrap_or(99);
    let mut idx: Vec<usize> = (0..results.len()).filter(|&i| filter.is_empty() || results[i].provider == filter).collect();
    idx.sort_by(|&a, &b| {
        let (ra, rb) = (&results[a], &results[b]);
        rank(&ra.lang).cmp(&rank(&rb.lang)).then_with(|| if sort == "popular" { rb.downloads.cmp(&ra.downloads) } else { a.cmp(&b) })
    });
    let mut rows = Vec::new();
    let mut last = String::new();
    for &i in &idx {
        let r = &results[i];
        let header = if r.lang != last {
            last = r.lang.clone();
            let n = idx.iter().filter(|&&j| results[j].lang == r.lang).count();
            format!("{}  ·  {n}", lang_label(&r.lang).to_uppercase())
        } else {
            String::new()
        };
        let mut extra = vec![r.provider.to_string()];
        if r.downloads > 0 {
            extra.push(format!("{} downloads", r.downloads));
        }
        if r.hearing_impaired {
            extra.push("SDH".into());
        }
        rows.push(SubRow { release: r.release.clone().into(), extra: extra.join("  ·  ").into(), header: header.into() });
    }
    let mut provs = vec![ProvRow { name: "All".into(), count: results.len() as i32 }];
    for r in &results {
        match provs.iter_mut().find(|p| p.name == r.provider) {
            Some(p) => p.count += 1,
            None => provs.push(ProvRow { name: r.provider.into(), count: 1 }),
        }
    }
    ui.set_sub_results(ModelRc::from(Rc::new(VecModel::from(rows))));
    ui.set_sub_providers(ModelRc::from(Rc::new(VecModel::from(provs))));
    ui.set_sub_filter(if filter.is_empty() { "All".into() } else { filter.into() });
    ui.set_sub_sort(if sort.is_empty() { "best".into() } else { sort.into() });
    SUB_VIEW.with(|v| *v.borrow_mut() = idx);
}

fn sub_lang_toggle(ui: &AppWindow, i: usize) {
    let Some(l) = config::LANGUAGES.get(i) else { return };
    let mut c = config::Config::load();
    if let Some(p) = c.sub_langs.iter().position(|x| x == l.code) {
        if c.sub_langs.len() > 1 {
            c.sub_langs.remove(p);
        }
    } else {
        c.sub_langs.push(l.code.to_string());
    }
    let slang = mpv_slang(&c.sub_langs);
    c.save();
    mpv_set("slang", &slang);
    refresh_langs(ui);
    if ui.get_screen() == "cast" {
        cast_send(cast::Cmd::Sublangs { langs: c.sub_langs.clone() });
        return;
    }
    sub_search(ui, true);
}

fn sub_pick(ui: &AppWindow, i: usize) {
    let Some(n) = SUB_VIEW.with(|v| v.borrow().get(i).copied()) else { return };
    if ui.get_screen() == "cast" {
        // the TV downloads it; its state brings the result back
        cast_send(cast::Cmd::Subpick { index: n });
        return;
    }
    let Some(r) = ONLINE.with(|o| o.borrow().as_ref().and_then(|l| l.get(n).cloned())) else { return };
    let Some(q) = SUBQ.with(|q| q.borrow().clone()) else { return };
    let key = config::Config::load().opensubtitles_key;
    let label = format!("{} · {}", lang_label(&r.lang), r.provider);
    ui.set_sub_busy(true);
    ui.set_sub_status(format!("Downloading {label}…").into());
    bg(ui, move || subs::fetch(&key, &r, &q), move |ui, res| {
        ui.set_sub_busy(false);
        match res {
            Ok(path) => {
                mpv_cmd(&["sub-add", &path.to_string_lossy(), "select", &label]);
                ui.set_sub_status(format!("Loaded: {label}").into());
                ui.set_ptab("subs".into());
                // the new track shows up in mpv's list a moment later
                let w = ui.as_weak();
                slint::Timer::single_shot(std::time::Duration::from_millis(400), move || {
                    if let Some(ui) = w.upgrade() {
                        refresh_tracks(&ui);
                    }
                });
            }
            Err(e) => ui.set_sub_status(e.into()),
        }
    });
}

/// mpv `slang` from our language codes (same as the desktop app).
fn mpv_slang(langs: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    for l in langs {
        let base = l.split('-').next().unwrap_or(l).to_lowercase();
        let three = match base.as_str() {
            "pt" => "por", "en" => "eng", "es" => "spa", "fr" => "fre,fra", "de" => "ger,deu", "it" => "ita",
            "nl" => "dut,nld", "pl" => "pol", "ro" => "rum,ron", "tr" => "tur", "ru" => "rus", "ar" => "ara",
            _ => "",
        };
        if l.eq_ignore_ascii_case("pt-BR") {
            out.push("pob".into());
        }
        for c in [l.as_str(), base.as_str()].into_iter().chain(three.split(',')) {
            if !c.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(c)) {
                out.push(c.to_string());
            }
        }
    }
    if out.is_empty() { "no".into() } else { out.join(",") }
}

fn mpv_cmd(args: &[&str]) {
    MPV.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            if let Err(e) = m.command(args) {
                log(&format!("mpv {}: {e}", args[0]));
            }
        }
    });
}

fn account_key(acc: &config::Account) -> String {
    format!("{}|{}", acc.server.trim_end_matches('/'), acc.username)
}

/// "2019 · ★ 7.4" for a poster card.
fn card_sub(it: &Item) -> String {
    let mut v = Vec::new();
    if !it.year.is_empty() {
        v.push(it.year.clone());
    }
    if it.rating > 0.0 {
        v.push(format!("★ {:.1}", it.rating));
    }
    v.join(" · ")
}

/// Show these items as the cards on screen (images load as rows become visible).
fn set_cards(ui: &AppWindow, items: Vec<Item>, sub: impl Fn(&Item) -> String) {
    let rows: Vec<Card> = items.iter().map(|it| Card { title: it.name.clone().into(), sub: sub(it).into(), image: Default::default(), progress: 0.0, rating: Default::default() }).collect();
    let model = Rc::new(VecModel::from(rows));
    ui.set_cards(ModelRc::from(model.clone()));
    CARDS.with(|c| *c.borrow_mut() = Some(model));
    VIEW.with(|v| *v.borrow_mut() = items);
}

fn tab_kind(tab: &str) -> Kind {
    match tab {
        "movies" => Kind::Movie,
        "series" => Kind::Series,
        _ => Kind::Live,
    }
}

fn show_tab(ui: &AppWindow, tab: &str) {
    ui.set_tab(tab.into());
    match tab {
        "live" | "movies" | "series" => {
            BADGE.with(|b| b.borrow_mut().clear());
            build_cats(ui, tab);
            show_cat(ui, 0);
        }
        "home" => build_home(ui),
        "mylist" => {
            ui.set_cats(ModelRc::default());
            let items: Vec<Item> = LIB.with(|l| l.borrow().favourites.iter().filter(|f| !f.name.is_empty()).map(|f| catalog_item(&f.kind, &f.id).unwrap_or_else(|| f.to_item())).collect());
            set_cards(ui, items, card_sub);
        }
        "search" => {
            let q = ui.get_query().to_string();
            search(ui, &q);
        }
        "settings" => {
            load_settings(ui);
            let s = CATALOG.with(|c| {
                let c = c.borrow();
                format!("{} channels · {} movies · {} series", c.live.len(), c.movies.len(), c.series.len())
            });
            ui.set_stats(s.into());
        }
        _ => {}
    }
}

fn dir_size(p: &std::path::Path) -> u64 {
    std::fs::read_dir(p).map(|rd| rd.flatten().map(|e| e.metadata().map(|m| if m.is_dir() { dir_size(&e.path()) } else { m.len() }).unwrap_or(0)).sum()).unwrap_or(0)
}

fn img_dir() -> std::path::PathBuf {
    dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("lumen").join("img")
}

fn load_settings(ui: &AppWindow) {
    let c = config::Config::load();
    ui.set_s_start(if ["live", "movies", "series"].contains(&c.start_page.as_str()) { c.start_page.clone().into() } else { "home".into() });
    ui.set_s_awake(c.keep_awake);
    ui.set_s_autonext(c.autoplay_next);
    ui.set_s_deint(c.deinterlace);
    ui.set_s_subs_default(c.subs_default);
    ui.set_s_autosearch(c.auto_sub_search);
    let mut names: Vec<slint::SharedString> = vec!["Stream default".into()];
    names.extend(config::LANGUAGES.iter().map(|l| slint::SharedString::from(l.name)));
    ui.set_audio_names(ModelRc::from(Rc::new(VecModel::from(names))));
    ui.set_s_audio_index(config::LANGUAGES.iter().position(|l| l.code == c.audio_lang).map(|p| p as i32 + 1).unwrap_or(0));
    ui.set_s_os_key(c.opensubtitles_key.clone().into());
    ui.set_s_subdl_key(c.subdl_key.clone().into());
    refresh_langs(ui);
    show_style(ui);
    let mb = dir_size(&img_dir()) as f64 / 1_048_576.0;
    ui.set_cache_size(format!("{mb:.0} MB").into());
}

fn set_pref(ui: &AppWindow, k: &str, v: &str) {
    let mut c = config::Config::load();
    let on = v == "1";
    match k {
        "start" => c.start_page = v.to_string(),
        "awake" => c.keep_awake = on,
        "autonext" => c.autoplay_next = on,
        "deint" => {
            c.deinterlace = on;
            mpv_set("deinterlace", if on { "auto" } else { "no" });
        }
        "subsdefault" => c.subs_default = on,
        "autosearch" => c.auto_sub_search = on,
        "audio" => {
            let i: usize = v.parse().unwrap_or(0);
            c.audio_lang = if i == 0 { String::new() } else { config::LANGUAGES.get(i - 1).map(|l| l.code.to_string()).unwrap_or_default() };
        }
        _ => {}
    }
    c.save();
    load_settings(ui);
}

/// Category list for a tab: "All", then favourite categories (in the order they were starred), then the rest.
fn build_cats(ui: &AppWindow, tab: &str) {
    let kind = tab_kind(tab);
    let (cats, ids) = CATALOG.with(|c| {
        let c = c.borrow();
        let (items, cats) = match kind {
            Kind::Movie => (&c.movies, &c.movie_cats),
            Kind::Series => (&c.series, &c.series_cats),
            _ => (&c.live, &c.live_cats),
        };
        let mut counts = std::collections::HashMap::<&str, i32>::new();
        for it in items {
            *counts.entry(it.category.as_str()).or_default() += 1;
        }
        let mut list: Vec<(Option<usize>, String, String, i32)> = LIB.with(|l| {
            let l = l.borrow();
            cats.iter()
                .filter_map(|cat| {
                    let n = counts.get(cat.id.as_str()).copied().unwrap_or(0);
                    (n > 0).then(|| (l.fav_cat_pos(tab, &cat.id, &cat.name), cat.name.clone(), cat.id.clone(), n))
                })
                .collect()
        });
        // stable: favourites first in their order, the rest keep the provider's order
        list.sort_by_key(|(p, ..)| p.unwrap_or(usize::MAX));
        let mut rows = vec![Cat { name: "All".into(), count: items.len() as i32, idx: 0, fav: false }];
        let mut ids = vec![String::new()];
        for (p, name, id, n) in list {
            rows.push(Cat { name: name.into(), count: n, idx: rows.len() as i32, fav: p.is_some() });
            ids.push(id);
        }
        (rows, ids)
    });
    ui.set_cats(ModelRc::from(Rc::new(VecModel::from(cats))));
    CAT_IDS.with(|c| *c.borrow_mut() = ids);
    let q = CAT_Q.with(|q| q.borrow().clone());
    ui.invoke_cat_filter(q.into());
}

fn show_cat(ui: &AppWindow, i: usize) {
    ui.set_cat_index(i as i32);
    let id = CAT_IDS.with(|c| c.borrow().get(i).cloned()).unwrap_or_default();
    let tab = ui.get_tab().to_string();
    let kind = tab_kind(&tab);
    let mut items: Vec<Item> = CATALOG.with(|c| {
        let c = c.borrow();
        let all = match kind {
            Kind::Movie => &c.movies,
            Kind::Series => &c.series,
            _ => &c.live,
        };
        all.iter().filter(|it| id.is_empty() || it.category == id).cloned().collect()
    });
    if kind == Kind::Live {
        ui.set_badges(ModelRc::default());
        let now: Vec<Option<(String, f32)>> = items.iter().map(epg_now).collect();
        set_cards(ui, items, |_| String::new());
        CARDS.with(|c| {
            if let Some(m) = c.borrow().as_ref() {
                for (i, n) in now.into_iter().enumerate() {
                    if let (Some((t, p)), Some(mut row)) = (n, m.row_data(i)) {
                        row.sub = t.into();
                        row.progress = p;
                        m.set_row_data(i, row);
                    }
                }
            }
        });
        return;
    }
    // service / 4K pills with counts (as on the desktop), then the chosen one filters the list
    let marks: Vec<xtream::Badges> = items.iter().map(|it| xtream::badges(&it.tag, &it.name)).collect();
    let mut pills: Vec<(String, usize)> = Vec::new();
    for b in &marks {
        if !b.service.is_empty() {
            match pills.iter_mut().find(|(n, _)| n == b.service) {
                Some(p) => p.1 += 1,
                None => pills.push((b.service.to_string(), 1)),
            }
        }
    }
    pills.sort_by(|a, b| b.1.cmp(&a.1));
    let uhd = marks.iter().filter(|b| b.uhd).count();
    if uhd > 0 {
        pills.insert(0, ("4K".into(), uhd));
    }
    let bf = BADGE.with(|b| b.borrow().clone());
    if !bf.is_empty() && !pills.iter().any(|(n, _)| *n == bf) {
        pills.push((bf.clone(), 0));
    }
    ui.set_badges(ModelRc::from(Rc::new(VecModel::from(
        pills.iter().map(|(n, c)| Cat { name: n.clone().into(), count: *c as i32, idx: 0, fav: false }).collect::<Vec<_>>(),
    ))));
    ui.set_badge(bf.clone().into());
    if !bf.is_empty() {
        let keep: Vec<bool> = marks.iter().map(|b| if bf == "4K" { b.uhd } else { b.service == bf }).collect();
        let mut k = keep.into_iter();
        items.retain(|_| k.next().unwrap_or(true));
    }
    let sort = SORT.with(|s| s.borrow().clone());
    ui.set_sort(sort.clone().into());
    match sort.as_str() {
        "newest" => items.sort_by(|a, b| {
            let key = |it: &Item| (if it.released.is_empty() { it.year.clone() } else { it.released.clone() }, it.added);
            key(b).cmp(&key(a))
        }),
        "rating" => items.sort_by(|a, b| b.rating.partial_cmp(&a.rating).unwrap_or(std::cmp::Ordering::Equal)),
        "az" => items.sort_by_cached_key(|it| it.name.to_lowercase()),
        _ => {}
    }
    set_cards(ui, items, card_sub);
}

/// Search across everything, grouped like the PC: channels, movies, series.
fn search(ui: &AppWindow, q: &str) {
    let q = q.trim().to_lowercase();
    let mut secs: Vec<Sec> = Vec::new();
    let mut total = 0;
    if q.chars().count() >= 2 {
        CATALOG.with(|c| {
            let c = c.borrow();
            for (title, kind, items) in [("Channels", "live", &c.live), ("Movies", "poster", &c.movies), ("Series", "poster", &c.series)] {
                let found: Vec<&Item> = items.iter().filter(|it| it.name.to_lowercase().contains(&q)).collect();
                total += found.len();
                let v: Vec<(Card, String, HomeAct)> = found.into_iter().take(60).map(|it| {
                    let (mut card, k) = item_card(it);
                    if it.kind == Kind::Live {
                        card.title = it.name.clone().into();
                        card.sub = epg_now(it).map(|(t, _)| t).unwrap_or_default().into();
                        (card, k, HomeAct::Play(it.clone()))
                    } else {
                        (card, k, HomeAct::Details(it.clone()))
                    }
                }).collect();
                if !v.is_empty() {
                    let n = v.len();
                    secs.push((format!("{title}  ·  {}", if n == 60 { "60+".to_string() } else { n.to_string() }), kind, v));
                }
            }
        });
    }
    let (rows, store) = make_rows(secs);
    SEARCH.with(|h| *h.borrow_mut() = store);
    ui.set_search_count(format!("{} results", fmt_count(total)).into());
    ui.set_search_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}

/// Image for a cache key now, or an empty image (it arrives later through `images::init`'s callback).
fn image_now(key: &str) -> slint::Image {
    if key.is_empty() || key == images::BIG { Default::default() } else { images::get(key).unwrap_or_default() }
}

fn meta_line(year: &str, genre: &str, rating: f32, duration: &str) -> String {
    let mut v: Vec<String> = Vec::new();
    for x in [year, duration, genre] {
        if !x.is_empty() {
            v.push(x.to_string());
        }
    }
    if rating > 0.0 {
        v.push(format!("★ {rating:.1}"));
    }
    v.join("  ·  ")
}

fn open_details(ui: &AppWindow, it: Item) {
    let series = it.kind == Kind::Series;
    let (poster, backdrop) = (it.image.clone(), if it.backdrop.is_empty() { String::new() } else { format!("{}{}", images::BIG, it.backdrop) });
    DETAIL_IMGS.with(|d| *d.borrow_mut() = (poster.clone(), backdrop.clone()));
    ui.set_d_title(it.name.clone().into());
    ui.set_d_meta(meta_line(&it.year, &it.genre, 0.0, "").into());
    ui.set_d_plot(it.plot.clone().into());
    ui.set_d_poster(image_now(&poster));
    ui.set_d_backdrop(image_now(&backdrop));
    ui.set_d_series(series);
    ui.set_d_loading("Loading…".into());
    ui.set_seasons(ModelRc::default());
    ui.set_episodes(ModelRc::default());
    ui.set_season_index(0);
    SEASONS.with(|s| s.borrow_mut().clear());
    DETAIL.with(|d| *d.borrow_mut() = Some(it.clone()));
    ui.set_d_fav(LIB.with(|l| l.borrow().is_fav(library::kind_str(it.kind), &it.id)));
    ui.set_d_continue("".into());
    CONT_TARGET.with(|c| c.set(None));
    let resume = LIB.with(|l| l.borrow().resume_position("movie", &it.id, ""));
    ui.set_d_can_restart(resume.is_some());
    ui.set_d_rating(if it.rating > 0.0 { format!("★ {:.1}", it.rating) } else { String::new() }.into());
    ui.set_d_cast("".into());
    ui.set_d_director("".into());
    ui.set_d_play_label(match resume {
        Some(p) => format!("Resume from {}", fmt_time(p)).into(),
        None => "Play".into(),
    });
    ui.set_screen("details".into());
    let Some(client) = CLIENT.with(|c| c.borrow().clone()) else { return };
    let id = it.id.clone();
    if series {
        bg(ui, move || client.series_data(&id), move |ui, r| {
            if DETAIL.with(|d| d.borrow().as_ref().map(|d| d.id.clone())) != Some(it.id.clone()) {
                return;
            }
            match r {
                Ok(d) => {
                    if !d.plot.is_empty() {
                        ui.set_d_plot(d.plot.clone().into());
                    }
                    ui.set_d_meta(meta_line(&if d.year.is_empty() { it.year.clone() } else { d.year.clone() }, &d.genre, 0.0, "").into());
                    if d.rating > 0.0 {
                        ui.set_d_rating(format!("★ {:.1}", d.rating).into());
                    }
                    set_backdrop(ui, &d.backdrop);
                    let names: Vec<slint::SharedString> = d.seasons.iter().map(|(n, _)| format!("Season {n}").into()).collect();
                    ui.set_seasons(ModelRc::from(Rc::new(VecModel::from(names))));
                    ui.set_d_loading(if d.seasons.is_empty() { "No episodes.".into() } else { "".into() });
                    SEASONS.with(|s| *s.borrow_mut() = d.seasons);
                    let target = continue_target(&it.id);
                    CONT_TARGET.with(|c| c.set(target.as_ref().map(|t| (t.0, t.1))));
                    select_season(ui, target.as_ref().map(|t| t.0).unwrap_or(0));
                    if let Some((s, e, label)) = target {
                        ui.set_d_continue(label.into());
                        if CONT_AUTO.with(|a| a.borrow_mut().take_if(|x| *x == it.id).is_some()) {
                            play_episode_at(ui, s, e);
                        }
                    }
                }
                Err(e) => ui.set_d_loading(format!("Couldn't load the episodes: {e}").into()),
            }
        });
    } else {
        bg(ui, move || client.vod_info(&id), move |ui, r| {
            if DETAIL.with(|d| d.borrow().as_ref().map(|d| d.id.clone())) != Some(it.id.clone()) {
                return;
            }
            ui.set_d_loading("".into());
            if let Some(v) = r {
                if !v.plot.is_empty() {
                    ui.set_d_plot(v.plot.clone().into());
                }
                let year = if v.year.is_empty() { it.year.clone() } else { v.year.clone() };
                ui.set_d_meta(meta_line(&year, &v.genre, 0.0, &v.duration).into());
                if v.rating > 0.0 {
                    ui.set_d_rating(format!("★ {:.1}", v.rating).into());
                }
                ui.set_d_cast(v.cast.clone().into());
                ui.set_d_director(v.director.clone().into());
                set_backdrop(ui, &v.backdrop);
            }
        });
    }
}

fn set_backdrop(ui: &AppWindow, url: &str) {
    if url.is_empty() || DETAIL_IMGS.with(|d| !d.borrow().1.is_empty()) {
        return;
    }
    let key = format!("{}{}", images::BIG, url);
    DETAIL_IMGS.with(|d| d.borrow_mut().1 = key.clone());
    ui.set_d_backdrop(image_now(&key));
}

fn select_season(ui: &AppWindow, i: usize) {
    ui.set_season_index(i as i32);
    let series_id = DETAIL.with(|d| d.borrow().as_ref().map(|d| d.id.clone())).unwrap_or_default();
    let last = LIB.with(|l| l.borrow().history.iter().find(|h| h.kind == "episode" && h.series_id == series_id).cloned());
    let next = CONT_TARGET.with(|c| c.get());
    let (eps, keys): (Vec<Ep>, Vec<String>) = SEASONS.with(|s| {
        s.borrow()
            .get(i)
            .map(|(_, list)| {
                list.iter()
                    .enumerate()
                    .map(|(n, e)| {
                        let title = if e.name.is_empty() { format!("Episode {}", e.episode) } else { format!("{}. {}", e.episode, e.name) };
                        let sub = [e.detail.clone(), e.genre.clone()].into_iter().filter(|x| !x.is_empty()).collect::<Vec<_>>().join("  ·  ");
                        let progress = match &last {
                            Some(h) if h.id == e.id && h.duration > 0.0 => if h.finished() { 1.0 } else { (h.position / h.duration) as f32 },
                            _ => 0.0,
                        };
                        let up_next = next == Some((i, n)) && last.is_some();
                        (Ep { title: title.into(), sub: sub.into(), plot: e.plot.clone().into(), image: image_now(&e.image), progress, up_next }, e.image.clone())
                    })
                    .unzip()
            })
            .unwrap_or_default()
    });
    let model = Rc::new(VecModel::from(eps));
    ui.set_episodes(ModelRc::from(model.clone()));
    EPS.with(|x| *x.borrow_mut() = Some((model, keys)));
}

fn play(ui: &AppWindow, item: &Item, title: &str, sub: &str) {
    let Some(url) = CLIENT.with(|c| c.borrow().as_ref().map(|c| c.stream_url(item))) else { return };
    log(&format!("play: {title} {sub}"));
    let cfg = config::Config::load();
    if ui.get_screen() == "player" {
        save_progress(true);
    }
    let mut entry = library::Entry::from_item(item);
    if item.kind == Kind::Episode {
        if let Some(d) = DETAIL.with(|d| d.borrow().clone()) {
            entry.series_id = d.id.clone();
            entry.series_name = d.name.clone();
            entry.series_image = d.image.clone();
        }
    }
    let resume = if NO_RESUME.with(|n| n.replace(false)) { None } else { LIB.with(|l| l.borrow().resume_position(&entry.kind, &entry.id, &entry.series_id)) };
    let (clean, year) = subs::clean_title(if item.kind == Kind::Episode { title } else { &item.name });
    let q = subs::Query {
        title: clean,
        year: year.or_else(|| item.year.parse().ok()),
        tmdb: (!item.tmdb.is_empty()).then(|| item.tmdb.clone()),
        season: item.season,
        episode: item.episode,
        langs: config::Config::load().sub_langs,
    };
    SUBQ.with(|x| *x.borrow_mut() = (item.kind != Kind::Live).then_some(q.clone()));
    ONLINE.with(|o| o.borrow_mut().take());
    ui.set_sub_status("".into());
    ui.set_sub_title("".into());
    ui.set_sub_results(ModelRc::default());
    ui.set_sub_providers(ModelRc::default());
    if CAST.with(|c| c.borrow().is_some()) {
        // casting: the TV plays it, the phone becomes the remote
        CUR_ITEM.with(|c| *c.borrow_mut() = Some(item.clone()));
        cast_send(cast::Cmd::Play { url, title: title.to_string(), sub: sub.to_string(), start: resume.unwrap_or(0.0), live: item.kind == Kind::Live, id: entry.id.clone() });
        if item.kind != Kind::Live {
            cast_send(cast::Cmd::Subquery { title: q.title.clone(), year: q.year.unwrap_or(0), tmdb: q.tmdb.clone().unwrap_or_default(), season: q.season, episode: q.episode });
        }
        CAST_STATE.with(|c| *c.borrow_mut() = cast::TvState::default());
        CAST_ENTRY.with(|c| *c.borrow_mut() = Some(entry));
        ui.set_c_title(title.into());
        ui.set_c_sub(sub.into());
        ui.set_c_live(item.kind == Kind::Live);
        ui.set_c_pos(resume.unwrap_or(0.0) as f32);
        ui.set_c_dur(0.0);
        ui.set_c_state("loading".into());
        ui.set_cast_msg("".into());
        if ui.get_screen() != "cast" {
            ui.set_cast_return(if ui.get_screen() == "player" { "main".into() } else { ui.get_screen() });
        }
        ui.set_screen("cast".into());
        return;
    }
    ui.set_p_fav(LIB.with(|l| l.borrow().is_fav(&entry.kind, &entry.id)));
    PLAYING.with(|p| *p.borrow_mut() = Some(entry));
    CUR_ITEM.with(|c| *c.borrow_mut() = Some(item.clone()));
    MPV.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            m.set_property("start", &resume.map(|p| format!("{p:.0}")).unwrap_or_else(|| "none".into()));
            m.set_property("slang", &mpv_slang(&cfg.sub_langs));
            m.set_property("sid", if cfg.subs_default { "auto" } else { "no" });
            m.set_property("deinterlace", if cfg.deinterlace { "auto" } else { "no" });
            m.set_property("alang", &if cfg.audio_lang.is_empty() { String::new() } else { mpv_slang(&[cfg.audio_lang.clone()]) });
        }
    });
    mpv_cmd(&["loadfile", &url]);
    mpv_cmd(&["set", "pause", "no"]);
    apply_style();
    PLAYER_BACK.with(|b| *b.borrow_mut() = ui.get_screen().to_string());
    ui.set_playing(title.into());
    ui.set_playing_sub(sub.into());
    ui.set_p_live(item.kind == Kind::Live);
    if item.kind == Kind::Live {
        render_player_epg(ui, item);
    }
    ui.set_p_pos(0.0);
    ui.set_p_dur(0.0);
    ui.set_p_paused(false);
    ui.set_p_buffering(true);
    ui.set_screen("player".into());
    keep_awake(cfg.keep_awake);
    fullscreen(true);
    ui.set_p_has_next(false);
    if item.kind != Kind::Episode {
        CUR_EP.with(|c| c.set(None));
    }
    let gen = PLAY_GEN.with(|g| {
        g.set(g.get().wrapping_add(1));
        g.get()
    });
    // position / pause / buffering while the player is open; end of episode -> next; online subtitles if none built in
    let t = Rc::new(slint::Timer::default());
    let (t2, w) = (t.clone(), ui.as_weak());
    let (started, ticks, ended) = (std::cell::Cell::new(false), std::cell::Cell::new(0u32), std::cell::Cell::new(false));
    t.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(500), move || {
        let Some(ui) = w.upgrade() else { return t2.stop() };
        if ui.get_screen() != "player" || PLAY_GEN.with(|g| g.get()) != gen {
            return t2.stop();
        }
        let mut idle = false;
        MPV.with(|m| {
            if let Some(m) = m.borrow().as_ref() {
                let pos = m.get_f64("time-pos");
                if pos.is_some() {
                    started.set(true);
                }
                idle = m.get_flag("idle-active").unwrap_or(false);
                ui.set_p_pos(pos.unwrap_or(0.0) as f32);
                ui.set_p_dur(m.get_f64("duration").unwrap_or(0.0) as f32);
                ui.set_p_paused(m.get_flag("pause").unwrap_or(false));
                ui.set_p_buffering(!idle && (pos.is_none() || m.get_flag("paused-for-cache").unwrap_or(false) || m.get_flag("seeking").unwrap_or(false)));
            }
        });
        if started.get() {
            ticks.set(ticks.get() + 1);
            if ticks.get() == 8 {
                auto_subs(&ui);
            }
            if ticks.get() % 20 == 0 {
                save_progress(ticks.get() % 60 == 0);
            }
            if ticks.get() % 120 == 0 && ui.get_p_live() {
                if let Some(it) = CUR_ITEM.with(|c| c.borrow().clone()) {
                    render_player_epg(&ui, &it);
                }
            }
        }
        if started.get() && idle && !ended.get() {
            ended.set(true);
            episode_ended(&ui);
        }
    });
    std::mem::forget(t); // stops itself when the player closes or another play starts
}

fn keep_awake(on: bool) {
    // Not AndroidApp::set_window_flags: it takes a lock that the event loop holds while it runs our
    // callbacks (froze play()), and from another thread it deadlocked with the back button / focus change.
    // ANativeActivity_setWindowFlags only posts a message to the UI thread. NativeActivity keeps its
    // native handle (a struct that starts with the ANativeActivity) in the long field mNativeHandle.
    const KEEP_SCREEN_ON: u32 = 0x80;
    let (add, remove) = if on { (KEEP_SCREEN_ON, 0) } else { (0, KEEP_SCREEN_ON) };
    window_flags(add, remove);
}

/// Watching: hide the status bar (clock, Wi-Fi, battery) — WindowManager.LayoutParams.FLAG_FULLSCREEN.
fn fullscreen(on: bool) {
    const FULLSCREEN: u32 = 0x400;
    let (add, remove) = if on { (FULLSCREEN, 0) } else { (0, FULLSCREEN) };
    window_flags(add, remove);
}

fn window_flags(add: u32, remove: u32) {
    extern "C" {
        fn ANativeActivity_setWindowFlags(activity: *mut std::ffi::c_void, add: u32, remove: u32);
    }
    let handle = with_activity(|env, act| env.get_field(act, "mNativeHandle", "J")?.j()).unwrap_or(0);
    if handle != 0 {
        unsafe { ANativeActivity_setWindowFlags(handle as *mut std::ffi::c_void, add, remove) };
    } else {
        log("window flags: no native activity handle");
    }
}

/// The next episode after the one playing (next in the season, else the first of the next season).
fn next_episode() -> Option<(usize, usize)> {
    let (s, e) = CUR_EP.with(|c| c.get())?;
    SEASONS.with(|x| {
        let x = x.borrow();
        if e + 1 < x.get(s)?.1.len() {
            Some((s, e + 1))
        } else if x.get(s + 1).is_some_and(|n| !n.1.is_empty()) {
            Some((s + 1, 0))
        } else {
            None
        }
    })
}

fn play_episode_at(ui: &AppWindow, s: usize, e: usize) {
    let Some(ep) = SEASONS.with(|x| x.borrow().get(s).and_then(|(_, l)| l.get(e).cloned())) else { return };
    let series = DETAIL.with(|d| d.borrow().as_ref().map(|d| d.name.clone())).unwrap_or_default();
    let sub = format!("S{} E{} · {}", ep.season, ep.episode, ep.name);
    // the details page underneath follows along
    if ui.get_season_index() as usize != s {
        select_season(ui, s);
    }
    CUR_EP.with(|c| c.set(Some((s, e))));
    let back = if ui.get_screen() == "player" { PLAYER_BACK.with(|b| b.borrow().clone()) } else { ui.get_screen().to_string() };
    play(ui, &ep, &series, &sub);
    PLAYER_BACK.with(|b| *b.borrow_mut() = back);
    ui.set_p_has_next(next_episode().is_some());
}

/// An episode ended: the next one starts 3 s later (if the setting is on), else back to the details.
fn episode_ended(ui: &AppWindow) {
    LIB.with(|l| l.borrow().save());
    let next = next_episode().filter(|_| config::Config::load().autoplay_next);
    let Some((s, e)) = next else {
        if CUR_EP.with(|c| c.get()).is_some() || !ui.get_p_live() {
            ui.invoke_stop();
        }
        return;
    };
    ui.set_status("Next episode in 3 s…".into());
    ui.set_playing_sub("Next episode in 3 s…".into());
    let gen = PLAY_GEN.with(|g| g.get());
    let w = ui.as_weak();
    slint::Timer::single_shot(std::time::Duration::from_secs(3), move || {
        let Some(ui) = w.upgrade() else { return };
        if ui.get_screen() == "player" && PLAY_GEN.with(|g| g.get()) == gen {
            play_episode_at(&ui, s, e);
        }
    });
}

/// No built-in subtitle in the user's languages: search online and load the best match (setting).
fn auto_subs(ui: &AppWindow) {
    let cfg = config::Config::load();
    let Some(q) = SUBQ.with(|q| q.borrow().clone()) else { return };
    if !cfg.auto_sub_search || !cfg.subs_default || (cfg.opensubtitles_key.trim().is_empty() && cfg.subdl_key.trim().is_empty()) {
        return;
    }
    let wanted: Vec<String> = mpv_slang(&cfg.sub_langs).split(',').map(|x| x.to_lowercase()).collect();
    if read_tracks().iter().any(|t| t.kind == "sub" && wanted.contains(&t.lang.to_lowercase())) {
        return;
    }
    let gen = PLAY_GEN.with(|g| g.get());
    log("subs: none built in, searching online");
    bg(ui, move || {
        let (mut res, _) = subs::search_all(&cfg.opensubtitles_key, &cfg.subdl_key, &q);
        let rank = |l: &str| cfg.sub_langs.iter().position(|c| c.eq_ignore_ascii_case(l)).unwrap_or(99);
        res.sort_by_key(|r| rank(&r.lang)); // stable: best match first within a language
        let best = res.first().cloned()?;
        let path = subs::fetch(&cfg.opensubtitles_key, &best, &q).ok()?;
        Some((res, best, path))
    }, move |ui, r| {
        let Some((res, best, path)) = r else { return };
        if PLAY_GEN.with(|g| g.get()) != gen {
            return;
        }
        let label = format!("{} · {}", lang_label(&best.lang), best.provider);
        mpv_cmd(&["sub-add", &path.to_string_lossy(), "select", &label]);
        ONLINE.with(|o| *o.borrow_mut() = Some(res));
        render_results(ui);
        ui.set_sub_status(format!("Loaded from online: {label}").into());
    });
}

/// Signed in: landscape app, catalogue from the disk cache (12 h) or the server.
fn enter_app(ui: &AppWindow, client: Client, fresh: bool) {
    let key = account_key(&client.acc);
    CLIENT.with(|c| *c.borrow_mut() = Some(client.clone()));
    if ui.get_screen() != "main" {
        let start = config::Config::load().start_page;
        ui.set_tab(if ["live", "movies", "series"].contains(&start.as_str()) { start.into() } else { "home".into() });
    }
    set_landscape(true);
    ui.set_screen("main".into());
    ui.set_loading("Loading channels, movies and series…".into());
    show_tab(ui, &ui.get_tab().to_string());
    bg(
        ui,
        move || {
            if !fresh {
                if let Some(c) = home::load_cache(&key).filter(|c| home::now() - c.saved < 12 * 3600) {
                    return Ok(c.catalog);
                }
            }
            let cat = home::fetch(&client)?;
            home::save_cache(&home::CacheFile { key: format!("{key}|{}", home::CACHE_VERSION), saved: home::now(), catalog: cat.clone(), featured: Vec::new() });
            Ok::<_, String>(cat)
        },
        |ui, r| match r {
            Ok(cat) => {
                log(&format!("catalogue: {} live, {} movies, {} series", cat.live.len(), cat.movies.len(), cat.series.len()));
                CATALOG.with(|c| *c.borrow_mut() = cat.clone());
                fill_favs();
                load_guide(ui);
                ui.set_loading("".into());
                load_featured(ui, cat);
                show_tab(ui, &ui.get_tab().to_string());
            }
            Err(e) => ui.set_loading(format!("Couldn't load the catalogue: {e}").into()),
        },
    );
}

fn run() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    ui.set_version(env!("CARGO_PKG_VERSION").into());
    let cfg = config::Config::load();
    if let Some(a) = &cfg.account {
        ui.set_server(a.server.clone().into());
        ui.set_username(a.username.clone().into());
        ui.set_password(a.password.clone().into());
    }

    LIB.with(|l| *l.borrow_mut() = library::Library::load());
    match mpv::Mpv::new() {
        Ok(m) => MPV.with(|x| *x.borrow_mut() = Some(m)),
        Err(e) => log(&format!("mpv: {e}")),
    }

    // posters / logos: fill in whatever is on screen when an image arrives
    let w = ui.as_weak();
    images::init(move |key, img| {
        let Some(ui) = w.upgrade() else { return };
        let rows: Vec<usize> = VIEW.with(|v| v.borrow().iter().enumerate().filter(|(_, it)| it.image == key).map(|(i, _)| i).collect());
        if !rows.is_empty() {
            CARDS.with(|c| {
                if let Some(m) = c.borrow().as_ref() {
                    for i in rows {
                        if let Some(mut row) = m.row_data(i) {
                            row.image = img.clone();
                            m.set_row_data(i, row);
                        }
                    }
                }
            });
        }
        let upd = |h: &RefCell<Vec<HomeSec>>| {
            for sec in h.borrow().iter() {
                for (i, k) in sec.keys.iter().enumerate() {
                    if *k == key {
                        if let Some(mut row) = sec.model.row_data(i) {
                            row.image = img.clone();
                            sec.model.set_row_data(i, row);
                        }
                    }
                }
            }
        };
        HOME.with(upd);
        SEARCH.with(upd);
        EPS.with(|x| {
            if let Some((m, keys)) = x.borrow().as_ref() {
                for (i, k) in keys.iter().enumerate() {
                    if *k == key {
                        if let Some(mut row) = m.row_data(i) {
                            row.image = img.clone();
                            m.set_row_data(i, row);
                        }
                    }
                }
            }
        });
        if featured_key(F_INDEX.with(|f| f.get())).as_deref() == Some(key) {
            ui.set_f_image(img.clone());
        }
        let (p, b) = DETAIL_IMGS.with(|d| d.borrow().clone());
        if p == key {
            ui.set_d_poster(img.clone());
        }
        if b == key {
            ui.set_d_backdrop(img.clone());
        }
    });

    // video: mpv draws into the same GL surface, underneath the (transparent) player screen
    let weak = ui.as_weak();
    ui.window()
        .set_rendering_notifier(move |state, api| match state {
            RenderingState::RenderingSetup => {
                if let GraphicsAPI::NativeOpenGL { get_proc_address } = api {
                    let w = weak.clone();
                    let on_update: Box<dyn Fn() + Send + Sync> = Box::new(move || {
                        let w = w.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let Some(ui) = w.upgrade() {
                                ui.window().request_redraw();
                            }
                        });
                    });
                    CAMGL.with(|c| *c.borrow_mut() = camgl::CamGl::new(get_proc_address));
                    GLSTATE.with(|g| *g.borrow_mut() = mpv::GlReset::load(get_proc_address));
                    MPV.with(|m| {
                        if let Some(m) = m.borrow_mut().as_mut() {
                            match m.init_gl(get_proc_address, on_update) {
                                Ok(()) => log("mpv: GL render context ready"),
                                Err(e) => log(&format!("mpv init_gl: {e}")),
                            }
                        }
                    });
                } else {
                    log("renderer is not OpenGL: video cannot be drawn");
                }
            }
            RenderingState::BeforeRendering => {
                if let Some(ui) = weak.upgrade() {
                    if ui.get_screen() == "scan" {
                        let size = ui.window().size();
                        let reader = SCANNER.with(|s| s.borrow().as_ref().map(|s| s.preview_reader()));
                        if let Some(reader) = reader {
                            GLSTATE.with(|g| {
                                let g = g.borrow();
                                let saved = g.as_ref().map(|g| unsafe {
                                    let s = g.save();
                                    g.apply();
                                    s
                                });
                                CAMGL.with(|c| {
                                    if let Some(c) = c.borrow_mut().as_mut() {
                                        unsafe { c.draw(reader, size.width as i32, size.height as i32, CAM_ROT.with(|r| r.get())) };
                                    }
                                });
                                if let (Some(g), Some(s)) = (g.as_ref(), saved) {
                                    unsafe { g.restore(&s) };
                                }
                            });
                        }
                    }
                    if ui.get_screen() == "player" {
                        let size = ui.window().size();
                        MPV.with(|m| {
                            if let Some(m) = m.borrow().as_ref() {
                                m.render(size.width as i32, size.height as i32);
                            }
                        });
                    }
                }
            }
            RenderingState::RenderingTeardown => {
                if let Some(c) = CAMGL.with(|c| c.borrow_mut().take()) {
                    c.free();
                }
                MPV.with(|m| {
                    if let Some(m) = m.borrow_mut().as_mut() {
                        m.free_gl();
                    }
                })
            }
            _ => {}
        })
        .map_err(|e| slint::PlatformError::Other(format!("rendering notifier: {e:?}")))?;

    let w = ui.as_weak();
    ui.on_sign_in(move || {
        let ui = w.unwrap();
        let acc = config::Account {
            server: ui.get_server().trim().to_string(),
            username: ui.get_username().trim().to_string(),
            password: ui.get_password().to_string(),
        };
        ui.set_busy(true);
        ui.set_status("".into());
        let client = Client::new(acc.clone());
        bg(&ui, move || client.login().map(|_| client), move |ui, r| {
            ui.set_busy(false);
            match r {
                Ok(client) => {
                    let mut cfg = config::Config::load();
                    cfg.account = Some(acc);
                    cfg.save();
                    enter_app(ui, client, false);
                }
                Err(e) => ui.set_status(e.into()),
            }
        });
    });

    let w = ui.as_weak();
    ui.on_select_tab(move |t| show_tab(&w.unwrap(), &t));
    let w = ui.as_weak();
    ui.on_play_restart(move || {
        NO_RESUME.with(|n| n.set(true));
        w.unwrap().invoke_play_movie();
    });
    ui.on_want_ep_image(move |i| {
        let i = i.max(0) as usize;
        EPS.with(|x| {
            let x = x.borrow();
            let Some((m, keys)) = x.as_ref() else { return };
            let Some(key) = keys.get(i).filter(|k| !k.is_empty()) else { return };
            if let Some(img) = images::get(key) {
                if let Some(mut row) = m.row_data(i) {
                    if row.image.size().width == 0 {
                        row.image = img;
                        m.set_row_data(i, row);
                    }
                }
            }
        });
    });
    let w = ui.as_weak();
    ui.on_set_sort(move |k| {
        let ui = w.unwrap();
        SORT.with(|s| *s.borrow_mut() = k.to_string());
        show_cat(&ui, ui.get_cat_index().max(0) as usize);
    });
    let w = ui.as_weak();
    ui.on_set_badge(move |k| {
        let ui = w.unwrap();
        BADGE.with(|b| {
            let mut b = b.borrow_mut();
            *b = if *b == k.as_str() { String::new() } else { k.to_string() };
        });
        show_cat(&ui, ui.get_cat_index().max(0) as usize);
    });
    let w = ui.as_weak();
    ui.on_toggle_fav_cat(move |i| {
        let ui = w.unwrap();
        let tab = ui.get_tab().to_string();
        let cur = CAT_IDS.with(|c| c.borrow().get(ui.get_cat_index().max(0) as usize).cloned()).unwrap_or_default();
        let Some(id) = CAT_IDS.with(|c| c.borrow().get(i.max(0) as usize).cloned()) else { return };
        let name = ui.get_cats().row_data(i.max(0) as usize).map(|c| c.name.to_string()).unwrap_or_default();
        LIB.with(|l| {
            let mut l = l.borrow_mut();
            l.toggle_fav_cat(&tab, &id, &name);
            l.save();
        });
        build_cats(&ui, &tab);
        // the selected category keeps its highlight after the reorder
        if let Some(p) = CAT_IDS.with(|c| c.borrow().iter().position(|x| *x == cur)) {
            ui.set_cat_index(p as i32);
        }
    });
    let w = ui.as_weak();
    ui.on_open_cast(move || open_cast(&w.unwrap()));
    let w = ui.as_weak();
    ui.on_cast_here(move || {
        let ui = w.unwrap();
        if ui.get_cast_on() {
            cast_play_details(&ui);
        } else {
            CAST_PENDING.with(|p| p.set(true));
            open_cast(&ui);
        }
    });
    let w = ui.as_weak();
    ui.on_cast_pick(move |i| {
        let ui = w.unwrap();
        if let Some(tv) = CAST_TVS.with(|t| t.borrow().get(i.max(0) as usize).cloned()) {
            cast_connect(&ui, tv);
        }
    });
    ui.on_cast_cmd(move |c, v| {
        let v = v as f64;
        cast_send(match c.as_str() {
            "seek" => cast::Cmd::Seek { t: v },
            "seekby" => cast::Cmd::Seekby { d: v },
            "stop" => cast::Cmd::Stop,
            _ => cast::Cmd::Toggle,
        });
    });
    let w = ui.as_weak();
    ui.on_cast_disconnect(move || cast_drop(&w.unwrap(), ""));
    let w = ui.as_weak();
    ui.on_play_next(move || {
        let ui = w.unwrap();
        if let Some((s, e)) = next_episode() {
            save_progress(true);
            play_episode_at(&ui, s, e);
        }
    });
    let w = ui.as_weak();
    ui.on_home_hold(move |r, i| home_hold(&w.unwrap(), r.max(0) as usize, i.max(0) as usize));
    let w = ui.as_weak();
    ui.on_home_open(move |r, i| home_open(&w.unwrap(), r.max(0) as usize, i.max(0) as usize));
    let w = ui.as_weak();
    ui.on_home_want(move |r, i| {
        let _ = &w;
        let (r, i) = (r.max(0) as usize, i.max(0) as usize);
        with_sec(r, |sec| {
            let Some(key) = sec.keys.get(i).filter(|k| !k.is_empty()) else { return };
            if let Some(img) = images::get(key) {
                if let Some(mut row) = sec.model.row_data(i) {
                    if row.image.size().width == 0 {
                        row.image = img;
                        sec.model.set_row_data(i, row);
                    }
                }
            }
        });
    });
    let w = ui.as_weak();
    ui.on_f_step(move |d| {
        let ui = w.unwrap();
        let n = FEATURED.with(|f| f.borrow().len());
        if n > 0 {
            show_featured(&ui, ((F_INDEX.with(|f| f.get()) as i32 + d).rem_euclid(n as i32)) as usize);
        }
    });
    let w = ui.as_weak();
    ui.on_f_play(move || {
        let ui = w.unwrap();
        if let Some((it, _)) = FEATURED.with(|f| f.borrow().get(F_INDEX.with(|x| x.get())).cloned()) {
            DETAIL.with(|d| *d.borrow_mut() = Some(it.clone()));
            play(&ui, &it, &it.name, "");
        }
    });
    let w = ui.as_weak();
    ui.on_f_details(move || {
        let ui = w.unwrap();
        if let Some((it, _)) = FEATURED.with(|f| f.borrow().get(F_INDEX.with(|x| x.get())).cloned()) {
            open_details(&ui, it);
        }
    });
    let w = ui.as_weak();
    ui.on_toggle_fav(move || {
        let ui = w.unwrap();
        let it = if ui.get_screen() == "player" { CUR_ITEM.with(|c| c.borrow().clone()) } else { DETAIL.with(|d| d.borrow().clone()) };
        let Some(it) = it else { return };
        let on = LIB.with(|l| {
            let mut l = l.borrow_mut();
            let on = l.toggle_fav(library::Entry::from_item(&it));
            l.save();
            on
        });
        if ui.get_screen() == "player" { ui.set_p_fav(on) } else { ui.set_d_fav(on) }
        ui.set_status(if on { format!("Added \"{}\" to My list", it.name) } else { format!("Removed \"{}\" from My list", it.name) }.into());
    });
    let w = ui.as_weak();
    ui.on_play_continue(move || {
        let ui = w.unwrap();
        if let Some((s, e)) = CONT_TARGET.with(|c| c.get()) {
            play_episode_at(&ui, s, e);
        }
    });
    let w = ui.as_weak();
    ui.on_select_cat(move |i| show_cat(&w.unwrap(), i.max(0) as usize));
    let w = ui.as_weak();
    ui.on_cat_filter(move |q| {
        let ui = w.unwrap();
        CAT_Q.with(|x| *x.borrow_mut() = q.to_string());
        let q = q.to_lowercase();
        let all = ui.get_cats();
        let rows: Vec<Cat> = (0..all.row_count())
            .filter_map(|i| all.row_data(i))
            .filter(|c| q.is_empty() || c.name.to_lowercase().contains(q.trim()))
            .collect();
        ui.set_cat_view(ModelRc::from(Rc::new(VecModel::from(rows))));
    });
    let w = ui.as_weak();
    ui.on_search(move |q| search(&w.unwrap(), &q));

    ui.on_want_image(move |i| {
        let Some(key) = VIEW.with(|v| v.borrow().get(i.max(0) as usize).map(|it| it.image.clone())) else { return };
        if key.is_empty() {
            return;
        }
        if let Some(img) = images::get(&key) {
            CARDS.with(|c| {
                if let Some(m) = c.borrow().as_ref() {
                    if let Some(mut row) = m.row_data(i as usize) {
                        if row.image.size().width == 0 {
                            row.image = img;
                            m.set_row_data(i as usize, row);
                        }
                    }
                }
            });
        }
    });

    let w = ui.as_weak();
    ui.on_open_card(move |i| {
        let ui = w.unwrap();
        let Some(it) = VIEW.with(|v| v.borrow().get(i.max(0) as usize).cloned()) else { return };
        match it.kind {
            Kind::Live => play(&ui, &it, &it.name, ""),
            _ => open_details(&ui, it),
        }
    });

    let w = ui.as_weak();
    ui.on_play_movie(move || {
        let ui = w.unwrap();
        if let Some(it) = DETAIL.with(|d| d.borrow().clone()) {
            let sub = ui.get_d_meta().to_string();
            play(&ui, &it, &it.name, &sub);
        }
    });

    let w = ui.as_weak();
    ui.on_select_season(move |i| select_season(&w.unwrap(), i.max(0) as usize));

    let w = ui.as_weak();
    ui.on_play_episode(move |i| {
        let ui = w.unwrap();
        play_episode_at(&ui, ui.get_season_index().max(0) as usize, i.max(0) as usize);
    });

    let w = ui.as_weak();
    ui.on_open_tracks(move || open_tracks(&w.unwrap()));
    let w = ui.as_weak();
    ui.on_pick_sub(move |i| {
        let ui = w.unwrap();
        if let Some(id) = SUB_IDS.with(|x| x.borrow().get(i.max(0) as usize).copied()) {
            if ui.get_screen() == "cast" {
                cast_send(cast::Cmd::Subs { index: id.unwrap_or(-1) });
                return;
            }
            mpv_set("sid", &id.map(|n| n.to_string()).unwrap_or_else(|| "no".into()));
            refresh_tracks(&ui);
        }
    });
    let w = ui.as_weak();
    ui.on_pick_audio(move |i| {
        let ui = w.unwrap();
        if let Some(id) = AUD_IDS.with(|x| x.borrow().get(i.max(0) as usize).copied()) {
            if ui.get_screen() == "cast" {
                cast_send(cast::Cmd::Audio { index: id });
                return;
            }
            mpv_set("aid", &id.to_string());
            refresh_tracks(&ui);
        }
    });
    let w = ui.as_weak();
    ui.on_sub_delay(move |d| {
        if w.unwrap().get_screen() == "cast" {
            cast_send(cast::Cmd::Subdelay { d: d as f64 });
            return;
        }
        mpv_cmd(&["add", "sub-delay", &format!("{d}")]);
        refresh_tracks(&w.unwrap());
    });
    let w = ui.as_weak();
    ui.on_online_open(move || online_open(&w.unwrap()));
    let w = ui.as_weak();
    ui.on_sub_search(move || sub_search(&w.unwrap(), true));
    let w = ui.as_weak();
    ui.on_sub_lang_toggle(move |i| sub_lang_toggle(&w.unwrap(), i.max(0) as usize));
    let w = ui.as_weak();
    ui.on_sub_set_filter(move |f| {
        SUB_FILTER.with(|x| *x.borrow_mut() = if f == "All" { String::new() } else { f.to_string() });
        render_results(&w.unwrap());
    });
    let w = ui.as_weak();
    ui.on_sub_set_sort(move |f| {
        SUB_SORT.with(|x| *x.borrow_mut() = f.to_string());
        render_results(&w.unwrap());
    });
    let w = ui.as_weak();
    ui.on_sub_pick(move |i| sub_pick(&w.unwrap(), i.max(0) as usize));
    let w = ui.as_weak();
    ui.on_settings_section(move |_| load_settings(&w.unwrap()));
    let w = ui.as_weak();
    ui.on_set_pref(move |k, v| set_pref(&w.unwrap(), &k, &v));
    let w = ui.as_weak();
    ui.on_settings_lang(move |i| {
        let ui = w.unwrap();
        let Some(l) = config::LANGUAGES.get(i.max(0) as usize) else { return };
        let mut c = config::Config::load();
        if let Some(p) = c.sub_langs.iter().position(|x| x == l.code) {
            if c.sub_langs.len() > 1 {
                c.sub_langs.remove(p);
            }
        } else {
            c.sub_langs.push(l.code.to_string());
        }
        c.save();
        refresh_langs(&ui);
    });
    let w = ui.as_weak();
    ui.on_save_keys(move || {
        let ui = w.unwrap();
        let mut c = config::Config::load();
        c.opensubtitles_key = ui.get_s_os_key().trim().to_string();
        c.subdl_key = ui.get_s_subdl_key().trim().to_string();
        c.save();
        ui.set_status("Keys saved".into());
    });
    let w = ui.as_weak();
    ui.on_show_share(move || {
        let ui = w.unwrap();
        if ui.get_share_visible() {
            return ui.set_share_visible(false);
        }
        let c = config::Config::load();
        let a = c.account.clone().unwrap_or_default();
        let p = share::Payload {
            v: 1,
            server: a.server,
            user: a.username,
            pass: a.password,
            os_key: c.opensubtitles_key.clone(),
            subdl_key: c.subdl_key.clone(),
            langs: c.sub_langs.clone(),
            fav_cats: Default::default(),
            favs: Vec::new(),
        };
        if let Some(img) = share::qr_image(&share::link(&p), 6) {
            ui.set_share_qr(img);
            ui.set_share_visible(true);
        }
    });
    let w = ui.as_weak();
    ui.on_clear_cache(move || {
        let _ = std::fs::remove_dir_all(img_dir());
        load_settings(&w.unwrap());
    });
    let w = ui.as_weak();
    ui.on_set_style(move |k, v| set_style(&w.unwrap(), &k, v));
    ui.on_video_right(|r| {
        MPV.with(|m| {
            if let Some(m) = m.borrow().as_ref() {
                m.set_property("video-margin-ratio-right", &format!("{:.3}", r.clamp(0.0, 0.9)));
            }
        })
    });
    ui.on_toggle_pause(|| mpv_cmd(&["cycle", "pause"]));
    ui.on_seek_to(|v| mpv_cmd(&["seek", &format!("{v:.1}"), "absolute"]));
    ui.on_seek_by(|d| mpv_cmd(&["seek", &format!("{d:.1}"), "relative"]));

    let w = ui.as_weak();
    ui.on_stop(move || {
        let ui = w.unwrap();
        save_progress(true);
        PLAYING.with(|p| p.borrow_mut().take());
        mpv_cmd(&["stop"]);
        keep_awake(false);
        fullscreen(false);
        let back = PLAYER_BACK.with(|b| b.borrow().clone());
        ui.set_screen(back.into());
        if ui.get_tab() == "home" {
            build_home(&ui);
        }
        refresh_details(&ui);
    });

    let w = ui.as_weak();
    ui.on_reload(move || {
        let ui = w.unwrap();
        if let Some(c) = CLIENT.with(|c| c.borrow().clone()) {
            ui.set_tab("live".into());
            enter_app(&ui, c, true);
        }
    });

    let w = ui.as_weak();
    ui.on_sign_out(move || {
        let ui = w.unwrap();
        let mut cfg = config::Config::load();
        cfg.account = None;
        cfg.save();
        CLIENT.with(|c| c.borrow_mut().take());
        CATALOG.with(|c| *c.borrow_mut() = home::Catalog::default());
        set_cards(&ui, Vec::new(), |_| String::new());
        ui.set_password("".into());
        ui.set_share_visible(false);
        ui.set_tab("live".into());
        set_landscape(false);
        ui.set_screen("login".into());
    });

    let w = ui.as_weak();
    ui.on_scan_qr(move || {
        let ui = w.unwrap();
        ui.set_status("".into());
        if has_camera_permission() {
            return start_scan(&ui);
        }
        // ask, then wait for the answer (NativeActivity gets no permission callback)
        request_camera_permission();
        let timer = Rc::new(slint::Timer::default());
        let (t, w, tries) = (timer.clone(), ui.as_weak(), std::cell::Cell::new(0));
        timer.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(400), move || {
            tries.set(tries.get() + 1);
            let Some(ui) = w.upgrade() else { return };
            if has_camera_permission() {
                t.stop();
                start_scan(&ui);
            } else if tries.get() > 75 {
                t.stop();
                ui.set_status("Camera permission is needed to scan the QR code".into());
            }
        });
        std::mem::forget(timer); // lives until it stops itself
    });

    let w = ui.as_weak();
    ui.on_scan_cancel(move || {
        stop_scan();
        let back = SCAN_BACK.with(|b| b.borrow_mut().take()).unwrap_or_else(|| "login".into());
        let ui = w.unwrap();
        ui.set_scan_tv(false);
        ui.set_screen(back.into());
    });
    let w = ui.as_weak();
    ui.on_cast_scan(move || {
        let ui = w.unwrap();
        SCAN_BACK.with(|b| *b.borrow_mut() = Some(ui.get_screen().to_string()));
        ui.set_scan_tv(true);
        ui.set_cast_sheet(false);
        ui.invoke_scan_qr();
    });

    // opened from a lumen://login link: sign in with the shared account
    if intent_link().is_some_and(|l| sign_in_link(&ui, &l)) {
        log("qr: signed in from a shared link");
    } else if cfg.account.is_some() {
        ui.invoke_sign_in();
    }
    ui.run()
}


// ---------------------------------------------------------------- home, history, favourites

enum HomeAct {
    Play(Item),
    Details(Item),
    Continue(library::Entry),
    Cat(&'static str, String),
}

struct HomeSec {
    acts: Vec<HomeAct>,
    keys: Vec<String>,
    model: Rc<VecModel<Card>>,
}

fn fmt_time(t: f64) -> String {
    let t = t.max(0.0) as i64;
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

/// Record the current position in the history (and write library.json when `to_disk`).
fn save_progress(to_disk: bool) {
    let pos = MPV.with(|m| m.borrow().as_ref().and_then(|m| Some((m.get_f64("time-pos")?, m.get_f64("duration").unwrap_or(0.0)))));
    let Some(mut e) = PLAYING.with(|p| p.borrow().clone()) else { return };
    LIB.with(|l| {
        let mut l = l.borrow_mut();
        if e.kind != "live" {
            if let Some((p, d)) = pos {
                e.position = p;
                e.duration = d;
                l.record(e);
            }
        }
        if to_disk {
            l.save();
        }
    });
}

/// Catalogue entry for a saved one (fuller: year, rating, category...), else the saved data.
fn catalog_item(kind: &str, id: &str) -> Option<Item> {
    CATALOG.with(|c| {
        let c = c.borrow();
        let list = match kind {
            "movie" => &c.movies,
            "series" => &c.series,
            "live" => &c.live,
            _ => return None,
        };
        list.iter().find(|i| i.id == id).cloned()
    })
}

/// Favourites that came from the PC (only "kind:id"): names and pictures from the catalogue.
fn fill_favs() {
    LIB.with(|l| {
        let mut l = l.borrow_mut();
        let mut changed = false;
        for f in l.favourites.iter_mut().filter(|f| f.name.is_empty()) {
            if let Some(it) = catalog_item(&f.kind, &f.id) {
                let mut e = library::Entry::from_item(&it);
                e.updated = f.updated;
                *f = e;
                changed = true;
            }
        }
        if changed {
            l.save();
        }
    });
}

fn entry_card(e: &library::Entry, continue_row: bool) -> (Card, String) {
    let is_ep = e.kind == "episode";
    let key = if is_ep && (!continue_row || e.image.is_empty()) && !e.series_image.is_empty() { e.series_image.clone() } else { e.image.clone() };
    let left = (e.duration - e.position).max(0.0);
    let sub = if !continue_row {
        String::new()
    } else if is_ep && e.finished() {
        format!("Up next after S{:02}E{:02}", e.season, e.episode)
    } else if is_ep {
        format!("S{:02}E{:02}  ·  {} min left", e.season, e.episode, (left / 60.0).ceil() as i64)
    } else {
        format!("{} min left", (left / 60.0).ceil() as i64)
    };
    let title = if is_ep { xtream::display_name(&e.series_name) } else if e.kind == "live" { e.name.clone() } else { xtream::display_name(&e.name) };
    let progress = if continue_row && e.duration > 0.0 && !(is_ep && e.finished()) { (e.position / e.duration) as f32 } else { 0.0 };
    (Card { title: title.into(), sub: sub.into(), image: image_now(&key), progress, rating: Default::default() }, key)
}

fn item_card(it: &Item) -> (Card, String) {
    let rating = if it.rating > 0.0 && it.kind == Kind::Movie { format!("★ {:.1}", it.rating) } else { String::new() };
    (Card { title: xtream::display_name(&it.name).into(), sub: it.year.clone().into(), image: image_now(&it.image), progress: 0.0, rating: rating.into() }, it.image.clone())
}

/// Home: continue watching, my list, favourite channels, top / recent movies and series, categories.
fn build_home(ui: &AppWindow) {
    let mut secs: Vec<Sec> = Vec::new();
    let (cont, favs) = LIB.with(|l| {
        let l = l.borrow();
        (l.continue_watching(), l.favourites.iter().filter(|f| !f.name.is_empty()).cloned().collect::<Vec<_>>())
    });
    if !cont.is_empty() {
        secs.push(("Continue watching".into(), "landscape", cont.into_iter().map(|e| {
            let (c, k) = entry_card(&e, true);
            (c, k, HomeAct::Continue(e))
        }).collect()));
    }
    let (chans, saved): (Vec<_>, Vec<_>) = favs.into_iter().partition(|f| f.kind == "live");
    let n_saved = saved.len() + chans.len();
    CATALOG.with(|c| {
        let c = c.borrow();
        let posters = |items: Vec<Item>| -> Vec<(Card, String, HomeAct)> {
            items.into_iter().map(|it| {
                let (c, k) = item_card(&it);
                (c, k, HomeAct::Details(it))
            }).collect()
        };
        let tiles = |items: &[Item], cats: &[xtream::Category], tab: &'static str| -> Vec<(Card, String, HomeAct)> {
            home::biggest_categories(items, cats, 14).into_iter().map(|(cat, n)| {
                (Card { title: cat.name.clone().into(), sub: format!("{} titles", fmt_count(n)).into(), image: Default::default(), progress: 0.0, rating: Default::default() }, String::new(), HomeAct::Cat(tab, cat.id))
            }).collect()
        };
        let mut push = |t: &str, kind: &'static str, v: Vec<(Card, String, HomeAct)>| {
            if !v.is_empty() {
                secs.push((t.into(), kind, v));
            }
        };
        push("Top 10 movies", "top", posters(home::top(&c.movies, 10)));
        push("Recently added movies", "poster", posters(home::recent(&c.movies, 24)));
        push("Browse movies by category", "tile", tiles(&c.movies, &c.movie_cats, "movies"));
        push("Top 10 series", "top", posters(home::top(&c.series, 10)));
        push("Recently updated series", "poster", posters(home::recent(&c.series, 24)));
        push("Browse series by category", "tile", tiles(&c.series, &c.series_cats, "series"));
        ui.set_live_count(format!("{} channels", fmt_count(c.live.len())).into());
        ui.set_movie_count(format!("{} titles", fmt_count(c.movies.len())).into());
        ui.set_series_count(format!("{} series", fmt_count(c.series.len())).into());
    });
    ui.set_mylist_count(format!("{n_saved} saved").into());
    if !chans.is_empty() {
        secs.push(("My channels".into(), "live", chans.into_iter().map(|e| {
            let (c, k) = entry_card(&e, false);
            let it = catalog_item("live", &e.id).unwrap_or_else(|| e.to_item());
            (c, k, HomeAct::Play(it))
        }).collect()));
    }
    if !saved.is_empty() {
        secs.push(("My list".into(), "poster", saved.into_iter().map(|e| {
            let it = catalog_item(&e.kind, &e.id).unwrap_or_else(|| e.to_item());
            let (c, k) = item_card(&it);
            (c, k, HomeAct::Details(it))
        }).collect()));
    }
    let (rows, store) = make_rows(secs);
    HOME.with(|h| *h.borrow_mut() = store);
    ui.set_home_rows(ModelRc::from(Rc::new(VecModel::from(rows))));
}

type Sec = (String, &'static str, Vec<(Card, String, HomeAct)>);

fn make_rows(secs: Vec<Sec>) -> (Vec<HomeRow>, Vec<HomeSec>) {
    let mut rows = Vec::new();
    let mut store = Vec::new();
    for (title, kind, list) in secs {
        let mut cards = Vec::new();
        let mut keys = Vec::new();
        let mut acts = Vec::new();
        for (c, k, a) in list {
            cards.push(c);
            keys.push(k);
            acts.push(a);
        }
        let model = Rc::new(VecModel::from(cards));
        rows.push(HomeRow { title: title.into(), kind: kind.into(), cards: ModelRc::from(model.clone()) });
        store.push(HomeSec { acts, keys, model });
    }
    (rows, store)
}

/// Home rows (r < 1000) or search rows (r - 1000).
fn with_sec<R>(r: usize, f: impl FnOnce(&HomeSec) -> R) -> Option<R> {
    if r >= 1000 { SEARCH.with(|h| h.borrow().get(r - 1000).map(f)) } else { HOME.with(|h| h.borrow().get(r).map(f)) }
}

/// Long press on a home card: drop it from Continue watching, or take it off My list.
fn home_hold(ui: &AppWindow, r: usize, i: usize) {
    if r >= 1000 {
        return;
    }
    let act = with_sec(r, |sec| sec.acts.get(i).map(|a| match a {
        HomeAct::Continue(e) => (true, e.clone()),
        HomeAct::Play(it) | HomeAct::Details(it) => (false, library::Entry::from_item(it)),
        HomeAct::Cat(..) => (false, library::Entry::default()),
    })).flatten();
    let Some((cont, e)) = act else { return };
    let msg = LIB.with(|l| {
        let mut l = l.borrow_mut();
        let msg = if cont {
            l.remove_history(&e.key());
            Some(format!("Removed from Continue watching: {}", xtream::display_name(if e.series_name.is_empty() { &e.name } else { &e.series_name })))
        } else if !e.id.is_empty() && l.is_fav(&e.kind, &e.id) {
            l.toggle_fav(e.clone());
            Some(format!("Removed from My list: {}", xtream::display_name(&e.name)))
        } else {
            None
        };
        if msg.is_some() {
            l.save();
        }
        msg
    });
    if let Some(m) = msg {
        log(&m);
        build_home(ui);
    }
}

fn home_open(ui: &AppWindow, r: usize, i: usize) {
    enum Go {
        Play(Item),
        Details(Item),
        Cont(library::Entry),
        Cat(&'static str, String),
    }
    let go = with_sec(r, |sec| {
        Some(match sec.acts.get(i)? {
            HomeAct::Play(it) => Go::Play(it.clone()),
            HomeAct::Details(it) => Go::Details(it.clone()),
            HomeAct::Continue(e) => Go::Cont(e.clone()),
            HomeAct::Cat(t, id) => Go::Cat(t, id.clone()),
        })
    }).flatten();
    match go {
        Some(Go::Play(it)) => play(ui, &it, &it.name, ""),
        Some(Go::Details(it)) => {
            if it.kind == Kind::Live { play(ui, &it, &it.name, "") } else { open_details(ui, it) }
        }
        Some(Go::Cont(e)) if e.kind == "episode" => {
            let it = catalog_item("series", &e.series_id).unwrap_or_else(|| Item {
                id: e.series_id.clone(),
                name: e.series_name.clone(),
                image: e.series_image.clone(),
                kind: Kind::Series,
                ..Default::default()
            });
            CONT_AUTO.with(|a| *a.borrow_mut() = Some(it.id.clone()));
            open_details(ui, it);
        }
        Some(Go::Cont(e)) => {
            let it = catalog_item("movie", &e.id).unwrap_or_else(|| e.to_item());
            DETAIL.with(|d| *d.borrow_mut() = Some(it.clone()));
            play(ui, &it, &xtream::display_name(&it.name), "");
        }
        Some(Go::Cat(tab, id)) => {
            show_tab(ui, tab);
            if let Some(idx) = CAT_IDS.with(|c| c.borrow().iter().position(|x| *x == id)) {
                show_cat(ui, idx);
            }
        }
        None => {}
    }
}

/// Where "Continue" goes in a series: the episode last watched (resume), or the one after it.
fn continue_target(series_id: &str) -> Option<(usize, usize, String)> {
    let Some(e) = LIB.with(|l| l.borrow().history.iter().find(|h| h.kind == "episode" && h.series_id == series_id).cloned()) else {
        // never watched: start at the first episode
        return SEASONS.with(|x| x.borrow().first().and_then(|(_, l)| l.first()).map(|ep| (0, 0, format!("Play S{} E{}", ep.season, ep.episode))));
    };
    SEASONS.with(|x| {
        let x = x.borrow();
        let all: Vec<(usize, usize)> = x.iter().enumerate().flat_map(|(s, (_, l))| (0..l.len()).map(move |i| (s, i))).collect();
        let pos = all.iter().position(|&(s, i)| x[s].1[i].id == e.id)
            .or_else(|| all.iter().position(|&(s, i)| x[s].1[i].season == e.season && x[s].1[i].episode == e.episode))?;
        if e.finished() {
            let &(s, i) = all.get(pos + 1)?;
            let ep = &x[s].1[i];
            Some((s, i, format!("Up next S{} E{}", ep.season, ep.episode)))
        } else {
            let (s, i) = all[pos];
            Some((s, i, format!("Continue S{} E{}", e.season, e.episode)))
        }
    })
}

/// Back on the details page after playing: resume label / continue button follow the history.
fn refresh_details(ui: &AppWindow) {
    if ui.get_screen() != "details" {
        return;
    }
    let Some(it) = DETAIL.with(|d| d.borrow().clone()) else { return };
    if it.kind == Kind::Series {
        match continue_target(&it.id) {
            Some((s, e, label)) => {
                CONT_TARGET.with(|c| c.set(Some((s, e))));
                ui.set_d_continue(label.into());
            }
            None => ui.set_d_continue("".into()),
        }
        select_season(ui, ui.get_season_index().max(0) as usize);
    } else {
        let resume = LIB.with(|l| l.borrow().resume_position("movie", &it.id, ""));
        ui.set_d_play_label(resume.map(|p| format!("Resume from {}", fmt_time(p))).unwrap_or_else(|| "Play".into()).into());
        ui.set_d_can_restart(resume.is_some());
    }
}

fn featured_key(i: usize) -> Option<String> {
    FEATURED.with(|f| {
        f.borrow().get(i).map(|(it, v)| if v.backdrop.is_empty() { it.image.clone() } else { format!("{}{}", images::BIG, v.backdrop) })
    })
}

fn show_featured(ui: &AppWindow, i: usize) {
    let Some((it, v)) = FEATURED.with(|f| f.borrow().get(i).cloned()) else { return };
    F_INDEX.with(|f| f.set(i));
    ui.set_f_index(i as i32);
    ui.set_f_title(xtream::display_name(&it.name).into());
    let year = if v.year.is_empty() { it.year.clone() } else { v.year.clone() };
    ui.set_f_meta(meta_line(&year, &v.genre, 0.0, &v.duration).into());
    let r = if v.rating > 0.0 { v.rating } else { it.rating };
    ui.set_f_rating(if r > 0.0 { format!("★ {r:.1}") } else { String::new() }.into());
    ui.set_f_kind("MOVIE".into());
    ui.set_f_plot(if v.plot.is_empty() { it.plot.clone() } else { v.plot.clone() }.into());
    ui.set_f_image(featured_key(i).map(|k| image_now(&k)).unwrap_or_default());
}

/// Featured banner: a few recent, well rated movies with their artwork (loaded in the background).
fn load_featured(ui: &AppWindow, cat: home::Catalog) {
    let Some(client) = CLIENT.with(|c| c.borrow().clone()) else { return };
    bg(ui, move || home::featured(&client, &cat, 6), |ui, list| {
        let n = list.len();
        FEATURED.with(|f| *f.borrow_mut() = list);
        ui.set_f_count(n as i32);
        show_featured(ui, 0);
    });
}

fn fmt_count(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (s.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

// ---------------------------------------------------------------- TV guide

/// Load the XMLTV guide in the background (disk cache first, as the PC app does).
fn load_guide(ui: &AppWindow) {
    if GUIDE.with(|g| g.borrow().is_some()) || GUIDE_LOADING.with(|l| l.replace(true)) {
        return;
    }
    let Some(client) = CLIENT.with(|c| c.borrow().clone()) else { return };
    let key = account_key(&client.acc);
    bg(ui, move || {
        if let Some(g) = home::load_guide(&key) {
            return Ok(g);
        }
        let r = client.xmltv();
        if let Ok(g) = &r {
            home::save_guide(&key, g);
        }
        r
    }, |ui, r| {
        GUIDE_LOADING.with(|l| l.set(false));
        let g = r.unwrap_or_else(|e| {
            log(&format!("xmltv: {e}"));
            xtream::XmlTv::default()
        });
        GUIDE.with(|x| *x.borrow_mut() = Some(Rc::new(g)));
        if ui.get_screen() == "main" && ui.get_tab() == "live" {
            show_cat(ui, ui.get_cat_index().max(0) as usize);
        }
        if ui.get_screen() == "player" && ui.get_p_live() {
            if let Some(it) = CUR_ITEM.with(|c| c.borrow().clone()) {
                render_player_epg(ui, &it);
            }
        }
    });
}

fn guide_for(it: &Item) -> Vec<xtream::EpgItem> {
    let from_xml = GUIDE.with(|g| g.borrow().as_ref().and_then(|g| g.lookup(&it.epg_id, &it.name).cloned()));
    match from_xml {
        Some(v) if !v.is_empty() => v,
        _ => LIVE_EPG.with(|l| {
            let l = l.borrow();
            if l.0 == it.id { l.1.clone() } else { Vec::new() }
        }),
    }
}

/// What's on now on a channel, and how far into it we are.
fn epg_now(it: &Item) -> Option<(String, f32)> {
    let now = chrono::Utc::now().timestamp();
    let list = GUIDE.with(|g| g.borrow().as_ref().and_then(|g| g.lookup(&it.epg_id, &it.name).cloned()))?;
    let e = list.iter().find(|e| e.start <= now && now < e.end)?;
    Some((e.title.clone(), (now - e.start) as f32 / (e.end - e.start).max(1) as f32))
}

/// The guide panel in the player (and "Now: …" under the channel name).
fn render_player_epg(ui: &AppWindow, it: &Item) {
    use chrono::{Local, TimeZone};
    let now = chrono::Utc::now().timestamp();
    let hm = |t: i64| Local.timestamp_opt(t, 0).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default();
    let list = guide_for(it);
    let rows: Vec<EpgRow> = list
        .iter()
        .filter(|e| e.end > now)
        .take(12)
        .map(|e| {
            let live = e.start <= now && now < e.end;
            EpgRow {
                time: format!("{} – {}", hm(e.start), hm(e.end)).into(),
                title: e.title.clone().into(),
                desc: e.desc.clone().into(),
                now: live,
                progress: if live { (now - e.start) as f32 / (e.end - e.start).max(1) as f32 } else { 0.0 },
            }
        })
        .collect();
    if let Some(cur) = rows.iter().find(|r| r.now) {
        ui.set_playing_sub(format!("Now: {}", cur.title).into());
    }
    let empty = rows.is_empty();
    ui.set_p_epg(ModelRc::from(Rc::new(VecModel::from(rows))));
    ui.set_p_epg_status(if GUIDE_LOADING.with(|l| l.get()) { "Loading the TV guide…".into() } else { "No guide for this channel.".into() });
    // not in the XMLTV guide: ask the server for this channel's short guide
    let fetched = LIVE_EPG.with(|l| l.borrow().0 == it.id);
    if empty && !fetched {
        let Some(client) = CLIENT.with(|c| c.borrow().clone()) else { return };
        let (id, item) = (it.id.clone(), it.clone());
        LIVE_EPG.with(|l| *l.borrow_mut() = (id.clone(), Vec::new()));
        bg(ui, move || client.short_epg(&id, 12), move |ui, list| {
            if CUR_ITEM.with(|c| c.borrow().as_ref().map(|c| c.id != item.id).unwrap_or(true)) {
                return;
            }
            LIVE_EPG.with(|l| *l.borrow_mut() = (item.id.clone(), list));
            render_player_epg(ui, &item);
        });
    }
}

// ---------------------------------------------------------------- casting to a Samsung TV

fn cast_send(c: cast::Cmd) {
    CAST.with(|l| {
        if let Some(l) = l.borrow().as_ref() {
            l.send(c);
        }
    });
}

/// The TV from the code on the TV app's sign-in screen: `lumen://tv?ip=…&name=…`.
fn tv_from_link(link: &str) -> Option<cast::Tv> {
    let q = link.strip_prefix("lumen://tv?")?;
    let (mut ip, mut name) = (String::new(), String::from("Samsung TV"));
    for kv in q.split('&') {
        let (k, v) = kv.split_once('=')?;
        let v = pct_decode(v);
        match k {
            "ip" => ip = v,
            "name" if !v.is_empty() => name = v,
            _ => {}
        }
    }
    (!ip.is_empty()).then_some(cast::Tv { name, ip })
}

fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() {
            if let Ok(x) = u8::from_str_radix(&s[i + 1..i + 3], 16) {
                out.push(x);
                i += 3;
                continue;
            }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// "Play on TV" on the details page: what its Play / Continue button would play, on the TV.
fn cast_play_details(ui: &AppWindow) {
    if ui.get_d_series() { ui.invoke_play_continue() } else { ui.invoke_play_movie() }
}

/// The cast sheet: look for TVs (unless already linked).
fn open_cast(ui: &AppWindow) {
    ui.set_cast_sheet(true);
    ui.set_cast_msg("".into());
    if ui.get_cast_on() || ui.get_cast_searching() {
        return;
    }
    ui.set_cast_searching(true);
    bg(ui, || cast::discover(std::time::Duration::from_secs(3)), |ui, tvs| {
        ui.set_cast_searching(false);
        let names: Vec<SharedString> = tvs.iter().map(|t| SharedString::from(t.name.as_str())).collect();
        CAST_TVS.with(|t| *t.borrow_mut() = tvs);
        ui.set_cast_tvs(ModelRc::from(Rc::new(VecModel::from(names))));
    });
}

fn cast_connect(ui: &AppWindow, tv: cast::Tv) {
    cast_drop(ui, "");
    log(&format!("cast: connecting to {}", tv.name));
    ui.set_cast_tv(tv.name.clone().into());
    ui.set_cast_busy("Opening Lumen on the TV…".into());
    let link = cast::Link::open(tv, "Lumen on Android");
    CAST.with(|c| *c.borrow_mut() = Some(link));
    let t = slint::Timer::default();
    let w = ui.as_weak();
    t.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(250), move || {
        let Some(ui) = w.upgrade() else { return };
        cast_poll(&ui);
    });
    CAST_TIMER.with(|c| *c.borrow_mut() = Some(t));
}

/// Unlink (the link thread ends when its sender goes); `why` is shown when it was not asked for.
fn cast_drop(ui: &AppWindow, why: &str) {
    cast_save(true);
    CAST.with(|c| c.borrow_mut().take());
    CAST_TIMER.with(|c| c.borrow_mut().take());
    CAST_ENTRY.with(|c| c.borrow_mut().take());
    ui.set_cast_on(false);
    ui.set_cast_busy("".into());
    ui.set_cast_msg(why.into());
    ui.set_c_title("".into());
    ui.set_c_state("".into());
}

/// What the TV has played goes into the history like local playback.
fn cast_save(to_disk: bool) {
    let Some(e) = CAST_ENTRY.with(|c| c.borrow().clone()) else { return };
    if e.position < 5.0 || e.kind == "live" {
        return;
    }
    LIB.with(|l| {
        let mut l = l.borrow_mut();
        l.record(e);
        if to_disk {
            l.save();
        }
    });
}

/// The TV's online results and status in the subtitle sheet (filters and sort stay on the phone).
fn cast_online(ui: &AppWindow) {
    let s = CAST_STATE.with(|c| c.borrow().clone());
    let results: Vec<subs::SubResult> = s
        .online
        .iter()
        .enumerate()
        .map(|(i, o)| subs::SubResult {
            provider: if o.provider == "SubDL" { "SubDL" } else { "OpenSubtitles" },
            lang: o.lang.clone(),
            release: o.release.clone(),
            downloads: o.downloads,
            hearing_impaired: o.hi,
            handle: i.to_string(),
        })
        .collect();
    ONLINE.with(|o| *o.borrow_mut() = Some(results));
    ui.set_sub_busy(s.sub_busy);
    ui.set_sub_status(s.sub_status.into());
    render_results(ui);
}

fn cast_poll(ui: &AppWindow) {
    let evs: Vec<cast::Event> = CAST.with(|c| c.borrow().as_ref().map(|l| l.events.try_iter().collect()).unwrap_or_default());
    for ev in evs {
        match ev {
            cast::Event::Connecting(m) => ui.set_cast_busy(m.into()),
            cast::Event::Connected => {
                log("cast: connected");
                ui.set_cast_on(true);
                ui.set_cast_busy("".into());
                ui.set_cast_sheet(false);
                // the TV signs in with this phone's account (first start, or a different account)
                let cfg = config::Config::load();
                if let Some(a) = cfg.account.clone() {
                    cast_send(cast::Cmd::login(&cfg, a));
                }
                if CAST_PENDING.with(|p| p.replace(false)) && ui.get_screen() == "details" {
                    cast_play_details(ui);
                    continue;
                }
                // something playing here moves to the TV, from where it is
                if ui.get_screen() == "player" {
                    let pos = MPV.with(|m| m.borrow().as_ref().and_then(|m| m.get_f64("time-pos"))).unwrap_or(0.0);
                    let item = CUR_ITEM.with(|c| c.borrow().clone());
                    let (title, sub) = (ui.get_playing().to_string(), ui.get_playing_sub().to_string());
                    ui.invoke_stop();
                    if let Some(item) = item {
                        if item.kind != Kind::Live && pos > 5.0 {
                            let mut e = library::Entry::from_item(&item);
                            e.position = pos;
                            LIB.with(|l| l.borrow_mut().record(e));
                        }
                        let back = PLAYER_BACK.with(|b| b.borrow().clone());
                        play(ui, &item, &title, &sub);
                        ui.set_cast_return(if back.is_empty() || back == "player" { "main".into() } else { back.into() });
                    }
                }
            }
            cast::Event::State(s) => {
                let (tracks_changed, online_changed) = CAST_STATE.with(|c| {
                    let c = c.borrow();
                    (
                        c.sub_sel != s.sub_sel || c.delay != s.delay || c.subs.len() != s.subs.len() || c.audio.len() != s.audio.len(),
                        c.online != s.online || c.sub_status != s.sub_status || c.sub_busy != s.sub_busy,
                    )
                });
                CAST_STATE.with(|c| *c.borrow_mut() = s.clone());
                if ui.get_tracks_open() && ui.get_screen() == "cast" {
                    if tracks_changed {
                        refresh_tracks(ui);
                    }
                    if online_changed {
                        cast_online(ui);
                    }
                }
                ui.set_c_state(s.state.clone().into());
                if !s.title.is_empty() {
                    ui.set_c_title(s.title.clone().into());
                    ui.set_c_sub(s.sub.clone().into());
                    ui.set_c_live(s.live);
                }
                ui.set_c_pos(s.pos as f32);
                ui.set_c_dur(s.dur as f32);
                ui.set_cast_msg(if s.state == "error" { "The TV couldn't play this.".into() } else { SharedString::new() });
                CAST_ENTRY.with(|c| {
                    if let Some(e) = c.borrow_mut().as_mut() {
                        if s.pos > 0.0 {
                            e.position = s.pos;
                        }
                        if s.dur > 0.0 {
                            e.duration = s.dur;
                        }
                    }
                });
                let now = chrono::Utc::now().timestamp();
                if s.state == "idle" || s.state == "ended" {
                    cast_save(true);
                    CAST_ENTRY.with(|c| c.borrow_mut().take());
                    ui.set_c_title("".into());
                    build_home(ui);
                } else if now - CAST_SAVED.with(|c| c.get()) > 30 {
                    CAST_SAVED.with(|c| c.set(now));
                    cast_save(true);
                }
            }
            cast::Event::Lost(m) => {
                log(&format!("cast: {m}"));
                let sheet = ui.get_cast_sheet();
                cast_drop(ui, &m);
                if !sheet && ui.get_screen() == "cast" {
                    ui.set_cast_sheet(true);
                }
            }
        }
    }
}
