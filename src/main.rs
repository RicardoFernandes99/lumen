#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod cast;
mod config;
mod home;
mod images;
mod library;
mod mpv;
mod share;
mod subs;
mod update;
mod xtream;

use config::{Account, Config, LANGUAGES};
use slint::{ComponentHandle, GraphicsAPI, Model, ModelRc, RenderingState, SharedString, VecModel};
use std::rc::Rc;
use std::cell::RefCell;
use std::path::Path;
use std::time::{Duration, Instant};
use library::{Entry, Library};
use std::collections::HashMap;
use xtream::{Category, Client, Item, Kind, SeriesData, VodInfo};

slint::include_modules!();

#[derive(Default)]
struct State {
    cfg: Config,
    client: Option<Client>,
    tab: Option<Kind>,
    categories: Vec<Category>,
    items: Vec<Item>,
    shown: Vec<usize>,
    /// model behind `items` in the UI + image url per row (for lazy poster loading)
    rows: Option<Rc<VecModel<ItemData>>>,
    row_urls: Vec<String>,
    filter: String,
    /// Movies / Series: service name or "4K" picked in the badge pills ("" = everything)
    badge_filter: String,
    badge_pills: Vec<(String, usize)>,
    series: Option<SeriesView>,
    gen: u64,
    settings_langs: Vec<String>,
    // playback
    playing: Option<Item>,
    play_started: Option<Instant>,
    play_ok: bool,
    last_activity: Option<Instant>,
    sub_query: subs::Query,
    sub_results: Vec<subs::SubResult>,
    // library: history / favourites
    lib: Library,
    /// series context of what is playing (for "next episode" + history)
    ctx: Option<SeriesCtx>,
    resume_at: f64,
    last_record: Option<Instant>,
    last_disk_save: Option<Instant>,
    /// screen to go back to when playback stops
    return_to: String,
    // home rows: continue watching (0) and favourites (1)
    home_entries: [Vec<Entry>; 3], // continue, favourite titles, favourite channels
    /// (section, model, image key per row) for every home row, to fill in posters as they load
    home_models: Vec<(i32, Rc<VecModel<ItemData>>, Vec<String>)>,
    catalog: Option<Rc<home::Catalog>>,
    catalog_loading: bool,
    featured: Vec<(Item, VodInfo)>,
    hero_model: Option<(Rc<VecModel<HeroData>>, Vec<String>)>,
    /// items behind home sections 2.. (top/recent movies & series)
    home_items: HashMap<i32, Vec<Item>>,
    /// category ids behind the home category tiles, per tab ("movies" / "series")
    home_cats: HashMap<String, Vec<String>>,
    /// category to select once the tab's categories are loaded
    pending_cat: Option<String>,
    /// open details page
    details: Option<Details>,
    /// next play_with_ctx starts from the beginning
    skip_resume: bool,
    /// decide about online subtitles once the stream's own tracks are known
    sub_auto_pending: bool,
    track_count: i64,
    last_track_refresh: Option<Instant>,
    subs_lifted: bool,
    /// decoder "auto": decision made for the current file, GPU in use, dropped frames seen on the CPU
    hw_decided: bool,
    hw_on: bool,
    hw_reason: String,
    /// online subtitle panel: provider filter ("" = all), sort ("best" | "popular"), visible rows -> sub_results index
    sub_filter: String,
    sub_sort: String,
    sub_view: Vec<usize>,
    /// live channel playing in the small preview on the Live TV page
    preview: Option<Item>,
    margins: [i32; 4],
    epg: Vec<xtream::EpgItem>,
    epg_fetched: Option<Instant>,
    /// full XMLTV guide (once per session), by channel id
    xmltv: Option<Rc<xtream::XmlTv>>,
    xmltv_loading: bool,
    /// category list: filter text, visible rows -> categories index, selected category (real index)
    cat_filter: String,
    cat_view: Vec<usize>,
    cat_sel: usize,
    /// grid order: "" (provider order) | newest | rating | az
    sort: String,
    /// screen to go back to when the global search is cleared
    search_return: String,
    update: Option<update::Release>,
}

struct Details {
    item: Item,
    info: Option<VodInfo>,
    series: Option<SeriesData>,
    season: i32,
    return_to: String,
    eps: Option<(Rc<VecModel<EpisodeData>>, Vec<String>)>,
    backdrop_key: String,
    poster_key: String,
    gen: u64,
}

#[derive(Clone)]
struct SeriesCtx {
    id: String,
    name: String,
    image: String,
    seasons: Vec<(i32, Vec<Item>)>,
}

struct SeriesView {
    id: String,
    image: String,
    name: String,
    seasons: Vec<(i32, Vec<Item>)>,
    selected: i32,
}

thread_local! {
    static STATE: RefCell<State> = RefCell::new(State::default());
    static UI: RefCell<Option<slint::Weak<AppWindow>>> = const { RefCell::new(None) };
    // casting to the Lumen app on a Samsung TV (src/cast.rs)
    static CAST: RefCell<Option<cast::Link>> = const { RefCell::new(None) };
    static CAST_TVS: RefCell<Vec<cast::Tv>> = const { RefCell::new(Vec::new()) };
    static CAST_TIMER: RefCell<Option<slint::Timer>> = const { RefCell::new(None) };
    /// what the TV plays, for the history
    static CAST_ENTRY: RefCell<Option<Entry>> = const { RefCell::new(None) };
    static CAST_SAVED: std::cell::Cell<Option<Instant>> = const { std::cell::Cell::new(None) };
    /// "Play on TV" was pressed before linking: play the details item once linked
    static CAST_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn with<R>(f: impl FnOnce(&mut State) -> R) -> R {
    STATE.with(|s| f(&mut s.borrow_mut()))
}

/// Run `work` on a background thread, then `done` on the UI thread.
fn bg<T: Send + 'static>(
    ui: &AppWindow,
    work: impl FnOnce() -> T + Send + 'static,
    done: impl FnOnce(&AppWindow, T) + Send + 'static,
) {
    let weak = ui.as_weak();
    std::thread::spawn(move || {
        let r = work();
        let _ = weak.upgrade_in_event_loop(move |ui| done(&ui, r));
    });
}

fn model<T: Clone + 'static>(v: Vec<T>) -> ModelRc<T> {
    ModelRc::new(VecModel::from(v))
}

