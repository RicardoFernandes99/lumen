//! "Sign in with QR" on Android: the back camera through the NDK Camera2 API at 1280x720 with
//! continuous autofocus. Each frame becomes a half-size colour preview and a half-size grey
//! image that rqrr decodes.
use ndk_sys::*;
use std::ffi::{c_void, CStr};
use std::ptr;

/// capture size; frames are handed on at half this size
const W: usize = 1280;
const H: usize = 720;

/// Gets every frame as (grey, colour RGBA, width, height), on the camera thread.
pub type OnFrame = Box<dyn Fn(&[u8], &[u8], usize, usize) + Send + Sync>;

#[link(name = "camera2ndk")]
extern "C" {}

pub struct Scanner {
    _cam: Camera,
}

impl Scanner {
    /// Back camera feeding `on_frame` until dropped. Also returns the sensor orientation in
    /// degrees, for rotating the preview.
    pub fn start(on_frame: OnFrame) -> Result<(Self, i32), String> {
        let (cam, orientation) = unsafe { Camera::open(on_frame)? };
        Ok((Scanner { _cam: cam }, orientation))
    }
}

/// First `lumen://login` link found in a greyscale frame.
pub fn decode(gray: &[u8], w: usize, h: usize) -> Option<String> {
    let mut img = rqrr::PreparedImage::prepare_from_greyscale(w, h, |x, y| gray[y * w + x]);
    img.detect_grids().into_iter().find_map(|g| g.decode().ok().map(|(_, s)| s)).filter(|s| s.starts_with("lumen://login"))
}

struct Camera {
    mgr: *mut ACameraManager,
    device: *mut ACameraDevice,
    reader: *mut AImageReader,
    container: *mut ACaptureSessionOutputContainer,
    output: *mut ACaptureSessionOutput,
    target: *mut ACameraOutputTarget,
    request: *mut ACaptureRequest,
    session: *mut ACameraCaptureSession,
    // kept alive for the C callbacks
    _ctx: Box<OnFrame>,
    _dev_cb: Box<ACameraDevice_StateCallbacks>,
    _ses_cb: Box<ACameraCaptureSession_stateCallbacks>,
    _listener: Box<AImageReader_ImageListener>,
}

unsafe extern "C" fn on_image(ctx: *mut c_void, reader: *mut AImageReader) {
    let mut img: *mut AImage = ptr::null_mut();
    if AImageReader_acquireLatestImage(reader, &mut img).0 != 0 || img.is_null() {
        return;
    }
    let plane = |i: i32| {
        let (mut data, mut len, mut row, mut px) = (ptr::null_mut::<u8>(), 0, 0, 1);
        let ok = AImage_getPlaneData(img, i, &mut data, &mut len).0 == 0
            && AImage_getPlaneRowStride(img, i, &mut row).0 == 0
            && (i == 0 || AImage_getPlanePixelStride(img, i, &mut px).0 == 0);
        ok.then(|| (std::slice::from_raw_parts(data, len as usize), row as usize, px as usize))
    };
    if let (Some((y, ys, _)), Some((u, us, up)), Some((v, vs, vp))) = (plane(0), plane(1), plane(2)) {
        // half size: one output pixel per 2x2 luma block, which is exactly one chroma sample
        let (w, h) = (W / 2, H / 2);
        let mut gray = vec![0u8; w * h];
        let mut rgba = vec![0u8; w * h * 4];
        for oy in 0..h {
            for ox in 0..w {
                let l = *y.get(oy * 2 * ys + ox * 2).unwrap_or(&0) as f32;
                let cb = *u.get(oy * us + ox * up).unwrap_or(&128) as f32 - 128.0;
                let cr = *v.get(oy * vs + ox * vp).unwrap_or(&128) as f32 - 128.0;
                let i = oy * w + ox;
                gray[i] = l as u8;
                rgba[i * 4] = (l + 1.402 * cr).clamp(0.0, 255.0) as u8;
                rgba[i * 4 + 1] = (l - 0.344 * cb - 0.714 * cr).clamp(0.0, 255.0) as u8;
                rgba[i * 4 + 2] = (l + 1.772 * cb).clamp(0.0, 255.0) as u8;
                rgba[i * 4 + 3] = 255;
            }
        }
        (*(ctx as *const OnFrame))(&gray, &rgba, w, h);
    }
    AImage_delete(img);
}

