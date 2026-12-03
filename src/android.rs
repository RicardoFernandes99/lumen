//! Lumen for Android — proof of concept: sign in, list live channels, play one with libmpv.
//! Reuses the desktop modules as they are (provider client, config, mpv bindings); only this
//! entry point and `ui/android.slint` are Android-specific. Built as the APK's native library
//! with `.\build.ps1 -Android` (cargo-apk); on other platforms this file compiles to nothing.
#![cfg(target_os = "android")]

#[path = "config.rs"]
#[allow(dead_code)]
mod config;
#[path = "mpv.rs"]
#[allow(dead_code)]
mod mpv;
#[path = "android_qr.rs"]
mod qr;
#[path = "share.rs"]
#[allow(dead_code)]
mod share;
#[path = "xtream.rs"]
#[allow(dead_code)]
mod xtream;

use slint::{ComponentHandle, GraphicsAPI, Model, ModelRc, RenderingState, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use xtream::{Client, Item, Kind};

slint::include_modules!();

thread_local! {
    static MPV: RefCell<Option<mpv::Mpv>> = const { RefCell::new(None) };
    static CHANNELS: RefCell<Vec<Item>> = const { RefCell::new(Vec::new()) };
    static CLIENT: RefCell<Option<Client>> = const { RefCell::new(None) };
    /// the NativeActivity (jobject); ndk_context's context is the Application, which has no getIntent
    static ACTIVITY: std::cell::Cell<*mut std::ffi::c_void> = const { std::cell::Cell::new(std::ptr::null_mut()) };
    static SCANNER: RefCell<Option<qr::Scanner>> = const { RefCell::new(None) };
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

/// RGBA frame -> preview image, rotated by `rot` degrees.
fn preview(rgba: &[u8], w: usize, h: usize, rot: i32) -> slint::SharedPixelBuffer<slint::Rgba8Pixel> {
    let (ow, oh) = if rot % 180 == 0 { (w, h) } else { (h, w) };
    let mut buf = slint::SharedPixelBuffer::<slint::Rgba8Pixel>::new(ow as u32, oh as u32);
    let px = buf.make_mut_slice();
    for oy in 0..oh {
        for ox in 0..ow {
            let (x, y) = match rot {
                90 => (oy, h - 1 - ox),
                180 => (w - 1 - ox, h - 1 - oy),
                270 => (w - 1 - oy, ox),
                _ => (ox, oy),
            };
            let i = (y * w + x) * 4;
            px[oy * ow + ox] = slint::Rgba8Pixel { r: rgba[i], g: rgba[i + 1], b: rgba[i + 2], a: 255 };
        }
    }
    buf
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
    ui.set_server(p.server.into());
    ui.set_username(p.user.into());
    ui.set_password(p.pass.into());
    ui.invoke_sign_in();
    true
}

fn start_scan(ui: &AppWindow) {
    ui.set_scan_status("".into());
    ui.set_camera(slint::Image::default());
    ui.set_screen("scan".into());
    let weak = ui.as_weak();
    let rot = std::sync::Arc::new(std::sync::atomic::AtomicI32::new(0));
    let rot2 = rot.clone();
    let found = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let on_frame: qr::OnFrame = Box::new(move |gray, rgba, w, h| {
        use std::sync::atomic::Ordering;
        if found.load(Ordering::Relaxed) {
            return;
        }
        let img = preview(rgba, w, h, rot2.load(Ordering::Relaxed));
        let link = qr::decode(gray, w, h);
        if link.is_some() {
            found.store(true, Ordering::Relaxed);
        }
        let _ = weak.upgrade_in_event_loop(move |ui| {
            if ui.get_screen() != "scan" {
                return;
            }
            ui.set_camera(slint::Image::from_rgba8(img));
            if let Some(link) = link {
                SCANNER.with(|s| s.borrow_mut().take());
                ui.set_screen("login".into());
                if !sign_in_link(&ui, &link) {
                    ui.set_status("That QR code is not a Lumen account code".into());
                }
            }
        });
    });
    match qr::Scanner::start(on_frame) {
        Ok((s, sensor)) => {
            let r = (sensor - display_rotation() + 360) % 360;
            rot.store(r, std::sync::atomic::Ordering::Relaxed);
            log(&format!("qr: scanning (preview rotation {r})"));
            SCANNER.with(|x| *x.borrow_mut() = Some(s));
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
        config::set_base_dir(dir);
    }
    unsafe {
        let vm = ndk_context::android_context().vm();
        av_jni_set_java_vm(vm, std::ptr::null_mut());
    }
    ACTIVITY.with(|a| a.set(app.activity_as_ptr()));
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

fn run() -> Result<(), slint::PlatformError> {
    let ui = AppWindow::new()?;
    let cfg = config::Config::load();
    if let Some(a) = &cfg.account {
        ui.set_server(a.server.clone().into());
        ui.set_username(a.username.clone().into());
        ui.set_password(a.password.clone().into());
    }

    match mpv::Mpv::new() {
        Ok(m) => MPV.with(|x| *x.borrow_mut() = Some(m)),
        Err(e) => log(&format!("mpv: {e}")),
    }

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
            RenderingState::RenderingTeardown => MPV.with(|m| {
                if let Some(m) = m.borrow_mut().as_mut() {
                    m.free_gl();
                }
            }),
            _ => {}
        })
        .map_err(|e| slint::PlatformError::Other(format!("rendering notifier: {e:?}")))?;

    let w = ui.as_weak();
    ui.on_sign_in(move || {
        let ui = w.unwrap();
        let acc = config::Account {
            server: ui.get_server().to_string(),
            username: ui.get_username().trim().to_string(),
            password: ui.get_password().to_string(),
        };
        ui.set_busy(true);
        ui.set_status("".into());
        let client = Client::new(acc.clone());
        bg(&ui, move || client.login().and_then(|_| client.items(Kind::Live, "").map(|l| (client, l))), move |ui, r| {
            ui.set_busy(false);
            match r {
                Ok((client, list)) => {
                    let mut cfg = config::Config::load();
                    cfg.account = Some(acc);
                    cfg.save();
                    let rows: Vec<Channel> = list.iter().map(|c| Channel { name: c.name.clone().into() }).collect();
                    ui.set_status(format!("{} channels", rows.len()).into());
                    ui.set_channels(ModelRc::from(Rc::new(VecModel::from(rows))));
                    CHANNELS.with(|c| *c.borrow_mut() = list);
                    CLIENT.with(|c| *c.borrow_mut() = Some(client));
                    set_landscape(true);
                    ui.set_screen("channels".into());
                }
                Err(e) => ui.set_status(e.into()),
            }
        });
    });

    let w = ui.as_weak();
    ui.on_play(move |i| {
        let ui = w.unwrap();
        let Some(item) = CHANNELS.with(|c| c.borrow().get(i as usize).cloned()) else { return };
        let Some(url) = CLIENT.with(|c| c.borrow().as_ref().map(|c| c.stream_url(&item))) else { return };
        log(&format!("play: {}", item.name));
        MPV.with(|m| {
            if let Some(m) = m.borrow().as_ref() {
                if let Err(e) = m.command(&["loadfile", &url]) {
                    log(&format!("loadfile: {e}"));
                }
            }
        });
        ui.set_playing(item.name.clone().into());
        ui.set_status("".into());
        ui.set_screen("player".into());
    });

    let w = ui.as_weak();
    ui.on_stop(move || {
        let ui = w.unwrap();
        MPV.with(|m| {
            if let Some(m) = m.borrow().as_ref() {
                let _ = m.command(&["stop"]);
            }
        });
        let n = ui.get_channels().row_count();
        ui.set_status(format!("{n} channels").into());
        ui.set_screen("channels".into());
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
        SCANNER.with(|s| s.borrow_mut().take());
        w.unwrap().set_screen("login".into());
    });

    // opened from a lumen://login link: sign in with the shared account
    if intent_link().is_some_and(|l| sign_in_link(&ui, &l)) {
        log("qr: signed in from a shared link");
    } else if cfg.account.is_some() {
        ui.invoke_sign_in();
    }
    ui.run()
}