fn fmt_time(t: f64) -> String {
    let t = t.max(0.0) as u64;
    let (h, m, s) = (t / 3600, (t / 60) % 60, t % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

// ------------------------------------------------------------------ browse

fn kind_of(tab: &str) -> Kind {
    match tab {
        "live" => Kind::Live,
        "series" => Kind::Series,
        _ => Kind::Movie,
    }
}

fn load_tab(ui: &AppWindow, tab: &str) {
    if tab != "live" {
        stop_preview(ui);
    }
    if tab == "mylist" {
        ui.set_tab(tab.into());
        ui.set_screen("browse".into());
        ui.set_in_series(false);
        ui.set_search("".into());
        ui.set_busy(false);
        with(|s| {
            s.tab = None;
            s.series = None;
            s.filter.clear();
        });
        render_mylist(ui, mylist_first_group());
        return;
    }
    let kind = kind_of(tab);
    ui.set_tab(tab.into());
    ui.set_screen("browse".into());
    ui.set_in_series(false);
    ui.set_search("".into());
    ui.set_categories(model(vec![]));
    ui.set_items(model(vec![]));
    ui.set_busy(true);
    ui.set_status("Loading categories…".into());
    let (client, gen) = with(|s| {
        s.tab = Some(kind);
        s.series = None;
        s.filter.clear();
        s.badge_filter.clear();
        s.gen += 1;
        (s.client.clone(), s.gen)
    });
    let Some(client) = client else { return };
    bg(ui, move || client.categories(kind), move |ui, r| {
        if with(|s| s.gen) != gen {
            return;
        }
        match r {
            Ok(cats) => {
                let pending = with(|s| s.pending_cat.take());
                let have_catalog = with(|s| s.catalog.is_some()) && kind != Kind::Live;
                let first = pending
                    .and_then(|id| cats.iter().position(|c| c.id == id))
                    .unwrap_or(if cats.len() > 1 && !have_catalog { 1 } else { 0 });
                with(|s| {
                    s.categories = cats;
                    s.cat_filter.clear();
                    s.cat_sel = first;
                });
                ui.set_cat_search("".into());
                render_categories(ui);
                load_category(ui, first as i32);
            }
            Err(e) => {
                ui.set_busy(false);
                ui.set_status(format!("Could not load categories: {e}").into());
            }
        }
    });
}

/// My list: Channels / Movies / Series groups (shown as pills), with counts.
/// No mixed "All" view: channel logos and posters need different tile shapes.
const MYLIST_GROUPS: [(&str, &str, &[&str]); 3] = [
    ("live", "Channels", &["live"]),
    ("movie", "Movies", &["movie"]),
    ("series", "Series", &["series", "episode"]),
];

/// First group that has something in it (Channels when everything is empty).
fn mylist_first_group() -> usize {
    with(|s| MYLIST_GROUPS.iter().position(|g| s.lib.favourites.iter().any(|e| g.2.contains(&e.kind.as_str()))).unwrap_or(0))
}

fn render_mylist(ui: &AppWindow, sel: usize) {
    let sel = sel.min(MYLIST_GROUPS.len() - 1);
    let rows: Vec<CategoryData> = with(|s| {
        s.gen += 1;
        s.cat_sel = sel;
        s.cat_view = (0..MYLIST_GROUPS.len()).collect();
        let favs = &s.lib.favourites;
        s.items = favs.iter().filter(|e| MYLIST_GROUPS[sel].2.contains(&e.kind.as_str())).map(|e| e.to_item()).collect();
        MYLIST_GROUPS
            .iter()
            .map(|(id, name, kinds)| {
                let n = favs.iter().filter(|e| kinds.contains(&e.kind.as_str())).count();
                CategoryData { id: (*id).into(), name: (*name).into(), count: n.to_string().into(), fav: false }
            })
            .collect()
    });
    ui.set_categories(model(rows));
    ui.set_selected_category(sel as i32);
    refresh_items(ui);
}

fn cat_tab(k: Option<Kind>) -> &'static str {
    match k {
        Some(Kind::Live) => "live",
        Some(Kind::Series) => "series",
        _ => "movies",
    }
}

/// ★ on a category row (index into the shown list): save / unsave it and re-pin.
fn toggle_fav_category(ui: &AppWindow, shown: i32) {
    let r = with(|s| {
        let i = *s.cat_view.get(shown as usize)?;
        let c = s.categories.get(i)?.clone();
        if c.id.is_empty() { return None; }
        let on = s.lib.toggle_fav_cat(cat_tab(s.tab), &c.id, &c.name);
        s.lib.save();
        Some((on, c.name))
    });
    let Some((on, name)) = r else { return };
    render_categories(ui);
    ui.set_status(if on { format!("Pinned \"{name}\" to the top") } else { format!("Unpinned \"{name}\"") }.into());
}

/// Category column: names + title counts (from the catalogue), filtered by the category search.
fn render_categories(ui: &AppWindow) {
    let (rows, sel) = with(|s| {
        let f = s.cat_filter.to_lowercase();
        let items: Option<&[Item]> = match (s.catalog.as_ref(), s.tab) {
            (Some(c), Some(Kind::Movie)) => Some(&c.movies),
            (Some(c), Some(Kind::Series)) => Some(&c.series),
            _ => None,
        };
        let mut counts: HashMap<&str, usize> = HashMap::new();
        if let Some(items) = items {
            for i in items {
                *counts.entry(i.category.as_str()).or_default() += 1;
            }
        }
        let total = items.map(|i| i.len()).unwrap_or(0);
        let tab = cat_tab(s.tab);
        let mut view: Vec<usize> = (0..s.categories.len()).filter(|&i| f.is_empty() || s.categories[i].name.to_lowercase().contains(&f)).collect();
        // "All …" stays first, then favourites (in the order saved), then the rest
        let lib = &s.lib;
        let cats = &s.categories;
        view.sort_by_key(|&i| {
            let c = &cats[i];
            if c.id.is_empty() { (0, 0) } else { lib.fav_cat_pos(tab, &c.id, &c.name).map(|p| (1, p)).unwrap_or((2, 0)) }
        });
        s.cat_view = view;
        let rows: Vec<CategoryData> = s
            .cat_view
            .iter()
            .map(|&i| {
                let c = &s.categories[i];
                let n = if c.id.is_empty() { total } else { counts.get(c.id.as_str()).copied().unwrap_or(0) };
                CategoryData { id: c.id.clone().into(), name: c.name.clone().into(), count: if items.is_some() { n.to_string() } else { String::new() }.into(),
                               fav: !c.id.is_empty() && s.lib.is_fav_cat(tab, &c.id, &c.name) }
            })
            .collect();
        let sel = s.cat_view.iter().position(|&i| i == s.cat_sel).map(|p| p as i32).unwrap_or(-1);
        (rows, sel)
    });
    ui.set_categories(model(rows));
    ui.set_selected_category(sel);
}

fn load_category(ui: &AppWindow, idx: i32) {
    if ui.get_tab() == "mylist" {
        render_mylist(ui, idx.max(0) as usize);
        return;
    }
    with(|s| s.cat_sel = idx.max(0) as usize);
    let shown_idx = with(|s| s.cat_view.iter().position(|&i| i == idx.max(0) as usize).map(|p| p as i32).unwrap_or(-1));
    ui.set_selected_category(shown_idx);
    ui.set_in_series(false);
    // movies / series: the catalogue is already in memory, no need to ask the server again
    let local = with(|s| {
        let cat = s.categories.get(idx as usize).map(|c| c.id.clone()).unwrap_or_default();
        let list = match (s.catalog.as_ref(), s.tab) {
            (Some(c), Some(Kind::Movie)) => &c.movies,
            (Some(c), Some(Kind::Series)) => &c.series,
            _ => return None,
        };
        Some(list.iter().filter(|i| cat.is_empty() || i.category == cat).cloned().collect::<Vec<Item>>())
    });
    if let Some(items) = local {
        with(|s| {
            s.gen += 1;
            s.series = None;
            s.items = items;
        });
        ui.set_busy(false);
        refresh_items(ui);
        return;
    }
    ui.set_busy(true);
    ui.set_status("Loading…".into());
    let (client, kind, cat, gen) = with(|s| {
        s.gen += 1;
        s.series = None;
        let cat = s.categories.get(idx as usize).map(|c| c.id.clone()).unwrap_or_default();
        (s.client.clone(), s.tab.unwrap_or(Kind::Movie), cat, s.gen)
    });
    let Some(client) = client else { return };
    bg(ui, move || client.items(kind, &cat), move |ui, r| {
        if with(|s| s.gen) != gen {
            return;
        }
        ui.set_busy(false);
        match r {
            Ok(items) => {
                with(|s| s.items = items);
                refresh_items(ui);
                // Live TV: start the first channel in the preview if nothing is playing yet
                if ui.get_tab() == "live" && with(|s| s.preview.is_none()) {
                    if let Some(first) = with(|s| s.shown.first().and_then(|&i| s.items.get(i).cloned())) {
                        preview_live(ui, first, 0);
                    }
                }
            }
            Err(e) => ui.set_status(format!("Could not load list: {e}").into()),
        }
    });
}

fn refresh_items(ui: &AppWindow) {
    let (rows, total, shown) = with(|s| {
        let source: Vec<Item> = match &s.series {
            Some(sv) => sv.seasons.iter().find(|(n, _)| *n == sv.selected).map(|(_, e)| e.clone()).unwrap_or_default(),
            None => s.items.clone(),
        };
        let f = s.filter.to_lowercase();
        // badge pills (Movies / Series only): services found in this list + 4K, with counts
        let pills_on = s.series.is_none() && matches!(s.tab, Some(Kind::Movie) | Some(Kind::Series));
        let marks: Vec<xtream::Badges> = if pills_on { source.iter().map(|it| xtream::badges(&it.tag, &it.name)).collect() } else { Vec::new() };
        let mut pills: Vec<(String, usize)> = Vec::new();
        for b in &marks {
            if !b.service.is_empty() {
                match pills.iter_mut().find(|(n, _)| n == b.service) {
                    Some(p) => p.1 += 1,
                    None => pills.push((b.service.to_string(), 1)),
                }
            }
        }
        pills.sort_by(|a, b| b.1.cmp(&a.1));
        let uhd = marks.iter().filter(|b| b.uhd).count();
        if uhd > 0 {
            pills.insert(0, ("4K".into(), uhd));
        }
        let bf = s.badge_filter.clone();
        if !bf.is_empty() && !pills.iter().any(|(n, _)| *n == bf) {
            pills.push((bf.clone(), 0));
        }
        s.badge_pills = if pills.is_empty() { Vec::new() } else { pills };
        let keep = |i: usize| bf.is_empty() || marks.get(i).map(|b| if bf == "4K" { b.uhd } else { b.service == bf }).unwrap_or(true);
        s.shown = (0..source.len()).filter(|&i| keep(i) && (f.is_empty() || source[i].name.to_lowercase().contains(&f))).collect();
        if s.series.is_none() {
            match s.sort.as_str() {
                // by release: premiere date (series) or year from the title (movies);
                // ties (same year, no exact date) -> most recently added first; undated titles last
                "newest" => s.shown.sort_by(|&a, &b| {
                    let key = |it: &Item| {
                        let date = if it.released.is_empty() { it.year.clone() } else { it.released.clone() };
                        (date, it.added)
                    };
                    key(&source[b]).cmp(&key(&source[a]))
                }),
                "rating" => s.shown.sort_by(|&a, &b| source[b].rating.partial_cmp(&source[a].rating).unwrap_or(std::cmp::Ordering::Equal)),
                "az" => s.shown.sort_by_cached_key(|&i| source[i].name.to_lowercase()),
                _ => {}
            }
        }
        let rows: Vec<ItemData> = s
            .shown
            .iter()
            .map(|&i| {
                let it = &source[i];
                let name = if it.kind == Kind::Episode {
                    format!("{}  {}", it.detail, if it.name.is_empty() { "Episode".into() } else { it.name.clone() })
                } else {
                    it.name.clone()
                };
                let img = images::peek(&it.image);
                let kind = library::kind_str(it.kind);
                let series_id = s.series.as_ref().map(|sv| sv.id.as_str()).unwrap_or("");
                let progress = item_progress(&s.lib, it, series_id);
                let mut d = ItemData {
                    name: name.into(),
                    detail: if it.kind == Kind::Episode { SharedString::new() } else { it.detail.clone().into() },
                    kind: it.kind.as_str().into(),
                    has_image: img.is_some(),
                    image: img.unwrap_or_default(),
                    fav: s.lib.is_fav(kind, &it.id),
                    progress,
                    sub: SharedString::new(),
                    ..Default::default()
                };
                set_badges(&mut d, &it.tag, &it.name);
                d
            })
            .collect();
        s.row_urls = s.shown.iter().map(|&i| source[i].image.clone()).collect();
        (rows, source.len(), s.shown.len())
    });
    let m = Rc::new(VecModel::from(rows));
    with(|s| s.rows = Some(m.clone()));
    ui.set_items(ModelRc::from(m));
    let (pills, bf) = with(|s| (s.badge_pills.clone(), s.badge_filter.clone()));
    ui.set_badge_filters(model(pills.into_iter().map(|(n, c)| CategoryData { id: n.clone().into(), name: n.into(), count: fmt_count(c).into(), fav: false }).collect()));
    ui.set_badge_filter(bf.into());
    request_images(0, 60);
    ui.set_status(if shown == total { format!("{total} {}", if total == 1 { "item" } else { "items" }) } else { format!("{shown} of {total}") }.into());
}

/// Ask for the posters of rows [start, start+count) (called as the grid scrolls).
fn request_images(start: i32, count: i32) {
    let todo: Vec<(usize, String)> = with(|s| {
        let start = start.max(0) as usize;
        let end = (start + count.max(0) as usize).min(s.row_urls.len());
        (start..end).map(|i| (i, s.row_urls[i].clone())).collect()
    });
    for (i, url) in todo {
        if let Some(img) = images::get(&url) {
            set_row_image(i, img);
        }
    }
    // look ahead: the next few rows below, so they're ready when scrolled to
    let ahead: Vec<String> = with(|s| {
        let from = (start.max(0) + count.max(0)) as usize;
        let to = (from + (count.max(1) as usize) * PREFETCH_ROWS).min(s.row_urls.len());
        s.row_urls.get(from..to).map(|u| u.to_vec()).unwrap_or_default()
    });
    for url in ahead {
        images::prefetch(&url);
    }
}

/// Rows of posters loaded ahead of the visible ones while scrolling.
const PREFETCH_ROWS: usize = 3;
/// Posters warmed up for the first screen of Movies / Series once the catalogue is in.
const WARM_POSTERS: usize = 80;

/// Watched fraction (0..1) to draw under a card, 0 when never started.
fn item_progress(lib: &Library, it: &Item, series_id: &str) -> f32 {
    let key = match it.kind {
        Kind::Episode => format!("series:{series_id}"),
        k => format!("{}:{}", library::kind_str(k), it.id),
    };
    lib.history
        .iter()
        .find(|h| h.key() == key && h.id == it.id && h.duration > 0.0)
        .map(|h| if h.finished() { 1.0 } else { (h.position / h.duration) as f32 })
        .unwrap_or(0.0)
}

fn on_image_loaded(url: &str, img: &slint::Image) {
    let idx: Vec<usize> = with(|s| s.row_urls.iter().enumerate().filter(|(_, u)| u.as_str() == url).map(|(i, _)| i).collect());
    for i in idx {
        set_row_image(i, img.clone());
    }
    let dimg = with(|s| s.details.as_ref().map(|d| (d.backdrop_key == url, d.poster_key == url, d.eps.clone())));
    if let Some((is_back, is_poster, eps)) = dimg {
        if is_back || is_poster {
            if let Some(ui) = UI.with(|u| u.borrow().as_ref().and_then(|w| w.upgrade())) {
                let mut d = ui.get_details();
                if is_back { d.backdrop = img.clone(); d.has_backdrop = true; }
                if is_poster { d.poster = img.clone(); d.has_poster = true; }
                ui.set_details(d);
            }
        }
        if let Some((m, urls)) = eps {
            for (i, u) in urls.iter().enumerate() {
                if u == url {
                    if let Some(mut row) = m.row_data(i) {
                        row.image = img.clone();
                        row.has_image = true;
                        m.set_row_data(i, row);
                    }
                }
            }
        }
    }
    let hero = with(|s| s.hero_model.clone());
    if let Some((m, urls)) = hero {
        for (i, u) in urls.iter().enumerate() {
            if u == url {
                if let Some(mut row) = m.row_data(i) {
                    row.image = img.clone();
                    row.has_image = true;
                    m.set_row_data(i, row);
                }
            }
        }
    }
    let homes = with(|s| s.home_models.clone());
    for (_, m, urls) in homes {
        for (i, u) in urls.iter().enumerate() {
            if u == url {
                if let Some(mut row) = m.row_data(i) {
                    row.image = img.clone();
                    row.has_image = true;
                    m.set_row_data(i, row);
                }
            }
        }
    }
}

fn set_row_image(i: usize, img: slint::Image) {
    let m = with(|s| s.rows.clone());
    if let Some(m) = m {
        if let Some(mut row) = m.row_data(i) {
            if !row.has_image {
                row.image = img;
                row.has_image = true;
                m.set_row_data(i, row);
            }
        }
    }
}

fn open_item(ui: &AppWindow, row: i32) {
    let item = with(|s| {
        let idx = *s.shown.get(row as usize)?;
        match &s.series {
            Some(sv) => sv.seasons.iter().find(|(n, _)| *n == sv.selected).and_then(|(_, e)| e.get(idx).cloned()),
            None => s.items.get(idx).cloned(),
        }
    });
    let Some(item) = item else { return };
    match item.kind {
        Kind::Series | Kind::Movie => open_details(ui, item),
        Kind::Live if ui.get_tab() == "live" => preview_live(ui, item, row),
        _ => play(ui, item),
    }
}

#[allow(dead_code)] // old in-grid episode list; the details page replaced it
fn open_series(ui: &AppWindow, series: Item) {
    ui.set_busy(true);
    ui.set_status("Loading episodes…".into());
    let client = with(|s| s.client.clone());
    let Some(client) = client else { return };
    let id = series.id.clone();
    bg(ui, move || client.series_episodes(&id), move |ui, r| {
        ui.set_busy(false);
        match r {
            Ok((seasons, tmdb)) if !seasons.is_empty() => {
                let first = seasons[0].0;
                let mut seasons = seasons;
                for (_, eps) in seasons.iter_mut() {
                    for e in eps.iter_mut() {
                        if e.tmdb.is_empty() {
                            e.tmdb = if tmdb.is_empty() { series.tmdb.clone() } else { tmdb.clone() };
                        }
                    }
                }
                ui.set_seasons(model(seasons.iter().map(|(n, _)| *n).collect()));
                ui.set_selected_season(first);
                ui.set_series_name(series.name.clone().into());
                ui.set_in_series(true);
                ui.set_search("".into());
                with(|s| {
                    s.filter.clear();
                    s.series = Some(SeriesView { id: series.id.clone(), image: series.image.clone(), name: series.name.clone(), seasons, selected: first });
                });
                refresh_items(ui);
            }
            Ok(_) => ui.set_status("This series has no episodes".into()),
            Err(e) => ui.set_status(format!("Could not load episodes: {e}").into()),
        }
    });
}

// ------------------------------------------------------------------ playback

fn play(ui: &AppWindow, item: Item) {
    let ctx = with(|s| {
        if item.kind != Kind::Episode {
            return None;
        }
        s.series.as_ref().map(|sv| SeriesCtx { id: sv.id.clone(), name: sv.name.clone(), image: sv.image.clone(), seasons: sv.seasons.clone() })
    });
    play_with_ctx(ui, item, ctx);
}

/// Play an item; `ctx` is the series it belongs to (episodes). Resumes from history.
fn play_with_ctx(ui: &AppWindow, item: Item, ctx: Option<SeriesCtx>) {
    if with(|s| s.preview.take()).is_some() {
        ui.set_live_preview(false);
        set_video_margins(ui, false);
    }
    let screen = ui.get_screen().to_string();
    let url = with(|s| {
        if screen != "player" {
            s.return_to = screen.clone();
        }
        let kind = library::kind_str(item.kind);
        let series_id = ctx.as_ref().map(|c| c.id.as_str()).unwrap_or("");
        s.resume_at = if item.kind == Kind::Live || s.skip_resume { 0.0 } else { s.lib.resume_position(kind, &item.id, series_id).unwrap_or(0.0) };
        s.skip_resume = false;
        s.ctx = ctx.clone();
        s.last_record = None;
        s.client.as_ref().map(|c| c.stream_url(&item)).unwrap_or_else(|| item.id.clone())
    });
    let series_name = ctx.as_ref().map(|c| c.name.clone());
    let (title, sub) = match (&series_name, item.kind) {
        (Some(n), Kind::Episode) => (
            xtream::display_name(n),
            if item.name.is_empty() || item.name.contains(&item.detail) { item.detail.clone() } else { format!("{}  ·  {}", item.detail, item.name) },
        ),
        _ => (item.name.clone(), String::new()),
    };
    // linked to a TV: it plays there, this window is the remote
    if CAST.with(|c| c.borrow().is_some()) {
        let mut e = Entry::from_item(&item);
        if let Some(c) = &ctx {
            e.series_id = c.id.clone();
            e.series_name = c.name.clone();
            e.series_image = c.image.clone();
        }
        let start = with(|s| s.resume_at);
        e.position = start;
        cast_send(cast::Cmd::Play { url, title: title.clone(), sub: sub.clone(), start, live: item.kind == Kind::Live, id: item.id.clone() });
        if item.kind != Kind::Live {
            let (t, year) = subs::clean_title(if item.kind == Kind::Episode { &title } else { &item.name });
            cast_send(cast::Cmd::Subquery { title: t, year: year.or_else(|| item.year.parse().ok()).unwrap_or(0), tmdb: item.tmdb.clone(), season: item.season, episode: item.episode });
        }
        CAST_ENTRY.with(|c| *c.borrow_mut() = Some(e));
        with(|s| s.ctx = ctx.clone());
        ui.set_c_title(title.into());
        ui.set_c_sub(sub.into());
        ui.set_c_live(item.kind == Kind::Live);
        ui.set_c_state("loading".into());
        ui.set_c_pos(0.0);
        ui.set_c_dur(0.0);
        return;
    }
    let has_next = ctx.as_ref().map(|c| next_episode_of(c, &item).is_some()).unwrap_or(false);
    let over = match (&series_name, item.kind) {
        (Some(_), Kind::Episode) => format!("SEASON {}  ·  EPISODE {}", item.season, item.episode),
        _ => item.year.clone(),
    };
    start_playback(ui, &url, &title, item, series_name);
    ui.set_now_sub(sub.into());
    ui.set_now_over(over.into());
    ui.set_has_next(has_next);
    ui.set_ended(false);
}

// ---------------- casting to the TV

fn cast_send(c: cast::Cmd) {
    CAST.with(|l| {
        if let Some(l) = l.borrow().as_ref() {
            l.send(c);
        }
    });
}

/// The cast dialog: look for TVs (unless already linked).
fn open_cast(ui: &AppWindow) {
    ui.set_cast_open(true);
    ui.set_cast_msg("".into());
    if ui.get_cast_on() || ui.get_cast_searching() {
        return;
    }
    ui.set_cast_searching(true);
    bg(ui, || cast::discover(Duration::from_secs(3)), |ui, tvs| {
        ui.set_cast_searching(false);
        let names: Vec<SharedString> = tvs.iter().map(|t| SharedString::from(t.name.as_str())).collect();
        CAST_TVS.with(|t| *t.borrow_mut() = tvs);
        ui.set_cast_tvs(model(names));
    });
}

fn cast_connect(ui: &AppWindow, tv: cast::Tv) {
    cast_drop(ui, "");
    ui.set_cast_tv(tv.name.clone().into());
    ui.set_cast_busy("Opening Lumen on the TV…".into());
    let pc = std::env::var("COMPUTERNAME").map(|n| format!("Lumen on {n}")).unwrap_or_else(|_| "Lumen on PC".into());
    CAST.with(|c| *c.borrow_mut() = Some(cast::Link::open(tv, &pc)));
    let t = slint::Timer::default();
    let w = ui.as_weak();
    t.start(slint::TimerMode::Repeated, Duration::from_millis(250), move || {
        if let Some(ui) = w.upgrade() {
            cast_poll(&ui);
        }
    });
    CAST_TIMER.with(|c| *c.borrow_mut() = Some(t));
}

/// Unlink; `why` is shown in the dialog when it was not asked for.
fn cast_drop(ui: &AppWindow, why: &str) {
    cast_save(true);
    CAST.with(|c| c.borrow_mut().take());
    CAST_TIMER.with(|c| c.borrow_mut().take());
    CAST_ENTRY.with(|c| c.borrow_mut().take());
    ui.set_cast_on(false);
    ui.set_cast_busy("".into());
    ui.set_cast_msg(why.into());
    ui.set_c_title("".into());
    ui.set_c_state("".into());
}

/// What the TV has played goes into the history like local playback.
fn cast_save(to_disk: bool) {
    let Some(e) = CAST_ENTRY.with(|c| c.borrow().clone()) else { return };
    if e.position < 5.0 || e.kind == "live" {
        return;
    }
    with(|s| {
        s.lib.record(e);
        if to_disk {
            s.lib.save();
        }
    });
}

fn cast_poll(ui: &AppWindow) {
    let evs: Vec<cast::Event> = CAST.with(|c| c.borrow().as_ref().map(|l| l.events.try_iter().collect()).unwrap_or_default());
    for ev in evs {
        match ev {
            cast::Event::Connecting(m) => ui.set_cast_busy(m.into()),
            cast::Event::Connected => {
                ui.set_cast_on(true);
                ui.set_cast_busy("".into());
                ui.set_cast_open(false);
                // the TV signs in with this account (first start, or a different account)
                let cfg = Config::load();
                if let Some(a) = cfg.account.clone() {
                    cast_send(cast::Cmd::login(&cfg, a));
                }
                if CAST_PENDING.with(|p| p.replace(false)) && ui.get_screen() == "details" {
                    ui.invoke_details_play(false);
                    continue;
                }
                // something playing here moves to the TV, from where it is
                let playing = with(|s| s.playing.clone().filter(|i| !i.ext.is_empty()).map(|i| (i, s.ctx.clone())));
                if ui.get_screen() == "player" {
                    if let Some((item, ctx)) = playing {
                        stop_playback(ui); // saves the position, so the TV resumes from it
                        play_with_ctx(ui, item, ctx);
                    }
                }
            }
            cast::Event::State(st) => {
                ui.set_c_state(st.state.clone().into());
                if !st.title.is_empty() {
                    ui.set_c_title(st.title.clone().into());
                    ui.set_c_sub(st.sub.clone().into());
                    ui.set_c_live(st.live);
                }
                ui.set_c_pos(st.pos as f32);
                ui.set_c_dur(st.dur as f32);
                ui.set_c_pos_text(fmt_time(st.pos).into());
                ui.set_c_dur_text(fmt_time(st.dur).into());
                ui.set_cast_msg(if st.state == "error" { "The TV couldn't play this.".into() } else { SharedString::new() });
                CAST_ENTRY.with(|c| {
                    if let Some(e) = c.borrow_mut().as_mut() {
                        if st.pos > 0.0 { e.position = st.pos; }
                        if st.dur > 0.0 { e.duration = st.dur; }
                    }
                });
                if st.state == "idle" || st.state == "ended" {
                    cast_save(true);
                    CAST_ENTRY.with(|c| c.borrow_mut().take());
                    ui.set_c_title("".into());
                } else if CAST_SAVED.with(|c| c.get()).is_none_or(|t| t.elapsed() > Duration::from_secs(30)) {
                    CAST_SAVED.with(|c| c.set(Some(Instant::now())));
                    cast_save(true);
                }
            }
            cast::Event::Lost(m) => {
                cast_drop(ui, &m);
                ui.set_cast_open(true);
            }
        }
    }
}

fn next_episode_of(ctx: &SeriesCtx, cur: &Item) -> Option<Item> {
    let all: Vec<&Item> = ctx.seasons.iter().flat_map(|(_, e)| e.iter()).collect();
    let pos = all.iter().position(|e| e.id == cur.id)
        .or_else(|| all.iter().position(|e| e.season == cur.season && e.episode == cur.episode))?;
    all.get(pos + 1).map(|e| (*e).clone())
}

fn play_next_episode(ui: &AppWindow) {
    let next = with(|s| {
        let (ctx, cur) = (s.ctx.clone()?, s.playing.clone()?);
        next_episode_of(&ctx, &cur).map(|n| (n, ctx))
    });
    if let Some((item, ctx)) = next {
        save_progress(true);
        play_with_ctx(ui, item, Some(ctx));
    }
}

/// Record the current position in the history (and write the file when `to_disk`).
fn save_progress(to_disk: bool) {
    let pos = MPV.with(|m| m.borrow().as_ref().and_then(|m| Some((m.get_f64("time-pos")?, m.get_f64("duration").unwrap_or(0.0)))));
    with(|s| {
        let Some(item) = s.playing.clone() else { return };
        if item.kind == Kind::Live || item.ext.is_empty() {
            return; // live channels and --play test files are not kept in history
        }
        if let Some((p, d)) = pos {
            let mut e = Entry::from_item(&item);
            e.position = p;
            e.duration = d;
            if let Some(c) = &s.ctx {
                e.series_id = c.id.clone();
                e.series_name = c.name.clone();
                e.series_image = c.image.clone();
            }
            s.lib.record(e);
            s.last_record = Some(Instant::now());
        }
        if to_disk {
            s.lib.save();
            s.last_disk_save = Some(Instant::now());
        }
    });
}

fn start_playback(ui: &AppWindow, url: &str, title: &str, item: Item, series_name: Option<String>) {
    ui.set_now_playing(title.into());
    ui.set_is_live(item.kind == Kind::Live);
    ui.set_position(0.0);
    ui.set_duration(0.0);
    ui.set_time_text("".into());
    ui.set_player_msg("Loading…".into());
    ui.set_controls_visible(true);
    ui.set_subs_open(false);
    ui.set_active_sub("".into());
    ui.set_sub_results(model(vec![]));
    ui.set_sub_status("".into());
    ui.set_screen("player".into());

    // subtitle query defaults
    let raw = series_name.clone().unwrap_or_else(|| item.name.clone());
    let (clean, year) = subs::clean_title(&raw);
    ui.set_sub_title(clean.clone().into());
    let is_ep = item.kind == Kind::Episode;
    ui.set_sub_season(if is_ep { item.season.to_string() } else { String::new() }.into());
    ui.set_sub_episode(if is_ep { item.episode.to_string() } else { String::new() }.into());
    let tmdb = (!item.tmdb.is_empty()).then(|| item.tmdb.clone());
    ui.set_sub_match(tmdb.as_ref().map(|t| format!("✓ Exact match by TMDB id {t}")).unwrap_or_default().into());

    ui.set_online_hint("".into());
    refresh_player_langs(ui);
    ui.set_sub_delay_text("0.0 s".into());
    ui.set_tracks_open(false);
    ui.set_audio_tracks(model(vec![]));
    ui.set_sub_tracks(model(vec![]));
    let langs = with(|s| {
        s.sub_auto_pending = item.kind != Kind::Live;
        s.track_count = -1;
        s.playing = Some(item.clone());
        s.play_started = Some(Instant::now());
        s.play_ok = false;
        s.last_activity = Some(Instant::now());
        s.sub_results.clear();
        s.sub_query = subs::Query {
            title: clean,
            year,
            tmdb: tmdb.clone(),
            season: if is_ep { item.season } else { 0 },
            episode: if is_ep { item.episode } else { 0 },
            langs: s.cfg.sub_langs.clone(),
        };
        s.cfg.sub_langs.clone()
    });
    let _ = langs;

    // mpv can only open its video output once our GL render context exists;
    // if the window hasn't rendered yet, the file is loaded right after setup.
    let ready = MPV.with(|m| m.borrow().as_ref().map(|m| m.has_render_context()).unwrap_or(false));
    if ready {
        load_url(ui, url);
    } else {
        PENDING_URL.with(|p| *p.borrow_mut() = Some(url.to_string()));
    }
    ui.window().request_redraw();

    // Movies: look up the TMDB id for exact subtitle matching, then auto-search.
    let client = with(|s| s.client.clone());
    if item.kind == Kind::Movie && tmdb.is_none() {
        if let Some(c) = client {
            let id = item.id.clone();
            bg(ui, move || c.movie_tmdb(&id), |ui, t| {
                if let Some(t) = t {
                    ui.set_sub_match(format!("✓ Exact match by TMDB id {t}").into());
                    with(|s| s.sub_query.tmdb = Some(t));
                }
            });
        }
    }
}

fn load_url(ui: &AppWindow, url: &str) {
    MPV.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            m.set_property("pause", "no");
            let auto = with(|s| {
                s.hw_decided = false;
                s.hw_reason.clear();
                let auto = s.cfg.hwdec_mode == "auto";
                if auto { s.hw_on = false; }
                auto
            });
            if auto && std::env::var("FERRO_HWDEC").is_err() {
                set_hw(m, false);
            }
            let (at, langs, subs_on) = with(|s| (s.resume_at, s.cfg.sub_langs.clone(), s.cfg.subs_default));
            m.set_property("slang", &mpv_slang(&langs));
            m.set_property("sid", if subs_on { "auto" } else { "no" });
            m.set_property("start", &if at > 0.0 { format!("{at:.0}") } else { "none".to_string() });
            if at > 0.0 {
                ui.set_player_msg(format!("Resuming at {}", fmt_time(at)).into());
            }
            if let Err(e) = m.command(&["loadfile", url, "replace"]) {
                ui.set_player_msg(e.into());
            }
        }
    });
}

