//! "Share account": a `lumen://login?d=...` link (base64url JSON) shown as a QR code, so another
//! Lumen (phone / TV, later) can sign in by scanning it. The same link format is read back by `parse`.

use base64::Engine;
use serde::{Deserialize, Serialize};
use slint::{Image, Rgba8Pixel, SharedPixelBuffer};

#[derive(Serialize, Deserialize, Default, Debug, PartialEq)]
#[serde(default)]
pub struct Payload {
    pub v: u32,
    pub server: String,
    pub user: String,
    pub pass: String,
    pub os_key: String,
    pub subdl_key: String,
    pub langs: Vec<String>,
    /// favourite category ids per tab ("live" | "movies" | "series")
    pub fav_cats: std::collections::BTreeMap<String, Vec<String>>,
    /// My list as "kind:id" keys (e.g. "live:123", "movie:45", "series:6")
    pub favs: Vec<String>,
}

pub fn link(p: &Payload) -> String {
    let json = serde_json::to_vec(p).unwrap_or_default();
    format!("lumen://login?d={}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(json))
}

#[allow(dead_code)] // used by the "Sign in with QR" side (phone / TV apps)
pub fn parse(link: &str) -> Option<Payload> {
    let d = link.trim().strip_prefix("lumen://login?d=")?;
    let bytes = base64::engine::general_purpose::URL_SAFE_NO_PAD.decode(d).ok()?;
    serde_json::from_slice(&bytes).ok()
}

/// QR code as an image: black modules on white, 4-module quiet zone.
pub fn qr_image(text: &str, module_px: u32) -> Option<Image> {
    let code = qrcode::QrCode::with_error_correction_level(text.as_bytes(), qrcode::EcLevel::M).ok()?;
    let n = code.width() as u32;
    let quiet = 4;
    let size = (n + 2 * quiet) * module_px;
    let mut buf = SharedPixelBuffer::<Rgba8Pixel>::new(size, size);
    let colors = code.to_colors();
    let px = buf.make_mut_slice();
    for y in 0..size {
        for x in 0..size {
            let (mx, my) = (x / module_px, y / module_px);
            let dark = mx >= quiet && my >= quiet && mx < n + quiet && my < n + quiet
                && colors[((my - quiet) * n + (mx - quiet)) as usize] == qrcode::Color::Dark;
            let c = if dark { 0 } else { 255 };
            px[(y * size + x) as usize] = Rgba8Pixel { r: c, g: c, b: c, a: 255 };
        }
    }
    Some(Image::from_rgba8(buf))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn roundtrip() {
        let p = Payload { v: 1, server: "http://example.com:8080".into(), user: "me".into(), pass: "p@ss&word".into(), langs: vec!["pt-PT".into()], ..Default::default() };
        let l = link(&p);
        assert!(l.starts_with("lumen://login?d="));
        assert_eq!(parse(&l), Some(p));
        assert!(parse("lumen://login?d=@@@").is_none());
        // links made before favourites were added still parse
        let old = format!("lumen://login?d={}", base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(r#"{"v":1,"server":"s","user":"u","pass":"p","os_key":"","subdl_key":"","langs":[]}"#));
        assert_eq!(parse(&old).map(|p| p.user), Some("u".into()));
    }
}

#[cfg(test)]
mod qr_tests {
    #[test]
    fn makes_image() {
        let p = super::Payload { v: 1, server: "http://example.com:8080".into(), user: "u".repeat(10), pass: "p".repeat(10),
            os_key: "k".repeat(32), subdl_key: "s".repeat(40), langs: vec!["pt-PT".into(), "pt-BR".into(), "en".into()],
            fav_cats: ["live", "movies", "series"].iter().map(|t| (t.to_string(), (100..110).map(|i| i.to_string()).collect())).collect(),
            favs: (0..60).map(|i| format!("movie:{}", 100000 + i)).collect() };
        let l = super::link(&p);
        assert!(super::qr_image(&l, 6).is_some(), "len {}", l.len());
    }
}
