//! Data for the home screen: the full movie / series catalogue (fetched once per session),
//! featured titles, Top 10s, recently added and the biggest categories.

use crate::xtream::{Category, Client, Item, Kind, VodInfo};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Catalog {
    pub movies: Vec<Item>,
    pub series: Vec<Item>,
    pub movie_cats: Vec<Category>,
    pub series_cats: Vec<Category>,
    pub live_cats: Vec<Category>,
    pub live_count: usize,
    pub live: Vec<Item>,
}

// ---------------------------------------------------------------- disk cache

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CacheFile {
    /// server + username, so another account never sees this cache
    pub key: String,
    pub saved: i64,
    pub catalog: Catalog,
    pub featured: Vec<(Item, VodInfo)>,
}

fn cache_dir() -> PathBuf {
    let d = dirs::cache_dir().unwrap_or_else(std::env::temp_dir).join("lumen");
    let _ = std::fs::create_dir_all(&d);
    d
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0)
}

/// Bump when Item gains fields the old cache doesn't have (v2: provider tags).
pub const CACHE_VERSION: &str = "v4"; // v3: release dates, v4: years only from "(YYYY)" in names

pub fn load_cache(key: &str) -> Option<CacheFile> {
    let bytes = std::fs::read(cache_dir().join("catalog.json")).ok()?;
    let c: CacheFile = serde_json::from_slice(&bytes).ok()?;
    (c.key == format!("{key}|{CACHE_VERSION}") && !c.catalog.movies.is_empty()).then_some(c)
}

pub fn save_cache(c: &CacheFile) {
    if let Ok(b) = serde_json::to_vec(c) {
        let p = cache_dir().join("catalog.json");
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(tmp, p);
        }
    }
}

/// Saved TV guide (XMLTV is big and slow to download): reused for 12 hours.
pub fn load_guide(key: &str) -> Option<crate::xtream::XmlTv> {
    #[derive(Deserialize)]
    struct G { key: String, saved: i64, guide: crate::xtream::XmlTv }
    let bytes = std::fs::read(cache_dir().join("guide.json")).ok()?;
    let g: G = serde_json::from_slice(&bytes).ok()?;
    (g.key == key && now() - g.saved < 12 * 3600).then_some(g.guide)
}

pub fn save_guide(key: &str, guide: &crate::xtream::XmlTv) {
    #[derive(Serialize)]
    struct G<'a> { key: &'a str, saved: i64, guide: &'a crate::xtream::XmlTv }
    if let Ok(b) = serde_json::to_vec(&G { key, saved: now(), guide }) {
        let p = cache_dir().join("guide.json");
        let tmp = p.with_extension("tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(tmp, p);
        }
    }
}

/// Fetch everything the home screen needs (runs on a background thread).
pub fn fetch(client: &Client) -> Result<Catalog, String> {
    // the three big lists in parallel
    let (c1, c2, c3) = (client.clone(), client.clone(), client.clone());
    let movies = std::thread::spawn(move || c1.items(Kind::Movie, ""));
    let series = std::thread::spawn(move || c2.items(Kind::Series, ""));
    let live = std::thread::spawn(move || c3.items(Kind::Live, ""));
    let movie_cats = client.categories(Kind::Movie).unwrap_or_default();
    let series_cats = client.categories(Kind::Series).unwrap_or_default();
    let live_cats = client.categories(Kind::Live).unwrap_or_default();
    let mut movies = movies.join().map_err(|_| "worker crashed".to_string())?.unwrap_or_default();
    let mut series = series.join().map_err(|_| "worker crashed".to_string())?.unwrap_or_default();
    // servers sometimes answer a big list with [] or time out: try those once more
    for _ in 0..2 {
        if movies.is_empty() {
            movies = client.items(Kind::Movie, "").unwrap_or_default();
        }
        if series.is_empty() {
            series = client.items(Kind::Series, "").unwrap_or_default();
        }
    }
    if movies.is_empty() && series.is_empty() {
        return Err("the server returned no movies or series".into());
    }
    let live: Vec<Item> = live.join().ok().and_then(|r| r.ok()).unwrap_or_default();
    let live_count = live.len();
    Ok(Catalog { movies, series, movie_cats, series_cats, live_cats, live_count, live })
}

/// Newest first (by "added" / "last_modified").
pub fn recent(items: &[Item], n: usize) -> Vec<Item> {
    let mut v: Vec<&Item> = items.iter().filter(|i| i.added > 0).collect();
    v.sort_by(|a, b| b.added.cmp(&a.added));
    dedup_names(v.into_iter(), n)
}