unsafe extern "C" fn on_disconnected(_: *mut c_void, _: *mut ACameraDevice) {}
unsafe extern "C" fn on_error(_: *mut c_void, _: *mut ACameraDevice, _: i32) {}
unsafe extern "C" fn on_session(_: *mut c_void, _: *mut ACameraCaptureSession) {}

fn ok(s: camera_status_t, what: &str) -> Result<(), String> {
    if s.0 == 0 { Ok(()) } else { Err(format!("camera: {what} failed ({})", s.0)) }
}

impl Camera {
    unsafe fn open(on_frame: OnFrame) -> Result<(Self, i32), String> {
        let mut c = Camera {
            mgr: ACameraManager_create(),
            device: ptr::null_mut(),
            reader: ptr::null_mut(),
            container: ptr::null_mut(),
            output: ptr::null_mut(),
            target: ptr::null_mut(),
            request: ptr::null_mut(),
            session: ptr::null_mut(),
            _ctx: Box::new(on_frame),
            _dev_cb: Box::new(ACameraDevice_StateCallbacks { context: ptr::null_mut(), onDisconnected: Some(on_disconnected), onError: Some(on_error) }),
            _ses_cb: Box::new(ACameraCaptureSession_stateCallbacks { context: ptr::null_mut(), onClosed: Some(on_session), onReady: Some(on_session), onActive: Some(on_session) }),
            _listener: Box::new(AImageReader_ImageListener { context: ptr::null_mut(), onImageAvailable: Some(on_image) }),
        };
        // pick the back camera (else the first one)
        let mut ids: *mut ACameraIdList = ptr::null_mut();
        ok(ACameraManager_getCameraIdList(c.mgr, &mut ids), "list")?;
        let list = std::slice::from_raw_parts((*ids).cameraIds, (*ids).numCameras.max(0) as usize);
        let (mut chosen, mut orientation) = (None, 90);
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
            }
            ACameraMetadata_free(meta);
            if back {
                break;
            }
        }
        ACameraManager_deleteCameraIdList(ids);
        let id = chosen.ok_or("No camera on this device")?;

        ok(ACameraManager_openCamera(c.mgr, id.as_ptr(), &mut *c._dev_cb, &mut c.device), "open")?;
        if AImageReader_new(W as i32, H as i32, AIMAGE_FORMATS::AIMAGE_FORMAT_YUV_420_888.0 as i32, 2, &mut c.reader).0 != 0 {
            return Err("camera: image reader failed".into());
        }
        c._listener.context = &*c._ctx as *const OnFrame as *mut c_void;
        AImageReader_setImageListener(c.reader, &mut *c._listener);
        let mut window: *mut ANativeWindow = ptr::null_mut();
        AImageReader_getWindow(c.reader, &mut window);

        ok(ACaptureSessionOutputContainer_create(&mut c.container), "outputs")?;
        ok(ACaptureSessionOutput_create(window, &mut c.output), "output")?;
        ok(ACaptureSessionOutputContainer_add(c.container, c.output), "add output")?;
        ok(ACameraOutputTarget_create(window, &mut c.target), "target")?;
        ok(ACameraDevice_createCaptureRequest(c.device, ACameraDevice_request_template::TEMPLATE_PREVIEW, &mut c.request), "request")?;
        ok(ACaptureRequest_addTarget(c.request, c.target), "add target")?;
        // keep refocusing (a phone held close to a screen); not every camera has autofocus
        let af: u8 = 4; // ACAMERA_CONTROL_AF_MODE_CONTINUOUS_PICTURE
        ACaptureRequest_setEntry_u8(c.request, acamera_metadata_tag::ACAMERA_CONTROL_AF_MODE.0, 1, &af);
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
            if !self.target.is_null() {
                ACameraOutputTarget_free(self.target);
            }
            if !self.output.is_null() {
                ACaptureSessionOutput_free(self.output);
            }
            if !self.container.is_null() {
                ACaptureSessionOutputContainer_free(self.container);
            }
            if !self.reader.is_null() {
                AImageReader_delete(self.reader);
            }
            ACameraManager_delete(self.mgr);
        }
    }
}
