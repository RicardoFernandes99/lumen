//! Poster / logo loader: downloads in background workers, caches files on disk
//! (%LOCALAPPDATA%\lumen\img), decodes to small thumbnails and hands them to the UI thread.

use slint::{Image, Rgba8Pixel, SharedPixelBuffer};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::Duration;

const WORKERS: usize = 6;
const MAX_QUEUE: usize = 240;
const THUMB_W: u32 = 300;
const THUMB_H: u32 = 450;
/// Keys starting with this load a large version (hero backdrops) instead of a thumbnail.
pub const BIG: &str = "big:";
const BIG_W: u32 = 1280;
const BIG_H: u32 = 720;
const RETRY: Duration = Duration::from_secs(30);

enum Slot {
    Pending,
    Ready(Image),
    /// failed at this time: asked again it is retried after `RETRY` (network blips, rate limits)
    Failed(std::time::Instant),
}

thread_local! {
    static CACHE: RefCell<HashMap<String, Slot>> = RefCell::new(HashMap::new());
    static ON_LOADED: RefCell<Option<Box<dyn Fn(&str, &Image)>>> = const { RefCell::new(None) };
}

struct Queue {
    jobs: Mutex<Vec<String>>,
    cv: Condvar,
}

static QUEUE: OnceLock<Arc<Queue>> = OnceLock::new();

fn cache_dir() -> PathBuf {
    let d = dirs::data_local_dir().unwrap_or_else(std::env::temp_dir).join("lumen").join("img");
    let _ = std::fs::create_dir_all(&d);
    d
}

fn fnv(s: &str) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    h
}

/// Start the workers. `on_loaded` runs on the UI thread whenever an image becomes ready.
pub fn init(on_loaded: impl Fn(&str, &Image) + 'static) {
    ON_LOADED.with(|c| *c.borrow_mut() = Some(Box::new(on_loaded)));
    let q = QUEUE.get_or_init(|| Arc::new(Queue { jobs: Mutex::new(Vec::new()), cv: Condvar::new() })).clone();
    let dir = cache_dir();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(15)))
        .http_status_as_error(true)
        .build()
        .into();
    for _ in 0..WORKERS {
        let (q, dir, agent) = (q.clone(), dir.clone(), agent.clone());
        std::thread::spawn(move || loop {
            let url = {
                let mut jobs = q.jobs.lock().unwrap();
                while jobs.is_empty() {
                    jobs = q.cv.wait(jobs).unwrap();
                }
                jobs.pop().unwrap() // newest first: what the user is looking at now
            };
            let buf = fetch(&agent, &dir, &url);
            let _ = slint::invoke_from_event_loop(move || finish(url, buf));
        });
    }
}

fn fetch(agent: &ureq::Agent, dir: &PathBuf, key: &str) -> Option<SharedPixelBuffer<Rgba8Pixel>> {
    let (url, (tw, th)) = match key.strip_prefix(BIG) {
        Some(u) => (u, (BIG_W, BIG_H)),
        None => (key, (THUMB_W, THUMB_H)),
    };
    let path = dir.join(format!("{:016x}", fnv(url)));
    let bytes = match std::fs::read(&path) {
        Ok(b) if !b.is_empty() => b,
        _ => {
            let mut resp = agent.get(url).call().ok()?;
            let b = resp.body_mut().with_config().limit(8 * 1024 * 1024).read_to_vec().ok()?;
            let _ = std::fs::write(&path, &b);
            b
        }
    };
    let img = image::load_from_memory(&bytes).ok()?;
    let img = if img.width() > tw || img.height() > th { img.thumbnail(tw, th) } else { img };
    let mut rgba = img.to_rgba8();
    if !key.starts_with(BIG) {
        round_corners(&mut rgba);
    }
    Some(SharedPixelBuffer::clone_from_slice(rgba.as_raw(), rgba.width(), rgba.height()))
}

