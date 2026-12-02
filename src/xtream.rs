//! Xtream Codes "player_api.php" client.

use crate::config::Account;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::time::Duration;

pub fn agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(Some(Duration::from_secs(40)))
        .user_agent("lumen/0.1")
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

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Category {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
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
    /// live: XMLTV channel id for the TV guide
    pub epg_id: String,
    /// release / premiere date "YYYY-MM-DD" when the list has one (series do, movies don't)
    pub released: String,
    /// provider tag stripped from the front of the name, e.g. "4K-NF", "D+", "EN-CAM" (see `badges`)
    pub tag: String,
}

/// One TV guide entry (times are unix seconds).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct EpgItem {
    pub title: String,
    pub desc: String,
    pub start: i64,
    pub end: i64,
}

fn b64(s: &str) -> String {
    use base64::Engine;
    base64::engine::general_purpose::STANDARD
        .decode(s.trim())
        .ok()
        .and_then(|b| String::from_utf8(b).ok())
        .unwrap_or_else(|| s.to_string())
}

/// Parsed XMLTV guide: programmes by channel id, and channel ids by normalised display name.
#[derive(Default, Serialize, Deserialize)]
pub struct XmlTv {
    pub progs: std::collections::HashMap<String, Vec<EpgItem>>,
    pub names: std::collections::HashMap<String, Vec<String>>,
}

impl XmlTv {
    /// Guide for a channel: by its epg id, else by matching its name ("MEO: RTP 1 ᴿᴬᵂ" ~ "RTP 1 HD").
    pub fn lookup(&self, epg_id: &str, name: &str) -> Option<&Vec<EpgItem>> {
        if let Some(v) = self.progs.get(epg_id).filter(|_| !epg_id.is_empty()) {
            return Some(v);
        }
        let ids = self.names.get(&norm_channel(name))?;
        let with_data: Vec<&String> = ids.iter().filter(|i| self.progs.contains_key(*i)).collect();
        // prefer Portuguese guide entries (".pt"), else the first that has programmes
        let pick = with_data.iter().find(|i| i.to_lowercase().ends_with(".pt")).or(with_data.first())?;
        self.progs.get(*pick)
    }
}

