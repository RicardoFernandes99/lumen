//! Watch history (resume / continue watching) and favourites, saved to
//! %APPDATA%\lumen\library.json.

use crate::xtream::{Item, Kind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// A movie, an episode (one entry per series: the last one watched), a live channel or a series.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Entry {
    pub kind: String, // movie | episode | live | series
    pub id: String,   // stream / episode / series id
    pub ext: String,
    pub name: String,
    pub image: String,
    pub tmdb: String,
    pub series_id: String,
    pub series_name: String,
    pub series_image: String,
    pub season: i32,
    pub episode: i32,
    pub position: f64,
    pub duration: f64,
    pub updated: i64,
    /// provider tag (badges)
    pub tag: String,
}

/// Seconds watched before an item shows up in "Continue watching".
pub const MIN_RESUME: f64 = 60.0;

impl Entry {
    pub fn key(&self) -> String {
        match self.kind.as_str() {
            "episode" => format!("series:{}", self.series_id),
            k => format!("{k}:{}", self.id),
        }
    }
    pub fn finished(&self) -> bool {
        self.duration > 0.0 && (self.position >= self.duration * 0.93 || self.duration - self.position < 120.0)
    }
    pub fn from_item(item: &Item) -> Entry {
        Entry {
            kind: kind_str(item.kind).into(),
            id: item.id.clone(),
            ext: item.ext.clone(),
            name: item.name.clone(),
            image: item.image.clone(),
            tmdb: item.tmdb.clone(),
            season: item.season,
            episode: item.episode,
            tag: item.tag.clone(),
            ..Default::default()
        }
    }
    pub fn to_item(&self) -> Item {
        let kind = match self.kind.as_str() {
            "live" => Kind::Live,
            "episode" => Kind::Episode,
            "series" => Kind::Series,
            _ => Kind::Movie,
        };
        Item {
            id: self.id.clone(),
            name: self.name.clone(),
            ext: self.ext.clone(),
            kind,
            detail: if kind == Kind::Episode { format!("S{:02}E{:02}", self.season, self.episode) } else { String::new() },
            tmdb: self.tmdb.clone(),
            season: self.season,
            episode: self.episode,
            image: self.image.clone(),
            tag: self.tag.clone(),
            ..Default::default()
        }
    }
}

pub fn kind_str(k: Kind) -> &'static str {
    match k {
        Kind::Live => "live",
        Kind::Movie => "movie",
        Kind::Series => "series",
        Kind::Episode => "episode",
    }
}

#[derive(Serialize, Deserialize, Default, Debug)]
#[serde(default)]
pub struct Library {
    pub history: Vec<Entry>,
    pub favourites: Vec<Entry>,
    /// favourite categories per tab ("live" | "movies" | "series"), in the order they were added
    pub fav_categories: BTreeMap<String, Vec<FavCat>>,
}

/// A favourite category: matched by id, or by name if the provider renumbered its categories.
#[derive(Serialize, Deserialize, Default, Debug, Clone, PartialEq)]
#[serde(default)]
pub struct FavCat {
    pub id: String,
    pub name: String,
}

