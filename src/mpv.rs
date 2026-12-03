//! Minimal libmpv bindings: playback control + OpenGL render API so video is
//! drawn inside our own (Slint) window instead of a separate mpv window.

use std::ffi::{c_char, c_double, c_int, c_void, CStr, CString};
use std::ptr;

#[repr(C)]
pub struct MpvHandle {
    _p: [u8; 0],
}
#[repr(C)]
pub struct MpvRenderContext {
    _p: [u8; 0],
}

#[repr(C)]
struct MpvRenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct MpvOpenGlInitParams {
    get_proc_address: Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
struct MpvOpenGlFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}

const MPV_FORMAT_FLAG: c_int = 3;
const MPV_FORMAT_DOUBLE: c_int = 5;

const PARAM_INVALID: c_int = 0;
const PARAM_API_TYPE: c_int = 1;
const PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const PARAM_OPENGL_FBO: c_int = 3;
const PARAM_FLIP_Y: c_int = 4;
const PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;

#[link(name = "mpv")]
extern "C" {
    fn mpv_create() -> *mut MpvHandle;
    fn mpv_initialize(ctx: *mut MpvHandle) -> c_int;
    fn mpv_terminate_destroy(ctx: *mut MpvHandle);
    fn mpv_set_option_string(ctx: *mut MpvHandle, name: *const c_char, data: *const c_char) -> c_int;
    fn mpv_set_property_string(ctx: *mut MpvHandle, name: *const c_char, data: *const c_char) -> c_int;
    fn mpv_get_property(ctx: *mut MpvHandle, name: *const c_char, format: c_int, data: *mut c_void) -> c_int;
    fn mpv_get_property_string(ctx: *mut MpvHandle, name: *const c_char) -> *mut c_char;
    fn mpv_free(data: *mut c_void);
    fn mpv_command(ctx: *mut MpvHandle, args: *mut *const c_char) -> c_int;
    fn mpv_error_string(error: c_int) -> *const c_char;

    fn mpv_render_context_create(
        res: *mut *mut MpvRenderContext,
        mpv: *mut MpvHandle,
        params: *mut MpvRenderParam,
    ) -> c_int;
    fn mpv_render_context_set_update_callback(
        ctx: *mut MpvRenderContext,
        callback: Option<unsafe extern "C" fn(*mut c_void)>,
        callback_ctx: *mut c_void,
    );
    fn mpv_render_context_update(ctx: *mut MpvRenderContext) -> u64;
    fn mpv_render_context_render(ctx: *mut MpvRenderContext, params: *mut MpvRenderParam) -> c_int;
    fn mpv_render_context_free(ctx: *mut MpvRenderContext);
}

fn err(code: c_int) -> String {
    unsafe { CStr::from_ptr(mpv_error_string(code)).to_string_lossy().into_owned() }
}

/// The UI renderer (femtovg) shares our GL context and leaves state behind
/// (pixel-unpack settings, scissor/stencil, bound program/VAO...). mpv assumes
/// defaults, so we reset the relevant bits before every mpv frame.
pub(crate) struct GlReset {
    pixel_storei: unsafe extern "system" fn(u32, i32),
    bind_buffer: unsafe extern "system" fn(u32, u32),
    disable: unsafe extern "system" fn(u32),
    use_program: unsafe extern "system" fn(u32),
    bind_vertex_array: unsafe extern "system" fn(u32),
    active_texture: unsafe extern "system" fn(u32),
    bind_framebuffer: unsafe extern "system" fn(u32, u32),
    color_mask: unsafe extern "system" fn(u8, u8, u8, u8),
    get_integerv: unsafe extern "system" fn(u32, *mut i32),
    is_enabled: unsafe extern "system" fn(u32) -> u8,
    enable: unsafe extern "system" fn(u32),
    viewport: unsafe extern "system" fn(i32, i32, i32, i32),
    bind_texture: unsafe extern "system" fn(u32, u32),
}

/// GL state the UI renderer caches (Skia keeps its own idea of what is bound): saved before
/// mpv draws and put back afterwards, so the UI does not draw with mpv's leftovers.
pub(crate) struct GlSaved {
    ints: [i32; 8],
    viewport: [i32; 4],
    caps: [u8; 5],
}
const SAVED_INTS: [u32; 8] = [
    0x85B5, // GL_VERTEX_ARRAY_BINDING
    0x8B8D, // GL_CURRENT_PROGRAM
    0x8894, // GL_ARRAY_BUFFER_BINDING
    0x88EF, // GL_PIXEL_UNPACK_BUFFER_BINDING
    0x84E0, // GL_ACTIVE_TEXTURE
    0x8069, // GL_TEXTURE_BINDING_2D (of the active unit)
    0x8CA6, // GL_DRAW_FRAMEBUFFER_BINDING
    0x0CF5, // GL_UNPACK_ALIGNMENT
];
const SAVED_CAPS: [u32; 5] = [0x0C11, 0x0BE2, 0x0B90, 0x0B71, 0x0B44]; // scissor, blend, stencil, depth, cull

