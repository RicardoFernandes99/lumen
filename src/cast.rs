//! Cast to the Lumen app on a Samsung TV, the way YouTube does: find the TV on the Wi-Fi,
//! launch Lumen there through the TV's multiscreen service and send it what to play; the TV
//! fetches the stream itself and reports back its state, so the phone works as a remote.
//! The TV side is `tv/app.js` (its header documents the messages).
#![allow(dead_code)] // the desktop app uses a subset of the commands the phone sends
use base64::Engine;
use serde::{Deserialize, Serialize};
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpStream, UdpSocket};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::time::{Duration, Instant};
use tungstenite::{Message, WebSocket};

pub const APP_ID: &str = "LumenTVapp.Lumen";
const CHANNEL: &str = "app.lumen.cast";

#[derive(Clone, Debug)]
pub struct Tv {
    pub name: String,
    pub ip: String,
}

/// What the TV reports (see tv/app.js).
#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct TvState {
    pub state: String,
    pub pos: f64,
    pub dur: f64,
    pub title: String,
    pub sub: String,
    pub id: String,
    pub live: bool,
    pub audio: Vec<Track>,
    pub subs: Vec<Track>,
    pub sub_sel: i64,
    pub delay: f64,
    pub sub_status: String,
    pub sub_busy: bool,
    /// the TV's online search results, best first
    pub online: Vec<OnlineSub>,
    pub error: String,
}

#[derive(Deserialize, Default, Clone, Debug)]
#[serde(default)]
pub struct Track {
    pub index: i64,
    pub label: String,
}

#[derive(Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct OnlineSub {
    pub provider: String,
    pub lang: String,
    pub release: String,
    pub downloads: i64,
    pub hi: bool,
}

/// config.rs LANGUAGES, for the TV
#[derive(Serialize, Clone, Debug)]
pub struct LangRow {
    pub code: String,
    pub name: String,
    pub os: String,
    pub subdl: String,
}

/// A command for the TV.
#[derive(Serialize, Clone, Debug)]
#[serde(tag = "cmd", rename_all = "lowercase")]
pub enum Cmd {
    Hello { name: String },
    /// the account the TV app signs in with (it keeps it, so it also works on its own)
    /// plus the subtitle settings, so the TV can pick and search subtitles on its own
    Login {
        server: String,
        username: String,
        password: String,
        os_key: String,
        subdl_key: String,
        /// our language codes, in the user's order
        langs: Vec<String>,
        lang_table: Vec<LangRow>,
        auto_subs: bool,
    },
    Play { url: String, title: String, sub: String, start: f64, live: bool, id: String },
    Pause,
    Resume,
    Toggle,
    Seek { t: f64 },
    Seekby { d: f64 },
    Stop,
    Audio { index: i64 },
    /// built-in track index, 1000+ for downloaded ones, -1 = off
    Subs { index: i64 },
    Subdelay { d: f64 },
    /// what the TV should search online for what was just cast
    Subquery { title: String, year: i32, tmdb: String, season: i32, episode: i32 },
    /// the TV searches online itself (the phone is only the remote); 0/0 = not an episode
    Subsearch { title: String, season: i32, episode: i32 },
    /// download and show the TV's online result at this index
    Subpick { index: usize },
    /// the user's subtitle languages changed (the TV searches again)
    Sublangs { langs: Vec<String> },
    State,
}

/// Events from the link, for the UI.
#[derive(Clone, Debug)]
pub enum Event {
    Connecting(String),
    Connected,
    State(TvState),
    Lost(String),
}