fn path() -> PathBuf {
    crate::config::app_dir().join("library.json")
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

impl Library {
    pub fn load() -> Library {
        std::fs::read_to_string(path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    pub fn save(&self) {
        let r = serde_json::to_string(self).map_err(std::io::Error::other).and_then(|s| {
            let tmp = path().with_extension("tmp");
            std::fs::write(&tmp, s)?;
            std::fs::rename(&tmp, path())
        });
        if let Err(e) = r {
            eprintln!("library: could not save {}: {e}", path().display());
        }
    }

    /// Insert or update the history entry (matched by key), newest first.
    pub fn record(&mut self, mut e: Entry) {
        e.updated = now();
        let key = e.key();
        self.history.retain(|h| h.key() != key);
        self.history.insert(0, e);
        self.history.truncate(300);
    }

    /// Saved position for this item, if it's worth resuming.
    pub fn resume_position(&self, kind: &str, id: &str, series_id: &str) -> Option<f64> {
        let key = if kind == "episode" { format!("series:{series_id}") } else { format!("{kind}:{id}") };
        let e = self.history.iter().find(|h| h.key() == key)?;
        (e.id == id && e.position >= MIN_RESUME && !e.finished()).then_some(e.position)
    }

    /// "Continue watching": unfinished movies, and every series (resume or up next).
    pub fn continue_watching(&self) -> Vec<Entry> {
        self.history
            .iter()
            .filter(|e| match e.kind.as_str() {
                "movie" => e.position >= MIN_RESUME && !e.finished(),
                "episode" => e.position >= MIN_RESUME || e.finished(),
                _ => false,
            })
            .take(20)
            .cloned()
            .collect()
    }

    pub fn remove_history(&mut self, key: &str) {
        self.history.retain(|h| h.key() != key);
    }

    pub fn is_fav_cat(&self, tab: &str, id: &str, name: &str) -> bool {
        self.fav_cat_pos(tab, id, name).is_some()
    }
    /// Position in the favourites order (used to pin them at the top in that order).
    pub fn fav_cat_pos(&self, tab: &str, id: &str, name: &str) -> Option<usize> {
        let list = self.fav_categories.get(tab)?;
        list.iter().position(|c| c.id == id).or_else(|| list.iter().position(|c| !name.is_empty() && c.name == name))
    }
    /// Returns true if the category is now a favourite.
    pub fn toggle_fav_cat(&mut self, tab: &str, id: &str, name: &str) -> bool {
        let list = self.fav_categories.entry(tab.to_string()).or_default();
        let before = list.len();
        list.retain(|c| c.id != id && !(!name.is_empty() && c.name == name));
        if list.len() != before {
            return false;
        }
        list.push(FavCat { id: id.into(), name: name.into() });
        true
    }

    pub fn is_fav(&self, kind: &str, id: &str) -> bool {
        self.favourites.iter().any(|f| f.kind == kind && f.id == id)
    }

    /// Toggle; returns the new state.
    pub fn toggle_fav(&mut self, e: Entry) -> bool {
        if self.is_fav(&e.kind, &e.id) {
            self.favourites.retain(|f| !(f.kind == e.kind && f.id == e.id));
            false
        } else {
            let mut e = e;
            e.updated = now();
            self.favourites.insert(0, e);
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_rules() {
        let mut lib = Library::default();
        let ep = |id: &str, ep: i32, pos: f64| Entry {
            kind: "episode".into(), id: id.into(), series_id: "9".into(), season: 1, episode: ep,
            position: pos, duration: 2400.0, ..Default::default()
        };
        lib.record(ep("a", 1, 600.0));
        assert_eq!(lib.resume_position("episode", "a", "9"), Some(600.0));
        lib.record(ep("b", 2, 2390.0)); // finished ep 2 replaces ep 1 (one entry per series)
        assert_eq!(lib.history.len(), 1);
        assert_eq!(lib.resume_position("episode", "a", "9"), None);
        assert!(lib.continue_watching()[0].finished()); // shows as "up next"
        let movie = Entry { kind: "movie".into(), id: "m".into(), position: 30.0, duration: 6000.0, ..Default::default() };
        lib.record(movie);
        assert_eq!(lib.continue_watching().len(), 1); // 30s is too little to list
        assert!(lib.toggle_fav(Entry { kind: "movie".into(), id: "m".into(), ..Default::default() }));
        assert!(lib.toggle_fav_cat("live", "5", "Sport"));
        assert!(lib.is_fav_cat("live", "99", "Sport")); // renumbered: matched by name
        assert!(!lib.is_fav_cat("movies", "5", "Sport"));
        assert!(!lib.toggle_fav_cat("live", "99", "Sport"));
        assert!(!lib.is_fav_cat("live", "5", "Sport"));
        assert!(lib.is_fav("movie", "m"));
        assert!(!lib.toggle_fav(Entry { kind: "movie".into(), id: "m".into(), ..Default::default() }));
    }
}