/// mpv `slang` list for the user's subtitle languages, e.g. pt-PT -> "pt-PT,pt,por".
fn mpv_slang(langs: &[String]) -> String {
    let mut out: Vec<String> = Vec::new();
    for l in langs {
        let base = l.split('-').next().unwrap_or(l).to_lowercase();
        let three = match base.as_str() {
            "pt" => "por", "en" => "eng", "es" => "spa", "fr" => "fre,fra", "de" => "ger,deu", "it" => "ita",
            "nl" => "dut,nld", "pl" => "pol", "ro" => "rum,ron", "tr" => "tur", "ru" => "rus", "ar" => "ara",
            _ => "",
        };
        if l.eq_ignore_ascii_case("pt-BR") {
            out.push("pob".into());
        }
        for c in [l.as_str(), base.as_str()].into_iter().chain(three.split(',')) {
            if !c.is_empty() && !out.iter().any(|o| o.eq_ignore_ascii_case(c)) {
                out.push(c.to_string());
            }
        }
    }
    if out.is_empty() { "no".into() } else { out.join(",") }
}

fn stop_playback(ui: &AppWindow) {
    if with(|s| s.preview.is_some()) && ui.get_screen() == "player" {
        if ui.window().is_fullscreen() {
            ui.window().set_fullscreen(false);
        }
        ui.set_screen("browse".into());
        set_video_margins(ui, true);
        return;
    }
    save_progress(true);
    PENDING_URL.with(|p| p.borrow_mut().take());
    MPV.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            let _ = m.command(&["stop"]);
        }
    });
    with(|s| s.playing = None);
    if ui.window().is_fullscreen() {
        ui.window().set_fullscreen(false);
    }
    let (has_client, back) = with(|s| (s.client.is_some(), s.return_to.clone()));
    if !has_client {
        ui.set_screen("login".into());
    } else if back == "home" {
        go_home(ui);
    } else if back == "details" && with(|s| s.details.is_some()) {
        ui.set_screen("details".into());
        render_details(ui);
    } else {
        ui.set_screen("browse".into());
        refresh_items(ui); // updates progress bars
    }
}

// ------------------------------------------------------------------ live preview

/// Squeeze mpv's picture into the preview box (on = true) or back to the full window.
fn set_video_margins(ui: &AppWindow, on: bool) {
    let (w, h) = (ui.get_win_w().max(1.0), ui.get_win_h().max(1.0));
    let r = if on {
        let (x, y, pw, ph) = (ui.get_pv_x(), ui.get_pv_y(), ui.get_pv_w(), ui.get_pv_h());
        [x / w, (w - x - pw) / w, y / h, (h - y - ph) / h]
    } else {
        [0.0; 4]
    };
    let key = r.map(|v| (v * 10000.0) as i32);
    if with(|s| std::mem::replace(&mut s.margins, key) == key) {
        return;
    }
    MPV.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            for (name, v) in ["video-margin-ratio-left", "video-margin-ratio-right", "video-margin-ratio-top", "video-margin-ratio-bottom"].iter().zip(r) {
                m.set_property(name, &format!("{:.4}", v.clamp(0.0, 0.95)));
            }
        }
    });
}

fn preview_live(ui: &AppWindow, item: Item, row: i32) {
    ui.set_live_selected(row);
    if with(|s| s.preview.as_ref().map(|p| p.id == item.id).unwrap_or(false)) {
        return;
    }
    let url = with(|s| {
        s.preview = Some(item.clone());
        s.playing = Some(item.clone());
        s.ctx = None;
        s.play_started = Some(Instant::now());
        s.play_ok = false;
        s.resume_at = 0.0;
        s.sub_auto_pending = false;
        s.client.as_ref().map(|c| c.stream_url(&item)).unwrap_or_default()
    });
    ui.set_preview_title(item.name.clone().into());
    ui.set_epg(model(vec![]));
    load_epg(ui);
    ui.set_preview_fav(with(|s| s.lib.is_fav("live", &item.id)));
    ui.set_player_msg("Loading…".into());
    ui.set_live_preview(true);
    with(|s| s.margins = [-1; 4]);
    set_video_margins(ui, true);
    let ready = MPV.with(|m| m.borrow().as_ref().map(|m| m.has_render_context()).unwrap_or(false));
    if ready {
        load_url(ui, &url);
    } else {
        PENDING_URL.with(|p| *p.borrow_mut() = Some(url));
    }
    ui.window().request_redraw();
}

/// TV guide for the channel in the preview: the XMLTV guide when we have it, else the API.
fn load_epg(ui: &AppWindow) {
    let Some((client, id, epg_id, name, xml)) = with(|s| {
        s.epg_fetched = Some(Instant::now());
        let p = s.preview.as_ref()?;
        Some((s.client.clone()?, p.id.clone(), p.epg_id.clone(), p.name.clone(), s.xmltv.clone()))
    }) else { return };
    if let Some(list) = xml.as_ref().and_then(|m| m.lookup(&epg_id, &name)) {
        let list = list.clone();
        with(|s| s.epg = list);
        render_epg(ui);
        return;
    }
    if xml.is_none() {
        load_xmltv(ui);
    }
    let for_id = id.clone();
    bg(ui, move || client.short_epg(&id, 12), move |ui, list| {
        if with(|s| s.preview.as_ref().map(|p| p.id != for_id).unwrap_or(true)) || (list.is_empty() && with(|s| !s.epg.is_empty())) {
            return;
        }
        with(|s| s.epg = list);
        render_epg(ui);
    });
}

fn load_xmltv(ui: &AppWindow) {
    let Some(client) = with(|s| {
        if s.xmltv.is_some() || s.xmltv_loading {
            return None;
        }
        s.xmltv_loading = true;
        s.client.clone()
    }) else { return };
    ui.set_epg_loading(true);
    let key = cache_key();
    bg(ui, move || {
        if let Some(g) = home::load_guide(&key) {
            return Ok(g);
        }
        let r = client.xmltv();
        if let Ok(g) = &r {
            home::save_guide(&key, g);
        }
        r
    }, |ui, r| {
        ui.set_epg_loading(false);
        with(|s| s.xmltv_loading = false);
        let map = r.unwrap_or_else(|e| {
            if std::env::var("FERRO_EPG_DUMP").is_ok() {
                let _ = std::fs::write(std::env::temp_dir().join("ferro-xmltv-error.txt"), &e);
            }
            eprintln!("xmltv: {e}");
            xtream::XmlTv::default()
        });
        with(|s| s.xmltv = Some(Rc::new(map)));
        load_epg(ui);
    });
}

fn render_epg(ui: &AppWindow) {
    use chrono::{Local, TimeZone};
    let now = chrono::Utc::now().timestamp();
    let hm = |t: i64| Local.timestamp_opt(t, 0).single().map(|d| d.format("%H:%M").to_string()).unwrap_or_default();
    let rows: Vec<EpgData> = with(|s| {
        s.epg
            .iter()
            .filter(|e| e.end > now)
            .take(10) // what's on now + the next few, not the whole 36 h
            .map(|e| {
                let live = e.start <= now && now < e.end;
                EpgData {
                    time: format!("{} – {}", hm(e.start), hm(e.end)).into(),
                    title: e.title.clone().into(),
                    desc: e.desc.clone().into(),
                    now: live,
                    progress: if live { (now - e.start) as f32 / (e.end - e.start).max(1) as f32 } else { 0.0 },
                }
            })
            .collect()
    });
    ui.set_epg_empty(rows.is_empty());
    ui.set_epg(model(rows));
}

/// From the preview to the full player, without reloading the stream.
fn watch_preview(ui: &AppWindow) {
    let Some(item) = with(|s| s.preview.clone()) else { return };
    ui.set_now_playing(item.name.clone().into());
    ui.set_now_sub("".into());
    ui.set_now_over("LIVE TV".into());
    ui.set_is_live(true);
    ui.set_has_next(false);
    ui.set_ended(false);
    ui.set_controls_visible(true);
    ui.set_subs_open(false);
    ui.set_tracks_open(false);
    with(|s| s.last_activity = Some(Instant::now()));
    set_video_margins(ui, false);
    ui.set_screen("player".into());
}

fn stop_preview(ui: &AppWindow) {
    if with(|s| s.preview.take()).is_none() {
        return;
    }
    MPV.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            let _ = m.command(&["stop"]);
        }
    });
    with(|s| s.playing = None);
    ui.set_live_preview(false);
    ui.set_live_selected(-1);
    set_video_margins(ui, false);
}

fn preview_fav(ui: &AppWindow) {
    let Some(item) = with(|s| s.preview.clone()) else { return };
    let on = with(|s| {
        let on = s.lib.toggle_fav(Entry::from_item(&item));
        s.lib.save();
        on
    });
    ui.set_preview_fav(on);
    // keep the channel row's ★ in step
    let row = ui.get_live_selected();
    if let (Some(m), true) = (with(|s| s.rows.clone()), row >= 0) {
        if let Some(mut d) = m.row_data(row as usize) {
            d.fav = on;
            m.set_row_data(row as usize, d);
        }
    }
    ui.set_status(if on { format!("Added \"{}\" to My list", item.name) } else { format!("Removed \"{}\" from My list", item.name) }.into());
}