/// Samsung TVs on this network: SSDP search, then each one's name from its multiscreen service.
pub fn discover(wait: Duration) -> Vec<Tv> {
    // Bind to this machine's address on the home network: on a PC with virtual adapters (Hyper-V,
    // VirtualBox, WSL) a socket on 0.0.0.0 can send the multicast search out of the wrong one.
    let local = UdpSocket::bind("0.0.0.0:0")
        .and_then(|s| { s.connect("8.8.8.8:80")?; s.local_addr() }) // no packet is sent: only picks the route
        .map(|a| a.ip().to_string())
        .unwrap_or_else(|_| "0.0.0.0".into());
    let mut ips: Vec<String> = Vec::new();
    if let Ok(sock) = UdpSocket::bind(format!("{local}:0")).or_else(|_| UdpSocket::bind("0.0.0.0:0")) {
        let _ = sock.set_read_timeout(Some(Duration::from_millis(300)));
        for st in ["urn:dial-multiscreen-org:service:dial:1", "urn:samsung.com:device:RemoteControlReceiver:1"] {
            let msg = format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\n\r\n");
            let _ = sock.send_to(msg.as_bytes(), "239.255.255.250:1900");
        }
        let end = Instant::now() + wait;
        let mut buf = [0u8; 2048];
        while Instant::now() < end {
            if let Ok((_, SocketAddr::V4(from))) = sock.recv_from(&mut buf) {
                let ip = from.ip().to_string();
                if !ips.contains(&ip) {
                    ips.push(ip);
                }
            }
        }
    }
    ips.into_iter().filter_map(|ip| Some(Tv { name: tv_name(&ip)?, ip })).collect()
}

/// The TV's name if `ip` runs the multiscreen service (also used for a manually entered address).
pub fn tv_name(ip: &str) -> Option<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(2))).build().into();
    let v: serde_json::Value = agent.get(&format!("http://{ip}:8001/api/v2/")).call().ok()?.body_mut().read_json().ok()?;
    let d = v.get("device")?;
    let name = d.get("name").and_then(|x| x.as_str()).unwrap_or("Samsung TV");
    Some(name.replace("[TV] ", ""))
}

/// A live link to Lumen on a TV: commands go in through `send`, events come out of `events`.
pub struct Link {
    tx: Sender<Cmd>,
    pub events: Receiver<Event>,
    pub tv: Tv,
}

impl Link {
    pub fn open(tv: Tv, phone_name: &str) -> Link {
        let (tx, rx) = channel::<Cmd>();
        let (etx, events) = channel::<Event>();
        let ip = tv.ip.clone();
        let name = phone_name.to_string();
        std::thread::spawn(move || run(&ip, &name, rx, etx));
        Link { tx, events, tv }
    }
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
}

fn launch(ip: &str) -> bool {
    let agent: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(4))).build().into();
    // already running answers {"running":true}; else start it
    if let Ok(mut r) = agent.get(&format!("http://{ip}:8001/api/v2/applications/{APP_ID}")).call() {
        if r.body_mut().read_json::<serde_json::Value>().ok().and_then(|v| v.get("running")?.as_bool()) == Some(true) {
            return true;
        }
    }
    agent.post(&format!("http://{ip}:8001/api/v2/applications/{APP_ID}")).send_empty().is_ok()
}

fn ws_connect(ip: &str, name: &str) -> Option<WebSocket<TcpStream>> {
    let addr: SocketAddr = format!("{ip}:8001").parse().ok()?;
    let stream = TcpStream::connect_timeout(&addr, Duration::from_secs(3)).ok()?;
    let b64 = base64::engine::general_purpose::STANDARD.encode(name);
    let url = format!("ws://{ip}:8001/api/v2/channels/{CHANNEL}?name={b64}");
    let (ws, _) = tungstenite::client(url.as_str(), stream).ok()?;
    let _ = ws.get_ref().set_read_timeout(Some(Duration::from_millis(150)));
    Some(ws)
}

fn emit(ws: &mut WebSocket<TcpStream>, c: &Cmd) -> bool {
    let data = serde_json::to_string(c).unwrap_or_default();
    let msg = serde_json::json!({ "method": "ms.channel.emit", "params": { "event": "lumen", "data": data, "to": "host" } });
    ws.send(Message::text(msg.to_string())).is_ok()
}

