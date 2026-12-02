//! Xtream Codes "player_api.php" client.

use crate::config::Account;
use serde_json::Value;
use std::time::Duration;

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(40)))
        .user_agent("ferrotv/0.1")
        .build()
        .into()
}

pub fn get_json(agent: &ureq::Agent, url: &str) -> Result<Value, String> {
    let mut resp = agent.get(url).call().map_err(|e| e.to_string())?;
    resp.body_mut()
        .with_config()
        .limit(512 * 1024 * 1024)
        .read_json::<Value>()
        .map_err(|e| format!("invalid response: {e}"))
}

/// Xtream servers mix strings and numbers freely; read anything as a string.
pub fn s(v: &Value, key: &str) -> String {
    match v.get(key) {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Number(n)) => n.to_string(),
        Some(Value::Bool(b)) => b.to_string(),
        _ => String::new(),
    }
}

#[derive(Clone, Debug)]
pub struct Category {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Kind {
    Live,
    #[default]
    Movie,
    Series,
    Episode,
}

impl Kind {
    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Live => "live",
            Kind::Movie => "movie",
            Kind::Series => "series",
            Kind::Episode => "episode",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Item {
    pub id: String,
    pub name: String,
    pub ext: String,
    pub kind: Kind,
    pub detail: String,
    pub tmdb: String,
    pub season: i32,
    pub episode: i32,
    /// poster / channel logo / episode still (may be empty)
    pub image: String,
    // metadata from the list call (when the server sends it)
    pub category: String,
    pub added: i64,
    pub rating: f32,
    pub plot: String,
    pub genre: String,
    pub year: String,
    pub backdrop: String,
}

/// get_series_info: details + episodes.
#[derive(Clone, Debug, Default)]
pub struct SeriesData {
    pub seasons: Vec<(i32, Vec<Item>)>,
    pub tmdb: String,
    pub plot: String,
    pub genre: String,
    pub cast: String,
    pub year: String,
    pub backdrop: String,
    pub cover: String,
    pub rating: f32,
}

/// Extra movie details from get_vod_info.
#[derive(Clone, Debug, Default)]
pub struct VodInfo {
    pub backdrop: String,
    pub plot: String,
    pub genre: String,
    pub duration: String,
    pub year: String,
    pub rating: f32,
    pub tmdb: String,
    pub cast: String,
    pub director: String,
}

fn first_str(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(x)) => x.clone(),
        Some(Value::Array(a)) => a.iter().find_map(|x| x.as_str().map(str::to_string)).unwrap_or_default(),
        _ => String::new(),
    }
}

fn year_of(name: &str, date: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"\b(19[3-9]\d|20[0-4]\d)\b").unwrap());
    re.find(date).or_else(|| re.find(name)).map(|m| m.as_str().to_string()).unwrap_or_default()
}

fn rating_of(v: &Value) -> f32 {
    let r: f32 = s(v, "rating").parse().unwrap_or(0.0);
    let r = if r > 10.0 { s(v, "rating_5based").parse::<f32>().map(|x| x * 2.0).unwrap_or(0.0) } else { r };
    if r.is_finite() { r.clamp(0.0, 10.0) } else { 0.0 }
}

#[derive(Clone)]
pub struct Client {
    pub acc: Account,
    agent: ureq::Agent,
}

fn enc(x: &str) -> String {
    let mut o = String::new();
    for b in x.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{b:02X}")),
        }
    }
    o
}

impl Client {
    pub fn new(mut acc: Account) -> Self {
        let mut srv = acc.server.trim().trim_end_matches('/').to_string();
        if !srv.starts_with("http://") && !srv.starts_with("https://") {
            srv = format!("http://{srv}");
        }
        acc.server = srv;
        Client { acc, agent: agent() }
    }

    fn api(&self, extra: &str) -> String {
        format!(
            "{}/player_api.php?username={}&password={}{}",
            self.acc.server,
            enc(&self.acc.username),
            enc(&self.acc.password),
            extra
        )
    }

    /// Returns a short account description on success.
    pub fn login(&self) -> Result<String, String> {
        let v = get_json(&self.agent, &self.api(""))?;
        let ui = v.get("user_info").ok_or("server did not return user info (check the address)")?;
        let auth = s(ui, "auth");
        if auth != "1" && auth != "true" {
            return Err("wrong username or password".into());
        }
        let status = s(ui, "status");
        let exp = s(ui, "exp_date");
        let mut d = format!("Status: {status}");
        if let Ok(ts) = exp.parse::<i64>() {
            d.push_str(&format!(" · expires in {} days", (ts - now()) / 86400));
        }
        Ok(d)
    }

    pub fn categories(&self, kind: Kind) -> Result<Vec<Category>, String> {
        let action = match kind {
            Kind::Live => "get_live_categories",
            Kind::Movie => "get_vod_categories",
            _ => "get_series_categories",
        };
        let v = get_json(&self.agent, &self.api(&format!("&action={action}")))?;
        let mut out = vec![Category { id: String::new(), name: "All".into() }];
        if let Some(arr) = v.as_array() {
            for c in arr {
                out.push(Category { id: s(c, "category_id"), name: s(c, "category_name") });
            }
        }
        Ok(out)
    }

