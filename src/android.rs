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
}

// libavcodec: give FFmpeg (and mpv's Android audio output) the Java VM, as mpv-android does.
#[link(name = "avcodec")]
extern "C" {
    fn av_jni_set_java_vm(vm: *mut std::ffi::c_void, log_ctx: *mut std::ffi::c_void) -> std::ffi::c_int;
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

    // auto sign-in with the saved account
    if cfg.account.is_some() {
        ui.invoke_sign_in();
    }
    ui.run()
}