// ------------------------------------------------------------------ home

fn entry_card(e: &Entry, continue_row: bool) -> (ItemData, String) {
    let is_ep = e.kind == "episode";
    // continue watching uses wide cards: episode still / movie art; favourites use posters
    let url = if is_ep && (!continue_row || e.image.is_empty()) && !e.series_image.is_empty() { e.series_image.clone() } else { e.image.clone() };
    let img = images::get(&url);
    let left = (e.duration - e.position).max(0.0);
    let sub = if !continue_row {
        String::new()
    } else if is_ep && e.finished() {
        format!("Up next after S{:02}E{:02}", e.season, e.episode)
    } else if is_ep {
        format!("S{:02}E{:02}  ·  {} min left", e.season, e.episode, (left / 60.0).ceil() as i64)
    } else {
        format!("{} min left", (left / 60.0).ceil() as i64)
    };
    let data = ItemData {
        name: if is_ep { xtream::display_name(&e.series_name) } else if e.kind == "live" { e.name.clone() } else { xtream::display_name(&e.name) }.into(),
        detail: SharedString::new(),
        kind: if is_ep { "series".into() } else { e.kind.clone().into() },
        has_image: img.is_some(),
        image: img.unwrap_or_default(),
        fav: false,
        progress: if continue_row && e.duration > 0.0 && !(is_ep && e.finished()) { (e.position / e.duration) as f32 } else { 0.0 },
        sub: sub.into(),
        ..Default::default()
    };
    let mut data = data;
    if !continue_row && !is_ep {
        set_badges(&mut data, &e.tag, &e.name);
    }
    (data, url)
}

/// Poster badges from the provider tag: service name + colour, 4K, CAM.
fn set_badges(d: &mut ItemData, tag: &str, name: &str) {
    let b = xtream::badges(tag, name);
    d.badge = b.service.into();
    d.badge_color = service_color(b.service);
    d.uhd = b.uhd;
    d.cam = b.cam;
}