impl GlReset {
    pub(crate) fn load(gpa: &dyn Fn(&CStr) -> *const c_void) -> Option<Self> {
        unsafe fn f<T>(gpa: &dyn Fn(&CStr) -> *const c_void, name: &CStr) -> Option<T> {
            let p = gpa(name);
            if p.is_null() { None } else { Some(std::mem::transmute_copy::<*const c_void, T>(&p)) }
        }
        unsafe {
            Some(GlReset {
                pixel_storei: f(gpa, c"glPixelStorei")?,
                bind_buffer: f(gpa, c"glBindBuffer")?,
                disable: f(gpa, c"glDisable")?,
                use_program: f(gpa, c"glUseProgram")?,
                bind_vertex_array: f(gpa, c"glBindVertexArray")?,
                active_texture: f(gpa, c"glActiveTexture")?,
                bind_framebuffer: f(gpa, c"glBindFramebuffer")?,
                color_mask: f(gpa, c"glColorMask")?,
                get_integerv: f(gpa, c"glGetIntegerv")?,
                is_enabled: f(gpa, c"glIsEnabled")?,
                enable: f(gpa, c"glEnable")?,
                viewport: f(gpa, c"glViewport")?,
                bind_texture: f(gpa, c"glBindTexture")?,
            })
        }
    }

    pub(crate) unsafe fn apply(&self) {
        (self.bind_vertex_array)(0);
        (self.use_program)(0);
        (self.bind_buffer)(0x88EC, 0); // GL_PIXEL_UNPACK_BUFFER
        (self.bind_buffer)(0x88EB, 0); // GL_PIXEL_PACK_BUFFER
        (self.bind_buffer)(0x8892, 0); // GL_ARRAY_BUFFER
        (self.pixel_storei)(0x0CF5, 4); // GL_UNPACK_ALIGNMENT
        (self.pixel_storei)(0x0CF2, 0); // GL_UNPACK_ROW_LENGTH
        (self.pixel_storei)(0x0CF3, 0); // GL_UNPACK_SKIP_ROWS
        (self.pixel_storei)(0x0CF4, 0); // GL_UNPACK_SKIP_PIXELS
        (self.pixel_storei)(0x0D05, 4); // GL_PACK_ALIGNMENT
        (self.disable)(0x0C11); // GL_SCISSOR_TEST
        (self.disable)(0x0B90); // GL_STENCIL_TEST
        (self.disable)(0x0B71); // GL_DEPTH_TEST
        (self.disable)(0x0B44); // GL_CULL_FACE
        (self.active_texture)(0x84C0); // GL_TEXTURE0
        (self.color_mask)(1, 1, 1, 1);
        (self.bind_framebuffer)(0x8D40, 0); // GL_FRAMEBUFFER
    }

    pub(crate) unsafe fn save(&self) -> GlSaved {
        let mut g = GlSaved { ints: [0; 8], viewport: [0; 4], caps: [0; 5] };
        for (i, p) in SAVED_INTS.iter().enumerate() {
            (self.get_integerv)(*p, &mut g.ints[i]);
        }
        (self.get_integerv)(0x0BA2, g.viewport.as_mut_ptr()); // GL_VIEWPORT
        for (i, c) in SAVED_CAPS.iter().enumerate() {
            g.caps[i] = (self.is_enabled)(*c);
        }
        g
    }

    pub(crate) unsafe fn restore(&self, g: &GlSaved) {
        (self.bind_vertex_array)(g.ints[0] as u32);
        (self.use_program)(g.ints[1] as u32);
        (self.bind_buffer)(0x8892, g.ints[2] as u32);
        (self.bind_buffer)(0x88EC, g.ints[3] as u32);
        (self.active_texture)(g.ints[4] as u32);
        (self.bind_texture)(0x0DE1, g.ints[5] as u32); // GL_TEXTURE_2D
        (self.bind_framebuffer)(0x8D40, g.ints[6] as u32);
        (self.pixel_storei)(0x0CF5, g.ints[7]);
        (self.viewport)(g.viewport[0], g.viewport[1], g.viewport[2], g.viewport[3]);
        for (i, c) in SAVED_CAPS.iter().enumerate() {
            if g.caps[i] != 0 { (self.enable)(*c) } else { (self.disable)(*c) }
        }
        (self.color_mask)(1, 1, 1, 1);
    }
}