/// Best rated among the recently added titles (so it isn't all old classics).
pub fn top(items: &[Item], n: usize) -> Vec<Item> {
    let mut pool: Vec<&Item> = items.iter().filter(|i| i.rating > 0.0 && !i.image.is_empty()).collect();
    pool.sort_by(|a, b| b.added.cmp(&a.added));
    pool.truncate(600);
    // a perfect 10 from very few votes is noise: prefer 6.0–9.6
    pool.sort_by(|a, b| score(b).partial_cmp(&score(a)).unwrap_or(std::cmp::Ordering::Equal));
    dedup_names(pool.into_iter(), n)
}

fn score(i: &Item) -> f32 {
    if i.rating >= 9.7 { i.rating - 3.0 } else { i.rating }
}

/// Providers often list the same title several times (4K, HD, other language). Keep one.
fn dedup_names<'a>(it: impl Iterator<Item = &'a Item>, n: usize) -> Vec<Item> {
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for i in it {
        let key: String = i.name.to_lowercase().chars().filter(|c| c.is_alphanumeric()).collect();
        if seen.insert(key) {
            out.push(i.clone());
            if out.len() == n {
                break;
            }
        }
    }
    out
}

/// Categories with the most titles: (category, count), biggest first.
pub fn biggest_categories(items: &[Item], cats: &[Category], n: usize) -> Vec<(Category, usize)> {
    let mut counts: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
    for i in items {
        *counts.entry(i.category.as_str()).or_default() += 1;
    }
    let mut v: Vec<(Category, usize)> = cats
        .iter()
        .filter_map(|c| counts.get(c.id.as_str()).map(|&k| (c.clone(), k)))
        .filter(|(_, k)| *k > 0)
        .collect();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.truncate(n);
    v
}

/// Featured banner: recent movies with artwork, plus their details (backdrop, plot...).
pub fn featured(client: &Client, cat: &Catalog, n: usize) -> Vec<(Item, VodInfo)> {
    let picks: Vec<Item> = top(&recent(&cat.movies, 80), n * 2);
    let handles: Vec<_> = picks
        .into_iter()
        .map(|it| {
            let c = client.clone();
            std::thread::spawn(move || {
                let info = c.vod_info(&it.id).unwrap_or_default();
                (it, info)
            })
        })
        .collect();
    let mut out: Vec<(Item, VodInfo)> = handles.into_iter().filter_map(|h| h.join().ok()).collect();
    // only keep ones that will look good: a backdrop (or at least a poster) and a plot
    out.retain(|(i, v)| !v.backdrop.is_empty() || !i.image.is_empty());
    out.sort_by_key(|(_, v)| v.backdrop.is_empty()); // backdrops first
    out.truncate(n);
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    fn it(name: &str, added: i64, rating: f32, cat: &str) -> Item {
        Item { name: name.into(), added, rating, category: cat.into(), image: "x".into(), ..Default::default() }
    }
    #[test]
    fn lists() {
        let items = vec![it("A", 1, 7.0, "1"), it("B", 3, 9.9, "1"), it("C", 2, 8.0, "2"), it("c", 5, 8.0, "2")];
        let r = recent(&items, 10);
        assert_eq!(r.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["c", "B", "A"]); // "C" duplicate of "c"
        let t = top(&items, 2);
        assert_eq!(t[0].name, "c"); // 9.9 is penalised as noise
        let cats = vec![Category { id: "1".into(), name: "One".into() }, Category { id: "2".into(), name: "Two".into() }];
        let b = biggest_categories(&items, &cats, 5);
        assert_eq!(b.len(), 2);
    }
}

/// Titles like `item` for "More like this": the same category (else a shared genre), best rated
/// first, newest among equals; never the item itself.
pub fn similar(items: &[Item], item: &Item, n: usize) -> Vec<Item> {
    let genres: Vec<String> = item.genre.split([',', '/']).map(|g| g.trim().to_lowercase()).filter(|g| !g.is_empty()).collect();
    let mut v: Vec<&Item> = items
        .iter()
        .filter(|x| x.id != item.id)
        .filter(|x| {
            if !item.category.is_empty() {
                x.category == item.category
            } else {
                !genres.is_empty() && x.genre.split([',', '/']).any(|g| genres.contains(&g.trim().to_lowercase()))
            }
        })
        .collect();
    v.sort_by(|a, b| b.rating.partial_cmp(&a.rating).unwrap_or(std::cmp::Ordering::Equal).then(b.added.cmp(&a.added)));
    v.into_iter().take(n).cloned().collect()
}
