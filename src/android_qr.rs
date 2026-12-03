//! "Sign in with QR" on Android: the back camera through the NDK Camera2 API, with two streams:
//! - preview: 1920x1080 GPU buffers (no CPU copy), drawn full screen by `android_camgl` under
//!   the scanner overlay, like the phone's own camera view;
//! - decode: 1920x1080 YUV; a worker thread reads the full-resolution centre (where the
//!   viewfinder is) with rqrr, skipping frames while it is busy.
use ndk_sys::*;
use std::ffi::{c_void, CStr};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;

pub const PREVIEW_W: i32 = 1920;
pub const PREVIEW_H: i32 = 1080;
const DEC_W: usize = 1920;
const DEC_H: usize = 1080;
/// side of the centre square handed to the decoder (the viewfinder covers about 560 px of it)
const CROP: usize = 1000;

/// Called (on a camera thread) when a new preview frame can be drawn.
pub type OnPreview = Box<dyn Fn() + Send + Sync>;
/// Called (on the decode thread) with the text of a `lumen://login` QR code.
pub type OnCode = Box<dyn Fn(String) + Send + Sync>;

#[link(name = "camera2ndk")]
extern "C" {}

pub struct Scanner {
    cam: Camera,
    stop: Arc<AtomicBool>,
}

impl Scanner {
    /// Back camera until dropped. Also returns the sensor orientation in degrees.
    pub fn start(on_preview: OnPreview, on_code: OnCode) -> Result<(Self, i32), String> {
        let stop = Arc::new(AtomicBool::new(false));
        let (cam, orientation) = unsafe { Camera::open(on_preview, on_code, stop.clone())? };
        Ok((Scanner { cam, stop }, orientation))
    }

    /// The preview reader, for `AImageReader_acquireLatestImage` on the GL thread.
    pub fn preview_reader(&self) -> *mut AImageReader {
        self.cam.preview
    }
}

impl Drop for Scanner {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Decoder diagnostics (logged every few seconds while scanning).
pub static FRAMES: AtomicU32 = AtomicU32::new(0);
pub static GRIDS: AtomicU32 = AtomicU32::new(0);
pub static LAST: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

/// First `lumen://login` link found in a greyscale image; tries the inverted image too
/// (some screens / themes show light-on-dark codes).
fn decode(gray: &mut [u8], w: usize, h: usize) -> Option<String> {
    FRAMES.fetch_add(1, Ordering::Relaxed);
    for pass in 0..2 {
        if pass == 1 {
            gray.iter_mut().for_each(|p| *p = 255 - *p);
        }
        let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| gray[y * w + x]);
        for g in img.detect_grids() {
            GRIDS.fetch_add(1, Ordering::Relaxed);
            match g.decode() {
                Ok((_, s)) if s.starts_with("lumen://login") || s.starts_with("lumen://tv") => return Some(s),
                Ok((_, s)) => *LAST.lock().unwrap() = format!("not a Lumen code: {}", s.chars().take(40).collect::<String>()),
                Err(e) => *LAST.lock().unwrap() = format!("decode error: {e:?}"),
            }
        }
    }
    None
}

/// Where the newest decoder input is saved as a PGM picture (for checking what it sees).
pub static DUMP: std::sync::Mutex<Option<std::path::PathBuf>> = std::sync::Mutex::new(None);

/// What the decode reader's callback needs.
struct DecodeCtx {
    busy: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    on_code: Arc<OnCode>,
}