/// "MEO: RTP 1 ᴿᴬᵂ" / "RTP 1 HD" / "PT | RTP1 FHD" -> "rtp1"
pub fn norm_channel(name: &str) -> String {
    let after = name.rsplit([':', '|']).next().unwrap_or(name);
    let mut n: String = after.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_lowercase();
    loop {
        let before = n.len();
        for suf in ["fhd", "uhd", "hevc", "hd", "sd", "4k", "raw", "pt"] {
            if n.len() > suf.len() + 1 && n.ends_with(suf) {
                n.truncate(n.len() - suf.len());
            }
        }
        if n.len() == before {
            break;
        }
    }
    n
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
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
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

/// "2015-11-02", "1977-11-04 (USA)" -> "2015-11-02"; anything else -> "".
fn date_of(date: &str) -> String {
    let d = date.trim();
    let ok = d.len() >= 10 && d.as_bytes()[4] == b'-' && d.as_bytes()[7] == b'-' && d[..4].chars().all(|c| c.is_ascii_digit());
    if ok { d[..10].to_string() } else { String::new() }
}

fn year_of(name: &str, date: &str) -> String {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    static IN_NAME: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    let re = RE.get_or_init(|| regex::Regex::new(r"\b(19\d\d|20\d\d)\b").unwrap());
    // in a name only "(2017)" counts: "Blade Runner 2049", "Juarez 2045" are titles, not years
    let in_name = IN_NAME.get_or_init(|| regex::Regex::new(r"\((19\d\d|20\d\d)\)").unwrap());
    re.find(date)
        .map(|m| m.as_str().to_string())
        .or_else(|| in_name.captures_iter(name).last().map(|c| c[1].to_string()))
        .unwrap_or_default()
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
        let all = match kind { Kind::Live => "All channels", Kind::Movie => "All movies", _ => "All series" };
        let mut out = vec![Category { id: String::new(), name: all.into() }];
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
                epg_id: s(it, "epg_channel_id"),
                id,
                tag: if kind == Kind::Live { String::new() } else { name_tag(&raw) },
                released: date_of(&date),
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

    /// TV guide for a live channel: current + next programmes.
    /// Tries get_short_epg, then the full-day get_simple_data_table (some servers only fill that one).
    pub fn short_epg(&self, stream_id: &str, limit: usize) -> Vec<EpgItem> {
        let dump = std::env::var("FERRO_EPG_DUMP").is_ok();
        let mut raw = String::new();
        for action in [format!("get_short_epg&stream_id={}&limit={limit}", enc(stream_id)), format!("get_simple_data_table&stream_id={}", enc(stream_id))] {
            let v = match get_json(&self.agent, &self.api(&format!("&action={action}"))) {
                Ok(v) => v,
                Err(e) => {
                    raw.push_str(&format!("{}: error {e}
", action.split('&').next().unwrap_or("")));
                    continue;
                }
            };
            if dump {
                let t = v.to_string();
                raw.push_str(&format!("{}: {}
", action.split('&').next().unwrap_or(""), &t[..t.len().min(3000)]));
            }
            let list = v.get("epg_listings").and_then(|l| l.as_array()).cloned().unwrap_or_default();
            let mut out: Vec<EpgItem> = list
                .iter()
                .filter_map(|e| {
                    let start: i64 = s(e, "start_timestamp").parse().ok()?;
                    let end: i64 = { let x = s(e, "stop_timestamp"); if x.is_empty() { s(e, "end_timestamp") } else { x } }.parse().ok()?;
                    Some(EpgItem { title: b64(&s(e, "title")), desc: b64(&s(e, "description")), start, end })
                })
                .filter(|e| e.end > now())
                .collect();
            out.sort_by_key(|e| e.start);
            out.dedup_by_key(|e| e.start);
            if !out.is_empty() {
                out.truncate(limit);
                if dump { let _ = std::fs::write(std::env::temp_dir().join("ferro-epg.json"), &raw); }
                return out;
            }
        }
        if dump { let _ = std::fs::write(std::env::temp_dir().join("ferro-epg.json"), &raw); }
        Vec::new()
    }

    /// Full XMLTV guide (xmltv.php), keeping only programmes from now to +36 h, by channel id.
    pub fn xmltv(&self) -> Result<XmlTv, String> {
        use quick_xml::events::Event;
        let url = format!("{}/xmltv.php?username={}&password={}", self.acc.server, enc(&self.acc.username), enc(&self.acc.password));
        let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(180))).user_agent("lumen/0.1").build().into();
        let resp = agent.get(&url).call().map_err(|e| e.to_string())?;
        let reader = std::io::BufReader::new(resp.into_body().into_reader());
        let mut xml = quick_xml::Reader::from_reader(reader);
        let (from, to) = (now(), now() + 36 * 3600);
        let parse_t = |t: &str| chrono::DateTime::parse_from_str(t.trim(), "%Y%m%d%H%M%S %z").map(|d| d.timestamp()).ok();
        let mut map: std::collections::HashMap<String, Vec<EpgItem>> = std::collections::HashMap::new();
        let mut buf = Vec::new();
        let mut cur: Option<(String, EpgItem)> = None;
        let mut field = 0u8; // 1 = title, 2 = desc, 3 = channel display-name
        let mut names: std::collections::HashMap<String, Vec<String>> = std::collections::HashMap::new();
        let mut chan_id = String::new();
        loop {
            match xml.read_event_into(&mut buf) {
                Ok(Event::Start(e)) => match e.name().as_ref() {
                    b"programme" => {
                        let (mut ch, mut st, mut en) = (String::new(), 0, 0);
                        for a in e.attributes().flatten() {
                            let v = a.unescape_value().map(|x| x.to_string()).unwrap_or_default();
                            match a.key.as_ref() {
                                b"channel" => ch = v,
                                b"start" => st = parse_t(&v).unwrap_or(0),
                                b"stop" => en = parse_t(&v).unwrap_or(0),
                                _ => {}
                            }
                        }
                        cur = (en > from && st < to).then(|| (ch, EpgItem { start: st, end: en, ..Default::default() }));
                    }
                    b"channel" => {
                        chan_id = e.attributes().flatten().find(|a| a.key.as_ref() == b"id")
                            .and_then(|a| a.unescape_value().ok().map(|x| x.to_string())).unwrap_or_default();
                    }
                    b"display-name" if !chan_id.is_empty() => field = 3,
                    b"title" if cur.is_some() => field = 1,
                    b"desc" if cur.is_some() => field = 2,
                    _ => {}
                },
                Ok(Event::Text(t)) if field == 3 => {
                    if let Ok(txt) = t.unescape() {
                        let n = norm_channel(&txt);
                        if !n.is_empty() {
                            let ids = names.entry(n).or_default();
                            if !ids.contains(&chan_id) { ids.push(chan_id.clone()); }
                        }
                    }
                }
                Ok(Event::Text(t)) if field > 0 => {
                    if let (Some((_, it)), Ok(txt)) = (cur.as_mut(), t.unescape()) {
                        if field == 1 && it.title.is_empty() { it.title = txt.to_string(); }
                        if field == 2 && it.desc.is_empty() { it.desc = txt.to_string(); }
                    }
                }
                Ok(Event::End(e)) => match e.name().as_ref() {
                    b"title" | b"desc" | b"display-name" => field = 0,
                    b"channel" => chan_id.clear(),
                    b"programme" => {
                        if let Some((ch, it)) = cur.take() {
                            map.entry(ch).or_default().push(it);
                        }
                    }
                    _ => {}
                },
                Ok(Event::Eof) => break,
                Err(e) => return Err(format!("guide: {e}")),
                _ => {}
            }
            buf.clear();
        }
        for v in map.values_mut() {
            v.sort_by_key(|e| e.start);
            v.dedup_by_key(|e| e.start);
        }
        Ok(XmlTv { progs: map, names })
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
    let out = tag_re().replace(raw, "").trim().to_string();
    if out.is_empty() { raw.trim().to_string() } else { out }
}

fn tag_re() -> &'static regex::Regex {
    static RE: std::sync::OnceLock<regex::Regex> = std::sync::OnceLock::new();
    // one tag only: a second "XX - " is part of the title ("EN - X-Men", "EN - NCIS: New York", "NF - 2:22")
    RE.get_or_init(|| regex::Regex::new(r"^\s*([A-Z0-9]{1,5}\+?(?:-[A-Z0-9]{1,5}\+?)*)\s*[-|:]\s*").unwrap())
}

/// The provider tag in front of a name: "4K-NF - The Child" -> "4K-NF" ("" when there is none).
pub fn name_tag(raw: &str) -> String {
    tag_re().captures(raw).map(|c| c[1].to_string()).unwrap_or_default()
}

/// What a provider tag (plus a few name suffixes) tells us about a title.
#[derive(Debug, Default, PartialEq)]
pub struct Badges {
    /// streaming service / studio, display name ("" for the general catalogue)
    pub service: &'static str,
    /// 4K version
    pub uhd: bool,
    /// recorded in a cinema (CAM / Telesync)
    pub cam: bool,
}

pub fn badges(tag: &str, name: &str) -> Badges {
    let lower = name.to_lowercase();
    let mut b = Badges {
        uhd: lower.contains("(4k)"),
        cam: lower.contains("(cam)") || lower.contains("(telesync)"),
        ..Default::default()
    };
    for part in tag.split('-') {
        match part {
            "4K" => b.uhd = true,
            "CAM" => b.cam = true,
            p if b.service.is_empty() => b.service = service_name(p),
            _ => {}
        }
    }
    b
}

/// Provider service codes -> names shown on badges and filters. Unknown codes (EN, TOP, DO…) show nothing.
pub fn service_name(code: &str) -> &'static str {
    match code {
        "NF" => "Netflix",
        "AMZ" => "Prime Video",
        "D+" => "Disney+",
        "A+" => "Apple TV+",
        "P+" => "Paramount+",
        "PRMT" => "Paramount",
        "UNV" => "Universal",
        "VP" => "Viaplay",
        "DSC+" => "Discovery+",
        "NICK" => "Nickelodeon",
        "SKY" => "Sky",
        "PCOK" => "Peacock",
        "CR" => "Crunchyroll",
        "SHWT" => "Showtime",
        "OSN+" => "OSN+",
        "MRVL" => "Marvel",
        "DWA" => "DreamWorks",
        "007" => "007",
        _ => "",
    }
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
        assert_eq!(d("EN - X-Men: First Class (2011)"), "X-Men: First Class (2011)");
        assert_eq!(d("EN - NCIS: New York (2026) (US)"), "NCIS: New York (2026) (US)");
        assert_eq!(d("NF - 2:22"), "2:22");
        assert_eq!(d("D+ - 9-1-1: Lone Star (2020) (US)"), "9-1-1: Lone Star (2020) (US)");
        assert_eq!(d("AMZ: MELANIA the Series (2026) (US)"), "MELANIA the Series (2026) (US)");
        assert_eq!(d("EN-TOP - 250. Laapataa Ladies (2024)"), "250. Laapataa Ladies (2024)");
        assert_eq!(super::episode_title("4K-OSN+ - And Just Like That... (2021) (US) - S01E01 - Hello It's Me", 1, 1), "Hello It's Me");
        assert_eq!(super::episode_title("Pilot", 1, 1), "Pilot");
        use super::{badges, name_tag, Badges};
        assert_eq!(name_tag("4K-NF - The Child (2025)"), "4K-NF");
        assert_eq!(name_tag("EN - X-Men (2000)"), "EN");
        assert_eq!(name_tag("The Hunchback"), "");
        assert_eq!(badges("4K-NF", "The Child"), Badges { service: "Netflix", uhd: true, cam: false });
        assert_eq!(badges("EN-CAM", "Superman (2025)"), Badges { service: "", uhd: false, cam: true });
        assert_eq!(badges("EN", "Black Widow (2021) (4K)"), Badges { service: "", uhd: true, cam: false });
        assert_eq!(badges("EN-TOP", "250. Laapataa Ladies"), Badges::default());
        assert_eq!(badges("D+", "x").service, "Disney+");
        assert_eq!(super::date_of("2015-11-02"), "2015-11-02");
        assert_eq!(super::date_of("1977-11-04 (USA)"), "1977-11-04");
        assert_eq!(super::date_of("2015"), "");
        assert_eq!(super::date_of(""), "");
        assert_eq!(super::year_of("Blade Runner 2049 (2017)", ""), "2017");
        assert_eq!(super::year_of("Blade Runner 2049", ""), "");
        assert_eq!(super::year_of("2036 Origin Unknown", ""), "");
        assert_eq!(super::year_of("A Ghost at Gilmore House  (2027)", ""), "2027");
        assert_eq!(super::year_of("Show (2014) (US)", "2015-11-02"), "2015");
        assert_eq!(super::norm_channel("MEO: RTP 1 ᴿᴬᵂ"), "rtp1");
        assert_eq!(super::norm_channel("RTP 1 HD"), "rtp1");
        assert_eq!(super::norm_channel("VO: SIC NOTÍCIAS ᴴᴰ"), "sicnotcias");
        assert_eq!(super::norm_channel("SIC Notícias"), "sicnotcias");
        assert_eq!(super::episode_title("Show - S01E02", 1, 2), "");
    }
}
