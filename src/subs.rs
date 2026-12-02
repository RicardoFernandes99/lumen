//! Subtitle search & download: OpenSubtitles.com and SubDL.
//! Language codes are mapped per provider (pt-PT/pt-BR vs PT/BR_PT), archives
//! are unpacked and legacy encodings (cp1252, latin1, ...) are converted to UTF-8.

use crate::config::{lang, lang_from_provider, subs_dir};
use regex::Regex;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::io::{Cursor, Read};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

const OS_API: &str = "https://api.opensubtitles.com/api/v1";
const UA: &str = "ferrotv v0.1";

#[derive(Clone, Debug, Default)]
pub struct Query {
    pub title: String,
    pub year: Option<i32>,
    pub tmdb: Option<String>,
    /// Season/episode for series (both > 0).
    pub season: i32,
    pub episode: i32,
    pub langs: Vec<String>,
}

impl Query {
    pub fn is_episode(&self) -> bool {
        self.season > 0 && self.episode > 0
    }
}

#[derive(Clone, Debug)]
pub struct SubResult {
    pub provider: &'static str,
    pub lang: String,
    pub release: String,
    pub downloads: i64,
    pub hearing_impaired: bool,
    /// OpenSubtitles file_id or SubDL download path.
    pub handle: String,
}

fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(30)))
        .user_agent(UA)
        .build()
        .into()
}

/// "NF - Johnny English Strikes Again (2018) (US)" -> ("Johnny English Strikes Again", Some(2018))
pub fn clean_title(raw: &str) -> (String, Option<i32>) {
    static PREFIX: OnceLock<Regex> = OnceLock::new();
    static BRACKETS: OnceLock<Regex> = OnceLock::new();
    static YEAR: OnceLock<Regex> = OnceLock::new();
    static SXE: OnceLock<Regex> = OnceLock::new();
    let prefix = PREFIX.get_or_init(|| Regex::new(r"^\s*(?:[\[|(]?[A-Z0-9]{2,4}[\]|)]?\s*[-:|]\s*)+").unwrap());
    let brackets = BRACKETS.get_or_init(|| Regex::new(r"\[[^\]]*\]|\((?:US|UK|MULTI|4K|HD|FHD|SD|VOSTFR|DUB|SUB)[^)]*\)").unwrap());
    let year_re = YEAR.get_or_init(|| Regex::new(r"[(\s.](19\d\d|20\d\d)\)?\s*$").unwrap());
    let sxe = SXE.get_or_init(|| Regex::new(r"(?i)\bS\d{1,2}\s*E\d{1,3}\b.*$").unwrap());

    let mut t = prefix.replace(raw, "").to_string();
    t = sxe.replace(&t, "").to_string();
    t = brackets.replace_all(&t, "").to_string();
    let mut year = None;
    // repeated because some titles end with "(2018) (US)"
    for _ in 0..2 {
        let trimmed = t.trim().to_string();
        if let Some(c) = year_re.captures(&trimmed) {
            year = c[1].parse().ok();
            t = trimmed[..c.get(0).unwrap().start()].to_string();
        } else {
            t = trimmed;
        }
    }
    let t = t.trim().trim_end_matches(['-', ':', '|']).trim().to_string();
    (t, year)
}

// ---------------------------------------------------------------- OpenSubtitles