fn service_color(service: &str) -> slint::Color {
    let rgb = match service {
        "Netflix" => 0xe50914,
        "Prime Video" => 0x00a8e1,
        "Disney+" => 0x1a3cc8,
        "Apple TV+" => 0x3a3a3c,
        "Paramount+" | "Paramount" => 0x0064ff,
        "Viaplay" => 0xd6006f,
        "Discovery+" => 0x2175d9,
        "Nickelodeon" => 0xf57b20,
        "Sky" => 0x6b2fbf,
        "Peacock" => 0x111111,
        "Crunchyroll" => 0xf47521,
        "Showtime" => 0xb10000,
        "Marvel" => 0xc8102e,
        "DreamWorks" => 0x1e5fa8,
        _ => 0x4a5263,
    };
    slint::Color::from_rgb_u8((rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8)
}

fn item_card(it: &Item, lib: &Library) -> (ItemData, String) {
    let img = images::get(&it.image);
    let data = ItemData {
        name: it.name.clone().into(),
        detail: if it.rating > 0.0 { format!("★ {:.1}", it.rating) } else { String::new() }.into(),
        kind: it.kind.as_str().into(),
        has_image: img.is_some(),
        image: img.unwrap_or_default(),
        fav: lib.is_fav(library::kind_str(it.kind), &it.id),
        progress: item_progress(lib, it, ""),
        sub: if it.kind == Kind::Series { it.year.clone() } else { String::new() }.into(),
        ..Default::default()
    };
    let mut data = data;
    set_badges(&mut data, &it.tag, &it.name);
    (data, it.image.clone())
}

fn set_section(ui: &AppWindow, sec: i32, rows: Vec<ItemData>, urls: Vec<String>) {
    let m = Rc::new(VecModel::from(rows));
    let mr = ModelRc::from(m.clone());
    match sec {
        0 => ui.set_continue_items(mr),
        1 => ui.set_fav_items(mr),
        2 => ui.set_top_movies(mr),
        3 => ui.set_recent_movies(mr),
        4 => ui.set_top_series(mr),
        5 => ui.set_recent_series(mr),
        7 => ui.set_search_movies(mr),
        8 => ui.set_search_series(mr),
        9 => ui.set_search_live(mr),
        10 => ui.set_fav_channels(mr),
        11 => ui.set_details_more(mr),
        _ => {}
    }
    with(|s| {
        s.home_models.retain(|(k, _, _)| *k != sec);
        s.home_models.push((sec, m, urls));
    });
}

fn fmt_count(n: usize) -> String {
    match n {
        0..=999 => n.to_string(),
        1000..=9999 => format!("{:.1}k", n as f32 / 1000.0).replace(".0k", "k"),
        _ => format!("{}k", n / 1000),
    }
}

fn refresh_home(ui: &AppWindow) {
    let (cont, all_favs) = with(|s| (s.lib.continue_watching(), s.lib.favourites.clone()));
    let (chans, favs): (Vec<Entry>, Vec<Entry>) = all_favs.into_iter().partition(|e| e.kind == "live");
    for (i, list) in [&cont, &favs, &chans].into_iter().enumerate() {
        let (rows, urls): (Vec<ItemData>, Vec<String>) = list
            .iter()
            .map(|e| {
                let (mut d, u) = entry_card(e, i == 0);
                d.fav = i >= 1;
                (d, u)
            })
            .unzip();
        set_section(ui, if i == 2 { 10 } else { i as i32 }, rows, urls);
    }
    ui.set_mylist_count(format!("{} saved", favs.len() + chans.len()).into());
    with(|s| s.home_entries = [cont, favs, chans]);
    match with(|s| s.catalog.clone()) {
        Some(cat) => render_catalog(ui, &cat),
        None => load_catalog(ui),
    }
}

fn render_catalog(ui: &AppWindow, cat: &home::Catalog) {
    // first screen of Movies / Series ("All", default order): ready before the tab is opened
    for it in cat.movies.iter().take(WARM_POSTERS).chain(cat.series.iter().take(WARM_POSTERS)) {
        images::prefetch(&it.image);
    }
    let lists = [
        (2, home::top(&cat.movies, 10)),
        (3, home::recent(&cat.movies, 24)),
        (4, home::top(&cat.series, 10)),
        (5, home::recent(&cat.series, 24)),
    ];
    for (sec, list) in lists {
        let (rows, urls): (Vec<ItemData>, Vec<String>) = with(|s| list.iter().map(|it| item_card(it, &s.lib)).unzip());
        set_section(ui, sec, rows, urls);
        with(|s| s.home_items.insert(sec, list));
    }
    let tiles = |items: &[Item], cats: &[Category], key: &str| -> Vec<CatTile> {
        let big = home::biggest_categories(items, cats, 14);
        with(|s| s.home_cats.insert(key.into(), big.iter().map(|(c, _)| c.id.clone()).collect()));
        big.iter()
            .enumerate()
            .map(|(i, (c, n))| CatTile { name: c.name.clone().into(), count: format!("{} titles", fmt_count(*n)).into(), hue: (i % 6) as i32 })
            .collect()
    };
    ui.set_movie_cats(model(tiles(&cat.movies, &cat.movie_cats, "movies")));
    ui.set_series_cats(model(tiles(&cat.series, &cat.series_cats, "series")));
    ui.set_live_count(format!("{} channels", fmt_count(cat.live_count)).into());
    ui.set_movie_count(format!("{} titles", fmt_count(cat.movies.len())).into());
    ui.set_series_count(format!("{} shows", fmt_count(cat.series.len())).into());
    let featured = with(|s| s.featured.clone());
    if !featured.is_empty() {
        set_hero(ui, featured);
    }
}

fn cache_key() -> String {
    with(|s| s.client.as_ref().map(|c| format!("{}|{}", c.acc.server, c.acc.username)).unwrap_or_default())
}

/// Home data: show the saved catalogue at once (if any), then refresh it from the server.
fn load_catalog(ui: &AppWindow) {
    let client = with(|s| {
        if s.catalog_loading || s.catalog.is_some() {
            return None;
        }
        s.catalog_loading = true;
        s.client.clone()
    });
    let Some(client) = client else { return };
    ui.set_home_loading(true);
    let key = cache_key();
    let k2 = key.clone();
    bg(ui, move || home::load_cache(&k2), move |ui, cached| {
        if let Some(c) = cached {
            let cat = Rc::new(c.catalog);
            with(|s| {
                s.catalog = Some(cat.clone());
                s.featured = c.featured.clone();
            });
            if ui.get_screen() == "home" {
                render_catalog(ui, &cat);
            }
            if !c.featured.is_empty() {
                set_hero(ui, c.featured);
            }
            ui.set_home_loading(false);
        }
        refresh_catalog(ui, client, key);
    });
}

fn refresh_catalog(ui: &AppWindow, client: Client, key: String) {
    let c2 = client.clone();
    bg(ui, move || home::fetch(&client), move |ui, r| {
        with(|s| s.catalog_loading = false);
        ui.set_home_loading(false);
        match r {
            Ok(cat) => {
                let cat = Rc::new(cat);
                with(|s| s.catalog = Some(cat.clone()));
                if ui.get_screen() == "home" {
                    render_catalog(ui, &cat);
                }
                // featured banner needs one details call per title: do it after the rows are up
                let movies = home::Catalog { movies: cat.movies.clone(), ..Default::default() };
                let to_save = (*cat).clone();
                bg(ui, move || {
                    let f = home::featured(&c2, &movies, 8);
                    home::save_cache(&home::CacheFile { key: format!("{key}|{}", home::CACHE_VERSION), saved: home::now(), catalog: to_save, featured: f.clone() });
                    f
                }, |ui, list| {
                    if list.is_empty() {
                        return;
                    }
                    with(|s| s.featured = list.clone());
                    set_hero(ui, list);
                });
            }
            Err(e) => {
                if with(|s| s.catalog.is_none()) {
                    ui.set_status(format!("Could not load the catalogue: {e}").into());
                }
            }
        }
    });
}

fn set_hero(ui: &AppWindow, list: Vec<(Item, VodInfo)>) {
    let (rows, urls): (Vec<HeroData>, Vec<String>) = list
        .iter()
        .map(|(it, v)| {
            let key = format!("{}{}", images::BIG, if v.backdrop.is_empty() { &it.image } else { &v.backdrop });
            let img = images::get(&key);
            let year = if v.year.is_empty() { it.year.clone() } else { v.year.clone() };
            let genre = if v.genre.is_empty() { it.genre.clone() } else { v.genre.clone() };
            let meta: Vec<String> = [year, genre.replace(" / ", ", "), v.duration.clone()].into_iter().filter(|x| !x.is_empty()).collect();
            let rating = if v.rating > 0.0 { v.rating } else { it.rating };
            (
                HeroData {
                    title: it.name.clone().into(),
                    meta: meta.join("  ·  ").into(),
                    rating: if rating > 0.0 { format!("★ {rating:.1}") } else { String::new() }.into(),
                    plot: if v.plot.is_empty() { it.plot.clone() } else { v.plot.clone() }.into(),
                    kind: "MOVIE".into(),
                    has_image: img.is_some(),
                    image: img.unwrap_or_default(),
                },
                key,
            )
        })
        .unzip();
    let m = Rc::new(VecModel::from(rows));
    ui.set_hero_items(ModelRc::from(m.clone()));
    with(|s| s.hero_model = Some((m, urls)));
}

fn go_home(ui: &AppWindow) {
    stop_preview(ui);
    with(|s| {
        s.series = None;
        s.gen += 1;
    });
    ui.set_in_series(false);
    ui.set_screen("home".into());
    ui.set_status("".into());
    ui.set_busy(false);
    refresh_home(ui);
}

/// Top-bar search across movies, series and channels (from the catalogue in memory).
fn global_search(ui: &AppWindow, q: &str) {
    let q = q.trim().to_lowercase();
    if q.chars().count() < 2 {
        if ui.get_screen() == "search" {
            let back = with(|s| s.search_return.clone());
            if back == "browse" { ui.set_screen("browse".into()); } else { go_home(ui); }
        }
        return;
    }
    if ui.get_screen() != "search" {
        let cur = ui.get_screen().to_string();
        with(|s| s.search_return = if cur == "browse" { cur } else { "home".into() });
        stop_preview(ui);
        ui.set_screen("search".into());
    }
    let Some(cat) = with(|s| s.catalog.clone()) else {
        ui.set_search_status("The catalogue is still loading…".into());
        return;
    };
    let find = |items: &[Item], n: usize| -> Vec<Item> {
        let mut hits: Vec<(u8, &Item)> = items
            .iter()
            .filter_map(|i| {
                let name = i.name.to_lowercase();
                if name.starts_with(&q) { Some((0, i)) } else if name.contains(&q) { Some((1, i)) } else { None }
            })
            .collect();
        hits.sort_by(|a, b| a.0.cmp(&b.0).then(b.1.rating.partial_cmp(&a.1.rating).unwrap_or(std::cmp::Ordering::Equal)));
        hits.into_iter().take(n).map(|(_, i)| i.clone()).collect()
    };
    let lists = [(7, find(&cat.movies, 40)), (8, find(&cat.series, 40)), (9, find(&cat.live, 40))];
    let total: usize = lists.iter().map(|(_, l)| l.len()).sum();
    for (sec, list) in lists {
        let (rows, urls): (Vec<ItemData>, Vec<String>) = with(|s| list.iter().map(|it| item_card(it, &s.lib)).unzip());
        set_section(ui, sec, rows, urls);
        with(|s| s.home_items.insert(sec, list));
    }
    ui.set_search_status(if total == 0 { format!("Nothing found for “{}”", q) } else { format!("Results for “{}”", q) }.into());
}

/// Category tile on the home screen -> open that tab on that category.
fn home_cat(ui: &AppWindow, tab: &str, idx: i32) {
    let id = with(|s| s.home_cats.get(tab).and_then(|v| v.get(idx as usize)).cloned());
    if let Some(id) = id {
        with(|s| s.pending_cat = Some(id));
        load_tab(ui, tab);
    }
}

// ------------------------------------------------------------------ details page

fn open_details(ui: &AppWindow, item: Item) {
    stop_preview(ui);
    let screen = ui.get_screen().to_string();
    let gen = with(|s| {
        s.gen += 1;
        let return_to = match s.details.as_ref() {
            Some(d) if screen == "details" => d.return_to.clone(),
            _ => screen.clone(),
        };
        s.details = Some(Details {
            item: item.clone(),
            info: None,
            series: None,
            season: 0,
            return_to,
            eps: None,
            backdrop_key: String::new(),
            poster_key: String::new(),
            gen: s.gen,
        });
        s.gen
    });
    ui.set_details_episodes(model(vec![]));
    ui.set_details_seasons(model(vec![]));
    ui.set_details_loading(true);
    ui.set_screen("details".into());
    render_details(ui);
    // "More like this": the same category, best rated first
    let more = with(|s| s.catalog.as_ref().map(|c| home::similar(if item.kind == Kind::Series { &c.series } else { &c.movies }, &item, 20))).unwrap_or_default();
    let (rows, urls): (Vec<ItemData>, Vec<String>) = with(|s| more.iter().map(|it| item_card(it, &s.lib)).unzip());
    set_section(ui, 11, rows, urls);
    with(|s| s.home_items.insert(11, more));
    let Some(client) = with(|s| s.client.clone()) else { return };
    let id = item.id.clone();
    if item.kind == Kind::Series {
        bg(ui, move || client.series_data(&id), move |ui, r| {
            if with(|s| s.details.as_ref().map(|d| d.gen) != Some(gen)) {
                return;
            }
            ui.set_details_loading(false);
            match r {
                Ok(mut data) => {
                    for (_, eps) in data.seasons.iter_mut() {
                        for e in eps.iter_mut() {
                            if e.tmdb.is_empty() {
                                e.tmdb = if data.tmdb.is_empty() { item.tmdb.clone() } else { data.tmdb.clone() };
                            }
                        }
                    }
                    with(|s| {
                        if let Some(d) = s.details.as_mut() {
                            // start on the season of the episode to watch next
                            let target = series_target(&s.lib, &d.item, &data);
                            d.season = target.map(|(e, _)| e.season).or(data.seasons.first().map(|(n, _)| *n)).unwrap_or(1);
                            d.series = Some(data);
                        }
                    });
                    render_details(ui);
                }
                Err(e) => ui.set_details_status(format!("Could not load episodes: {e}").into()),
            }
        });
    } else {
        bg(ui, move || client.vod_info(&id), move |ui, r| {
            if with(|s| s.details.as_ref().map(|d| d.gen) != Some(gen)) {
                return;
            }
            ui.set_details_loading(false);
            with(|s| if let Some(d) = s.details.as_mut() { if d.info.is_none() { d.info = r } });
            render_details(ui);
        });
    }
}

/// The episode a "Play" button should start, and whether it is a resume.
fn series_target(lib: &Library, series: &Item, data: &SeriesData) -> Option<(Item, bool)> {
    let all: Vec<&Item> = data.seasons.iter().flat_map(|(_, e)| e.iter()).collect();
    let key = format!("series:{}", series.id);
    if let Some(h) = lib.history.iter().find(|h| h.key() == key) {
        let pos = all.iter().position(|e| e.id == h.id).or_else(|| all.iter().position(|e| e.season == h.season && e.episode == h.episode));
        if let Some(p) = pos {
            if h.finished() {
                if let Some(n) = all.get(p + 1) {
                    return Some(((*n).clone(), false));
                }
            } else if h.position >= library::MIN_RESUME {
                return Some((all[p].clone(), true));
            }
        }
    }
    all.first().map(|e| ((*e).clone(), false))
}

fn parse_minutes(d: &str) -> String {
    let parts: Vec<i64> = d.split(':').filter_map(|x| x.trim().parse().ok()).collect();
    let mins = match parts.as_slice() {
        [h, m, _] => h * 60 + m,
        [m, _] => *m,
        _ => return d.to_string(),
    };
    if mins > 0 { format!("{mins} min") } else { String::new() }
}

fn render_details(ui: &AppWindow) {
    let Some(snapshot) = with(|s| {
        let d = s.details.as_ref()?;
        Some((d.item.clone(), d.info.clone(), d.series.clone(), d.season, s.lib.is_fav(library::kind_str(d.item.kind), &d.item.id)))
    }) else { return };
    let (item, info, series, season, fav) = snapshot;
    let is_series = item.kind == Kind::Series;
    let v = info.clone().unwrap_or_default();
    let sd = series.clone().unwrap_or_default();
    let pick = |a: &str, b: &str| if a.is_empty() { b.to_string() } else { a.to_string() };
    let backdrop = if is_series { pick(&sd.backdrop, &pick(&item.backdrop, &item.image)) } else { pick(&v.backdrop, &item.image) };
    let poster = if is_series { pick(&item.image, &sd.cover) } else { item.image.clone() };
    let backdrop_key = format!("{}{}", images::BIG, backdrop);
    let bimg = if backdrop.is_empty() { None } else { images::get(&backdrop_key) };
    let pimg = images::get(&poster);
    let year = if is_series { pick(&sd.year, &item.year) } else { pick(&v.year, &item.year) };
    let genre = if is_series { pick(&sd.genre, &item.genre) } else { v.genre.clone() };
    let rating = if is_series { if sd.rating > 0.0 { sd.rating } else { item.rating } } else if v.rating > 0.0 { v.rating } else { item.rating };
    let mut meta: Vec<String> = vec![year];
    if is_series && !sd.seasons.is_empty() {
        let eps: usize = sd.seasons.iter().map(|(_, e)| e.len()).sum();
        meta.push(format!("{} season{}", sd.seasons.len(), if sd.seasons.len() == 1 { "" } else { "s" }));
        meta.push(format!("{eps} episodes"));
    }
    if !is_series {
        meta.push(parse_minutes(&v.duration));
    }
    meta.push(genre.replace(" / ", ", "));
    meta.retain(|x| !x.is_empty());

    // play button text
    let (play_label, can_restart, progress) = with(|s| {
        if is_series {
            match series.as_ref().and_then(|d| series_target(&s.lib, &item, d)) {
                Some((e, true)) => (format!("Continue S{} E{}", e.season, e.episode), true, 0.0),
                Some((e, false)) => {
                    let watched = s.lib.history.iter().any(|h| h.key() == format!("series:{}", item.id));
                    (if watched { format!("Up next: S{} E{}", e.season, e.episode) } else { format!("Play S{} E{}", e.season, e.episode) }, false, 0.0)
                }
                None => ("Play".to_string(), false, 0.0),
            }
        } else {
            match s.lib.resume_position("movie", &item.id, "") {
                Some(p) => (format!("Resume from {}", fmt_time(p)), true, item_progress(&s.lib, &item, "")),
                None => ("Play".to_string(), false, 0.0),
            }
        }
    });
    let plot = if is_series { pick(&sd.plot, &item.plot) } else { pick(&v.plot, &item.plot) };
    let cast = if is_series { sd.cast.clone() } else { v.cast.clone() };
    ui.set_details(DetailsData {
        kind: if is_series { "SERIES" } else { "MOVIE" }.into(),
        title: item.name.clone().into(),
        meta: meta.join("  ·  ").into(),
        rating: if rating > 0.0 { format!("★ {rating:.1}") } else { String::new() }.into(),
        plot: plot.into(),
        cast: cast.into(),
        director: v.director.clone().into(),
        has_backdrop: bimg.is_some(),
        backdrop: bimg.unwrap_or_default(),
        has_poster: pimg.is_some(),
        poster: pimg.unwrap_or_default(),
        fav,
        play_label: play_label.into(),
        can_restart,
        progress,
    });
    ui.set_details_status("".into());

    // seasons + episodes
    if is_series && !sd.seasons.is_empty() {
        ui.set_details_seasons(model(sd.seasons.iter().map(|(n, e)| SeasonData { num: *n, count: e.len() as i32 }).collect()));
        ui.set_details_season(season);
        let target = with(|s| series_target(&s.lib, &item, &sd)).map(|(e, _)| e.id);
        let eps: Vec<Item> = sd.seasons.iter().find(|(n, _)| *n == season).map(|(_, e)| e.clone()).unwrap_or_default();
        let (rows, urls): (Vec<EpisodeData>, Vec<String>) = with(|s| {
            eps.iter()
                .map(|e| {
                    let img = images::get(&e.image);
                    (
                        EpisodeData {
                            num: e.episode.to_string().into(),
                            title: if e.name.is_empty() { format!("Episode {}", e.episode) } else { e.name.clone() }.into(),
                            plot: e.plot.clone().into(),
                            duration: parse_minutes(&e.genre).into(),
                            has_image: img.is_some(),
                            image: img.unwrap_or_default(),
                            progress: item_progress(&s.lib, e, &item.id),
                            up_next: target.as_deref() == Some(e.id.as_str()),
                        },
                        e.image.clone(),
                    )
                })
                .unzip()
        });
        let m = Rc::new(VecModel::from(rows));
        ui.set_details_episodes(ModelRc::from(m.clone()));
        with(|s| if let Some(d) = s.details.as_mut() { d.eps = Some((m, urls)) });
    }
    with(|s| {
        if let Some(d) = s.details.as_mut() {
            d.backdrop_key = backdrop_key;
            d.poster_key = poster;
        }
    });
}

fn details_play(ui: &AppWindow, restart: bool) {
    let Some((item, series)) = with(|s| s.details.as_ref().map(|d| (d.item.clone(), d.series.clone()))) else { return };
    with(|s| s.skip_resume = restart);
    if item.kind == Kind::Series {
        let Some(data) = series else { return };
        let target = with(|s| series_target(&s.lib, &item, &data));
        if let Some((ep, _)) = target {
            play_with_ctx(ui, ep, Some(series_ctx(&item, &data)));
        }
    } else {
        let mut it = item;
        if it.tmdb.is_empty() {
            if let Some(t) = with(|s| s.details.as_ref().and_then(|d| d.info.as_ref().map(|i| i.tmdb.clone()))) {
                it.tmdb = t;
            }
        }
        play_with_ctx(ui, it, None);
    }
}

fn series_ctx(item: &Item, data: &SeriesData) -> SeriesCtx {
    SeriesCtx { id: item.id.clone(), name: item.name.clone(), image: if item.image.is_empty() { data.cover.clone() } else { item.image.clone() }, seasons: data.seasons.clone() }
}

fn details_episode(ui: &AppWindow, idx: i32) {
    let Some((item, data, season)) = with(|s| s.details.as_ref().and_then(|d| Some((d.item.clone(), d.series.clone()?, d.season)))) else { return };
    let ep = data.seasons.iter().find(|(n, _)| *n == season).and_then(|(_, e)| e.get(idx as usize).cloned());
    if let Some(ep) = ep {
        play_with_ctx(ui, ep, Some(series_ctx(&item, &data)));
    }
}

fn details_fav(ui: &AppWindow) {
    let Some(item) = with(|s| s.details.as_ref().map(|d| d.item.clone())) else { return };
    with(|s| {
        s.lib.toggle_fav(Entry::from_item(&item));
        s.lib.save();
    });
    render_details(ui);
}

fn details_back(ui: &AppWindow) {
    let back = with(|s| s.details.take().map(|d| d.return_to).unwrap_or_default());
    match back.as_str() {
        "browse" => {
            ui.set_screen("browse".into());
            refresh_items(ui);
        }
        _ => go_home(ui),
    }
}

/// Click on a home card. row 0 = continue watching, 1 = favourites.
fn home_open(ui: &AppWindow, row: i32, idx: i32) {
    let row = if row == 10 { 2 } else if row >= 2 { return home_open_item(ui, row, idx) } else { row };
    let Some(e) = with(|s| s.home_entries.get(row as usize).and_then(|l| l.get(idx as usize)).cloned()) else { return };
    match e.kind.as_str() {
        "episode" => {
            // need the episode list: to continue, or to find the next episode
            let client = with(|s| s.client.clone());
            let Some(client) = client else { return };
            ui.set_busy(true);
            ui.set_status(format!("Opening {}…", e.series_name).into());
            let sid = e.series_id.clone();
            bg(ui, move || client.series_episodes(&sid), move |ui, r| {
                ui.set_busy(false);
                ui.set_status("".into());
                let seasons = match r {
                    Ok((s, _)) if !s.is_empty() => s,
                    _ => {
                        // offline / changed: still try the saved episode
                        play_with_ctx(ui, e.to_item(), None);
                        return;
                    }
                };
                let mut seasons = seasons;
                for (_, eps) in seasons.iter_mut() {
                    for x in eps.iter_mut() {
                        if x.tmdb.is_empty() { x.tmdb = e.tmdb.clone(); }
                    }
                }
                let ctx = SeriesCtx { id: e.series_id.clone(), name: e.series_name.clone(), image: e.series_image.clone(), seasons };
                let cur = e.to_item();
                let target = if e.finished() { next_episode_of(&ctx, &cur) } else {
                    ctx.seasons.iter().flat_map(|(_, l)| l.iter()).find(|x| x.id == cur.id).cloned().or(Some(cur))
                };
                match target {
                    Some(item) => play_with_ctx(ui, item, Some(ctx)),
                    None => ui.set_status(format!("You've watched every episode of {}", e.series_name).into()),
                }
            });
        }
        "series" => open_details(ui, e.to_item()),
        "movie" if row == 1 => open_details(ui, e.to_item()),
        _ => play_with_ctx(ui, e.to_item(), None),
    }
}

/// Click on a catalogue card (sections 2..5) or the featured banner (6).
fn home_open_item(ui: &AppWindow, sec: i32, idx: i32) {
    let item = with(|s| {
        if sec == 6 {
            s.featured.get(idx as usize).map(|(i, v)| {
                let mut i = i.clone();
                if i.tmdb.is_empty() { i.tmdb = v.tmdb.clone(); }
                i
            })
        } else {
            s.home_items.get(&sec).and_then(|l| l.get(idx as usize)).cloned()
        }
    });
    let Some(item) = item else { return };
    if sec == 6 || item.kind == Kind::Live {
        play_with_ctx(ui, item, None);
    } else {
        open_details(ui, item);
    }
}

fn hero_details(ui: &AppWindow, idx: i32) {
    let f = with(|s| s.featured.get(idx as usize).cloned());
    if let Some((item, info)) = f {
        open_details(ui, item);
        with(|s| if let Some(d) = s.details.as_mut() { d.info = Some(info) });
        render_details(ui);
    }
}

fn toggle_fav_row(ui: &AppWindow, row: i32) {
    let item = with(|s| {
        let idx = *s.shown.get(row as usize)?;
        if s.series.is_some() { None } else { s.items.get(idx).cloned() }
    });
    let Some(item) = item else { return };
    let on = with(|s| {
        let on = s.lib.toggle_fav(Entry::from_item(&item));
        s.lib.save();
        on
    });
    let m = with(|s| s.rows.clone());
    if let Some(m) = m {
        if let Some(mut d) = m.row_data(row as usize) {
            d.fav = on;
            m.set_row_data(row as usize, d);
        }
    }
    if with(|s| s.preview.as_ref().map(|p| p.id == item.id && p.kind == item.kind).unwrap_or(false)) {
        ui.set_preview_fav(on);
    }
    if ui.get_tab() == "mylist" && !on {
        render_mylist(ui, with(|s| s.cat_sel));
    }
    ui.set_status(if on { format!("Added \"{}\" to favourites", item.name) } else { format!("Removed \"{}\" from favourites", item.name) }.into());
}

fn home_unfav(ui: &AppWindow, row: i32, idx: i32) {
    let list = if row == 10 { 2 } else { 1 };
    let e = with(|s| s.home_entries[list].get(idx as usize).cloned());
    if let Some(e) = e {
        with(|s| {
            s.lib.toggle_fav(e);
            s.lib.save();
        });
        refresh_home(ui);
    }
}

fn home_forget(ui: &AppWindow, idx: i32) {
    let e = with(|s| s.home_entries[0].get(idx as usize).cloned());
    if let Some(e) = e {
        with(|s| {
            s.lib.remove_history(&e.key());
            s.lib.save();
        });
        refresh_home(ui);
    }
}

fn tick(ui: &AppWindow) {
    if ui.get_live_preview() && ui.get_screen() != "player" {
        set_video_margins(ui, true); // follows window resizes
        let stale = with(|s| s.epg_fetched.map(|t| t.elapsed() > Duration::from_secs(60)).unwrap_or(true));
        if stale {
            load_epg(ui); // keeps "now" and the progress bar current
        }
    }
    if ui.get_screen() != "player" && !ui.get_live_preview() {
        return;
    }
    progress_tick();
    tracks_tick(ui);
    auto_decoder_tick();
    MPV.with(|m| {
        let m = m.borrow();
        let Some(m) = m.as_ref() else { return };
        let pos = m.get_f64("time-pos");
        let dur = m.get_f64("duration").unwrap_or(0.0);
        let paused = m.get_flag("pause").unwrap_or(false);
        let idle = m.get_flag("idle-active").unwrap_or(false);
        let buffering = m.get_flag("paused-for-cache").unwrap_or(false);
        ui.set_paused(paused);
        let eof = m.get_flag("eof-reached").unwrap_or(false);
        if eof != ui.get_ended() {
            ui.set_ended(eof);
            if eof {
                ui.set_controls_visible(true);
                if ui.get_has_next() && with(|s| s.cfg.autoplay_next) {
                    let w = ui.as_weak();
                    slint::Timer::single_shot(Duration::from_secs(3), move || {
                        if let Some(ui) = w.upgrade() {
                            if ui.get_ended() && ui.get_screen() == "player" {
                                play_next_episode(&ui);
                            }
                        }
                    });
                }
            }
        }
        if !paused && with(|s| s.cfg.keep_awake) {
            keep_awake();
        }
        if let Some(p) = pos {
            with(|s| s.play_ok = true);
            ui.set_position(p as f32);
            ui.set_duration(dur as f32);
            ui.set_time_text(if dur > 0.0 { format!("{} / {}", fmt_time(p), fmt_time(dur)) } else { fmt_time(p) }.into());
            ui.set_pos_text(fmt_time(p).into());
            ui.set_dur_text(if dur > 0.0 { fmt_time(dur) } else { String::new() }.into());
            ui.set_player_msg(if buffering { "Buffering…" } else { "" }.into());
        } else {
            let (ok, started) = with(|s| (s.play_ok, s.play_started));
            let waited = started.map(|t| t.elapsed() > Duration::from_secs(2)).unwrap_or(false);
            if idle && waited && !ok {
                ui.set_player_msg("This stream could not be played".into());
            }
        }
        // keep subtitles above the floating control bar while it is visible
        let lift = ui.get_controls_visible();
        if with(|s| std::mem::replace(&mut s.subs_lifted, lift) != lift) {
            m.set_property("sub-margin-y", if lift { "150" } else { "34" });
        }
        // auto-hide controls
        let idle_for = with(|s| s.last_activity.map(|t| t.elapsed()).unwrap_or_default());
        if ui.get_controls_visible() && !paused && !ui.get_subs_open() && idle_for > Duration::from_secs(4) {
            ui.set_controls_visible(false);
        }
    });
}

// ------------------------------------------------------------------ audio / subtitle tracks

struct Track {
    id: i32,
    kind: String,
    lang: String,
    title: String,
    codec: String,
    selected: bool,
    external: bool,
}

fn read_tracks(m: &mpv::Mpv) -> Vec<Track> {
    let n: i64 = m.get_string("track-list/count").and_then(|x| x.parse().ok()).unwrap_or(0);
    (0..n)
        .filter_map(|i| {
            let g = |k: &str| m.get_string(&format!("track-list/{i}/{k}")).unwrap_or_default();
            Some(Track {
                id: g("id").parse().ok()?,
                kind: g("type"),
                lang: g("lang"),
                title: g("title"),
                codec: g("codec"),
                selected: g("selected") == "yes",
                external: g("external") == "yes",
            })
        })
        .collect()
}

fn lang_name(code: &str) -> String {
    let c = code.to_lowercase();
    let base = c.split(['-', '_']).next().unwrap_or("");
    let name = match base {
        "pt" | "por" => if c.contains("br") || c == "pob" { "Portuguese (Brazil)" } else { "Portuguese" },
        "pob" => "Portuguese (Brazil)",
        "en" | "eng" => "English", "es" | "spa" => "Spanish", "fr" | "fre" | "fra" => "French",
        "de" | "ger" | "deu" => "German", "it" | "ita" => "Italian", "nl" | "dut" | "nld" => "Dutch",
        "ar" | "ara" => "Arabic", "tr" | "tur" => "Turkish", "ru" | "rus" => "Russian", "pl" | "pol" => "Polish",
        "ro" | "rum" | "ron" => "Romanian", "cs" | "cze" | "ces" => "Czech", "el" | "gre" | "ell" => "Greek",
        "zh" | "chi" | "zho" => "Chinese", "ja" | "jpn" => "Japanese", "ko" | "kor" => "Korean",
        "hi" | "hin" => "Hindi", "sv" | "swe" => "Swedish", "da" | "dan" => "Danish", "no" | "nor" | "nob" => "Norwegian",
        "fi" | "fin" => "Finnish", "hu" | "hun" => "Hungarian", "he" | "heb" => "Hebrew", "th" | "tha" => "Thai",
        "uk" | "ukr" => "Ukrainian", "bg" | "bul" => "Bulgarian", "hr" | "hrv" => "Croatian", "sr" | "srp" => "Serbian",
        "" | "und" => "Unknown",
        _ => return code.to_string(),
    };
    name.to_string()
}

fn track_rows(tracks: &[Track], kind: &str) -> Vec<TrackData> {
    tracks
        .iter()
        .filter(|t| t.kind == kind)
        .map(|t| {
            let mut label = lang_name(&t.lang);
            if !t.title.is_empty() && !t.title.eq_ignore_ascii_case(&label) {
                label = format!("{label} ({})", t.title);
            }
            if !t.lang.is_empty() {
                label = format!("{label} ({})", t.lang);
            }
            TrackData {
                id: t.id,
                label: label.into(),
                sub: if t.external { "Added subtitle".to_string() } else { t.codec.to_uppercase() }.into(),
                selected: t.selected,
            }
        })
        .collect()
}

/// Keep the audio / subtitle track lists fresh, and decide about online subtitles once.
fn tracks_tick(ui: &AppWindow) {
    let due = with(|s| s.last_track_refresh.map(|t| t.elapsed() > Duration::from_millis(1500)).unwrap_or(true));
    if !due {
        return;
    }
    with(|s| s.last_track_refresh = Some(Instant::now()));
    refresh_tracks(ui);
}

fn refresh_tracks(ui: &AppWindow) {
    let Some((tracks, vol, mute)) = MPV.with(|m| {
        let m = m.borrow();
        let m = m.as_ref()?;
        Some((read_tracks(m), m.get_f64("volume").unwrap_or(100.0), m.get_flag("mute").unwrap_or(false)))
    }) else { return };
    ui.set_volume(vol as f32);
    ui.set_muted(mute);
    let count = tracks.len() as i64;
    let changed = with(|s| std::mem::replace(&mut s.track_count, count) != count);
    if changed || ui.get_tracks_open() {
        ui.set_audio_tracks(model(track_rows(&tracks, "audio")));
        let mut subs = vec![TrackData { id: 0, label: "Off".into(), sub: "".into(), selected: !tracks.iter().any(|t| t.kind == "sub" && t.selected) }];
        subs.extend(track_rows(&tracks, "sub"));
        ui.set_sub_tracks(model(subs));
    }
    // first time the stream is really playing: built-in subtitle in a wanted language?
    let (pending, ok, langs) = with(|s| (s.sub_auto_pending, s.play_ok, s.cfg.sub_langs.clone()));
    if pending && ok && count > 0 {
        with(|s| s.sub_auto_pending = false);
        let wanted: Vec<String> = mpv_slang(&langs).split(',').map(|x| x.to_lowercase()).collect();
        let has_builtin = tracks.iter().any(|t| t.kind == "sub" && !t.external && wanted.contains(&t.lang.to_lowercase()));
        if let Some(t) = tracks.iter().find(|t| t.kind == "sub" && t.selected) {
            ui.set_active_sub(format!("Subtitles: {}", lang_name(&t.lang)).into());
        }
        if !has_builtin && with(|s| s.cfg.auto_sub_search) {
            sub_search(ui, false); // results wait in the online panel; a hint shows up
        }
    }
}

fn select_track(ui: &AppWindow, kind: &str, id: i32) {
    MPV.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            let v = if id == 0 { "no".to_string() } else { id.to_string() };
            m.set_property(if kind == "audio" { "aid" } else { "sid" }, &v);
        }
    });
    if kind == "sub" {
        let label = if id == 0 { String::new() } else {
            ui.get_sub_tracks().iter().find(|t| t.id == id).map(|t| format!("Subtitles: {}", t.label)).unwrap_or_default()
        };
        ui.set_active_sub(label.into());
    }
    with(|s| s.last_track_refresh = None);
    refresh_tracks(ui);
}