pub struct Mpv {
    handle: *mut MpvHandle,
    render: *mut MpvRenderContext,
    update_cb: Option<Box<Box<dyn Fn() + Send + Sync>>>,
    gl_reset: Option<GlReset>,
}

impl Mpv {
    pub fn new() -> Result<Self, String> {
        unsafe {
            let handle = mpv_create();
            if handle.is_null() {
                return Err("mpv_create failed".into());
            }
            let m = Mpv { handle, render: ptr::null_mut(), update_cb: None, gl_reset: None };
            // Render through our window, not a separate one.
            m.set_option("vo", "libmpv");
            // Software decoding by default: on 1080p H.264 it used ~6% of a core vs ~19% for
            // hwdec copy + conversion. NV12 frames render corrupted through our GLES render
            // context (even from the software decoder), so any hwdec mode gets converted to
            // yuv420p, which renders clean. Native (non-copy) hwdec is corrupted here.
            let hwdec = std::env::var("FERRO_HWDEC").unwrap_or_else(|_| "no".into());
            m.set_option("hwdec", &hwdec);
            if hwdec != "no" {
                m.set_option("vf", "format=yuv420p");
            }
            m.set_option("keep-open", "yes");
            m.set_option("idle", "yes");
            m.set_option("input-default-bindings", "no");
            m.set_option("osc", "no");
            m.set_option("sub-auto", "no");
            m.set_option("sub-codepage", "auto");
            // embedded subtitle tracks: only auto-select ones in the user's languages
            // (slang is set per file from the config); never fall back to a "default" track
            m.set_option("background-color", "#0b0e14"); // matches the UI behind the live preview
            m.set_option("subs-fallback", "no");
            m.set_option("subs-fallback-forced", "no");
            // debug: extra options, e.g. FERRO_MPV_OPTS="vf=format=nv12;gpu-debug=yes"
            if let Ok(extra) = std::env::var("FERRO_MPV_OPTS") {
                for kv in extra.split(';').filter(|s| !s.is_empty()) {
                    if let Some((k, v)) = kv.split_once('=') { m.set_option(k.trim(), v.trim()); }
                }
            }
            m.set_option("cache", "yes");
            m.set_option("demuxer-max-bytes", "150MiB");
            m.set_option("network-timeout", "20");
            m.set_option("user-agent", "lumen/0.1");
            if let Ok(log) = std::env::var("FERRO_MPV_LOG") {
                m.set_option("log-file", &log);
                m.set_option("msg-level", "all=v");
            }
            let r = mpv_initialize(handle);
            if r < 0 {
                return Err(format!("mpv_initialize: {}", err(r)));
            }
            Ok(m)
        }
    }

    fn set_option(&self, name: &str, value: &str) {
        let n = CString::new(name).unwrap();
        let v = CString::new(value).unwrap();
        unsafe {
            mpv_set_option_string(self.handle, n.as_ptr(), v.as_ptr());
        }
    }

    pub fn set_property(&self, name: &str, value: &str) {
        let n = CString::new(name).unwrap();
        let v = CString::new(value).unwrap();
        unsafe {
            mpv_set_property_string(self.handle, n.as_ptr(), v.as_ptr());
        }
    }

    pub fn get_f64(&self, name: &str) -> Option<f64> {
        let n = CString::new(name).unwrap();
        let mut v: c_double = 0.0;
        let r = unsafe { mpv_get_property(self.handle, n.as_ptr(), MPV_FORMAT_DOUBLE, &mut v as *mut _ as *mut c_void) };
        (r >= 0).then_some(v)
    }

    pub fn get_flag(&self, name: &str) -> Option<bool> {
        let n = CString::new(name).unwrap();
        let mut v: c_int = 0;
        let r = unsafe { mpv_get_property(self.handle, n.as_ptr(), MPV_FORMAT_FLAG, &mut v as *mut _ as *mut c_void) };
        (r >= 0).then_some(v != 0)
    }