pub fn search_opensubtitles(key: &str, q: &Query) -> Result<Vec<SubResult>, String> {
    if key.trim().is_empty() {
        return Err("OpenSubtitles: no API key (Settings)".into());
    }
    let mut codes: Vec<&str> = q.langs.iter().filter_map(|c| lang(c)).map(|l| l.opensubtitles).collect();
    codes.sort();
    codes.dedup();
    if codes.is_empty() {
        return Ok(vec![]);
    }
    // The API wants lowercase, alphabetically sorted parameters.
    let mut p: BTreeMap<&str, String> = BTreeMap::new();
    p.insert("languages", codes.join(","));
    match (&q.tmdb, q.is_episode()) {
        (Some(t), true) => {
            p.insert("parent_tmdb_id", t.clone());
        }
        (Some(t), false) => {
            p.insert("tmdb_id", t.clone());
        }
        (None, _) => {
            p.insert("query", q.title.to_lowercase());
            if let (Some(y), false) = (q.year, q.is_episode()) {
                p.insert("year", y.to_string());
            }
        }
    }
    if q.is_episode() {
        p.insert("season_number", q.season.to_string());
        p.insert("episode_number", q.episode.to_string());
    }
    let qs: Vec<String> = p.iter().map(|(k, v)| format!("{k}={}", urlenc(v))).collect();
    let url = format!("{OS_API}/subtitles?{}", qs.join("&"));
    let mut resp = agent()
        .get(&url)
        .header("Api-Key", key.trim())
        .header("Accept", "application/json")
        .call()
        .map_err(|e| format!("OpenSubtitles: {}", nice_err(e)))?;
    let v: Value = resp.body_mut().read_json().map_err(|e| format!("OpenSubtitles: {e}"))?;
    let mut out = Vec::new();
    // Title searches are fuzzy ("Johnny English" also returns "Air Strike"):
    // keep only results whose film/show title matches what we asked for.
    let wanted = norm_title(&q.title);
    for d in v["data"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let a = &d["attributes"];
        if q.tmdb.is_none() && !wanted.is_empty() {
            let fd = &a["feature_details"];
            let ft = fd["parent_title"].as_str().filter(|s| !s.is_empty()).or(fd["title"].as_str()).unwrap_or("");
            let got = norm_title(ft);
            let close = got.contains(&wanted) || (wanted.contains(&got) && got.len() * 10 >= wanted.len() * 6);
            if !got.is_empty() && !close {
                continue;
            }
        }
        let Some(file_id) = a["files"].get(0).and_then(|f| f["file_id"].as_i64()) else { continue };
        let mut release = a["release"].as_str().unwrap_or("").to_string();
        if release.is_empty() {
            release = a["files"][0]["file_name"].as_str().unwrap_or("subtitle").to_string();
        }
        out.push(SubResult {
            provider: "OpenSubtitles",
            lang: lang_from_provider(a["language"].as_str().unwrap_or("")),
            release,
            downloads: a["download_count"].as_i64().unwrap_or(0),
            hearing_impaired: a["hearing_impaired"].as_bool().unwrap_or(false),
            handle: file_id.to_string(),
        });
    }
    Ok(out)
}

fn download_opensubtitles(key: &str, file_id: &str) -> Result<(String, Vec<u8>), String> {
    let id: i64 = file_id.parse().map_err(|_| "bad file id")?;
    let ag = agent();
    let mut resp = ag
        .post(&format!("{OS_API}/download"))
        .header("Api-Key", key.trim())
        .header("Accept", "application/json")
        .send_json(json!({ "file_id": id }))
        .map_err(|e| format!("OpenSubtitles download: {}", nice_err(e)))?;
    let v: Value = resp.body_mut().read_json().map_err(|e| e.to_string())?;
    let link = v["link"].as_str().ok_or_else(|| {
        format!("OpenSubtitles: {}", v["message"].as_str().unwrap_or("download refused"))
    })?;
    let name = v["file_name"].as_str().unwrap_or("subtitle.srt").to_string();
    let mut r = ag.get(link).call().map_err(|e| e.to_string())?;
    let bytes = r.body_mut().with_config().limit(50 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())?;
    Ok((name, bytes))
}

// ---------------------------------------------------------------- SubDL

pub fn search_subdl(key: &str, q: &Query) -> Result<Vec<SubResult>, String> {
    if key.trim().is_empty() {
        return Err("SubDL: no API key (Settings)".into());
    }
    let mut codes: Vec<&str> = q.langs.iter().filter_map(|c| lang(c)).map(|l| l.subdl).collect();
    codes.dedup();
    if codes.is_empty() {
        return Ok(vec![]);
    }
    let mut url = format!(
        "https://api.subdl.com/api/v1/subtitles?api_key={}&subs_per_page=30&languages={}&type={}",
        urlenc(key.trim()),
        codes.join(","),
        if q.is_episode() { "tv" } else { "movie" }
    );
    match &q.tmdb {
        Some(t) => url.push_str(&format!("&tmdb_id={t}")),
        None => {
            url.push_str(&format!("&film_name={}", urlenc(&q.title)));
            if let (Some(y), false) = (q.year, q.is_episode()) {
                url.push_str(&format!("&year={y}"));
            }
        }
    }
    if q.is_episode() {
        url.push_str(&format!("&season_number={}&episode_number={}", q.season, q.episode));
    }
    let mut resp = agent().get(&url).call().map_err(|e| format!("SubDL: {}", nice_err(e)))?;
    let v: Value = resp.body_mut().read_json().map_err(|e| format!("SubDL: {e}"))?;
    if v["status"].as_bool() == Some(false) {
        let msg = v["error"].as_str().unwrap_or("");
        // "can't find movie or tv" just means no results
        if msg.to_lowercase().contains("find") || msg.is_empty() {
            return Ok(vec![]);
        }
        return Err(format!("SubDL: {msg}"));
    }
    let mut out = Vec::new();
    for sub in v["subtitles"].as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
        let Some(path) = sub["url"].as_str() else { continue };
        let release = sub["release_name"].as_str().or(sub["name"].as_str()).unwrap_or("subtitle").to_string();
        out.push(SubResult {
            provider: "SubDL",
            lang: lang_from_provider(sub["language"].as_str().or(sub["lang"].as_str()).unwrap_or("")),
            release,
            downloads: 0,
            hearing_impaired: sub["hi"].as_bool().unwrap_or(false),
            handle: path.to_string(),
        });
    }
    Ok(out)
}