// ------------------------------------------------------------------ subtitles

/// Called from the timer: keep the history position fresh while playing.
fn progress_tick() {
    let (rec, disk) = with(|s| {
        let due = |t: Option<Instant>, secs| t.map(|t| t.elapsed() > Duration::from_secs(secs)).unwrap_or(true);
        (s.playing.is_some() && due(s.last_record, 5), due(s.last_disk_save, 30))
    });
    if rec {
        save_progress(disk);
    }
}

fn sub_search(ui: &AppWindow, manual: bool) {
    let (os_key, subdl_key, mut q) = with(|s| (s.cfg.opensubtitles_key.clone(), s.cfg.subdl_key.clone(), s.sub_query.clone()));
    if os_key.trim().is_empty() && subdl_key.trim().is_empty() {
        ui.set_sub_status("Add an OpenSubtitles or SubDL API key in Settings.".into());
        return;
    }
    if manual {
        let title = ui.get_sub_title().to_string();
        let (clean, year) = subs::clean_title(&title);
        if clean != q.title {
            q.tmdb = None; // user typed a different title: search by name
            ui.set_sub_match("".into());
            q.year = year;
        }
        q.title = clean;
        q.season = ui.get_sub_season().trim().parse().unwrap_or(0);
        q.episode = ui.get_sub_episode().trim().parse().unwrap_or(0);
        q.langs = with(|s| s.cfg.sub_langs.clone());
        with(|s| s.sub_query = q.clone());
    }
    ui.set_sub_busy(true);
    ui.set_sub_status("Searching…".into());
    ui.set_sub_results(model(vec![]));
    let q2 = q.clone();
    bg(ui, move || subs::search_all(&os_key, &subdl_key, &q2), move |ui, (results, errors)| {
        ui.set_sub_busy(false);
        let count = results.len();
        let mut per_lang: Vec<(String, usize)> = Vec::new();
        for r in &results {
            match per_lang.iter_mut().find(|(l, _)| *l == r.lang) {
                Some((_, n)) => *n += 1,
                None => per_lang.push((r.lang.clone(), 1)),
            }
        }
        let summary = per_lang.iter().map(|(l, n)| format!("{l}: {n}")).collect::<Vec<_>>().join(", ");
        let mut status = if count == 0 { "No subtitles found for these languages.".to_string() } else { format!("{count} found ({summary})") };
        if !errors.is_empty() {
            status.push_str(&format!("  ·  {}", errors.join("  ·  ")));
        }
        ui.set_sub_status(status.into());
        if !manual && count > 0 {
            ui.set_online_hint(format!("No built-in subtitles in your languages · {count} found online").into());
        }
        with(|s| {
            s.sub_results = results;
            s.sub_filter.clear();
        });
        render_subs(ui);
    });
}

/// Fill the online panel from the last results, applying provider filter + sort, grouped by language.
fn render_subs(ui: &AppWindow) {
    let (rows, providers, filter, sort) = with(|s| {
        let lang_rank = |l: &str| s.cfg.sub_langs.iter().position(|c| c.eq_ignore_ascii_case(l)).unwrap_or(99);
        let mut idx: Vec<usize> = (0..s.sub_results.len())
            .filter(|&i| s.sub_filter.is_empty() || s.sub_results[i].provider == s.sub_filter)
            .collect();
        // results come best-match first from the search; keep that order inside a language unless "popular"
        idx.sort_by(|&a, &b| {
            let (ra, rb) = (&s.sub_results[a], &s.sub_results[b]);
            lang_rank(&ra.lang).cmp(&lang_rank(&rb.lang)).then_with(|| {
                if s.sub_sort == "popular" { rb.downloads.cmp(&ra.downloads) } else { a.cmp(&b) }
            })
        });
        let mut rows = Vec::new();
        let mut last = String::new();
        for &i in &idx {
            let r = &s.sub_results[i];
            let header = if r.lang != last {
                let n = idx.iter().filter(|&&j| s.sub_results[j].lang == r.lang).count();
                last = r.lang.clone();
                format!("{}  ·  {n}", r.lang.to_uppercase())
            } else {
                String::new()
            };
            let mut extra = vec![r.provider.to_string()];
            if r.downloads > 0 {
                extra.push(format!("{} downloads", r.downloads));
            }
            if r.hearing_impaired {
                extra.push("SDH".into());
            }
            rows.push(SubData { provider: r.provider.into(), lang: r.lang.clone().into(), release: r.release.clone().into(), extra: extra.join("  ·  ").into(), header: header.into() });
        }
        let mut providers = vec![ProviderData { name: "All".into(), count: s.sub_results.len() as i32 }];
        for r in &s.sub_results {
            match providers.iter_mut().find(|p| p.name == r.provider) {
                Some(p) => p.count += 1,
                None => providers.push(ProviderData { name: r.provider.into(), count: 1 }),
            }
        }
        s.sub_view = idx;
        (rows, providers, s.sub_filter.clone(), s.sub_sort.clone())
    });
    ui.set_sub_results(model(rows));
    ui.set_sub_providers(model(providers));
    ui.set_sub_filter(if filter.is_empty() { "All".into() } else { filter.into() });
    ui.set_sub_sort(if sort.is_empty() { "best".into() } else { sort.into() });
}

/// Language chips in the online panel: toggle + save + search again.
fn refresh_player_langs(ui: &AppWindow) {
    let rows = with(|s| {
        LANGUAGES
            .iter()
            .map(|l| LangData {
                code: l.code.into(),
                name: l.name.into(),
                order: s.cfg.sub_langs.iter().position(|c| c == l.code).map(|p| p as i32 + 1).unwrap_or(0),
            })
            .collect::<Vec<_>>()
    });
    ui.set_player_langs(model(rows));
}

fn sub_lang_toggle(ui: &AppWindow, i: i32) {
    let Some(l) = LANGUAGES.get(i as usize) else { return };
    with(|s| {
        if let Some(p) = s.cfg.sub_langs.iter().position(|c| c == l.code) {
            if s.cfg.sub_langs.len() > 1 {
                s.cfg.sub_langs.remove(p);
            }
        } else {
            s.cfg.sub_langs.push(l.code.to_string());
        }
        s.settings_langs = s.cfg.sub_langs.clone();
        s.cfg.save();
    });
    refresh_player_langs(ui);
    refresh_langs(ui);
    sub_search(ui, true);
}

fn sub_pick(ui: &AppWindow, idx: i32) {
    let (os_key, r, q) = with(|s| {
        let real = s.sub_view.get(idx as usize).copied();
        (s.cfg.opensubtitles_key.clone(), real.and_then(|i| s.sub_results.get(i).cloned()), s.sub_query.clone())
    });
    let Some(r) = r else { return };
    ui.set_sub_busy(true);
    ui.set_sub_status(format!("Downloading {} subtitle…", r.lang).into());
    let label = format!("{} · {}", r.lang, r.provider);
    bg(ui, move || subs::fetch(&os_key, &r, &q), move |ui, res| {
        ui.set_sub_busy(false);
        match res {
            Ok(path) => load_sub_file(ui, &path, &label),
            Err(e) => ui.set_sub_status(e.into()),
        }
    });
}

fn load_sub_file(ui: &AppWindow, path: &Path, label: &str) {
    let p = path.to_string_lossy().to_string();
    let r = MPV.with(|m| m.borrow().as_ref().map(|m| m.command(&["sub-add", &p, "select"])).unwrap_or(Ok(())));
    match r {
        Ok(()) => {
            ui.set_active_sub(format!("Subtitles: {label}").into());
            ui.set_sub_status(format!("Loaded: {label}").into());
        }
        Err(e) => ui.set_sub_status(format!("Could not load subtitle: {e}").into()),
    }
}

fn sub_load_local(ui: &AppWindow) {
    let Some(file) = rfd::FileDialog::new()
        .set_title("Load subtitle")
        .add_filter("Subtitles", &["srt", "ass", "ssa", "vtt", "sub", "zip"])
        .pick_file()
    else {
        return;
    };
    let q = with(|s| s.sub_query.clone());
    let res = (|| -> Result<std::path::PathBuf, String> {
        let bytes = std::fs::read(&file).map_err(|e| e.to_string())?;
        let (name, data) = if bytes.starts_with(b"PK\x03\x04") { subs::extract_from_zip(&bytes, &q)? } else {
            (file.file_name().unwrap_or_default().to_string_lossy().to_string(), bytes)
        };
        let text = subs::to_utf8(&data, q.langs.first().map(|s| s.as_str()).unwrap_or(""));
        let ext = name.rsplit('.').next().unwrap_or("srt").to_lowercase();
        let out = config::subs_dir().join(format!("local-{}.{}", std::process::id(), if ext == "zip" { "srt".into() } else { ext }));
        std::fs::write(&out, text).map_err(|e| e.to_string())?;
        Ok(out)
    })();
    match res {
        Ok(p) => load_sub_file(ui, &p, &file.file_name().unwrap_or_default().to_string_lossy()),
        Err(e) => ui.set_sub_status(e.into()),
    }
}

// ------------------------------------------------------------------ settings

fn set_hw(m: &mpv::Mpv, on: bool) {
    m.set_property("hwdec", if on { "auto-copy" } else { "no" });
    // NV12 from the GPU renders badly through our GL context: convert (see HANDOFF)
    m.set_property("vf", if on { "format=yuv420p" } else { "" });
}

