//! Draws the QR scanner's camera preview full screen with OpenGL ES, under the Slint UI (like the
//! video): the newest camera buffer (AHardwareBuffer) becomes an EGLImage bound to an external
//! texture, so frames reach the screen at full resolution without a CPU copy.
use ndk_sys::{AHardwareBuffer, AImage, AImageReader, AImageReader_acquireLatestImage, AImage_delete, AImage_getHardwareBuffer};
use std::ffi::{c_void, CStr, CString};
use std::ptr;

type Gpa<'a> = &'a dyn Fn(&CStr) -> *const c_void;

#[link(name = "EGL")]
extern "C" {
    fn eglGetCurrentDisplay() -> *mut c_void;
    fn eglGetProcAddress(name: *const std::ffi::c_char) -> *const c_void;
}

const GL_TEXTURE_EXTERNAL_OES: u32 = 0x8D65;
const GL_ARRAY_BUFFER: u32 = 0x8892;

#[allow(non_snake_case)]
struct Fns {
    eglGetNativeClientBufferANDROID: unsafe extern "C" fn(*const AHardwareBuffer) -> *mut c_void,
    eglCreateImageKHR: unsafe extern "C" fn(*mut c_void, *mut c_void, u32, *mut c_void, *const i32) -> *mut c_void,
    eglDestroyImageKHR: unsafe extern "C" fn(*mut c_void, *mut c_void) -> u32,
    glEGLImageTargetTexture2DOES: unsafe extern "system" fn(u32, *mut c_void),
    glCreateShader: unsafe extern "system" fn(u32) -> u32,
    glShaderSource: unsafe extern "system" fn(u32, i32, *const *const std::ffi::c_char, *const i32),
    glCompileShader: unsafe extern "system" fn(u32),
    glCreateProgram: unsafe extern "system" fn() -> u32,
    glAttachShader: unsafe extern "system" fn(u32, u32),
    glBindAttribLocation: unsafe extern "system" fn(u32, u32, *const std::ffi::c_char),
    glLinkProgram: unsafe extern "system" fn(u32),
    glGetUniformLocation: unsafe extern "system" fn(u32, *const std::ffi::c_char) -> i32,
    glUseProgram: unsafe extern "system" fn(u32),
    glUniform1i: unsafe extern "system" fn(i32, i32),
    glGenTextures: unsafe extern "system" fn(i32, *mut u32),
    glDeleteTextures: unsafe extern "system" fn(i32, *const u32),
    glBindTexture: unsafe extern "system" fn(u32, u32),
    glTexParameteri: unsafe extern "system" fn(u32, u32, i32),
    glActiveTexture: unsafe extern "system" fn(u32),
    glGenBuffers: unsafe extern "system" fn(i32, *mut u32),
    glDeleteBuffers: unsafe extern "system" fn(i32, *const u32),
    glBindBuffer: unsafe extern "system" fn(u32, u32),
    glBufferData: unsafe extern "system" fn(u32, isize, *const c_void, u32),
    glVertexAttribPointer: unsafe extern "system" fn(u32, i32, u32, u8, i32, *const c_void),
    glEnableVertexAttribArray: unsafe extern "system" fn(u32),
    glDrawArrays: unsafe extern "system" fn(u32, i32, i32),
    glViewport: unsafe extern "system" fn(i32, i32, i32, i32),
    glDisable: unsafe extern "system" fn(u32),
    glDeleteProgram: unsafe extern "system" fn(u32),
    glGenVertexArrays: unsafe extern "system" fn(i32, *mut u32),
    glBindVertexArray: unsafe extern "system" fn(u32),
    glDeleteVertexArrays: unsafe extern "system" fn(i32, *const u32),
}