fn download_subdl(path: &str) -> Result<(String, Vec<u8>), String> {
    let url = if path.starts_with("http") { path.to_string() } else { format!("https://dl.subdl.com{path}") };
    let mut r = agent().get(&url).call().map_err(|e| format!("SubDL download: {}", nice_err(e)))?;
    let bytes = r.body_mut().with_config().limit(50 * 1024 * 1024).read_to_vec().map_err(|e| e.to_string())?;
    let name = path.rsplit('/').next().unwrap_or("subtitle.zip").to_string();
    Ok((name, bytes))
}

// ---------------------------------------------------------------- common

/// Search every provider that has a key. Returns results (sorted by the
/// user's language priority) and a list of per-provider errors.
pub fn search_all(os_key: &str, subdl_key: &str, q: &Query) -> (Vec<SubResult>, Vec<String>) {
    let (os_key, subdl_key) = (os_key.to_string(), subdl_key.to_string());
    let (q1, q2) = (q.clone(), q.clone());
    let h1 = std::thread::spawn(move || {
        if os_key.trim().is_empty() { Ok(vec![]) } else { search_opensubtitles(&os_key, &q1) }
    });
    let h2 = std::thread::spawn(move || {
        if subdl_key.trim().is_empty() { Ok(vec![]) } else { search_subdl(&subdl_key, &q2) }
    });
    let mut results = Vec::new();
    let mut errors = Vec::new();
    for h in [h1, h2] {
        match h.join().unwrap_or_else(|_| Err("search crashed".into())) {
            Ok(mut r) => results.append(&mut r),
            Err(e) => errors.push(e),
        }
    }
    let prio = |l: &str| q.langs.iter().position(|c| c.eq_ignore_ascii_case(l)).unwrap_or(99);
    results.sort_by(|a, b| {
        prio(&a.lang)
            .cmp(&prio(&b.lang))
            .then(a.hearing_impaired.cmp(&b.hearing_impaired))
            .then(b.downloads.cmp(&a.downloads))
    });
    (results, errors)
}

/// Download a result, unpack it if needed, convert to UTF-8 and save it.
/// Returns the path of the ready-to-load subtitle file.
pub fn fetch(os_key: &str, r: &SubResult, q: &Query) -> Result<PathBuf, String> {
    let (name, bytes) = match r.provider {
        "OpenSubtitles" => download_opensubtitles(os_key, &r.handle)?,
        _ => download_subdl(&r.handle)?,
    };
    let (inner_name, data) = if bytes.starts_with(b"PK\x03\x04") {
        extract_from_zip(&bytes, q)?
    } else {
        (name, bytes)
    };
    let ext = inner_name.rsplit('.').next().unwrap_or("srt").to_lowercase();
    let ext = if ["srt", "ass", "ssa", "vtt", "sub"].contains(&ext.as_str()) { ext } else { "srt".into() };
    let text = to_utf8(&data, &r.lang);
    let base: String = format!("{} {}", q.title, if q.is_episode() { format!("S{:02}E{:02}", q.season, q.episode) } else { String::new() })
        .chars()
        .map(|c| if c.is_alphanumeric() || c == ' ' || c == '-' { c } else { '_' })
        .collect();
    let path = subs_dir().join(format!("{}.{}.{}.{}", base.trim(), r.lang, r.provider.to_lowercase(), ext));
    std::fs::write(&path, text.as_bytes()).map_err(|e| format!("could not save subtitle: {e}"))?;
    Ok(path)
}