/// Bake rounded corners into a thumbnail, so cards can show it without a rounded clip
/// (femtovg draws every rounded clip into an offscreen layer each frame: slow with a full grid).
/// Radius ≈ 7% of the width, matching the cards' 12px corners at their usual size.
fn round_corners(img: &mut image::RgbaImage) {
    let (w, h) = img.dimensions();
    let r = (w as f32 * 0.07).max(2.0);
    if (w as f32) < 2.0 * r || (h as f32) < 2.0 * r {
        return;
    }
    let ri = r.ceil() as u32;
    for y in 0..ri {
        for x in 0..ri {
            // distance from the corner circle's centre, sampled at the pixel centre
            let (dx, dy) = (r - (x as f32 + 0.5), r - (y as f32 + 0.5));
            let cover = (r + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
            if cover >= 1.0 {
                continue;
            }
            for (px, py) in [(x, y), (w - 1 - x, y), (x, h - 1 - y), (w - 1 - x, h - 1 - y)] {
                let p = img.get_pixel_mut(px, py);
                p[3] = (p[3] as f32 * cover) as u8;
            }
        }
    }
}

fn finish(url: String, buf: Option<SharedPixelBuffer<Rgba8Pixel>>) {
    let img = buf.map(Image::from_rgba8);
    CACHE.with(|c| {
        c.borrow_mut().insert(url.clone(), match &img {
            Some(i) => Slot::Ready(i.clone()),
            None => Slot::Failed(std::time::Instant::now()),
        })
    });
    if let Some(img) = img {
        ON_LOADED.with(|f| {
            if let Some(f) = &*f.borrow() {
                f(&url, &img)
            }
        });
    }
}

/// Cached image, or None (and queue a download if not tried yet). UI thread only.
pub fn get(url: &str) -> Option<Image> {
    request(url, false)
}

/// Load an image ahead of time (posters just below the screen, the first screen of a tab).
/// Low priority: queued behind everything already asked for, and skipped when the queue is full.
pub fn prefetch(url: &str) {
    request(url, true);
}

fn request(url: &str, low: bool) -> Option<Image> {
    let raw = url.strip_prefix(BIG).unwrap_or(url);
    if !(raw.starts_with("http://") || raw.starts_with("https://")) {
        return None;
    }
    let queue = CACHE.with(|c| {
        let mut c = c.borrow_mut();
        match c.get(url) {
            Some(Slot::Ready(i)) => Err(Some(i.clone())),
            Some(Slot::Failed(t)) if t.elapsed() >= RETRY => {
                c.insert(url.to_string(), Slot::Pending);
                Ok(())
            }
            Some(_) => Err(None),
            None if low && QUEUE.get().map(|q| q.jobs.lock().unwrap().len() >= MAX_QUEUE).unwrap_or(true) => Err(None),
            None => {
                c.insert(url.to_string(), Slot::Pending);
                Ok(())
            }
        }
    });
    match queue {
        Err(r) => r,
        Ok(()) => {
            if let Some(q) = QUEUE.get() {
                let mut jobs = q.jobs.lock().unwrap();
                if low {
                    jobs.insert(0, url.to_string()); // workers pop from the end: this goes last
                } else {
                    jobs.push(url.to_string());
                }
                if jobs.len() > MAX_QUEUE {
                    // forget the oldest requests (scrolled past); they can be requested again
                    let excess = jobs.len() - MAX_QUEUE;
                    let dropped: Vec<String> = jobs.drain(..excess).collect();
                    CACHE.with(|c| {
                        let mut c = c.borrow_mut();
                        for u in dropped {
                            c.remove(&u);
                        }
                    });
                }
                q.cv.notify_one();
            }
            None
        }
    }
}

/// Cached image without queueing a download. UI thread only.
pub fn peek(url: &str) -> Option<Image> {
    CACHE.with(|c| match c.borrow().get(url) {
        Some(Slot::Ready(i)) => Some(i.clone()),
        _ => None,
    })
}