fn run(ip: &str, name: &str, rx: Receiver<Cmd>, ev: Sender<Event>) {
    let _ = ev.send(Event::Connecting("Opening Lumen on the TV…".into()));
    if !launch(ip) {
        let _ = ev.send(Event::Lost("The TV didn't answer. Is it on, with Lumen installed?".into()));
        return;
    }
    // the app needs a few seconds to start and open its channel
    let mut ws = None;
    let mut host = false;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(25) && !host {
        if ws.is_none() {
            ws = ws_connect(ip, name);
        }
        if let Some(w) = ws.as_mut() {
            // the TV says who is on the channel: wait until the app (the host) is there
            match w.read() {
                Ok(Message::Text(t)) => {
                    let v: serde_json::Value = serde_json::from_str(t.as_str()).unwrap_or_default();
                    let ev_name = v.get("event").and_then(|x| x.as_str()).unwrap_or("");
                    let has_host = |v: &serde_json::Value| {
                        v.get("data").and_then(|d| d.get("clients").or(Some(d))).and_then(|c| c.as_array()).is_some_and(|a| a.iter().any(|c| c.get("isHost").and_then(|h| h.as_bool()) == Some(true)))
                    };
                    if (ev_name == "ms.channel.connect" && has_host(&v)) || ev_name == "ms.channel.clientConnect" || ev_name == "state" {
                        host = true;
                    }
                }
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
                Err(_) => {
                    ws = None;
                    std::thread::sleep(Duration::from_millis(700));
                }
                _ => {}
            }
        } else {
            std::thread::sleep(Duration::from_millis(700));
        }
    }
    let Some(mut ws) = ws else {
        let _ = ev.send(Event::Lost("Couldn't reach Lumen on the TV.".into()));
        return;
    };
    let _ = ev.send(Event::Connected);
    emit(&mut ws, &Cmd::Hello { name: name.to_string() });
    emit(&mut ws, &Cmd::State);
    loop {
        loop {
            match rx.try_recv() {
                Ok(c) => {
                    if !emit(&mut ws, &c) {
                        let _ = ev.send(Event::Lost("Lost the TV.".into()));
                        return;
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    let _ = ws.close(None);
                    return;
                }
            }
        }
        match ws.read() {
            Ok(Message::Text(t)) => {
                let v: serde_json::Value = serde_json::from_str(t.as_str()).unwrap_or_default();
                if v.get("event").and_then(|x| x.as_str()) == Some("state") {
                    let data = v.get("data").cloned().unwrap_or_default();
                    let s: Option<TvState> = match data {
                        serde_json::Value::String(s) => serde_json::from_str(&s).ok(),
                        other => serde_json::from_value(other).ok(),
                    };
                    if let Some(s) = s {
                        let _ = ev.send(Event::State(s));
                    }
                }
            }
            Ok(Message::Close(_)) => {
                let _ = ev.send(Event::Lost("The TV closed Lumen.".into()));
                return;
            }
            Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {}
            Err(_) => {
                let _ = ev.send(Event::Lost("Lost the TV.".into()));
                return;
            }
            _ => {}
        }
    }
}

impl Cmd {
    /// Login with this machine's account and subtitle settings (keys, languages), so the TV
    /// picks, searches and downloads subtitles the same way the PC and phone do.
    pub fn login(cfg: &crate::config::Config, a: crate::config::Account) -> Cmd {
        Cmd::Login {
            server: a.server,
            username: a.username,
            password: a.password,
            os_key: cfg.opensubtitles_key.trim().to_string(),
            subdl_key: cfg.subdl_key.trim().to_string(),
            langs: cfg.sub_langs.clone(),
            lang_table: crate::config::LANGUAGES
                .iter()
                .map(|l| LangRow { code: l.code.into(), name: l.name.into(), os: l.opensubtitles.into(), subdl: l.subdl.into() })
                .collect(),
            auto_subs: cfg.subs_default && cfg.auto_sub_search,
        }
    }
}