    pub fn items(&self, kind: Kind, category: &str) -> Result<Vec<Item>, String> {
        let action = match kind {
            Kind::Live => "get_live_streams",
            Kind::Movie => "get_vod_streams",
            _ => "get_series",
        };
        let mut q = format!("&action={action}");
        if !category.is_empty() {
            q.push_str(&format!("&category_id={}", enc(category)));
        }
        let v = get_json(&self.agent, &self.api(&q))?;
        let mut out = Vec::new();
        for it in v.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
            let (id, ext, detail) = match kind {
                Kind::Live => (s(it, "stream_id"), "ts".to_string(), String::new()),
                Kind::Movie => {
                    let r = rating_of(it);
                    let d = if r > 0.0 { format!("★ {r:.1}") } else { String::new() };
                    (s(it, "stream_id"), s(it, "container_extension"), d)
                }
                _ => (s(it, "series_id"), String::new(), s(it, "releaseDate")),
            };
            let raw = s(it, "name");
            // providers put fake "##### MEO #####" entries in channel lists as headings
            if kind == Kind::Live && raw.trim_start().starts_with("##") {
                continue;
            }
            let date = s(it, "releaseDate");
            let added: i64 = match kind {
                Kind::Series => s(it, "last_modified").parse().unwrap_or(0),
                _ => s(it, "added").parse().unwrap_or(0),
            };
            out.push(Item {
                category: s(it, "category_id"),
                added,
                rating: rating_of(it),
                plot: s(it, "plot"),
                genre: s(it, "genre"),
                year: year_of(&raw, &date),
                backdrop: first_str(it.get("backdrop_path")),
                id,
                name: if kind == Kind::Live { raw } else { display_name(&raw) },
                ext: if ext.is_empty() { "mp4".into() } else { ext },
                kind,
                detail,
                tmdb: s(it, "tmdb").chars().filter(|c| c.is_ascii_digit()).collect(),
                season: 0,
                episode: 0,
                image: match kind {
                    Kind::Series => s(it, "cover"),
                    _ => s(it, "stream_icon"),
                },
            });
        }
        Ok(out)
    }

    /// Backdrop, plot, genre... for one movie.
    pub fn vod_info(&self, id: &str) -> Option<VodInfo> {
        let v = get_json(&self.agent, &self.api(&format!("&action=get_vod_info&vod_id={}", enc(id)))).ok()?;
        let i = v.get("info")?;
        let tmdb: String = { let t = s(i, "tmdb_id"); if t.is_empty() { s(i, "tmdb") } else { t } }.chars().filter(|c| c.is_ascii_digit()).collect();
        Some(VodInfo {
            backdrop: first_str(i.get("backdrop_path")),
            plot: { let p = s(i, "plot"); if p.is_empty() { s(i, "description") } else { p } },
            genre: s(i, "genre"),
            duration: s(i, "duration"),
            year: year_of(&s(i, "name"), &s(i, "releasedate")),
            rating: rating_of(i),
            tmdb: if tmdb == "0" { String::new() } else { tmdb },
            cast: s(i, "cast"),
            director: s(i, "director"),
        })
    }

    /// Movie TMDB id (only in get_vod_info on many servers).
    pub fn movie_tmdb(&self, id: &str) -> Option<String> {
        let v = get_json(&self.agent, &self.api(&format!("&action=get_vod_info&vod_id={}", enc(id)))).ok()?;
        let info = v.get("info")?;
        let t = s(info, "tmdb_id");
        let t = if t.is_empty() { s(info, "tmdb") } else { t };
        let t: String = t.chars().filter(|c| c.is_ascii_digit()).collect();
        (!t.is_empty() && t != "0").then_some(t)
    }

    /// Episodes of a series grouped by season (sorted), plus series TMDB id.
    pub fn series_episodes(&self, series_id: &str) -> Result<(Vec<(i32, Vec<Item>)>, String), String> {
        self.series_data(series_id).map(|d| (d.seasons, d.tmdb))
    }

    /// Series details + all episodes grouped by season.
    pub fn series_data(&self, series_id: &str) -> Result<SeriesData, String> {
        let v = get_json(&self.agent, &self.api(&format!("&action=get_series_info&series_id={}", enc(series_id))))?;
        let tmdb = v
            .get("info")
            .map(|i| {
                let t = s(i, "tmdb");
                if t.is_empty() { s(i, "tmdb_id") } else { t }
            })
            .unwrap_or_default()
            .chars()
            .filter(|c| c.is_ascii_digit())
            .collect::<String>();
        let cover = v.get("info").map(|i| s(i, "cover")).unwrap_or_default();
        let mut seasons: Vec<(i32, Vec<Item>)> = Vec::new();
        let mut push = |season_key: &str, eps: &Value| {
            for e in eps.as_array().map(|a| a.as_slice()).unwrap_or(&[]) {
                let season = s(e, "season").parse().unwrap_or_else(|_| season_key.parse().unwrap_or(1));
                let epn: i32 = s(e, "episode_num").parse().unwrap_or(0);
                let mut ext = s(e, "container_extension");
                if ext.is_empty() {
                    ext = "mp4".into();
                }
                let item = Item {
                    id: s(e, "id"),
                    name: episode_title(&s(e, "title"), season, epn),
                    ext,
                    kind: Kind::Episode,
                    detail: format!("S{season:02}E{epn:02}"),
                    tmdb: tmdb.clone(),
                    season,
                    episode: epn,
                    image: e.get("info").map(|i| s(i, "movie_image")).filter(|u| !u.is_empty()).unwrap_or_else(|| cover.clone()),
                    plot: e.get("info").map(|i| s(i, "plot")).unwrap_or_default(),
                    genre: e.get("info").map(|i| s(i, "duration")).unwrap_or_default(), // episodes: duration text
                    ..Default::default()
                };
                match seasons.iter_mut().find(|(n, _)| *n == season) {
                    Some((_, list)) => list.push(item),
                    None => seasons.push((season, vec![item])),
                }
            }
        };
        match v.get("episodes") {
            Some(Value::Object(map)) => {
                for (k, eps) in map {
                    push(k, eps);
                }
            }
            Some(Value::Array(arr)) => {
                for (i, eps) in arr.iter().enumerate() {
                    push(&(i + 1).to_string(), eps);
                }
            }
            _ => {}
        }
        seasons.sort_by_key(|(n, _)| *n);
        for (_, eps) in seasons.iter_mut() {
            eps.sort_by_key(|e| e.episode);
        }
        let info = v.get("info").cloned().unwrap_or(Value::Null);
        Ok(SeriesData {
            seasons,
            tmdb,
            plot: s(&info, "plot"),
            genre: s(&info, "genre"),
            cast: s(&info, "cast"),
            year: year_of(&s(&info, "name"), &{ let d = s(&info, "releaseDate"); if d.is_empty() { s(&info, "release_date") } else { d } }),
            backdrop: first_str(info.get("backdrop_path")),
            cover: s(&info, "cover"),
            rating: rating_of(&info),
        })
    }

    pub fn stream_url(&self, item: &Item) -> String {
        let (u, p) = (enc(&self.acc.username), enc(&self.acc.password));
        match item.kind {
            Kind::Live => format!("{}/live/{u}/{p}/{}.{}", self.acc.server, item.id, item.ext),
            Kind::Movie => format!("{}/movie/{u}/{p}/{}.{}", self.acc.server, item.id, item.ext),
            _ => format!("{}/series/{u}/{p}/{}.{}", self.acc.server, item.id, item.ext),
        }
    }
}

fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Strip provider tags like "4K-NF - ", "NF - ", "EN - ", "PT | " from movie/series names.
pub fn display_name(raw: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"^\s*(?:[A-Z0-9]{1,5}\+?(?:-[A-Z0-9]{1,5}\+?)*\s*[-|:]\s*)+").unwrap());
    let out = re.replace(raw, "").trim().to_string();
    if out.is_empty() { raw.trim().to_string() } else { out }
}

/// "4K-OSN+ - Show (2021) (US) - S01E01 - Hello It's Me" -> "Hello It's Me"
pub fn episode_title(raw: &str, season: i32, ep: i32) -> String {
    let tag = format!("S{season:02}E{ep:02}");
    let up = raw.to_uppercase();
    if let Some(i) = up.rfind(&tag) {
        let rest = raw[i + tag.len()..].trim_start_matches(|c: char| c == ' ' || c == '-' || c == ':' || c == '|').trim();
        return rest.to_string();
    }
    display_name(raw)
}

#[cfg(test)]
mod tests {
    #[test]
    fn names() {
        use super::display_name as d;
        assert_eq!(d("4K-NF - The Child (El niño) (2025)"), "The Child (El niño) (2025)");
        assert_eq!(d("NF - Johnny English Strikes Again (2018)"), "Johnny English Strikes Again (2018)");
        assert_eq!(d("EN - Dexter: Resurrection (2025) (US)"), "Dexter: Resurrection (2025) (US)");
        assert_eq!(d("The Hunchback, Soul of Paris"), "The Hunchback, Soul of Paris");
        assert_eq!(d("M3GAN 2.0 (2025)"), "M3GAN 2.0 (2025)");
        assert_eq!(d("OSN+ - And Just Like That... (2021) (US)"), "And Just Like That... (2021) (US)");
        assert_eq!(d("4K-OSN+ - And Just Like That... (2021)"), "And Just Like That... (2021)");
        assert_eq!(super::episode_title("4K-OSN+ - And Just Like That... (2021) (US) - S01E01 - Hello It's Me", 1, 1), "Hello It's Me");
        assert_eq!(super::episode_title("Pilot", 1, 1), "Pilot");
        assert_eq!(super::episode_title("Show - S01E02", 1, 2), "");
    }
}