/// Decoder "auto": start on the CPU; move to the GPU for heavy streams or when the CPU drops frames.
fn auto_decoder_tick() {
    let (mode, decided, on) = with(|s| (s.cfg.hwdec_mode.clone(), s.hw_decided, s.hw_on));
    if mode != "auto" || std::env::var("FERRO_HWDEC").is_ok() {
        return;
    }
    MPV.with(|m| {
        let m = m.borrow();
        let Some(m) = m.as_ref() else { return };
        let w = m.get_f64("video-params/w").unwrap_or(0.0);
        if w <= 0.0 {
            return; // video not known yet
        }
        if !decided {
            let codec = m.get_string("video-format").unwrap_or_default().to_lowercase();
            let pix = m.get_string("video-params/pixelformat").unwrap_or_default().to_lowercase();
            let gamma = m.get_string("video-params/gamma").unwrap_or_default().to_lowercase();
            let h = m.get_f64("video-params/h").unwrap_or(0.0);
            let heavy_codec = ["hevc", "h265", "av1", "vp9"].iter().any(|c| codec.contains(c));
            let big = w > 1920.0 || h > 1088.0;
            let deep = pix.contains("10") || pix.contains("12") || gamma == "pq" || gamma == "hlg";
            let reason = if heavy_codec { codec.to_uppercase() } else if big { format!("{}p", h as i64) } else if deep { "10-bit/HDR".into() } else { String::new() };
            with(|s| s.hw_decided = true);
            if !reason.is_empty() && !on {
                set_hw(m, true);
                with(|s| { s.hw_on = true; s.hw_reason = reason; });
            }
            return;
        }
        // still on the CPU: switch if it can't keep up
        if !on {
            let dropped = m.get_f64("decoder-frame-drop-count").unwrap_or(0.0) + m.get_f64("frame-drop-count").unwrap_or(0.0);
            if dropped >= 25.0 {
                set_hw(m, true);
                with(|s| { s.hw_on = true; s.hw_reason = "dropped frames on the CPU".into(); });
            }
        }
    });
}

/// Reset Windows' idle timers so the screen saver / sleep don't kick in during playback.
fn keep_awake() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        extern "system" {
            fn SetThreadExecutionState(flags: u32) -> u32;
        }
        const ES_SYSTEM_REQUIRED: u32 = 0x1;
        const ES_DISPLAY_REQUIRED: u32 = 0x2;
        unsafe { SetThreadExecutionState(ES_SYSTEM_REQUIRED | ES_DISPLAY_REQUIRED) };
    }
}

fn open_url(url: &str) {
    if url.starts_with("https://") {
        let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    }
}

/// One entry point for every settings control: key + value as text.
fn set_pref(ui: &AppWindow, key: &str, val: &str) {
    let on = val == "1" || val == "true";
    with(|s| {
        let c = &mut s.cfg;
        match key {
            "start" => c.start_page = val.to_string(),
            "awake" => c.keep_awake = on,
            "autonext" => c.autoplay_next = on,
            "hwdec" => c.hwdec_mode = val.to_string(),
            "deint" => c.deinterlace = on,
            "subs-default" => c.subs_default = on,
            "sub-scale" => c.sub_scale = val.parse().unwrap_or(1.0),
            "sub-color" => c.sub_color = val.to_string(),
            "sub-box" => c.sub_box = on,
            "sub-pos" => c.sub_pos = val.parse().unwrap_or(100),
            "autosearch" => c.auto_sub_search = on,
            "audio" => c.audio_lang = val.to_string(),
            _ => {}
        }
        c.save();
    });
    apply_player_prefs();
    refresh_settings(ui);
}

/// Apply playback preferences from the config to mpv (start-up and whenever they change).
fn apply_player_prefs() {
    let (_hw, scale, audio) = with(|s| (s.cfg.hwdec, s.cfg.sub_scale, s.cfg.audio_lang.clone()));
    MPV.with(|m| {
        if let Some(m) = m.borrow().as_ref() {
            if std::env::var("FERRO_HWDEC").is_err() {
                let mode = with(|s| s.cfg.hwdec_mode.clone());
                let on = match mode.as_str() {
                    "gpu" => true,
                    "cpu" => false,
                    _ => with(|s| s.hw_on),
                };
                set_hw(m, on);
            }
            m.set_property("sub-scale", &format!("{:.2}", scale.clamp(0.5, 2.5)));
            let (color, boxed, pos, deint) = with(|s| (s.cfg.sub_color.clone(), s.cfg.sub_box, s.cfg.sub_pos, s.cfg.deinterlace));
            m.set_property("sub-color", &color);
            m.set_property("sub-border-style", if boxed { "background-box" } else { "outline-and-shadow" });
            m.set_property("sub-back-color", "#C0000000");
            m.set_property("sub-pos", &pos.clamp(50, 100).to_string());
            m.set_property("deinterlace", if deint { "auto" } else { "no" });
            m.set_property("alang", &if audio.is_empty() { String::new() } else { mpv_slang(&[audio]) });
        }
    });
}

/// The app used to be called FerroTV: move its settings, history and caches to the new folders (once).
fn migrate_old_data() {
    for base in [dirs::config_dir(), dirs::data_local_dir()].into_iter().flatten() {
        let (old, new) = (base.join("ferrotv"), base.join("lumen"));
        if old.is_dir() && !new.exists() {
            let _ = std::fs::rename(&old, &new);
        }
    }
}

fn dir_size(p: &Path) -> u64 {
    std::fs::read_dir(p)
        .map(|rd| rd.flatten().map(|e| e.metadata().map(|m| if m.is_dir() { dir_size(&e.path()) } else { m.len() }).unwrap_or(0)).sum())
        .unwrap_or(0)
}

fn cache_dirs() -> Vec<std::path::PathBuf> {
    let mut v = Vec::new();
    if let Some(d) = dirs::data_local_dir() {
        v.push(d.join("lumen"));
    }
    if let Some(d) = dirs::cache_dir() {
        v.push(d.join("lumen"));
    }
    v.sort();
    v.dedup();
    v
}

fn refresh_settings(ui: &AppWindow) {
    let (acc, hw, scale, audio) = with(|s| (s.cfg.account.clone(), s.cfg.hwdec, s.cfg.sub_scale, s.cfg.audio_lang.clone()));
    if let Some(a) = acc {
        let host = a.server.trim_start_matches("http://").trim_start_matches("https://").trim_end_matches('/').to_string();
        ui.set_acc_server(host.into());
        ui.set_acc_user(a.username.into());
    }
    ui.set_pref_hwdec(hw);
    let (mode, hw_on, why) = with(|s| (s.cfg.hwdec_mode.clone(), s.hw_on, s.hw_reason.clone()));
    ui.set_pref_hwmode(mode.into());
    ui.set_hw_status(if hw_on && !why.is_empty() { format!("Last video used the GPU ({why})") } else { String::new() }.into());
    let c = with(|s| s.cfg.clone());
    ui.set_pref_start(c.start_page.clone().into());
    ui.set_pref_awake(c.keep_awake);
    ui.set_pref_autonext(c.autoplay_next);
    ui.set_pref_deint(c.deinterlace);
    ui.set_pref_subs_default(c.subs_default);
    ui.set_pref_sub_color(c.sub_color.clone().into());
    let hex = c.sub_color.trim_start_matches('#');
    if let Ok(v) = u32::from_str_radix(hex, 16) {
        ui.set_pref_sub_rgb(slint::Color::from_rgb_u8((v >> 16) as u8, (v >> 8) as u8, v as u8));
    }
    ui.set_pref_sub_box(c.sub_box);
    ui.set_pref_sub_pos(c.sub_pos);
    ui.set_pref_autosearch(c.auto_sub_search);
    ui.set_pref_sub_scale(scale);
    ui.set_pref_audio(audio.into());
    let bytes: u64 = cache_dirs().iter().map(|d| dir_size(d)).sum();
    ui.set_cache_size(format!("{:.0} MB", bytes as f64 / 1_048_576.0).into());
    ui.set_app_version(env!("CARGO_PKG_VERSION").into());
}

fn refresh_langs(ui: &AppWindow) {
    let rows = with(|s| {
        LANGUAGES
            .iter()
            .map(|l| LangData {
                code: l.code.into(),
                name: l.name.into(),
                order: s.settings_langs.iter().position(|c| c == l.code).map(|p| p as i32 + 1).unwrap_or(0),
            })
            .collect::<Vec<_>>()
    });
    ui.set_langs(model(rows));
}

// ------------------------------------------------------------------ main

thread_local! {
    static MPV: RefCell<Option<mpv::Mpv>> = const { RefCell::new(None) };
    static PENDING_URL: RefCell<Option<String>> = const { RefCell::new(None) };
}