impl Fns {
    fn load(gpa: Gpa) -> Option<Self> {
        unsafe fn gl<T>(gpa: Gpa, name: &CStr) -> Option<T> {
            let p = gpa(name);
            if p.is_null() { None } else { Some(std::mem::transmute_copy::<*const c_void, T>(&p)) }
        }
        unsafe fn egl<T>(name: &CStr) -> Option<T> {
            let p = eglGetProcAddress(name.as_ptr());
            if p.is_null() { None } else { Some(std::mem::transmute_copy::<*const c_void, T>(&p)) }
        }
        unsafe {
            Some(Fns {
                eglGetNativeClientBufferANDROID: egl(c"eglGetNativeClientBufferANDROID")?,
                eglCreateImageKHR: egl(c"eglCreateImageKHR")?,
                eglDestroyImageKHR: egl(c"eglDestroyImageKHR")?,
                glEGLImageTargetTexture2DOES: gl(gpa, c"glEGLImageTargetTexture2DOES")?,
                glCreateShader: gl(gpa, c"glCreateShader")?,
                glShaderSource: gl(gpa, c"glShaderSource")?,
                glCompileShader: gl(gpa, c"glCompileShader")?,
                glCreateProgram: gl(gpa, c"glCreateProgram")?,
                glAttachShader: gl(gpa, c"glAttachShader")?,
                glBindAttribLocation: gl(gpa, c"glBindAttribLocation")?,
                glLinkProgram: gl(gpa, c"glLinkProgram")?,
                glGetUniformLocation: gl(gpa, c"glGetUniformLocation")?,
                glUseProgram: gl(gpa, c"glUseProgram")?,
                glUniform1i: gl(gpa, c"glUniform1i")?,
                glGenTextures: gl(gpa, c"glGenTextures")?,
                glDeleteTextures: gl(gpa, c"glDeleteTextures")?,
                glBindTexture: gl(gpa, c"glBindTexture")?,
                glTexParameteri: gl(gpa, c"glTexParameteri")?,
                glActiveTexture: gl(gpa, c"glActiveTexture")?,
                glGenBuffers: gl(gpa, c"glGenBuffers")?,
                glDeleteBuffers: gl(gpa, c"glDeleteBuffers")?,
                glBindBuffer: gl(gpa, c"glBindBuffer")?,
                glBufferData: gl(gpa, c"glBufferData")?,
                glVertexAttribPointer: gl(gpa, c"glVertexAttribPointer")?,
                glEnableVertexAttribArray: gl(gpa, c"glEnableVertexAttribArray")?,
                glDrawArrays: gl(gpa, c"glDrawArrays")?,
                glViewport: gl(gpa, c"glViewport")?,
                glDisable: gl(gpa, c"glDisable")?,
                glDeleteProgram: gl(gpa, c"glDeleteProgram")?,
                glGenVertexArrays: gl(gpa, c"glGenVertexArrays")?,
                glBindVertexArray: gl(gpa, c"glBindVertexArray")?,
                glDeleteVertexArrays: gl(gpa, c"glDeleteVertexArrays")?,
            })
        }
    }
}

const VS: &str = "attribute vec2 pos; attribute vec2 uv_in; varying vec2 uv;
void main() { uv = uv_in; gl_Position = vec4(pos, 0.0, 1.0); }";
const FS: &str = "#extension GL_OES_EGL_image_external : require
precision mediump float; varying vec2 uv; uniform samplerExternalOES tex;
void main() { gl_FragColor = texture2D(tex, uv); }";

pub struct CamGl {
    f: Fns,
    program: u32,
    texture: u32,
    vbo: u32,
    /// own vertex array: the UI renderer caches the vertex setup of the others
    vao: u32,
    frame: *mut AImage,
    egl_image: *mut c_void,
}

impl CamGl {
    /// With the GL context current (inside Slint's rendering notifier).
    pub fn new(gpa: Gpa) -> Option<Self> {
        let f = Fns::load(gpa)?;
        unsafe {
            let shader = |kind: u32, src: &str| {
                let s = (f.glCreateShader)(kind);
                let c = CString::new(src).unwrap();
                (f.glShaderSource)(s, 1, &c.as_ptr(), ptr::null());
                (f.glCompileShader)(s);
                s
            };
            let program = (f.glCreateProgram)();
            (f.glAttachShader)(program, shader(0x8B31, VS)); // GL_VERTEX_SHADER
            (f.glAttachShader)(program, shader(0x8B30, FS)); // GL_FRAGMENT_SHADER
            (f.glBindAttribLocation)(program, 0, c"pos".as_ptr());
            (f.glBindAttribLocation)(program, 1, c"uv_in".as_ptr());
            (f.glLinkProgram)(program);
            let (mut texture, mut vbo, mut vao) = (0, 0, 0);
            (f.glGenTextures)(1, &mut texture);
            (f.glGenBuffers)(1, &mut vbo);
            (f.glGenVertexArrays)(1, &mut vao);
            Some(CamGl { f, program, texture, vbo, vao, frame: ptr::null_mut(), egl_image: ptr::null_mut() })
        }
    }