/// Pick the right subtitle file out of a zip (matching SxxEyy for episodes).
pub fn extract_from_zip(bytes: &[u8], q: &Query) -> Result<(String, Vec<u8>), String> {
    let mut zip = zip::ZipArchive::new(Cursor::new(bytes)).map_err(|e| format!("bad archive: {e}"))?;
    let tag = Regex::new(&format!(r"(?i)s0*{}[ ._-]*e0*{}\b|\b0*{}x0*{}\b", q.season, q.episode, q.season, q.episode)).unwrap();
    let mut best: Option<(i32, u64, usize, String)> = None; // (score, size, index, name)
    for i in 0..zip.len() {
        let f = zip.by_index(i).map_err(|e| e.to_string())?;
        if f.is_dir() {
            continue;
        }
        let name = f.name().map(|n| n.to_string()).unwrap_or_default();
        let low = name.to_lowercase();
        let ext_score = if low.ends_with(".srt") {
            3
        } else if low.ends_with(".ass") || low.ends_with(".ssa") {
            2
        } else if low.ends_with(".vtt") || low.ends_with(".sub") {
            1
        } else {
            continue;
        };
        let ep_score = if q.is_episode() && tag.is_match(&low) { 10 } else { 0 };
        let score = ep_score + ext_score;
        let size = f.size();
        if best.as_ref().map(|b| (score, size) > (b.0, b.1)).unwrap_or(true) {
            best = Some((score, size, i, name));
        }
    }
    let (_, _, idx, name) = best.ok_or("archive has no subtitle file")?;
    let mut f = zip.by_index(idx).map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    f.read_to_end(&mut data).map_err(|e| format!("could not extract: {e}"))?;
    let short = name.rsplit(['/', '\\']).next().unwrap_or(&name).to_string();
    Ok((short, data))
}

/// Decode subtitle bytes (UTF-8/UTF-16 with BOM, or a guessed legacy codepage) to UTF-8.
pub fn to_utf8(data: &[u8], lang_code: &str) -> String {
    if let Some((enc, bom_len)) = encoding_rs::Encoding::for_bom(data) {
        let (s, _, _) = enc.decode(&data[bom_len..]);
        return s.into_owned();
    }
    if let Ok(s) = std::str::from_utf8(data) {
        return s.to_string();
    }
    let mut det = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
    det.feed(data, true);
    let tld: Option<&[u8]> = match lang_code {
        "pt-PT" => Some(b"pt"),
        "pt-BR" => Some(b"br"),
        "ru" => Some(b"ru"),
        "el" => Some(b"gr"),
        "tr" => Some(b"tr"),
        "pl" | "ro" => Some(b"pl"),
        "ar" => Some(b"sa"),
        _ => None,
    };
    let enc = det.guess(tld, chardetng::Utf8Detection::Allow);
    let (s, _, _) = enc.decode(data);
    s.into_owned()
}

/// Lowercase letters/digits only, for loose title comparison.
fn norm_title(t: &str) -> String {
    t.chars().filter(|c| c.is_alphanumeric()).flat_map(|c| c.to_lowercase()).collect()
}

fn urlenc(x: &str) -> String {
    let mut o = String::new();
    for b in x.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' | b',' => o.push(b as char),
            b' ' => o.push_str("%20"),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

fn nice_err(e: ureq::Error) -> String {
    match e {
        ureq::Error::StatusCode(401) | ureq::Error::StatusCode(403) => "API key refused".into(),
        ureq::Error::StatusCode(406) => "daily download limit reached".into(),
        ureq::Error::StatusCode(429) => "too many requests, wait a moment".into(),
        ureq::Error::StatusCode(c) => format!("HTTP {c}"),
        other => other.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn titles() {
        assert_eq!(clean_title("NF - Johnny English Strikes Again (2018)"), ("Johnny English Strikes Again".into(), Some(2018)));
        assert_eq!(clean_title("EN - Dexter: Resurrection (2025) (US)"), ("Dexter: Resurrection".into(), Some(2025)));
        assert_eq!(clean_title("Inception"), ("Inception".into(), None));
        assert_eq!(clean_title("|PT| Casa de Papel S01E02"), ("Casa de Papel".into(), None));
    }

    #[test]
    fn cp1252_portuguese() {
        let bytes = encoding_rs::WINDOWS_1252.encode("Não há ação aqui, coração.").0.into_owned();
        assert_eq!(to_utf8(&bytes, "pt-PT"), "Não há ação aqui, coração.");
    }
}