    /// String property (memory allocated by mpv is handed back with mpv_free).
    pub fn get_string(&self, name: &str) -> Option<String> {
        let n = CString::new(name).ok()?;
        unsafe {
            let p = mpv_get_property_string(self.handle, n.as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            mpv_free(p as *mut c_void);
            Some(s)
        }
    }

    pub fn command(&self, args: &[&str]) -> Result<(), String> {
        let owned: Vec<CString> = args.iter().map(|a| CString::new(*a).unwrap()).collect();
        let mut ptrs: Vec<*const c_char> = owned.iter().map(|c| c.as_ptr()).collect();
        ptrs.push(ptr::null());
        let r = unsafe { mpv_command(self.handle, ptrs.as_mut_ptr()) };
        if r < 0 {
            Err(format!("mpv {}: {}", args.first().unwrap_or(&""), err(r)))
        } else {
            Ok(())
        }
    }

    pub fn has_render_context(&self) -> bool {
        !self.render.is_null()
    }

    /// Create the OpenGL render context. Must be called with the GL context current.
    pub fn init_gl(
        &mut self,
        get_proc_address: &dyn Fn(&CStr) -> *const c_void,
        on_update: Box<dyn Fn() + Send + Sync>,
    ) -> Result<(), String> {
        unsafe extern "C" fn gpa_tramp(ctx: *mut c_void, name: *const c_char) -> *mut c_void {
            let f = &*(ctx as *const &dyn Fn(&CStr) -> *const c_void);
            f(CStr::from_ptr(name)) as *mut c_void
        }
        unsafe extern "C" fn update_tramp(ctx: *mut c_void) {
            let f = &*(ctx as *const Box<dyn Fn() + Send + Sync>);
            f();
        }
        let gpa_ref: &dyn Fn(&CStr) -> *const c_void = get_proc_address;
        let mut init = MpvOpenGlInitParams {
            get_proc_address: Some(gpa_tramp),
            get_proc_address_ctx: &gpa_ref as *const _ as *mut c_void,
        };
        let api = CString::new("opengl").unwrap();
        let mut params = [
            MpvRenderParam { kind: PARAM_API_TYPE, data: api.as_ptr() as *mut c_void },
            MpvRenderParam { kind: PARAM_OPENGL_INIT_PARAMS, data: &mut init as *mut _ as *mut c_void },
            MpvRenderParam { kind: PARAM_INVALID, data: ptr::null_mut() },
        ];
        let mut ctx: *mut MpvRenderContext = ptr::null_mut();
        let r = unsafe { mpv_render_context_create(&mut ctx, self.handle, params.as_mut_ptr()) };
        if r < 0 {
            return Err(format!("mpv_render_context_create: {}", err(r)));
        }
        self.render = ctx;
        self.gl_reset = GlReset::load(get_proc_address);
        let cb = Box::new(on_update);
        let cb_ptr = &*cb as *const Box<dyn Fn() + Send + Sync> as *mut c_void;
        unsafe { mpv_render_context_set_update_callback(ctx, Some(update_tramp), cb_ptr) };
        self.update_cb = Some(cb);
        Ok(())
    }

    /// Draw the current video frame into the default framebuffer.
    pub fn render(&self, width: i32, height: i32) {
        if self.render.is_null() || width <= 0 || height <= 0 {
            return;
        }
        unsafe {
            let saved = self.gl_reset.as_ref().map(|r| {
                let g = r.save();
                r.apply();
                g
            });
            mpv_render_context_update(self.render);
            let mut fbo = MpvOpenGlFbo { fbo: 0, w: width, h: height, internal_format: 0 };
            let mut flip: c_int = 1;
            let mut block: c_int = 0;
            let mut params = [
                MpvRenderParam { kind: PARAM_OPENGL_FBO, data: &mut fbo as *mut _ as *mut c_void },
                MpvRenderParam { kind: PARAM_FLIP_Y, data: &mut flip as *mut _ as *mut c_void },
                MpvRenderParam { kind: PARAM_BLOCK_FOR_TARGET_TIME, data: &mut block as *mut _ as *mut c_void },
                MpvRenderParam { kind: PARAM_INVALID, data: ptr::null_mut() },
            ];
            mpv_render_context_render(self.render, params.as_mut_ptr());
            if let (Some(r), Some(g)) = (&self.gl_reset, &saved) {
                r.restore(g);
            }
        }
    }

    /// Free the GL render context (must happen while the GL context is still current).
    pub fn free_gl(&mut self) {
        if !self.render.is_null() {
            unsafe { mpv_render_context_free(self.render) };
            self.render = ptr::null_mut();
            self.update_cb = None;
        }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        self.free_gl();
        unsafe { mpv_terminate_destroy(self.handle) };
    }
}