    /// Takes the newest camera frame (if any) and draws the preview full screen, rotated by
    /// `rot` degrees and cropped to fill (`w` x `h` physical pixels).
    pub unsafe fn draw(&mut self, reader: *mut AImageReader, w: i32, h: i32, rot: i32) {
        let mut img: *mut AImage = ptr::null_mut();
        if AImageReader_acquireLatestImage(reader, &mut img).0 == 0 && !img.is_null() {
            let mut hb: *mut AHardwareBuffer = ptr::null_mut();
            if AImage_getHardwareBuffer(img, &mut hb).0 == 0 && !hb.is_null() {
                let dpy = eglGetCurrentDisplay();
                let attrs = [0x30D2, 1, 0x3038]; // EGL_IMAGE_PRESERVED_KHR = EGL_TRUE, EGL_NONE
                let cb = (self.f.eglGetNativeClientBufferANDROID)(hb);
                let image = (self.f.eglCreateImageKHR)(dpy, ptr::null_mut(), 0x3140, cb, attrs.as_ptr()); // EGL_NATIVE_BUFFER_ANDROID
                if !image.is_null() {
                    (self.f.glActiveTexture)(0x84C0);
                    (self.f.glBindTexture)(GL_TEXTURE_EXTERNAL_OES, self.texture);
                    (self.f.glEGLImageTargetTexture2DOES)(GL_TEXTURE_EXTERNAL_OES, image);
                    self.release_frame();
                    self.egl_image = image;
                    self.frame = img;
                    img = ptr::null_mut();
                }
            }
            if !img.is_null() {
                AImage_delete(img);
            }
        }
        if self.frame.is_null() {
            return;
        }
        let f = &self.f;
        // crop to fill: the visible part of the (rotated) camera picture, in its own 0..1 space
        let (cw, ch) = if rot % 180 == 0 { (super::qr::PREVIEW_W, super::qr::PREVIEW_H) } else { (super::qr::PREVIEW_H, super::qr::PREVIEW_W) };
        let (ca, sa) = (cw as f32 / ch as f32, w as f32 / h.max(1) as f32);
        let (du, dv) = if ca > sa { (sa / ca, 1.0) } else { (1.0, ca / sa) };
        let (u0, v0) = ((1.0 - du) / 2.0, (1.0 - dv) / 2.0);
        // screen corner (x right, y down, 0..1) -> texture coordinate of the unrotated buffer
        let tc = |x: f32, y: f32| {
            let (u, v) = (u0 + x * du, v0 + y * dv);
            match rot {
                90 => (v, 1.0 - u),
                180 => (1.0 - u, 1.0 - v),
                270 => (1.0 - v, u),
                _ => (u, v),
            }
        };
        let mut verts = [0f32; 16];
        for (i, (x, y)) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].into_iter().enumerate() {
            let (s, t) = tc(x, y);
            verts[i * 4..i * 4 + 4].copy_from_slice(&[x * 2.0 - 1.0, 1.0 - y * 2.0, s, t]);
        }
        (f.glViewport)(0, 0, w, h);
        (f.glDisable)(0x0BE2); // GL_BLEND
        (f.glUseProgram)(self.program);
        (f.glActiveTexture)(0x84C0);
        (f.glBindTexture)(GL_TEXTURE_EXTERNAL_OES, self.texture);
        (f.glTexParameteri)(GL_TEXTURE_EXTERNAL_OES, 0x2801, 0x2601); // MIN_FILTER = LINEAR
        (f.glTexParameteri)(GL_TEXTURE_EXTERNAL_OES, 0x2800, 0x2601); // MAG_FILTER = LINEAR
        (f.glUniform1i)((f.glGetUniformLocation)(self.program, c"tex".as_ptr()), 0);
        (f.glBindVertexArray)(self.vao);
        (f.glBindBuffer)(GL_ARRAY_BUFFER, self.vbo);
        (f.glBufferData)(GL_ARRAY_BUFFER, std::mem::size_of_val(&verts) as isize, verts.as_ptr().cast(), 0x88E0); // STREAM_DRAW
        (f.glVertexAttribPointer)(0, 2, 0x1406, 0, 16, ptr::null()); // GL_FLOAT
        (f.glVertexAttribPointer)(1, 2, 0x1406, 0, 16, 8 as *const c_void);
        (f.glEnableVertexAttribArray)(0);
        (f.glEnableVertexAttribArray)(1);
        (f.glDrawArrays)(0x0005, 0, 4); // GL_TRIANGLE_STRIP
        (f.glBindVertexArray)(0);
        (f.glBindTexture)(GL_TEXTURE_EXTERNAL_OES, 0);
    }

    /// Lets go of the camera buffer (before the camera's reader is deleted).
    pub fn release_frame(&mut self) {
        unsafe {
            if !self.egl_image.is_null() {
                (self.f.eglDestroyImageKHR)(egl_display(), self.egl_image);
                self.egl_image = ptr::null_mut();
            }
            if !self.frame.is_null() {
                AImage_delete(self.frame);
                self.frame = ptr::null_mut();
            }
        }
    }

    /// With the GL context current.
    pub fn free(mut self) {
        self.release_frame();
        unsafe {
            (self.f.glDeleteTextures)(1, &self.texture);
            (self.f.glDeleteBuffers)(1, &self.vbo);
            (self.f.glDeleteVertexArrays)(1, &self.vao);
            (self.f.glDeleteProgram)(self.program);
        }
    }
}

/// The EGL display (also outside rendering, when the scanner is closed from a button).
unsafe fn egl_display() -> *mut c_void {
    extern "C" {
        fn eglGetDisplay(id: *mut c_void) -> *mut c_void;
    }
    let d = eglGetCurrentDisplay();
    if d.is_null() { eglGetDisplay(ptr::null_mut()) } else { d }
}