fn main() -> Result<(), slint::PlatformError> {
    let args: Vec<String> = std::env::args().collect();
    // dev: `lumen --cast-test [ip]` finds TVs, links to the first (or ip) and prints what happens
    if args.get(1).map(|a| a == "--cast-test").unwrap_or(false) {
        let tvs = cast::discover(Duration::from_secs(3));
        println!("found: {tvs:?}");
        let tv = match args.get(2) {
            Some(ip) => cast::Tv { name: cast::tv_name(ip).unwrap_or_default(), ip: ip.clone() },
            None => match tvs.into_iter().next() { Some(t) => t, None => return Ok(()) },
        };
        let link = cast::Link::open(tv, "Lumen cast test");
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end {
            if let Ok(e) = link.events.recv_timeout(Duration::from_millis(500)) {
                println!("{e:?}");
                if matches!(e, cast::Event::Lost(_)) { break; }
            }
        }
        return Ok(());
    }
    if args.get(1).map(|a| a == "--sub-test").unwrap_or(false) {
        sub_test(&args[2..]);
        return Ok(());
    }

    // Use the OpenGL (femtovg) renderer so mpv can draw into the same GL context.
    slint::BackendSelector::new().renderer_name("femtovg".into()).select()?;

    migrate_old_data();
    let ui = AppWindow::new()?;
    UI.with(|u| *u.borrow_mut() = Some(ui.as_weak()));
    let cfg = Config::load();

    match mpv::Mpv::new() {
        Ok(m) => MPV.with(|x| *x.borrow_mut() = Some(m)),
        Err(e) => eprintln!("mpv: {e}"),
    }

    // ---- video rendering: mpv draws underneath the (transparent) player UI
    {
        let weak = ui.as_weak();
        ui.window()
            .set_rendering_notifier(move |state, api| match state {
                RenderingState::RenderingSetup => {
                    if let GraphicsAPI::NativeOpenGL { get_proc_address } = api {
                        let w = weak.clone();
                        let on_update: Box<dyn Fn() + Send + Sync> = Box::new(move || {
                            let w = w.clone();
                            let _ = slint::invoke_from_event_loop(move || {
                                if let Some(ui) = w.upgrade() {
                                    ui.window().request_redraw();
                                }
                            });
                        });
                        MPV.with(|m| {
                            if let Some(m) = m.borrow_mut().as_mut() {
                                if let Err(e) = m.init_gl(get_proc_address, on_update) {
                                    eprintln!("{e}");
                                }
                            }
                        });
                        // start anything that was requested before the GL context existed
                        let w = weak.clone();
                        let _ = slint::invoke_from_event_loop(move || {
                            if let (Some(ui), Some(url)) = (w.upgrade(), PENDING_URL.with(|p| p.borrow_mut().take())) {
                                load_url(&ui, &url);
                            }
                        });
                    }
                }
                RenderingState::BeforeRendering => {
                    if let Some(ui) = weak.upgrade() {
                        if ui.get_screen() == "player" || ui.get_live_preview() {
                            let size = ui.window().size();
                            MPV.with(|m| {
                                if let Some(m) = m.borrow().as_ref() {
                                    m.render(size.width as i32, size.height as i32);
                                }
                            });
                        }
                    }
                }
                RenderingState::RenderingTeardown => {
                    MPV.with(|m| {
                        if let Some(m) = m.borrow_mut().as_mut() {
                            m.free_gl();
                        }
                    });
                }
                _ => {}
            })
            .map_err(|e| slint::PlatformError::Other(format!("rendering notifier: {e:?}")))?;
    }

    // ---- initial state
    ui.set_os_key(cfg.opensubtitles_key.clone().into());
    ui.set_subdl_key(cfg.subdl_key.clone().into());
    if let Some(acc) = &cfg.account {
        ui.set_server(acc.server.clone().into());
        ui.set_username(acc.username.clone().into());
        ui.set_password(acc.password.clone().into());
    }
    with(|s| {
        s.settings_langs = cfg.sub_langs.clone();
        s.cfg = cfg.clone();
        s.lib = Library::load();
        if s.cfg.hwdec_mode.is_empty() {
            s.cfg.hwdec_mode = if s.cfg.hwdec { "gpu".into() } else { "auto".into() };
        }
    });
    apply_player_prefs();
    refresh_settings(&ui);
    // look for a newer release in the background
    bg(&ui, update::check, |ui, r| {
        if let Some(r) = r {
            ui.set_update_version(r.version.clone().into());
            with(|s| s.update = Some(r));
            // ask (Yes / Not now); the "Update" button next to the logo stays for later
            if ui.get_screen() != "player" {
                ui.set_update_prompt(true);
            }
        }
    });
    refresh_langs(&ui);

    // ---- login
    let do_login = {
        let weak = ui.as_weak();
        move || {
            let ui = weak.unwrap();
            let acc = Account {
                server: ui.get_server().trim().to_string(),
                username: ui.get_username().trim().to_string(),
                password: ui.get_password().to_string(),
            };
            if acc.server.is_empty() || acc.username.is_empty() {
                ui.set_status("Fill in server and username".into());
                return;
            }
            ui.set_busy(true);
            ui.set_status("".into());
            let client = Client::new(acc);
            let c2 = client.clone();
            bg(&ui, move || c2.login(), move |ui, r| {
                ui.set_busy(false);
                match r {
                    Ok(_info) => {
                        with(|s| {
                            s.cfg.account = Some(client.acc.clone());
                            s.cfg.save();
                            s.client = Some(client);
                        });
                        ui.set_status("".into());
                        match with(|s| s.cfg.start_page.clone()).as_str() {
                            p @ ("live" | "movies" | "series" | "mylist") => load_tab(ui, p),
                            _ => go_home(ui),
                        }
                    }
                    Err(e) => {
                        ui.set_screen("login".into());
                        ui.set_status(format!("Sign-in failed: {e}").into());
                    }
                }
            });
        }
    };
    ui.on_login(do_login.clone());

    // ---- browse
    {
        let w = ui.as_weak();
        ui.on_select_tab(move |t| load_tab(&w.unwrap(), &t));
        let w = ui.as_weak();
        ui.on_select_category(move |i| {
            let real = with(|s| s.cat_view.get(i as usize).copied());
            if let Some(real) = real {
                load_category(&w.unwrap(), real as i32);
            }
        });
        let w = ui.as_weak();
        ui.on_cat_search_changed(move |t| {
            with(|s| s.cat_filter = t.to_string());
            render_categories(&w.unwrap());
        });
        let w = ui.as_weak();
        ui.on_set_pref(move |k, v| set_pref(&w.unwrap(), &k, &v));
        ui.on_open_url(|u| open_url(&u));
        let w = ui.as_weak();
        ui.on_show_share_qr(move || {
            let ui = w.unwrap();
            let p = with(|s| {
                let a = s.cfg.account.clone().unwrap_or_default();
                share::Payload {
                    v: 1,
                    server: a.server,
                    user: a.username,
                    pass: a.password,
                    os_key: s.cfg.opensubtitles_key.clone(),
                    subdl_key: s.cfg.subdl_key.clone(),
                    langs: s.cfg.sub_langs.clone(),
                    fav_cats: s.lib.fav_categories.iter().map(|(t, l)| (t.clone(), l.iter().map(|c| c.id.clone()).collect())).collect(),
                    favs: s.lib.favourites.iter().map(|e| format!("{}:{}", e.kind, e.id)).collect(),
                }
            });
            if let Some(img) = share::qr_image(&share::link(&p), 6) {
                ui.set_share_qr(img);
                ui.set_share_visible(true);
            }
        });
        let w = ui.as_weak();
        ui.on_hide_share_qr(move || {
            let ui = w.unwrap();
            ui.set_share_visible(false);
            ui.set_share_qr(slint::Image::default());
        });
        let w = ui.as_weak();
        ui.on_check_updates(move || {
            let ui = w.unwrap();
            ui.set_update_status("Checking…".into());
            bg(&ui, update::check, |ui, r| match r {
                Some(r) => {
                    ui.set_update_version(r.version.clone().into());
                    ui.set_update_status(format!("Version {} is available", r.version).into());
                    with(|s| s.update = Some(r));
                    ui.set_update_error("".into());
                    ui.set_update_prompt(true);
                }
                None => ui.set_update_status("You have the latest version".into()),
            });
        });
        let w = ui.as_weak();
        ui.on_install_update(move || {
            let ui = w.unwrap();
            let Some(r) = with(|s| s.update.clone()) else { return };
            ui.set_update_busy(true);
            ui.set_update_error("".into());
            ui.set_update_status("Downloading…".into());
            let wp = ui.as_weak();
            let progress = move |pct: u8| {
                let _ = wp.upgrade_in_event_loop(move |ui| ui.set_update_status(format!("Downloading {pct}%").into()));
            };
            bg(&ui, move || update::download(&r, progress), |ui, res| match res {
                Ok(path) => {
                    // leave cleanly: hide the window, stop playback, then hand over to the installer
                    // (it waits for Lumen to close, replaces the files and opens the new version)
                    ui.set_update_status("Installing…".into());
                    save_progress(true);
                    let _ = ui.hide();
                    MPV.with(|m| {
                        if let Some(m) = m.borrow().as_ref() {
                            let _ = m.command(&["stop"]);
                        }
                    });
                    if let Err(e) = update::run(&path) {
                        let _ = ui.show();
                        ui.set_update_busy(false);
                        ui.set_update_error(e.clone().into());
                        ui.set_status(format!("Update failed: {e}").into());
                        return;
                    }
                    let _ = slint::quit_event_loop();
                }
                Err(e) => {
                    ui.set_update_busy(false);
                    ui.set_update_error(e.clone().into());
                    ui.set_status(format!("Update failed: {e}").into());
                }
            });
        });
        let w = ui.as_weak();
        ui.on_global_search(move |t| global_search(&w.unwrap(), &t));
        let w = ui.as_weak();
        ui.on_set_badge_filter(move |k| {
            // clicking the active pill again clears it
            with(|s| s.badge_filter = if s.badge_filter == k.as_str() { String::new() } else { k.to_string() });
            refresh_items(&w.unwrap());
        });
        let w = ui.as_weak();
        ui.on_set_sort(move |k| {
            with(|s| s.sort = k.to_string());
            let ui = w.unwrap();
            ui.set_sort(k);
            refresh_items(&ui);
        });
        let w = ui.as_weak();
        ui.on_open_item(move |i| open_item(&w.unwrap(), i));
        ui.on_request_images(request_images);
        let w = ui.as_weak();
        ui.on_toggle_fav(move |i| toggle_fav_row(&w.unwrap(), i));
        let w = ui.as_weak();
        ui.on_toggle_fav_category(move |i| toggle_fav_category(&w.unwrap(), i));
        let w = ui.as_weak();
        ui.on_go_home(move || go_home(&w.unwrap()));
        let w = ui.as_weak();
        ui.on_home_open(move |r, i| home_open(&w.unwrap(), r, i));
        let w = ui.as_weak();
        ui.on_home_cat(move |t, i| home_cat(&w.unwrap(), &t, i));
        let w = ui.as_weak();
        ui.on_hero_details(move |i| hero_details(&w.unwrap(), i));
        let w = ui.as_weak();
        ui.on_details_play(move |restart| details_play(&w.unwrap(), restart));
        let w = ui.as_weak();
        ui.on_details_episode(move |i| details_episode(&w.unwrap(), i));
        let w = ui.as_weak();
        ui.on_details_fav(move || details_fav(&w.unwrap()));
        let w = ui.as_weak();
        ui.on_details_back(move || details_back(&w.unwrap()));
        let w = ui.as_weak();
        ui.on_pick_season(move |n| {
            with(|s| if let Some(d) = s.details.as_mut() { d.season = n });
            render_details(&w.unwrap());
        });
        let w = ui.as_weak();
        ui.on_home_unfav(move |r, i| home_unfav(&w.unwrap(), r, i));
        let w = ui.as_weak();
        ui.on_home_forget(move |i| home_forget(&w.unwrap(), i));
        let w = ui.as_weak();
        ui.on_next_episode(move || play_next_episode(&w.unwrap()));
        images::init(on_image_loaded);
        let w = ui.as_weak();
        ui.on_search_changed(move |t| {
            with(|s| s.filter = t.to_string());
            refresh_items(&w.unwrap());
        });
        let w = ui.as_weak();
        ui.on_select_season(move |n| {
            with(|s| {
                if let Some(sv) = s.series.as_mut() {
                    sv.selected = n;
                }
                s.filter.clear();
            });
            let ui = w.unwrap();
            ui.set_selected_season(n);
            ui.set_search("".into());
            refresh_items(&ui);
        });
        let w = ui.as_weak();
        ui.on_close_series(move || {
            let ui = w.unwrap();
            with(|s| {
                s.series = None;
                s.filter.clear();
            });
            ui.set_in_series(false);
            ui.set_search("".into());
            refresh_items(&ui);
        });
        let w = ui.as_weak();
        ui.on_logout(move || {
            let ui = w.unwrap();
            with(|s| {
                s.catalog = None;
                s.featured.clear();
                s.client = None;
                s.cfg.account = None;
                s.cfg.save();
            });
            ui.set_password("".into());
            ui.set_status("".into());
            ui.set_screen("login".into());
        });
    }

    // ---- settings
    {
        let w = ui.as_weak();
        ui.on_toggle_lang(move |i| {
            let Some(l) = LANGUAGES.get(i as usize) else { return };
            with(|s| {
                if let Some(p) = s.settings_langs.iter().position(|c| c == l.code) {
                    s.settings_langs.remove(p);
                } else {
                    s.settings_langs.push(l.code.to_string());
                }
            });
            refresh_langs(&w.unwrap());
        });
        let w = ui.as_weak();
        ui.on_toggle_hwdec(move || {
            with(|s| { s.cfg.hwdec = !s.cfg.hwdec; s.cfg.save(); });
            apply_player_prefs();
            refresh_settings(&w.unwrap());
        });
        let w = ui.as_weak();
        ui.on_set_sub_scale(move |v| {
            with(|s| { s.cfg.sub_scale = (v * 20.0).round() / 20.0; s.cfg.save(); });
            apply_player_prefs();
            refresh_settings(&w.unwrap());
        });
        let w = ui.as_weak();
        ui.on_set_audio_lang(move |code| {
            with(|s| { s.cfg.audio_lang = code.to_string(); s.cfg.save(); });
            apply_player_prefs();
            refresh_settings(&w.unwrap());
        });
        let w = ui.as_weak();
        ui.on_clear_cache(move || {
            // keep subtitles and settings; drop posters, catalogue and guide caches
            for d in cache_dirs() {
                let _ = std::fs::remove_dir_all(d.join("img"));
                let _ = std::fs::remove_file(d.join("catalog.json"));
                let _ = std::fs::remove_file(d.join("guide.json"));
            }
            let ui = w.unwrap();
            refresh_settings(&ui);
            ui.set_status("Cache cleared ✓".into());
        });
        let w = ui.as_weak();
        ui.on_open_settings(move || {
            let ui = w.unwrap();
            refresh_settings(&ui);
            ui.set_status("".into());
            ui.set_share_visible(false);
            ui.set_share_qr(slint::Image::default());
            ui.set_screen("settings".into());
        });
        let w = ui.as_weak();
        ui.on_save_settings(move || {
            let ui = w.unwrap();
            with(|s| {
                s.cfg.opensubtitles_key = ui.get_os_key().trim().to_string();
                s.cfg.subdl_key = ui.get_subdl_key().trim().to_string();
                s.cfg.sub_langs = s.settings_langs.clone();
                s.cfg.save();
            });
            ui.set_status("Saved ✓".into());
        });
    }

    // ---- player
    {
        let w = ui.as_weak();
        ui.on_toggle_pause(move || {
            MPV.with(|m| {
                if let Some(m) = m.borrow().as_ref() {
                    let _ = m.command(&["cycle", "pause"]);
                }
            });
            if let Some(ui) = w.upgrade() {
                ui.set_controls_visible(true);
                with(|s| s.last_activity = Some(Instant::now()));
            }
        });
        ui.on_seek_to(|v| {
            MPV.with(|m| {
                if let Some(m) = m.borrow().as_ref() {
                    let _ = m.command(&["seek", &format!("{v}"), "absolute"]);
                }
            });
        });
        ui.on_seek_rel(|v| {
            MPV.with(|m| {
                if let Some(m) = m.borrow().as_ref() {
                    let _ = m.command(&["seek", &format!("{v}"), "relative"]);
                }
            });
        });
        let w = ui.as_weak();
        ui.on_stop_playback(move || stop_playback(&w.unwrap()));
        let w = ui.as_weak();
        ui.on_toggle_fullscreen(move || {
            let ui = w.unwrap();
            let fs = ui.window().is_fullscreen();
            ui.window().set_fullscreen(!fs);
        });
        let w = ui.as_weak();
        ui.on_user_activity(move || {
            with(|s| s.last_activity = Some(Instant::now()));
            if let Some(ui) = w.upgrade() {
                ui.set_controls_visible(true);
            }
        });
        let w = ui.as_weak();
        ui.on_sub_search(move || sub_search(&w.unwrap(), true));
        let w = ui.as_weak();
        ui.on_sub_pick(move |i| sub_pick(&w.unwrap(), i));
        let w = ui.as_weak();
        ui.on_sub_load_file(move || sub_load_local(&w.unwrap()));
        let w = ui.as_weak();
        ui.on_sub_off(move || {
            MPV.with(|m| {
                if let Some(m) = m.borrow().as_ref() {
                    m.set_property("sid", "no");
                }
            });
            let ui = w.unwrap();
            ui.set_active_sub("".into());
            ui.set_sub_status("Subtitles off".into());
        });
        let w = ui.as_weak();
        ui.on_watch_live(move |row| {
            let ui = w.unwrap();
            open_item(&ui, row);
            watch_preview(&ui);
            ui.window().set_fullscreen(true);
        });
        let w = ui.as_weak();
        ui.on_watch_preview(move || watch_preview(&w.unwrap()));
        let w = ui.as_weak();
        ui.on_fullscreen_preview(move || {
            let ui = w.unwrap();
            watch_preview(&ui);
            ui.window().set_fullscreen(true);
        });
        let w = ui.as_weak();
        ui.on_toggle_preview_fav(move || preview_fav(&w.unwrap()));
        let w = ui.as_weak();
        ui.on_sub_lang_toggle(move |i| sub_lang_toggle(&w.unwrap(), i));
        let w = ui.as_weak();
        ui.on_sub_set_filter(move |f| {
            with(|s| s.sub_filter = if f == "All" { String::new() } else { f.to_string() });
            render_subs(&w.unwrap());
        });
        let w = ui.as_weak();
        ui.on_sub_set_sort(move |f| {
            with(|s| s.sub_sort = f.to_string());
            render_subs(&w.unwrap());
        });
        let w = ui.as_weak();
        ui.on_select_audio(move |id| select_track(&w.unwrap(), "audio", id));
        let w = ui.as_weak();
        ui.on_select_sub(move |id| select_track(&w.unwrap(), "sub", id));
        let w = ui.as_weak();
        ui.on_set_volume(move |v| {
            MPV.with(|m| if let Some(m) = m.borrow().as_ref() { m.set_property("volume", &format!("{v:.0}")); m.set_property("mute", "no"); });
            let ui = w.unwrap();
            ui.set_volume(v);
            ui.set_muted(false);
        });
        let w = ui.as_weak();
        ui.on_toggle_mute(move || {
            let ui = w.unwrap();
            let mute = !ui.get_muted();
            MPV.with(|m| if let Some(m) = m.borrow().as_ref() { m.set_property("mute", if mute { "yes" } else { "no" }); });
            ui.set_muted(mute);
        });
        let w = ui.as_weak();
        ui.on_sub_delay(move |d| {
            let delay = MPV.with(|m| {
                m.borrow().as_ref().and_then(|m| {
                    let _ = m.command(&["add", "sub-delay", &format!("{d}")]);
                    m.get_f64("sub-delay")
                })
            });
            if let (Some(ui), Some(dl)) = (w.upgrade(), delay) {
                ui.set_sub_status(format!("Subtitle delay: {dl:+.1}s").into());
                ui.set_sub_delay_text(format!("{dl:+.1} s").into());
            }
        });
    }

    // ---- casting to the TV
    {
        let w = ui.as_weak();
        ui.on_open_cast(move || open_cast(&w.unwrap()));
        let w = ui.as_weak();
        ui.on_cast_here(move || {
            let ui = w.unwrap();
            if ui.get_cast_on() {
                ui.invoke_details_play(false);
            } else {
                CAST_PENDING.with(|p| p.set(true));
                open_cast(&ui);
            }
        });
        let w = ui.as_weak();
        ui.on_cast_pick(move |i| {
            let ui = w.unwrap();
            if let Some(tv) = CAST_TVS.with(|t| t.borrow().get(i.max(0) as usize).cloned()) {
                cast_connect(&ui, tv);
            }
        });
        ui.on_cast_cmd(move |c, v| {
            cast_send(match c.as_str() {
                "toggle" => cast::Cmd::Toggle,
                "seekby" => cast::Cmd::Seekby { d: v as f64 },
                "seek" => cast::Cmd::Seek { t: v as f64 },
                _ => cast::Cmd::Stop,
            });
        });
        let w = ui.as_weak();
        ui.on_cast_disconnect(move || cast_drop(&w.unwrap(), ""));
    }

    let timer = slint::Timer::default();
    {
        let w = ui.as_weak();
        timer.start(slint::TimerMode::Repeated, Duration::from_millis(300), move || {
            if let Some(ui) = w.upgrade() {
                tick(&ui);
            }
        });
    }

    // ---- dev/test: --play <url-or-file> [title]
    if args.get(1).map(|a| a == "--play").unwrap_or(false) {
        if let Some(url) = args.get(2) {
            let title = args.get(3).cloned().unwrap_or_else(|| url.clone());
            let item = Item {
                id: url.clone(),
                name: title.clone(),
                ext: String::new(),
                kind: Kind::Movie,
                detail: String::new(),
                tmdb: args.get(4).cloned().unwrap_or_default(),
                season: 0,
                episode: 0,
                ..Default::default()
            };
            start_playback(&ui, url, &title, item, None);
        }
    } else if cfg.account.is_some() {
        // auto sign-in with the saved account
        do_login();
    }

    let r = ui.run();
    MPV.with(|m| m.borrow_mut().take());
    r
}

/// `lumen --sub-test "<title>" [season episode]` — prints subtitle search
/// results using the saved keys (or FERRO_OS_KEY / FERRO_SUBDL_KEY env vars).
fn sub_test(args: &[String]) {
    let cfg = Config::load();
    let os = std::env::var("FERRO_OS_KEY").unwrap_or(cfg.opensubtitles_key.clone());
    let sd = std::env::var("FERRO_SUBDL_KEY").unwrap_or(cfg.subdl_key.clone());
    let raw = args.first().cloned().unwrap_or_default();
    let (title, year) = subs::clean_title(&raw);
    let tmdb = std::env::var("FERRO_TMDB").ok();
    let q = subs::Query {
        title,
        year,
        tmdb,
        season: args.get(1).and_then(|s| s.parse().ok()).unwrap_or(0),
        episode: args.get(2).and_then(|s| s.parse().ok()).unwrap_or(0),
        langs: std::env::var("FERRO_LANGS").map(|l| l.split(',').map(String::from).collect()).unwrap_or(cfg.sub_langs.clone()),
    };
    println!("query: {q:?}");
    let (res, errs) = subs::search_all(&os, &sd, &q);
    for e in &errs {
        println!("ERROR {e}");
    }
    for r in res.iter().take(25) {
        println!("{:<14} {:<6} {:>6}  {}", r.provider, r.lang, r.downloads, r.release);
    }
    println!("total: {}", res.len());
    if std::env::var("FERRO_FETCH").is_ok() {
        if let Some(r) = res.iter().find(|r| r.provider == "SubDL" && r.lang.starts_with("pt")).or(res.first()) {
            match subs::fetch(&os, r, &q) {
                Ok(p) => {
                    let txt = std::fs::read_to_string(&p).unwrap_or_default();
                    println!("saved {} ({} bytes)\n---\n{}", p.display(), txt.len(), txt.chars().take(300).collect::<String>());
                }
                Err(e) => println!("fetch error: {e}"),
            }
        }
    }
}