unsafe extern "C" fn on_decode_image(ctx: *mut c_void, reader: *mut AImageReader) {
    let mut img: *mut AImage = ptr::null_mut();
    if AImageReader_acquireLatestImage(reader, &mut img).0 != 0 || img.is_null() {
        return;
    }
    let ctx = &*(ctx as *const DecodeCtx);
    if !ctx.busy.load(Ordering::Relaxed) && !ctx.stop.load(Ordering::Relaxed) {
        let (mut data, mut len, mut stride) = (ptr::null_mut::<u8>(), 0, 0);
        if AImage_getPlaneData(img, 0, &mut data, &mut len).0 == 0 && AImage_getPlaneRowStride(img, 0, &mut stride).0 == 0 {
            // copy the centre square of the luma plane at full resolution
            let (src, stride) = (std::slice::from_raw_parts(data, len as usize), stride as usize);
            let (x0, y0) = ((DEC_W - CROP) / 2, (DEC_H - CROP) / 2);
            let mut crop = vec![0u8; CROP * CROP];
            for y in 0..CROP {
                let s = (y0 + y) * stride + x0;
                if let Some(row) = src.get(s..s + CROP) {
                    crop[y * CROP..(y + 1) * CROP].copy_from_slice(row);
                }
            }
            ctx.busy.store(true, Ordering::Relaxed);
            let (busy, stop, on_code) = (ctx.busy.clone(), ctx.stop.clone(), ctx.on_code.clone());
            std::thread::spawn(move || {
                let copy = crop.clone();
                let seen = GRIDS.load(Ordering::Relaxed);
                if let Some(s) = decode(&mut crop, CROP, CROP) {
                    if !stop.swap(true, Ordering::Relaxed) {
                        on_code(s);
                    }
                } else if GRIDS.load(Ordering::Relaxed) > seen {
                    // saw a code but could not read it: keep the picture for checking
                    if let Some(p) = DUMP.lock().unwrap().clone() {
                        let mut f = format!("P5
{CROP} {CROP}
255
").into_bytes();
                        f.extend_from_slice(&copy);
                        let _ = std::fs::write(p, f);
                    }
                }
                busy.store(false, Ordering::Relaxed);
            });
        }
    }
    AImage_delete(img);
}

unsafe extern "C" fn on_preview_image(ctx: *mut c_void, _: *mut AImageReader) {
    // the GL thread takes the image itself (acquireLatestImage); just ask for a redraw
    (*(ctx as *const OnPreview))();
}

unsafe extern "C" fn on_disconnected(_: *mut c_void, _: *mut ACameraDevice) {}
unsafe extern "C" fn on_error(_: *mut c_void, _: *mut ACameraDevice, _: i32) {}
unsafe extern "C" fn on_session(_: *mut c_void, _: *mut ACameraCaptureSession) {}

fn ok(s: camera_status_t, what: &str) -> Result<(), String> {
    if s.0 == 0 { Ok(()) } else { Err(format!("camera: {what} failed ({})", s.0)) }
}

struct Stream {
    output: *mut ACaptureSessionOutput,
    target: *mut ACameraOutputTarget,
}

struct Camera {
    mgr: *mut ACameraManager,
    device: *mut ACameraDevice,
    preview: *mut AImageReader,
    decoder: *mut AImageReader,
    container: *mut ACaptureSessionOutputContainer,
    streams: Vec<Stream>,
    request: *mut ACaptureRequest,
    session: *mut ACameraCaptureSession,
    // kept alive for the C callbacks
    _on_preview: Box<OnPreview>,
    _decode_ctx: Box<DecodeCtx>,
    _dev_cb: Box<ACameraDevice_StateCallbacks>,
    _ses_cb: Box<ACameraCaptureSession_stateCallbacks>,
    _listeners: Vec<Box<AImageReader_ImageListener>>,
}

impl Camera {
    unsafe fn open(on_preview: OnPreview, on_code: OnCode, stop: Arc<AtomicBool>) -> Result<(Self, i32), String> {
        let mut c = Camera {
            mgr: ACameraManager_create(),
            device: ptr::null_mut(),
            preview: ptr::null_mut(),
            decoder: ptr::null_mut(),
            container: ptr::null_mut(),
            streams: Vec::new(),
            request: ptr::null_mut(),
            session: ptr::null_mut(),
            _on_preview: Box::new(on_preview),
            _decode_ctx: Box::new(DecodeCtx { busy: Arc::new(AtomicBool::new(false)), stop, on_code: Arc::new(on_code) }),
            _dev_cb: Box::new(ACameraDevice_StateCallbacks { context: ptr::null_mut(), onDisconnected: Some(on_disconnected), onError: Some(on_error) }),
            _ses_cb: Box::new(ACameraCaptureSession_stateCallbacks { context: ptr::null_mut(), onClosed: Some(on_session), onReady: Some(on_session), onActive: Some(on_session) }),
            _listeners: Vec::new(),
        };
        // pick the back camera (else the first one)
        let mut ids: *mut ACameraIdList = ptr::null_mut();
        ok(ACameraManager_getCameraIdList(c.mgr, &mut ids), "list")?;
        let list = std::slice::from_raw_parts((*ids).cameraIds, (*ids).numCameras.max(0) as usize);
        let (mut chosen, mut orientation, mut ev) = (None, 90, 0i32);
        for &id in list {
            let mut meta: *mut ACameraMetadata = ptr::null_mut();
            if ACameraManager_getCameraCharacteristics(c.mgr, id, &mut meta).0 != 0 {
                continue;
            }
            let mut e: ACameraMetadata_const_entry = std::mem::zeroed();
            let back = ACameraMetadata_getConstEntry(meta, acamera_metadata_tag::ACAMERA_LENS_FACING.0, &mut e).0 == 0
                && e.count > 0
                && *e.data.u8_ == 1; // ACAMERA_LENS_FACING_BACK
            if back || chosen.is_none() {
                if ACameraMetadata_getConstEntry(meta, acamera_metadata_tag::ACAMERA_SENSOR_ORIENTATION.0, &mut e).0 == 0 && e.count > 0 {
                    orientation = *e.data.i32_;
                }
                chosen = Some(CStr::from_ptr(id).to_owned());
                // darker exposure: a lit screen blooms and thins the dark modules (about -1.5 EV, within the camera's range)
                let mut r: ACameraMetadata_const_entry = std::mem::zeroed();
                if ACameraMetadata_getConstEntry(meta, acamera_metadata_tag::ACAMERA_CONTROL_AE_COMPENSATION_RANGE.0, &mut r).0 == 0 && r.count >= 2
                    && ACameraMetadata_getConstEntry(meta, acamera_metadata_tag::ACAMERA_CONTROL_AE_COMPENSATION_STEP.0, &mut e).0 == 0 && e.count > 0 {
                    let st = *e.data.r;
                    let step = if st.denominator != 0 { st.numerator as f32 / st.denominator as f32 } else { 0.0 };
                    if step > 0.0 { ev = ((-1.5 / step).round() as i32).max(*r.data.i32_); }
                }
            }
            ACameraMetadata_free(meta);
            if back {
                break;
            }
        }
        ACameraManager_deleteCameraIdList(ids);
        let id = chosen.ok_or("No camera on this device")?;
        ok(ACameraManager_openCamera(c.mgr, id.as_ptr(), &mut *c._dev_cb, &mut c.device), "open")?;

        // the two readers
        let gpu = AHardwareBuffer_UsageFlags::AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE.0 as u64;
        if AImageReader_newWithUsage(PREVIEW_W, PREVIEW_H, AIMAGE_FORMATS::AIMAGE_FORMAT_PRIVATE.0 as i32, gpu, 4, &mut c.preview).0 != 0 {
            return Err("camera: preview stream failed".into());
        }
        if AImageReader_new(DEC_W as i32, DEC_H as i32, AIMAGE_FORMATS::AIMAGE_FORMAT_YUV_420_888.0 as i32, 2, &mut c.decoder).0 != 0 {
            return Err("camera: decode stream failed".into());
        }
        let pl = Box::new(AImageReader_ImageListener { context: &*c._on_preview as *const OnPreview as *mut c_void, onImageAvailable: Some(on_preview_image) });
        let dl = Box::new(AImageReader_ImageListener { context: &*c._decode_ctx as *const DecodeCtx as *mut c_void, onImageAvailable: Some(on_decode_image) });
        c._listeners.push(pl);
        c._listeners.push(dl);
        AImageReader_setImageListener(c.preview, &mut *c._listeners[0]);
        AImageReader_setImageListener(c.decoder, &mut *c._listeners[1]);

        ok(ACaptureSessionOutputContainer_create(&mut c.container), "outputs")?;
        ok(ACameraDevice_createCaptureRequest(c.device, ACameraDevice_request_template::TEMPLATE_PREVIEW, &mut c.request), "request")?;
        for reader in [c.preview, c.decoder] {
            let mut window: *mut ANativeWindow = ptr::null_mut();
            AImageReader_getWindow(reader, &mut window);
            let mut s = Stream { output: ptr::null_mut(), target: ptr::null_mut() };
            ok(ACaptureSessionOutput_create(window, &mut s.output), "output")?;
            ok(ACaptureSessionOutputContainer_add(c.container, s.output), "add output")?;
            ok(ACameraOutputTarget_create(window, &mut s.target), "target")?;
            ok(ACaptureRequest_addTarget(c.request, s.target), "add target")?;
            c.streams.push(s);
        }
        // keep refocusing (a phone held close to a screen); not every camera has autofocus
        let af: u8 = 4; // ACAMERA_CONTROL_AF_MODE_CONTINUOUS_PICTURE
        ACaptureRequest_setEntry_u8(c.request, acamera_metadata_tag::ACAMERA_CONTROL_AF_MODE.0, 1, &af);
        if ev != 0 {
            ACaptureRequest_setEntry_i32(c.request, acamera_metadata_tag::ACAMERA_CONTROL_AE_EXPOSURE_COMPENSATION.0, 1, &ev);
        }
        ok(ACameraDevice_createCaptureSession(c.device, c.container, &*c._ses_cb, &mut c.session), "session")?;
        let mut req = c.request;
        ok(ACameraCaptureSession_setRepeatingRequest(c.session, ptr::null_mut(), 1, &mut req, ptr::null_mut()), "start")?;
        Ok((c, orientation))
    }
}

impl Drop for Camera {
    fn drop(&mut self) {
        unsafe {
            if !self.session.is_null() {
                ACameraCaptureSession_stopRepeating(self.session);
                ACameraCaptureSession_close(self.session);
            }
            if !self.device.is_null() {
                ACameraDevice_close(self.device);
            }
            if !self.request.is_null() {
                ACaptureRequest_free(self.request);
            }
            for s in &self.streams {
                if !s.target.is_null() {
                    ACameraOutputTarget_free(s.target);
                }
                if !s.output.is_null() {
                    ACaptureSessionOutput_free(s.output);
                }
            }
            if !self.container.is_null() {
                ACaptureSessionOutputContainer_free(self.container);
            }
            for r in [self.preview, self.decoder] {
                if !r.is_null() {
                    AImageReader_delete(r);
                }
            }
            ACameraManager_delete(self.mgr);
        }
    }
}
